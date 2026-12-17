//! Canvas gestures, zoom, selection and the arrange commands.

use egui::{Key, Modifiers, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::LabelyApp;
use serde_json::json;

use crate::common::{drag, element_count, harness, options};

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
