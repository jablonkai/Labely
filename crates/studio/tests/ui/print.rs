//! The print dialog, its raster and prints that wait for a printer.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{
    GatedHub, asked_template, frames_until_idle, harness, options, settle_devices, wait_devices,
};

#[test]
fn print_raster_is_rendered_only_while_a_view_shows_it() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    assert!(h.state().raster().is_none(), "the canvas needs no raster");
    h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 5, "y_mm": 5, "width_mm": 10, "height_mm": 8}),
    );
    h.run();
    assert!(h.state().raster().is_none(), "an edit does not render it");

    // The preview window renders it, and keeps it in step with the document.
    h.state_mut().ui.show_preview = true;
    h.run();
    let current = |h: &Harness<'_, LabelyApp>| {
        let doc = h.state().session.doc_arc(None).unwrap();
        h.state()
            .raster()
            .is_some_and(|r| std::sync::Arc::ptr_eq(&r.doc, &doc))
    };
    assert!(current(&h), "rendered once the preview is open");
    h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 20, "y_mm": 5, "width_mm": 10, "height_mm": 8}),
    );
    h.run();
    assert!(current(&h), "follows the document while shown");

    h.state_mut().ui.show_preview = false;
    h.run();
    assert!(h.state().raster().is_none(), "dropped when the view closes");

    // The print dialog shows it in its first frame.
    labely_studio::print::open_print(h.state_mut());
    assert_eq!(h.state().ui.dialog, Some(labely_studio::app::Dialog::Print));
    h.step();
    assert!(current(&h), "rendered for the print dialog");
}

/// A variable asked at print time is a field of the print dialog (issue #212): what is typed
/// reaches the preview and the job, and the document stays as it was.
#[test]
fn print_dialog_asks_for_variables() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run(
        "doc.new",
        json!({"name": "Asked", "width_mm": 30, "height_mm": 20}),
    );
    app.run(
        "element.add_text",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 26, "height_mm": 10, "text": "{{lot}}"}),
    );
    let env = app.run(
        "variable.set",
        json!({"name": "lot", "value": "", "ask_at_print": true, "prompt": "Lot number"}),
    );
    assert!(env.ok, "{:?}", env.error);
    app.run("variable.set", json!({"name": "plain", "value": "x"}));
    let before = app.session.doc(None).unwrap().clone();
    let journal = app.run("history.journal", json!({})).result;
    let out = dir.path().join("out");
    app.ui.print.address = format!("fake:{}", out.display());
    // An answer left from an earlier job is dropped when the dialog opens.
    app.doc_view_mut()
        .print
        .variables
        .insert("lot".into(), "old".into());
    labely_studio::print::open_print(&mut app);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Fill in before printing").is_some());
    assert!(h.query_by_label("plain").is_none(), "only the asked ones");
    assert_eq!(h.state().raster().unwrap().values["lot"], "");
    let field = h.get_by_label("Lot number");
    field.focus();
    field.type_text("L-42");
    h.run();
    assert_eq!(h.state().doc_view().print.variables["lot"], "L-42");
    assert_eq!(
        h.state().raster().unwrap().values["lot"],
        "L-42",
        "the preview shows it"
    );
    h.get_by_label("Print 1 label").click();
    settle_devices(&mut h);
    h.run_steps(3);
    let job = h.state().session.jobs().list()[0].id.clone();
    h.state().session.jobs().wait(&job, None).unwrap();
    // The same job by command, and one with the document's own value.
    let address = h.state().ui.print.address.clone();
    let app = h.state_mut();
    assert!(
        app.run(
            "print.submit",
            json!({"address": address, "variables": {"lot": "L-42"}})
        )
        .ok
    );
    assert!(app.run("print.submit", json!({"address": address})).ok);
    let page = |n: u32| std::fs::read(out.join(format!("job-000{n}/page-01.png"))).unwrap();
    assert_eq!(page(1), page(2), "the typed value was printed");
    assert_ne!(page(1), page(3));
    // Nothing of it reached the document or its history.
    assert_eq!(*app.session.doc(None).unwrap(), before);
    assert_eq!(app.run("history.journal", json!({})).result, journal);
}

#[test]
fn print_dialog_takes_copies_from_a_column() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run(
        "doc.new",
        json!({"name": "Copies", "width_mm": 30, "height_mm": 20}),
    );
    app.run("data.attach_csv", json!({"text": "name,n\nA,2\nB,3\n"}));
    app.ui.print.address = format!("fake:{}", dir.path().join("out").display());
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Preview (as printed)").is_some());
    h.get_by_label("Copies from column").click();
    h.run();
    h.get_by_label("n").click();
    h.run();
    assert_eq!(h.state().doc_view().print.copies_column, "n");
    // The button counts the labels: 2 + 3 copies.
    h.get_by_label("Print 5 labels").click();
    settle_devices(&mut h);
    h.run_steps(3);
    let job = h.state().session.jobs().list()[0].clone();
    h.state().session.jobs().wait(&job.id, None).unwrap();
    let job = h.state().session.jobs().list()[0].clone();
    assert_eq!(job.pages_total, 5, "2 + 3 copies: {job:?}");
}

/// The records field is read by core's parser (issue #81): an open range counts to the last
/// record, and a record core refuses shows its reason and blocks the print.
#[test]
fn print_dialog_counts_records_like_core() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run(
        "doc.new",
        json!({"name": "Ranges", "width_mm": 30, "height_mm": 20}),
    );
    app.run("data.attach_csv", json!({"text": "name\nA\nB\nC\nD\nE\n"}));
    app.ui.print.address = format!("fake:{}", dir.path().join("out").display());
    app.doc_view_mut().print.records = "9".into();
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    // Out of range: core's reason is shown and the button is off.
    assert!(h.query_by_label("record 9 is out of range 1–5").is_some());
    assert!(
        h.get_by_label("Print 0 labels")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_label("Print 0 labels").click();
    h.run_steps(3);
    assert!(h.state().session.jobs().list().is_empty());
    // An open range, with an en dash: records 3, 4 and 5.
    h.state_mut().doc_view_mut().print.records = "3–".into();
    h.run();
    assert!(h.query_by_label("record 9 is out of range 1–5").is_none());
    h.get_by_label("Print 3 labels").click();
    settle_devices(&mut h);
    h.run_steps(3);
    let job = h.state().session.jobs().list()[0].clone();
    h.state().session.jobs().wait(&job.id, None).unwrap();
    let job = h.state().session.jobs().list()[0].clone();
    assert_eq!(job.pages_total, 3, "records 3 to 5: {job:?}");
}

#[test]
fn print_dialog_offers_cuts_only_on_a_cutter_printer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    // The B21 Pro has no cutter: no option.
    let env = app.run("device.connect", json!({"address": "sim:niimbot.b21_pro"}));
    assert!(env.ok, "{:?}", env.error);
    app.ui.print.address = "sim:niimbot.b21_pro".into();
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Cut").is_none());

    // The ESC/POS 80 mm printer cuts: the choice goes into the print request.
    let env = h.state_mut().run(
        "device.connect",
        json!({"address": "sim:generic.escpos_80"}),
    );
    assert!(env.ok, "{:?}", env.error);
    h.state_mut().ui.print.address = "sim:generic.escpos_80".into();
    h.run();
    h.get_by_label("Cut").click();
    h.run();
    h.get_by_label("Full cut").click();
    h.run();
    assert_eq!(
        h.state().ui.print.cut,
        Some(labely_core::services::CutMode::Full)
    );
}

#[test]
fn print_dialog_offers_grayscale_only_on_a_gray_printer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    app.run(
        "element.add_rect",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 10, "height_mm": 10, "fill": "#808080"}),
    );
    // A fake printer has no gray levels: no option.
    let fake = format!(
        "fake:{}?model=niimbot.d110",
        dir.path().join("out").display()
    );
    labely_studio::menu::connect(&mut app, &fake, Default::default());
    wait_devices(&mut app);
    assert!(app.ui.connect_failed.is_none(), "{:?}", app.ui.status);
    app.ui.print.address = fake;
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Grayscale").is_none());

    let env = h
        .state_mut()
        .run("device.connect", json!({"address": "sim:niimbot.b21_pro"}));
    assert!(env.ok, "{:?}", env.error);
    h.state_mut().ui.print.address = "sim:niimbot.b21_pro".into();
    h.run();
    h.get_by_label("Grayscale").click();
    h.run();
    assert!(h.state().ui.print.grayscale);
    h.get_by_label("Print 1 label").click();
    h.run_steps(3);
    let job = h.state().session.jobs().list()[0].clone();
    let done = h.state().session.jobs().wait(&job.id, None).unwrap();
    assert!(done.error.is_none(), "{:?}", done.error);
    assert_eq!(done.pages_done, 1);
}

#[test]
fn print_dialog_has_no_printer_until_one_is_connected() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    // No printer: the address is empty, not the fake printer, and Print does nothing.
    labely_studio::menu::invoke(&mut app, "print.submit");
    assert_eq!(app.ui.print.address, "");
    let mut h = harness(app);
    h.run();
    assert!(
        h.get_by_label("Print 1 label")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_label("Print 1 label").click();
    h.run_steps(3);
    assert!(h.state().ui.dialog.is_some());
    assert!(h.state().session.jobs().list().is_empty());
    assert!(h.state().session.services().devices.connected().is_empty());
}

#[test]
fn print_dialog_preselects_the_connected_printer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    for address in ["sim:niimbot.b21_pro", "sim:generic.escpos_80"] {
        let env = app.run("device.connect", json!({"address": address}));
        assert!(env.ok, "{:?}", env.error);
    }
    // The printer selected on the printers page wins over the first connected one.
    app.ui.printer = Some("sim:generic.escpos_80".into());
    labely_studio::menu::invoke(&mut app, "print.submit");
    assert_eq!(app.ui.print.address, "sim:generic.escpos_80");
    // A connected printer picked in the dialog is kept when it opens again.
    app.ui.print.address = "sim:niimbot.b21_pro".into();
    labely_studio::menu::invoke(&mut app, "print.submit");
    assert_eq!(app.ui.print.address, "sim:niimbot.b21_pro");
    // Once it is gone, the dialog moves to a printer that is connected.
    let env = app.run(
        "device.disconnect",
        json!({"address": "sim:niimbot.b21_pro"}),
    );
    assert!(env.ok, "{:?}", env.error);
    app.ui.printer = None;
    labely_studio::menu::invoke(&mut app, "print.submit");
    assert_eq!(app.ui.print.address, "sim:generic.escpos_80");

    let mut h = harness(app);
    h.run();
    h.get_by_label("Print 1 label").click();
    h.run_steps(3);
    assert!(h.state().ui.dialog.is_none());
    let job = h.state().session.jobs().list()[0].clone();
    assert_eq!(job.address, "sim:generic.escpos_80", "{job:?}");
}

#[test]
fn print_waits_for_a_slow_connect_without_freezing() {
    use labely_core::DeviceHub;
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let hub = GatedHub::new(&[]);
    let mut app = hub.app(StudioOptions {
        history_dir: Some(dir.path().join("history")),
        ..options()
    });
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    app.ui.print.address = address.clone();
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();

    // Print on a printer that is not connected: the dialog stays, busy, and cannot print twice.
    h.get_by_label("Print 1 label").click();
    h.run_steps(3);
    assert!(h.state().devices.connecting_to_print());
    assert_eq!(h.state().ui.dialog, Some(labely_studio::app::Dialog::Print));
    assert!(
        h.get_by_label("Print 1 label")
            .accesskit_node()
            .is_disabled()
    );
    assert!(h.state().session.jobs().list().is_empty());
    // Once the printer answers, the job is queued and the dialog closes.
    hub.set_open(true);
    frames_until_idle(&mut h);
    assert!(h.state().ui.dialog.is_none());
    let job = h.state().session.jobs().list()[0].id.clone();
    let done = h.state().session.jobs().wait(&job, None).unwrap();
    assert!(done.error.is_none(), "{:?}", done.error);
    h.run_steps(3);

    // A dialog closed while the printer connects prints nothing.
    let env = h
        .state_mut()
        .run("device.disconnect", json!({"address": address}));
    assert!(env.ok, "{:?}", env.error);
    hub.set_open(false);
    h.state_mut().ui.dialog = Some(labely_studio::app::Dialog::Print);
    h.run_steps(2);
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().devices.connecting_to_print());
    h.state_mut().ui.dialog = None;
    hub.set_open(true);
    frames_until_idle(&mut h);
    h.run_steps(2);
    assert!(hub.connected().iter().any(|d| d.address == address));
    assert_eq!(h.state().session.jobs().list().len(), 1);
}

/// Issue #258: a print that waits for its printer belongs to the label it was asked for.
#[test]
fn a_waiting_print_never_prints_another_or_edited_label() {
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let hub = GatedHub::new(&[]);
    let mut app = hub.app(StudioOptions {
        history_dir: Some(dir.path().join("history")),
        ..options()
    });
    let mut ids = Vec::new();
    for name in ["Alpha", "Beta"] {
        app.run(
            "doc.new",
            json!({"width_mm": 30, "height_mm": 20, "name": name}),
        );
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    app.activate(&ids[0]);
    app.ui.print.address = address.clone();
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    let stale = h.state().i18n.t("status-print-stale");

    // Another label comes to the front while the printer connects.
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().devices.connecting_to_print());
    h.state_mut().activate(&ids[1]);
    hub.set_open(true);
    frames_until_idle(&mut h);
    assert!(h.state().session.jobs().list().is_empty());
    let status = h.state().ui.status.as_ref().unwrap();
    assert!(status.error);
    assert_eq!(status.text, stale);
    assert_eq!(h.state().ui.dialog, Some(labely_studio::app::Dialog::Print));

    // The label is edited while the printer connects.
    h.state_mut().activate(&ids[0]);
    h.state_mut()
        .run("device.disconnect", json!({"address": address}));
    h.state_mut().ui.status = None;
    hub.set_open(false);
    h.run_steps(2);
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().devices.connecting_to_print());
    let env = h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 5, "y_mm": 5, "width_mm": 6, "height_mm": 6}),
    );
    assert!(env.ok, "{:?}", env.error);
    hub.set_open(true);
    frames_until_idle(&mut h);
    assert!(h.state().session.jobs().list().is_empty());
    assert_eq!(h.state().ui.status.as_ref().unwrap().text, stale);

    // Printing again prints the label in front.
    h.run_steps(2);
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().ui.dialog.is_none());
    let jobs = h.state().session.jobs().list();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].doc_name, "Alpha");
    h.state().session.jobs().wait(&jobs[0].id, None).unwrap();
}

/// Issue #258: the operator screen's label closed while its printer connects is not printed,
/// and neither is the one that comes to the front instead.
#[test]
fn a_waiting_print_stops_when_its_label_closes() {
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let path = asked_template(dir.path(), false);
    let hub = GatedHub::new(&[]);
    let mut app = hub.app(StudioOptions {
        history_dir: Some(dir.path().join("history")),
        ..options()
    });
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    let other = app.session.active_doc_id().unwrap().to_owned();
    app.doc_view_mut().operator = true;
    assert!(app.open_for_printing(&path));
    let id = app.session.active_doc_id().unwrap().to_owned();
    app.ui.print.address = address;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().devices.connecting_to_print());
    h.state_mut().close_doc(&id);
    assert_eq!(h.state().session.active_doc_id(), Some(other.as_str()));
    assert!(h.state().operating());
    hub.set_open(true);
    frames_until_idle(&mut h);
    assert!(h.state().session.jobs().list().is_empty());
    let stale = h.state().i18n.t("status-print-stale");
    assert_eq!(h.state().ui.status.as_ref().unwrap().text, stale);
}

/// Issue #274: values typed on the operator screen and a record range stay with their label.
#[test]
fn print_values_stay_with_their_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let sub = dir.path().join(name);
        std::fs::create_dir(&sub).unwrap();
        assert!(app.open_for_printing(&asked_template(&sub, true)));
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    app.activate(&ids[0]);
    let mut h = harness(app);
    h.run();
    let field = h.get_by_label("Lot number");
    field.focus();
    field.type_text("L-42");
    h.run();
    h.state_mut().doc_view_mut().print.records = "3".into();
    let lot = |h: &Harness<'_, LabelyApp>| h.state().raster().unwrap().values["lot"].clone();
    assert_eq!(lot(&h), "L-42");

    h.state_mut().activate(&ids[1]);
    h.run();
    assert!(h.state().operating());
    assert_eq!(lot(&h), "");
    assert!(h.state().doc_view().print.variables.is_empty());
    assert_eq!(h.state().doc_view().print.records, "");

    // Back on the first label, what was typed there is still in the form.
    h.state_mut().activate(&ids[0]);
    h.run();
    assert_eq!(lot(&h), "L-42");
    assert_eq!(h.state().doc_view().print.records, "3");
}

/// Issue #274: Print on a printer that is already being connected prints once it is there.
#[test]
fn print_joins_a_connect_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let address = format!("fake:{}", dir.path().join("out").display());
    let hub = GatedHub::new(&[]);
    let mut app = hub.app(StudioOptions {
        history_dir: Some(dir.path().join("history")),
        ..options()
    });
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    app.ui.print.address = address.clone();
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    labely_studio::menu::connect(&mut app, &address, Default::default());
    let mut h = harness(app);
    h.run_steps(3);
    assert!(h.state().devices.connecting().is_some());
    assert!(!h.state().devices.connecting_to_print());
    h.get_by_label("Print 1 label").click();
    h.run_steps(2);
    assert!(h.state().devices.connecting_to_print());
    hub.set_open(true);
    frames_until_idle(&mut h);
    assert!(h.state().ui.dialog.is_none());
    let jobs = h.state().session.jobs().list();
    assert_eq!(jobs.len(), 1);
    h.state().session.jobs().wait(&jobs[0].id, None).unwrap();
}
