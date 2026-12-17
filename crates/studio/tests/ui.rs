//! Studio UI tests with egui_kittest: menus, canvas gestures, undo, and an agent editing the
//! open document over MCP (Phase 2 exit criterion, "live in the studio").
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{Key, Modifiers, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_i18n::Lang;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

fn options() -> StudioOptions {
    StudioOptions {
        mcp: false,
        native_dialogs: false,
        lang: Some(Lang::En),
        // Never write the real app-data history from tests.
        history_dir: Some(std::env::temp_dir().join("labely-studio-test-history")),
        paper_file: Some(std::env::temp_dir().join("labely-studio-test-papers.json")),
        prefs_file: Some(fresh_prefs()),
        // Nor its recovery copies; a directory of its own per test.
        recovery_dir: Some(fresh_recovery()),
        // Nor a folder in the real Documents.
        agent_default_folder: Some(std::env::temp_dir().join("labely-studio-test-agents")),
        ..StudioOptions::default()
    }
}

fn fresh_recovery() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!(
        "labely-studio-test-recovery-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// A prefs file of its own per test: tests run in parallel.
fn fresh_prefs() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!(
        "labely-studio-test-prefs-{}-{n}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&p);
    p
}

fn harness(app: LabelyApp) -> Harness<'static, LabelyApp> {
    Harness::builder()
        .with_size(vec2(1280.0, 860.0))
        // Deterministic look: no system theme, so `System` resolves to light.
        .with_theme(egui::Theme::Light)
        .build_ui_state(|ui, app: &mut LabelyApp| app.show(ui), app)
}

/// Scroll a widget into view (the inspector is taller than the window), then click it.
fn tap(h: &mut Harness<'static, LabelyApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    h.get_by_label(label).click();
}

/// Handle the click just made, then let the printer I/O it started finish: it runs off the
/// UI thread, and its result is applied here instead of in a later frame.
fn settle_devices(h: &mut Harness<'static, LabelyApp>) {
    h.step();
    wait_devices(h.state_mut());
}

fn wait_devices(app: &mut LabelyApp) {
    assert!(
        labely_studio::devices::wait(app, std::time::Duration::from_secs(20)),
        "printer I/O did not finish"
    );
}

/// As [`settle_devices`], for exports, PDF pages and pasted images.
fn settle_work(h: &mut Harness<'static, LabelyApp>) {
    h.step();
    wait_work(h.state_mut());
    h.step();
}

fn wait_work(app: &mut LabelyApp) {
    assert!(
        labely_studio::work::wait(app, std::time::Duration::from_secs(20)),
        "the work did not finish"
    );
}

fn element_count(h: &Harness<'_, LabelyApp>) -> usize {
    h.state()
        .session
        .doc(None)
        .map_or(0, |d| d.elements().count())
}

#[test]
fn new_document_add_text_and_undo() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    h.get_by_label("New label…").click();
    h.run();
    h.get_by_label("Create").click();
    h.run();
    let doc = h.state().session.doc(None).expect("document created");
    assert_eq!(doc.label.width_mm, 50.0);
    assert_eq!(doc.label.printer_model.as_deref(), Some("niimbot.b21_pro"));

    h.key_press(Key::T);
    h.run();
    assert_eq!(element_count(&h), 1);
    assert_eq!(h.state().selection().len(), 1, "a new element is selected");
    // The properties panel shows the text kind.
    assert!(h.query_by_label("Content").is_some());

    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(element_count(&h), 0);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(element_count(&h), 1);
}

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
fn dragging_moves_and_resizes_in_one_undo_step_each() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let env = app.run(
        "element.add_rect",
        json!({"x_mm": 10, "y_mm": 10, "width_mm": 10, "height_mm": 6}),
    );
    let id = env.created[0];
    let mut h = harness(app);
    h.run();
    let view = h.state().ui.last_view.expect("canvas drawn");
    let start = view.to_screen(15.0, 13.0);
    let end = start + vec2(5.0 * view.zoom, 2.0 * view.zoom);
    drag(&mut h, start, end);
    let e = h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(id)
        .unwrap()
        .clone();
    assert!(
        (e.x_mm - 15.0).abs() < 0.2 && (e.y_mm - 12.0).abs() < 0.2,
        "moved to {e:?}"
    );
    assert_eq!(h.state().selection(), vec![id]);

    // Bottom-right handle: grow by 4 × 2 mm. (Panels may have re-laid out the canvas.)
    let view = h.state().ui.last_view.unwrap();
    let corner = view.to_screen(e.x_mm + e.width_mm, e.y_mm + e.height_mm);
    drag(
        &mut h,
        corner,
        corner + vec2(4.0 * view.zoom, 2.0 * view.zoom),
    );
    let r = h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(id)
        .unwrap()
        .clone();
    assert!(
        (r.width_mm - 14.0).abs() < 0.2 && (r.height_mm - 8.0).abs() < 0.2,
        "{r:?}"
    );
    assert!((r.x_mm - e.x_mm).abs() < 1e-9, "the opposite corner stays");

    let s = &mut h.state_mut().session;
    assert_eq!(
        s.execute("history.undo", json!({})).result.unwrap()["label"],
        "element.set_props"
    );
    assert_eq!(
        s.execute("history.undo", json!({})).result.unwrap()["label"],
        "element.move"
    );
    let back = s.doc(None).unwrap().element(id).unwrap();
    assert_eq!((back.x_mm, back.y_mm, back.width_mm), (10.0, 10.0, 10.0));
}

/// A 100 × 150 mm label with one rectangle, zoomed in until its edges are off the canvas.
fn zoomed_in() -> (Harness<'static, LabelyApp>, labely_core::ElementId) {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 100, "height_mm": 150}));
    let env = app.run(
        "element.add_rect",
        json!({"x_mm": 40, "y_mm": 65, "width_mm": 20, "height_mm": 20}),
    );
    let id = env.created[0];
    app.select(&[]);
    let mut h = harness(app);
    h.run();
    h.state_mut().ui.zoom_about(4.0, egui::Vec2::ZERO);
    h.run();
    (h, id)
}

fn rect_pos(h: &Harness<'_, LabelyApp>, id: labely_core::ElementId) -> (f64, f64) {
    let doc = h.state().session.doc(None).unwrap();
    let e = doc.element(id).unwrap();
    (e.x_mm, e.y_mm)
}

#[test]
fn zoom_keeps_the_point_under_the_cursor() {
    let (mut h, _) = zoomed_in();
    let before = h.state().ui.last_view.unwrap();
    // Off-centre, so a zoom about the middle of the canvas would move the point.
    let p = before.to_screen(50.0, 75.0) + vec2(170.0, -120.0);
    let mm = before.to_mm(p);
    h.hover_at(p);
    h.run();
    h.event(egui::Event::Zoom(1.5));
    h.run();
    let after = h.state().ui.last_view.unwrap();
    assert!((after.zoom / before.zoom - 1.5).abs() < 1e-3, "{after:?}");
    let now = after.to_mm(p);
    assert!(
        (now.0 - mm.0).abs() < 0.05 && (now.1 - mm.1).abs() < 0.05,
        "{mm:?} moved to {now:?}"
    );
    assert!(!h.state().ui.fitted);

    // The zoom buttons zoom about the middle of the canvas, and Fit centres the label again.
    let size = h.state().ui.canvas_size.unwrap();
    h.state_mut().ui.pan = egui::Vec2::ZERO;
    h.run();
    let view = h.state().ui.last_view.unwrap();
    let middle = view.to_screen(50.0, 75.0);
    h.state_mut().ui.pan = vec2(60.0, 40.0);
    h.state_mut().ui.zoom_about(1.25, egui::Vec2::ZERO);
    h.run();
    assert_eq!(h.state().ui.pan, vec2(75.0, 50.0));
    h.state_mut().ui.fit_pending = true;
    h.run();
    let fit = h.state().ui.last_view.unwrap();
    assert_eq!(h.state().ui.pan, egui::Vec2::ZERO);
    assert!(fit.to_screen(50.0, 75.0).distance(middle) < 1.0);
    assert!(100.0 * fit.zoom < size.x && 150.0 * fit.zoom < size.y);
}

#[test]
fn scroll_pans_the_canvas_and_keeps_the_label_reachable() {
    let (mut h, id) = zoomed_in();
    let before = h.state().ui.last_view.unwrap();
    let p = before.to_screen(50.0, 75.0) + vec2(200.0, 150.0);
    h.hover_at(p);
    h.run();
    let wheel = |h: &mut Harness<'static, LabelyApp>, delta: egui::Vec2| {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        h.run();
    };
    wheel(&mut h, vec2(-120.0, 90.0));
    let after = h.state().ui.last_view.unwrap();
    let moved = after.origin - before.origin;
    assert!((moved - vec2(-120.0, 90.0)).length() < 2.0, "{moved:?}");
    assert_eq!(after.zoom, before.zoom);
    assert!(!h.state().ui.fitted);

    // However far it scrolls, a strip of the label stays on the canvas.
    for _ in 0..40 {
        wheel(&mut h, vec2(-900.0, -900.0));
    }
    let far = h.state().ui.last_view.unwrap();
    let corner = far.to_screen(100.0, 150.0);
    let size = h.state().ui.canvas_size.unwrap();
    // The view was not panned at `before`, so the label's middle was at its home.
    let top_left = before.to_screen(50.0, 75.0) + vec2(0.0, 22.0) - size / 2.0;
    assert!(
        corner.x > top_left.x + 40.0 && corner.y > top_left.y + 40.0,
        "{corner:?} left the canvas at {top_left:?}"
    );
    assert_eq!(rect_pos(&h, id), (40.0, 65.0));
}

#[test]
fn middle_button_and_space_drags_pan_instead_of_editing() {
    let (mut h, id) = zoomed_in();
    let before = h.state().ui.last_view.unwrap();
    // Start on the rectangle: a plain drag from here would move it.
    let from = before.to_screen(50.0, 75.0);
    let by = vec2(-140.0, 60.0);

    h.hover_at(from);
    h.run();
    let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(button(from, true));
    h.run();
    for i in 1..=4 {
        h.hover_at(from + by * (i as f32 / 4.0));
        h.run();
    }
    h.event(button(from + by, false));
    h.run();
    let mid = h.state().ui.last_view.unwrap();
    assert!(
        ((mid.origin - before.origin) - by).length() < 1.0,
        "{mid:?}"
    );
    assert_eq!(rect_pos(&h, id), (40.0, 65.0));
    assert!(h.state().selection().is_empty());
    assert!(h.state().ui.gesture.is_none());

    let space = |pressed: bool| egui::Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let from = mid.to_screen(50.0, 75.0);
    h.event(space(true));
    h.run();
    drag(&mut h, from, from - by);
    h.event(space(false));
    h.run();
    let back = h.state().ui.last_view.unwrap();
    assert!((back.origin - before.origin).length() < 1.0, "{back:?}");
    assert_eq!(rect_pos(&h, id), (40.0, 65.0));
    assert!(h.state().selection().is_empty());

    // With Space up, the same drag edits again, through the panned mapping.
    let (mut h, id) = zoomed_in();
    h.state_mut().ui.pan = vec2(90.0, -70.0);
    h.run();
    let view = h.state().ui.last_view.unwrap();
    let from = view.to_screen(50.0, 75.0);
    drag(&mut h, from, from + vec2(5.0 * view.zoom, 0.0));
    let (x, y) = rect_pos(&h, id);
    assert!((x - 45.0).abs() < 0.2 && (y - 65.0).abs() < 0.2, "{x} {y}");
}

fn drag(h: &mut Harness<'_, LabelyApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    h.drag_at(from);
    h.run();
    for i in 1..=4 {
        h.hover_at(from + (to - from) * (i as f32 / 4.0));
        h.run();
    }
    h.drop_at(to);
    h.run();
}

#[test]
fn agent_edits_the_open_document_live() {
    let dir = tempfile::tempdir().unwrap();
    let conn = dir.path().join("mcp-connection.json");
    let root = dir.path().canonicalize().unwrap();
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            mcp: true,
            mcp_port: 0,
            agent_roots: vec![root.clone()],
            connection_file: Some(conn.clone()),
            ..options()
        },
    ));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    assert!(h.state().mcp_url().is_some(), "{:?}", h.state().ui.status);
    let info = labely_mcp::connection::read(&conn)
        .unwrap()
        .expect("connection file");

    let printed = root.join("out");
    let address = format!("fake:{}", printed.display());
    let agent = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            use rmcp::ServiceExt;
            use rmcp::model::CallToolRequestParams;
            use rmcp::transport::StreamableHttpClientTransport;
            use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
            let t = StreamableHttpClientTransport::from_config(
                StreamableHttpClientTransportConfig::with_uri(info.url.clone())
                    .auth_header(info.token.clone()),
            );
            let client = ().serve(t).await.unwrap();
            let call = |name: &str, a: serde_json::Value| {
                let p = CallToolRequestParams::new(name.to_owned())
                    .with_arguments(a.as_object().cloned().unwrap());
                let c = &client;
                async move { c.call_tool(p).await.unwrap().structured_content.unwrap() }
            };
            let mut out = Vec::new();
            out.push(call("document_new", json!({"width_mm": 40, "height_mm": 25})).await);
            out.push(
                call(
                    "command_batch",
                    json!({"steps": [
                        {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 36, "height_mm": 8, "text": "From the agent"}},
                        {"id": "element.add_code2d", "params": {"x_mm": 2, "y_mm": 11, "width_mm": 12, "height_mm": 12, "data": "42"}},
                        {"id": "selection.set", "params": {"ids": ["$1.id"]}}
                    ]}),
                )
                .await,
            );
            out.push(call("render_preview", json!({})).await);
            out.push(call("check", json!({})).await);
            out.push(call("command_run", json!({"id": "device.connect", "params": {"address": address}})).await);
            out.push(call("print", json!({"address": address})).await);
            // The user ticks "Allow agents to print"; then the same call goes through.
            let mut last = json!(null);
            for _ in 0..200 {
                last = call("print", json!({"address": address})).await;
                if last["ok"] == true {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            out.push(last);
            client.cancel().await.ok();
            out
        })
    });
    while !agent.is_finished() {
        if h.state()
            .ui
            .agent_log
            .iter()
            .any(|l| l.contains("print.submit"))
        {
            h.state_mut().ui.allow_agent_print = true;
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let out = agent.join().unwrap();
    for (i, env) in out.iter().take(5).enumerate() {
        assert_eq!(env["ok"], true, "call {i}: {env}");
    }
    assert_eq!(
        out[5]["error"]["code"], "forbidden",
        "printing is off until the user allows it"
    );
    assert_eq!(out[6]["ok"], true, "after the user allowed it: {}", out[6]);
    assert!(printed.join("job-0001/page-01.png").is_file());
    h.run();
    let app = h.state();
    let doc = app.session.doc(None).unwrap();
    assert_eq!(doc.elements().count(), 2, "the user sees the agent's label");
    assert_eq!(app.selection().len(), 1);
    assert!(app.ui.agent_log.iter().any(|l| l.contains("command.batch")));
    assert!(
        h.query_by_label_contains("From the agent").is_some(),
        "layers list shows it"
    );
}

/// Issue #265: agents get one folder by default, the user adds and removes folders in the
/// settings, and Labely's own files and hidden ones stay closed.
#[test]
fn agent_folders_are_narrow_and_the_users_choice() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let default = home.join("Documents").join("Labely");
    let more = home.join("more");
    std::fs::create_dir_all(more.join(".ssh")).unwrap();
    std::fs::write(more.join(".ssh/id_rsa"), "name\nsecret\n").unwrap();
    std::fs::write(home.join("list.csv"), "name\nAda\n").unwrap();
    let prefs = more.join("studio.json");
    let picker = std::sync::Arc::new(ScriptedPicker::default());
    let opts = || StudioOptions {
        agent_default_folder: Some(default.clone()),
        prefs_file: Some(prefs.clone()),
        file_picker: Some(picker.clone()),
        ..options()
    };
    let save = |app: &mut LabelyApp, path: &std::path::Path| {
        let env = app.run_as_agent("doc.save", json!({ "path": path }));
        env.error.map(|e| e.code.as_str().to_owned())
    };
    let forbidden = Some("forbidden".to_owned());

    let mut app = LabelyApp::new(None, opts());
    assert!(!default.exists(), "not created before an agent needs it");
    app.run_as_agent("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    assert_eq!(save(&mut app, &default.join("a.labely")), None);
    assert_eq!(save(&mut app, &home.join("a.labely")), forbidden);
    assert_eq!(save(&mut app, &more.join("a.labely")), forbidden);
    let csv = json!({ "path": home.join("list.csv") });
    assert!(!app.run_as_agent("data.attach_csv", csv.clone()).ok);
    assert!(
        app.run("data.attach_csv", csv).ok,
        "the user is not limited"
    );

    // Settings: add a folder, then remove the default one. `POST /print` jobs hold a clone.
    let jobs = app.agent_folders.clone();
    let mut h = harness(app);
    h.run();
    h.state_mut().ui.home = true;
    h.run();
    h.get_by_label("Settings").click();
    h.run();
    picker.answer(Some(&more));
    tap(&mut h, "Add folder…");
    h.run();
    let name = default.display().to_string();
    let path = h.get_by_label(&name).rect();
    let remove = h.get_by_label(&format!("Remove {name}")).rect();
    assert!(path.width() > 20.0 && path.right() <= remove.left());
    tap(&mut h, &format!("Remove {name}"));
    h.run();
    let app = h.state_mut();
    assert_eq!(app.agent_folders.list(), std::slice::from_ref(&more));
    assert_eq!(jobs.list(), std::slice::from_ref(&more));
    assert_eq!(save(app, &more.join("b.labely")), None);
    assert_eq!(save(app, &default.join("b.labely")), forbidden);
    assert_eq!(
        save(app, &prefs),
        forbidden,
        "the preferences hold the list"
    );
    let key = json!({ "path": more.join(".ssh/id_rsa") });
    assert!(!app.run_as_agent("data.attach_csv", key).ok);
    drop(h);

    // Kept for the next run; `--agent-root` replaces them for one.
    let app = LabelyApp::new(None, opts());
    assert_eq!(app.agent_folders.list(), [more]);
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            agent_roots: vec![home.clone()],
            ..opts()
        },
    );
    app.remove_agent_folder(&home);
    assert_eq!(app.agent_folders.list(), [home]);
}

#[test]
fn data_panel_binds_and_insert_date() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "data.attach_csv",
        json!({"text": "name,sku\nApple,A1\nPear,P2\n"}),
    );
    app.run(
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 40, "height_mm": 8, "text": "x"}),
    );
    let id = app.session.doc(None).unwrap().elements().next().unwrap().id;
    app.select(&[id]);
    app.ui.show_data = true;
    let mut h = harness(app);
    h.run();
    assert!(h.query_all_by_label_contains("2 records").next().is_some());

    // Bind the selected text to the first column, then step to record 2.
    h.get_all_by_label("Bind").next().unwrap().click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    match &doc.element(id).unwrap().kind {
        labely_core::ElementKind::Text(t) => assert_eq!(t.text, "{{name}}"),
        k => panic!("{k:?}"),
    }
    h.get_by_label("Next record").click();
    h.run();
    assert_eq!(h.state().ui.record, 2);
    assert!(h.query_by_label("Pear").is_some(), "panel shows record 2");

    // Insert → Serial number creates the counter and a bound text.
    h.get_by_label("Insert").click();
    h.run();
    // The menu item, not the inspector's insert chip of the same name.
    h.get_all_by_label("Serial number").next().unwrap().click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    assert!(doc.serials.contains_key("serial"));
    assert_eq!(doc.elements().count(), 2);

    // The serial row: letters, restarting for each record (ADR-0059).
    h.get_by_label("Restart for each record").click();
    h.run();
    h.get_by_label("Format").click();
    h.run();
    h.get_by_label("Letters (A–Z)").click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    let s = &doc.serials["serial"];
    assert_eq!(
        (s.kind, s.restart),
        (
            labely_core::document::SerialKind::AlphaUpper,
            labely_core::document::SerialRestart::Record
        )
    );
}

#[test]
fn records_find_box_jumps_and_offers_print() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "data.attach_csv",
        json!({"text": "name,sku\nApple,A1\nPear,P2\nPlum,P3\n"}),
    );
    app.ui.show_layers = true;
    app.ui.left_tab = labely_studio::app::LeftTab::Data;
    let mut h = harness(app);
    h.run();
    // A scanner types the code and sends Enter.
    let find = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Find record…");
    find.focus();
    find.type_text("P3");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().ui.record, 3);
    assert_eq!(h.state().ui.found_record, Some(3));
    assert!(
        h.state().ui.record_query.is_empty(),
        "cleared for the next scan"
    );
    h.get_by_label("Print record 3").click();
    h.run();
    assert_eq!(h.state().ui.print.records, "3");
    assert!(h.state().ui.dialog.is_some(), "print dialog opens");
}

/// The data rows in the accessibility tree: the ones the records table laid out.
fn record_rows(h: &Harness<'_, LabelyApp>) -> Vec<String> {
    h.query_all_by_role(egui::accesskit::Role::Row)
        .filter_map(|n| n.accesskit_node().label())
        .collect()
}

#[test]
fn records_table_lays_out_only_the_visible_rows() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut csv = String::from("name,sku\n");
    // The most rows a data source takes (`MAX_ROWS`).
    for i in 1..=10_000 {
        csv.push_str(&format!("Item {i},S{i}\n"));
    }
    assert!(app.run("data.attach_csv", json!({"text": csv})).ok);
    app.ui.show_layers = true;
    app.ui.left_tab = labely_studio::app::LeftTab::Data;
    let mut h = harness(app);
    h.run();
    let rows = record_rows(&h);
    assert!(
        (1..100).contains(&rows.len()),
        "only the rows in view are built, got {}",
        rows.len()
    );
    assert!(rows.iter().any(|l| l == "Record 1: Item 1, S1"), "{rows:?}");

    // Clicking a visible row still selects that record.
    h.get_by_label("Record 2: Item 2, S2").click();
    h.run();
    assert_eq!(h.state().ui.record, 2);

    // Scrolled down, the table shows the rows there, and they select too.
    h.get_by_label("Record 2: Item 2, S2").hover();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -28.0 * 5_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    // The scroll animates over a few frames.
    h.run_steps(12);
    let rows = record_rows(&h);
    assert!((1..100).contains(&rows.len()), "got {}", rows.len());
    assert!(
        !rows.iter().any(|l| l == "Record 1: Item 1, S1"),
        "{rows:?}"
    );
    let label = rows[rows.len() / 2].clone();
    let r: usize = label
        .trim_start_matches("Record ")
        .split(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(r > 1_000, "scrolled far down, at record {r}");
    h.get_by_label(&label).click();
    h.run();
    assert_eq!(h.state().ui.record, r);
}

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
    labely_studio::dialogs::open_print(h.state_mut());
    assert_eq!(h.state().ui.dialog, Some(labely_studio::app::Dialog::Print));
    h.step();
    assert!(current(&h), "rendered for the print dialog");
}

#[test]
fn table_editing_and_code_from_image() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    h.get_by_label("Insert").click();
    h.run();
    h.get_by_label("Table").click();
    h.run();
    let id = h.state().selection()[0];
    tap(&mut h, "Merge right");
    h.run();
    tap(&mut h, "+ Row");
    h.run();
    let t = match &h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(id)
        .unwrap()
        .kind
    {
        labely_core::ElementKind::Table(t) => t.clone(),
        k => panic!("{k:?}"),
    };
    assert_eq!(t.row_heights.len(), 4);
    assert_eq!(t.merges.len(), 1);

    // A QR rendered by Labely is read back and recreated.
    let app = h.state_mut();
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 30}));
    app.run(
        "element.add_code2d",
        json!({"x_mm": 5, "y_mm": 5, "width_mm": 20, "height_mm": 20, "data": "from image"}),
    );
    let png = app.run("render.preview", json!({})).result.unwrap()["png_base64"].clone();
    app.run("doc.new", json!({"width_mm": 30, "height_mm": 30}));
    labely_studio::menu::insert_code_from_image(app, &json!({ "data_base64": png }));
    let doc = app.session.doc(None).unwrap();
    let e = doc.elements().next().expect("code added");
    match &e.kind {
        labely_core::ElementKind::Code2d(c) => assert_eq!(c.data, "from image"),
        k => panic!("{k:?}"),
    }
}

#[test]
fn group_select_and_align() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    for x in [5, 20, 35] {
        app.run(
            "element.add_rect",
            json!({"x_mm": x, "y_mm": x / 5, "width_mm": 6, "height_mm": 6}),
        );
    }
    let ids: Vec<_> = app
        .session
        .doc(None)
        .unwrap()
        .elements()
        .map(|e| e.id)
        .collect();
    app.select(&ids[..2]);
    let mut h = harness(app);
    h.run();
    h.get_by_label("Arrange").click();
    h.run();
    // The menu item, not the toolbar button of the same name.
    h.get_all_by_label("Group").last().unwrap().click();
    h.run();
    // Selecting one member selects the group.
    h.state_mut().select(&ids[..1]);
    assert_eq!(h.state().selection(), ids[..2].to_vec());
    h.get_by_label("Arrange").click();
    h.run();
    h.get_by_label("Align").click();
    h.run();
    // The submenu item, not the toolbar button of the same name.
    h.get_all_by_label("Top edges").next().unwrap().click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    let ys: Vec<f64> = doc.elements().map(|e| e.y_mm).collect();
    assert_eq!(ys, vec![1.0, 1.0, 7.0]);
}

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

/// A job that finishes before any frame saw it queued is still reported.
#[test]
fn job_finished_between_frames_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Fast job", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let env = app.run("print.submit", json!({"address": address}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    app.session.jobs().wait(&job, None).unwrap();
    let mut h = harness(app);
    h.run();
    assert!(
        h.state()
            .ui
            .status
            .as_ref()
            .is_some_and(|s| s.text == "Printed: Fast job"),
        "{:?}",
        h.state().ui.status
    );
}

/// Issue #107: the open History page lists a job as soon as it finishes, and keeps its search.
#[test]
fn history_page_refreshes_when_a_job_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Late job", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let mut h = harness(app);
    h.run();
    labely_studio::jobs::open_history(h.state_mut());
    h.run();
    assert!(h.state().ui.home);
    assert!(h.query_by_label("Late job").is_none());
    h.state_mut().ui.history.as_mut().unwrap().query = "late".into();

    let env = h
        .state_mut()
        .run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = h.state().session.jobs().list()[0].id.clone();
    h.state().session.jobs().wait(&job, None).unwrap();
    h.run();
    assert!(h.state().ui.home);
    assert_eq!(h.state().ui.home_page, labely_studio::home::Page::History);
    assert!(h.query_by_label("Late job").is_some());
    let view = h.state().ui.history.as_ref().unwrap();
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.query, "late", "the search survives the refresh");
}

/// Issue #107: when two jobs finish in one frame, the failure is the one reported.
#[test]
fn failed_job_message_is_not_overwritten_by_a_later_success() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Two jobs", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let out = dir.path().join("out");
    let address = format!("fake:{}", out.display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A file where the first job's directory belongs makes that job fail; the second prints.
    std::fs::write(out.join("job-0001"), b"").unwrap();
    for _ in 0..2 {
        let env = app.run("print.submit", json!({"address": address, "wait": false}));
        assert!(env.ok, "{:?}", env.error);
    }
    let jobs = app.session.jobs().list();
    for j in &jobs {
        app.session.jobs().wait(&j.id, None).unwrap();
    }
    let states: Vec<_> = app.session.jobs().list().iter().map(|j| j.state).collect();
    assert_eq!(
        states,
        [
            labely_core::jobs::JobState::Failed,
            labely_core::jobs::JobState::Done
        ]
    );
    let mut h = harness(app);
    h.run();
    let status = h.state().ui.status.as_ref().unwrap();
    assert!(status.error, "{status:?}");
    assert!(status.text.starts_with("failed: "), "{status:?}");
}

#[test]
fn print_queue_panel_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queue test", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    app.ui.print.address = format!("fake:{}", dir.path().join("out").display());
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    // The dialog's Print button queues the job and opens the printers panel.
    h.get_by_label("Print 1 label").click();
    // The printer is connected first, off the UI thread.
    settle_devices(&mut h);
    // Fixed steps: the UI keeps repainting while the job is busy.
    h.run_steps(3);
    assert!(h.state().ui.dialog.is_none());
    assert!(h.state().ui.show_printers);
    let job = h.state().session.jobs().list()[0].id.clone();
    h.state().session.jobs().wait(&job, None).unwrap();
    h.run();
    assert!(h.query_by_label("Print jobs").is_some());
    assert!(
        h.state()
            .ui
            .status
            .as_ref()
            .is_some_and(|s| s.text == "Printed: Queue test"),
        "{:?}",
        h.state().ui.status
    );
    assert!(dir.path().join("out/job-0001/page-01.png").is_file());

    // History page: the entry's menu reopens the printed document.
    h.get_by_label("Print history…").click();
    h.run();
    assert!(h.query_by_label("Queue test").is_some());
    h.get_by_label("···").click();
    h.run();
    h.get_by_label("Open").click();
    h.run();
    assert!(h.state().ui.dialog.is_none());
    assert!(!h.state().ui.home, "the reopened document is in front");
    assert_eq!(h.state().session.doc(None).unwrap().name, "Queue test");
    assert_eq!(h.state().session.doc_ids().count(), 2);
}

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

fn new_doc(h: &mut Harness<'_, LabelyApp>, name: &str) {
    let env = h.state_mut().run(
        "doc.new",
        json!({"name": name, "width_mm": 40, "height_mm": 20}),
    );
    assert!(env.ok, "{:?}", env.error);
    h.run();
}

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

/// Ask the window to close, as the close button does, and run that one frame. Returns
/// whether the app refused with `CancelClose`.
fn close_window(h: &mut Harness<'_, LabelyApp>) -> bool {
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    h.step();
    let refused = h
        .output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::CancelClose));
    h.run();
    refused
}

fn add_rect(h: &mut Harness<'_, LabelyApp>) {
    let env = h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    assert!(env.ok, "{:?}", env.error);
    h.run();
}

#[test]
fn window_close_asks_about_each_unsaved_document() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    // Alpha is saved, Beta and Gamma have changes and no file.
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    let alpha_file = dir.path().join("alpha.labely");
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": alpha_file}))
            .ok
    );
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    let beta = h.state().session.active_doc_id().unwrap().to_owned();
    new_doc(&mut h, "Gamma");
    add_rect(&mut h);
    let gamma = h.state().session.active_doc_id().unwrap().to_owned();

    // The close is refused and the first unsaved document is asked about, in front.
    assert!(close_window(&mut h));
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(beta.clone()))
    );
    assert_eq!(h.state().session.active_doc_id(), Some(beta.as_str()));
    // "Cancel" keeps the window and every document.
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(h.state().session.doc_ids().count(), 3);

    // "Don’t save" moves on to the next document. A save that does not happen (no file
    // dialogs in tests) keeps the window; nothing was closed or lost on the way.
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(gamma.clone()))
    );
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().session.is_dirty(Some(&beta)));
    assert!(h.state().session.is_dirty(Some(&gamma)));

    // With a file, "Save" writes Gamma; with Beta skipped the window may close.
    let gamma_file = dir.path().join("gamma.labely");
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": gamma_file}))
            .ok
    );
    add_rect(&mut h);
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(!h.state().session.is_dirty(Some(&gamma)));
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(h.state().ui.dialog, None);
    // The close the app then asks for goes through.
    assert!(!close_window(&mut h));
}

#[test]
fn window_close_without_unsaved_work_is_not_held_up() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    // An empty new document is not worth asking about.
    new_doc(&mut h, "Empty");
    close_window(&mut h);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!close_window(&mut h));
}

#[test]
fn window_close_asks_before_stopping_print_jobs() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queued", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let file = dir.path().join("queued.labely");
    assert!(app.run("doc.save", json!({"path": file})).ok);
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A paused queue keeps the job waiting.
    app.session.jobs().set_paused(true);
    let env = app.run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    let mut h = harness(app);
    h.run();

    assert!(close_window(&mut h));
    assert_eq!(h.state().ui.dialog, Some(Dialog::ConfirmQuit));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);

    assert!(close_window(&mut h));
    h.get_by_label("Quit anyway").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!close_window(&mut h));
    h.state().session.jobs().cancel(&job).unwrap();
}

thread_local! {
    /// What the studio told the system about the quits it asked for, in this test.
    static SYSTEM_QUIT_REPLIES: std::cell::RefCell<Vec<bool>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn note_system_quit_reply(goes_ahead: bool) {
    SYSTEM_QUIT_REPLIES.with_borrow_mut(|r| r.push(goes_ahead));
}

fn system_quit_replies() -> Vec<bool> {
    SYSTEM_QUIT_REPLIES.with_borrow(Clone::clone)
}

/// The system asks the studio to quit (macOS: the Dock's Quit, a logout), which arrives
/// without a close request.
fn system_quit(h: &mut Harness<'_, LabelyApp>) {
    h.state_mut().request_system_quit();
    h.run();
}

/// Issue #178: a quit from the system asks the same questions as closing the window, and
/// the system hears the answer once: cancelled, or going ahead.
#[test]
fn system_quit_asks_about_unsaved_documents_and_reports_the_answer() {
    use labely_studio::app::Dialog;
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    let beta = h.state().session.active_doc_id().unwrap().to_owned();

    // The system waits while the question is open.
    system_quit(&mut h);
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(beta.clone()))
    );
    assert_eq!(system_quit_replies(), Vec::<bool>::new());
    // "Cancel" keeps the studio and cancels the logout.
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(system_quit_replies(), [false]);
    // The answer is given once.
    h.run();
    assert_eq!(system_quit_replies(), [false]);

    // A save that does not happen (no file dialogs in tests) cancels it as well.
    system_quit(&mut h);
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert!(h.state().session.is_dirty(Some(&beta)));
    assert_eq!(system_quit_replies(), [false, false]);

    // "Don’t save" answers the last question: the quit goes ahead.
    system_quit(&mut h);
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [false, false, true]);
    h.run();
    assert_eq!(system_quit_replies(), [false, false, true]);
}

#[test]
fn system_quit_without_unsaved_work_goes_ahead_at_once() {
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Empty");
    system_quit(&mut h);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [true]);
}

#[test]
fn system_quit_asks_before_stopping_print_jobs() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queued", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let file = dir.path().join("queued.labely");
    assert!(app.run("doc.save", json!({"path": file})).ok);
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A paused queue keeps the job waiting.
    app.session.jobs().set_paused(true);
    let env = app.run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    let mut h = harness(app);
    h.run();

    system_quit(&mut h);
    assert_eq!(h.state().ui.dialog, Some(Dialog::ConfirmQuit));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(system_quit_replies(), [false]);

    system_quit(&mut h);
    h.get_by_label("Quit anyway").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [false, true]);
    h.state().session.jobs().cancel(&job).unwrap();
}

/// The system is answered only when it asked: a quit the user started tells it nothing,
/// and one the system joins while a question is open is answered with that question.
#[test]
fn system_quit_is_answered_only_when_the_system_asked() {
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Beta");
    add_rect(&mut h);

    assert!(close_window(&mut h));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(system_quit_replies(), Vec::<bool>::new());

    // The window is closing and the question is open when the system asks too.
    assert!(close_window(&mut h));
    system_quit(&mut h);
    assert_eq!(system_quit_replies(), Vec::<bool>::new());
    h.get_by_label("Don’t save").click();
    h.run();
    assert_eq!(system_quit_replies(), [true]);
}

/// Stands in for the native file dialogs: answers "save" requests from a script and notes
/// the file names the studio suggested.
#[derive(Debug, Default)]
struct ScriptedPicker {
    answers: std::sync::Mutex<std::collections::VecDeque<Option<std::path::PathBuf>>>,
    asked: std::sync::Mutex<Vec<String>>,
}

impl ScriptedPicker {
    /// The next save dialog returns `path`; `None` is the user cancelling it.
    fn answer(&self, path: Option<&std::path::Path>) {
        self.answers
            .lock()
            .unwrap()
            .push_back(path.map(std::path::Path::to_path_buf));
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl labely_studio::files::FilePicker for ScriptedPicker {
    fn open(&self, _exts: &[&str]) -> Option<std::path::PathBuf> {
        None
    }

    fn open_many(&self, _exts: &[&str]) -> Option<Vec<std::path::PathBuf>> {
        None
    }

    fn save(&self, _filter: &str, _exts: &[&str], file_name: &str) -> Option<std::path::PathBuf> {
        self.asked.lock().unwrap().push(file_name.to_owned());
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("a save dialog nobody scripted")
    }

    fn folder(&self) -> Option<std::path::PathBuf> {
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("a folder dialog nobody scripted")
    }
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

#[test]
fn copy_and_paste_elements_between_documents() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    new_doc(&mut h, "From");
    let env = h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 2, "y_mm": 3, "width_mm": 5, "height_mm": 5}),
    );
    let id = env.created[0];
    h.state_mut().select(&[id]);
    h.run();
    h.event(egui::Event::Copy);
    h.run();
    let text = h.state().ui.clipboard.clone().expect("copied").text;
    assert!(text.contains("labely/elements"));

    // Into the same document: 1 mm off the original, selected.
    h.event(egui::Event::Paste(text.clone()));
    h.run();
    assert_eq!(element_count(&h), 2);
    let sel = h.state().selection();
    let e = h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(sel[0])
        .unwrap()
        .clone();
    assert_eq!((e.x_mm, e.y_mm), (3.0, 4.0));

    // Into another document: in place.
    new_doc(&mut h, "To");
    h.event(egui::Event::Paste(text));
    h.run();
    assert_eq!(element_count(&h), 1);
    let e = h
        .state()
        .session
        .doc(None)
        .unwrap()
        .elements()
        .next()
        .unwrap()
        .clone();
    assert_eq!((e.x_mm, e.y_mm), (2.0, 3.0));

    // Cut removes the original; plain text becomes a text element.
    h.state_mut().select(&[e.id]);
    h.event(egui::Event::Cut);
    h.run();
    assert_eq!(element_count(&h), 0);
    h.event(egui::Event::Paste("hello".into()));
    h.run();
    assert_eq!(element_count(&h), 1);
}

#[test]
fn rotate_paper_overlay_and_units() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    let env = h.state_mut().run(
        "doc.new",
        json!({"width_mm": 60, "height_mm": 30, "printer_model": "niimbot.b21_pro"}),
    );
    assert!(env.ok);
    h.run();
    // The B21 Pro head is 591 dots at 300 dpi ≈ 50.04 mm, centred on the 60 mm label.
    let app = h.state();
    let (a, b) =
        labely_studio::canvas::printable_span(app, app.session.doc(None).unwrap()).unwrap();
    assert!(
        (a - 4.98).abs() < 0.01 && (b - 55.02).abs() < 0.01,
        "{a} {b}"
    );

    h.get_all_by_label("Label").next().unwrap().click();
    h.run();
    h.get_by_label("Rotate label paper").click();
    h.run();
    let label = h.state().session.doc(None).unwrap().label.clone();
    assert_eq!((label.width_mm, label.height_mm), (30.0, 60.0));
    let app = h.state();
    assert!(labely_studio::canvas::printable_span(app, app.session.doc(None).unwrap()).is_none());

    // Inches: the label width field shows inches and reads typed inches back as mm.
    h.state_mut().prefs.units = labely_studio::prefs::Units::Inch;
    h.run();
    assert!(h.query_by_label("1.181 in").is_some() || h.query_by_value("1.181 in").is_some());
    // At 8 px/mm: minor ticks every 1/16 in (12.7 px), labels every 1/4 in (50.8 px).
    assert_eq!(
        labely_studio::canvas::ruler_steps(labely_studio::prefs::Units::Inch, 8.0),
        (25.4 / 16.0, 6.35)
    );
    assert_eq!(
        labely_studio::canvas::ruler_steps(labely_studio::prefs::Units::Mm, 8.0),
        (1.0, 5.0)
    );
}

#[test]
fn columns_bind_by_drop_and_create_elements() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run("data.attach_csv", json!({"text": "name,sku\nApple,A1\n"}));
    app.run(
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 40, "height_mm": 8, "text": "x"}),
    );
    let id = app.session.doc(None).unwrap().elements().next().unwrap().id;
    // Dropping onto the text binds it; onto empty space adds a bound text there.
    labely_studio::menu::drop_column(&mut app, "name", 5.0, 4.0, 8.0);
    labely_studio::menu::drop_column(&mut app, "sku", 25.0, 22.0, 8.0);
    let doc = app.session.doc(None).unwrap();
    let texts: Vec<_> = doc
        .elements()
        .map(|e| match &e.kind {
            labely_core::ElementKind::Text(t) => (e.id, t.text.clone(), e.x_mm + e.width_mm / 2.0),
            k => panic!("{k:?}"),
        })
        .collect();
    assert_eq!(texts[0], (id, "{{name}}".to_owned(), 21.0));
    assert_eq!((texts[1].1.as_str(), texts[1].2), ("{{sku}}", 25.0));

    // The "+" menu of a column adds a barcode bound to it.
    app.ui.show_data = true;
    let mut h = harness(app);
    h.run();
    h.get_all_by_label("+").last().unwrap().click();
    h.run();
    h.get_by_label("Barcode").click();
    h.run_steps(8);
    let doc = h.state().session.doc(None).unwrap();
    let last = doc.elements().last().unwrap();
    match &last.kind {
        labely_core::ElementKind::Barcode(b) => assert_eq!(b.data, "{{sku}}"),
        k => panic!("{k:?}"),
    }
}

#[test]
fn mirror_copy_from_menu_and_font_picker() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "element.add_rect",
        json!({"x_mm": 2, "y_mm": 1, "width_mm": 20, "height_mm": 8}),
    );
    let id = app.session.doc(None).unwrap().elements().next().unwrap().id;
    app.select(&[id]);
    let mut h = harness(app);
    h.run();
    h.get_by_label("Arrange").click();
    h.run();
    // The menu item, not the toolbar button of the same name.
    h.get_all_by_label("Mirror copy (left–right)")
        .last()
        .unwrap()
        .click();
    h.run();
    let copy = h.state().selection()[0];
    let doc = h.state().session.doc(None).unwrap();
    let e = doc.element(copy).unwrap();
    assert_eq!((e.x_mm, e.flip_h), (28.0, true));
    assert_eq!(e.mirror.map(|m| m.of), Some(id));
    h.get_by_label("Unlink").click();
    h.run();
    let doc = h.state().session.doc(None).unwrap();
    assert!(doc.element(copy).unwrap().mirror.is_none());

    // The font of a text element is picked from the installed families.
    h.state_mut().run(
        "element.add_text",
        json!({"x_mm": 2, "y_mm": 12, "width_mm": 20, "height_mm": 8, "text": "Hi"}),
    );
    let t = h
        .state()
        .session
        .doc(None)
        .unwrap()
        .elements()
        .last()
        .unwrap()
        .id;
    h.state_mut().select(&[t]);
    h.run();
    h.get_all_by_label("Font").last().unwrap().click();
    h.run();
    assert!(
        h.query_by_label("Noto Sans").is_some(),
        "font picker lists the bundled font"
    );
}

// ---- Slice 3.7: Phase 3 close-out ----

#[test]
fn marquee_selects_the_unlocked_elements_it_touches() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let rect = |app: &mut LabelyApp, x: f64, y: f64| {
        app.run(
            "element.add_rect",
            json!({"x_mm": x, "y_mm": y, "width_mm": 6, "height_mm": 4}),
        )
        .created[0]
    };
    let a = rect(&mut app, 10.0, 10.0);
    let b = rect(&mut app, 20.0, 12.0);
    let locked = rect(&mut app, 30.0, 10.0);
    let far = rect(&mut app, 40.0, 24.0);
    app.run("element.lock", json!({"ids": [locked], "locked": true}));
    app.select(&[]);
    let mut h = harness(app);
    h.run();
    let view = h.state().ui.last_view.unwrap();
    // From empty space above-left of `a` to the middle of the locked one.
    drag(&mut h, view.to_screen(5.0, 5.0), view.to_screen(33.0, 15.0));
    let mut sel = h.state().selection();
    sel.sort_by_key(|i| i.0);
    assert_eq!(sel, vec![a, b], "touched and unlocked only");

    // Shift adds to the selection.
    let view = h.state().ui.last_view.unwrap();
    let (from, to) = (view.to_screen(45.0, 28.0), view.to_screen(38.0, 22.0));
    h.hover_at(from);
    h.run();
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    drag(&mut h, from, to);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert_eq!(h.state().selection().len(), 3);
    assert!(h.state().selection().contains(&far));
    assert!(h.state().ui.gesture.is_none());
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
fn line_style_and_table_cell_controls() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let line = app
        .run(
            "element.add_line",
            json!({"x_mm": 2, "y_mm": 5, "width_mm": 30, "height_mm": 0}),
        )
        .created[0];
    app.select(&[line]);
    let mut h = harness(app);
    h.run();
    tap(&mut h, "line style");
    h.run();
    h.get_by_label("Dashed").click();
    h.run();
    let dash = |h: &Harness<'_, LabelyApp>| match &h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(line)
        .unwrap()
        .kind
    {
        labely_core::ElementKind::Line(l) => l.dash_mm,
        k => panic!("{k:?}"),
    };
    let d = dash(&h).expect("dashed");
    assert!(d[0] > d[1], "a dash is longer than its gap: {d:?}");
    tap(&mut h, "line style");
    h.run();
    h.get_by_label("Solid").click();
    h.run();
    assert_eq!(dash(&h), None);

    // Table: invert the focused cell, size its column, then clear the text.
    let table = h
        .state_mut()
        .run(
            "element.add_table",
            json!({"x_mm": 2, "y_mm": 10, "width_mm": 40, "height_mm": 15, "row_count": 2, "column_count": 2}),
        )
        .created[0];
    h.state_mut().run(
        "element.table_edit",
        json!({"id": table, "edit": {"op": "set_cell", "row": 0, "col": 0, "text": "A"}}),
    );
    h.state_mut().select(&[table]);
    h.run();
    tap(&mut h, "White on black");
    h.run();
    let props = |h: &Harness<'_, LabelyApp>| match &h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(table)
        .unwrap()
        .kind
    {
        labely_core::ElementKind::Table(t) => t.clone(),
        k => panic!("{k:?}"),
    };
    assert!(props(&h).cells[0][0].invert);
    tap(&mut h, "Clear text");
    h.run();
    let t = props(&h);
    assert!(t.cells[0][0].text.is_empty());
    assert!(t.cells[0][0].invert, "styles stay");
}

#[test]
fn palette_adds_by_click_and_by_drag() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Elements").is_some());
    h.get_by_label("+ Rectangle").click();
    h.run();
    assert_eq!(element_count(&h), 1);

    // Drag "Ellipse" onto the label: it lands centred on the drop point.
    let from = h.get_by_label("+ Ellipse").rect().center();
    let view = h.state().ui.last_view.unwrap();
    let to = view.to_screen(35.0, 20.0);
    drag(&mut h, from, to);
    assert_eq!(element_count(&h), 2);
    let doc = h.state().session.doc(None).unwrap();
    let e = doc.elements().last().unwrap();
    assert!(
        matches!(e.kind, labely_core::ElementKind::Ellipse(_)),
        "{:?}",
        e.kind
    );
    let (cx, cy) = (e.x_mm + e.width_mm / 2.0, e.y_mm + e.height_mm / 2.0);
    assert!(
        (cx - 35.0).abs() < 0.6 && (cy - 20.0).abs() < 0.6,
        "centre {cx},{cy}"
    );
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
    app.ui.print.variables.insert("lot".into(), "old".into());
    labely_studio::dialogs::open_print(&mut app);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Fill in before printing").is_some());
    assert!(h.query_by_label("plain").is_none(), "only the asked ones");
    assert_eq!(h.state().raster().unwrap().values["lot"], "");
    let field = h.get_by_label("Lot number");
    field.focus();
    field.type_text("L-42");
    h.run();
    assert_eq!(h.state().ui.print.variables["lot"], "L-42");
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
    assert_eq!(h.state().ui.print.copies_column, "n");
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
    app.ui.print.records = "9".into();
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
    h.state_mut().ui.print.records = "3–".into();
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

#[test]
fn ink_colour_only_for_a_two_colour_printer() {
    let mut app = LabelyApp::new(None, options());
    app.run(
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "niimbot.d110"}),
    );
    app.run(
        "element.add_rect",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 10, "height_mm": 10, "fill": true}),
    );
    let id = app.session.doc(None).unwrap().elements().next().unwrap().id;
    app.select(&[id]);
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Red").is_none(), "one-colour printer");

    let env = h
        .state_mut()
        .run("doc.set_label", json!({"printer_model": "niimbot.b21_c2b"}));
    assert!(env.ok, "{:?}", env.error);
    h.run();
    h.get_by_label("Red").click();
    h.run();
    let color = |h: &Harness<'_, LabelyApp>| {
        h.state()
            .session
            .doc(None)
            .unwrap()
            .element(id)
            .unwrap()
            .color
    };
    assert_eq!(color(&h), labely_core::InkColor::Red);
    // The canvas shows the red dots in red.
    let raster = h.state().session.services().renderer.render(
        h.state().session.doc(None).unwrap(),
        &labely_core::services::RenderOptions::at_dpi(203),
    );
    assert!(raster.unwrap().red.is_some());

    // Back on a one-colour printer, a red element can still be set back to black.
    h.state_mut()
        .run("doc.set_label", json!({"printer_model": "niimbot.d110"}));
    h.run();
    h.get_by_label("Black").click();
    h.run();
    assert_eq!(color(&h), labely_core::InkColor::Black);
    h.run();
    assert!(h.query_by_label("Red").is_none());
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

/// A hub whose scan and connect block until the test lets them through, like a printer that
/// is slow to answer or out of range.
struct GatedHub {
    inner: labely_printers::Hub,
    open: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
    /// Calls that reached the gate.
    calls: std::sync::atomic::AtomicUsize,
    found: Vec<labely_core::services::DeviceInfo>,
}

impl GatedHub {
    fn new(found: &[&str]) -> std::sync::Arc<Self> {
        let found = found
            .iter()
            .map(|a| labely_core::services::DeviceInfo {
                address: (*a).to_owned(),
                name: "Slow printer".to_owned(),
                connected: false,
                model: None,
                firmware: None,
                hardware: None,
                serial: None,
            })
            .collect();
        std::sync::Arc::new(Self {
            inner: labely_printers::Hub::new(),
            open: std::sync::Mutex::new(false),
            changed: std::sync::Condvar::new(),
            calls: std::sync::atomic::AtomicUsize::new(0),
            found,
        })
    }

    fn set_open(&self, open: bool) {
        *self.open.lock().unwrap() = open;
        self.changed.notify_all();
    }

    /// Open the gate after a while whatever happens, so a frozen window fails its test
    /// instead of hanging it.
    fn open_later(self: &std::sync::Arc<Self>) {
        let hub = std::sync::Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(20));
            if let Some(hub) = hub.upgrade() {
                hub.set_open(true);
            }
        });
    }

    fn is_open(&self) -> bool {
        *self.open.lock().unwrap()
    }

    fn called(&self) -> bool {
        self.calls.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    fn pass(&self) {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }

    fn app(self: &std::sync::Arc<Self>, opts: StudioOptions) -> LabelyApp {
        let services = labely_core::Services {
            renderer: labely_printers::desktop_services().renderer,
            devices: self.clone(),
        };
        LabelyApp::with_session(None, labely_core::Session::new(services), opts)
    }
}

impl labely_core::DeviceHub for GatedHub {
    fn models(&self) -> Vec<labely_core::services::ModelInfo> {
        self.inner.models()
    }
    fn scan(
        &self,
        _timeout_ms: u64,
    ) -> Result<Vec<labely_core::services::DeviceInfo>, labely_core::services::DeviceError> {
        self.pass();
        Ok(self.found.clone())
    }
    fn connected(&self) -> Vec<labely_core::services::DeviceInfo> {
        self.inner.connected()
    }
    fn connect(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceInfo, labely_core::services::DeviceError> {
        self.pass();
        self.inner.connect(address)
    }
    fn disconnect(&self, address: &str) -> Result<(), labely_core::services::DeviceError> {
        self.inner.disconnect(address)
    }
    fn evict(&self, address: &str, conn_id: u64) -> bool {
        self.inner.evict(address, conn_id)
    }
    fn status(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceStatus, labely_core::services::DeviceError> {
        self.inner.status(address)
    }
    fn print(
        &self,
        address: &str,
        job: labely_core::services::PrintRequest,
        control: &labely_core::services::JobControl,
    ) -> Result<labely_core::services::PrintReport, labely_core::services::DeviceError> {
        self.inner.print(address, job, control)
    }
    fn settings(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceSettings, labely_core::services::DeviceError> {
        self.pass();
        self.inner.settings(address)
    }
    fn set_settings(
        &self,
        address: &str,
        patch: &labely_core::services::DeviceSettings,
    ) -> Result<labely_core::services::DeviceSettings, labely_core::services::DeviceError> {
        self.pass();
        self.inner.set_settings(address, patch)
    }
    fn calibrate(
        &self,
        address: &str,
        media: labely_core::document::MediaType,
    ) -> Result<(), labely_core::services::DeviceError> {
        self.pass();
        self.inner.calibrate(address, media)
    }
}

/// The studio's renderer, which holds PNG files and PDF pages back at the hub's gate.
struct GatedRenderer {
    inner: std::sync::Arc<dyn labely_core::Renderer>,
    gate: std::sync::Arc<GatedHub>,
}

impl labely_core::Renderer for GatedRenderer {
    fn render(
        &self,
        doc: &labely_core::Document,
        opts: &labely_core::services::RenderOptions,
    ) -> Result<labely_core::services::RenderOutput, labely_core::services::RenderError> {
        self.inner.render(doc, opts)
    }
    fn decode_codes(
        &self,
        bitmap: &labely_core::raster::Bitmap1,
    ) -> Vec<labely_core::services::DecodedCode> {
        self.inner.decode_codes(bitmap)
    }
    fn to_png(
        &self,
        bitmap: &labely_core::raster::Bitmap1,
    ) -> Result<Vec<u8>, labely_core::services::RenderError> {
        self.gate.pass();
        self.inner.to_png(bitmap)
    }
    fn rasterise_pdf(
        &self,
        bytes: &[u8],
        req: &labely_core::services::PdfRequest,
    ) -> Result<labely_core::services::PdfRaster, labely_core::services::PdfError> {
        self.gate.pass();
        self.inner.rasterise_pdf(bytes, req)
    }
}

/// An app whose exports and PDF pages wait for `gate`.
fn gated_work_app(gate: &std::sync::Arc<GatedHub>) -> LabelyApp {
    let services = labely_core::Services {
        renderer: std::sync::Arc::new(GatedRenderer {
            inner: labely_printers::desktop_services().renderer,
            gate: gate.clone(),
        }),
        devices: gate.clone(),
    };
    gate.open_later();
    LabelyApp::with_session(None, labely_core::Session::new(services), options())
}

/// Step frames, as the window does, until the printer I/O in flight has come back.
fn frames_until_idle(h: &mut Harness<'static, LabelyApp>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while h.state().devices.busy() {
        assert!(
            std::time::Instant::now() < until,
            "printer I/O did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

/// A window on `hub` that serves agents, and its connection details.
fn agent_harness(
    hub: &std::sync::Arc<GatedHub>,
    dir: &std::path::Path,
) -> (
    Harness<'static, LabelyApp>,
    labely_mcp::connection::ConnectionInfo,
) {
    let conn = dir.join("mcp-connection.json");
    let mut h = harness(hub.app(StudioOptions {
        mcp_port: 0,
        agent_roots: vec![dir.to_path_buf()],
        connection_file: Some(conn.clone()),
        ..options()
    }));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    let info = labely_mcp::connection::read(&conn).unwrap().unwrap();
    (h, info)
}

/// An agent on a thread of its own that makes one `command_run` call.
fn agent_call(
    info: &labely_mcp::connection::ConnectionInfo,
    id: &str,
    params: serde_json::Value,
) -> std::thread::JoinHandle<Option<serde_json::Value>> {
    use rmcp::ServiceExt;
    use rmcp::model::CallToolRequestParams;
    use rmcp::transport::StreamableHttpClientTransport;
    use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
    let config = StreamableHttpClientTransportConfig::with_uri(info.url.clone())
        .auth_header(info.token.clone());
    let args = json!({"id": id, "params": params});
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let t = StreamableHttpClientTransport::from_config(config);
            let client = ().serve(t).await.ok()?;
            let p = CallToolRequestParams::new("command_run")
                .with_arguments(args.as_object().cloned().unwrap());
            client.call_tool(p).await.ok()?.structured_content
        })
    })
}

/// Step frames, as the window does, until `done`.
fn frames_until(h: &mut Harness<'static, LabelyApp>, mut done: impl FnMut(&LabelyApp) -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !done(h.state()) {
        assert!(std::time::Instant::now() < until, "nothing happened");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

/// Issue #261: an agent's scan that does not come back leaves the window and other agent
/// calls alone.
#[test]
fn slow_agent_device_commands_do_not_freeze_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let hub = GatedHub::new(&["sim:found"]);
    hub.open_later();
    let (mut h, info) = agent_harness(&hub, dir.path());
    let scan = agent_call(&info, "device.scan", json!({}));
    frames_until(&mut h, |_| hub.called());

    let edit = agent_call(&info, "doc.new", json!({"width_mm": 40, "height_mm": 25}));
    frames_until(&mut h, |_| edit.is_finished());
    assert_eq!(edit.join().unwrap().unwrap()["ok"], true);
    assert!(h.state().session.doc(None).is_some());
    // The print switch holds off the UI thread as well.
    let print = agent_call(&info, "print.submit", json!({"address": "sim:found"}));
    frames_until(&mut h, |_| print.is_finished());
    assert_eq!(print.join().unwrap().unwrap()["error"]["code"], "forbidden");
    assert!(!hub.is_open() && !scan.is_finished(), "the window froze");

    hub.set_open(true);
    frames_until(&mut h, |app| {
        app.ui.agent_log.iter().any(|l| l == "✔ device.scan")
    });
    let env = scan.join().unwrap().unwrap();
    assert_eq!(env["result"]["devices"][0]["address"], "sim:found");
}

/// Issue #261: an agent that waits for a printer does not hold up closing the studio.
#[test]
fn the_studio_closes_while_an_agent_waits_for_a_printer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = GatedHub::new(&[]);
    hub.open_later();
    let (mut h, info) = agent_harness(&hub, dir.path());
    // Not joined: rmcp's client retries a lost studio for ever.
    let _agent = agent_call(&info, "device.scan", json!({}));
    frames_until(&mut h, |_| hub.called());
    drop(h);
    assert!(!hub.is_open(), "closing waited for the agent");
    hub.set_open(true);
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
    app.ui.operator.insert(other.clone());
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

/// Undo steps left on the active document.
fn undo_depth(h: &mut Harness<'static, LabelyApp>) -> usize {
    let s = &mut h.state_mut().session;
    let mut n = 0;
    while s.execute("history.undo", json!({})).ok {
        n += 1;
    }
    for _ in 0..n {
        assert!(s.execute("history.redo", json!({})).ok);
    }
    n
}

fn three_rects() -> (Harness<'static, LabelyApp>, Vec<labely_core::ElementId>) {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let ids = [5, 20, 35]
        .into_iter()
        .map(|x| {
            app.run(
                "element.add_rect",
                json!({"x_mm": x, "y_mm": 5, "width_mm": 6, "height_mm": 6}),
            )
            .created[0]
        })
        .collect();
    let mut h = harness(app);
    h.run();
    (h, ids)
}

/// Issue #79: a nudge run on one selection is one undo step, and it ends when the selection
/// changes.
#[test]
fn nudges_undo_per_selection() {
    let (mut h, ids) = three_rects();
    let x = |h: &Harness<'static, LabelyApp>, id| {
        h.state()
            .session
            .doc(None)
            .unwrap()
            .element(id)
            .unwrap()
            .x_mm
    };
    let base = undo_depth(&mut h);
    let (a0, b0) = (x(&h, ids[0]), x(&h, ids[1]));

    h.state_mut().select(&[ids[0]]);
    for _ in 0..2 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    h.state_mut().select(&[ids[1]]);
    for _ in 0..3 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    let (a1, b1) = (x(&h, ids[0]), x(&h, ids[1]));
    assert!(a1 > a0 && b1 > b0);
    assert_eq!(undo_depth(&mut h), base + 2, "one step per nudge run");

    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!((x(&h, ids[0]), x(&h, ids[1])), (a1, b0), "only B went back");

    // Back on the same selection after another one: a new run, not a continuation.
    h.state_mut().select(&[ids[0]]);
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(undo_depth(&mut h), base + 2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(x(&h, ids[0]), a1);

    // A whole multi-selection nudge run is one step too.
    h.state_mut().select(&ids);
    for _ in 0..2 {
        h.key_press(Key::ArrowDown);
        h.run();
    }
    assert_eq!(undo_depth(&mut h), base + 2);
}

/// Issue #79: duplicate, bring to front, mirror and rotate act on the whole selection in one
/// undo step.
#[test]
fn multi_selection_actions_are_one_undo_step() {
    let (mut h, ids) = three_rects();
    let base = undo_depth(&mut h);

    h.state_mut().select(&ids);
    h.key_press_modifiers(Modifiers::COMMAND, Key::D);
    h.run();
    assert_eq!(element_count(&h), 6);
    assert_eq!(h.state().selection().len(), 3, "the copies are selected");
    assert_eq!(undo_depth(&mut h), base + 1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(element_count(&h), 3);

    h.state_mut().select(&ids[..2]);
    labely_studio::menu::invoke(h.state_mut(), "element.reorder");
    assert_eq!(undo_depth(&mut h), base + 1);
    let order: Vec<_> = {
        let doc = h.state().session.doc(None).unwrap();
        doc.elements().map(|e| e.id).collect()
    };
    assert_eq!(order, vec![ids[2], ids[0], ids[1]]);
    assert!(h.state_mut().session.execute("history.undo", json!({})).ok);

    h.state_mut().select(&ids);
    labely_studio::menu::mirror_selection(h.state_mut(), "horizontal");
    assert_eq!(element_count(&h), 6);
    assert_eq!(undo_depth(&mut h), base + 1);
    assert!(h.state_mut().session.execute("history.undo", json!({})).ok);
    assert_eq!(element_count(&h), 3);

    // Rotate: the toolbar button; a locked element stays as it is and does not block the rest.
    h.state_mut()
        .run("element.lock", json!({"ids": [ids[2]], "locked": true}));
    let base = undo_depth(&mut h);
    h.state_mut().select(&ids);
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rotation (°)")
        .click();
    h.run();
    let turns: Vec<f64> = {
        let doc = h.state().session.doc(None).unwrap();
        ids.iter()
            .map(|id| doc.element(*id).unwrap().rotation_deg)
            .collect()
    };
    assert_eq!(turns, vec![90.0, 90.0, 0.0]);
    assert_eq!(undo_depth(&mut h), base + 1);
}

/// Issue #79: typing in an inspector field is one undo step per edit session; leaving the
/// field and coming back starts a new one.
#[test]
fn inspector_edits_undo_per_edit_session() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let id = app
        .run(
            "element.add_text",
            json!({"x_mm": 2, "y_mm": 2, "width_mm": 40, "height_mm": 8, "text": "x"}),
        )
        .created[0];
    app.select(&[id]);
    let mut h = harness(app);
    h.run();
    let base = undo_depth(&mut h);
    let text = |h: &Harness<'static, LabelyApp>| {
        let doc = h.state().session.doc(None).unwrap();
        match &doc.element(id).unwrap().kind {
            labely_core::ElementKind::Text(t) => t.text.clone(),
            other => panic!("{other:?}"),
        }
    };
    fn field<'a>(h: &'a Harness<'static, LabelyApp>) -> egui_kittest::Node<'a> {
        h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "text")
    }

    field(&h).focus();
    h.run();
    for c in ["a", "b"] {
        field(&h).type_text(c);
        h.run();
    }
    assert_eq!(text(&h).len(), 3);
    assert_eq!(undo_depth(&mut h), base + 1, "one session, one step");

    // Leave the field and come back: the next typing is its own step.
    h.key_press(Key::Tab);
    h.run();
    field(&h).focus();
    h.run();
    field(&h).type_text("c");
    h.run();
    let typed = text(&h);
    assert_eq!(typed.len(), 4);
    assert_eq!(undo_depth(&mut h), base + 2);
    assert!(h.state_mut().session.execute("history.undo", json!({})).ok);
    assert_eq!(text(&h).len(), 3);
    assert!(h.state_mut().session.execute("history.undo", json!({})).ok);
    assert_eq!(text(&h), "x");
}

/// Options whose recovery copies go to `dir`, as several runs of one installed studio.
fn recovery_options(dir: &std::path::Path) -> StudioOptions {
    StudioOptions {
        recovery_dir: Some(dir.to_owned()),
        ..options()
    }
}

/// Every file under the recovery directory `root` with the extension `ext`.
fn recovery_files(root: &std::path::Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for session in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(session.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if f.path().extension().is_some_and(|e| e == ext) {
                files.push(f.path());
            }
        }
    }
    files.sort();
    files
}

fn recovery_copies(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    recovery_files(root, "labely-recovery")
}

/// Let the autosave delay pass and wait for the writer thread.
fn autosave_due(h: &mut Harness<'_, LabelyApp>) {
    let due = std::time::Instant::now() + labely_studio::recovery::AUTOSAVE_AFTER;
    assert_eq!(h.state_mut().autosave(due), None);
    h.state_mut().recovery.flush();
}

/// A studio with a saved and edited "Alpha" (one rectangle in its file, two open) and a
/// never-saved "Beta", both with a recovery copy. Dropping it is a crash: nothing is tidied.
fn crashed_session(
    recovery: &std::path::Path,
    alpha_file: &std::path::Path,
) -> Harness<'static, LabelyApp> {
    let mut h = harness(LabelyApp::new(None, recovery_options(recovery)));
    h.run();
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": alpha_file}))
            .ok
    );
    add_rect(&mut h);
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(recovery).len(), 2);
    h
}

/// Issue #115: an unsaved document gets a recovery copy a few seconds after a change, in the
/// recovery directory only, and saving removes it.
#[test]
fn autosave_copies_unsaved_documents_and_save_removes_the_copy() {
    use labely_studio::recovery::AUTOSAVE_AFTER;
    let dir = tempfile::tempdir().unwrap();
    let (recovery, user) = (dir.path().join("recovery"), dir.path().join("user"));
    std::fs::create_dir(&user).unwrap();
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    let now = std::time::Instant::now();
    assert_eq!(h.state_mut().autosave(now), None, "nothing open");

    // An empty new document is nothing to lose: no copy, and no frame asked for.
    new_doc(&mut h, "Shelf");
    assert_eq!(h.state_mut().autosave(now + AUTOSAVE_AFTER), None);
    assert!(!recovery.exists());

    // A change is copied once the delay has passed, not before.
    add_rect(&mut h);
    let now = std::time::Instant::now();
    let wait = h.state_mut().autosave(now).expect("a copy is due");
    assert!(wait <= AUTOSAVE_AFTER, "{wait:?}");
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
    autosave_due(&mut h);
    let copies = recovery_copies(&recovery);
    assert_eq!(copies.len(), 1);
    assert!(copies[0].starts_with(h.state().recovery.dir()));
    let first = std::fs::read_to_string(&copies[0]).unwrap();
    assert!(first.contains("\"name\": \"Shelf\""), "{first}");
    assert!(recovery_files(&recovery, "tmp").is_empty());
    // Up to date: the window is idle again.
    let later = std::time::Instant::now() + AUTOSAVE_AFTER * 10;
    assert_eq!(h.state_mut().autosave(later), None);

    // The next change replaces the copy.
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery), copies);
    assert_ne!(std::fs::read_to_string(&copies[0]).unwrap(), first);

    // Saving removes it, and nothing was written next to the user's file.
    let file = user.join("shelf.labely");
    assert!(h.state_mut().run("doc.save", json!({"path": file})).ok);
    h.run();
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
    assert_eq!(std::fs::read_dir(&user).unwrap().count(), 1);

    // An edit of the saved document is copied with its file named in the header line.
    add_rect(&mut h);
    autosave_due(&mut h);
    let copy = std::fs::read_to_string(&recovery_copies(&recovery)[0]).unwrap();
    let header: serde_json::Value = serde_json::from_str(copy.lines().next().unwrap()).unwrap();
    assert_eq!(header["path"], json!(file));
    // Undoing back to the saved state leaves nothing to recover.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(!h.state().session.is_dirty(None));
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
}

/// Issue #115: closing with "Don't save" removes the copy, and so does a clean quit.
#[test]
fn discarding_and_quitting_leave_no_recovery_copy() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = dir.path().join("recovery");
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    // Beta is closed without saving: only Alpha's copy stays.
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Don’t save").click();
    h.run();
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery).len(), 1);

    // Quit, answering "Don't save" for Alpha: the session directory goes.
    let session_dir = h.state().recovery.dir().to_owned();
    assert!(session_dir.is_dir());
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!session_dir.exists());
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    // Frames after the quit write nothing.
    autosave_due(&mut h);
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    drop(h);

    // The next start has nothing to offer.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().recovery.found().is_empty());
}

/// Issue #115: after a crash the next start offers the copies; restored documents are
/// unsaved, keep their name and file, and the file is untouched until the user saves.
#[test]
fn crash_recovery_restores_unsaved_documents() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    let crashed = crashed_session(&recovery, &alpha_file);
    let on_disk = std::fs::read_to_string(&alpha_file).unwrap();

    // A second studio started while the first still runs leaves its copies alone.
    let mut other = harness(LabelyApp::new(None, recovery_options(&recovery)));
    other.run();
    assert!(other.state().recovery.found().is_empty());
    assert_eq!(other.state().ui.dialog, None);
    drop(other);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    // The crash: the first studio goes away without tidying up.
    let old_dir = crashed.state().recovery.dir().to_owned();
    drop(crashed);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, Some(Dialog::Recover));
    assert_eq!(h.state().session.doc_ids().count(), 0);
    assert!(h.query_by_label("Restore unsaved documents?").is_some());
    assert!(h.query_by_label("Alpha").is_some());
    assert!(h.query_by_label("Beta").is_some());
    assert!(
        h.query_by_label(&alpha_file.display().to_string())
            .is_some()
    );
    // While the offer is open, a third studio does not get the same copies.
    let third = LabelyApp::new(None, recovery_options(&recovery));
    assert!(third.recovery.found().is_empty());
    drop(third);

    h.get_by_label("Restore").click();
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    let docs = labely_core::commands::doc::open_docs(&h.state().session);
    let seen: Vec<_> = docs
        .iter()
        .map(|d| (d.name.as_str(), d.path.clone(), d.dirty))
        .collect();
    assert_eq!(
        seen,
        [
            ("Alpha", Some(alpha_file.display().to_string()), true),
            ("Beta", None, true)
        ]
    );
    let alpha = docs[0].doc_id.clone();
    let rects = |h: &Harness<'_, LabelyApp>, id: &str| {
        h.state().session.doc(Some(id)).unwrap().elements().count()
    };
    assert_eq!(rects(&h, &alpha), 2, "the unsaved edit is back");
    assert!(h.state().editing(), "a restored document is in front");
    // The user's file is as it was saved; the copies moved to this studio.
    assert_eq!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
    assert!(!old_dir.exists());
    let copies = recovery_copies(&recovery);
    assert_eq!(copies.len(), 2);
    assert!(
        copies
            .iter()
            .all(|c| c.starts_with(h.state().recovery.dir()))
    );
    // They are up to date: nothing is due.
    let later = std::time::Instant::now() + labely_studio::recovery::AUTOSAVE_AFTER * 10;
    assert_eq!(h.state_mut().autosave(later), None);

    // Save writes the restored document to its file and removes its copy.
    h.state_mut().activate(&alpha);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    assert!(!h.state().session.is_dirty(Some(&alpha)));
    assert_ne!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery).len(), 1);
}

/// Issue #115: "Discard" at start-up deletes the copies of the crashed studio.
#[test]
fn crash_recovery_discard_deletes_the_copies() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let on_disk = std::fs::read_to_string(&alpha_file).unwrap();

    // Quitting with the question unanswered keeps the copies for the next start.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert!(h.query_by_label("Restore unsaved documents?").is_some());
    close_window(&mut h);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    drop(h);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    h.get_by_label("Discard").click();
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(h.state().session.doc_ids().count(), 0);
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    assert_eq!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
}

/// Issue #115: a recovery copy that does not read or validate is skipped with a message;
/// the start-up goes on and the readable copies are still offered.
#[test]
fn unreadable_recovery_copy_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let copies = recovery_copies(&recovery);
    // Alpha's copy is cut off in the middle; Beta's gets a label no command would accept.
    let alpha = std::fs::read_to_string(&copies[0]).unwrap();
    std::fs::write(&copies[0], &alpha[..alpha.len() / 2]).unwrap();
    let beta = std::fs::read_to_string(&copies[1]).unwrap();
    assert!(beta.contains("\"width_mm\": 40.0"), "{beta}");
    std::fs::write(
        &copies[1],
        beta.replacen("\"width_mm\": 40.0", "\"width_mm\": -1.0", 1),
    )
    .unwrap();
    // And a session directory holding only rubbish.
    let junk = recovery.join("junk");
    std::fs::create_dir(&junk).unwrap();
    std::fs::write(junk.join("lock"), "").unwrap();
    std::fs::write(junk.join("doc1.labely-recovery"), [0xff, 0x00, 0x7b]).unwrap();

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, None, "nothing readable to offer");
    assert!(h.state().recovery.found().is_empty());
    assert_eq!(h.state().session.doc_ids().count(), 0);
    let status = h.state().ui.status.clone().expect("a message");
    assert!(status.error);
    assert!(status.text.contains("could not be read"), "{}", status.text);
    let named = copies[0].with_extension("unreadable").display().to_string();
    assert!(status.text.contains(&named), "{}", status.text);
    // Kept under another name for a rescue by hand, and not reported again.
    assert!(recovery_copies(&recovery).is_empty());
    assert_eq!(recovery_files(&recovery, "unreadable").len(), 3);
    drop(h);
    let app = LabelyApp::new(None, recovery_options(&recovery));
    assert!(app.ui.status.is_none());
    assert!(app.recovery.found().is_empty());
}

/// Issue #213: the inspector sets `hide_when_empty` on elements that can hold a binding.
#[test]
fn inspector_hide_when_empty_switch() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    let text = app
        .run(
            "element.add_text",
            json!({"x_mm": 2, "y_mm": 2, "width_mm": 40, "height_mm": 8, "text": "Tel: {{phone}}"}),
        )
        .created[0];
    let rect = app
        .run(
            "element.add_rect",
            json!({"x_mm": 2, "y_mm": 12, "width_mm": 10, "height_mm": 8}),
        )
        .created[0];
    app.select(&[text]);
    let mut h = harness(app);
    h.run();
    let on = |h: &Harness<'static, LabelyApp>| {
        let doc = h.state().session.doc(None).unwrap();
        doc.element(text).unwrap().hide_when_empty
    };
    assert!(!on(&h));
    let switch = |h: &Harness<'static, LabelyApp>| {
        h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Hide when empty")
            .is_some()
    };
    assert!(switch(&h));
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hide when empty")
        .scroll_to_me();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hide when empty")
        .click();
    h.run();
    assert!(on(&h));
    // A shape holds no binding, so it has no such switch.
    h.state_mut().select(&[rect]);
    h.run();
    assert!(!switch(&h));
}

/// Issue #214: the label tab fits the length to the content on a continuous roll, and the
/// print raster comes at the fitted length while the canvas keeps the design.
#[test]
fn label_tab_fits_the_length_on_continuous_media() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "element.add_rect",
        json!({"x_mm": 5, "y_mm": 2, "width_mm": 10, "height_mm": 8, "fill": true}),
    );
    app.select(&[]);
    let mut h = harness(app);
    h.run();
    let switch = |h: &Harness<'static, LabelyApp>| {
        h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Fit length to content")
            .is_some()
    };
    // Gap labels have a fixed length.
    assert!(!switch(&h));
    h.state_mut()
        .run("doc.set_label", json!({"media": "continuous"}));
    h.run();
    assert!(switch(&h));
    assert!(h.query_by_label("Longest label").is_none());
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Fit length to content")
        .scroll_to_me();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Fit length to content")
        .click();
    h.run();
    let fit =
        |h: &Harness<'static, LabelyApp>| h.state().session.doc(None).unwrap().label.fit_length;
    let on = fit(&h).expect("switched on");
    assert_eq!((on.min_mm, on.max_mm, on.margin_mm), (10.0, 300.0, 2.0));
    for label in [
        "Shortest label",
        "Longest label",
        "Margin after the content",
    ] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }

    // The preview shows what is printed: 10 mm of content and 2 mm of margin at 203 dpi.
    h.state_mut().ui.show_preview = true;
    h.run();
    let rows = h.state().raster().expect("a raster").size[1];
    assert_eq!(rows, 96, "12 mm at 203 dpi");
    assert_eq!(h.state().session.doc(None).unwrap().label.height_mm, 30.0);

    h.state_mut()
        .run("doc.set_label", json!({"fit_length": false}));
    h.run();
    assert!(fit(&h).is_none());
    assert_eq!(h.state().raster().expect("a raster").size[1], 240);
}

/// Answers every "open" dialog with one file.
#[cfg(feature = "pdf")]
#[derive(Debug)]
struct OpenPicker(std::path::PathBuf);

#[cfg(feature = "pdf")]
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
#[cfg(feature = "pdf")]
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
#[cfg(feature = "pdf")]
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

/// Issue #218: the label tab sets a cable-label tail, and hides it while the length is fitted.
#[test]
fn label_tab_sets_a_cable_tail() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 12, "height_mm": 60}));
    app.select(&[]);
    let mut h = harness(app);
    h.run();
    let tail = |h: &Harness<'static, LabelyApp>| h.state().session.doc(None).unwrap().label.tail;
    assert!(h.query_by_label("Tail length").is_none());
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Cable tail")
        .scroll_to_me();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Cable tail")
        .click();
    h.run();
    let on = tail(&h).expect("switched on");
    assert_eq!(on.side, labely_core::document::TailSide::Bottom);
    assert_eq!(on.length_mm, 20.0, "a third of the 60 mm height");
    assert!(h.query_by_label("Tail length").is_some());
    assert!(h.query_by_label("Tail side").is_some());
    // The tail is part of the label: its size stays.
    assert_eq!(h.state().session.doc(None).unwrap().label.height_mm, 60.0);

    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Cable tail")
        .click();
    h.run();
    assert!(tail(&h).is_none());

    // A fitted continuous label has no tail to offer.
    h.state_mut().run(
        "doc.set_label",
        json!({"media": "continuous", "fit_length": true}),
    );
    h.run();
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Cable tail")
            .is_none()
    );
}

/// The GS1 field list (ADR-0056): fields come from the data, problems show per field, and
/// adding, editing or removing a field writes the bracketed string back.
#[test]
fn gs1_fields_edit_the_element_string() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "element.add_barcode",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 46, "height_mm": 12,
            "symbology": "gs1_128", "data": "(01)09501101530004"}),
    );
    let id = app.session.doc(None).unwrap().elements().next().unwrap().id;
    app.select(&[id]);
    let mut h = harness(app);
    h.run();
    let data = |h: &Harness<'_, LabelyApp>| match &h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(id)
        .unwrap()
        .kind
    {
        labely_core::ElementKind::Barcode(b) => b.data.clone(),
        k => panic!("{k:?}"),
    };
    assert!(
        h.query_all_by_label_contains("check digit should be 3")
            .next()
            .is_some(),
        "the wrong GTIN check digit is shown"
    );
    // Accessibility clicks: the field list sits below the fold of the inspector.
    h.get_by_label("Add field").click_accesskit();
    h.run();
    assert_eq!(data(&h), "(01)09501101530004(10)");
    let value = h
        .get_all_by_role_and_label(egui::accesskit::Role::TextInput, "(10) Batch or lot number")
        .next()
        .unwrap();
    value.focus();
    value.type_text("LOT7");
    h.run();
    assert_eq!(data(&h), "(01)09501101530004(10)LOT7");
    h.get_all_by_label("Remove field")
        .next()
        .unwrap()
        .click_accesskit();
    h.run();
    assert_eq!(data(&h), "(10)LOT7");
    assert!(h.query_by_label("Valid GS1 data").is_some());
}

/// The content helper of a QR code (ADR-0060) reads the data into fields and writes the
/// escaped string back when a field is edited; data with parts it does not show stays.
#[test]
fn qr_content_fields_edit_the_data() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    app.run(
        "element.add_code2d",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 20,
            "data": "BEGIN:VCARD\nVERSION:3.0\nTEL:112\nEND:VCARD"}),
    );
    let card = app.session.doc(None).unwrap().elements().next().unwrap().id;
    let sae = "WIFI:S:Home;T:SAE;P:secret123;;";
    app.run(
        "element.add_code2d",
        json!({"x_mm": 25, "y_mm": 1, "width_mm": 20, "height_mm": 20, "data": sae}),
    );
    let wifi = app.session.doc(None).unwrap().elements().nth(1).unwrap().id;
    app.select(&[card]);
    let mut h = harness(app);
    h.run();
    let data = |h: &Harness<'_, LabelyApp>, id| match &h
        .state()
        .session
        .doc(None)
        .unwrap()
        .element(id)
        .unwrap()
        .kind
    {
        labely_core::ElementKind::Code2d(c) => c.data.clone(),
        k => panic!("{k:?}"),
    };
    assert!(h.query_by_label("Content type").is_some());
    assert!(
        h.query_all_by_role_and_label(egui::accesskit::Role::ComboBox, "Contact")
            .next()
            .is_some(),
        "the vCard is read as a contact"
    );
    let name = h
        .get_all_by_role_and_label(egui::accesskit::Role::TextInput, "Name")
        .last()
        .unwrap();
    name.focus();
    name.type_text("Doe, Ann");
    h.run();
    assert_eq!(
        data(&h, card),
        "BEGIN:VCARD\nVERSION:3.0\nN:Doe\\, Ann;;;;\nFN:Doe\\, Ann\nTEL:112\nEND:VCARD"
    );

    // Another writer's Wi-Fi string is shown as fields but not rewritten until edited.
    h.state_mut().select(&[wifi]);
    h.run();
    assert!(h.query_by_label_contains("rewrites this content").is_some());
    assert!(
        h.query_all_by_role_and_label(egui::accesskit::Role::TextInput, "Network name")
            .next()
            .is_some()
    );
    h.run();
    assert_eq!(data(&h, wifi), sae);
}

/// A template with a variable asked at print time, saved to `dir`; returns its path.
fn asked_template(dir: &std::path::Path, ask: bool) -> std::path::PathBuf {
    let mut app = LabelyApp::new(None, options());
    app.run(
        "doc.new",
        json!({"name": "Shelf", "width_mm": 30, "height_mm": 20}),
    );
    app.run(
        "element.add_text",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 26, "height_mm": 10, "text": "{{lot}}"}),
    );
    let mut p = json!({"name": "lot", "value": "", "ask_at_print": ask});
    if ask {
        p["prompt"] = json!("Lot number");
    }
    let env = app.run("variable.set", p);
    assert!(env.ok, "{:?}", env.error);
    let path = dir.join("shelf.labely");
    assert!(app.run("doc.save", json!({ "path": path })).ok);
    path
}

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

/// A file dropped on the window, as the native integration hands it over.
#[derive(Debug)]
struct DroppedPath(std::path::PathBuf);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn drop_file(h: &mut Harness<'static, LabelyApp>, path: &std::path::Path, at: Option<Pos2>) {
    if let Some(p) = at {
        h.hover_at(p);
        h.run();
    }
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(DroppedPath(path.to_path_buf())));
    h.run();
}

/// A 4 × 2 px PNG.
fn tiny_png() -> Vec<u8> {
    let image = egui::ColorImage::new([4, 2], vec![egui::Color32::BLACK; 8]);
    labely_studio::menu::image_png(&image).unwrap()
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

/// Issue #274: a check result belongs to the label and the content it was run on.
#[test]
fn check_result_is_not_shown_for_another_or_edited_label() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    new_doc(&mut h, "Alpha");
    let alpha = h.state().session.active_doc_id().unwrap().to_owned();
    new_doc(&mut h, "Beta");
    h.state_mut().activate(&alpha);
    labely_studio::menu::invoke(h.state_mut(), "doc.check");
    h.run();
    let not_run = |h: &Harness<'_, LabelyApp>| {
        assert_eq!(
            h.state().check_result().is_none(),
            h.query_all_by_label("Not checked yet.").next().is_some()
        );
        h.state().check_result().is_none()
    };
    assert!(!not_run(&h));

    h.get_by_label("Beta •").click();
    h.run();
    assert!(not_run(&h), "Alpha's result is not Beta's");
    h.state_mut().activate(&alpha);
    h.run();
    assert!(!not_run(&h), "Alpha did not change");
    add_rect(&mut h);
    assert!(not_run(&h), "the result is out of date");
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
    h.state_mut().ui.print.records = "3".into();
    let lot = |h: &Harness<'_, LabelyApp>| h.state().raster().unwrap().values["lot"].clone();
    assert_eq!(lot(&h), "L-42");

    h.state_mut().activate(&ids[1]);
    h.run();
    assert!(h.state().operating());
    assert_eq!(lot(&h), "");
    assert!(h.state().ui.print.variables.is_empty());
    assert_eq!(h.state().ui.print.records, "");

    // Back on the first label, what was typed there is still in the form.
    h.state_mut().activate(&ids[0]);
    h.run();
    assert_eq!(lot(&h), "L-42");
    assert_eq!(h.state().ui.print.records, "3");
}

/// Issue #274: the system clipboard keeps the copied text, so each paste of it moves on.
#[test]
fn pasting_again_does_not_cover_the_last_paste() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    new_doc(&mut h, "Shelf");
    add_rect(&mut h);
    h.state_mut().run("selection.set", json!({"ids": [1]}));
    h.event(egui::Event::Copy);
    h.run();
    let text = h.state().ui.clipboard.clone().expect("copied").text;
    for _ in 0..3 {
        h.event(egui::Event::Paste(text.clone()));
        h.run();
    }
    let doc = h.state().session.doc(None).unwrap();
    let at: Vec<_> = doc.elements().map(|e| (e.x_mm, e.y_mm)).collect();
    assert_eq!(at, [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)]);
}

/// Issue #274: a never-saved label without elements can still hold work.
#[test]
fn an_emptied_or_data_only_label_is_worth_saving() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = dir.path().join("recovery");
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    new_doc(&mut h, "Untouched");
    let mut worth = Vec::new();
    for (name, id, params) in [
        ("Data", "data.attach_csv", json!({"text": "name\nA\n"})),
        ("Serial", "data.set_serial", json!({})),
        (
            "Variable",
            "variable.set",
            json!({"name": "lot", "value": "7"}),
        ),
    ] {
        new_doc(&mut h, name);
        let env = h.state_mut().run(id, params);
        assert!(env.ok, "{:?}", env.error);
        worth.push(h.state().session.active_doc_id().unwrap().to_owned());
    }
    new_doc(&mut h, "Emptied");
    add_rect(&mut h);
    assert!(h.state_mut().run("element.delete", json!({"ids": [1]})).ok);
    worth.push(h.state().session.active_doc_id().unwrap().to_owned());
    let app = h.state();
    let needs: Vec<_> = app
        .session
        .doc_ids()
        .filter(|id| app.needs_save(id))
        .collect();
    assert_eq!(needs, worth);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), worth.len());
    drop(h);

    // Brought back after a crash there is nothing to undo, but the copies stay.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    h.get_by_label("Restore").click();
    h.run();
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), worth.len());
}

/// Issue #274: without a session directory of its own, the studio leaves the restored copies
/// where they are and keeps them up to date there.
#[test]
fn restored_copies_stay_when_they_cannot_be_moved() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let copies = recovery_copies(&recovery);
    let old_dir = copies[0].parent().unwrap().to_owned();

    let restore = || {
        let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
        // A file in its place: the session directory cannot be made.
        std::fs::write(h.state().recovery.dir(), "").unwrap();
        h.run();
        h.get_by_label("Restore").click();
        h.run();
        h
    };
    let mut h = restore();
    assert_eq!(h.state().session.doc_ids().count(), 2);
    assert_eq!(recovery_copies(&recovery), copies);
    let other = LabelyApp::new(None, recovery_options(&recovery));
    assert!(other.recovery.found().is_empty(), "they are in use");
    drop(other);

    // An edit reaches the copy; saving removes it.
    let before = std::fs::read(&copies[1]).unwrap();
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_ne!(std::fs::read(&copies[1]).unwrap(), before);
    let alpha = h.state().session.doc_ids().next().unwrap().to_owned();
    assert!(h.state_mut().run("doc.save", json!({"doc_id": alpha})).ok);
    h.run();
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery), copies[1..]);

    // After another crash it is offered again, and a clean quit tidies up.
    drop(h);
    let mut h = restore();
    assert_eq!(h.state().session.doc(None).unwrap().elements().count(), 2);
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!old_dir.exists());
}

/// Issue #274: the connection file goes with the confirmed quit, not only when the app is
/// dropped: a quit from the system on macOS ends the process without that.
#[test]
fn a_confirmed_quit_removes_the_connection_file() {
    let dir = tempfile::tempdir().unwrap();
    let conn = dir.path().join("mcp-connection.json");
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            mcp: true,
            mcp_port: 0,
            connection_file: Some(conn.clone()),
            ..options()
        },
    ));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    assert!(conn.is_file());
    h.run();
    system_quit(&mut h);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!conn.exists());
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

/// Issue #274: a merge that reaches the table's edge cannot grow over it.
#[test]
fn merge_buttons_stop_at_the_edge_of_the_table() {
    let mut app = LabelyApp::new(None, options());
    app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
    labely_studio::menu::invoke(&mut app, "element.add_table");
    let mut h = harness(app);
    h.run();
    let table = |h: &Harness<'_, LabelyApp>| {
        let doc = h.state().session.doc(None).unwrap();
        match &doc.elements().next().unwrap().kind {
            labely_core::ElementKind::Table(t) => t.clone(),
            k => panic!("{k:?}"),
        }
    };
    let (rows, cols) = (table(&h).row_heights.len(), table(&h).column_widths.len());
    for (label, n) in [("Merge right", cols), ("Merge down", rows)] {
        for _ in 1..n {
            assert!(!h.get_by_label(label).accesskit_node().is_disabled());
            tap(&mut h, label);
            h.run();
        }
        assert!(h.get_by_label(label).accesskit_node().is_disabled());
    }
    let merge = table(&h).merges[0];
    assert_eq!((merge.rows, merge.cols), (rows, cols));
}

/// Issue #274: element ids repeat between labels; the QR helper's picked type does not.
#[test]
fn the_qr_helper_keeps_its_type_per_label() {
    use egui::accesskit::Role;
    let mut app = LabelyApp::new(None, options());
    let mut ids = Vec::new();
    for _ in 0..2 {
        app.run("doc.new", json!({"width_mm": 50, "height_mm": 30}));
        let code = json!({"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 20, "data": "hello"});
        let created = app.run("element.add_code2d", code).created;
        app.select(&created);
        ids.push(app.session.active_doc_id().unwrap().to_owned());
    }
    let mut h = harness(app);
    h.run();
    let shows = |h: &Harness<'_, LabelyApp>, kind: &str| {
        h.query_all_by_role_and_label(Role::ComboBox, kind)
            .next()
            .is_some()
    };
    h.get_all_by_role_and_label(Role::ComboBox, "Text")
        .next()
        .unwrap()
        .click_accesskit();
    h.run();
    h.get_by_label("Wi-Fi").click_accesskit();
    h.run();
    assert!(shows(&h, "Wi-Fi"));
    h.state_mut().activate(&ids[0]);
    h.run();
    assert!(shows(&h, "Text") && !shows(&h, "Wi-Fi"));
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

/// Issue #277: a page import runs beside the UI. Cancelled, it adds nothing; when the label
/// changed under the dialog, the page is fitted to the label as it is then.
#[cfg(feature = "pdf")]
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
