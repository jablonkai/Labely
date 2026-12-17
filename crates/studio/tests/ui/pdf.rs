//! PDF page import.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{
    GatedHub, element_count, gated_work_app, harness, options, settle_work, wait_work,
};

/// Answers every "open" dialog with one file.
#[derive(Debug)]
struct OpenPicker(std::path::PathBuf);

impl labely_studio::files::FilePicker for OpenPicker {
    fn open(&self, _exts: &[&str]) -> Option<std::path::PathBuf> {
        Some(self.0.clone())
    }

    fn open_many(&self, _exts: &[&str]) -> Option<Vec<std::path::PathBuf>> {
        None
    }

    fn save(&self, _: &str, _: &[&str], _: &str) -> Option<std::path::PathBuf> {
        None
    }
}

/// Issue #217: Insert → PDF page… shows the pages, takes a crop and places the image.
#[test]
fn pdf_import_dialog_picks_a_page_and_a_crop() {
    use labely_studio::app::Dialog;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().canonicalize().unwrap().join("two.pdf");
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            file_picker: Some(std::sync::Arc::new(OpenPicker(file.clone()))),
            ..options()
        },
    );
    // A PDF of two 30 × 15 mm pages, made by the export.
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    app.run(
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 10, "height_mm": 10, "fill": true}),
    );
    app.run("data.attach_csv", json!({"text": "name\nA\nB\n"}));
    assert!(app.run("export.pdf", json!({"path": file})).ok);
    app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}));

    labely_studio::menu::invoke(&mut app, "element.add_pdf_page");
    let mut h = harness(app);
    settle_work(&mut h);
    settle_work(&mut h);
    h.run();
    assert!(h.query_by_label("Import PDF page").is_some());
    assert!(h.query_by_label("Page 1 of 2").is_some());
    assert!(h.query_by_label("Selection: 30 × 15 mm").is_some());
    h.get_by_label("›").click();
    settle_work(&mut h);
    settle_work(&mut h);
    h.run();
    assert!(h.query_by_label("Page 2 of 2").is_some());

    // The left half, as a drag on the preview sets it.
    match &mut h.state_mut().ui.dialog {
        Some(Dialog::PdfImport(f)) => f.crop = [0.0, 0.0, 0.5, 1.0],
        other => panic!("no import dialog: {other:?}"),
    }
    h.run();
    assert!(h.query_by_label("Selection: 15 × 15 mm").is_some());
    h.get_by_label("Reset crop").click();
    h.run();
    assert!(h.query_by_label("Selection: 30 × 15 mm").is_some());
    match &mut h.state_mut().ui.dialog {
        Some(Dialog::PdfImport(f)) => f.crop = [0.0, 0.0, 0.5, 1.0],
        other => panic!("no import dialog: {other:?}"),
    }
    h.run();
    h.get_by_label("Import").click();
    settle_work(&mut h);
    h.run();
    assert!(h.state().ui.dialog.is_none(), "{:?}", h.state().ui.status);

    let app = h.state();
    let doc = app.session.doc(None).unwrap();
    let image = doc.elements().next().expect("the page as an element");
    assert!(matches!(image.kind, labely_core::ElementKind::Image(_)));
    // True size, centred on the 40 × 30 mm label, and selected.
    assert!((image.width_mm - 15.0).abs() < 0.05 && (image.height_mm - 15.0).abs() < 0.05);
    assert!((image.x_mm - 12.5).abs() < 0.05 && (image.y_mm - 7.5).abs() < 0.05);
    assert_eq!(app.selection(), [image.id]);
    assert_eq!(
        app.session.undo_label(None),
        Some("element.add_pdf_page"),
        "one undo step, named as ever"
    );
}

/// File → Open on a PDF goes to the import dialog while a label is open; a broken file is
/// reported and opens nothing.
#[test]
fn opening_a_pdf_offers_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().canonicalize().unwrap().join("broken.pdf");
    std::fs::write(&file, b"%PDF-1.7\nnot really").unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            file_picker: Some(std::sync::Arc::new(OpenPicker(file.clone()))),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}));
    labely_studio::menu::invoke(&mut app, "doc.open");
    wait_work(&mut app);
    assert!(app.ui.dialog.is_none());
    assert!(app.ui.status.as_ref().is_some_and(|s| s.error));

    app.run(
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 10, "height_mm": 10}),
    );
    assert!(app.run("export.pdf", json!({"path": file})).ok);
    labely_studio::menu::invoke(&mut app, "doc.open");
    wait_work(&mut app);
    assert!(matches!(
        app.ui.dialog,
        Some(labely_studio::app::Dialog::PdfImport(_))
    ));
}

/// Issue #277: a page import runs beside the UI. Cancelled, it adds nothing; when the label
/// changed under the dialog, the page is fitted to the label as it is then.
#[test]
fn a_pdf_import_fits_the_label_as_it_is_or_adds_nothing() {
    use labely_studio::app::Dialog;
    use labely_studio::work::Kind;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("page.pdf");
    let gate = GatedHub::new(&[]);
    let mut app = gated_work_app(&gate);
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    assert!(app.run("export.pdf", json!({"path": file})).ok);
    app.run("doc.new", json!({"width_mm": 20, "height_mm": 10}));
    gate.set_open(true);
    let mut h = harness(app);
    h.run();
    let start = |h: &mut Harness<'static, LabelyApp>| {
        gate.set_open(true);
        labely_studio::menu::open_document(h.state_mut(), &file);
        settle_work(h);
        settle_work(h);
        h.run();
        gate.set_open(false);
        h.get_by_label("Import").click();
        h.run_steps(3);
        assert!(h.state().work.running(Kind::PdfImport));
    };
    start(&mut h);
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, None);
    gate.set_open(true);
    settle_work(&mut h);
    assert_eq!(element_count(&h), 0);

    start(&mut h);
    assert!(matches!(h.state().ui.dialog, Some(Dialog::PdfImport(_))));
    let label = json!({"width_mm": 40, "height_mm": 30});
    assert!(h.state_mut().run("doc.set_label", label).ok);
    gate.set_open(true);
    settle_work(&mut h);
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    let doc = h.state().session.doc(None).unwrap();
    assert_eq!(doc.label.width_mm, 40.0);
    let image = doc.elements().next().expect("the page");
    assert!((image.width_mm - 30.0).abs() < 0.05, "{}", image.width_mm);
}

/// Issue #280: PDFs opened while the first one is still being read are offered one after the
/// other, in their order.
#[test]
fn pdfs_opened_in_a_row_are_offered_in_turn() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.pdf", "b.pdf", "c.pdf"].map(|name| dir.path().join(name));
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    for file in &files {
        assert!(app.run("export.pdf", json!({"path": file})).ok);
    }
    for file in &files {
        labely_studio::menu::open_document(&mut app, file);
    }
    wait_work(&mut app);
    let mut h = harness(app);
    for file in &files {
        settle_work(&mut h);
        h.run();
        match &h.state().ui.dialog {
            Some(Dialog::PdfImport(f)) => assert_eq!(f.path, file.display().to_string()),
            other => panic!("no import dialog for {}: {other:?}", file.display()),
        }
        h.get_all_by_label("Cancel").last().unwrap().click();
        h.step();
    }
    assert_eq!(h.state().ui.dialog, None);
}
