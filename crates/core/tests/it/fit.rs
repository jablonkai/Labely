//! Length fitted to the content on continuous media (ADR-0050), through the commands.
//!
//! The fake renderer fills the box of every visible element at 203 dpi, so the last printed
//! row of a label is the bottom of its lowest box: 8 dots per mm, near enough.

use labely_testkit::{FAKE_ADDRESS, TestKit, test_kit};
use serde_json::{Value, json};

use crate::{err, ok};

/// Dots of `mm` at the fake model's 203 dpi.
fn dots(mm: f64) -> u64 {
    (mm * 203.0 / 25.4).round() as u64
}

/// A 40 × 30 mm continuous document with one box whose bottom is at 9 mm.
fn tape() -> TestKit {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 30, "media": "continuous", "printer_model": "test.fake"}),
    );
    add_box(s, 1.0, 8.0, "Head");
    kit
}

/// A text box 30 mm wide from `y` to `y + h`; returns its id.
fn add_box(s: &mut labely_core::Session, y: f64, h: f64, text: &str) -> u64 {
    ok(
        s,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": y, "width_mm": 30, "height_mm": h, "text": text}),
    )["id"]
        .as_u64()
        .unwrap()
}

fn height(s: &mut labely_core::Session, params: Value) -> u64 {
    ok(s, "render.preview", params)["height_dots"]
        .as_u64()
        .unwrap()
}

fn rules(s: &mut labely_core::Session) -> Vec<String> {
    ok(s, "doc.check", json!({}))["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["rule"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn set_label_switches_the_fit_on_and_off() {
    let mut s = crate::session_with_doc();
    // Die-cut media has a fixed length.
    let e = err(&mut s, "doc.set_label", json!({"fit_length": true}));
    assert_eq!(e.param.as_deref(), Some("fit_length"));
    let e = err(&mut s, "doc.set_label", json!({"fit_max_mm": 100}));
    assert_eq!(e.param.as_deref(), Some("fit_max_mm"));
    assert!(
        ok(&mut s, "doc.get", json!({}))["document"]["label"]
            .get("fit_length")
            .is_none()
    );

    let r = ok(
        &mut s,
        "doc.set_label",
        json!({"media": "continuous", "fit_length": true}),
    );
    assert_eq!(
        r["label"]["fit_length"],
        json!({"min_mm": 10.0, "max_mm": 300.0, "margin_mm": 2.0})
    );
    // One field at a time, as a form sends them.
    let r = ok(&mut s, "doc.set_label", json!({"fit_margin_mm": 0.5}));
    assert_eq!(
        r["label"]["fit_length"],
        json!({"min_mm": 10.0, "max_mm": 300.0, "margin_mm": 0.5})
    );
    let r = ok(
        &mut s,
        "doc.set_label",
        json!({"fit_length": true, "fit_min_mm": 15, "fit_max_mm": 80}),
    );
    assert_eq!(
        r["label"]["fit_length"],
        json!({"min_mm": 15.0, "max_mm": 80.0, "margin_mm": 0.5})
    );

    for (params, param) in [
        (json!({"fit_min_mm": 90}), "fit_min_mm"),
        (json!({"fit_min_mm": 0}), "fit_min_mm"),
        (json!({"fit_max_mm": -1}), "fit_max_mm"),
        (json!({"fit_margin_mm": -1}), "fit_margin_mm"),
        (json!({"fit_length": false, "fit_min_mm": 5}), "fit_min_mm"),
    ] {
        let e = err(&mut s, "doc.set_label", params.clone());
        assert_eq!(e.param.as_deref(), Some(param), "{params}");
    }
    // A refused edit changes nothing.
    let label = ok(&mut s, "doc.get", json!({}))["document"]["label"].clone();
    assert_eq!(label["fit_length"]["min_mm"], 15.0);

    let r = ok(&mut s, "doc.set_label", json!({"fit_length": false}));
    assert!(r["label"].get("fit_length").is_none());
    ok(&mut s, "history.undo", json!({}));
    let label = ok(&mut s, "doc.get", json!({}))["document"]["label"].clone();
    assert_eq!(label["fit_length"]["max_mm"], 80.0);
}

#[test]
fn a_file_without_the_fit_is_saved_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut kit = tape();
    let s = &mut kit.session;
    let path = dir.path().join("tape.labely");
    ok(s, "doc.save", json!({"path": path}));
    let before = std::fs::read_to_string(&path).unwrap();
    assert!(!before.contains("fit_length"), "{before}");

    ok(s, "doc.set_label", json!({"fit_length": true}));
    ok(s, "doc.save", json!({}));
    let with = std::fs::read_to_string(&path).unwrap();
    assert!(with.contains("\"fit_length\": {"), "{with}");
    // The file opens with the fit in it.
    let opened = ok(s, "doc.open", json!({"path": path}));
    let label = ok(s, "doc.get", json!({"doc_id": opened["doc_id"]}))["document"]["label"].clone();
    assert_eq!(label["fit_length"]["margin_mm"], 2.0);

    ok(s, "doc.set_label", json!({"fit_length": false}));
    ok(s, "doc.save", json!({}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn the_length_follows_the_content_with_margin_and_limits() {
    let mut kit = tape();
    let s = &mut kit.session;
    // Without the fit a continuous label has the length of the document.
    assert_eq!(height(s, json!({})), dots(30.0));

    // The box ends at 9 mm; 2 mm of margin follow.
    ok(s, "doc.set_label", json!({"fit_length": true}));
    assert_eq!(height(s, json!({})), dots(9.0) + dots(2.0));
    ok(s, "doc.set_label", json!({"fit_margin_mm": 5}));
    assert_eq!(height(s, json!({})), dots(9.0) + dots(5.0));
    // The design keeps its length, and an editor can ask for it.
    let label = ok(s, "doc.get", json!({}))["document"]["label"].clone();
    assert_eq!(label["height_mm"], 30.0);
    assert_eq!(height(s, json!({"fit_length": false})), dots(30.0));
    assert_eq!(
        height(s, json!({"fit_length": true})),
        dots(9.0) + dots(5.0)
    );

    // Never shorter than the minimum …
    ok(s, "doc.set_label", json!({"fit_min_mm": 25}));
    assert_eq!(height(s, json!({})), dots(25.0));
    ok(
        s,
        "doc.set_label",
        json!({"fit_min_mm": 4, "fit_margin_mm": 0}),
    );
    assert_eq!(height(s, json!({})), dots(9.0));
    // … and never longer than the maximum, which doc.check reports.
    assert!(!rules(s).contains(&"length_cut".to_owned()));
    ok(s, "doc.set_label", json!({"fit_max_mm": 6}));
    assert_eq!(height(s, json!({})), dots(6.0));
    assert!(rules(s).contains(&"length_cut".to_owned()));

    // A blank label is as long as the minimum.
    ok(s, "doc.set_label", json!({"fit_max_mm": 300}));
    let id = ok(s, "doc.get", json!({}))["document"]["pages"][0]["elements"][0]["id"].clone();
    ok(
        s,
        "element.set_props",
        json!({"id": id, "props": {"hidden": true}}),
    );
    assert_eq!(height(s, json!({})), dots(4.0));
}

#[test]
fn content_past_the_design_length_grows_the_label() {
    let mut kit = tape();
    let s = &mut kit.session;
    add_box(s, 40.0, 20.0, "Tail");
    // At a fixed length the box is outside the label.
    assert!(rules(s).contains(&"out_of_bounds".to_owned()));
    assert_eq!(height(s, json!({})), dots(30.0));

    ok(s, "doc.set_label", json!({"fit_length": true}));
    assert_eq!(height(s, json!({})), dots(60.0) + dots(2.0));
    assert!(!rules(s).contains(&"out_of_bounds".to_owned()));
    ok(s, "doc.set_label", json!({"fit_max_mm": 50}));
    assert_eq!(height(s, json!({})), dots(50.0));
    let found = rules(s);
    assert!(found.contains(&"out_of_bounds".to_owned()), "{found:?}");
    assert!(found.contains(&"length_cut".to_owned()), "{found:?}");
}

/// Record 1 fills both lines, record 2 only the first; `{{n}}` is a serial.
fn merge() -> TestKit {
    let mut kit = tape();
    let s = &mut kit.session;
    ok(
        s,
        "data.attach_csv",
        json!({"text": "name;note\nAda;fragile\nBob;\n"}),
    );
    let note = add_box(s, 20.0, 10.0, "{{note}}");
    ok(
        s,
        "element.set_props",
        json!({"id": note, "props": {"hide_when_empty": true}}),
    );
    ok(s, "doc.set_label", json!({"fit_length": true}));
    kit
}

#[test]
fn every_record_of_a_merge_has_its_own_length() {
    let dir = tempfile::tempdir().unwrap();
    let mut kit = merge();
    let s = &mut kit.session;
    let (long, short) = (dots(30.0) + dots(2.0), dots(9.0) + dots(2.0));
    assert_eq!(height(s, json!({"record": 1})), long);
    assert_eq!(height(s, json!({"record": 2})), short);

    let png = dir.path().join("b.png");
    let r = ok(s, "export.png", json!({"path": png, "record": 2}));
    assert_eq!(r["height_dots"], short);

    let pdf = dir.path().join("all.pdf");
    assert_eq!(ok(s, "export.pdf", json!({"path": pdf}))["pages"], 2);
    let text = String::from_utf8_lossy(&std::fs::read(&pdf).unwrap()).into_owned();
    let boxes: Vec<&str> = text
        .match_indices("/MediaBox [")
        .map(|(i, _)| text[i..].split(']').next().unwrap())
        .collect();
    let pt = |rows: u64| rows as f64 * 72.0 / 203.0;
    assert_eq!(
        boxes,
        [
            format!("/MediaBox [0 0 113.386 {:.3}", pt(long)),
            format!("/MediaBox [0 0 113.386 {:.3}", pt(short)),
        ]
    );

    // The printer gets each page at its own length, and feeds that much.
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    let job = ok(s, "print.submit", json!({"copies": 2}));
    assert_eq!(job["state"], "done", "{job}");
    let (_, printed) = kit.devices.prints().pop().unwrap();
    let rows: Vec<u64> = printed
        .pages
        .iter()
        .map(|p| u64::from(p.height()))
        .collect();
    assert_eq!(rows, [long, short]);
    assert_eq!(printed.media, labely_core::document::MediaType::Continuous);
    assert_eq!(printed.copies, 2);

    // Record order and a job variable count too.
    ok(s, "print.submit", json!({"records": "2,1"}));
    let (_, printed) = kit.devices.prints().pop().unwrap();
    let rows: Vec<u64> = printed
        .pages
        .iter()
        .map(|p| u64::from(p.height()))
        .collect();
    assert_eq!(rows, [short, long]);
}

#[test]
fn job_variables_and_serials_change_the_length() {
    let mut kit = tape();
    let s = &mut kit.session;
    ok(s, "variable.set", json!({"name": "extra", "value": ""}));
    let id = add_box(s, 20.0, 10.0, "{{extra}}");
    ok(
        s,
        "element.set_props",
        json!({"id": id, "props": {"hide_when_empty": true}}),
    );
    ok(s, "doc.set_label", json!({"fit_length": true}));
    let (long, short) = (dots(30.0) + dots(2.0), dots(9.0) + dots(2.0));
    assert_eq!(height(s, json!({})), short);
    assert_eq!(height(s, json!({"variables": {"extra": "x"}})), long);

    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    ok(
        s,
        "print.submit",
        json!({"count": 2, "variables": {"extra": "x"}}),
    );
    let (_, printed) = kit.devices.prints().pop().unwrap();
    assert!(printed.pages.iter().all(|p| u64::from(p.height()) == long));
    // The job's values did not reach the document.
    assert_eq!(height(s, json!({})), short);
}

#[test]
fn a_print_moved_down_gets_the_rows_it_needs() {
    let mut kit = tape();
    let s = &mut kit.session;
    ok(s, "doc.set_label", json!({"fit_length": true}));
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    let content = dots(9.0);
    for (params, rows) in [
        (json!({}), content + dots(2.0)),
        (json!({"offset_y_mm": 3}), content + dots(2.0) + dots(3.0)),
        (json!({"offset_y_mm": -3}), content + dots(2.0)),
        (json!({"rotate_180": true}), content + dots(2.0)),
    ] {
        ok(s, "print.submit", params.clone());
        let (_, printed) = kit.devices.prints().pop().unwrap();
        let page = &printed.pages[0];
        assert_eq!(u64::from(page.height()), rows, "{params}");
        // Moved down, the content keeps its margin after it.
        if params.get("offset_y_mm") == Some(&json!(3)) {
            let last = u64::from(page.last_black_row().unwrap());
            assert_eq!(last + 1, content + dots(3.0));
        }
    }
}

#[test]
fn die_cut_media_ignores_the_fit() {
    let mut kit = merge();
    let s = &mut kit.session;
    // A file may carry the fit with any media: it only counts on continuous media.
    for media in ["gap", "black_mark", "transparent"] {
        let r = ok(s, "doc.set_label", json!({"media": media}));
        assert_eq!(r["label"]["fit_length"]["max_mm"], 300.0);
        assert_eq!(height(s, json!({"record": 1})), dots(30.0), "{media}");
        assert_eq!(height(s, json!({"record": 2})), dots(30.0), "{media}");
        assert!(!rules(s).contains(&"length_cut".to_owned()));
    }
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    ok(s, "print.submit", json!({}));
    let (_, printed) = kit.devices.prints().pop().unwrap();
    assert!(
        printed
            .pages
            .iter()
            .all(|p| u64::from(p.height()) == dots(30.0))
    );

    ok(s, "doc.set_label", json!({"media": "continuous"}));
    assert_eq!(height(s, json!({"record": 2})), dots(9.0) + dots(2.0));
}

/// Without the fit the renderer is asked for the document once per label, as before.
#[test]
fn a_document_without_the_fit_is_rendered_as_before() {
    let mut kit = tape();
    let before = {
        let s = &mut kit.session;
        ok(s, "render.preview", json!({}))["png_base64"].clone()
    };
    kit.renderer.clear_values();
    let s = &mut kit.session;
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    ok(s, "print.submit", json!({"count": 3}));
    assert_eq!(kit.renderer.rendered_values().len(), 3);
    let (_, printed) = kit.devices.prints().pop().unwrap();
    assert!(
        printed
            .pages
            .iter()
            .all(|p| u64::from(p.height()) == dots(30.0))
    );

    // Switching the fit on and off again leaves the same raster.
    ok(s, "doc.set_label", json!({"fit_length": true}));
    ok(s, "doc.set_label", json!({"fit_length": false}));
    assert_eq!(ok(s, "render.preview", json!({}))["png_base64"], before);
}
