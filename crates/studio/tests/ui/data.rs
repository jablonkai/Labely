//! The data pane and the records table.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use labely_studio::LabelyApp;
use serde_json::json;

use crate::common::{harness, options};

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
    assert_eq!(h.state().doc_view().record, 2);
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
    assert_eq!(h.state().doc_view().record, 3);
    assert_eq!(h.state().doc_view().found_record, Some(3));
    assert!(
        h.state().ui.record_query.is_empty(),
        "cleared for the next scan"
    );
    h.get_by_label("Print record 3").click();
    h.run();
    assert_eq!(h.state().doc_view().print.records, "3");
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
    assert_eq!(h.state().doc_view().record, 2);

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
    assert_eq!(h.state().doc_view().record, r);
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
