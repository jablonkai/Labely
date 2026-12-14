//! `export.pdf {sheet}`: labels multi-up on a sheet (ADR-0052).

use serde_json::json;
use sha2::{Digest, Sha256};

use labely_core::ErrorCode;

use crate::{add_text, err, ok, session_with_doc};

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn without_sheet_the_file_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    ok(&mut s, "data.set_serial", json!({"name": "n"}));
    add_text(&mut s, "No. {{n}}");
    let pdf = dir.path().join("a.pdf");
    ok(&mut s, "export.pdf", json!({ "path": pdf, "count": 3 }));
    let bytes = std::fs::read(&pdf).unwrap();
    assert_eq!(
        (bytes.len(), sha(&bytes).as_str()),
        (
            2957,
            "ec3469c7f4e5d7b23590ab3f2a4898923bb1f6470bc7841d6d1ea25cca64b3ea"
        )
    );
}

const PT_PER_MM: f64 = 72.0 / 25.4;

/// One label on a page: its left and top edge from the page's top left and its size, in mm.
#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// What the tests read back from a PDF: per page the MediaBox in points and the labels
/// drawn, and the image streams in file order.
struct Pdf {
    pages: Vec<((f64, f64), Vec<Rect>)>,
    images: Vec<Vec<u8>>,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// The stream of the object whose dictionary starts at `at`, by its `/Length`.
fn stream(pdf: &[u8], at: usize) -> &[u8] {
    let start = find(pdf, b"stream\n", at).unwrap() + 7;
    let dict = std::str::from_utf8(&pdf[at..start]).unwrap();
    let len: usize = dict
        .split("/Length ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    &pdf[start..start + len]
}

fn parse(path: &std::path::Path) -> Pdf {
    let pdf = std::fs::read(path).unwrap();
    let mut out = Pdf {
        pages: Vec::new(),
        images: Vec::new(),
    };
    let mut at = 0;
    while let Some(i) = find(&pdf, b"<< /Type /Page /Parent", at) {
        let end = find(&pdf, b"endobj", i).unwrap();
        let dict = std::str::from_utf8(&pdf[i..end]).unwrap();
        let media: Vec<f64> = dict
            .split("/MediaBox [")
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap()
            .split(' ')
            .map(|n| n.parse().unwrap())
            .collect();
        assert_eq!((media[0], media[1]), (0.0, 0.0));
        let (pw, ph) = (media[2], media[3]);
        // The content stream is the next object.
        let content =
            std::str::from_utf8(stream(&pdf, find(&pdf, b"<< /Length ", end).unwrap())).unwrap();
        let mut rects = Vec::new();
        for (n, line) in content.lines().enumerate() {
            let t: Vec<&str> = line.split(' ').collect();
            assert_eq!((t[0], t[2], t[3], t[7]), ("q", "0", "0", "cm"), "{line}");
            assert_eq!(t[8], format!("/Im{n}"));
            assert!(dict.contains(&format!("/Im{n} ")), "{dict}");
            let v = |i: usize| t[i].parse::<f64>().unwrap();
            let (w, h, x, y) = (v(1), v(4), v(5), v(6));
            rects.push(Rect {
                x: x / PT_PER_MM,
                y: (ph - y - h) / PT_PER_MM,
                w: w / PT_PER_MM,
                h: h / PT_PER_MM,
            });
        }
        out.pages.push(((pw, ph), rects));
        at = end;
    }
    let mut at = 0;
    while let Some(i) = find(&pdf, b"<< /Type /XObject /Subtype /Image", at) {
        let s = stream(&pdf, i);
        at = i + s.len();
        out.images
            .push(pdf[i..at + 64.min(pdf.len() - at)].to_vec());
    }
    let count = String::from_utf8_lossy(&pdf)
        .split("/Count ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert_eq!(count, out.pages.len());
    out
}

/// The cells as (x, y) in tenths of a mm; every cell must be 40 × 30 mm.
fn cells(page: &((f64, f64), Vec<Rect>)) -> Vec<(i64, i64)> {
    page.1
        .iter()
        .map(|r| {
            assert!(
                (r.w - 40.0).abs() < 0.001 && (r.h - 30.0).abs() < 0.001,
                "{r:?}"
            );
            ((r.x * 10.0).round() as i64, (r.y * 10.0).round() as i64)
        })
        .collect()
}

fn grid() -> serde_json::Value {
    json!({"rows": 2, "columns": 3, "margin_left_mm": 5, "margin_top_mm": 10, "gap_x_mm": 2, "gap_y_mm": 1})
}

#[test]
fn labels_fill_the_sheet_row_by_row_and_go_on_to_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    add_text(&mut s, "Tag");
    let pdf = dir.path().join("sheet.pdf");
    let r = ok(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "count": 8, "sheet": grid()}),
    );
    assert_eq!(
        (r["pages"].as_u64(), r["labels"].as_u64()),
        (Some(2), Some(8))
    );
    assert_eq!(r["sheet"]["page_width_mm"], 210.0);
    assert_eq!(r["sheet"]["cell_height_mm"], 30.0);
    assert_eq!(r["bytes"], std::fs::read(&pdf).unwrap().len());

    let p = parse(&pdf);
    assert_eq!(p.pages.len(), 2);
    // A4 in points, on every sheet.
    for (media, _) in &p.pages {
        assert_eq!(*media, (595.276, 841.89));
    }
    // First cell at the margins, the second 40 + 2 mm to the right, the fourth wraps to the
    // second row 30 + 1 mm down; the seventh label opens the second sheet at its first cell.
    assert_eq!(
        cells(&p.pages[0]),
        [
            (50, 100),
            (470, 100),
            (890, 100),
            (50, 410),
            (470, 410),
            (890, 410)
        ]
    );
    assert_eq!(cells(&p.pages[1]), [(50, 100), (470, 100)]);
    assert_eq!(p.images.len(), 8);
}

#[test]
fn start_skips_cells_of_the_first_sheet_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    add_text(&mut s, "Tag");
    let pdf = dir.path().join("sheet.pdf");
    let mut sheet = grid();
    sheet["start"] = json!(3);
    let r = ok(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "count": 6, "sheet": sheet}),
    );
    assert_eq!(
        (r["pages"].as_u64(), r["sheet"]["start"].as_u64()),
        (Some(2), Some(3))
    );
    let p = parse(&pdf);
    assert_eq!(
        cells(&p.pages[0]),
        [(890, 100), (50, 410), (470, 410), (890, 410)]
    );
    assert_eq!(cells(&p.pages[1]), [(50, 100), (470, 100)]);
}

#[test]
fn page_sizes_and_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    add_text(&mut s, "Tag");
    let pdf = dir.path().join("sheet.pdf");
    // Nothing given: A4, as many 40 × 30 mm cells as fit, centred.
    let r = ok(&mut s, "export.pdf", json!({"path": pdf, "sheet": {}}));
    assert_eq!(
        (r["sheet"]["columns"].as_u64(), r["sheet"]["rows"].as_u64()),
        (Some(5), Some(9))
    );
    assert_eq!(
        (
            r["sheet"]["margin_left_mm"].as_f64(),
            r["sheet"]["margin_top_mm"].as_f64()
        ),
        (Some(5.0), Some(13.5))
    );
    assert_eq!(cells(&parse(&pdf).pages[0]), [(50, 135)]);

    let r = ok(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "sheet": {"page": "letter", "columns": 2, "margin_left_mm": 10}}),
    );
    assert_eq!(r["sheet"]["page_height_mm"], 279.4);
    assert_eq!(parse(&pdf).pages[0].0, (612.0, 792.0));

    let custom =
        json!({"page": "custom", "page_width_mm": 100, "page_height_mm": 62, "gap_y_mm": 2});
    let r = ok(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "count": 5, "sheet": custom}),
    );
    assert_eq!(
        (
            r["sheet"]["columns"].as_u64(),
            r["sheet"]["rows"].as_u64(),
            r["pages"].as_u64()
        ),
        (Some(2), Some(2), Some(2))
    );
    let p = parse(&pdf);
    assert_eq!(p.pages[0].0, (283.465, 175.748));
    assert_eq!(
        cells(&p.pages[0]),
        [(100, 0), (500, 0), (100, 320), (500, 320)]
    );
    assert_eq!(cells(&p.pages[1]), [(100, 0)]);
}

#[test]
fn a_sheet_that_cannot_hold_the_grid_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    let pdf = dir.path().join("sheet.pdf");
    let mut refused = |sheet: serde_json::Value, param: &str| {
        let e = err(&mut s, "export.pdf", json!({"path": pdf, "sheet": sheet}));
        assert_eq!(e.code, ErrorCode::BadParams, "{sheet}");
        assert_eq!(e.param.as_deref(), Some(param), "{sheet}: {}", e.message);
        e.message
    };
    // 6 × 40 mm is wider than A4: refused, not clipped.
    let m = refused(json!({"columns": 6}), "sheet.columns");
    assert_eq!(
        m,
        "6 columns of 40 mm with 0 mm gaps and a 0 mm left margin need 240 mm; the page is 210 mm wide"
    );
    refused(json!({"columns": 5, "gap_x_mm": 3}), "sheet.columns");
    refused(
        json!({"columns": 5, "margin_left_mm": 10.5}),
        "sheet.columns",
    );
    refused(json!({"rows": 9, "margin_top_mm": 28}), "sheet.rows");
    refused(json!({"rows": 0}), "sheet.rows");
    refused(json!({"columns": 101}), "sheet.columns");
    refused(json!({"margin_top_mm": -1}), "sheet.margin_top_mm");
    refused(json!({"gap_y_mm": -0.5}), "sheet.gap_y_mm");
    refused(json!({"rows": 2, "columns": 3, "start": 7}), "sheet.start");
    refused(json!({"start": 0}), "sheet.start");
    refused(json!({"page": "custom"}), "sheet.page_width_mm");
    refused(
        json!({"page": "custom", "page_width_mm": 5, "page_height_mm": 100}),
        "sheet.page_width_mm",
    );
    refused(
        json!({"page": "a4", "page_height_mm": 100}),
        "sheet.page_height_mm",
    );
    // The label is larger than the page.
    refused(
        json!({"page": "custom", "page_width_mm": 30, "page_height_mm": 100}),
        "sheet.columns",
    );
    // An unknown page or field is a schema error.
    let e = err(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "sheet": {"page": "a5"}}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(
        &mut s,
        "export.pdf",
        json!({"path": pdf, "sheet": {"cols": 3}}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(!pdf.exists());
}

/// Records, job variables and serials reach a sheet as they reach the one-per-page file: the
/// rasters are the same, in the same order.
#[test]
fn a_merge_puts_the_same_rasters_on_the_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session_with_doc();
    ok(
        &mut s,
        "data.attach_csv",
        json!({"text": "name;note\nAda;fragile\nBob;\nCy;x\n"}),
    );
    add_text(&mut s, "{{name}}");
    let note = ok(
        &mut s,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 15, "width_mm": 20, "height_mm": 8, "text": "{{note}}"}),
    )["id"]
        .as_u64()
        .unwrap();
    ok(
        &mut s,
        "element.set_props",
        json!({"id": note, "props": {"hide_when_empty": true}}),
    );
    ok(&mut s, "variable.set", json!({"name": "lot", "value": "A"}));
    let (plain, sheet) = (dir.path().join("plain.pdf"), dir.path().join("sheet.pdf"));
    let job = json!({"records": "1-2", "variables": {"lot": "B"}});
    let mut p = job.clone();
    p["path"] = json!(plain);
    ok(&mut s, "export.pdf", p);
    let mut p = job;
    p["path"] = json!(sheet);
    p["sheet"] = grid();
    let r = ok(&mut s, "export.pdf", p);
    assert_eq!(
        (r["pages"].as_u64(), r["labels"].as_u64()),
        (Some(1), Some(2))
    );
    let (plain, sheet) = (parse(&plain), parse(&sheet));
    assert_eq!(plain.pages.len(), 2);
    assert_eq!(cells(&sheet.pages[0]), [(50, 100), (470, 100)]);
    assert_eq!(sheet.images, plain.images);
    // The second record hides its empty note, so the two labels differ.
    assert_ne!(sheet.images[0], sheet.images[1]);

    // `count` and `records` keep their rules.
    let e = err(
        &mut s,
        "export.pdf",
        json!({"path": dir.path().join("x.pdf"), "count": 2, "sheet": grid()}),
    );
    assert_eq!(e.param.as_deref(), Some("count"));
}

/// A label fitted to its content (ADR-0050) has its design length on a sheet: the cells have
/// one size.
#[test]
fn fit_length_is_the_design_length_on_a_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = labely_testkit::test_session();
    ok(
        &mut s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 30, "media": "continuous", "printer_model": "test.fake"}),
    );
    add_text(&mut s, "Head");
    ok(&mut s, "doc.set_label", json!({"fit_length": true}));
    let pdf = dir.path().join("sheet.pdf");
    let env = s.execute(
        "export.pdf",
        json!({"path": pdf, "count": 2, "sheet": grid()}),
    );
    assert!(env.ok, "{:?}", env.error);
    assert!(
        env.warnings.iter().any(|w| w.contains("fit_length")),
        "{:?}",
        env.warnings
    );
    let p = parse(&pdf);
    assert_eq!(cells(&p.pages[0]), [(50, 100), (470, 100)]);
    let dict = String::from_utf8_lossy(&p.images[0]).into_owned();
    assert!(dict.contains("/Width 320 /Height 240 "), "{dict}");
    // Without the sheet the page is as long as the content.
    let env = s.execute("export.pdf", json!({"path": pdf}));
    assert!(env.warnings.is_empty());
    assert!(parse(&pdf).pages[0].0.1 < 30.0 * PT_PER_MM - 1.0);
}
