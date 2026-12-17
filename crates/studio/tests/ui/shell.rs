//! The window around the editor: home, menus, settings, theme and repaints.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_i18n::Lang;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{element_count, fresh_prefs, harness, options};

/// Issue #78: behind Home, Templates, Printers, History and Settings the document stays
/// active, but only the shortcuts that open something act.
#[test]
fn home_tab_blocks_editor_shortcuts() {
    use labely_studio::home::Page;
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let env = app.run(
        "element.add_rect",
        json!({"x_mm": 10, "y_mm": 10, "width_mm": 10, "height_mm": 6}),
    );
    let id = env.created[0];
    let mut h = harness(app);
    h.run();
    h.state_mut().select(&[id]);
    let before = h.state().session.doc(None).unwrap().clone();

    for page in [
        Page::Home,
        Page::Templates,
        Page::Printers,
        Page::History,
        Page::Settings,
    ] {
        h.state_mut().ui.home = true;
        h.state_mut().ui.home_page = page;
        h.run();
        for key in [Key::Delete, Key::ArrowRight, Key::T, Key::Escape] {
            h.key_press(key);
            h.run();
        }
        for (mods, key) in [
            (Modifiers::COMMAND, Key::D),
            (Modifiers::COMMAND, Key::Z),
            (Modifiers::COMMAND, Key::W),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::S),
        ] {
            h.key_press_modifiers(mods, key);
            h.run();
        }
        h.state_mut().select(&[]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        assert!(h.state().selection().is_empty(), "{page:?}: select all ran");
        h.state_mut().select(&[id]);
        let doc = h
            .state()
            .session
            .doc(None)
            .expect("the document stays open");
        assert_eq!(
            serde_json::to_value(doc).unwrap(),
            serde_json::to_value(&before).unwrap(),
            "{page:?}: the hidden document was edited"
        );
        assert!(h.state().ui.dialog.is_none(), "{page:?}");
        assert!(h.state().ui.home, "{page:?}");
    }

    // The shortcuts that open something still act on the home tab.
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run();
    assert!(
        h.state().ui.dialog.is_some(),
        "Cmd+N opens the new label dialog"
    );
    h.state_mut().ui.dialog = None;
    h.run();

    // Back in the editor the shortcuts act again.
    h.state_mut().ui.home = false;
    h.run();
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(element_count(&h), 0);
}

#[test]
fn menus_are_generated_and_localised() {
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            lang: Some(Lang::Hu),
            ..options()
        },
    );
    app.run("doc.new", json!({"width_mm": 40, "height_mm": 20}));
    let mut h = harness(app);
    h.run();
    // The menu, not the rail's "Beszúrás" tab.
    h.get_all_by_label("Beszúrás").next().unwrap().click();
    h.run();
    // Not the palette's "+ Vonalkód" button.
    h.get_all_by_label_contains("Vonalkód")
        .find(|n| !format!("{n:?}").contains("+ Vonalk"))
        .unwrap()
        .click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    assert_eq!(doc.elements().next().unwrap().kind.type_name(), "barcode");
}

#[test]
fn prefs_restore_language_and_label_colour() {
    let prefs = fresh_prefs();
    std::fs::write(
        &prefs,
        r#"{"recent": [], "units": "mm", "lang": "hu", "label_color": [255, 236, 140]}"#,
    )
    .unwrap();
    // `--lang` wins over the saved language, for that run only.
    let start = |lang| {
        LabelyApp::new(
            None,
            StudioOptions {
                prefs_file: Some(prefs.clone()),
                lang,
                ..options()
            },
        )
    };
    let app = start(Some(Lang::De));
    assert_eq!(app.i18n.lang(), Lang::De);
    assert_eq!(app.lang_choice(), Some(Lang::Hu));
    let app = start(None);
    assert_eq!(app.i18n.lang(), Lang::Hu);
    assert_eq!(app.ui.label_color, [255, 236, 140]);

    // Picking a language in View → Language saves it.
    let mut h = harness(app);
    h.run();
    h.get_by_label("Nézet").click();
    h.run();
    h.get_by_label("Nyelv").hover();
    h.run();
    h.get_by_label("English").click();
    h.run();
    assert_eq!(h.state().i18n.lang(), Lang::En);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&prefs).unwrap()).unwrap();
    assert_eq!(saved["lang"], "en");
    assert_eq!(saved["label_color"], json!([255, 236, 140]));

    // "System language" clears the choice, so the next start follows the system again.
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("Language").hover();
    h.run();
    h.get_by_label("System language").click();
    h.run();
    assert_eq!(h.state().lang_choice(), None);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&prefs).unwrap()).unwrap();
    assert!(saved["lang"].is_null());
}

#[test]
fn home_pages_settings_printers_history() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    // Settings: the units switch is stored in the preferences.
    h.get_by_label("Settings").click();
    h.run();
    h.get_by_label("Inches").click();
    h.run();
    assert_eq!(h.state().prefs.units, labely_studio::prefs::Units::Inch);
    // Printers: no printer yet, a manual address field.
    h.get_by_label("Printers").click();
    h.run();
    assert!(h.query_by_label("Search for printers").is_some());
    assert!(h.query_by_label("No printer connected.").is_some());
    // History page from the nav.
    h.get_by_label("History").click();
    h.run();
    assert_eq!(h.state().ui.home_page, labely_studio::home::Page::History);
}

#[test]
fn settings_theme_switches_palette_and_is_stored() {
    use labely_studio::{prefs::ThemePref, theme};
    let prefs = fresh_prefs();
    let opts = || StudioOptions {
        prefs_file: Some(prefs.clone()),
        ..options()
    };
    let mut h = harness(LabelyApp::new(None, opts()));
    h.run();
    // Default: follow the system, which tests do not report, so light.
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    assert_eq!(theme::pal(), &theme::LIGHT);
    h.get_by_label("Settings").click();
    h.run();
    h.get_by_label("Dark").click();
    h.run();
    assert_eq!(h.state().prefs.theme, ThemePref::Dark);
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    assert!(h.ctx.global_style().visuals.dark_mode);
    assert_eq!(h.ctx.global_style().visuals.panel_fill, theme::DARK.surface);
    assert_eq!(theme::pal(), &theme::DARK);
    // Stored: a new studio on the same prefs file starts dark.
    let mut h2 = harness(LabelyApp::new(None, opts()));
    h2.run();
    assert_eq!(h2.ctx.theme(), egui::Theme::Dark);
    h.get_by_label("Light").click();
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    assert_eq!(theme::pal(), &theme::LIGHT);
}

/// A harness that runs whole frames, window title included, as `eframe` does.
fn frame_harness(app: LabelyApp) -> Harness<'static, LabelyApp> {
    Harness::builder()
        .with_size(vec2(1280.0, 860.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(|ui, app: &mut LabelyApp| app.frame(ui), app)
}

/// When the next repaint of the window is due, and the titles sent in the last frame.
fn last_frame(h: &Harness<'_, LabelyApp>) -> (std::time::Duration, Vec<String>) {
    let out = &h.output().viewport_output[&egui::ViewportId::ROOT];
    let titles = out
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::ViewportCommand::Title(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    (out.repaint_delay, titles)
}

/// An idle window asks for no further frame, and the title is sent only when it changes.
#[test]
fn idle_window_does_not_repaint() {
    let mut h = frame_harness(LabelyApp::new(None, options()));
    // `run` panics if the window keeps asking for immediate repaints.
    h.run();
    h.step();
    let (delay, titles) = last_frame(&h);
    assert_eq!(delay, std::time::Duration::MAX, "idle on the home tab");
    assert!(titles.is_empty(), "{titles:?}");

    assert!(
        h.state_mut()
            .run(
                "doc.new",
                json!({"name": "Idle", "width_mm": 40, "height_mm": 30})
            )
            .ok
    );
    h.step();
    assert_eq!(last_frame(&h).1, ["Idle • — Labely"]);
    h.run();
    h.step();
    let (delay, titles) = last_frame(&h);
    assert_eq!(delay, std::time::Duration::MAX, "idle in the editor");
    assert!(titles.is_empty(), "{titles:?}");

    // Another active document: the title follows once.
    assert!(
        h.state_mut()
            .run(
                "doc.new",
                json!({"name": "Second", "width_mm": 40, "height_mm": 30})
            )
            .ok
    );
    h.step();
    assert_eq!(last_frame(&h).1, ["Second • — Labely"]);
    h.step();
    assert!(last_frame(&h).1.is_empty());
}

/// A status message schedules the repaint that removes it; nothing else would wake the window.
#[test]
fn status_message_schedules_its_expiry() {
    let mut h = frame_harness(LabelyApp::new(None, options()));
    h.run();
    h.state_mut().set_status("Saved", false);
    h.run();
    h.step();
    let (delay, _) = last_frame(&h);
    assert!(
        delay > std::time::Duration::ZERO && delay <= labely_studio::shell::STATUS_SHOWN,
        "{delay:?}"
    );
}
