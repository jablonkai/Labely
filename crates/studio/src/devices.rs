//! Printer I/O off the UI thread: scan, connect and disconnect, status, paper detection,
//! settings and calibration.
//!
//! These talk to the printer over BLE or serial and can take seconds (a scan) or a whole
//! transport timeout (a printer out of range). Each [`Task`] runs the same `device.*` command
//! as before, on a worker thread with a [`Session::detached`] copy of the app's session;
//! [`poll`] picks the result up in the frame loop, as `jobs::watch` does for the print queue.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{Context, RichText, Ui};
use labely_core::services::DeviceStatus;
use labely_core::{Document, Envelope, Session};
use labely_i18n::Arg;
use serde_json::{Value, json};

use crate::app::{Dialog, LabelyApp};
use crate::paper::Settings;
use crate::print::{DocPrint, PrintForm};

/// How long "Search for printers" scans, milliseconds.
const SCAN_MS: u64 = 3000;

/// What follows a connect that worked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AfterConnect {
    /// Show the printer on the printers page.
    pub select: bool,
    /// Empty the typed address of the printers page, when it still names this printer.
    pub clear_manual: bool,
    /// Read the loaded paper, and apply it when the user turned that on (ADR-0041): to the
    /// label in front when the connect was asked for, if it still is.
    pub detect: bool,
    /// Queue this print, if its print form is still on screen and its label unchanged.
    pub print: Option<Box<PendingPrint>>,
}

/// A print that waits for its printer: what was asked for, and on which document.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingPrint {
    pub doc_id: String,
    /// The document when Print was pressed; an edit since then stops the print.
    pub doc: Arc<Document>,
    pub form: PrintForm,
    pub own: DocPrint,
}

/// One piece of printer I/O.
#[derive(Debug, Clone, PartialEq)]
pub enum Task {
    /// `device.scan` into `ui.scanned`.
    Scan,
    /// `device.connect`, then `device.status`; a failure shows the troubleshooting tips.
    Connect {
        address: String,
        then: AfterConnect,
    },
    /// `device.status` into `ui.device_status`. Quiet.
    Status {
        address: String,
    },
    /// Read the loaded paper of `address` (default: the single connected printer) into
    /// `ui.detected`. Quiet: a printer without RFID is not an error, unless `tell` asks for
    /// a status line then.
    Detect {
        address: Option<String>,
        /// Apply a recognised paper that differs from the label, when the user turned
        /// "Use the detected paper automatically" on. Only to the label that was in front
        /// when the read was asked for.
        apply: bool,
        tell: bool,
    },
    /// `device.settings` into the settings dialog of `address`.
    Settings {
        address: String,
    },
    /// `device.set_settings` with the parameters `change`; a refused change puts `before`
    /// back into the settings dialog.
    SetSettings {
        address: String,
        change: Value,
        before: Settings,
    },
    /// `device.calibrate` for a paper type.
    Calibrate {
        address: String,
        media: String,
    },
    Disconnect {
        address: String,
    },
}

/// A finished task: the envelope of its command, and for a connect that of the status read
/// after it.
struct Done {
    id: u64,
    env: Envelope,
    status: Option<Envelope>,
}

/// A task in flight.
#[derive(Debug)]
struct Running {
    id: u64,
    task: Task,
    /// The active document when it was asked for; a detected paper is applied to no other.
    doc_id: Option<String>,
}

/// The tasks in flight and the channel their results come back on.
pub struct DeviceWork {
    tx: Sender<Done>,
    rx: Receiver<Done>,
    running: Vec<Running>,
    next_id: u64,
    /// The UI context, known from the first frame on: a worker wakes the idle window with it.
    wake: Arc<OnceLock<Context>>,
}

impl Default for DeviceWork {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            running: Vec::new(),
            next_id: 0,
            wake: Arc::default(),
        }
    }
}

impl std::fmt::Debug for DeviceWork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceWork")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl DeviceWork {
    /// Some printer I/O is in flight.
    pub fn busy(&self) -> bool {
        !self.running.is_empty()
    }

    /// A scan is in flight.
    pub fn scanning(&self) -> bool {
        self.running.iter().any(|r| r.task == Task::Scan)
    }

    /// Address of a connect in flight.
    pub fn connecting(&self) -> Option<&str> {
        self.running.iter().find_map(|r| match &r.task {
            Task::Connect { address, .. } => Some(address.as_str()),
            _ => None,
        })
    }

    /// A connect in flight will queue a print when it is through.
    pub fn connecting_to_print(&self) -> bool {
        self.running
            .iter()
            .any(|r| matches!(&r.task, Task::Connect { then, .. } if then.print.is_some()))
    }

    /// The settings of `address` are being read.
    pub fn reading_settings(&self, address: &str) -> bool {
        self.running
            .iter()
            .any(|r| matches!(&r.task, Task::Settings { address: a } if a == address))
    }

    /// A settings change or a calibration of `address` is in flight.
    pub fn adjusting(&self, address: &str) -> bool {
        self.running.iter().any(|r| {
            matches!(
                &r.task,
                Task::SetSettings { address: a, .. } | Task::Calibrate { address: a, .. }
                    if a == address
            )
        })
    }

    /// `address` is being disconnected.
    pub fn disconnecting(&self, address: &str) -> bool {
        self.running
            .iter()
            .any(|r| matches!(&r.task, Task::Disconnect { address: a } if a == address))
    }

    /// Join `task`, asked for with `doc_id` in front, to the same I/O when that is already in
    /// flight: a second click must not start it again, but what should follow it counts.
    fn join(&mut self, task: &Task, doc_id: Option<&str>) -> bool {
        let same = |r: &&mut Running| match (&r.task, task) {
            (Task::Scan, Task::Scan) => true,
            (Task::Connect { address: a, .. }, Task::Connect { address: b, .. })
            | (Task::Status { address: a }, Task::Status { address: b })
            | (Task::Settings { address: a }, Task::Settings { address: b })
            | (Task::Calibrate { address: a, .. }, Task::Calibrate { address: b, .. })
            | (Task::Disconnect { address: a }, Task::Disconnect { address: b }) => a == b,
            (
                Task::Detect {
                    address: a,
                    apply: x,
                    tell: s,
                },
                Task::Detect {
                    address: b,
                    apply: y,
                    tell: u,
                },
            ) => a == b && x == y && s == u,
            _ => false,
        };
        let Some(running) = self.running.iter_mut().find(same) else {
            return false;
        };
        // The paper is for the label in front at the last click that asked for it.
        let mut reads_paper = matches!(task, Task::Detect { .. });
        if let (Task::Connect { then, .. }, Task::Connect { then: new, .. }) =
            (&mut running.task, task)
        {
            then.select |= new.select;
            then.clear_manual |= new.clear_manual;
            then.detect |= new.detect;
            if new.print.is_some() {
                then.print.clone_from(&new.print);
            }
            reads_paper = new.detect;
        }
        if reads_paper {
            running.doc_id = doc_id.map(str::to_owned);
        }
        true
    }
}

/// Run the commands of `task`; called on the worker thread.
fn work(session: &mut Session, task: &Task) -> (Envelope, Option<Envelope>) {
    match task {
        Task::Scan => (
            session.execute("device.scan", json!({ "timeout_ms": SCAN_MS })),
            None,
        ),
        Task::Connect { address, .. } => {
            let env = session.execute("device.connect", json!({ "address": address }));
            let status = env
                .ok
                .then(|| session.execute("device.status", json!({ "address": address })));
            (env, status)
        }
        Task::Status { address } => (
            session.execute("device.status", json!({ "address": address })),
            None,
        ),
        Task::Detect { address, .. } => {
            let mut p = json!({});
            if let Some(a) = address {
                p["address"] = json!(a);
            }
            (session.execute("device.status", p), None)
        }
        Task::Settings { address } => (
            session.execute("device.settings", json!({ "address": address })),
            None,
        ),
        Task::SetSettings { change, .. } => {
            (session.execute("device.set_settings", change.clone()), None)
        }
        Task::Calibrate { address, media } => (
            session.execute(
                "device.calibrate",
                json!({ "address": address, "media": media }),
            ),
            None,
        ),
        Task::Disconnect { address } => (
            session.execute("device.disconnect", json!({ "address": address })),
            None,
        ),
    }
}

/// Start `task` on a worker thread; its result arrives in a later frame. A task that is
/// already in flight is not started twice; what should follow the new one is added to it.
pub fn start(app: &mut LabelyApp, task: Task) {
    let doc_id = app.session.active_doc_id().map(str::to_owned);
    if app.devices.join(&task, doc_id.as_deref()) {
        return;
    }
    app.devices.next_id += 1;
    let id = app.devices.next_id;
    // The same hub and connections, policy and print queue: a calibration is refused while
    // jobs are printing.
    let mut session = app.session.detached();
    let tx = app.devices.tx.clone();
    let wake = Arc::clone(&app.devices.wake);
    let job = task.clone();
    let spawned = std::thread::Builder::new()
        .name("labely-device".to_owned())
        .spawn(move || {
            let (env, status) = work(&mut session, &job);
            // The app is gone when the window closed meanwhile; nobody wants the result.
            let _ = tx.send(Done { id, env, status });
            if let Some(ctx) = wake.get() {
                ctx.request_repaint();
            }
        });
    match spawned {
        Ok(_) => app.devices.running.push(Running { id, task, doc_id }),
        Err(e) => app.set_status(e.to_string(), true),
    }
}

/// Take the results that arrived since the last frame. While a task runs, keep repainting so
/// the busy mark moves and a result is never missed.
pub fn poll(app: &mut LabelyApp, ctx: &Context) {
    let _ = app.devices.wake.set(ctx.clone());
    while let Ok(done) = app.devices.rx.try_recv() {
        finish(app, done);
    }
    if app.devices.busy() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// Block until every task in flight has finished and its result is applied, or `timeout`
/// passed; true when nothing is left. For tests and scripts: the frame loop uses [`poll`].
pub fn wait(app: &mut LabelyApp, timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    while app.devices.busy() {
        let left = until.saturating_duration_since(Instant::now());
        match app.devices.rx.recv_timeout(left) {
            Ok(done) => finish(app, done),
            Err(_) => return false,
        }
    }
    true
}

/// Put a command failure in the status line, as `LabelyApp::run_reporting` does.
pub(crate) fn report(app: &mut LabelyApp, env: &Envelope) {
    if let Some(e) = &env.error {
        let text = format!("{}: {}", app.i18n.error_title(e.code.as_str()), e.message);
        app.set_status(text, true);
    }
}

/// Apply the result of a finished task to the view state.
fn finish(app: &mut LabelyApp, done: Done) {
    let Some(at) = app.devices.running.iter().position(|r| r.id == done.id) else {
        return;
    };
    let Running { task, doc_id, .. } = app.devices.running.remove(at);
    match task {
        Task::Scan => {
            report(app, &done.env);
            if let Some(Value::Array(devs)) =
                done.env.result.as_ref().and_then(|r| r.get("devices"))
            {
                app.ui.scanned = devs.clone();
            }
        }
        Task::Connect { address, then } => {
            report(app, &done.env);
            if !done.env.ok {
                app.ui.connect_failed = Some(address);
                app.ui.show_printers = true;
                return;
            }
            app.ui.connect_failed = None;
            if let Some(status) = &done.status {
                set_status(app, &address, status);
            }
            if then.select {
                app.ui.printer = Some(address.clone());
            }
            if then.clear_manual
                && labely_core::address::with_model(
                    app.ui.manual_address.trim(),
                    &app.ui.manual_model,
                ) == address
            {
                app.ui.manual_address.clear();
                app.ui.manual_model.clear();
            }
            if then.detect
                && let Some(status) = &done.status
            {
                set_detected(app, status, doc_id.as_deref());
            }
            if let Some(print) = then.print {
                finish_print(app, &print);
            }
        }
        Task::Status { address } => set_status(app, &address, &done.env),
        Task::Detect { apply, tell, .. } => {
            set_detected(app, &done.env, doc_id.as_deref().filter(|_| apply));
            if tell && app.ui.detected.is_none() {
                app.set_status(app.i18n.t("status-no-rfid"), false);
            }
        }
        Task::Settings { address } => {
            report(app, &done.env);
            show_settings(app, &address, Settings::of(&done.env));
        }
        Task::SetSettings {
            address, before, ..
        } => {
            report(app, &done.env);
            if done.env.ok {
                app.set_status(app.i18n.t("status-settings-saved"), false);
            }
            let now = if done.env.ok {
                Settings::of(&done.env)
            } else {
                before
            };
            show_settings(app, &address, now);
        }
        Task::Calibrate { .. } => {
            report(app, &done.env);
            if done.env.ok {
                app.set_status(app.i18n.t("status-calibrated"), false);
            }
        }
        Task::Disconnect { address } => {
            report(app, &done.env);
            if !done.env.ok {
                return;
            }
            if app
                .ui
                .detected
                .as_ref()
                .is_some_and(|d| d["address"] == address)
            {
                app.ui.detected = None;
            }
            if app.ui.printer.as_ref() == Some(&address) {
                app.ui.printer = None;
            }
        }
    }
}

/// Show `settings` in the settings dialog, if it is open for `address`.
fn show_settings(app: &mut LabelyApp, address: &str, settings: Settings) {
    if let Some(Dialog::Device(v)) = &mut app.ui.dialog
        && v.address == address
    {
        v.settings = settings;
    }
}

/// Queue the print that waited for its printer. It prints only what the user saw when they
/// pressed Print: a label closed, edited or no longer in front is not printed, and the
/// status line says so.
fn finish_print(app: &mut LabelyApp, print: &PendingPrint) {
    let in_front = app.session.active_doc_id() == Some(print.doc_id.as_str());
    // A print dialog closed meanwhile means the user changed their mind; so does an
    // operator screen left or covered by a dialog (ADR-0058).
    let dialog = app.ui.dialog == Some(Dialog::Print);
    if in_front && !dialog && !(app.ui.dialog.is_none() && app.operating()) {
        return;
    }
    if !in_front || app.session.doc(Some(&print.doc_id)) != Some(&*print.doc) {
        app.set_status(app.i18n.t("status-print-stale"), true);
        return;
    }
    if crate::print::submit_connected(app, &print.doc_id, &print.form, &print.own) && dialog {
        app.ui.dialog = app.ui.dialog_next.pop_front();
    }
}

/// Remember a `device.status` result (battery, lid, labels); a failed read forgets the last.
fn set_status(app: &mut LabelyApp, address: &str, env: &Envelope) {
    match env.result.as_ref().filter(|_| env.ok) {
        Some(r) => {
            app.ui
                .device_status
                .insert(address.to_owned(), r["status"].clone());
        }
        None => {
            app.ui.device_status.remove(address);
        }
    }
}

/// What `paper.detect` says about the `device.status` result `env` and the active label;
/// `None` without an RFID tag or when the read failed.
fn detected(app: &LabelyApp, env: &Envelope) -> Option<Value> {
    let r = env.result.as_ref().filter(|_| env.ok)?;
    let address = r["address"].as_str()?.to_owned();
    let status: DeviceStatus = serde_json::from_value(r["status"].clone()).ok()?;
    let label = app.session.doc(None).map(|d| &d.label);
    let out =
        labely_core::commands::paper::detect_output(&app.session, address, status, label).ok()?;
    serde_json::to_value(out).ok().filter(|v| v["rfid"] == true)
}

/// Set `ui.detected` from a status read. With `apply_to`, a recognised paper that differs from
/// that label is applied when the user turned "Use the detected paper automatically" on
/// (ADR-0041); the edit is one undo step. Nothing is applied when another label came to the
/// front during the read: the printers panel offers the paper for that one. A label opened for
/// printing is left alone (ADR-0058). One behind the home tab is not: the printers page there
/// connects too.
fn set_detected(app: &mut LabelyApp, env: &Envelope, apply_to: Option<&str>) {
    app.ui.detected = detected(app, env);
    let Some(doc_id) = apply_to.filter(|id| app.session.active_doc_id() == Some(*id)) else {
        return;
    };
    if !app.prefs.auto_apply_paper || app.locked() {
        return;
    }
    let Some(d) = app.ui.detected.clone() else {
        return;
    };
    let (Some(id), false) = (d["paper"]["id"].as_str(), d["matches_label"] != false) else {
        return;
    };
    let params = json!({ "id": id, "doc_id": doc_id });
    if app.run_reporting("paper.apply", params).ok {
        app.ui.fit_pending = true;
        // The roll is the same; only its match with the label changed.
        app.ui.detected = detected(app, env);
        let name = d["paper"]["name"].as_str().unwrap_or(id);
        app.set_status(
            app.i18n
                .t_args("status-paper-applied", &[("name", Arg::Str(name))]),
            false,
        );
    }
}

/// Text for the I/O in flight: the connect first, then the scan, then a read.
pub fn busy_text(app: &LabelyApp) -> Option<String> {
    let w = &app.devices;
    if let Some(address) = w.connecting() {
        return Some(
            app.i18n
                .t_args("status-connecting", &[("address", Arg::Str(address))]),
        );
    }
    if w.scanning() {
        return Some(app.i18n.t("status-scanning"));
    }
    w.running.first().map(|r| match &r.task {
        Task::Calibrate { .. } => app.i18n.t("status-calibrating"),
        Task::SetSettings { .. } => app.i18n.t("status-saving-settings"),
        Task::Disconnect { address } => app
            .i18n
            .t_args("status-disconnecting", &[("address", Arg::Str(address))]),
        _ => app.i18n.t("status-reading-printer"),
    })
}

/// A spinner and `text`; nothing without a text.
pub fn busy_mark(ui: &mut Ui, text: Option<String>) {
    if let Some(text) = text {
        ui.add(egui::Spinner::new().size(12.0));
        ui.label(
            RichText::new(text)
                .size(11.5)
                .color(crate::theme::pal().text2),
        );
    }
}
