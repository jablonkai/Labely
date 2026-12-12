//! UniFFI bindings of the Labely engine for the Android and iOS shells (ADR-0025).
//!
//! - [`LabelyEngine`] wraps one [`Session`]. Every edit goes through
//!   [`LabelyEngine::execute`] with the same command ids and JSON envelopes as the CLI and
//!   MCP, so the shells hold no editing logic.
//! - [`NativeBle`] and [`NativeBleLink`] are implemented by the shell (Kotlin
//!   `BluetoothGatt`, Swift CoreBluetooth). Framing, chunking and the printer protocol stay
//!   in Rust (ADR-0006).
//!
//! - [`DeviceEvents`] is set by the shell to be told about printer and job changes instead
//!   of polling `device.status` and `job.get` (ADR-0031).
//!
//! Calls block. The shells call them off the main thread. Calls on different threads run one
//! at a time, except that a scan, a connect and a waited print do not hold up the others.

// UniFFI's generated scaffolding uses `unsafe` for the C ABI.
#![allow(unsafe_code)]

mod ble;
mod events;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use labely_core::services::RenderOptions;
use labely_core::{CommandError, Envelope, Policy, Session};
use serde_json::Value;

pub use ble::{BleDevice, BleError, BleNotifySink, NativeBle, NativeBleLink};
pub use events::DeviceEvents;

use events::{Event, EventTx, Listener};

uniffi::setup_scaffolding!();

/// Engine settings chosen by the shell.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EngineConfig {
    /// App-private directory for templates, print history and the paper library.
    pub data_dir: String,
    /// Extra directories file commands may read and write. `data_dir` is always allowed.
    pub file_roots: Vec<String>,
    /// Whether `print.*` commands may run (see [`LabelyEngine::set_allow_print`]).
    pub allow_print: bool,
}

/// Errors of the typed helpers. Commands report errors inside their envelope instead.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum EngineError {
    #[error("{code}: {detail}")]
    Command {
        code: String,
        detail: String,
        /// The error's stable `reason`, when it has one.
        reason: Option<String>,
    },
}

impl From<CommandError> for EngineError {
    fn from(e: CommandError) -> Self {
        Self::Command {
            code: e.code.as_str().to_owned(),
            detail: e.message,
            reason: e.reason.map(|r| r.as_str().to_owned()),
        }
    }
}

/// One editing session: open documents, undo history, print queue and printers.
#[derive(uniffi::Object)]
pub struct LabelyEngine {
    session: Mutex<Session>,
    events: EventTx,
    listener: Listener,
}

impl std::fmt::Debug for LabelyEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabelyEngine")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

#[uniffi::export]
impl LabelyEngine {
    /// Create an engine. With `ble`, `ble:` printers go through the shell's BLE stack;
    /// without it only `fake:` and `sim:` printers work.
    #[uniffi::constructor]
    pub fn new(config: EngineConfig, ble: Option<Arc<dyn NativeBle>>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        let services = match ble {
            Some(ble) => {
                labely_printers::mobile_services(Arc::new(ble::Host::new(ble, tx.clone())))
            }
            None => labely_printers::default_services(),
        };
        let listener = Listener::default();
        // Without the thread events are dropped; the shell can still poll.
        let _ = events::spawn(rx, Arc::clone(&listener), Arc::downgrade(&services.devices));
        let data = PathBuf::from(&config.data_dir);
        let mut roots: Vec<PathBuf> = vec![data.clone()];
        roots.extend(config.file_roots.iter().map(PathBuf::from));
        let mut policy = Policy::restricted(roots);
        policy.allow_print = config.allow_print;
        let mut session = Session::with_policy(services, policy);
        session.set_template_dir(Some(data.join("templates")));
        session.set_history_dir(Some(data.join("history")));
        session.set_paper_file(Some(data.join("papers.json")));
        let job_tx = tx.clone();
        session
            .jobs()
            .set_observer(Some(Arc::new(move |info: &labely_core::jobs::JobInfo| {
                let _ = job_tx.send(Event::Job(Box::new(info.clone())));
            })));
        Arc::new(Self {
            session: Mutex::new(session),
            events: tx,
            listener,
        })
    }

    /// Run one command. `params_json` is a JSON object; the result is the JSON envelope
    /// (`{"ok": true, "result": …}` or `{"ok": false, "error": …}`), as over MCP.
    pub fn execute(&self, id: String, params_json: String) -> String {
        let env = match parse_params(&params_json) {
            // Scans, connects and waited prints run with the session unlocked, so edits and
            // renders on other threads are served meanwhile.
            Ok(params) => labely_core::execute_shared(&self.session, &id, params),
            Err(e) => Envelope::failure(e),
        };
        let out = env.to_value();
        if out["ok"] == true
            && let Some(ev) = events::from_command(&id, &out["result"])
        {
            let _ = self.events.send(Event::Device(ev));
        }
        out.to_string()
    }

    /// Set or clear the listener for printer and job changes.
    pub fn set_events(&self, listener: Option<Arc<dyn DeviceEvents>>) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = listener;
    }

    /// The command catalogue (`command.list`) as JSON.
    pub fn commands_json(&self) -> String {
        self.execute("command.list".into(), "{}".into())
    }

    /// Command API version (`labely_core::API_VERSION`).
    pub fn api_version(&self) -> u32 {
        labely_core::API_VERSION
    }

    /// Allow or forbid printing, e.g. after the user's one-time consent for AppFunctions.
    pub fn set_allow_print(&self, allow: bool) {
        let mut s = self.lock();
        let mut policy = s.policy().clone();
        policy.allow_print = allow;
        s.set_policy(policy);
    }

    /// PNG of a page's exact 1-bit print raster, for on-screen display without base64.
    /// `doc_id` defaults to the active document.
    pub fn render_png(
        &self,
        doc_id: Option<String>,
        dpi: u32,
        page: u32,
    ) -> Result<Vec<u8>, EngineError> {
        let s = self.lock();
        let doc = s
            .doc_arc(doc_id.as_deref())
            .ok_or_else(CommandError::no_document)?;
        let mut opts = RenderOptions::at_dpi(dpi.clamp(50, 1200));
        opts.page = usize::try_from(page).unwrap_or(usize::MAX);
        let renderer = Arc::clone(&s.services().renderer);
        drop(s);
        let out = renderer
            .render(&doc, &opts)
            .map_err(|e| CommandError::bad_params(e.to_string()))?;
        Ok(renderer
            .to_png(&out.bitmap)
            .map_err(|e| CommandError::internal(e.to_string()))?)
    }
}

impl LabelyEngine {
    fn lock(&self) -> std::sync::MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn parse_params(json: &str) -> Result<Value, CommandError> {
    if json.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let v: Value = serde_json::from_str(json)
        .map_err(|e| CommandError::bad_params(format!("params are not valid JSON: {e}")))?;
    if !v.is_object() {
        return Err(CommandError::bad_params("params must be a JSON object"));
    }
    Ok(v)
}
