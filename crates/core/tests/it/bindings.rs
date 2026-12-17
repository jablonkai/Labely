//! Binding modifiers and `hide_when_empty` through the commands (ADR-0049).

use labely_core::commands::{binding_values, hidden_when_empty, interpolate};
use serde_json::{Value, json};

use crate::{add_text, elements, err, ok, session_with_doc};

/// Optional columns: `line2` and `phone` are empty in some records.
const CSV: &str = "name;line2;city;phone;qty;price\n\
                   Ada;Suite 4;London;555;7;3.14159\n\
                   Bob;;Paris;;12;2\n";

fn issues(s: &mut labely_core::Session, rule: &str) -> Vec<Value> {
    ok(s, "doc.check", json!({}))["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["rule"] == rule)
        .cloned()
        .collect()
}

/// The text of element `id` as record `record` (1-based) prints it.
fn printed(s: &labely_core::Session, id: u64, record: usize) -> String {
    let doc = s.doc(None).unwrap();
    let text = elements(s)
        .into_iter()
        .find(|e| e["id"] == id)
        .and_then(|e| e["text"].as_str().map(str::to_owned))
        .unwrap();
    interpolate(&text, &binding_values(doc, Some(record - 1), 0))
}

#[test]
fn modifiers_fill_a_merge_with_optional_columns() {
    let mut s = session_with_doc();
    ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    let address = add_text(
        &mut s,
        "{{name|upper}}\n{{line2|skipline}}\n{{city}}\nTel: {{phone|skipline}}",
    );
    assert_eq!(printed(&s, address, 1), "ADA\nSuite 4\nLondon\nTel: 555");
    assert_eq!(printed(&s, address, 2), "BOB\nParis");

    let numbers = add_text(
        &mut s,
        "{{qty:04}} × {{price:.2}} {{phone|default=no phone}} {{line2:03|default=0|lower}}",
    );
    assert_eq!(printed(&s, numbers, 1), "0007 × 3.14 555 suite 4");
    assert_eq!(printed(&s, numbers, 2), "0012 × 2.00 no phone 000");

    // The preview of a record shows the same values to every frontend.
    let r = ok(&mut s, "data.preview_record", json!({"record": 2}));
    assert_eq!(r["values"]["line2"], "");
}

#[test]
fn plain_and_date_bindings_are_as_before() {
    let mut s = session_with_doc();
    ok(
        &mut s,
        "variable.set",
        json!({"name": "now", "value": "2026-01-31 08:05"}),
    );
    ok(
        &mut s,
        "variable.set",
        json!({"name": "who", "value": "Ada"}),
    );
    ok(
        &mut s,
        "variable.set",
        json!({"name": "Price: EUR", "value": "9"}),
    );
    ok(
        &mut s,
        "variable.set",
        json!({"name": "a|b", "value": "pipe"}),
    );
    let id = add_text(
        &mut s,
        "{{who}} {{ who }} {{nobody}} {{now}} {{now:%d.%m.%Y %H:%M}} {{now+1d:%H|%M}} \
         {{Price: EUR}} {{a|b}} {{open",
    );
    assert_eq!(
        printed(&s, id, 1),
        "Ada Ada {{nobody}} 2026-01-31 31.01.2026 08:05 08|05 9 pipe {{open"
    );
    // The names are reported as written.
    let names = labely_core::commands::bound_names(s.doc(None).unwrap());
    assert!(names.contains(&"now+1d:%H|%M".to_owned()), "{names:?}");

    // A date takes the case modifier; its value keeps its own key.
    let id = add_text(&mut s, "{{now:%b %Y|upper}} {{now+1M:%B | lower}}");
    assert_eq!(printed(&s, id, 1), "JAN 2026 february");
    let values = binding_values(s.doc(None).unwrap(), None, 0);
    assert_eq!(
        values.get("now:%b %Y").map(String::as_str),
        Some("Jan 2026")
    );
    assert!(issues(&mut s, "binding_invalid").is_empty());
}

#[test]
fn check_reports_unknown_modifiers() {
    let mut s = session_with_doc();
    ok(
        &mut s,
        "variable.set",
        json!({"name": "who", "value": "Ada"}),
    );
    ok(
        &mut s,
        "variable.set",
        json!({"name": "blank", "value": ""}),
    );
    let id = add_text(&mut s, "{{who|title}} {{who:abc}} {{who|upper|lower}}");
    let bad = issues(&mut s, "binding_invalid");
    assert_eq!(bad.len(), 3, "{bad:?}");
    assert!(
        bad.iter()
            .all(|i| i["severity"] == "error" && i["element_id"] == id)
    );
    assert!(
        bad[0]["message"]
            .as_str()
            .unwrap()
            .contains("unknown modifier `title`")
    );
    assert!(
        bad[1]["message"]
            .as_str()
            .unwrap()
            .contains("number format")
    );
    assert_eq!(ok(&mut s, "doc.check", json!({}))["ok"], false);
    // What does not parse prints as written.
    assert_eq!(
        printed(&s, id, 1),
        "{{who|title}} {{who:abc}} {{who|upper|lower}}"
    );

    // Valid modifiers are no issue, and one that deals with an empty value silences
    // `binding_empty`.
    ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"text": "{{who:05|upper}} {{blank|default=-}}\n{{blank|skipline}}"}}),
    );
    assert!(issues(&mut s, "binding_invalid").is_empty());
    assert!(issues(&mut s, "binding_missing").is_empty());
    assert!(issues(&mut s, "binding_empty").is_empty());
    ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"text": "{{blank|upper}}"}}),
    );
    assert_eq!(issues(&mut s, "binding_empty").len(), 1);

    // An unknown name stays `binding_missing`, with or without modifiers.
    ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"text": "{{nobody|upper}} {{nothing|title}} {{Note: see}}"}}),
    );
    assert_eq!(issues(&mut s, "binding_missing").len(), 3);
    assert!(issues(&mut s, "binding_invalid").is_empty());
}

#[test]
fn hide_when_empty_is_an_element_prop() {
    let mut s = session_with_doc();
    let id = add_text(&mut s, "Tel: {{phone}}");
    // Left out of the file until it is set, so older documents save as before.
    assert!(elements(&s)[0].get("hide_when_empty").is_none());
    let r = ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"hide_when_empty": true}}),
    );
    assert_eq!(r["element"]["hide_when_empty"], true);
    ok(&mut s, "history.undo", json!({}));
    assert!(elements(&s)[0].get("hide_when_empty").is_none());
    ok(&mut s, "history.redo", json!({}));
    ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"hide_when_empty": null}}),
    );
    assert!(elements(&s)[0].get("hide_when_empty").is_none());
    let e = err(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"hide_when_empty": "yes"}}),
    );
    assert_eq!(e.param.as_deref(), Some("props.hide_when_empty"));
    // A document from before the field loads with it off.
    let mut old = elements(&s)[0].clone();
    old.as_object_mut().unwrap().remove("hide_when_empty");
    let el: labely_core::Element = serde_json::from_value(old).unwrap();
    assert!(!el.hide_when_empty);
}

#[test]
fn hide_when_empty_follows_the_record() {
    let mut s = session_with_doc();
    ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    let phone = add_text(&mut s, "Tel: {{phone}}");
    let both = add_text(&mut s, "{{line2}} {{phone|default=none}}");
    let fixed = add_text(&mut s, "Fragile");
    let unknown = add_text(&mut s, "{{nobody}}");
    for id in [phone, both, fixed, unknown] {
        ok(
            &mut s,
            "element.set_props",
            json!({"id": id, "props": {"hide_when_empty": true}}),
        );
    }
    let doc = s.doc(None).unwrap();
    let hidden = |id: u64, record: usize| {
        let e = doc.elements().find(|e| e.id.0 == id).unwrap();
        hidden_when_empty(e, &binding_values(doc, Some(record), 0))
    };
    assert!(!hidden(phone, 0) && hidden(phone, 1));
    // A default is a value; an element without bindings and an unknown name stay.
    assert!(!hidden(both, 0) && !hidden(both, 1));
    assert!(!hidden(fixed, 1) && !hidden(unknown, 1));
}

#[test]
fn hidden_empty_codes_are_not_rendered_or_checked() {
    let mut s = session_with_doc();
    ok(&mut s, "variable.set", json!({"name": "ean", "value": ""}));
    let id = ok(
        &mut s,
        "element.add_barcode",
        json!({"x_mm": 2, "y_mm": 12, "width_mm": 36, "height_mm": 10, "data": "{{ean}}"}),
    )["id"]
        .as_u64()
        .unwrap();
    let failing = |s: &mut labely_core::Session| {
        ok(s, "doc.check", json!({}))["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["element_id"] == id && i["rule"] != "binding_empty")
            .count()
    };
    assert!(failing(&mut s) > 0);
    ok(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"hide_when_empty": true}}),
    );
    assert_eq!(failing(&mut s), 0);
    assert!(issues(&mut s, "binding_empty").is_empty());
    // With a value the code is back, and checked: off the label it does not decode.
    ok(
        &mut s,
        "variable.set",
        json!({"name": "ean", "value": "12345"}),
    );
    assert_eq!(failing(&mut s), 0);
    ok(
        &mut s,
        "element.move",
        json!({"id": id, "x_mm": 30, "y_mm": 12}),
    );
    assert!(failing(&mut s) > 0);
}

#[test]
fn job_variables_count_as_used_behind_modifiers() {
    let mut s = session_with_doc();
    add_text(&mut s, "{{batch|upper}} {{lot:04}}");
    let e = s.execute(
        "render.preview",
        json!({"variables": {"batch": "b7", "lot": "12"}}),
    );
    assert!(e.ok, "{:?}", e.error);
    assert!(e.warnings.is_empty(), "{:?}", e.warnings);
    let e = s.execute("render.preview", json!({"variables": {"other": "x"}}));
    assert!(
        e.warnings.iter().any(|w| w.contains("`other`")),
        "{:?}",
        e.warnings
    );
}

/// An image's asset key can be bound too, also to a date or a job's own variable.
#[test]
fn image_asset_bindings_are_found() {
    use labely_core::document::ElementKind;
    let s = session_with_doc();
    let mut doc = s.doc(None).unwrap().clone();
    let id = doc.alloc_id();
    let e: labely_core::Element = serde_json::from_value(json!({
        "id": id, "x_mm": 0, "y_mm": 0, "width_mm": 5, "height_mm": 5,
        "type": "image", "asset": "{{logo}}-{{now:%Y}}",
    }))
    .unwrap();
    assert!(matches!(e.kind, ElementKind::Image(_)));
    doc.pages[0].elements.push(e);
    assert_eq!(labely_core::commands::bound_names(&doc), ["logo", "now:%Y"]);
    assert!(binding_values(&doc, None, 0).contains_key("now:%Y"));
}
