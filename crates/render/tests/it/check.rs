//! `doc.check` rules that need the real rasteriser: quiet zone, image contrast and the
//! barcode round-trip.

use std::sync::Arc;

use labely_core::{Services, Session};
use labely_render::LabelRenderer;
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::new(Services {
        renderer: Arc::new(LabelRenderer::new()),
        devices: Arc::new(labely_testkit::FakeDeviceHub::new()),
    });
    assert!(
        s.execute("doc.new", json!({"width_mm": 50, "height_mm": 30}))
            .ok
    );
    s
}

fn rules(s: &mut Session) -> Vec<(String, Option<u64>)> {
    let env = s.execute("doc.check", json!({"dpi": 300}));
    assert!(env.ok, "{:?}", env.error);
    env.result.unwrap()["issues"]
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

fn add(s: &mut Session, id: &str, p: Value) -> u64 {
    let env = s.execute(id, p);
    assert!(env.ok, "{:?}", env.error);
    env.created[0].0
}

#[test]
fn quiet_zone_needs_space_beside_a_barcode() {
    let mut s = session();
    let tight = add(
        &mut s,
        "element.add_barcode",
        json!({"x_mm": 0, "y_mm": 2, "width_mm": 50, "height_mm": 10, "data": "LABELY-1234"}),
    );
    let roomy = add(
        &mut s,
        "element.add_barcode",
        json!({"x_mm": 10, "y_mm": 16, "width_mm": 30, "height_mm": 10, "data": "12"}),
    );
    let r = rules(&mut s);
    assert!(r.contains(&("quiet_zone".to_owned(), Some(tight))), "{r:?}");
    assert!(
        !r.contains(&("quiet_zone".to_owned(), Some(roomy))),
        "{r:?}"
    );
}

/// On a fitted label the space below a code ends at the fitted length, not at `height_mm`.
#[test]
fn quiet_zone_follows_the_fitted_length() {
    let qr = |w: f64, h: f64| {
        (
            "element.add_code2d",
            json!({"x_mm": 12, "y_mm": 12, "width_mm": w, "height_mm": h, "data": "LABELY"}),
        )
    };
    let turned = |deg: i32| {
        (
            "element.add_barcode",
            json!({"x_mm": 5, "y_mm": 25, "width_mm": 40, "height_mm": 10, "data": "LABELY-1234",
                "rotation_deg": deg}),
        )
    };
    // (code, design height, blank feed after the last dot, warns)
    let cases = [
        // The code reaches past the design height, and the label grows with it.
        (qr(20.0, 20.0), 20, 5.0, false),
        (qr(20.0, 20.0), 20, 0.5, true),
        (turned(90), 30, 5.0, false),
        (turned(90), 30, 0.5, true),
        (turned(270), 30, 5.0, false),
        // The design is longer than the label that comes out.
        (qr(20.0, 20.0), 100, 0.5, true),
        (qr(20.0, 20.0), 100, 5.0, false),
        (turned(90), 100, 0.5, true),
        // The label ends inside the blank part of the box.
        (qr(20.0, 40.0), 100, 5.0, false),
        (qr(20.0, 40.0), 100, 0.5, true),
        // The sides of an upright barcode do not depend on the length.
        (turned(0), 30, 0.5, false),
    ];
    for ((cmd, params), height_mm, margin_mm, warns) in cases {
        let mut s = session();
        let env = s.execute(
            "doc.set_label",
            json!({"height_mm": height_mm, "media": "continuous", "fit_length": true,
                "fit_margin_mm": margin_mm}),
        );
        assert!(env.ok, "{:?}", env.error);
        let case = format!("{params} on {height_mm} mm, margin {margin_mm} mm");
        let id = add(&mut s, cmd, params);
        let r = rules(&mut s);
        assert_eq!(
            r.contains(&("quiet_zone".to_owned(), Some(id))),
            warns,
            "{case}: {r:?}"
        );
    }
}

/// Add `pages` after the first page of the open document. No command makes a second page,
/// but a file may hold several.
fn add_pages(s: &mut Session, pages: &[Value]) {
    let text = labely_core::file::to_json(s.doc(None).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    for elements in pages {
        v["pages"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "elements": elements }));
    }
    let doc = labely_core::file::from_json(&v.to_string()).unwrap();
    s.adopt_unsaved(doc, None);
}

/// An element takes quiet zone only from the codes of its own page.
#[test]
fn quiet_zone_ignores_the_other_pages() {
    let rect = json!({"id": 100, "type": "rect", "x_mm": 31, "y_mm": 5, "width_mm": 5,
        "height_mm": 20, "fill": true});
    let qr = json!({"id": 101, "type": "code2d", "symbology": "qr", "data": "LABELY",
        "x_mm": 10, "y_mm": 5, "width_mm": 20.5, "height_mm": 20.5});
    for (pages, warns) in [
        (vec![json!([rect]), json!([qr])], false),
        (vec![json!([rect, qr])], true),
    ] {
        let mut s = session();
        add_pages(&mut s, &pages);
        let r = rules(&mut s);
        assert_eq!(
            r.contains(&("quiet_zone".to_owned(), Some(101))),
            warns,
            "{pages:?}: {r:?}"
        );
    }
}

/// The blank part of a tall or wide 2D box counts on the sides where it is.
#[test]
fn quiet_zone_counts_the_blank_part_of_a_2d_box_per_axis() {
    // (x, y, width, height, rotation, warns) on a 50 × 30 mm label
    let cases = [
        // Tall box flush with the top and bottom edge, then with the left edge.
        (15.0, 0.0, 18.0, 30.0, 0, false),
        (0.0, 0.0, 18.0, 30.0, 0, true),
        // Wide box flush with the left and right edge, then with the top edge.
        (0.0, 6.0, 50.0, 18.0, 0, false),
        (0.0, 0.0, 50.0, 18.0, 0, true),
        // A wide box turned into a tall one, and the other way round.
        (10.0, 6.0, 30.0, 18.0, 90, false),
        (-6.0, 6.0, 30.0, 18.0, 270, true),
        (16.0, -10.0, 18.0, 50.0, 90, false),
    ];
    for (x, y, w, h, deg, warns) in cases {
        let mut s = session();
        let id = add(
            &mut s,
            "element.add_code2d",
            json!({"x_mm": x, "y_mm": y, "width_mm": w, "height_mm": h, "rotation_deg": deg,
                "data": "LABELY"}),
        );
        let r = rules(&mut s);
        assert_eq!(
            r.contains(&("quiet_zone".to_owned(), Some(id))),
            warns,
            "{x} {y} {w}×{h} at {deg}°: {r:?}"
        );
    }
}

/// A page that cannot be rendered does not shift the round-trip of the pages after it.
#[test]
fn a_failed_page_does_not_shift_the_round_trip() {
    let mut s = session();
    let env = s.execute(
        "doc.set_label",
        json!({"width_mm": 200, "media": "continuous", "fit_length": true, "fit_max_mm": 2700}),
    );
    assert!(env.ok, "{:?}", env.error);
    // So far down that the raster of this page is over the pixel limit.
    add(
        &mut s,
        "element.add_rect",
        json!({"x_mm": 5, "y_mm": 2650, "width_mm": 10, "height_mm": 10}),
    );
    let qr = |id: u64, data: &str| {
        json!({"id": id, "type": "code2d", "symbology": "qr", "data": data,
            "x_mm": 10, "y_mm": 5, "width_mm": 20, "height_mm": 20})
    };
    let cover = json!({"id": 103, "type": "rect", "x_mm": 5, "y_mm": 2, "width_mm": 30,
        "height_mm": 26, "fill": true});
    add_pages(
        &mut s,
        &[json!([qr(101, "FIRST")]), json!([qr(102, "SECOND"), cover])],
    );
    let r = rules(&mut s);
    let of = |rule: &str| -> Vec<Option<u64>> {
        r.iter().filter(|i| i.0 == rule).map(|i| i.1).collect()
    };
    assert_eq!(of("render_failed"), [None], "{r:?}");
    assert_eq!(of("code_unreadable"), [Some(102)], "{r:?}");
}

/// A box wide enough for the bars but too low for them is not reported as too narrow.
#[test]
fn a_low_barcode_box_is_reported_as_a_height_problem() {
    for (symbology, data, text, height_mm, taken) in [
        ("code128", "12", "below", 3, "its text the"),
        ("itf14", "1234567890123", "none", 1, "its bearer bars the"),
        (
            "itf14",
            "1234567890123",
            "above",
            5,
            "its text and bearer bars the",
        ),
    ] {
        let mut s = session();
        let id = add(
            &mut s,
            "element.add_barcode",
            json!({"x_mm": 2, "y_mm": 5, "width_mm": 46, "height_mm": height_mm, "data": data,
                "symbology": symbology, "human_readable": text, "text_size_pt": 10}),
        );
        let env = s.execute("doc.check", json!({"dpi": 300}));
        let result = env.result.unwrap();
        let issues = result["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 1, "{symbology}: {issues:?}");
        assert_eq!(issues[0]["rule"], "encode_failed");
        assert_eq!(issues[0]["element_id"], id);
        let detail = issues[0]["detail"].as_str().unwrap();
        assert!(
            detail.starts_with("box too low") && detail.contains(taken),
            "{detail}"
        );
    }
}

#[test]
fn blank_image_is_low_contrast() {
    let mut s = session();
    let white = labely_render::bitmap_to_png(&labely_core::Bitmap1::new(32, 32)).unwrap();
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, white);
    let id = add(
        &mut s,
        "element.add_image",
        json!({"x_mm": 5, "y_mm": 5, "width_mm": 10, "height_mm": 10, "data_base64": data}),
    );
    let r = rules(&mut s);
    assert!(r.contains(&("low_contrast".to_owned(), Some(id))), "{r:?}");
}

/// The encoder appends the EAN/UPC check digit and drops the GS1-128 brackets, so the decoded
/// text differs from the data as written. Such codes still pass the round-trip.
#[test]
fn rewritten_codes_are_not_unreadable() {
    for (symbology, data) in [
        ("ean13", "590123412345"),
        ("ean13", "5901234123457"),
        ("ean8", "9638507"),
        ("ean8", "96385074"),
        ("upc_a", "03600029145"),
        ("upc_a", "036000291452"),
        ("upc_e", "0123456"),
        ("upc_e", "01234565"),
        ("upc_e", "0425261"),
        ("upc_e", "0123453"),
        ("upc_e", "0123454"),
        ("upc_e", "1123459"),
        ("gs1_128", "(01)09501101530003(17)250101"),
        ("gs1_128", "(10)ABC(21)XYZ"),
        ("gs1_128", "(01)09501101530003(10)LOT7"),
        ("itf14", "1234567890123"),
        ("itf14", "12345678901231"),
    ] {
        let mut s = session();
        let id = add(
            &mut s,
            "element.add_barcode",
            json!({"x_mm": 5, "y_mm": 5, "width_mm": 40, "height_mm": 15,
                "data": data, "symbology": symbology}),
        );
        let r = rules(&mut s);
        assert!(
            !r.iter()
                .any(|(rule, _)| rule == "code_unreadable" || rule == "encode_failed"),
            "{symbology} {data}: {r:?}"
        );
        // The same code under a black bar no longer decodes, and the check says so.
        add(
            &mut s,
            "element.add_rect",
            json!({"x_mm": 0, "y_mm": 0, "width_mm": 50, "height_mm": 30, "fill": true}),
        );
        let r = rules(&mut s);
        assert!(
            r.contains(&("code_unreadable".to_owned(), Some(id))),
            "{symbology} {data}: {r:?}"
        );
    }
}

/// Starters are examples: at the printer's 203 dpi they raise no warnings and every code
/// decodes. Notes (such as text shrunk to fit) are allowed.
#[test]
fn starters_print_cleanly() {
    let mut s = session();
    let mut bad = Vec::new();
    for t in labely_core::commands::template::STARTERS {
        let r = format!("starter:{}", t.id);
        let env = s.execute("template.new", json!({ "ref": r }));
        assert!(env.ok, "{r}: {:?}", env.error);
        let env = s.execute("doc.check", json!({"dpi": 203}));
        let check = env.result.unwrap();
        let loud: Vec<&Value> = check["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["severity"] != "info")
            .collect();
        if check["ok"] != true || !loud.is_empty() {
            bad.push(format!("{r}: {loud:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// GS1 DataMatrix and GS1 QR pass the round-trip; broken GS1 data is reported once, as
/// gs1_data naming the AI and the rule; MSI, which has no decoder, is not reported unreadable.
#[test]
fn gs1_codes_and_msi_in_doc_check() {
    let mut s = session();
    let mut ids = Vec::new();
    for (i, sym) in ["gs1_data_matrix", "gs1_qr"].iter().enumerate() {
        ids.push(add(
            &mut s,
            "element.add_code2d",
            json!({"x_mm": 2 + 24 * i, "y_mm": 2, "width_mm": 20, "height_mm": 20,
                "data": "(01)09501101530003(10)LOT7(17)250101", "symbology": sym}),
        ));
    }
    let msi = add(
        &mut s,
        "element.add_barcode",
        json!({"x_mm": 2, "y_mm": 23, "width_mm": 40, "height_mm": 6,
            "data": "1234567", "symbology": "msi"}),
    );
    let r = rules(&mut s);
    for id in ids.iter().copied().chain([msi]) {
        assert!(
            !r.iter().any(|(rule, e)| *e == Some(id)
                && matches!(
                    rule.as_str(),
                    "code_unreadable" | "encode_failed" | "gs1_data"
                )),
            "{id}: {r:?}"
        );
    }
    let env = s.execute(
        "element.set_props",
        json!({"id": ids[1], "props": {"data": "(01)09501101530004(17)251301"}}),
    );
    assert!(env.ok, "{:?}", env.error);
    let env = s.execute("doc.check", json!({"dpi": 300}));
    let result = env.result.unwrap();
    let issues: Vec<&Value> = result["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["element_id"].as_u64() == Some(ids[1]))
        .collect();
    let rules: Vec<&str> = issues.iter().map(|i| i["rule"].as_str().unwrap()).collect();
    assert_eq!(rules, ["gs1_data", "gs1_data"], "{issues:?}");
    assert_eq!(
        issues[0]["detail"], "AI (01) check digit should be 3, not 4",
        "{issues:?}"
    );
    assert!(issues[1]["detail"].as_str().unwrap().starts_with("AI (17)"));
    assert_eq!(result["ok"], false);
}
