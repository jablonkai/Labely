//! The printers page, printer settings and detected paper.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{GatedHub, frames_until_idle, harness, options, settle_devices, wait_devices};

#[test]
fn paper_library_and_printer_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            paper_file: Some(dir.path().join("papers.json")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"width_mm": 40, "height_mm": 30, "printer_model": "niimbot.b21_pro"})
        )
        .ok
    );
    let mut h = harness(app);
    h.run();
    h.get_all_by_label("Label").next().unwrap().click();
    h.run();
    h.get_by_label("Label paper…").click();
    h.run();
    assert!(h.query_by_label("Label paper").is_some());
    let search = h.get_by_label("Search");
    search.focus();
    search.type_text("25x25-round");
    h.run();
    h.get_by_label("Use").click();
    h.run();
    assert!(
        h.state().ui.dialog.is_none(),
        "using a paper closes the dialog"
    );
    let label = h.state().session.doc(None).unwrap().label.clone();
    assert_eq!((label.width_mm, label.corner_radius_mm), (25.0, 3.0));

    // Add a custom paper.
    h.get_all_by_label("Label").next().unwrap().click();
    h.run();
    h.get_by_label("Label paper…").click();
    h.run();
    let name = h
        .get_all_by_role_and_label(egui::accesskit::Role::TextInput, "Name")
        .last()
        .unwrap();
    name.focus();
    name.type_text("Jar lid");
    h.run();
    h.get_by_label("Add paper").click();
    h.run();
    let saved = std::fs::read_to_string(dir.path().join("papers.json")).unwrap();
    assert!(saved.contains("my:jar-lid"), "{saved}");
    h.get_by_label("Close").click();
    h.run();

    // Printer settings dialog on a fake printer: calibrate.
    let out = dir.path().join("out");
    let address = format!("fake:{}", out.display());
    assert!(
        h.state_mut()
            .run("device.connect", json!({"address": address}))
            .ok
    );
    h.get_all_by_label("Print").next().unwrap().click();
    h.run();
    h.get_by_label("Printer settings and calibration…").click();
    settle_devices(&mut h);
    h.run();
    assert!(h.query_by_label("Printer settings").is_some());
    h.get_by_label("Calibrate").click();
    settle_devices(&mut h);
    h.run();
    assert!(out.join("calibrate-0001.json").is_file());
    assert_eq!(
        h.state().ui.status.as_ref().map(|s| s.text.as_str()),
        Some("Calibration done.")
    );
}

#[test]
fn detected_paper_is_applied_only_when_the_setting_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            paper_file: Some(dir.path().join("papers.json")),
            ..options()
        },
    );
    assert!(
        app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}))
            .ok
    );
    let env = app.run("device.connect", json!({"address": "sim:niimbot.b21_pro"}));
    assert!(env.ok, "{:?}", env.error);
    let env = app.run("paper.detect", json!({}));
    let barcode = env.result.unwrap()["barcode"].as_str().unwrap().to_owned();
    assert!(
        app.run(
            "paper.link",
            json!({"barcode": barcode, "id": "std:25x25-round"})
        )
        .ok
    );
    let width = |app: &LabelyApp| app.session.doc(None).unwrap().label.width_mm;

    // Off (the default): the paper is offered, the label stays.
    labely_studio::paper::detect_and_apply(&mut app, None);
    wait_devices(&mut app);
    assert_eq!(app.ui.detected.as_ref().unwrap()["matches_label"], false);
    assert_eq!(width(&app), 40.0);

    // On: applied, as one undo step.
    app.prefs.auto_apply_paper = true;
    labely_studio::paper::detect_and_apply(&mut app, None);
    wait_devices(&mut app);
    assert_eq!(width(&app), 25.0);
    assert_eq!(app.ui.detected.as_ref().unwrap()["matches_label"], true);
    assert!(app.run("history.undo", json!({})).ok);
    assert_eq!(width(&app), 40.0);

    // The switch in the Print menu is saved with the preferences.
    app.prefs.auto_apply_paper = false;
    let mut h = harness(app);
    h.run();
    h.get_all_by_label("Print").next().unwrap().click();
    h.run();
    h.get_by_label("Use the detected paper automatically")
        .click();
    h.run();
    assert!(h.state().prefs.auto_apply_paper);
}

#[test]
fn failed_connect_shows_troubleshooting_tips() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    labely_studio::menu::connect(&mut app, "usb:/dev/does-not-exist", Default::default());
    wait_devices(&mut app);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label_contains("Could not connect").is_some());
    assert!(h.query_by_label_contains("USB cable").is_some());
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().ui.connect_failed.is_none());
}

#[test]
fn printers_page_connects_a_found_printer() {
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let mut app = LabelyApp::new(None, options());
    app.ui.scanned = vec![json!({"name": "Fake printer", "address": address})];
    app.ui.home_page = labely_studio::home::Page::Printers;
    let mut h = harness(app);
    h.run();
    // The found printer's button, not the manual address row's.
    h.get_all_by_label("Connect").next().unwrap().click();
    settle_devices(&mut h);
    h.run();
    assert_eq!(h.state().ui.printer.as_deref(), Some(address.as_str()));
    let connected = h.state().session.services().devices.connected();
    assert!(
        connected.iter().any(|d| d.address == address),
        "{:?}",
        h.state().ui.status
    );
}

#[test]
fn printers_page_names_the_model_of_a_typed_address() {
    // A network printer does not say what it is: the picker adds `?model=` to the address.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        use std::io::Read;
        let (mut s, _) = listener.accept().unwrap();
        let mut all = Vec::new();
        let _ = s.read_to_end(&mut all);
    });
    let mut app = LabelyApp::new(None, options());
    app.ui.home_page = labely_studio::home::Page::Printers;
    app.ui.manual_address = format!("tcp:127.0.0.1:{port}");
    let mut h = harness(app);
    h.run();
    h.get_by_value("Automatic (NIIMBOT)").click();
    h.run();
    // The list is longer than its popup.
    h.get_by_label("TSPL 203 dpi").scroll_to_me();
    h.run();
    h.get_by_label("TSPL 203 dpi").click();
    h.run();
    assert_eq!(h.state().ui.manual_model, "generic.tspl_203");
    h.get_by_label("Connect").click();
    settle_devices(&mut h);
    h.run();
    let address = format!("tcp:127.0.0.1:{port}?model=generic.tspl_203");
    let connected = h.state().session.services().devices.connected();
    let device = connected.iter().find(|d| d.address == address);
    assert_eq!(
        device.and_then(|d| d.model.as_ref()).map(|m| m.id.as_str()),
        Some("generic.tspl_203"),
        "{:?}",
        h.state().ui.status
    );
    assert!(h.state().ui.manual_model.is_empty());
    let env = h
        .state_mut()
        .run("device.disconnect", json!({"address": address}));
    assert!(env.ok, "{:?}", env.error);
    server.join().unwrap();
}

#[test]
fn slow_scan_and_connect_do_not_freeze_the_window() {
    use labely_core::DeviceHub;
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let hub = GatedHub::new(&[&address]);
    let mut app = hub.app(options());
    app.ui.home_page = labely_studio::home::Page::Printers;
    let mut h = harness(app);
    h.run();

    // The scan does not come back: frames go on, with a busy mark and no second scan.
    h.get_by_label("Search for printers").click();
    h.run_steps(3);
    assert!(h.state().devices.scanning());
    assert!(h.query_by_label("Searching for printers…").is_some());
    assert!(
        h.get_by_label("Search for printers")
            .accesskit_node()
            .is_disabled()
    );
    assert!(h.state().ui.scanned.is_empty());
    // The window still answers the user.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    assert_eq!(h.state().ui.home_page, labely_studio::home::Page::Settings);
    h.get_by_label("Printers").click();
    h.run_steps(2);

    // The result arrives in a frame, without anybody waiting for it.
    hub.set_open(true);
    frames_until_idle(&mut h);
    h.run();
    assert_eq!(h.state().ui.scanned.len(), 1);
    assert!(h.query_by_label("Searching for printers…").is_none());
    assert!(h.query_by_label_contains("Slow printer").is_some());

    // The same for a printer that is slow to connect.
    hub.set_open(false);
    h.get_all_by_label("Connect").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().devices.connecting(), Some(address.as_str()));
    assert!(h.query_by_label_contains("Connecting to fake:").is_some());
    assert!(hub.connected().is_empty());
    hub.set_open(true);
    frames_until_idle(&mut h);
    h.run();
    assert!(hub.connected().iter().any(|d| d.address == address));
    assert_eq!(h.state().ui.printer.as_deref(), Some(address.as_str()));
    assert!(h.state().ui.connect_failed.is_none());
    assert!(h.query_by_label_contains("Connecting to").is_none());
}

/// Issue #274: a roll read for one label is not applied to the one that came to the front
/// during the read, unless it was asked for there too.
#[test]
fn detected_paper_is_not_applied_to_another_label() {
    use labely_studio::devices::AfterConnect;
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            paper_file: Some(dir.path().join("papers.json")),
            ..options()
        },
    );
    let address = "sim:niimbot.b21_pro";
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let env = app.run("paper.detect", json!({}));
    let barcode = env.result.unwrap()["barcode"].as_str().unwrap().to_owned();
    let link = json!({"barcode": barcode, "id": "std:25x25-round"});
    assert!(app.run("paper.link", link).ok);
    app.prefs.auto_apply_paper = true;
    let mut ids = Vec::new();
    for _ in 0..2 {
        app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}));
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    let widths = |app: &LabelyApp| {
        ids.iter()
            .map(|id| app.session.doc(Some(id)).unwrap().label.width_mm)
            .collect::<Vec<_>>()
    };

    // Results are applied in `wait_devices`, after the switch.
    app.activate(&ids[0]);
    labely_studio::paper::detect_and_apply(&mut app, None);
    app.activate(&ids[1]);
    wait_devices(&mut app);
    assert_eq!(widths(&app), [40.0, 40.0]);
    assert_eq!(app.ui.detected.as_ref().unwrap()["matches_label"], false);

    app.activate(&ids[0]);
    assert!(app.run("device.disconnect", json!({"address": address})).ok);
    let then = AfterConnect {
        detect: true,
        ..AfterConnect::default()
    };
    labely_studio::menu::connect(&mut app, address, then);
    app.activate(&ids[1]);
    wait_devices(&mut app);
    assert_eq!(widths(&app), [40.0, 40.0]);

    // Asked for again on the second label while the first read runs.
    app.activate(&ids[0]);
    labely_studio::paper::detect_and_apply(&mut app, None);
    app.activate(&ids[1]);
    labely_studio::paper::detect_and_apply(&mut app, None);
    wait_devices(&mut app);
    assert_eq!(widths(&app), [40.0, 25.0]);
}

/// Issue #277: the settings dialog reads, changes and calibrates beside the UI. A change that
/// is refused goes back, and a calibration still minds the print queue.
#[test]
fn printer_settings_run_off_the_ui_thread() {
    use labely_studio::app::Dialog;
    use labely_studio::devices::{self, Task};
    let address = "sim:niimbot.b21_pro".to_owned();
    let hub = GatedHub::new(&[]);
    hub.open_later();
    let mut app = hub.app(options());
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    hub.set_open(true);
    assert!(app.run("device.connect", json!({"address": address})).ok);
    hub.set_open(false);
    labely_studio::paper::open_device(&mut app, None);
    let mut h = harness(app);
    h.run_steps(3);
    assert!(h.state().devices.reading_settings(&address));
    assert!(h.query_by_label("Power beep").is_none());
    let shown = |h: &Harness<'_, LabelyApp>| match &h.state().ui.dialog {
        Some(Dialog::Device(v)) => v.settings,
        other => panic!("no settings dialog: {other:?}"),
    };
    hub.set_open(true);
    settle_devices(&mut h);
    h.run();
    let read = shown(&h);
    let beep = read.sound_power.expect("the simulator has the setting");

    hub.set_open(false);
    h.get_by_label("Power beep").click();
    h.run_steps(3);
    assert!(h.state().devices.adjusting(&address));
    assert_eq!(shown(&h).sound_power, Some(!beep));
    hub.set_open(true);
    settle_devices(&mut h);
    assert_eq!(shown(&h).sound_power, Some(!beep));

    let app = h.state_mut();
    let refused = Task::SetSettings {
        address: address.clone(),
        change: json!({"address": address, "auto_off_level": 9}),
        before: read,
    };
    devices::start(app, refused);
    wait_devices(app);
    assert!(app.ui.status.as_ref().is_some_and(|s| s.error));
    assert_eq!(shown(&h), read);

    // The calibration sees the studio's own print queue.
    let app = h.state_mut();
    app.session.jobs().set_paused(true);
    let job = json!({"address": address, "wait": false});
    assert!(app.run("print.submit", job).ok);
    app.ui.status = None;
    let media = "gap".to_owned();
    let calibrate = Task::Calibrate {
        address: address.clone(),
        media,
    };
    devices::start(app, calibrate);
    wait_devices(app);
    let text = app.ui.status.as_ref().map(|s| s.text.clone()).unwrap();
    assert!(text.contains("print jobs are queued"), "{text}");

    labely_studio::menu::disconnect(app, &address);
    assert!(app.devices.disconnecting(&address));
    wait_devices(app);
    assert!(app.session.services().devices.connected().is_empty());
}
