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
