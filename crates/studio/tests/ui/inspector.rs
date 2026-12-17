//! The inspector: element properties, the label tab and check results.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_studio::LabelyApp;
use serde_json::json;

use crate::common::{add_rect, harness, new_doc, options, tap};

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
