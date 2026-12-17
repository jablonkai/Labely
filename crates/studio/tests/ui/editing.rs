//! Edits, the clipboard and undo steps.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::LabelyApp;
use serde_json::json;

use crate::common::{add_rect, element_count, harness, new_doc, options};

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
