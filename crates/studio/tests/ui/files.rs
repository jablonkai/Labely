//! Tabs, files, dropped files and pasted images.

use base64::Engine as _;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{
    ScriptedPicker, add_rect, close_window, drop_file, element_count, harness, new_doc, options,
    settle_work, tiny_png, wait_work,
};

#[test]
fn tabs_switch_and_close_with_confirmation() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    new_doc(&mut h, "Alpha");
    new_doc(&mut h, "Beta");
    assert_eq!(h.state().session.doc(None).unwrap().name, "Beta");
    // Never-saved documents carry the unsaved mark, as in the window title.
    h.get_by_label("Alpha •").click();
    h.run();
    assert_eq!(h.state().session.doc(None).unwrap().name, "Alpha");

    // An edited document asks before closing; "Cancel" keeps it, "Don't save" closes it.
    h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().session.doc_ids().count(), 2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Don’t save").click();
    h.run();
    let names: Vec<_> = h
        .state()
        .session
        .doc_ids()
        .map(|id| h.state().session.doc(Some(id)).unwrap().name.clone())
        .collect();
    assert_eq!(names, ["Beta"]);
    // An empty new document closes without asking.
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    assert_eq!(h.state().session.doc_ids().count(), 0);
}

fn picker_harness() -> (Harness<'static, LabelyApp>, std::sync::Arc<ScriptedPicker>) {
    let picker = std::sync::Arc::new(ScriptedPicker::default());
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            file_picker: Some(picker.clone()),
            ..options()
        },
    ));
    h.run();
    (h, picker)
}

/// Issue #103: Save and Save As ask for a file through the injected picker.
#[test]
fn save_as_asks_for_a_file_and_writes_there() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a.labely"), dir.path().join("b.labely"));
    let (mut h, picker) = picker_harness();
    new_doc(&mut h, "Shelf");
    add_rect(&mut h);

    // A cancelled dialog saves nothing; the document's name is the suggested file name.
    picker.answer(None);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    h.run();
    assert_eq!(picker.asked(), ["Shelf.labely"]);
    assert!(h.state().session.is_dirty(None));
    assert_eq!(h.state().session.doc_path(None), None);

    // Save on a document without a file asks too, and writes to the picked file.
    picker.answer(Some(&first));
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    assert_eq!(picker.asked().len(), 2);
    assert!(first.is_file());
    assert!(!h.state().session.is_dirty(None));
    assert_eq!(h.state().session.doc_path(None), Some(first.as_path()));

    // With a file, Save writes there without asking.
    add_rect(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    assert_eq!(picker.asked().len(), 2);
    assert!(!h.state().session.is_dirty(None));

    // Save As asks again and moves the document to the new file.
    picker.answer(Some(&second));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    h.run();
    assert_eq!(picker.asked().len(), 3);
    assert!(second.is_file());
    assert_eq!(h.state().session.doc_path(None), Some(second.as_path()));
}

/// Issue #103: "Save" in the unsaved-changes dialog of a document that never had a file.
#[test]
fn closing_saves_a_new_document_to_the_picked_file() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let (tab_file, quit_file) = (dir.path().join("tab.labely"), dir.path().join("q.labely"));
    let (mut h, picker) = picker_harness();
    new_doc(&mut h, "Kept");
    add_rect(&mut h);
    let kept = h.state().session.active_doc_id().unwrap().to_owned();
    new_doc(&mut h, "Closed");
    add_rect(&mut h);

    // Closing the tab: a cancelled dialog keeps the document, a picked file saves and closes.
    picker.answer(None);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(h.state().session.doc_ids().count(), 2);
    assert!(h.state().session.is_dirty(None));
    picker.answer(Some(&tab_file));
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(tab_file.is_file());
    assert_eq!(h.state().session.doc_ids().collect::<Vec<_>>(), [&kept]);

    // Closing the window: a cancelled dialog keeps the window and the changes.
    picker.answer(None);
    assert!(close_window(&mut h));
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(kept.clone()))
    );
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert!(h.state().session.is_dirty(Some(&kept)));
    // A picked file saves the document, and the window closes.
    picker.answer(Some(&quit_file));
    assert!(close_window(&mut h));
    h.get_by_label("Save").click();
    h.run();
    assert!(quit_file.is_file());
    assert!(!h.state().session.is_dirty(Some(&kept)));
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!close_window(&mut h));
    assert_eq!(
        picker.asked(),
        [
            "Closed.labely",
            "Closed.labely",
            "Kept.labely",
            "Kept.labely"
        ]
    );
}

#[test]
fn recent_files_are_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shelf.labely");
    let opts = options();
    let prefs = opts.prefs_file.clone().unwrap();
    let mut h = harness(LabelyApp::new(None, opts.clone()));
    h.run();
    new_doc(&mut h, "Shelf");
    assert!(h.state_mut().run("doc.save", json!({"path": file})).ok);
    h.state_mut().run("doc.close", json!({}));
    h.run();

    // A new studio run sees the file on the welcome panel.
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            prefs_file: Some(prefs),
            ..opts
        },
    ));
    h.run();
    assert_eq!(h.state().prefs.recent, std::slice::from_ref(&file));
    h.get_by_label("shelf.labely").click();
    h.run();
    assert_eq!(h.state().session.doc(None).unwrap().name, "Shelf");

    // A file that is gone leaves the list.
    h.state_mut().run("doc.close", json!({}));
    std::fs::remove_file(&file).unwrap();
    h.run();
    h.get_by_label("shelf.labely").click();
    h.run();
    assert!(h.state().prefs.recent.is_empty());
    assert!(h.state().session.active_doc_id().is_none());
}

/// Issue #224: an image file dropped on the label becomes an image element centred where
/// it was dropped, in one undo step.
#[test]
fn dropped_image_is_added_where_it_lands() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("logo.png");
    std::fs::write(&png, tiny_png()).unwrap();
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    let view = h.state().ui.last_view.expect("canvas drawn");
    drop_file(&mut h, &png, Some(view.to_screen(15.0, 12.0)));
    let doc = h.state().session.doc(None).unwrap();
    let e = doc.elements().next().expect("image added").clone();
    assert!(matches!(e.kind, labely_core::ElementKind::Image(_)));
    let (cx, cy) = (e.x_mm + e.width_mm / 2.0, e.y_mm + e.height_mm / 2.0);
    assert!(
        (cx - 15.0).abs() < 0.2 && (cy - 12.0).abs() < 0.2,
        "centred at {cx}, {cy}"
    );
    assert_eq!(h.state().selection(), vec![e.id]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(element_count(&h), 0, "one undo step");
}

/// A dropped `.labely` opens; a file Labely cannot use says so.
#[test]
fn dropped_document_opens_and_unknown_files_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let doc_path = dir.path().join("dropped.labely");
    let mut writer = LabelyApp::new(None, options());
    writer.run(
        "doc.new",
        json!({"width_mm": 40, "height_mm": 12, "name": "Dropped"}),
    );
    assert!(writer.run("doc.save", json!({"path": doc_path})).ok);

    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    drop_file(&mut h, &doc_path, None);
    let doc = h.state().session.doc(None).expect("document opened");
    assert_eq!(doc.label.width_mm, 40.0);

    let other = dir.path().join("notes.docx");
    std::fs::write(&other, b"x").unwrap();
    drop_file(&mut h, &other, None);
    let status = h.state().ui.status.as_ref().expect("a message");
    assert!(status.error);
    assert_eq!(status.text, "Labely can’t use notes.docx.");
}

/// While a file hovers over the window, a hint says what a drop does.
#[test]
fn hovering_a_file_shows_the_drop_hint() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("/tmp/logo.png".into()),
        mime: String::new(),
    });
    // egui repaints every frame while a file hovers.
    h.run_steps(2);
    assert!(h.query_by_label("Drop to add the image").is_some());
    h.input_mut().hovered_files.clear();
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("/tmp/a.labely".into()),
        mime: String::new(),
    });
    h.run_steps(2);
    assert!(h.query_by_label("Drop to open").is_some());
    h.input_mut().hovered_files.clear();
    h.run();
    assert!(h.query_by_label("Drop to open").is_none());
}

/// The drop hint on screen while `files` hover.
fn hint_for(h: &mut Harness<'static, LabelyApp>, files: &[&str]) -> &'static str {
    h.input_mut().hovered_files = files
        .iter()
        .map(|f| egui::HoveredFile {
            path: Some(f.into()),
            mime: String::new(),
        })
        .collect();
    h.run_steps(2);
    let shown: Vec<_> = [OPEN, IMAGE, DATA, REFUSED]
        .into_iter()
        .filter(|text| h.query_by_label(text).is_some())
        .collect();
    h.input_mut().hovered_files.clear();
    h.run();
    assert_eq!(shown.len(), 1, "{files:?}: {shown:?}");
    shown[0]
}

const OPEN: &str = "Drop to open";
const IMAGE: &str = "Drop to add the image";
const DATA: &str = "Drop to attach the data";
const REFUSED: &str = "Labely can’t use this file";

/// Issue #350: the hint promises only what the drop does, for every kind of file and for
/// several at once, in the editor and where no label can be edited.
#[test]
fn the_drop_hint_agrees_with_the_drop() {
    let cases: [(&[&str], &str, &str); 8] = [
        (&["a.pdf"], OPEN, REFUSED),
        (&["a.png"], IMAGE, REFUSED),
        (&["a.xlsx"], DATA, REFUSED),
        (&["a.labely"], OPEN, OPEN),
        (&["a.docx"], REFUSED, REFUSED),
        (&["a.docx", "a.png"], IMAGE, REFUSED),
        (&["a.pdf", "a.labely"], OPEN, OPEN),
        (&["a.csv", "a.pdf"], DATA, REFUSED),
    ];
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    for (files, _, home) in cases {
        assert_eq!(hint_for(&mut h, files), home, "no label open: {files:?}");
    }
    new_doc(&mut h, "Shelf");
    for (files, editor, _) in cases {
        assert_eq!(hint_for(&mut h, files), editor, "editor: {files:?}");
    }
    h.state_mut().ui.home = true;
    h.run();
    for (files, _, home) in cases {
        assert_eq!(hint_for(&mut h, files), home, "home tab: {files:?}");
    }
    h.state_mut().ui.home = false;
    h.state_mut().doc_view_mut().operator = true;
    h.run();
    for (files, _, home) in cases {
        assert_eq!(hint_for(&mut h, files), home, "for printing: {files:?}");
    }
}

/// Issue #350: a refused PDF does not keep a label dropped with it from opening.
#[test]
fn a_label_dropped_after_a_refused_pdf_opens() {
    let dir = tempfile::tempdir().unwrap();
    let label = dir.path().join("a.labely");
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 40, "height_mm": 12}));
    assert!(app.run("doc.save", json!({"path": label})).ok);

    let mut app = LabelyApp::new(None, options());
    let pdf = dir.path().join("a.pdf");
    labely_studio::drop::drop_files(&mut app, std::slice::from_ref(&pdf), None);
    let status = app.ui.status.as_ref().expect("a message");
    assert_eq!(status.text, "Open a label for editing to add a.pdf.");
    labely_studio::drop::drop_files(&mut app, &[pdf, label], None);
    assert_eq!(app.session.doc(None).expect("opened").label.width_mm, 40.0);
}

/// Issue #224: an image pasted from the clipboard (egui's `PasteImage`, sent when the
/// clipboard holds no text) becomes an image element in the middle of the label.
#[test]
fn pasted_clipboard_image_becomes_an_image_element() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    let image = egui::ColorImage::new([3, 3], vec![egui::Color32::RED; 9]);
    h.event(egui::Event::PasteImage(std::sync::Arc::new(image)));
    settle_work(&mut h);
    h.run();
    assert_eq!(h.state().selection().len(), 1, "the image is selected");
    let doc = h.state().session.doc(None).unwrap();
    let e = doc.elements().next().expect("image pasted").clone();
    let labely_core::ElementKind::Image(img) = &e.kind else {
        panic!("not an image: {e:?}");
    };
    assert_eq!(doc.assets[&img.asset].mime, "image/png");
    let (cx, cy) = (e.x_mm + e.width_mm / 2.0, e.y_mm + e.height_mm / 2.0);
    assert!((cx - 25.0).abs() < 0.2 && (cy - 15.0).abs() < 0.2);
}

/// Issue #277: a pasted image goes to the label it was pasted on, not to the one in front
/// when it is encoded.
#[test]
fn a_pasted_image_stays_with_its_label() {
    let mut app = LabelyApp::new(None, options());
    let mut ids = Vec::new();
    for _ in 0..2 {
        app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}));
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    let image = std::sync::Arc::new(egui::ColorImage::new([3, 3], vec![egui::Color32::RED; 9]));
    app.activate(&ids[0]);
    labely_studio::menu::paste_image(&mut app, image);
    app.activate(&ids[1]);
    wait_work(&mut app);
    let count = |id: &String| app.session.doc(Some(id)).unwrap().elements().count();
    assert_eq!((count(&ids[0]), count(&ids[1])), (1, 0));
    assert!(app.selection().is_empty());
    assert_eq!(
        app.session.undo_label(Some(&ids[0])),
        Some("element.add_image")
    );
}

/// Issue #280: images pasted in a row, before the first one is encoded, all arrive, in their
/// order and each on the label it was pasted on.
#[test]
fn images_pasted_in_a_row_all_arrive_in_order() {
    let mut app = LabelyApp::new(None, options());
    let mut ids = Vec::new();
    for _ in 0..2 {
        app.run("doc.new", json!({"width_mm": 40, "height_mm": 30}));
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    let image = |w: usize| {
        let pixels = vec![egui::Color32::RED; w];
        std::sync::Arc::new(egui::ColorImage::new([w, 1], pixels))
    };
    let mut h = harness(app);
    h.run();
    // In one frame, so no result can arrive between them.
    for w in 1..=3 {
        let paste = egui::Event::PasteImage(image(w));
        h.input_mut().events.push(paste);
    }
    h.step();
    h.state_mut().activate(&ids[0]);
    labely_studio::menu::paste_image(h.state_mut(), image(4));
    wait_work(h.state_mut());

    let widths = |id: &str| -> Vec<u32> {
        let doc = h.state().session.doc(Some(id)).unwrap();
        doc.elements()
            .map(|e| {
                let labely_core::ElementKind::Image(img) = &e.kind else {
                    panic!("not an image: {e:?}");
                };
                let png = base64::engine::general_purpose::STANDARD
                    .decode(&doc.assets[&img.asset].data_base64)
                    .unwrap();
                eframe::icon_data::from_png_bytes(&png).unwrap().width
            })
            .collect()
    };
    assert_eq!(widths(&ids[1]), [1, 2, 3]);
    assert_eq!(widths(&ids[0]), [4]);
}

/// Issue #277: nothing keeps a closed label in memory once the last one is closed.
#[test]
fn closing_the_last_label_frees_its_document() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    app.ui.show_preview = true;
    app.run_check();
    let id = app.session.active_doc_id().unwrap().to_owned();
    let mut h = harness(app);
    h.run();
    h.state_mut().ui.show_preview = false;
    h.run();
    let doc = std::sync::Arc::downgrade(&h.state().session.doc_arc(None).unwrap());
    h.state_mut().close_doc(&id);
    h.run();
    assert!(doc.upgrade().is_none());
}

/// Issue #279: the record, the found record and the table cell belong to one label. Opening
/// another one does not carry them over, and a tab switch starts at the first record.
#[test]
fn view_state_stays_with_its_label() {
    let mut app = LabelyApp::new(None, options());
    let new = json!({"width_mm": 30, "height_mm": 20});
    app.run("doc.new", new.clone());
    let first = app.session.active_doc_id().unwrap().to_owned();
    let view = app.doc_view_mut();
    view.record = 3;
    view.found_record = Some(3);
    view.table_cell = (2, 1);

    app.run("doc.new", new);
    let second = app.session.active_doc_id().unwrap().to_owned();
    assert_eq!(app.doc_view().record, 1);
    assert_eq!(app.doc_view().found_record, None);
    assert_eq!(app.doc_view().table_cell, (0, 0));

    app.close_doc(&second);
    assert_eq!(app.session.active_doc_id(), Some(first.as_str()));
    assert_eq!(app.doc_view().record, 3);
    assert!(!app.ui.docs.contains_key(&second));

    app.run("doc.new", json!({"width_mm": 30, "height_mm": 20}));
    app.activate(&first);
    assert_eq!(app.doc_view().record, 1);
    assert_eq!(app.doc_view().found_record, Some(3));
    assert_eq!(app.doc_view().table_cell, (2, 1));
}
