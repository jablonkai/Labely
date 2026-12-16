use labely_core::ErrorCode;
use labely_testkit::{FAKE_ADDRESS, test_kit};
use serde_json::json;

use crate::{add_text, err, ok, session_with_doc};

const CSV: &str = "name;sku;qty\nAda;A-1;2\nBob;B-2;0\nCy;;1\n";

#[test]
fn attach_csv_get_detach() {
    let mut s = session_with_doc();
    let r = ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    assert_eq!(r["columns"], json!(["name", "sku", "qty"]));
    assert_eq!(r["row_count"], 3);
    assert_eq!(r["preview"][0], json!(["Ada", "A-1", "2"]));

    let g = ok(&mut s, "data.get", json!({"from": 2, "limit": 1}));
    assert_eq!(g["attached"], true);
    assert_eq!(g["rows"], json!([["Bob", "B-2", "0"]]));

    // Replacing warns; undo restores the previous source.
    let e = s.execute(
        "data.attach_csv",
        json!({"text": "a,b\n1,2\n", "header": true}),
    );
    assert!(e.warnings.iter().any(|w| w.contains("replaced")));
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(s.doc(None).unwrap().data.as_ref().unwrap().columns.len(), 3);

    assert_eq!(ok(&mut s, "data.detach", json!({}))["removed"], true);
    assert_eq!(ok(&mut s, "data.get", json!({}))["attached"], false);

    let e = err(&mut s, "data.attach_csv", json!({}));
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(
        &mut s,
        "data.attach_csv",
        json!({"text": "a", "delimiter": "ab"}),
    );
    assert_eq!(e.param.as_deref(), Some("delimiter"));
}

#[test]
fn attach_csv_from_file_respects_roots() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.csv");
    std::fs::write(&path, "x,y\n1,2\n").unwrap();
    let mut s = session_with_doc();
    let r = ok(
        &mut s,
        "data.attach_csv",
        json!({"path": path.to_str().unwrap()}),
    );
    assert_eq!(r["origin"], "d.csv");
    let e = err(
        &mut s,
        "data.attach_csv",
        json!({"path": dir.path().join("nope.csv").to_str().unwrap()}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    let e = err(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path.to_str().unwrap()}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
}

#[test]
fn bind_and_preview_record() {
    let mut s = session_with_doc();
    let t = add_text(&mut s, "x");
    let e = err(&mut s, "data.bind", json!({"id": t, "column": "name"}));
    assert_eq!(e.code, ErrorCode::NotFound);
    ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    let r = ok(&mut s, "data.bind", json!({"id": t, "column": "name"}));
    assert_eq!(r["property"], "text");
    assert_eq!(r["value"], "{{name}}");
    let q = ok(
        &mut s,
        "element.add_code2d",
        json!({"x_mm": 1, "y_mm": 10, "width_mm": 15, "height_mm": 15, "data": "x"}),
    )["id"]
        .as_u64()
        .unwrap();
    assert_eq!(
        ok(&mut s, "data.bind", json!({"id": q, "column": "sku"}))["property"],
        "data"
    );
    let r = ok(
        &mut s,
        "element.add_rect",
        json!({"x_mm": 0, "y_mm": 0, "width_mm": 2, "height_mm": 2}),
    )["id"]
        .as_u64()
        .unwrap();
    let e = err(&mut s, "data.bind", json!({"id": r, "column": "name"}));
    assert_eq!(e.param.as_deref(), Some("id"));

    ok(
        &mut s,
        "data.set_serial",
        json!({"start": 100, "digits": 5}),
    );
    let p = ok(&mut s, "data.preview_record", json!({"record": 2}));
    assert_eq!(p["values"]["name"], "Bob");
    assert_eq!(p["values"]["serial"], "00101");
    let e = err(&mut s, "data.preview_record", json!({"record": 4}));
    assert_eq!(e.param.as_deref(), Some("record"));

    // render.preview fills the record.
    let mut kit = test_kit();
    let s2 = &mut kit.session;
    ok(s2, "doc.new", json!({"width_mm": 40, "height_mm": 30}));
    ok(s2, "data.attach_csv", json!({"text": CSV}));
    ok(s2, "render.preview", json!({"record": 3}));
    assert_eq!(kit.renderer.rendered_values().last().unwrap()["name"], "Cy");
    let e = err(s2, "render.preview", json!({"record": 9}));
    assert_eq!(e.param.as_deref(), Some("record"));
}

#[test]
fn find_record_by_value() {
    let mut s = session_with_doc();
    let e = err(&mut s, "data.find_record", json!({"value": "B-2"}));
    assert_eq!(e.code, ErrorCode::BadParams);
    ok(
        &mut s,
        "data.attach_csv",
        json!({"text": "name;sku;qty\nAda;A-1;2\nBob;B-2;0\nCy; B-2 ;1\nDi;D-4;B-2\n"}),
    );
    // Any column: Bob, Cy (trimmed) and Di (in qty) match; Bob is first.
    let r = ok(&mut s, "data.find_record", json!({"value": " B-2\n"}));
    assert_eq!(r["record"], 2);
    assert_eq!(r["column"], "sku");
    assert_eq!(r["match_count"], 3);
    assert_eq!(r["matches"], json!([2, 3, 4]));
    let r = ok(
        &mut s,
        "data.find_record",
        json!({"value": "B-2", "column": "qty"}),
    );
    assert_eq!(r["record"], 4);
    assert_eq!(r["matches"], json!([4]));
    // Exact, case-sensitive.
    let e = err(&mut s, "data.find_record", json!({"value": "b-2"}));
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(e.param.as_deref(), Some("value"));
    let e = err(
        &mut s,
        "data.find_record",
        json!({"value": "B-2", "column": "nope"}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(e.param.as_deref(), Some("column"));
    let e = err(&mut s, "data.find_record", json!({"value": "  "}));
    assert_eq!(e.param.as_deref(), Some("value"));
}

#[test]
fn serial_set_update_remove() {
    let mut s = session_with_doc();
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "no", "start": 9, "step": 2, "digits": 3, "prefix": "#"}),
    );
    assert_eq!(r["sample"], json!(["#009", "#011", "#013"]));
    // Partial update keeps the other fields.
    let r = ok(&mut s, "data.set_serial", json!({"name": "no", "step": 1}));
    assert_eq!(r["sample"], json!(["#009", "#010", "#011"]));
    let e = err(&mut s, "data.set_serial", json!({"name": "{x}"}));
    assert_eq!(e.param.as_deref(), Some("name"));
    let e = err(&mut s, "data.remove_serial", json!({"name": "nope"}));
    assert_eq!(e.code, ErrorCode::NotFound);
    ok(&mut s, "data.remove_serial", json!({"name": "no"}));
    assert!(s.doc(None).unwrap().serials.is_empty());
}

#[test]
fn serial_kinds_and_restart() {
    let mut s = session_with_doc();
    // Hex, zero-padded; the start may be written in hex.
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "h", "kind": "hex_upper", "start": "fe", "digits": 4}),
    );
    assert_eq!(r["sample"], json!(["00FE", "00FF", "0100"]));
    assert_eq!(r["serial"]["kind"], "hex_upper");
    assert_eq!(r["serial"]["start"], 254);
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "h", "kind": "hex_lower"}),
    );
    assert_eq!(r["sample"], json!(["00fe", "00ff", "0100"]));
    // Letters: a number or letters as the start; the padding of `h` is not kept.
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "h", "kind": "alpha_upper", "start": "Y"}),
    );
    assert_eq!(r["sample"], json!(["Y", "Z", "AA"]));
    assert_eq!(r["serial"]["digits"], 0);
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "l", "kind": "alpha_lower", "start": 702, "restart": "record"}),
    );
    assert_eq!(r["sample"], json!(["zz", "aaa", "aab"]));
    assert_eq!(r["serial"]["restart"], "record");
    // Back to the defaults: they are not written.
    let r = ok(
        &mut s,
        "data.set_serial",
        json!({"name": "l", "kind": "decimal", "restart": "job", "start": 1}),
    );
    assert!(r["serial"].get("kind").is_none() && r["serial"].get("restart").is_none());

    for (params, param) in [
        (json!({"kind": "alpha_upper", "digits": 2}), "digits"),
        (json!({"kind": "alpha_upper", "start": 0}), "start"),
        (json!({"kind": "alpha_upper", "start": "A1"}), "start"),
        (json!({"kind": "hex_upper", "start": "G"}), "start"),
        (json!({"start": "12x"}), "start"),
        (
            json!({"kind": "alpha_upper", "start": "ZZZZZZZZZZZZZZZ"}),
            "start",
        ),
    ] {
        let e = err(&mut s, "data.set_serial", params.clone());
        assert_eq!(e.code, ErrorCode::BadParams, "{params}");
        assert_eq!(e.param.as_deref(), Some(param), "{params}");
    }
    let e = err(&mut s, "data.set_serial", json!({"kind": "roman"}));
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(&mut s, "data.set_serial", json!({"restart": "page"}));
    assert_eq!(e.code, ErrorCode::BadParams);
}

#[test]
fn preview_record_shows_the_first_copy_of_a_per_record_serial() {
    let mut s = session_with_doc();
    ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    ok(&mut s, "data.set_serial", json!({"name": "job"}));
    ok(
        &mut s,
        "data.set_serial",
        json!({"name": "rec", "restart": "record", "start": 10}),
    );
    let r = ok(&mut s, "data.preview_record", json!({"record": 3}));
    assert_eq!(
        (&r["values"]["job"], &r["values"]["rec"]),
        (&json!("3"), &json!("10"))
    );
}

#[test]
fn check_reports_data_bindings() {
    let mut s = session_with_doc();
    let t = add_text(&mut s, "{{sku}} {{nope}} {{serial}}");
    ok(&mut s, "data.attach_csv", json!({"text": CSV}));
    ok(&mut s, "data.set_serial", json!({}));
    let issues = ok(&mut s, "doc.check", json!({}))["issues"].clone();
    let rules: Vec<_> = issues
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["element_id"] == t)
        .map(|i| (i["rule"].as_str().unwrap(), i["message"].as_str().unwrap()))
        .collect();
    assert!(
        rules
            .iter()
            .any(|(r, m)| *r == "binding_empty" && m.contains("1 of 3") && m.contains("record 3")),
        "{rules:?}"
    );
    assert!(
        rules
            .iter()
            .any(|(r, m)| *r == "binding_missing" && m.contains("nope"))
    );
    assert!(
        !rules
            .iter()
            .any(|(r, m)| r.starts_with("binding") && m.contains("{{serial}}"))
    );
}

#[test]
fn print_records_copies_and_serials() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    add_text(s, "{{name}} {{serial}}");
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));

    // Without data: count labels, serial advances.
    ok(s, "data.set_serial", json!({"start": 1}));
    kit.renderer.clear_values();
    let r = ok(s, "print.submit", json!({"count": 3, "copies": 2}));
    assert_eq!(r["labels"], 3);
    let serials: Vec<_> = kit
        .renderer
        .rendered_values()
        .iter()
        .map(|v| v["serial"].clone())
        .collect();
    assert_eq!(serials, ["1", "2", "3"]);
    let (_, job) = kit.devices.prints().last().unwrap().clone();
    assert_eq!((job.pages.len(), job.copies), (3, 2));
    let e = err(s, "print.submit", json!({"records": "1"}));
    assert!(e.message.contains("data source"));

    // With data: a range, in order; serial is the position in the job.
    ok(s, "data.attach_csv", json!({"text": CSV}));
    kit.renderer.clear_values();
    let r = ok(s, "print.submit", json!({"records": "3,1"}));
    assert_eq!(r["labels"], 2);
    let v = kit.renderer.rendered_values();
    assert_eq!(
        (v[0]["name"].as_str(), v[0]["serial"].as_str()),
        ("Cy", "1")
    );
    assert_eq!(
        (v[1]["name"].as_str(), v[1]["serial"].as_str()),
        ("Ada", "2")
    );
    let e = err(s, "print.submit", json!({"count": 2}));
    assert_eq!(e.param.as_deref(), Some("count"));
    let e = err(s, "print.submit", json!({"records": "1-9"}));
    assert_eq!(e.param.as_deref(), Some("records"));

    // Copies from a column: Bob (0) is skipped, pages are expanded.
    let r = ok(s, "print.submit", json!({"copies_column": "qty"}));
    assert_eq!(r["labels"], 2);
    let (_, job) = kit.devices.prints().last().unwrap().clone();
    assert_eq!((job.pages.len(), job.copies), (3, 1));
    let e = err(s, "print.submit", json!({"copies_column": "name"}));
    assert_eq!(e.param.as_deref(), Some("copies_column"));
}

#[test]
fn attach_xlsx_sheets_and_cells() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/items.xlsx");
    let mut s = labely_testkit::test_session();
    ok(&mut s, "doc.new", json!({"width_mm": 40, "height_mm": 30}));
    let r = ok(&mut s, "data.attach_xlsx", json!({"path": path}));
    assert_eq!(r["sheet"], "Items");
    assert_eq!(r["sheets"], json!(["Items", "Other"]));
    assert_eq!(r["columns"], json!(["name", "price", "best before"]));
    assert_eq!(r["preview"][0], json!(["Apple", "3", "2025-01-01"]));
    assert_eq!(r["preview"][1], json!(["Pear", "2.5", "2025-02-01"]));
    let r = ok(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path, "sheet": "Other", "header": false}),
    );
    assert_eq!(r["columns"], json!(["A"]));
    assert_eq!(r["row_count"], 2);
    let e = err(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path, "sheet": "Nope"}),
    );
    assert_eq!(
        e.accepted,
        Some(vec!["Items".to_owned(), "Other".to_owned()])
    );
}

/// Records in a data source at the cap (`MAX_ROWS`).
const CAP: usize = 10_000;

/// CSV with a header, 3,000 spacer rows, then `records` records with a blank row after every
/// fourth one. Spacers alternate between empty cells and whitespace cells.
fn spaced_csv(records: usize) -> String {
    let mut csv = String::from("name,sku\n");
    for i in 0..3_000 {
        csv.push_str(if i % 2 == 0 { ",\n" } else { " ,\t\n" });
    }
    for i in 1..=records {
        csv.push_str(&format!("Item {i},S{i}\n"));
        if i % 4 == 0 {
            csv.push_str(",\n");
        }
    }
    csv
}

#[test]
fn csv_row_cap_counts_only_non_blank_records() {
    let mut s = session_with_doc();

    // Exactly at the cap: far more than `CAP` raw rows, and every record is kept.
    let r = ok(&mut s, "data.attach_csv", json!({"text": spaced_csv(CAP)}));
    assert_eq!(r["row_count"], CAP);
    assert_eq!(r["preview"][0], json!(["Item 1", "S1"]));
    let g = ok(&mut s, "data.get", json!({"from": CAP, "limit": 1}));
    assert_eq!(
        g["rows"],
        json!([[format!("Item {CAP}"), format!("S{CAP}")]])
    );

    // One over: an error, not a silently shortened source. The old source stays.
    let e = err(
        &mut s,
        "data.attach_csv",
        json!({"text": spaced_csv(CAP + 1)}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(e.message.contains("at most 10000"), "{}", e.message);
    assert_eq!(ok(&mut s, "data.get", json!({}))["row_count"], CAP);

    // Well over, as in the report: 3,000 spacer rows and 12,000 records.
    let e = err(
        &mut s,
        "data.attach_csv",
        json!({"text": spaced_csv(12_000)}),
    );
    assert!(e.message.contains("at most 10000"), "{}", e.message);

    // Without a header row every non-blank row is a record.
    let body = |records| spaced_csv(records).replacen("name,sku\n", "", 1);
    let r = ok(
        &mut s,
        "data.attach_csv",
        json!({"text": body(CAP), "header": false}),
    );
    assert_eq!(r["row_count"], CAP);
    let e = err(
        &mut s,
        "data.attach_csv",
        json!({"text": body(CAP + 1), "header": false}),
    );
    assert!(e.message.contains("at most 10000"), "{}", e.message);

    // From a file, the same.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spaced.csv");
    let path = path.to_str().unwrap();
    let mut s = session_with_doc();
    std::fs::write(path, spaced_csv(CAP)).unwrap();
    let r = ok(&mut s, "data.attach_csv", json!({"path": path}));
    assert_eq!(r["row_count"], CAP);
    std::fs::write(path, spaced_csv(CAP + 1)).unwrap();
    let e = err(&mut s, "data.attach_csv", json!({"path": path}));
    assert!(e.message.contains("at most 10000"), "{}", e.message);
}

/// A minimal .xlsx with one sheet per `sheets` entry (name, `<sheetData>` content).
fn xlsx(sheets: &[(&str, String)]) -> Vec<u8> {
    zip_archive(&xlsx_parts(sheets), |len| len)
}

fn xlsx_parts(sheets: &[(&str, String)]) -> Vec<(String, String)> {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let (mut overrides, mut entries, mut rels) = (String::new(), String::new(), String::new());
    let mut parts: Vec<(String, String)> = Vec::new();
    for (i, (name, data)) in sheets.iter().enumerate() {
        let n = i + 1;
        overrides.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{TYPE}.worksheet+xml"/>"#
        ));
        entries.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#
        ));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{n}" Type="{REL}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        ));
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{data}</sheetData></worksheet>"#),
        ));
    }
    parts.push((
        "[Content_Types].xml".to_owned(),
        format!(
            r#"<Types xmlns="{PKG}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{TYPE}.sheet.main+xml"/>{overrides}</Types>"#
        ),
    ));
    parts.push((
        "_rels/.rels".to_owned(),
        format!(
            r#"<Relationships xmlns="{PKG}/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    ));
    parts.push((
        "xl/workbook.xml".to_owned(),
        format!(
            r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>{entries}</sheets></workbook>"#
        ),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        format!(r#"<Relationships xmlns="{PKG}/relationships">{rels}</Relationships>"#),
    ));

    parts
}

/// A ZIP archive of deflated parts. `declared` maps the real size of a part to the one that
/// the headers state.
fn zip_archive(parts: &[(String, String)], declared: fn(usize) -> usize) -> Vec<u8> {
    let crc32 = |bytes: &[u8]| {
        let mut crc = u32::MAX;
        for b in bytes {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        !crc
    };
    let (mut zip, mut central) = (Vec::new(), Vec::new());
    for (name, body) in parts {
        let offset = zip.len() as u32;
        let packed = miniz_oxide::deflate::compress_to_vec(body.as_bytes(), 6);
        // Version 2.0, no flags, deflated, no timestamp; then CRC, both sizes and name length.
        let mut head = vec![20, 0, 0, 0, 8, 0, 0, 0, 0, 0];
        head.extend(crc32(body.as_bytes()).to_le_bytes());
        head.extend((packed.len() as u32).to_le_bytes());
        head.extend((declared(body.len()) as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        zip.extend(*b"PK\x03\x04");
        zip.extend(&head);
        zip.extend(name.as_bytes());
        zip.extend(packed);
        central.extend(*b"PK\x01\x02\x14\x00");
        central.extend(&head);
        central.extend([0; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let central_offset = zip.len() as u32;
    zip.extend(&central);
    zip.extend(*b"PK\x05\x06\x00\x00\x00\x00");
    zip.extend((parts.len() as u16).to_le_bytes());
    zip.extend((parts.len() as u16).to_le_bytes());
    zip.extend((central.len() as u32).to_le_bytes());
    zip.extend(central_offset.to_le_bytes());
    zip.extend([0, 0]);
    zip
}

/// Sheet rows: an optional header in row 1, 3,000 absent rows, then `records` records. After
/// every fourth record a row is blank: absent, or (every 1,000th) holding whitespace cells.
fn spaced_sheet(records: usize, header: bool) -> String {
    let text = |cell: &str, t: &str| {
        format!(r#"<c r="{cell}" t="inlineStr"><is><t xml:space="preserve">{t}</t></is></c>"#)
    };
    let mut rows = String::new();
    if header {
        rows.push_str(&format!(
            r#"<row r="1">{}{}</row>"#,
            text("A1", "name"),
            text("B1", "sku")
        ));
    }
    let mut r = 3_002;
    for i in 1..=records {
        rows.push_str(&format!(
            r#"<row r="{r}">{}<c r="B{r}"><v>{i}</v></c></row>"#,
            text(&format!("A{r}"), &format!("Item {i}"))
        ));
        r += 1;
        if i % 4 == 0 {
            if i % 1_000 == 0 {
                rows.push_str(&format!(
                    r#"<row r="{r}">{}{}</row>"#,
                    text(&format!("A{r}"), " "),
                    text(&format!("B{r}"), "")
                ));
            }
            r += 1;
        }
    }
    rows
}

#[test]
fn xlsx_row_cap_counts_only_non_blank_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spaced.xlsx");
    std::fs::write(
        &path,
        xlsx(&[
            ("AtCap", spaced_sheet(CAP, true)),
            ("OverCap", spaced_sheet(CAP + 1, true)),
            ("Report", spaced_sheet(12_000, true)),
            ("BareAtCap", spaced_sheet(CAP, false)),
            ("BareOverCap", spaced_sheet(CAP + 1, false)),
        ]),
    )
    .unwrap();
    let path = path.to_str().unwrap();
    let mut s = session_with_doc();

    // Exactly at the cap: about 15,500 sheet rows, and every record is kept.
    let r = ok(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path, "sheet": "AtCap"}),
    );
    assert_eq!(r["columns"], json!(["name", "sku"]));
    assert_eq!(r["row_count"], CAP);
    assert_eq!(r["preview"][0], json!(["Item 1", "1"]));
    let g = ok(&mut s, "data.get", json!({"from": CAP, "limit": 1}));
    assert_eq!(g["rows"], json!([[format!("Item {CAP}"), CAP.to_string()]]));

    // Over the cap: an error, not a silently shortened source. The old source stays.
    for sheet in ["OverCap", "Report"] {
        let e = err(
            &mut s,
            "data.attach_xlsx",
            json!({"path": path, "sheet": sheet}),
        );
        assert_eq!(e.code, ErrorCode::BadParams);
        assert!(e.message.contains("at most 10000"), "{}", e.message);
    }
    assert_eq!(ok(&mut s, "data.get", json!({}))["row_count"], CAP);

    // Without a header row every non-blank row is a record.
    let r = ok(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path, "sheet": "BareAtCap", "header": false}),
    );
    assert_eq!(r["row_count"], CAP);
    let e = err(
        &mut s,
        "data.attach_xlsx",
        json!({"path": path, "sheet": "BareOverCap", "header": false}),
    );
    assert!(e.message.contains("at most 10000"), "{}", e.message);
}

/// Attach a crafted spreadsheet, without a header row.
fn attach_bytes(bytes: &[u8]) -> Result<serde_json::Value, labely_core::CommandError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crafted");
    std::fs::write(&path, bytes).unwrap();
    let mut s = session_with_doc();
    let params = json!({"path": path.to_str().unwrap(), "header": false});
    let e = s.execute("data.attach_xlsx", params);
    match e.error {
        Some(error) => Err(error),
        None => Ok(e.result.unwrap()),
    }
}

fn assert_too_large(bytes: &[u8], what: &str) {
    let e = attach_bytes(bytes).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(e.message.contains("too large"), "{}", e.message);
    assert!(e.message.contains(what), "{}", e.message);
}

#[test]
fn xlsx_that_unpacks_to_too_much_is_rejected() {
    let mut parts = xlsx_parts(&[("S", r#"<row r="1"><c r="A1"><v>1</v></c></row>"#.into())]);
    assert_eq!(
        attach_bytes(&zip_archive(&parts, |len| len)).unwrap()["row_count"],
        1
    );
    // Three parts that only exceed the budget together.
    for i in 0..3 {
        parts.push((format!("xl/pad{i}.xml"), " ".repeat(45 * 1024 * 1024)));
    }
    let file = zip_archive(&parts, |len| len);
    assert!(file.len() < 1024 * 1024);
    assert_too_large(&file, "unpacks to more than 128 MiB");

    // Headers that claim almost nothing do not get a part past the limit.
    let e = attach_bytes(&zip_archive(&parts, |len| len.min(100))).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadParams);
}

#[test]
fn xlsx_with_cells_in_opposite_corners_is_read_sparsely() {
    let corners = r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="B1048576"><v>2</v></c><c r="XFD1048576"><v>3</v></c></row>"#;
    let r = attach_bytes(&xlsx(&[("S", corners.into())])).unwrap();
    assert_eq!(r["row_count"], 2);
    assert_eq!(r["columns"].as_array().unwrap().len(), 256);
    assert_eq!(r["preview"], json!([["1"], ["", "2"]]));

    // Rows that each reach the last column would need a dense block.
    let wide: String = (1..=400)
        .map(|r| {
            format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="XFD{r}"><v>1</v></c></row>"#)
        })
        .collect();
    assert_too_large(&xlsx(&[("S", wide)]), "cells");
}

#[test]
fn xlsx_rows_start_at_the_first_used_column() {
    // Out of order, with an empty string that still widens the sheet.
    let data = r#"<row r="5"><c r="D5"><v>4</v></c></row><row r="2"><c r="C2"><v>3</v></c><c r="F2" t="inlineStr"><is><t></t></is></c></row>"#;
    let r = attach_bytes(&xlsx(&[("S", data.into())])).unwrap();
    assert_eq!(r["columns"], json!(["A", "B", "C", "D"]));
    assert_eq!(r["preview"], json!([["3"], ["", "4"]]));
}

#[test]
fn xlsx_shared_strings_and_styles_are_bounded() {
    let cells: String = (1..=100)
        .map(|r| format!(r#"<row r="{r}"><c r="A{r}" t="s"><v>0</v></c></row>"#))
        .collect();
    let mut parts = xlsx_parts(&[("S", cells)]);
    let sst = |text: String| {
        (
            "xl/sharedStrings.xml".to_owned(),
            format!("<sst><si><t>{text}</t></si></sst>"),
        )
    };
    parts.push(sst("x".repeat(1024 * 1024)));
    assert_too_large(&zip_archive(&parts, |len| len), "MiB of text");

    parts.pop();
    parts.push(sst("x".to_owned()));
    let styles = |formats: usize| {
        (
            "xl/styles.xml".to_owned(),
            format!(
                "<styleSheet><cellXfs>{}</cellXfs></styleSheet>",
                "<xf/>".repeat(formats)
            ),
        )
    };
    parts.push(styles(1_000));
    assert_eq!(
        attach_bytes(&zip_archive(&parts, |len| len)).unwrap()["row_count"],
        100
    );
    parts.pop();
    parts.push(styles(200_000));
    assert_too_large(&zip_archive(&parts, |len| len), "styles");
}

/// A minimal .ods with these `<table:table>` contents.
fn ods(tables: &[&str]) -> Vec<u8> {
    let tables: String = tables
        .iter()
        .enumerate()
        .map(|(i, t)| format!(r#"<table:table table:name="T{i}">{t}</table:table>"#))
        .collect();
    let part = |name: &str, body: &str| (name.to_owned(), body.to_owned());
    zip_archive(
        &[
            part("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
            part("META-INF/manifest.xml", "<manifest:manifest/>"),
            part(
                "content.xml",
                &format!("<office:document-content>{tables}</office:document-content>"),
            ),
        ],
        |len| len,
    )
}

#[test]
fn ods_repeats_are_bounded() {
    let block = |rows: usize, columns: usize, text: &str| {
        format!(
            r#"<table:table-row table:number-rows-repeated="{rows}"><table:table-cell office:value-type="string" table:number-columns-repeated="{columns}"><text:p>{text}</text:p></table:table-cell></table:table-row>"#
        )
    };
    // As office programs write it: the unused rest of the sheet is one repeated empty row.
    let rest = r#"<table:table-row table:number-rows-repeated="1048570"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#;
    let r = attach_bytes(&ods(&[&format!("{}{rest}", block(3, 2, "a"))])).unwrap();
    assert_eq!(r["row_count"], 3);
    assert_eq!(r["preview"][2], json!(["a", "a"]));

    assert_too_large(&ods(&[&block(100_000, 60, "a")]), "cells");
    // An empty gap counts too, and so does every sheet.
    let gap = format!(
        r#"{}<table:table-row table:number-rows-repeated="1000000"><table:table-cell/></table:table-row>{}"#,
        block(1, 6, "a"),
        block(1, 6, "a")
    );
    assert_too_large(&ods(&[&gap]), "cells");
    let half = block(100_000, 30, "a");
    assert_too_large(&ods(&[&half, &half]), "cells");
    assert_too_large(
        &ods(&[&block(3_000, 1, &"x".repeat(30_000))]),
        "MiB of text",
    );
    let spaces = r#"<text:s text:c="32767"/>"#;
    assert_too_large(&ods(&[&block(3_000, 1, spaces)]), "MiB of text");
}

/// A minimal .xls with one sheet of numbers: an OLE file whose only stream is the workbook.
fn xls(cells: &[(u16, u16, f64)]) -> Vec<u8> {
    const SECTOR: usize = 512;
    const END: u32 = 0xFFFF_FFFE;
    const FREE: u32 = 0xFFFF_FFFF;
    let record = |typ: u16, data: &[u8]| {
        let mut r = typ.to_le_bytes().to_vec();
        r.extend((data.len() as u16).to_le_bytes());
        r.extend(data);
        r
    };
    let bof = |kind: u8| record(0x0809, &[0, 6, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let eof = record(0x000A, &[]);
    let mut stream = bof(5);
    let sheet_at = (stream.len() + 4 + 9 + eof.len()) as u32;
    let mut sheet = sheet_at.to_le_bytes().to_vec();
    sheet.extend([0, 0, 1, 0, b'S']);
    stream.extend(record(0x0085, &sheet));
    stream.extend(&eof);
    stream.extend(bof(0x10));
    for (row, column, value) in cells {
        let mut data = row.to_le_bytes().to_vec();
        data.extend(column.to_le_bytes());
        data.extend([0, 0]);
        data.extend(value.to_le_bytes());
        stream.extend(record(0x0203, &data));
    }
    stream.extend(&eof);
    // At least 4096 bytes, so that the stream is not in the mini stream.
    stream.resize(stream.len().max(4096).next_multiple_of(SECTOR), 0);
    let sectors = (stream.len() / SECTOR) as u32;

    // Header; then the FAT, the directory and the stream, from sector 0.
    let mut file = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    file.extend([0; 16]);
    for v in [0x3E, 3, 0xFFFE, 9, 6, 0, 0, 0u16] {
        file.extend(v.to_le_bytes());
    }
    for v in [0, 1, 1, 0, 4096, END, 0, END, 0, 0u32] {
        file.extend(v.to_le_bytes());
    }
    file.resize(SECTOR, 0xFF);
    let mut fat = vec![0xFFFF_FFFD, END];
    fat.extend((1..sectors).map(|i| i + 2));
    fat.push(END);
    fat.resize(SECTOR / 4, FREE);
    file.extend(fat.iter().flat_map(|v| v.to_le_bytes()));
    let mut entry = |name: &str, kind: u8, child: u32, start: u32, len: usize| {
        let at = file.len();
        file.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        file.resize(at + 64, 0);
        let name_len = if name.is_empty() {
            0
        } else {
            2 * name.len() + 2
        };
        file.extend((name_len as u16).to_le_bytes());
        file.extend([kind, 1]);
        for v in [FREE, FREE, child] {
            file.extend(v.to_le_bytes());
        }
        file.extend([0; 36]);
        file.extend(start.to_le_bytes());
        file.extend((len as u64).to_le_bytes());
    };
    entry("Root Entry", 5, 1, END, 0);
    entry("Workbook", 2, FREE, 2, stream.len());
    entry("", 0, FREE, 0, 0);
    entry("", 0, FREE, 0, 0);
    file.extend(stream);
    file
}

#[test]
fn xls_used_range_is_bounded() {
    let r = attach_bytes(&xls(&[(0, 0, 1.0), (2, 1, 2.5)])).unwrap();
    assert_eq!(r["sheet"], "S");
    assert_eq!(r["preview"], json!([["1"], ["", "2.5"]]));
    assert_too_large(&xls(&[(0, 0, 1.0), (u16::MAX, 99, 1.0)]), "cells");
}

#[test]
fn date_bindings_use_the_pinned_clock() {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 20}));
    let t = add_text(s, "{{now:%d.%m.%Y}} / {{now+1M}} / {{ now }}");
    ok(
        s,
        "variable.set",
        json!({"name": "now", "value": "2026-01-31 10:00"}),
    );
    ok(s, "render.preview", json!({}));
    let v = kit.renderer.rendered_values().pop().unwrap();
    assert_eq!(v["now:%d.%m.%Y"], "31.01.2026");
    assert_eq!(v["now+1M"], "2026-02-28");
    assert_eq!(v["now"], "2026-01-31");
    let issues = ok(s, "doc.check", json!({}))["issues"].clone();
    assert!(
        !issues
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["rule"].as_str().unwrap().starts_with("binding")),
        "{issues}"
    );

    ok(
        s,
        "element.set_props",
        json!({"id": t, "props": {"text": "{{now+3q}}"}}),
    );
    let issues = ok(s, "doc.check", json!({}))["issues"].clone();
    assert!(
        issues
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["rule"] == "binding_invalid" && i["severity"] == "error"),
        "{issues}"
    );

    // A format that needs a time zone is an invalid binding, not a panic (#70).
    ok(
        s,
        "element.set_props",
        json!({"id": t, "props": {"text": "{{now:%z}}"}}),
    );
    let issues = ok(s, "doc.check", json!({}))["issues"].clone();
    assert!(
        issues
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["rule"] == "binding_invalid" && i["severity"] == "error"),
        "{issues}"
    );
    ok(s, "render.preview", json!({}));
    let v = kit.renderer.rendered_values().pop().unwrap();
    assert!(!v.contains_key("now:%z"), "{v:?}");
}

#[test]
fn flip_and_direction_props() {
    let mut s = session_with_doc();
    let t = add_text(&mut s, "x");
    let r = ok(
        &mut s,
        "element.set_props",
        json!({"id": t, "props": {"flip_h": true, "direction": "vertical"}}),
    );
    assert_eq!(r["element"]["flip_h"], true);
    assert_eq!(r["element"]["direction"], "vertical");
    assert!(
        r["element"].get("flip_v").is_none(),
        "false flips are omitted"
    );
}
