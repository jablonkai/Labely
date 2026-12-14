//! Variables asked for at print time (issue #212).

use labely_testkit::{FAKE_ADDRESS, test_kit};
use serde_json::json;

use crate::{add_text, err, ok};

#[test]
fn variable_set_marks_and_unmarks_ask_at_print() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 20}));
    let r = ok(s, "variable.set", json!({"name": "lot", "value": "A"}));
    assert_eq!(
        (&r["ask_at_print"], &r["prompt"]),
        (&json!(false), &json!(null))
    );
    assert!(s.doc(None).unwrap().ask_at_print.is_empty());

    // A label needs the flag.
    let e = err(
        s,
        "variable.set",
        json!({"name": "lot", "value": "A", "prompt": "Lot number"}),
    );
    assert_eq!(e.param.as_deref(), Some("prompt"));
    assert!(s.doc(None).unwrap().ask_at_print.is_empty(), "rolled back");

    let r = ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "A", "ask_at_print": true, "prompt": " Lot number "}),
    );
    assert_eq!(
        (&r["ask_at_print"], &r["prompt"]),
        (&json!(true), &json!("Lot number"))
    );
    // Absent params keep the flag and the label; the value still changes.
    let r = ok(s, "variable.set", json!({"name": "lot", "value": "B"}));
    assert_eq!(
        (&r["ask_at_print"], &r["prompt"]),
        (&json!(true), &json!("Lot number"))
    );
    let asked = s.doc(None).unwrap().asked_variables();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (
            asked[0].name.as_str(),
            asked[0].label.as_str(),
            asked[0].value.as_str()
        ),
        ("lot", "Lot number", "B")
    );
    assert_eq!(
        ok(s, "doc.get", json!({}))["document"]["ask_at_print"]["lot"]["label"],
        "Lot number"
    );

    // An empty label falls back to the name.
    ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "B", "prompt": ""}),
    );
    assert_eq!(s.doc(None).unwrap().asked_variables()[0].label, "lot");

    ok(s, "history.undo", json!({}));
    assert_eq!(
        s.doc(None).unwrap().asked_variables()[0].label,
        "Lot number"
    );

    let r = ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "B", "ask_at_print": false}),
    );
    assert_eq!(r["ask_at_print"], false);
    assert!(s.doc(None).unwrap().ask_at_print.is_empty());
}

#[test]
fn the_flag_round_trips_and_plain_files_stay_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain.labely");
    let asked = dir.path().join("asked.labely");
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 20}));
    ok(s, "variable.set", json!({"name": "lot", "value": "A"}));
    ok(s, "doc.save", json!({"path": plain.to_str().unwrap()}));
    let text = std::fs::read_to_string(&plain).unwrap();
    assert!(!text.contains("ask_at_print"), "no flag, no field: {text}");
    assert!(text.starts_with("{\n  \"format_version\": 2,"));

    ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "A", "ask_at_print": true, "prompt": "Lot"}),
    );
    ok(
        s,
        "variable.set",
        json!({"name": "who", "value": "", "ask_at_print": true}),
    );
    ok(s, "doc.save", json!({"path": asked.to_str().unwrap()}));
    let saved = s.doc(None).unwrap().clone();
    let text = std::fs::read_to_string(&asked).unwrap();
    assert!(
        text.contains("\"ask_at_print\": {\n    \"lot\": {\n      \"label\": \"Lot\"\n    },\n    \"who\": {}\n  }"),
        "{text}"
    );
    let loaded = labely_core::file::load(&asked).unwrap();
    assert_eq!(loaded, saved);
    // A file from before the flag loads with nothing asked.
    assert!(
        labely_core::file::load(&plain)
            .unwrap()
            .ask_at_print
            .is_empty()
    );
}

#[test]
fn job_variables_reach_the_bindings_and_leave_the_document_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    add_text(s, "{{lot}} {{free}}");
    ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "default", "ask_at_print": true}),
    );
    let saved = dir.path().join("a.labely");
    ok(s, "doc.save", json!({"path": saved.to_str().unwrap()}));
    let before = s.doc(None).unwrap().clone();
    let on_disk = std::fs::read_to_string(&saved).unwrap();
    let journal = ok(s, "history.journal", json!({}));
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));

    let vars = json!({"lot": "L-42", "free": "x"});
    let last =
        |kit: &labely_testkit::TestKit| kit.renderer.rendered_values().last().cloned().unwrap();

    kit.renderer.clear_values();
    let s = &mut kit.session;
    let env = s.execute("print.submit", json!({"variables": vars}));
    assert!(env.ok, "{:?}", env.error);
    assert!(env.warnings.is_empty(), "{:?}", env.warnings);
    assert!(env.changed.is_empty(), "{:?}", env.changed);
    let v = last(&kit);
    assert_eq!((v["lot"].as_str(), v["free"].as_str()), ("L-42", "x"));

    // Without them the document's own value prints.
    let s = &mut kit.session;
    ok(s, "print.submit", json!({}));
    assert_eq!(last(&kit)["lot"], "default");

    let s = &mut kit.session;
    ok(s, "render.preview", json!({"variables": vars}));
    assert_eq!(last(&kit)["lot"], "L-42");
    let s = &mut kit.session;
    let png = dir.path().join("a.png");
    ok(
        s,
        "export.png",
        json!({"path": png.to_str().unwrap(), "variables": vars}),
    );
    assert_eq!(last(&kit)["lot"], "L-42");
    let s = &mut kit.session;
    let pdf = dir.path().join("a.pdf");
    let r = ok(
        s,
        "export.pdf",
        json!({"path": pdf.to_str().unwrap(), "count": 2, "variables": vars}),
    );
    assert_eq!(r["pages"], 2);
    assert_eq!(last(&kit)["lot"], "L-42");

    // Nothing of it reached the document, its history or its file.
    let s = &mut kit.session;
    assert_eq!(*s.doc(None).unwrap(), before);
    assert!(!s.is_dirty(None));
    assert_eq!(ok(s, "doc.get", json!({}))["dirty"], false);
    assert_eq!(ok(s, "history.journal", json!({})), journal);
    ok(s, "doc.save", json!({}));
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), on_disk);

    // A name nothing uses is reported, a malformed one refused.
    let env = s.execute("render.preview", json!({"variables": {"typo": "1"}}));
    assert!(env.ok);
    assert!(
        env.warnings.iter().any(|w| w.contains("`typo`")),
        "{:?}",
        env.warnings
    );
    let e = err(s, "render.preview", json!({"variables": {"{{lot}}": "1"}}));
    assert_eq!(e.param.as_deref(), Some("variables"));
}

#[test]
fn job_variables_stay_below_data_and_serials_and_pin_the_clock() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 20}));
    add_text(s, "{{serial}} {{now}}");
    ok(s, "data.set_serial", json!({"start": 5}));
    kit.renderer.clear_values();
    let s = &mut kit.session;
    ok(
        s,
        "render.preview",
        json!({"variables": {"serial": "no", "now": "2020-02-03"}}),
    );
    let v = kit.renderer.rendered_values().last().cloned().unwrap();
    assert_eq!(
        (v["serial"].as_str(), v["now"].as_str()),
        ("5", "2020-02-03")
    );
    // A frontend's own preview fills them the same way.
    let vars = [("serial", "no"), ("now", "2020-02-03"), ("free", "x")]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into();
    let doc = kit.session.doc(None).unwrap();
    let mut own = labely_core::commands::binding_values_with(doc, None, 0, &vars);
    assert_eq!(own.remove("free").as_deref(), Some("x"));
    assert_eq!(own, v);
}

#[test]
fn an_empty_asked_variable_is_not_a_finding() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 20}));
    add_text(s, "{{lot}}");
    ok(s, "variable.set", json!({"name": "lot", "value": ""}));
    let empty = |s: &mut labely_core::Session| {
        ok(s, "doc.check", json!({}))["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["rule"] == "binding_empty")
    };
    assert!(empty(s));
    ok(
        s,
        "variable.set",
        json!({"name": "lot", "value": "", "ask_at_print": true}),
    );
    assert!(!empty(s));
}
