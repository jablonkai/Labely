//! Labels opened for printing (ADR-0058) and what the home tab covers.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{
    asked_template, drop_file, element_count, harness, options, settle_devices, tiny_png,
    wait_devices,
};

/// `--print-mode FILE` opens the operator screen (issue #222, ADR-0058): the asked fields,
/// the preview and Print, and nothing that edits the label. What is typed reaches the
/// preview and the job; the document and its file stay as they were.
#[test]
fn print_mode_fills_in_and_prints_without_editing() {
    let dir = tempfile::tempdir().unwrap();
    let path = asked_template(dir.path(), true);
    let saved = std::fs::read(&path).unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            open: Some(path.clone()),
            print_mode: true,
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    let out = dir.path().join("out");
    app.ui.print.address = format!("fake:{}", out.display());
    let mut h = harness(app);
    h.run();
    assert!(h.state().operating());
    assert!(h.query_by_label("Fill in before printing").is_some());
    assert!(h.query_by_label("Preview (as printed)").is_some());
    // No editing surface: only a File menu, no Edit or Insert menu, no inspector.
    assert!(h.query_by_label("File").is_some());
    for gone in ["Edit", "Insert", "Arrange", "Save as…", "Undo"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} is shown");
    }
    assert!(h.state().ui.last_view.is_none(), "no canvas");
    // Editor shortcuts do nothing.
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    assert!(h.state().selection().is_empty());
    let field = h.get_by_label("Lot number");
    field.focus();
    field.type_text("L-7");
    h.run();
    assert_eq!(
        h.state().raster().unwrap().values["lot"],
        "L-7",
        "the preview shows it"
    );
    h.get_by_label("Print 1 label").click();
    settle_devices(&mut h);
    h.run_steps(3);
    let job = h.state().session.jobs().list()[0].clone();
    h.state().session.jobs().wait(&job.id, None).unwrap();
    // The job got the value; the screen stays for the next label.
    let address = h.state().ui.print.address.clone();
    let app = h.state_mut();
    assert!(
        app.run(
            "print.submit",
            json!({"address": address, "variables": {"lot": "L-7"}})
        )
        .ok
    );
    let page = |n: u32| std::fs::read(out.join(format!("job-000{n}/page-01.png"))).unwrap();
    assert_eq!(page(1), page(2), "the typed value was printed");
    assert!(app.operating());
    assert!(!app.session.is_dirty(None), "the document is not dirty");
    assert_eq!(app.session.doc(None).unwrap().variables["lot"], "");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        saved,
        "the file is untouched"
    );
}

/// "Edit template…" asks first, then opens the full editor on the same document.
#[test]
fn operator_screen_leaves_for_the_editor_after_asking() {
    let dir = tempfile::tempdir().unwrap();
    let path = asked_template(dir.path(), false);
    let mut app = LabelyApp::new(None, options());
    assert!(app.open_for_printing(&path));
    let mut h = harness(app);
    h.run();
    // Nothing is asked for: the screen says so.
    assert!(
        h.query_by_label("This label has nothing to fill in. Set the count and print.")
            .is_some()
    );
    h.get_by_label("Edit template…").click();
    h.run();
    assert!(h.query_by_label("Edit the template?").is_some());
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().operating(), "Cancel keeps the operator screen");
    h.get_by_label("Edit template…").click();
    h.run();
    h.get_by_label("Edit template").click();
    h.run_steps(3);
    assert!(!h.state().operating());
    assert!(h.state().editing());
    assert!(
        h.query_by_label("Edit").is_some(),
        "the editor's menus are back"
    );
}

/// A label opened for printing from `dir`, with an element selected and something to undo
/// and to paste, as an agent's edit and a copy in another label leave it.
fn locked_app(dir: &std::path::Path) -> LabelyApp {
    let path = asked_template(dir, true);
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            paper_file: Some(dir.join("papers.json")),
            ..options()
        },
    );
    assert!(app.open_for_printing(&path));
    let rect = json!({"x_mm": 1, "y_mm": 12, "width_mm": 5, "height_mm": 5});
    let created = app.run_as_agent("element.add_rect", rect).created;
    app.select(&created);
    app.ui.clipboard = Some(labely_studio::menu::Copied {
        doc_id: "doc0".into(),
        text: "pasted".into(),
        pastes: 0,
    });
    app
}

/// A harness with the home tab in front or not: the first frame brings a new document up.
fn home_harness(app: LabelyApp, home: bool) -> Harness<'static, LabelyApp> {
    let mut h = harness(app);
    h.run();
    h.state_mut().ui.home = home;
    h.run();
    assert_eq!(h.state().editing(), !home);
    h
}

fn active_doc(h: &Harness<'_, LabelyApp>) -> serde_json::Value {
    serde_json::to_value(h.state().session.doc(None).unwrap()).unwrap()
}

/// Issue #257: on the home tab the menus act on nothing hidden behind it, neither a label
/// opened for printing nor one in the editor; what opens something still works.
#[test]
fn home_tab_menus_leave_the_hidden_document_alone() {
    use labely_studio::menu::{MENUS, command_label, parse_shortcut};
    const OPEN: [&str; 8] = [
        "doc.new",
        "doc.open",
        "template.new",
        "job.history",
        "paper.list",
        "device.scan",
        "paper.detect",
        "device.calibrate",
    ];
    let disabled = |h: &Harness<'_, LabelyApp>, label: &str| {
        h.query_all_by_label(label)
            .any(|n| n.accesskit_node().is_disabled())
    };
    let dir = tempfile::tempdir().unwrap();
    for locked in [true, false] {
        let mut app = locked_app(dir.path());
        if !locked {
            app.edit_template();
        }
        let mut h = home_harness(app, true);
        let before = active_doc(&h);
        for menu in MENUS {
            let title = h.state().i18n.t(&format!("menu-{menu}"));
            h.get_all_by_label(&title).next().unwrap().click();
            h.run();
            for e in labely_core::Registry::builtin().entries() {
                if e.meta.menu != Some(*menu) || OPEN.contains(&e.id) {
                    continue;
                }
                let mut label = command_label(&h.state().i18n, e.id);
                if let Some(sc) = e.meta.shortcut.and_then(parse_shortcut) {
                    label = format!("{label} {}", h.ctx.format_shortcut(&sc));
                }
                assert!(disabled(&h, &label), "{} is enabled", e.id);
            }
            let extra: &[&str] = match *menu {
                "file" => &["action-save-as", "share-link"],
                "insert" => &[
                    "action-insert-date",
                    "action-insert-time",
                    "action-insert-serial",
                    "action-insert-code-from-image",
                ],
                "edit" => &[
                    "action-copy",
                    "action-cut",
                    "action-paste",
                    "action-select-all",
                ],
                "arrange" => &[
                    "action-mirror-vertical",
                    "menu-align",
                    "distribute-horizontal",
                    "distribute-vertical",
                ],
                _ => &[],
            };
            for key in extra {
                let label = h.state().i18n.t(key);
                assert!(
                    h.query_all_by_label_contains(&label)
                        .any(|n| n.accesskit_node().is_disabled()),
                    "{key} is enabled"
                );
            }
            h.key_press(Key::Escape);
            h.run();
        }
        assert_eq!(active_doc(&h), before);

        // New label… still works from the menu, and the new label can be edited.
        h.get_all_by_label("File").next().unwrap().click();
        h.run();
        h.get_all_by_label_contains("New label…")
            .next()
            .unwrap()
            .click();
        h.run();
        h.get_by_label("Create").click();
        h.run();
        assert!(h.state().can_edit_active());
        h.key_press(Key::T);
        h.run();
        assert_eq!(element_count(&h), 1);
    }
}

/// Issue #257: files dropped or opened, the clipboard and the editor's shortcuts leave a
/// label opened for printing alone, on its screen and behind the home tab; another document
/// still opens.
#[test]
fn a_label_opened_for_printing_takes_no_files_or_pastes() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let files = [
        file("page.pdf", b"%PDF-1.7\n"),
        file("logo.png", &tiny_png()),
        file("rows.csv", b"name\nA\n"),
    ];
    for home in [false, true] {
        let mut h = home_harness(locked_app(dir.path()), home);
        let before = active_doc(&h);
        let refused = |h: &Harness<'_, LabelyApp>, name: &str| {
            assert!(h.state().ui.dialog.is_none(), "{name}");
            let status = h.state().ui.status.as_ref().expect("a message");
            assert_eq!(
                status.text,
                format!("Open a label for editing to add {name}.")
            );
        };
        for path in &files {
            drop_file(&mut h, path, None);
            refused(&h, path.file_name().unwrap().to_str().unwrap());
        }
        h.state_mut().ui.status = None;
        labely_studio::menu::open_document(h.state_mut(), &files[0]);
        refused(&h, "page.pdf");

        h.event(egui::Event::Paste("text".into()));
        let image = egui::ColorImage::new([3, 3], vec![egui::Color32::RED; 9]);
        h.event(egui::Event::PasteImage(std::sync::Arc::new(image)));
        h.event(egui::Event::Cut);
        h.run();
        for key in [Key::Delete, Key::ArrowRight, Key::T] {
            h.key_press(key);
            h.run();
        }
        for key in [Key::Z, Key::D, Key::S] {
            h.key_press_modifiers(Modifiers::COMMAND, key);
            h.run();
        }
        assert_eq!(active_doc(&h), before, "home: {home}");
        assert!(h.state().session.is_dirty(None), "nothing was saved");

        drop_file(&mut h, &dir.path().join("shelf.labely"), None);
        h.run();
        assert_eq!(h.state().session.doc_ids().count(), 2);
        assert!(h.state().can_edit_active(), "the opened file is editable");
    }
}

/// Issue #257: a detected roll changes a label opened for printing neither by itself nor
/// from the printers page or the paper library. A label in the editor still takes it, also
/// when the printer is connected from the home tab (ADR-0041).
#[test]
fn detected_paper_leaves_a_label_opened_for_printing_alone() {
    use labely_studio::devices::AfterConnect;
    let dir = tempfile::tempdir().unwrap();
    let mut app = locked_app(dir.path());
    let address = "sim:niimbot.b21_pro";
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let env = app.run("paper.detect", json!({}));
    let barcode = env.result.unwrap()["barcode"].as_str().unwrap().to_owned();
    let link = json!({"barcode": barcode, "id": "std:25x25-round"});
    assert!(app.run("paper.link", link).ok);
    app.prefs.auto_apply_paper = true;
    let width = |app: &LabelyApp| app.session.doc(None).unwrap().label.width_mm;
    let connect = |app: &mut LabelyApp| {
        assert!(app.run("device.disconnect", json!({"address": address})).ok);
        let then = AfterConnect {
            detect: true,
            ..AfterConnect::default()
        };
        labely_studio::menu::connect(app, address, then);
        wait_devices(app);
        assert!(app.ui.detected.is_some(), "the roll was read");
    };

    for home in [false, true] {
        app.ui.home = home;
        connect(&mut app);
        labely_studio::paper::detect_and_apply(&mut app, None);
        wait_devices(&mut app);
        assert_eq!(app.ui.detected.as_ref().unwrap()["matches_label"], false);
        assert_eq!(width(&app), 30.0, "home: {home}");
    }

    // The printers page says that the roll differs, without "Use"; so does the library.
    app.ui.home_page = labely_studio::home::Page::Printers;
    let mut h = home_harness(app, true);
    let mismatch = "The label has a different size or type.";
    assert!(h.query_by_label(mismatch).is_some());
    assert!(h.query_by_label("Use").is_none());
    labely_studio::paper::open_library(h.state_mut(), None);
    h.run();
    assert!(h.query_by_label("Label paper").is_some());
    assert!(h.query_all_by_label("Use").next().is_none());
    h.get_by_label("Close").click();
    h.run();

    // Once it is open for editing, both are back and the roll is applied.
    h.state_mut().edit_template();
    h.run();
    assert!(h.query_by_label("Use").is_some());
    let app = h.state_mut();
    assert!(app.ui.home);
    connect(app);
    assert_eq!(width(app), 25.0);
}

/// Issue #274: the operator screen has no printers panel, so the pill opens the page.
#[test]
fn the_printer_pill_works_on_the_operator_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    assert!(app.open_for_printing(&asked_template(dir.path(), false)));
    let mut h = harness(app);
    h.run();
    h.get_by_label("No printer connected").click();
    h.run();
    assert!(h.state().ui.home);
    assert_eq!(h.state().ui.home_page, labely_studio::home::Page::Printers);
    assert!(h.state().locked());
}
