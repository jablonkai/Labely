//! `LabelyEngine` end to end, with a Rust stand-in for the shell's BLE stack that talks to the
//! printer simulator.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use labely_ffi::{
    BleDevice, BleError, BleNotifySink, DeviceEvents, EngineConfig, EngineError, LabelyEngine,
    NativeBle, NativeBleLink,
};
use labely_printers::sim::{SimConfig, Simulator};
use labely_transport::Transport;
use labely_transport::memory::MemoryTransport;
use serde_json::{Value, json};

/// Plays the Kotlin/Swift side: one B21 Pro at `AA:BB`, a fresh simulator per connect.
#[derive(Default)]
struct ShellBle {
    sims: Mutex<Vec<Simulator>>,
    connects: Mutex<Vec<String>>,
    /// `open` flag of each link; clearing one drops the link as walking out of range does.
    links: Mutex<Vec<Arc<AtomicBool>>>,
    /// Sink of each connect, to report a drop late.
    sinks: Mutex<Vec<Arc<BleNotifySink>>>,
    gate: Arc<Gate>,
}

/// Blocks the callbacks into the shell, as a scan or a slow printer does.
#[derive(Default)]
struct Gate {
    hold: AtomicBool,
    /// Callbacks blocked by `hold` right now.
    held: AtomicUsize,
}

impl Gate {
    fn pass(&self) {
        if !self.hold.load(Ordering::Acquire) {
            return;
        }
        self.held.fetch_add(1, Ordering::AcqRel);
        while self.hold.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.held.fetch_sub(1, Ordering::AcqRel);
    }

    /// Wait (up to 5 s) until a callback is blocked by `hold`.
    fn wait_held(&self) -> bool {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < until {
            if self.held.load(Ordering::Acquire) > 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }
}

struct ShellLink {
    gate: Arc<Gate>,
    t: Arc<Mutex<MemoryTransport>>,
    open: Arc<AtomicBool>,
}

impl NativeBleLink for ShellLink {
    fn write(&self, bytes: Vec<u8>) -> Result<(), BleError> {
        assert!(
            bytes.len() <= 20,
            "chunk of {} bytes over the MTU",
            bytes.len()
        );
        self.gate.pass();
        self.t
            .lock()
            .unwrap()
            .send(&bytes)
            .map_err(|e| BleError::Failed {
                detail: e.to_string(),
            })
    }
    fn mtu(&self) -> u32 {
        20
    }
    fn name(&self) -> String {
        "B21_Pro-1234".into()
    }
    fn disconnect(&self) {
        self.gate.pass();
        self.open.store(false, Ordering::Release);
    }
}

impl NativeBle for ShellBle {
    fn scan(
        &self,
        _timeout_ms: u64,
        name_prefixes: Vec<String>,
    ) -> Result<Vec<BleDevice>, BleError> {
        assert!(
            name_prefixes.iter().any(|p| p == "B21"),
            "{name_prefixes:?}"
        );
        self.gate.pass();
        Ok(vec![BleDevice {
            id: "AA:BB".into(),
            name: "B21_Pro-1234".into(),
            rssi: Some(-60),
        }])
    }

    fn connect(
        &self,
        id: String,
        sink: Arc<BleNotifySink>,
    ) -> Result<Arc<dyn NativeBleLink>, BleError> {
        self.connects.lock().unwrap().push(id.clone());
        self.sinks.lock().unwrap().push(Arc::clone(&sink));
        self.gate.pass();
        match id.as_str() {
            "AA:BB" => {}
            // The link drops before the shell has handed it over.
            "DROPPED" => sink.disconnected(),
            "OFF" => {
                return Err(BleError::PoweredOff {
                    detail: "Bluetooth is off".into(),
                });
            }
            "DENIED" => {
                return Err(BleError::PermissionDenied {
                    detail: "Bluetooth permission not granted".into(),
                });
            }
            // The shell's own cleanup reports the drop before connect fails.
            "DROPS" => {
                sink.disconnected();
                return Err(BleError::Failed {
                    detail: "connect timed out".into(),
                });
            }
            "BROKEN" => {
                return Err(BleError::Unavailable {
                    detail: "no Bluetooth on this device".into(),
                });
            }
            _ => return Err(BleError::NotFound { detail: id }),
        }
        let (sim, t) = Simulator::start(SimConfig::b21_pro());
        self.sims.lock().unwrap().push(sim);
        let t = Arc::new(Mutex::new(t));
        let open = Arc::new(AtomicBool::new(true));
        self.links.lock().unwrap().push(Arc::clone(&open));
        let (t2, open2) = (Arc::clone(&t), Arc::clone(&open));
        std::thread::spawn(move || {
            while open2.load(Ordering::Acquire) {
                // Poll without blocking: holding the lock while waiting starves the
                // writer on platforms whose mutex is not fair (Linux).
                let got = t2.lock().unwrap().recv(Duration::ZERO);
                match got {
                    Ok(Some(b)) => sink.push(b),
                    Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                    Err(_) => break,
                }
            }
            sink.disconnected();
        });
        Ok(Arc::new(ShellLink {
            gate: Arc::clone(&self.gate),
            t,
            open,
        }))
    }
}

fn engine(ble: Option<Arc<dyn NativeBle>>, dir: &std::path::Path) -> Arc<LabelyEngine> {
    LabelyEngine::new(
        EngineConfig {
            data_dir: dir.display().to_string(),
            file_roots: vec![],
            allow_print: true,
        },
        ble,
    )
}

fn run(e: &LabelyEngine, id: &str, params: Value) -> Value {
    let out: Value = serde_json::from_str(&e.execute(id.into(), params.to_string())).unwrap();
    assert_eq!(out["ok"], true, "{id}: {out}");
    out["result"].clone()
}

#[test]
fn prints_over_native_ble() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());

    run(
        &e,
        "doc.new",
        json!({"width_mm": 20, "height_mm": 8, "printer_model": "niimbot.b21_pro"}),
    );
    run(
        &e,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 18, "height_mm": 6, "text": "Hi"}),
    );
    let png = e.render_png(None, 203, 0).unwrap();
    assert_eq!(&png[1..4], b"PNG");

    let found = run(&e, "device.scan", json!({"timeout_ms": 50}));
    assert_eq!(found["devices"][0]["address"], "ble:AA:BB", "{found}");
    assert_eq!(found["devices"][0]["model"]["id"], "niimbot.b21_pro");

    let dev = run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    assert_eq!(dev["serial"], "SIM0000001", "{dev}");
    let job = run(&e, "print.submit", json!({"address": "ble:AA:BB"}));
    assert_eq!(job["state"], "done", "{job}");

    let sims = ble.sims.lock().unwrap();
    assert_eq!(sims[0].log().pages.len(), 1);
    drop(sims);
    run(&e, "device.disconnect", json!({"address": "ble:AA:BB"}));
}

/// A continuous label fitted to its content (ADR-0050): the driver sends each record's page
/// at its own length, the one the preview shows.
#[test]
fn fitted_lengths_reach_the_printer() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    run(
        &e,
        "doc.new",
        json!({"width_mm": 20, "height_mm": 40, "media": "continuous", "printer_model": "niimbot.b21_pro"}),
    );
    run(
        &e,
        "data.attach_csv",
        json!({"text": "name;note\nAda;fragile\nBob;\n"}),
    );
    run(
        &e,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 18, "height_mm": 6, "text": "{{name}}"}),
    );
    let note = run(
        &e,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 20, "width_mm": 18, "height_mm": 6, "text": "{{note}}"}),
    );
    run(
        &e,
        "element.set_props",
        json!({"id": note["id"], "props": {"hide_when_empty": true}}),
    );
    let fixed = run(&e, "render.preview", json!({"record": 2}))["height_dots"].clone();
    run(&e, "doc.set_label", json!({"fit_length": true}));
    let rows: Vec<u64> = [1, 2]
        .iter()
        .map(|r| {
            run(&e, "render.preview", json!({"record": r}))["height_dots"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert!(
        rows[1] < rows[0] && rows[0] < fixed.as_u64().unwrap(),
        "{rows:?} {fixed}"
    );

    run(&e, "device.scan", json!({"timeout_ms": 50}));
    run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    let job = run(&e, "print.submit", json!({"address": "ble:AA:BB"}));
    assert_eq!(job["state"], "done", "{job}");
    let sims = ble.sims.lock().unwrap();
    let log = sims[0].log();
    let sent: Vec<u64> = log.pages.iter().map(|p| u64::from(p.0.height())).collect();
    assert_eq!(sent, rows);
    drop(sims);
    run(&e, "device.disconnect", json!({"address": "ble:AA:BB"}));
}

/// Edits and renders on another thread are served while a printer command is in flight,
/// and two connects to one address open one link.
#[test]
fn printer_commands_do_not_block_edits_and_renders() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    run(
        &e,
        "doc.new",
        json!({"width_mm": 20, "height_mm": 8, "printer_model": "niimbot.b21_pro"}),
    );
    // Fails instead of hanging when the engine is locked.
    let edit_and_render = |what: &str| {
        let (tx, rx) = std::sync::mpsc::channel();
        let e2 = Arc::clone(&e);
        std::thread::spawn(move || {
            let rect = json!({"x_mm": 1, "y_mm": 1, "width_mm": 3, "height_mm": 3});
            run(&e2, "element.add_rect", rect);
            let _ = tx.send(e2.render_png(None, 203, 0).unwrap());
        });
        let png = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("an edit and a render are served during {what}"));
        assert_eq!(&png[1..4], b"PNG");
    };
    let start = |id: &'static str, params: Value| {
        let e2 = Arc::clone(&e);
        std::thread::spawn(move || run(&e2, id, params))
    };

    ble.gate.hold.store(true, Ordering::Release);
    let scan = start("device.scan", json!({"timeout_ms": 50}));
    assert!(ble.gate.wait_held(), "the scan reached the shell");
    edit_and_render("a scan");
    ble.gate.hold.store(false, Ordering::Release);
    assert_eq!(scan.join().unwrap()["devices"][0]["address"], "ble:AA:BB");

    ble.gate.hold.store(true, Ordering::Release);
    let first = start("device.connect", json!({"address": "ble:AA:BB"}));
    let second = start("device.connect", json!({"address": "ble:AA:BB"}));
    assert!(ble.gate.wait_held(), "a connect reached the shell");
    edit_and_render("a connect");
    // Time for the second connect to reach the hub: it must wait there for the first.
    std::thread::sleep(Duration::from_millis(50));
    ble.gate.hold.store(false, Ordering::Release);
    assert_eq!(first.join().unwrap()["serial"], "SIM0000001");
    assert_eq!(second.join().unwrap()["serial"], "SIM0000001");
    assert_eq!(ble.connects.lock().unwrap().len(), 1, "one link was opened");

    for (id, params) in [
        ("device.status", json!({})),
        ("paper.detect", json!({})),
        ("device.calibrate", json!({})),
        ("device.settings", json!({})),
        ("device.set_settings", json!({"auto_off_level": 3})),
        ("device.disconnect", json!({})),
    ] {
        ble.gate.hold.store(true, Ordering::Release);
        let io = start(id, params);
        assert!(ble.gate.wait_held(), "{id} reached the shell");
        edit_and_render(id);
        ble.gate.hold.store(false, Ordering::Release);
        assert_eq!(io.join().unwrap()["address"], "ble:AA:BB", "{id}");
    }
}

#[test]
fn errors_come_back_as_envelopes() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());

    let bad: Value = serde_json::from_str(&e.execute("doc.new".into(), "[1]".into())).unwrap();
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["error"]["code"], "bad_params", "{bad}");
    let bad: Value = serde_json::from_str(&e.execute("doc.new".into(), "{".into())).unwrap();
    assert_eq!(bad["error"]["code"], "bad_params");
    let unknown: Value = serde_json::from_str(&e.execute("no.such".into(), "".into())).unwrap();
    assert_eq!(unknown["ok"], false);

    let fail: Value = serde_json::from_str(&e.execute(
        "device.connect".into(),
        json!({"address": "ble:CC:DD"}).to_string(),
    ))
    .unwrap();
    assert_eq!(fail["ok"], false, "{fail}");
    assert!(
        fail["error"]["message"].as_str().unwrap().contains("CC:DD"),
        "{fail}"
    );
    assert_eq!(fail["error"]["code"], "device_unavailable");
    assert_eq!(fail["error"]["reason"], "not_found", "{fail}");
    assert_eq!(*ble.connects.lock().unwrap(), vec!["CC:DD".to_string()]);

    // What the shell says about Bluetooth reaches the envelope as the error's reason.
    for (id, reason) in [
        ("OFF", json!("bluetooth_off")),
        ("DENIED", json!("bluetooth_permission")),
        ("BROKEN", Value::Null),
    ] {
        let fail: Value = serde_json::from_str(&e.execute(
            "device.connect".into(),
            json!({"address": format!("ble:{id}")}).to_string(),
        ))
        .unwrap();
        assert_eq!(fail["error"]["code"], "device_unavailable", "{fail}");
        assert_eq!(fail["error"]["reason"], reason, "{fail}");
    }

    // The typed helpers carry the reason too; this failure has none.
    let EngineError::Command { code, reason, .. } = e.render_png(None, 203, 0).unwrap_err();
    assert_eq!(code, "no_document");
    assert_eq!(reason, None);
}

#[test]
fn policy_limits_files_and_printing() {
    let dir = tempfile::tempdir().unwrap();
    let e = LabelyEngine::new(
        EngineConfig {
            data_dir: dir.path().display().to_string(),
            file_roots: vec![],
            allow_print: false,
        },
        None,
    );
    run(&e, "doc.new", json!({"width_mm": 20, "height_mm": 8}));
    let inside = dir.path().join("a.labely");
    run(
        &e,
        "doc.save",
        json!({"path": inside.display().to_string()}),
    );
    assert!(inside.exists());

    let outside: Value = serde_json::from_str(&e.execute(
        "doc.save".into(),
        json!({"path": "/etc/labely.labely"}).to_string(),
    ))
    .unwrap();
    assert_eq!(outside["error"]["code"], "forbidden", "{outside}");

    let addr = format!("fake:{}", dir.path().join("out").display());
    run(&e, "device.connect", json!({"address": addr}));
    let print: Value = serde_json::from_str(
        &e.execute("print.submit".into(), json!({"address": addr}).to_string()),
    )
    .unwrap();
    assert_eq!(print["error"]["code"], "forbidden", "{print}");
    e.set_allow_print(true);
    run(&e, "print.submit", json!({"address": addr}));

    let cat: Value = serde_json::from_str(&e.commands_json()).unwrap();
    assert!(
        cat["result"]["commands"].as_array().unwrap().len() > 50,
        "{cat}"
    );
    assert_eq!(e.api_version(), labely_core::API_VERSION);
}

/// Plays the shell's event listener. It calls back into the engine, as a UI refresh would.
struct Recorder {
    engine: Mutex<std::sync::Weak<LabelyEngine>>,
    tx: Mutex<std::sync::mpsc::Sender<(String, Value)>>,
}

impl DeviceEvents for Recorder {
    fn job_changed(&self, job_json: String) {
        if let Some(e) = self.engine.lock().unwrap().upgrade() {
            let id: Value = serde_json::from_str(&job_json).unwrap();
            run(&e, "job.get", json!({"id": id["id"]}));
        }
        let v = serde_json::from_str(&job_json).unwrap();
        let _ = self.tx.lock().unwrap().send(("job".into(), v));
    }
    fn device_changed(&self, event_json: String) {
        let v = serde_json::from_str(&event_json).unwrap();
        let _ = self.tx.lock().unwrap().send(("device".into(), v));
    }
}

fn listen(e: &Arc<LabelyEngine>) -> std::sync::mpsc::Receiver<(String, Value)> {
    let (tx, rx) = std::sync::mpsc::channel();
    e.set_events(Some(Arc::new(Recorder {
        engine: Mutex::new(Arc::downgrade(e)),
        tx: Mutex::new(tx),
    })));
    rx
}

/// Next event of `kind`, skipping the others.
fn next(rx: &std::sync::mpsc::Receiver<(String, Value)>, kind: &str) -> Value {
    loop {
        let (k, v) = rx.recv_timeout(Duration::from_secs(10)).expect("no event");
        if k == kind {
            return v;
        }
    }
}

#[test]
fn pushes_job_and_device_events() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    let rx = listen(&e);

    run(
        &e,
        "doc.new",
        json!({"width_mm": 20, "height_mm": 8, "printer_model": "niimbot.b21_pro"}),
    );
    run(
        &e,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 18, "height_mm": 6, "text": "Hi"}),
    );
    run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    let dev = next(&rx, "device");
    assert_eq!(dev["address"], "ble:AA:BB", "{dev}");
    assert_eq!(dev["connected"], true);
    assert_eq!(dev["device"]["serial"], "SIM0000001", "{dev}");

    run(&e, "device.status", json!({"address": "ble:AA:BB"}));
    let st = next(&rx, "device");
    assert!(st["status"].is_object(), "{st}");

    let job = run(
        &e,
        "print.submit",
        json!({"address": "ble:AA:BB", "copies": 2, "wait": false}),
    );
    let mut states = Vec::new();
    let last = loop {
        let j = next(&rx, "job");
        assert_eq!(j["id"], job["job_id"], "{j}");
        let s = j["state"].as_str().unwrap().to_owned();
        if states.last() != Some(&s) {
            states.push(s.clone());
        }
        if s != "queued" && s != "printing" {
            break j;
        }
    };
    assert_eq!(states, ["queued", "printing", "done"]);
    assert_eq!(last["pages_done"], 2, "{last}");

    run(&e, "device.disconnect", json!({"address": "ble:AA:BB"}));
    let gone = next(&rx, "device");
    assert_eq!(gone["connected"], false, "{gone}");
    assert!(gone.get("lost").is_none(), "{gone}");
    // The shell's link reports the close too; that is not a lost link.
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn reports_a_lost_link_and_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    let rx = listen(&e);

    run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    next(&rx, "device");
    ble.links.lock().unwrap()[0].store(false, Ordering::Release);
    let lost = next(&rx, "device");
    assert_eq!(lost["address"], "ble:AA:BB", "{lost}");
    assert_eq!(lost["connected"], false);
    assert_eq!(lost["lost"], true);

    let devices = run(&e, "device.list", json!({}));
    assert_eq!(devices["devices"], json!([]), "{devices}");
    run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    assert_eq!(ble.connects.lock().unwrap().len(), 2);
    e.set_events(None);
}

/// Issue #73: the lost event carries the hub address, model option included, so the
/// connection is found and removed.
#[test]
fn a_lost_link_with_a_model_option_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    let rx = listen(&e);
    let address = "ble:AA:BB?model=niimbot.b21_pro";

    run(&e, "device.connect", json!({"address": address}));
    next(&rx, "device");
    ble.links.lock().unwrap()[0].store(false, Ordering::Release);
    let lost = next(&rx, "device");
    assert_eq!(lost["address"], address, "{lost}");
    assert_eq!(lost["lost"], true);

    let devices = run(&e, "device.list", json!({}));
    assert_eq!(devices["devices"], json!([]), "{devices}");
    run(&e, "device.connect", json!({"address": address}));
    assert_eq!(ble.connects.lock().unwrap().len(), 2);
    e.set_events(None);
}

/// A listener that stalls the dispatcher in its first callback until `resume` is sent.
struct Stalled {
    entered: Mutex<std::sync::mpsc::Sender<()>>,
    resume: Mutex<std::sync::mpsc::Receiver<()>>,
    first: AtomicBool,
    tx: Mutex<std::sync::mpsc::Sender<Value>>,
}

impl DeviceEvents for Stalled {
    fn job_changed(&self, _: String) {}
    fn device_changed(&self, event_json: String) {
        if !self.first.swap(true, Ordering::AcqRel) {
            let _ = self.entered.lock().unwrap().send(());
            let _ = self
                .resume
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(20));
        }
        let v = serde_json::from_str(&event_json).unwrap();
        let _ = self.tx.lock().unwrap().send(v);
    }
}

/// Issue #256: a lost-link event still queued when the printer has reconnected closes neither
/// the new connection nor the shell's view of it.
#[test]
fn a_late_lost_event_leaves_the_new_connection_alone() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (resume, resume_rx) = std::sync::mpsc::channel();
    let (tx, rx) = std::sync::mpsc::channel();
    e.set_events(Some(Arc::new(Stalled {
        entered: Mutex::new(entered_tx),
        resume: Mutex::new(resume_rx),
        first: AtomicBool::new(false),
        tx: Mutex::new(tx),
    })));
    let address = json!({"address": "ble:AA:BB"});

    run(&e, "device.connect", address.clone());
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    // The link drops; its event waits behind the stalled one while the hub finds out itself.
    ble.links.lock().unwrap()[0].store(false, Ordering::Release);
    ble.sinks.lock().unwrap()[0].disconnected();
    let status: Value =
        serde_json::from_str(&e.execute("device.status".into(), address.to_string())).unwrap();
    assert_eq!(status["ok"], false, "{status}");
    run(&e, "device.connect", address.clone());
    assert_eq!(ble.connects.lock().unwrap().len(), 2);
    resume.send(()).unwrap();

    // The status is queued after the lost event, so its arrival means that one was handled.
    run(&e, "device.status", address);
    loop {
        let ev = rx.recv_timeout(Duration::from_secs(10)).expect("no event");
        assert_eq!(ev["connected"], true, "{ev}");
        if ev.get("status").is_some() {
            break;
        }
    }
    let devices = run(&e, "device.list", json!({}));
    assert_eq!(devices["devices"][0]["address"], "ble:AA:BB", "{devices}");
    assert!(
        ble.links.lock().unwrap()[1].load(Ordering::Acquire),
        "the new link was closed"
    );
    e.set_events(None);
}

/// Issue #270: a link that dropped before the shell returned it is not a connection, also
/// with a driver that sends nothing on connect.
#[test]
fn a_link_that_dropped_before_it_was_returned_fails_the_connect() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());

    let params = json!({"address": "ble:DROPPED?model=phomemo.m02"}).to_string();
    let fail: Value = serde_json::from_str(&e.execute("device.connect".into(), params)).unwrap();
    assert_eq!(fail["ok"], false, "{fail}");
    let devices = run(&e, "device.list", json!({}));
    assert_eq!(devices["devices"], json!([]), "{devices}");
    assert!(
        !ble.links.lock().unwrap()[0].load(Ordering::Acquire),
        "the link was not closed"
    );
}

/// Issue #256: cleanup callbacks of a connect that failed are not a lost link.
#[test]
fn a_failed_connect_is_not_a_lost_link() {
    let dir = tempfile::tempdir().unwrap();
    let ble = Arc::new(ShellBle::default());
    let e = engine(Some(ble.clone()), dir.path());
    let rx = listen(&e);

    let params = json!({"address": "ble:DROPS"}).to_string();
    let fail: Value = serde_json::from_str(&e.execute("device.connect".into(), params)).unwrap();
    assert_eq!(fail["ok"], false, "{fail}");
    ble.sinks.lock().unwrap()[0].disconnected();

    // Events come in order: the next one is this connect, not a loss.
    run(&e, "device.connect", json!({"address": "ble:AA:BB"}));
    let ev = next(&rx, "device");
    assert_eq!(ev["address"], "ble:AA:BB", "{ev}");
    assert_eq!(ev["connected"], true, "{ev}");
    e.set_events(None);
}
