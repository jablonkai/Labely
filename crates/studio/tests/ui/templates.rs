//! The template gallery.

use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{harness, options, tap, wait_devices};

#[test]
fn template_gallery_open_save_and_manage() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            template_dir: Some(dir.path().to_path_buf()),
            ..options()
        },
    ));
    h.run();
    // Home → template library page → select a starter and open it.
    h.get_by_label("New from template…").click();
    h.run();
    assert!(h.query_all_by_label("Starter templates").next().is_some());
    tap(&mut h, "Price tag");
    h.run();
    h.get_by_label("Open").click();
    h.run();
    let doc = h.state().session.doc(None).expect("opened from template");
    assert_eq!(doc.name, "Price tag");
    assert_eq!(doc.elements().count(), 3);
    assert!(h.state().ui.dialog.is_none());

    // File → Save as template… into a new folder.
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Save as template…").click();
    h.run();
    let folder = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Folder");
    folder.focus();
    folder.type_text("Shop");
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(dir.path().join("Shop/Price tag.labely").is_file());
    // Saving again asks before replacing.
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Save as template…").click();
    h.run();
    let folder = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Folder");
    folder.focus();
    folder.type_text("Shop");
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(h.query_by_label("Replace").is_some());
    h.get_by_label("Replace").click();
    h.run();
    assert!(h.state().ui.dialog.is_none());

    // The gallery lists the folder; delete the template there.
    h.get_by_label("File").click();
    h.run();
    h.get_by_label_contains("New from template…").click();
    h.run();
    h.get_by_label("Shop").click();
    h.run();
    h.get_by_label("Price tag").click();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(!dir.path().join("Shop/Price tag.labely").exists());
}

#[test]
fn templates_for_the_loaded_roll_come_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            paper_file: Some(dir.path().join("papers.json")),
            ..options()
        },
    );
    let env = app.run("device.connect", json!({"address": "sim:niimbot.b21_pro"}));
    assert!(env.ok, "{:?}", env.error);
    let env = app.run("paper.detect", json!({}));
    let barcode = env.result.unwrap()["barcode"].as_str().unwrap().to_owned();
    assert!(
        app.run("paper.link", json!({"barcode": barcode, "id": "std:50x15"}))
            .ok
    );
    labely_studio::paper::detect(&mut app, None);
    wait_devices(&mut app);
    let mut h = harness(app);
    h.run();
    // Home: the starters that fit the 50×15 roll lead, marked as fitting.
    let fitting = h
        .query_all_by_label_contains("50 × 15 mm · Fits the roll")
        .count();
    assert!(fitting >= 5, "{fitting}");
    assert!(
        h.query_by_label("Pantry bin · 50 × 15 mm · Fits the roll")
            .is_some()
    );
    // Eight cards: the seven that fit, then the first other starter; the rest wait in "All".
    assert!(h.query_by_label("Jar · 40 × 30 mm").is_some());
    assert!(h.query_by_label_contains("Spice · ").is_none(), "capped");

    // Library page: the category filter.
    h.get_by_label("New from template…").click();
    h.run();
    assert!(h.query_by_label("Jar").is_some());
    h.get_by_label("Cables").click();
    h.run();
    assert!(h.query_by_label("Jar").is_none());
    assert!(h.query_by_label("Patch panel").is_some());
    h.get_by_label("All").click();
    h.run();
    assert!(h.query_by_label("Jar").is_some());
}
