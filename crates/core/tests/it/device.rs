use labely_core::ErrorCode;
use labely_core::command::Reason;
use labely_core::services::DeviceError;
use labely_testkit::{FAKE_ADDRESS, test_kit};
use serde_json::json;

use crate::{err, ok};

#[test]
fn scan_connect_status_print() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );

    let e = err(s, "print.submit", json!({}));
    assert_eq!(e.code, ErrorCode::DeviceUnavailable);
    assert_eq!(e.reason, None);
    assert!(
        !serde_json::to_value(&e)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("reason"),
        "an absent reason is left out of the envelope"
    );
    assert!(e.hint.unwrap().contains("device.scan"));

    let r = ok(s, "device.scan", json!({"timeout_ms": 10}));
    assert_eq!(r["devices"][0]["address"], FAKE_ADDRESS);
    let e = err(s, "device.connect", json!({"address": "ble:nope"}));
    assert_eq!(e.code, ErrorCode::DeviceUnavailable);
    assert_eq!(e.reason.map(Reason::as_str), Some("not_found"));
    let wire = serde_json::to_value(&e).unwrap();
    assert_eq!(wire["reason"], "not_found");
    let back: labely_core::CommandError = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(back, e);
    // A reason from a newer peer is read as none, not refused.
    let mut newer = wire;
    newer["reason"] = json!("from_the_future");
    let back: labely_core::CommandError = serde_json::from_value(newer).unwrap();
    assert_eq!(back.reason, None);
    let r = ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    assert_eq!(r["model"]["id"], "test.fake");
    assert_eq!(
        ok(s, "device.list", json!({}))["devices"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let models = ok(s, "device.models", json!({}));
    assert!(
        models["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == "test.fake" && m["dpi"].as_u64().unwrap() > 0)
    );
    let r = ok(s, "device.status", json!({}));
    assert_eq!(r["status"]["battery_percent"], 100);

    let journal = s.journal().len();
    let r = ok(s, "print.submit", json!({"copies": 2}));
    assert_eq!(r["pages_printed"], 2);
    assert_eq!(r["density"], 3, "model default");
    assert_eq!(r["dpi"], 203);
    assert_eq!(
        s.journal().len(),
        journal,
        "device commands are not journaled"
    );
    let e = err(s, "print.submit", json!({"density": 9}));
    assert_eq!(e.param.as_deref(), Some("density"));

    kit.devices.fail_next_print(DeviceError::Printer {
        message: "lid open".into(),
        hint: "close the lid".into(),
    });
    let e = err(&mut kit.session, "print.submit", json!({}));
    assert_eq!(e.code, ErrorCode::DeviceError);
    assert_eq!(e.hint.as_deref(), Some("close the lid"));

    let prints = kit.devices.prints();
    assert_eq!(prints.len(), 1);
    let job = &prints[0].1;
    assert_eq!(job.copies, 2);
    assert_eq!((job.pages[0].width(), job.pages[0].height()), (320, 160));
    assert!(job.pages[0].count_black() > 0);

    ok(&mut kit.session, "device.disconnect", json!({}));
}

#[test]
fn print_offset_mirror_and_rotate() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    let page = |s: &mut labely_core::Session, p| {
        ok(s, "print.submit", p);
        kit.devices.prints().last().unwrap().1.pages[0].clone()
    };
    let plain = page(s, json!({}));
    assert!(plain.count_black() > 0);
    // 203 dpi: 2 mm = 16 dots, −1 mm = −8 dots.
    let moved = page(s, json!({"offset_x_mm": 2, "offset_y_mm": -1}));
    assert_eq!(moved, plain.shifted(16, -8));
    assert_eq!(page(s, json!({"mirror": true})), plain.mirror_h());
    assert_eq!(page(s, json!({"rotate_180": true})), plain.rotate_180());
    assert_eq!(
        page(
            s,
            json!({"mirror": true, "rotate_180": true, "offset_x_mm": 2})
        ),
        plain.shifted(16, 0).mirror_h().rotate_180()
    );
    let e = err(s, "print.submit", json!({"offset_x_mm": 11}));
    assert_eq!(e.param.as_deref(), Some("offset_x_mm"));
    let e = err(s, "print.submit", json!({"offset_y_mm": -10.5}));
    assert_eq!(e.param.as_deref(), Some("offset_y_mm"));
}

#[test]
fn print_cut_needs_a_cutter_that_makes_it() {
    use labely_core::services::CutMode;
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    let e = err(s, "print.submit", json!({"cut": "full"}));
    assert_eq!(e.param.as_deref(), Some("cut"));
    assert!(kit.devices.prints().is_empty());

    // No cutter is needed to leave the label uncut, or to say nothing.
    ok(&mut kit.session, "print.submit", json!({"cut": "none"}));
    assert_eq!(
        kit.devices.prints().last().unwrap().1.cut,
        Some(CutMode::None)
    );
    ok(&mut kit.session, "print.submit", json!({}));
    assert_eq!(kit.devices.prints().last().unwrap().1.cut, None);

    kit.devices.set_cut(&[CutMode::Partial, CutMode::Full]);
    let r = ok(&mut kit.session, "device.list", json!({}));
    assert_eq!(r["devices"][0]["model"]["cut"], json!(["partial", "full"]));
    ok(&mut kit.session, "print.submit", json!({"cut": "full"}));
    assert_eq!(
        kit.devices.prints().last().unwrap().1.cut,
        Some(CutMode::Full)
    );
    let e = err(&mut kit.session, "print.submit", json!({"cut": "half"}));
    assert_eq!(e.param.as_deref(), Some("cut"));
}

#[test]
fn print_grayscale_needs_a_gray_model() {
    use labely_core::services::PagePlanes;
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    let e = err(s, "print.submit", json!({"grayscale": true}));
    assert_eq!(e.param.as_deref(), Some("grayscale"));
    assert!(kit.devices.prints().is_empty());

    kit.devices.set_gray(true);
    let r = ok(&mut kit.session, "device.list", json!({}));
    assert_eq!(r["devices"][0]["model"]["gray"], true);
    ok(
        &mut kit.session,
        "print.submit",
        json!({"grayscale": true, "copies": 2, "rotate_180": true}),
    );
    let job = kit.devices.prints().last().unwrap().1.clone();
    let PagePlanes::Gray(gray) = &job.planes else {
        panic!("expected gray planes, got {:?}", job.planes);
    };
    assert_eq!(gray.len(), job.pages.len());
    let (g, b) = (&gray[0], &job.pages[0]);
    assert_eq!((g.width(), g.height()), (b.width(), b.height()));
    // The fake renderer has no gray stage: the map follows the turned 1-bit page.
    for y in 0..b.height() {
        for x in 0..b.width() {
            assert_eq!(g.get(x, y) == 15, b.get(x, y), "dot ({x}, {y})");
        }
    }

    ok(&mut kit.session, "print.submit", json!({}));
    let job = kit.devices.prints().last().unwrap().1.clone();
    assert_eq!(job.planes, PagePlanes::None);
}

#[test]
fn print_red_elements_as_a_red_plane() {
    use labely_core::services::PagePlanes;
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    ok(s, "print.submit", json!({}));
    let job = kit.devices.prints().last().unwrap().1.clone();
    assert_eq!(job.planes, PagePlanes::None, "no red element, no red plane");

    let s = &mut kit.session;
    let red = ok(
        s,
        "element.add_rect",
        json!({"x_mm": 20, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    )["id"]
        .clone();
    let r = ok(
        s,
        "element.set_props",
        json!({"id": red, "props": {"color": "red"}}),
    );
    assert_eq!(r["element"]["color"], "red");
    let e = err(
        s,
        "element.set_props",
        json!({"id": red, "props": {"color": "blue"}}),
    );
    assert_eq!(e.param.as_deref(), Some("props.color"));
    ok(s, "print.submit", json!({"copies": 2, "mirror": true}));
    let job = kit.devices.prints().last().unwrap().1.clone();
    let PagePlanes::Red(planes) = &job.planes else {
        panic!("expected red planes, got {:?}", job.planes);
    };
    assert_eq!(planes.len(), job.pages.len());
    let (b, r) = (&job.pages[0], &planes[0]);
    assert_eq!((r.width(), r.height()), (b.width(), b.height()));
    let count = |m: &labely_core::Bitmap1| {
        (0..m.height())
            .flat_map(|y| (0..m.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| m.get(x, y))
            .count()
    };
    assert!(count(r) > 0 && count(b) > 0);
    for y in 0..b.height() {
        for x in 0..b.width() {
            assert!(
                !(b.get(x, y) && r.get(x, y)),
                "dot ({x}, {y}) is in both planes"
            );
        }
    }
    // Mirrored: the red rect (x 20–25 mm of 40) lands on the left half.
    let w = r.width();
    assert!((0..r.height()).any(|y| (0..w / 2).any(|x| r.get(x, y))));
    assert!(!(0..r.height()).any(|y| (w / 2..w).any(|x| r.get(x, y))));

    kit.devices.set_red(true);
    let r = ok(&mut kit.session, "device.list", json!({}));
    assert_eq!(r["devices"][0]["model"]["red"], true);

    // Grayscale wins: red goes into the gray map.
    kit.devices.set_gray(true);
    ok(&mut kit.session, "print.submit", json!({"grayscale": true}));
    let job = kit.devices.prints().last().unwrap().1.clone();
    assert!(matches!(job.planes, PagePlanes::Gray(_)));
}
