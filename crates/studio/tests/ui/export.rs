//! The export and share dialogs.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{GatedHub, gated_work_app, harness, options, settle_work};

#[test]
fn export_dialog_writes_one_png_per_record() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            agent_roots: vec![root.clone()],
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    app.run("data.attach_csv", json!({"text": "name\nA\nB\n"}));
    labely_studio::menu::invoke(&mut app, "export.png");
    let mut h = harness(app);
    h.run();
    h.get_by_label("All 2").click();
    h.run();
    h.get_by_label("Save to").focus();
    h.get_by_label("Save to")
        .type_text(&root.join("tag.png").display().to_string());
    h.run();
    // The title and the button share the name; the button comes last.
    h.get_all_by_label("Export").last().unwrap().click();
    settle_work(&mut h);
    h.run();
    assert!(h.state().ui.dialog.is_none(), "{:?}", h.state().ui.status);
    for n in ["tag-001.png", "tag-002.png"] {
        assert!(root.join(n).is_file(), "{n} written");
    }
}

/// "Share as QR code" in the export dialog shows the link and its QR code, and "Open link…"
/// opens a pasted link as a new unsaved document (issue #221, ADR-0057).
#[test]
fn share_dialog_and_open_link() {
    let mut app = LabelyApp::new(None, options());
    app.run(
        "doc.new",
        json!({"width_mm": 30, "height_mm": 15, "name": "Jar"}),
    );
    labely_studio::menu::invoke(&mut app, "export.png");
    let mut h = harness(app);
    h.run();
    h.get_by_label("Share as QR code").click();
    h.run();
    let url = match &h.state().ui.dialog {
        Some(labely_studio::app::Dialog::Share(v)) => {
            assert!(v.qr && v.png.is_some());
            v.url.clone().unwrap()
        }
        other => panic!("not the share dialog: {other:?}"),
    };
    assert!(url.starts_with("labely://open#v1."));
    h.get_by_label("Copy link").click();
    h.run();
    assert!(h.state().ui.dialog.is_none());

    // As pasted into the field.
    h.state_mut().ui.dialog = Some(labely_studio::app::Dialog::OpenLink(format!(" {url}\n")));
    h.run();
    h.get_all_by_label("Open").last().unwrap().click();
    h.run();
    let app = h.state();
    assert!(app.ui.dialog.is_none(), "{:?}", app.ui.status);
    let docs = labely_core::commands::doc::open_docs(&app.session);
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[1].name, "Jar");
    assert!(docs[1].active && docs[1].path.is_none());
}

/// A PDF export with the sheet switched on puts the records on one A4 page (issue #216).
#[test]
fn export_dialog_lays_a_pdf_out_on_a_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            agent_roots: vec![root.clone()],
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    app.run("data.attach_csv", json!({"text": "name\nA\nB\nC\n"}));
    labely_studio::menu::invoke(&mut app, "export.pdf");
    let mut h = harness(app);
    h.run();
    // The sheet fields appear with the switch.
    assert!(h.query_by_label("Columns").is_none());
    h.get_by_label("Sheet of labels").click();
    h.run();
    assert!(h.query_by_label("Per sheet: 7 × 19").is_some());
    h.get_by_label("All 3").click();
    h.run();
    h.get_by_label("Save to").focus();
    h.get_by_label("Save to")
        .type_text(&root.join("sheet.pdf").display().to_string());
    h.run();
    h.get_all_by_label("Export").last().unwrap().click();
    settle_work(&mut h);
    h.run();
    assert!(h.state().ui.dialog.is_none(), "{:?}", h.state().ui.status);
    let pdf = std::fs::read(root.join("sheet.pdf")).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/Count 1"));
    assert!(text.contains("/MediaBox [0 0 595.276 841.890]"));
    assert_eq!(text.matches("/Subtype /Image").count(), 3);
}

/// An open export dialog for the active label, writing to `path`.
fn export_to(app: &mut LabelyApp, path: &std::path::Path) {
    use labely_studio::app::Dialog;
    labely_studio::menu::invoke(app, "export.png");
    let Some(Dialog::Export(f)) = &mut app.ui.dialog else {
        panic!("no export dialog");
    };
    f.path = path.display().to_string();
    f.all = true;
}

fn click_export(h: &mut Harness<'static, LabelyApp>) {
    h.get_all_by_label("Export").last().unwrap().click();
    h.run_steps(3);
}

/// Issue #277: an export runs beside the UI from the label as it was, once at a time, also
/// when its dialog and its label are closed meanwhile; the quit waits for it.
#[test]
fn an_export_runs_off_the_ui_thread_and_holds_the_quit() {
    use labely_studio::app::Dialog;
    use labely_studio::work::Kind;
    let dir = tempfile::tempdir().unwrap();
    let gate = GatedHub::new(&[]);
    let mut app = gated_work_app(&gate);
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    app.run("data.attach_csv", json!({"text": "name\nA\nB\n"}));
    let doc_id = app.session.active_doc_id().unwrap().to_owned();
    export_to(&mut app, &dir.path().join("tag.png"));
    let mut h = harness(app);
    h.run();
    click_export(&mut h);
    assert!(!gate.is_open() && h.state().work.running(Kind::Export));
    assert!(h.query_all_by_label("Exporting…").next().is_some());
    let job = |h: &Harness<'_, LabelyApp>| match &h.state().ui.dialog {
        Some(Dialog::Export(f)) => f.job,
        other => panic!("the dialog closed: {other:?}"),
    };
    // A second click does nothing.
    let first = job(&h);
    click_export(&mut h);
    assert!(first.is_some() && job(&h) == first);

    h.get_by_label("Close").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, None);
    h.state_mut().close_doc(&doc_id);

    h.state_mut().request_quit();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, Some(Dialog::QuitExport));
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert_eq!((&h.state().ui.quit, &h.state().ui.dialog), (&None, &None));

    h.state_mut().request_quit();
    h.run_steps(3);
    gate.set_open(true);
    settle_work(&mut h);
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    for n in ["tag-001.png", "tag-002.png"] {
        assert!(dir.path().join(n).is_file(), "{n} written");
    }
    let drawn = gate.calls.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(drawn, 2, "each file once");
}

/// Issue #277: a failed export leaves its form, and calls off a quit that waited for it.
#[test]
fn a_failed_export_is_reported_also_during_a_quit() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let gate = GatedHub::new(&[]);
    let mut app = gated_work_app(&gate);
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    export_to(&mut app, &dir.path().join("missing").join("tag.png"));
    gate.set_open(true);
    let mut h = harness(app);
    h.run();
    h.get_all_by_label("Export").last().unwrap().click();
    settle_work(&mut h);
    let failed = |h: &Harness<'_, LabelyApp>| h.state().ui.status.as_ref().is_some_and(|s| s.error);
    assert!(failed(&h));
    assert!(matches!(h.state().ui.dialog, Some(Dialog::Export(_))));

    h.state_mut().ui.status = None;
    gate.set_open(false);
    h.run();
    click_export(&mut h);
    h.state_mut().request_quit();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, Some(Dialog::QuitExport));
    gate.set_open(true);
    settle_work(&mut h);
    assert!(failed(&h));
    assert_eq!((&h.state().ui.quit, &h.state().ui.dialog), (&None, &None));
}
