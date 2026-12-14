//! `pdf.page` and `element.add_pdf_page` (ADR-0053), on the fake renderer: the geometry,
//! the limits and the errors. The real rasteriser is tested in `labely-render`.

use base64::Engine;
use labely_core::document::Crop;
use labely_core::{ErrorCode, Policy};
use labely_testkit::fake_pdf;
use serde_json::json;

use super::*;

const A4: (f64, f64) = (595.276, 841.89);
/// 100 × 150 mm.
const LABEL: (f64, f64) = (283.4646, 425.1969);

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn near(v: &Value, want: f64) -> bool {
    (v.as_f64().unwrap() - want).abs() < 0.01
}

#[test]
fn pdf_page_gives_the_count_the_size_and_a_bounded_preview() {
    let mut s = labely_testkit::test_session();
    let data = b64(&fake_pdf(&[A4, LABEL]));
    let r = ok(&mut s, "pdf.page", json!({"data_base64": data}));
    assert_eq!(r["pages"], 2);
    assert_eq!(r["page"], 1);
    assert!(near(&r["page_width_mm"], 210.0) && near(&r["page_height_mm"], 297.0));
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(724), Some(1024))
    );
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["png_base64"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));

    // Another page, a crop and a smaller preview.
    let r = ok(
        &mut s,
        "pdf.page",
        json!({"data_base64": data, "page": 2, "max_px": 300,
               "crop": {"left": 0.0, "top": 0.0, "right": 0.5, "bottom": 1.0}}),
    );
    assert_eq!(r["page"], 2);
    assert!(near(&r["page_width_mm"], 100.0) && near(&r["page_height_mm"], 150.0));
    assert!(near(&r["width_mm"], 50.0) && near(&r["height_mm"], 150.0));
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(100), Some(300))
    );

    // Facts only.
    let r = ok(
        &mut s,
        "pdf.page",
        json!({"data_base64": data, "max_px": 0}),
    );
    assert!(r.get("png_base64").is_none());
    assert_eq!(r["width_px"], 0);

    let e = err(
        &mut s,
        "pdf.page",
        json!({"data_base64": data, "max_px": 4096}),
    );
    assert_eq!(e.param.as_deref(), Some("max_px"));
}

#[test]
fn add_pdf_page_fits_the_crop_into_the_label_at_the_printer_dpi() {
    let mut kit = labely_testkit::test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 30, "printer_model": "test.fake"}),
    );
    let data = b64(&fake_pdf(&[A4]));
    // The top-left quarter of the page: 105 × 148.5 mm, shrunk to the 30 mm label height.
    let crop = json!({"left": 0.0, "top": 0.0, "right": 0.5, "bottom": 0.5});
    let r = ok(
        s,
        "element.add_pdf_page",
        json!({"data_base64": data, "crop": crop}),
    );
    let scale = 30.0 / 148.5;
    assert!(
        near(&r["height_mm"], 30.0) && near(&r["width_mm"], 105.0 * scale),
        "{r}"
    );
    assert!(
        near(&r["y_mm"], 0.0) && near(&r["x_mm"], (40.0 - 105.0 * scale) / 2.0),
        "{r}"
    );
    assert_eq!(r["dpi"], 203);
    assert_eq!(r["pages"], 1);
    // One pixel is one dot: 30 mm at 203 dpi.
    assert_eq!(r["height_px"], 240);
    assert_eq!(r["width_px"], 170);

    // The renderer was asked for the facts, then for exactly that crop and size.
    let asked = kit.renderer.pdf_requests();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].pixels, None);
    assert_eq!(asked[1].pixels, Some((170, 240)));
    assert_eq!(
        asked[1].crop,
        Some(Crop {
            left: 0.0,
            top: 0.0,
            right: 0.5,
            bottom: 0.5
        })
    );

    let els = elements(s);
    assert_eq!(els.len(), 1);
    let e = &els[0];
    assert_eq!(e["id"], r["id"]);
    assert_eq!(e["type"], "image");
    assert_eq!(e["dither"], "threshold");
    assert_eq!(e["fit"], "contain");
    assert!(e.get("crop").is_none(), "the crop is in the raster: {e}");
    let doc = serde_json::to_value(s.doc(None).unwrap()).unwrap();
    let asset = &doc["assets"][e["asset"].as_str().unwrap()];
    assert_eq!(asset["mime"], "image/png");

    // One undo step removes the element.
    ok(s, "history.undo", json!({}));
    assert!(elements(s).is_empty());
}

#[test]
fn add_pdf_page_frame_dpi_and_image_options() {
    let mut s = session_with_doc();
    let data = b64(&fake_pdf(&[A4, LABEL]));
    // A page smaller than the label keeps its true size, centred.
    let small = b64(&fake_pdf(&[(56.6929, 28.3465)]));
    let r = ok(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": small}),
    );
    assert!(
        near(&r["width_mm"], 20.0) && near(&r["height_mm"], 10.0),
        "{r}"
    );
    assert!(near(&r["x_mm"], 10.0) && near(&r["y_mm"], 10.0), "{r}");
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(160), Some(80))
    );

    // A width alone: the height follows the page; dpi and the image options are taken.
    let r = ok(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": data, "page": 2, "x_mm": 1, "y_mm": 2, "width_mm": 10,
               "dpi": 300, "dither": "atkinson", "threshold": 100, "invert": true,
               "rotation_deg": 90, "name": "parcel"}),
    );
    assert_eq!(r["page"], 2);
    assert!(near(&r["x_mm"], 1.0) && near(&r["y_mm"], 2.0));
    assert!(
        near(&r["width_mm"], 10.0) && near(&r["height_mm"], 15.0),
        "{r}"
    );
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(118), Some(177))
    );
    let e = elements(&s).pop().unwrap();
    assert_eq!(e["dither"], "atkinson");
    assert_eq!(e["threshold"], 100);
    assert_eq!(e["invert"], true);
    assert_eq!(e["name"], "parcel");
    assert!(near(&e["rotation_deg"], 90.0));

    // Both sides given and a different aspect: the raster is as large as the part shown.
    let r = ok(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": data, "page": 2, "width_mm": 30, "height_mm": 30}),
    );
    assert!(near(&r["width_mm"], 30.0) && near(&r["height_mm"], 30.0));
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(160), Some(240))
    );
    let r = ok(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": data, "page": 2, "width_mm": 30, "height_mm": 30, "fit": "cover"}),
    );
    assert_eq!(
        (r["width_px"].as_u64(), r["height_px"].as_u64()),
        (Some(240), Some(360))
    );
}

#[test]
fn pdf_errors_name_the_param_and_change_nothing() {
    let mut s = session_with_doc();
    let data = b64(&fake_pdf(&[A4, LABEL]));
    for id in ["pdf.page", "element.add_pdf_page"] {
        let e = err(&mut s, id, json!({}));
        assert_eq!(e.code, ErrorCode::BadParams, "{id}");
        let e = err(&mut s, id, json!({"data_base64": data, "path": "a.pdf"}));
        assert_eq!(e.code, ErrorCode::BadParams);
        let e = err(&mut s, id, json!({"data_base64": "!!"}));
        assert_eq!(e.param.as_deref(), Some("data_base64"));
        let e = err(&mut s, id, json!({"data_base64": ""}));
        assert_eq!(e.param.as_deref(), Some("data_base64"));

        let e = err(&mut s, id, json!({"data_base64": data, "page": 0}));
        assert_eq!(e.param.as_deref(), Some("page"));
        let e = err(&mut s, id, json!({"data_base64": data, "page": 3}));
        assert_eq!(e.param.as_deref(), Some("page"));
        assert!(e.hint.as_deref().unwrap().contains("1 … 2"), "{e:?}");

        let crop = json!({"left": 0.5, "top": 0.0, "right": 0.5, "bottom": 1.0});
        let e = err(&mut s, id, json!({"data_base64": data, "crop": crop}));
        assert_eq!(e.param.as_deref(), Some("crop"));

        let e = err(&mut s, id, json!({"data_base64": b64(b"GIF89a not a pdf")}));
        assert_eq!(e.code, ErrorCode::BadParams);
        assert_eq!(e.param.as_deref(), Some("data_base64"));

        let locked = b64(b"%PDF-1.7\n<< /Encrypt 9 0 R >>\n<< /MediaBox [0 0 10 10] >>");
        let e = err(&mut s, id, json!({"data_base64": locked}));
        assert!(e.message.contains("password"), "{e:?}");
        assert!(e.hint.is_some());
    }
    // More pixels than the importer draws.
    let e = err(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": data, "width_mm": 2000, "dpi": 600}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(e.hint.as_deref().unwrap().contains("dpi"), "{e:?}");
    let e = err(
        &mut s,
        "element.add_pdf_page",
        json!({"data_base64": data, "width_mm": -3}),
    );
    assert_eq!(e.param.as_deref(), Some("width_mm"));
    assert!(elements(&s).is_empty());
    let doc = serde_json::to_value(s.doc(None).unwrap()).unwrap();
    assert!(doc["assets"].as_object().is_none_or(|a| a.is_empty()));
}

#[test]
fn pdf_files_are_read_inside_the_file_roots_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let inside = root.join("parcel.pdf");
    std::fs::write(&inside, fake_pdf(&[LABEL])).unwrap();
    let other = tempfile::tempdir().unwrap();
    let outside = other.path().canonicalize().unwrap().join("parcel.pdf");
    std::fs::write(&outside, fake_pdf(&[LABEL])).unwrap();

    let mut s = session_with_doc();
    s.set_policy(Policy::restricted(vec![root.clone()]));
    for id in ["pdf.page", "element.add_pdf_page"] {
        let e = err(&mut s, id, json!({"path": outside}));
        assert_eq!(e.code, ErrorCode::Forbidden, "{id}");
        assert_eq!(e.param.as_deref(), Some("path"));
        let e = err(&mut s, id, json!({"path": root.join("missing.pdf")}));
        assert_eq!(e.code, ErrorCode::NotFound, "{id}");
        let r = ok(&mut s, id, json!({"path": inside}));
        assert_eq!(r["pages"], 1);
    }
    // Opening a PDF as a document points at the import.
    let e = err(&mut s, "doc.open", json!({"path": inside}));
    assert!(
        e.hint.as_deref().unwrap().contains("element.add_pdf_page"),
        "{e:?}"
    );
}

/// A renderer that cannot read PDF files, as `labely-render` without its `pdf` feature.
#[derive(Debug)]
struct NoPdfRenderer(labely_testkit::FakeRenderer);

impl labely_core::services::Renderer for NoPdfRenderer {
    fn render(
        &self,
        doc: &labely_core::Document,
        opts: &labely_core::services::RenderOptions,
    ) -> Result<labely_core::services::RenderOutput, labely_core::services::RenderError> {
        self.0.render(doc, opts)
    }
    fn decode_codes(&self, b: &labely_core::Bitmap1) -> Vec<labely_core::services::DecodedCode> {
        self.0.decode_codes(b)
    }
    fn to_png(
        &self,
        b: &labely_core::Bitmap1,
    ) -> Result<Vec<u8>, labely_core::services::RenderError> {
        self.0.to_png(b)
    }
}

#[test]
fn without_a_pdf_renderer_both_commands_answer_disabled() {
    let services = labely_core::services::Services {
        renderer: std::sync::Arc::new(NoPdfRenderer(labely_testkit::FakeRenderer::default())),
        devices: std::sync::Arc::new(labely_testkit::FakeDeviceHub::new()),
    };
    let mut s = labely_core::Session::new(services);
    ok(&mut s, "doc.new", json!({"width_mm": 40, "height_mm": 30}));
    let data = b64(&fake_pdf(&[A4]));
    for id in ["pdf.page", "element.add_pdf_page"] {
        let e = err(&mut s, id, json!({"data_base64": data}));
        assert_eq!(e.code, ErrorCode::Disabled, "{id}: {e:?}");
    }
    assert!(elements(&s).is_empty());
}
