//! `DeviceHub` implementation: one connection (and driver) per address.
//!
//! Address schemes: `fake:<dir>[?model=<id>&delay_ms=<n>]`, `sim:[<model id>]`, `ble:<peripheral id>`,
//! `usb:<serial port>`, `tcp:<host>[:<port>]`. The last three take `?model=<id>` to name the
//! model of a printer that cannot say what it is (docs/protocol-languages.md §1); without it
//! a `ble:` printer is recognised by its name and anything else is taken for a NIIMBOT.
//!
//! On mobile, `ble:` goes through the shell's [`NativeBleHost`] ([`Hub::with_native_ble`],
//! ADR-0025) instead of btleplug.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use labely_transport::callback::{CallbackTransport, NativeBleHost};
use labely_transport::{TransportInfo, TransportKind};

use labely_core::address::{fake_dir, split_query};
use labely_core::document::MediaType;
use labely_core::services::{
    DeviceError, DeviceHub, DeviceInfo, DeviceSettings, DeviceStatus, JobControl, ModelInfo,
    PrintReport, PrintRequest, UnavailableReason,
};

use crate::driver::Driver;
use crate::fake::FakePrinter;
use crate::niimbot::NiimbotDriver;
use crate::registry::{Model, Registry};
use crate::sim::{SimConfig, Simulator};
use crate::stream::{Language, StreamDriver};
use crate::stream_sim::StreamSim;

/// Model used by `fake:` and `sim:` when none is given.
pub const DEFAULT_VIRTUAL_MODEL: &str = "niimbot.b21_pro";
/// How long a `tcp:` printer gets to accept the connection.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

struct Connection {
    driver: Box<dyn Driver>,
    info: DeviceInfo,
    /// Keeps the simulator of a `sim:` connection alive.
    _sim: Option<Box<dyn std::any::Any + Send>>,
}

/// The driver for `model` on an open transport: the stream driver for the languages it
/// speaks, NIIMBOT otherwise (which then asks the printer for its model and keeps `model`
/// as the fallback).
fn driver_for(
    transport: Box<dyn labely_transport::Transport>,
    model: Option<Model>,
) -> Box<dyn Driver> {
    match model.as_ref().and_then(Language::of) {
        Some(language) => match model {
            Some(model) => Box::new(StreamDriver::new(transport, model, language)),
            None => Box::new(NiimbotDriver::new(transport)),
        },
        None => Box::new(NiimbotDriver::new(transport).with_fallback_model(model)),
    }
}

/// An open connection and what holds it.
struct Slot {
    conn: Mutex<Connection>,
    /// A print holds `conn`. Set and cleared with `conn` locked.
    printing: AtomicBool,
}

impl Slot {
    fn new(conn: Connection) -> Self {
        Self {
            conn: Mutex::new(conn),
            printing: AtomicBool::new(false),
        }
    }
}

type Shared = Arc<Slot>;

/// How often a command looks again at a connection that another short command holds.
const TURN_POLL: Duration = Duration::from_millis(5);

/// A connection in the hub's table. What is beside the connection lock can be read while a
/// print holds it.
struct Entry {
    /// Never reused, so a late report about an earlier link does not match this one.
    id: u64,
    info: DeviceInfo,
    conn: Shared,
}

/// Close a driver that may be broken: a panic in `close` must not poison the connection
/// lock or take the caller down.
fn close_quietly(driver: &mut dyn Driver) {
    let _ = catch_unwind(AssertUnwindSafe(|| driver.close()));
}

/// The default device hub.
#[derive(Default)]
pub struct Hub {
    registry: Registry,
    conns: Mutex<BTreeMap<String, Entry>>,
    /// Id of the next connection.
    next_id: AtomicU64,
    /// Platform BLE stack; when set it replaces btleplug for `ble:` addresses and scans.
    native_ble: Option<Arc<dyn NativeBleHost>>,
    /// Addresses a `connect` is opening right now. Callers no longer queue behind one
    /// session lock, so a second connect to the same address waits here instead of opening
    /// a second link.
    opening: Mutex<BTreeMap<String, Attempt>>,
    opened: Condvar,
    /// One scan at a time: the radio is shared.
    scanning: Mutex<()>,
}

/// A `connect` in progress.
struct Attempt {
    /// Id of the connection it is opening.
    conn_id: u64,
    /// The link was reported lost before the connection was in the table.
    lost: bool,
}

/// The right to open one address; gives it back when dropped.
struct Opening<'a> {
    hub: &'a Hub,
    address: &'a str,
    conn_id: u64,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        if let Ok(mut opening) = self.hub.opening.lock() {
            opening.remove(self.address);
        }
        self.hub.opened.notify_all();
    }
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("models", &self.registry.models().len())
            .field("native_ble", &self.native_ble.is_some())
            .finish_non_exhaustive()
    }
}

fn locked<T>(m: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>, DeviceError> {
    m.lock()
        .map_err(|_| DeviceError::Other("device lock poisoned".into()))
}

fn not_connected(address: &str) -> DeviceError {
    DeviceError::Unavailable(format!("{address} is not connected; run device.connect"))
}

/// A transport that cannot be opened or scanned. Where the transport knows the cause, the
/// error keeps it as its `reason`.
fn unavailable(e: labely_transport::TransportError) -> DeviceError {
    use labely_transport::TransportError;
    let reason = match &e {
        TransportError::BluetoothOff(_) => UnavailableReason::BluetoothOff,
        TransportError::BluetoothPermission(_) => UnavailableReason::BluetoothPermission,
        TransportError::NotFound(_) => UnavailableReason::NotFound,
        _ => return DeviceError::Unavailable(e.to_string()),
    };
    DeviceError::UnavailableFor {
        reason,
        message: e.to_string(),
    }
}

/// Lock a connection for a short command: it is busy while a job prints on it, and another
/// short command (a status, a calibration) is waited for.
fn locked_unless_printing<'a>(
    slot: &'a Slot,
    address: &str,
) -> Result<std::sync::MutexGuard<'a, Connection>, DeviceError> {
    loop {
        match slot.conn.try_lock() {
            Ok(conn) => return Ok(conn),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(DeviceError::Other("device lock poisoned".into()));
            }
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        if slot.printing.load(Ordering::Acquire) {
            return Err(DeviceError::Unavailable(format!(
                "{address} is busy printing; try again when the job is done"
            )));
        }
        std::thread::sleep(TURN_POLL);
    }
}

impl Hub {
    pub fn new() -> Self {
        Self {
            registry: Registry::builtin().clone(),
            conns: Mutex::default(),
            next_id: AtomicU64::default(),
            native_ble: None,
            opening: Mutex::default(),
            opened: Condvar::new(),
            scanning: Mutex::default(),
        }
    }

    /// Wait until no other `connect` is opening `address`, then claim it.
    fn claim<'a>(&'a self, address: &'a str) -> Result<Opening<'a>, DeviceError> {
        let poisoned = || DeviceError::Other("device lock poisoned".into());
        let mut opening = locked(&self.opening)?;
        while opening.contains_key(address) {
            opening = self.opened.wait(opening).map_err(|_| poisoned())?;
        }
        let conn_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let attempt = Attempt {
            conn_id,
            lost: false,
        };
        opening.insert(address.to_owned(), attempt);
        Ok(Opening {
            hub: self,
            address,
            conn_id,
        })
    }

    /// Use the shell's BLE stack for `ble:` addresses and scans (Android, iOS).
    pub fn with_native_ble(mut self, host: Arc<dyn NativeBleHost>) -> Self {
        self.native_ble = Some(host);
        self
    }

    fn ble_prefixes(&self) -> Vec<String> {
        self.registry
            .models()
            .iter()
            .flat_map(|m| m.ble_name_prefixes.iter().cloned())
            .collect()
    }

    fn open_native_ble(
        &self,
        host: &Arc<dyn NativeBleHost>,
        address: &str,
        conn_id: u64,
        id: &str,
        model: Option<Model>,
    ) -> Result<Box<dyn Driver>, DeviceError> {
        let mut name = String::new();
        let t = CallbackTransport::connect_with(
            TransportInfo {
                kind: TransportKind::Ble,
                address: id.to_owned(),
                name: String::new(),
            },
            |sink| {
                let (link, n) = host.connect(id, address, conn_id, sink)?;
                name = n;
                Ok::<_, labely_transport::TransportError>(link)
            },
        )
        .map_err(unavailable)?;
        let model = model.or_else(|| self.registry.guess_by_name(&name).cloned());
        Ok(driver_for(Box::new(t), model))
    }

    fn scan_native_ble(
        &self,
        host: &Arc<dyn NativeBleHost>,
        timeout_ms: u64,
    ) -> Result<Vec<DeviceInfo>, DeviceError> {
        let found = host
            .scan(Duration::from_millis(timeout_ms), &self.ble_prefixes())
            .map_err(unavailable)?;
        Ok(found
            .into_iter()
            .map(|d| DeviceInfo {
                // Always `ble:`, whatever kind the shell reported, so saved addresses match.
                address: format!("ble:{}", d.info.address),
                model: self.registry.guess_by_name(&d.info.name).map(Model::info),
                name: d.info.name,
                connected: false,
                firmware: None,
                hardware: None,
                serial: None,
            })
            .collect())
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    fn model_or_default(&self, id: Option<&str>) -> Result<Model, DeviceError> {
        let id = id
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_VIRTUAL_MODEL);
        self.registry
            .by_id(id)
            .cloned()
            .ok_or_else(|| DeviceError::NotFound(format!("model '{id}' (see `labely models`)")))
    }

    /// Split `<target>[?model=<id>]` of a `ble:`, `usb:` or `tcp:` address.
    fn target_and_model<'a>(
        &self,
        address: &str,
        rest: &'a str,
    ) -> Result<(&'a str, Option<Model>), DeviceError> {
        let (target, Some(query)) = split_query(rest) else {
            return Ok((rest, None));
        };
        match query.split_once('=') {
            Some(("model", id)) if !id.is_empty() => {
                Ok((target, Some(self.model_or_default(Some(id))?)))
            }
            _ => Err(DeviceError::NotFound(format!(
                "'{address}': unknown option '{query}' (use model=)"
            ))),
        }
    }

    fn open(&self, address: &str, conn_id: u64) -> Result<Connection, DeviceError> {
        let (scheme, rest) = address
            .split_once(':')
            .ok_or_else(|| DeviceError::NotFound(format!("'{address}': expected scheme:target")))?;
        type Sim = Option<Box<dyn std::any::Any + Send>>;
        let (mut driver, sim): (Box<dyn Driver>, Sim) = match scheme {
            "fake" => {
                let query = split_query(rest).1.unwrap_or("");
                let mut model_id = None;
                let mut delay_ms = 0u64;
                for pair in query.split('&').filter(|p| !p.is_empty()) {
                    match pair.split_once('=') {
                        Some(("model", v)) => model_id = Some(v),
                        Some(("delay_ms", v)) => {
                            delay_ms = v.parse().map_err(|_| {
                                DeviceError::NotFound(format!("'{address}': bad delay_ms"))
                            })?;
                        }
                        _ => {
                            return Err(DeviceError::NotFound(format!(
                                "'{address}': unknown option '{pair}' (use model=, delay_ms=)"
                            )));
                        }
                    }
                }
                let model = self.model_or_default(model_id)?;
                let fake = FakePrinter::new(fake_dir(rest), model)
                    .with_page_delay(std::time::Duration::from_millis(delay_ms.min(10_000)));
                (Box::new(fake), None)
            }
            "sim" => {
                let model = self.model_or_default(Some(rest))?;
                match StreamSim::start(&model) {
                    Some((sim, transport)) => (
                        driver_for(Box::new(transport), Some(model)),
                        Some(Box::new(sim)),
                    ),
                    None => {
                        // The model's own firmware and quirks, not the B21 Pro's (issue #88).
                        // The B21 Pro keeps its captured config, which carries the RFID
                        // label and serial `sim:niimbot.b21_pro` reports.
                        let cfg = if model.id == "niimbot.b21_pro" {
                            SimConfig::b21_pro()
                        } else {
                            SimConfig::for_model(&model)
                        };
                        let (sim, transport) = Simulator::start(cfg);
                        (
                            Box::new(NiimbotDriver::new(Box::new(transport))),
                            Some(Box::new(sim)),
                        )
                    }
                }
            }
            "ble" => {
                let (id, model) = self.target_and_model(address, rest)?;
                match &self.native_ble {
                    Some(host) => (
                        self.open_native_ble(host, address, conn_id, id, model)?,
                        None,
                    ),
                    None => (self.open_ble(id, model)?, None),
                }
            }
            "usb" => {
                let (port, model) = self.target_and_model(address, rest)?;
                (self.open_serial(port, model)?, None)
            }
            "tcp" => {
                let (host, model) = self.target_and_model(address, rest)?;
                let t =
                    labely_transport::tcp::open(host, TCP_CONNECT_TIMEOUT).map_err(unavailable)?;
                (driver_for(Box::new(t), model), None)
            }
            other => {
                return Err(DeviceError::NotFound(format!(
                    "unknown scheme '{other}' (use fake:, sim:, ble:, usb:, tcp:)"
                )));
            }
        };
        let id = match driver.connect() {
            Ok(id) => id,
            Err(e) => {
                // Free the link: a printer that failed the handshake must not stay occupied.
                driver.close();
                return Err(e);
            }
        };
        let info = DeviceInfo {
            address: address.to_owned(),
            name: id.name,
            connected: true,
            model: id.model.map(|m| m.info()),
            firmware: id.firmware,
            hardware: id.hardware,
            serial: id.serial,
        };
        Ok(Connection {
            driver,
            info,
            _sim: sim,
        })
    }

    #[cfg(feature = "ble")]
    fn open_ble(&self, id: &str, model: Option<Model>) -> Result<Box<dyn Driver>, DeviceError> {
        let t = labely_transport::ble::open(id, Duration::from_secs(15)).map_err(unavailable)?;
        let model = model.or_else(|| {
            self.registry
                .guess_by_name(&labely_transport::Transport::info(&t).name)
                .cloned()
        });
        Ok(driver_for(Box::new(t), model))
    }

    #[cfg(not(feature = "ble"))]
    fn open_ble(&self, _id: &str, _model: Option<Model>) -> Result<Box<dyn Driver>, DeviceError> {
        Err(DeviceError::Unavailable(
            "built without Bluetooth support (feature `ble`)".into(),
        ))
    }

    #[cfg(feature = "serial")]
    fn open_serial(
        &self,
        path: &str,
        model: Option<Model>,
    ) -> Result<Box<dyn Driver>, DeviceError> {
        let t = labely_transport::serial::open(path, labely_transport::serial::DEFAULT_BAUD)
            .map_err(unavailable)?;
        Ok(driver_for(Box::new(t), model))
    }

    #[cfg(not(feature = "serial"))]
    fn open_serial(
        &self,
        _path: &str,
        _model: Option<Model>,
    ) -> Result<Box<dyn Driver>, DeviceError> {
        Err(DeviceError::Unavailable(
            "built without USB serial support (feature `serial`)".into(),
        ))
    }

    fn conn(&self, address: &str) -> Result<Shared, DeviceError> {
        locked(&self.conns)?
            .get(address)
            .map(|e| e.conn.clone())
            .ok_or_else(|| not_connected(address))
    }

    /// Whether `slot` is still the connection of `address`.
    fn is_current(&self, address: &str, slot: &Shared) -> bool {
        self.conns.lock().is_ok_and(|conns| {
            conns
                .get(address)
                .is_some_and(|e| Arc::ptr_eq(&e.conn, slot))
        })
    }

    /// Take the closed `slot` out of the table, but not a newer connection that took the
    /// address in the meantime.
    fn forget(&self, address: &str, slot: &Shared) {
        if let Ok(mut conns) = self.conns.lock()
            && conns
                .get(address)
                .is_some_and(|cur| Arc::ptr_eq(&cur.conn, slot))
        {
            conns.remove(address);
        }
    }

    /// Run `f` on the driver of `address`. `print` waits for a running print instead of
    /// reporting the printer busy. A connection whose link turns out to have dropped is
    /// closed and forgotten, so the next `connect` opens a new link. So is one whose driver
    /// panicked: the panic becomes an error, the connection lock is not poisoned and the
    /// driver, whose state is unknown, is not used again.
    fn with_driver<T>(
        &self,
        address: &str,
        print: bool,
        f: impl FnOnce(&mut dyn Driver) -> Result<T, DeviceError>,
    ) -> Result<T, DeviceError> {
        let c = self.conn(address)?;
        let mut conn = if print {
            locked(&c.conn)?
        } else {
            locked_unless_printing(&c, address)?
        };
        // Closed while this command waited for its turn.
        if !self.is_current(address, &c) {
            return Err(not_connected(address));
        }
        c.printing.store(print, Ordering::Release);
        let (result, panicked) = match catch_unwind(AssertUnwindSafe(|| f(conn.driver.as_mut()))) {
            Ok(result) => (result, false),
            Err(payload) => (Err(DeviceError::from_panic(payload.as_ref())), true),
        };
        c.printing.store(false, Ordering::Release);
        if panicked || matches!(result, Err(DeviceError::Disconnected)) {
            close_quietly(conn.driver.as_mut());
            drop(conn);
            self.forget(address, &c);
        }
        result
    }
}

impl DeviceHub for Hub {
    fn models(&self) -> Vec<ModelInfo> {
        self.registry.models().iter().map(Model::info).collect()
    }

    fn scan(&self, timeout_ms: u64) -> Result<Vec<DeviceInfo>, DeviceError> {
        #[allow(unused_mut)]
        let mut out: Vec<DeviceInfo> = Vec::new();
        let _ = timeout_ms;
        // The lock guards nothing but the turn, so a scan that panicked does not end scanning.
        let _one_scan = self
            .scanning
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(host) = &self.native_ble {
            out = self.scan_native_ble(host, timeout_ms)?;
        }
        #[cfg(feature = "ble")]
        if self.native_ble.is_none() {
            let prefixes = self.ble_prefixes();
            let prefixes: Vec<&str> = prefixes.iter().map(String::as_str).collect();
            let found = labely_transport::ble::scan(
                std::time::Duration::from_millis(timeout_ms),
                &prefixes,
            )
            .map_err(unavailable)?;
            for d in found {
                let model = self.registry.guess_by_name(&d.info.name).map(Model::info);
                out.push(DeviceInfo {
                    address: d.info.uri(),
                    name: d.info.name,
                    connected: false,
                    model,
                    firmware: None,
                    hardware: None,
                    serial: None,
                });
            }
        }
        out.extend(self.usb_ports());
        let conns = locked(&self.conns)?;
        for d in &mut out {
            d.connected = conns.contains_key(&d.address);
        }
        Ok(out)
    }

    #[cfg(feature = "serial")]
    fn usb_ports(&self) -> Vec<DeviceInfo> {
        labely_transport::serial::list()
            .unwrap_or_default()
            .into_iter()
            .map(|d| DeviceInfo {
                address: d.info.uri(),
                name: d.info.name,
                connected: false,
                model: None,
                firmware: None,
                hardware: None,
                serial: None,
            })
            .collect()
    }

    fn connected(&self) -> Vec<DeviceInfo> {
        let Ok(conns) = self.conns.lock() else {
            return Vec::new();
        };
        conns.values().map(|e| e.info.clone()).collect()
    }

    fn connect(&self, address: &str) -> Result<DeviceInfo, DeviceError> {
        // A connect that waited here finds the connection the first one made.
        let turn = self.claim(address)?;
        if let Some(e) = locked(&self.conns)?.get(address) {
            return Ok(e.info.clone());
        }
        let mut conn = self.open(address, turn.conn_id)?;
        {
            // Held over the insert: `evict` finds either the attempt or the connection.
            let opening = locked(&self.opening)?;
            if !opening.get(address).is_some_and(|a| a.lost) {
                let info = conn.info.clone();
                locked(&self.conns)?.insert(
                    address.to_owned(),
                    Entry {
                        id: turn.conn_id,
                        info: info.clone(),
                        conn: Arc::new(Slot::new(conn)),
                    },
                );
                return Ok(info);
            }
        }
        close_quietly(conn.driver.as_mut());
        Err(DeviceError::Disconnected)
    }

    fn disconnect(&self, address: &str) -> Result<(), DeviceError> {
        let c = self.conn(address)?;
        let mut conn = locked_unless_printing(&c, address)?;
        if !self.is_current(address, &c) {
            return Err(not_connected(address));
        }
        close_quietly(conn.driver.as_mut());
        // The link may have been reported lost and replaced during the close.
        self.forget(address, &c);
        Ok(())
    }

    fn evict(&self, address: &str, conn_id: u64) -> bool {
        let removed = {
            let mut opening = self.opening.lock();
            let removed = match self.conns.lock() {
                Ok(conns) if conns.get(address).is_some_and(|e| e.id != conn_id) => return false,
                Ok(mut conns) => conns.remove(address),
                Err(_) => None,
            };
            // Still being opened: the handshake may be over, so `connect` must be told. A
            // newer connection being opened is not lost either.
            if removed.is_none()
                && let Ok(opening) = &mut opening
                && let Some(attempt) = opening.get_mut(address)
            {
                if attempt.conn_id == conn_id {
                    attempt.lost = true;
                }
                return false;
            }
            removed
        };
        // A print holding the connection fails on the dead link and closes it itself.
        if let Some(e) = removed
            && let Ok(mut conn) = e.conn.conn.try_lock()
        {
            close_quietly(conn.driver.as_mut());
        }
        true
    }

    fn status(&self, address: &str) -> Result<DeviceStatus, DeviceError> {
        self.with_driver(address, false, |d| d.status())
    }

    fn print(
        &self,
        address: &str,
        job: PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError> {
        self.with_driver(address, true, |d| d.print(&job, control))
    }

    fn calibrate(&self, address: &str, media: MediaType) -> Result<(), DeviceError> {
        self.with_driver(address, false, |d| d.calibrate(media))
    }

    fn settings(&self, address: &str) -> Result<DeviceSettings, DeviceError> {
        self.with_driver(address, false, |d| d.settings())
    }

    fn set_settings(
        &self,
        address: &str,
        patch: &DeviceSettings,
    ) -> Result<DeviceSettings, DeviceError> {
        self.with_driver(address, false, |d| {
            d.set_settings(patch)?;
            d.settings()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::Identity;

    const ADDRESS: &str = "test:broken";

    /// A driver with a bug: `print` and `status` panic, and so does `close` when asked to.
    struct Broken {
        close_panics: bool,
    }

    impl Driver for Broken {
        fn connect(&mut self) -> Result<Identity, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }

        fn status(&mut self) -> Result<DeviceStatus, DeviceError> {
            panic!("status bug")
        }

        fn print(&mut self, _: &PrintRequest, _: &JobControl) -> Result<PrintReport, DeviceError> {
            panic!("index out of bounds")
        }

        fn close(&mut self) {
            assert!(!self.close_panics, "close bug");
        }
    }

    fn hub_with_broken(close_panics: bool) -> Hub {
        let hub = Hub::new();
        let broken = entry(0, Box::new(Broken { close_panics }));
        hub.conns.lock().unwrap().insert(ADDRESS.to_owned(), broken);
        hub
    }

    fn request() -> PrintRequest {
        PrintRequest {
            pages: Arc::new(labely_core::services::MemoryPages::new(
                vec![labely_core::Bitmap1::new(96, 96)],
                labely_core::services::PagePlanes::None,
            )),
            copies: 1,
            density: 3,
            media: MediaType::Gap,
            cut: None,
        }
    }

    #[test]
    fn a_driver_panic_is_an_error_and_the_connection_is_forgotten() {
        for close_panics in [false, true] {
            let hub = hub_with_broken(close_panics);
            let e = hub
                .print(ADDRESS, request(), &JobControl::new())
                .unwrap_err();
            assert_eq!(
                e,
                DeviceError::Other("the printer driver panicked: index out of bounds".into())
            );
            // The broken driver is gone and no lock is poisoned: the hub says "not
            // connected" and still connects and prints elsewhere.
            assert!(hub.connected().is_empty());
            assert!(matches!(
                hub.status(ADDRESS),
                Err(DeviceError::Unavailable(_))
            ));
            let dir = tempfile::tempdir().unwrap();
            let fake = format!("fake:{}", dir.path().display());
            hub.connect(&fake).unwrap();
            let report = hub.print(&fake, request(), &JobControl::new()).unwrap();
            assert_eq!(report.pages_printed, 1);
        }
    }

    #[test]
    fn a_panic_outside_print_is_caught_too() {
        let hub = hub_with_broken(false);
        let e = hub.status(ADDRESS).unwrap_err();
        assert_eq!(
            e,
            DeviceError::Other("the printer driver panicked: status bug".into())
        );
        assert!(hub.connected().is_empty());

        // A `close` that panics does not stop a disconnect or poison the hub.
        let hub = hub_with_broken(true);
        hub.disconnect(ADDRESS).unwrap();
        assert!(hub.connected().is_empty());
    }

    fn entry(id: u64, driver: Box<dyn Driver>) -> Entry {
        let info = DeviceInfo {
            address: ADDRESS.to_owned(),
            name: "Test".to_owned(),
            connected: true,
            model: None,
            firmware: None,
            hardware: None,
            serial: None,
        };
        let conn = Connection {
            driver,
            info: info.clone(),
            _sim: None,
        };
        Entry {
            id,
            info,
            conn: Arc::new(Slot::new(conn)),
        }
    }

    /// Its link is reported lost and the printer reconnects while `close` runs.
    struct Replaced(std::sync::Weak<Hub>);

    impl Driver for Replaced {
        fn connect(&mut self) -> Result<Identity, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }

        fn status(&mut self) -> Result<DeviceStatus, DeviceError> {
            Err(DeviceError::Disconnected)
        }

        fn print(&mut self, _: &PrintRequest, _: &JobControl) -> Result<PrintReport, DeviceError> {
            Err(DeviceError::Disconnected)
        }

        fn close(&mut self) {
            let hub = self.0.upgrade().unwrap();
            assert!(hub.evict(ADDRESS, 1));
            let newer = entry(
                2,
                Box::new(Broken {
                    close_panics: false,
                }),
            );
            hub.conns.lock().unwrap().insert(ADDRESS.to_owned(), newer);
        }
    }

    /// Issue #270: a disconnect forgets the connection it closed, not its successor.
    #[test]
    fn disconnect_leaves_a_newer_connection_alone() {
        let hub = Arc::new(Hub::new());
        let old = entry(1, Box::new(Replaced(Arc::downgrade(&hub))));
        hub.conns.lock().unwrap().insert(ADDRESS.to_owned(), old);
        hub.disconnect(ADDRESS).unwrap();
        assert_eq!(hub.conns.lock().unwrap().get(ADDRESS).unwrap().id, 2);
    }

    /// A native BLE stack whose first link is reported lost while the hub still opens it.
    #[derive(Default)]
    struct DropsWhileOpening {
        hub: Mutex<std::sync::Weak<Hub>>,
        connects: AtomicU64,
        closes: Arc<AtomicU64>,
    }

    struct CountedLink(Arc<AtomicU64>);

    impl labely_transport::callback::NativeLink for CountedLink {
        fn write(&self, _: Vec<u8>) -> Result<(), String> {
            Ok(())
        }
        fn mtu(&self) -> u32 {
            20
        }
        fn close(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl NativeBleHost for DropsWhileOpening {
        fn scan(
            &self,
            _: Duration,
            _: &[String],
        ) -> Result<Vec<labely_transport::Discovered>, labely_transport::TransportError> {
            Ok(Vec::new())
        }

        fn connect(
            &self,
            _: &str,
            hub_address: &str,
            conn_id: u64,
            _: labely_transport::callback::NotifySink,
        ) -> Result<
            (Arc<dyn labely_transport::callback::NativeLink>, String),
            labely_transport::TransportError,
        > {
            if self.connects.fetch_add(1, Ordering::Relaxed) == 0 {
                let hub = self.hub.lock().unwrap().upgrade().unwrap();
                // Not a lost connection: the connect itself will fail.
                assert!(!hub.evict(hub_address, conn_id));
            }
            Ok((
                Arc::new(CountedLink(Arc::clone(&self.closes))),
                String::new(),
            ))
        }
    }

    /// Issue #270: a link that drops after the handshake, but before the connection is in the
    /// table, fails the connect instead of leaving a dead connection there.
    #[test]
    fn a_link_lost_while_it_is_opened_is_not_stored() {
        let host = Arc::new(DropsWhileOpening::default());
        let hub = Arc::new(Hub::new().with_native_ble(host.clone()));
        *host.hub.lock().unwrap() = Arc::downgrade(&hub);
        // This driver sends nothing on connect, so it cannot notice the drop itself.
        let address = "ble:X?model=phomemo.m02";
        assert_eq!(hub.connect(address).unwrap_err(), DeviceError::Disconnected);
        assert!(hub.connected().is_empty());
        assert_eq!(host.closes.load(Ordering::Relaxed), 1);

        hub.connect(address).unwrap();
        assert_eq!(hub.connected().len(), 1);
        assert_eq!(host.closes.load(Ordering::Relaxed), 1);
    }

    /// A native BLE stack whose first link is reported lost while the printer reconnects.
    #[derive(Default)]
    struct LateLossOnReconnect {
        hub: Mutex<std::sync::Weak<Hub>>,
        first: AtomicU64,
        evicted: Mutex<Option<bool>>,
    }

    impl NativeBleHost for LateLossOnReconnect {
        fn scan(
            &self,
            _: Duration,
            _: &[String],
        ) -> Result<Vec<labely_transport::Discovered>, labely_transport::TransportError> {
            Ok(Vec::new())
        }

        fn connect(
            &self,
            _: &str,
            hub_address: &str,
            conn_id: u64,
            _: labely_transport::callback::NotifySink,
        ) -> Result<
            (Arc<dyn labely_transport::callback::NativeLink>, String),
            labely_transport::TransportError,
        > {
            let first = self.first.load(Ordering::Relaxed);
            if first == 0 {
                self.first.store(conn_id + 1, Ordering::Relaxed);
            } else {
                let hub = self.hub.lock().unwrap().upgrade().unwrap();
                *self.evicted.lock().unwrap() = Some(hub.evict(hub_address, first - 1));
            }
            Ok((
                Arc::new(CountedLink(Arc::new(AtomicU64::new(0)))),
                String::new(),
            ))
        }
    }

    /// Issue #368: the loss of an old link, reported while the printer is being connected
    /// again, neither reports the address lost nor fails the new connection.
    #[test]
    fn a_late_loss_leaves_a_connection_being_opened_alone() {
        let host = Arc::new(LateLossOnReconnect::default());
        let hub = Arc::new(Hub::new().with_native_ble(host.clone()));
        *host.hub.lock().unwrap() = Arc::downgrade(&hub);
        let address = "ble:X?model=phomemo.m02";
        hub.connect(address).unwrap();
        hub.disconnect(address).unwrap();

        hub.connect(address).unwrap();
        assert_eq!(*host.evicted.lock().unwrap(), Some(false));
        assert_eq!(hub.connected().len(), 1);
    }

    /// Commands on one printer no longer queue behind the session lock (#255), so they take
    /// turns here instead of failing with "busy printing".
    #[test]
    fn short_commands_on_one_printer_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Hub::new();
        let fake = format!("fake:{}", dir.path().display());
        hub.connect(&fake).unwrap();
        let slot = hub.conn(&fake).unwrap();

        // Another command holds the connection: a status waits for it.
        std::thread::scope(|s| {
            let held = slot.conn.lock().unwrap();
            let status = s.spawn(|| hub.status(&fake));
            std::thread::sleep(Duration::from_millis(50));
            assert!(!status.is_finished(), "the status waits for its turn");
            drop(held);
            status.join().unwrap().unwrap();
        });

        // The connection is closed while a status waits: the closed driver is not used.
        std::thread::scope(|s| {
            let held = slot.conn.lock().unwrap();
            let status = s.spawn(|| hub.status(&fake));
            std::thread::sleep(Duration::from_millis(50));
            hub.conns.lock().unwrap().remove(&fake);
            drop(held);
            assert_eq!(status.join().unwrap().unwrap_err(), not_connected(&fake));
        });
    }
}
