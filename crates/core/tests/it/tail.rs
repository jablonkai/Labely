//! The tail of a cable label (ADR-0054), through the commands.

use labely_core::ErrorCode;
use labely_core::commands::template::{Category, STARTERS};
use serde_json::{Value, json};

use crate::{err, ok, session_with_doc};

fn rules(s: &mut labely_core::Session) -> Vec<(String, Option<u64>)> {
    ok(s, "doc.check", json!({}))["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["rule"].as_str().unwrap().to_owned(),
                i["element_id"].as_u64(),
            )
        })
        .collect()
}

fn in_tail(s: &mut labely_core::Session) -> Vec<u64> {
    rules(s)
        .into_iter()
        .filter(|(r, _)| r == "in_tail")
        .map(|(_, id)| id.unwrap())
        .collect()
}

fn add(s: &mut labely_core::Session, x: f64, y: f64, w: f64, h: f64) -> u64 {
    ok(
        s,
        "element.add_text",
        json!({"x_mm": x, "y_mm": y, "width_mm": w, "height_mm": h, "text": "A"}),
    )["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn set_label_sets_moves_and_removes_the_tail() {
    let mut s = session_with_doc();
    let r = ok(&mut s, "doc.set_label", json!({"tail_length_mm": 10}));
    assert_eq!(
        r["label"]["tail"],
        json!({"side": "bottom", "length_mm": 10.0})
    );
    // The side alone moves it, the length alone keeps the side.
    let r = ok(&mut s, "doc.set_label", json!({"tail_side": "right"}));
    assert_eq!(r["label"]["tail"]["side"], "right");
    let r = ok(&mut s, "doc.set_label", json!({"tail_length_mm": 25}));
    assert_eq!(
        r["label"]["tail"],
        json!({"side": "right", "length_mm": 25.0})
    );
    // One undo step per call.
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(s.doc(None).unwrap().label.tail.unwrap().length_mm, 10.0);
    let r = ok(&mut s, "doc.set_label", json!({"tail_length_mm": 0}));
    assert!(r["label"].get("tail").is_none());
}

#[test]
fn set_label_refuses_a_bad_tail() {
    let mut s = session_with_doc(); // 40 × 30 mm
    for (params, param) in [
        (json!({"tail_length_mm": -1}), "tail_length_mm"),
        (json!({"tail_length_mm": 30}), "tail_length_mm"),
        (
            json!({"tail_length_mm": 31, "tail_side": "top"}),
            "tail_length_mm",
        ),
        (
            json!({"tail_length_mm": 40, "tail_side": "left"}),
            "tail_length_mm",
        ),
        (json!({"tail_side": "left"}), "tail_side"),
        (
            json!({"tail_length_mm": 0, "tail_side": "left"}),
            "tail_side",
        ),
    ] {
        let e = err(&mut s, "doc.set_label", params.clone());
        assert_eq!(e.code, ErrorCode::BadParams, "{params}");
        assert_eq!(e.param.as_deref(), Some(param), "{params}");
    }
    let e = err(&mut s, "doc.set_label", json!({"tail_side": "middle"}));
    assert_eq!(e.code, ErrorCode::BadParams);
    // 35 mm fits across the 40 mm width, not along the 30 mm height.
    ok(
        &mut s,
        "doc.set_label",
        json!({"tail_length_mm": 35, "tail_side": "left"}),
    );
    let e = err(&mut s, "doc.set_label", json!({"tail_side": "top"}));
    assert_eq!(e.param.as_deref(), Some("tail_length_mm"));
    // Shrinking the label under the tail is refused too, and nothing changed.
    let e = err(&mut s, "doc.set_label", json!({"width_mm": 30}));
    assert_eq!(e.param.as_deref(), Some("tail_length_mm"));
    assert_eq!(s.doc(None).unwrap().label.width_mm, 40.0);
    assert!(s.doc(None).unwrap().label.tail.is_some());
}

#[test]
fn a_tail_and_the_length_fit_exclude_each_other() {
    let mut s = session_with_doc();
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 10}));
    let e = err(
        &mut s,
        "doc.set_label",
        json!({"media": "continuous", "fit_length": true}),
    );
    assert_eq!(e.param.as_deref(), Some("fit_length"));
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 0}));
    ok(
        &mut s,
        "doc.set_label",
        json!({"media": "continuous", "fit_length": true}),
    );
    let e = err(&mut s, "doc.set_label", json!({"tail_length_mm": 10}));
    assert_eq!(e.param.as_deref(), Some("tail_length_mm"));
    // On die-cut media the stored fit does not count, so a tail is fine.
    ok(
        &mut s,
        "doc.set_label",
        json!({"media": "gap", "tail_length_mm": 10}),
    );
    let e = err(&mut s, "doc.set_label", json!({"media": "continuous"}));
    assert_eq!(e.param.as_deref(), Some("tail_length_mm"));
}

#[test]
fn check_reports_each_element_in_the_tail() {
    let mut s = session_with_doc(); // 40 × 30 mm
    let top = add(&mut s, 1.0, 1.0, 30.0, 8.0); // 1..9
    let edge = add(&mut s, 1.0, 10.0, 30.0, 10.0); // ends on the tail's edge at 20
    let across = add(&mut s, 1.0, 15.0, 30.0, 10.0); // 15..25, into the tail
    let inside = add(&mut s, 1.0, 22.0, 30.0, 6.0); // 22..28
    assert!(in_tail(&mut s).is_empty(), "no tail, no warning");

    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 10}));
    assert_eq!(in_tail(&mut s), vec![across, inside]);
    let check = ok(&mut s, "doc.check", json!({}));
    assert_eq!(check["ok"], true, "a warning only: {check}");
    let issue = check["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["rule"] == "in_tail")
        .unwrap();
    assert_eq!(issue["severity"], "warning");

    // A hidden element prints nothing.
    ok(
        &mut s,
        "element.set_props",
        json!({"id": inside, "props": {"hidden": true}}),
    );
    assert_eq!(in_tail(&mut s), vec![across]);

    // On the top (y to 10) only the first reaches in; `edge` starts on its edge. On the
    // right (x from 30) every visible box does.
    ok(&mut s, "doc.set_label", json!({"tail_side": "top"}));
    assert_eq!(in_tail(&mut s), vec![top]);
    ok(&mut s, "doc.set_label", json!({"tail_side": "right"}));
    assert_eq!(in_tail(&mut s), vec![top, edge, across]);
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 9}));
    assert!(
        in_tail(&mut s).is_empty(),
        "boxes end at x = 31: {:?}",
        rules(&mut s)
    );
}

#[test]
fn the_tail_turns_with_the_label() {
    let mut s = session_with_doc(); // 40 × 30 mm
    ok(
        &mut s,
        "doc.set_label",
        json!({"tail_length_mm": 10, "tail_side": "top"}),
    );
    let id = add(&mut s, 1.0, 12.0, 30.0, 8.0);
    let side = |s: &mut labely_core::Session, params: Value| {
        let r = ok(s, "doc.rotate_label", params);
        r["label"]["tail"]["side"].as_str().unwrap().to_owned()
    };
    let turns: Vec<String> = (0..4).map(|_| side(&mut s, json!({}))).collect();
    assert_eq!(turns, ["right", "bottom", "left", "top"]);
    let turns: Vec<String> = (0..4)
        .map(|_| side(&mut s, json!({"direction": "ccw"})))
        .collect();
    assert_eq!(turns, ["left", "bottom", "right", "top"]);
    // Content clear of the tail stays clear after a turn.
    side(&mut s, json!({}));
    assert!(in_tail(&mut s).is_empty(), "{id}: {:?}", rules(&mut s));
    // Without the content only the paper turns, tail and all.
    assert_eq!(side(&mut s, json!({"rotate_content": false})), "bottom");
}

#[test]
fn paper_apply_keeps_a_tail_that_fits() {
    let mut s = session_with_doc();
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 20}));
    let r = s.execute("paper.apply", json!({"id": "std:50x30"}));
    assert!(r.ok && r.warnings.is_empty(), "{r:?}");
    assert_eq!(r.result.unwrap()["label"]["tail"]["length_mm"], 20.0);
    let r = s.execute("paper.apply", json!({"id": "std:25x15"}));
    assert!(r.ok, "{r:?}");
    assert!(r.result.unwrap()["label"].get("tail").is_none());
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
}

#[test]
fn the_tail_does_not_change_what_is_printed() {
    let mut s = session_with_doc();
    add(&mut s, 1.0, 1.0, 30.0, 8.0);
    add(&mut s, 1.0, 20.0, 30.0, 8.0);
    let before = ok(&mut s, "render.preview", json!({}));
    for side in ["top", "bottom", "left", "right"] {
        ok(
            &mut s,
            "doc.set_label",
            json!({"tail_length_mm": 12, "tail_side": side}),
        );
        let after = ok(&mut s, "render.preview", json!({}));
        assert_eq!(after["png_base64"], before["png_base64"], "{side}");
        assert_eq!(after["height_dots"], before["height_dots"], "{side}");
    }
}

#[test]
fn files_without_a_tail_save_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.labely"), dir.path().join("b.labely"));
    let mut s = session_with_doc();
    add(&mut s, 1.0, 1.0, 30.0, 8.0);
    ok(&mut s, "doc.save", json!({"path": a}));
    let saved = std::fs::read_to_string(&a).unwrap();
    assert!(!saved.contains("tail"), "{saved}");

    // A file from before the tail opens unchanged and saves byte for byte the same.
    let mut s = labely_testkit::test_session();
    ok(&mut s, "doc.open", json!({"path": a}));
    assert!(s.doc(None).unwrap().label.tail.is_none());
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 5}));
    ok(&mut s, "doc.set_label", json!({"tail_length_mm": 0}));
    ok(&mut s, "doc.save", json!({"path": b}));
    assert_eq!(std::fs::read(&b).unwrap(), saved.as_bytes());

    // With a tail it round-trips.
    ok(
        &mut s,
        "doc.set_label",
        json!({"tail_length_mm": 7.5, "tail_side": "left"}),
    );
    ok(&mut s, "doc.save", json!({}));
    let mut s2 = labely_testkit::test_session();
    ok(&mut s2, "doc.open", json!({"path": b}));
    let t = s2.doc(None).unwrap().label.tail.unwrap();
    assert_eq!(t.length_mm, 7.5);
    assert_eq!(t.side, labely_core::document::TailSide::Left);

    // A file whose tail does not fit its label is refused on open.
    let text = std::fs::read_to_string(&b)
        .unwrap()
        .replace("\"length_mm\": 7.5", "\"length_mm\": 70.0");
    std::fs::write(&a, text).unwrap();
    let e = err(&mut s2, "doc.open", json!({"path": a}));
    assert_eq!(e.code, ErrorCode::BadParams);
}

#[test]
fn cable_templates_keep_their_content_out_of_the_tail() {
    let mut s = labely_testkit::test_session();
    let mut tails = 0;
    for t in STARTERS.iter().filter(|t| t.category == Category::Cables) {
        ok(
            &mut s,
            "template.new",
            json!({"ref": format!("starter:{}", t.id)}),
        );
        let doc = s.doc(None).unwrap();
        if let Some(tail) = doc.label.tail {
            tails += 1;
            let (x0, y0, x1, y1) = doc.label.printable_rect();
            assert!(tail.length_mm > 0.0 && x1 > x0 && y1 > y0, "{}", t.id);
        }
        let check = ok(&mut s, "doc.check", json!({}));
        assert_eq!(check["ok"], true, "{}: {check}", t.id);
        assert!(in_tail(&mut s).is_empty(), "{}: {check}", t.id);
    }
    assert!(tails >= 1, "at least one cable starter has a tail");
    // cable-wrap: the old 12 × 40 mm design on top of a 20 mm tail.
    ok(&mut s, "template.new", json!({"ref": "starter:cable-wrap"}));
    let label = &s.doc(None).unwrap().label;
    assert_eq!(label.printable_rect(), (0.0, 0.0, 12.0, 40.0));
}
