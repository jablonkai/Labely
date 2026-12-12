use labely_core::ErrorCode;
use serde_json::json;

use crate::{add_text, err, ok, session_with_doc};

#[test]
fn save_open_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.labely");
    let path_s = path.to_str().unwrap();

    let mut s = session_with_doc();
    add_text(&mut s, "hello");
    ok(&mut s, "variable.set", json!({"name": "n", "value": "1"}));
    let e = err(&mut s, "doc.save", json!({}));
    assert_eq!(e.param.as_deref(), Some("path"));
    let r = ok(&mut s, "doc.save", json!({"path": path_s}));
    assert!(r["bytes"].as_u64().unwrap() > 10);
    assert_eq!(ok(&mut s, "doc.get", json!({}))["dirty"], false);
    let original = s.doc(None).unwrap().clone();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.starts_with("{\n  \"format_version\": 2,"),
        "pretty JSON"
    );

    let opened = ok(&mut s, "doc.open", json!({"path": path_s}));
    let id = opened["doc_id"].as_str().unwrap().to_owned();
    assert_eq!(s.active_doc_id(), Some(id.as_str()));
    assert_eq!(*s.doc(Some(&id)).unwrap(), original);
    let g = ok(&mut s, "doc.get", json!({"doc_id": id}));
    assert_eq!(g["dirty"], false);
    assert_eq!(g["path"], path_s);

    // Save again without a path goes to the same file.
    add_text(&mut s, "more");
    assert_eq!(ok(&mut s, "doc.save", json!({}))["path"], path_s);

    let r = ok(&mut s, "doc.close", json!({}));
    assert_eq!(r["closed"], id.as_str());
    assert!(r["active"].is_string());
}

#[test]
fn open_rejects_newer_format_and_garbage() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = labely_testkit::test_session();
    let newer = dir.path().join("new.labely");
    std::fs::write(&newer, r#"{"format_version": 3, "name": "x"}"#).unwrap();
    let e = err(&mut s, "doc.open", json!({"path": newer.to_str().unwrap()}));
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(
        e.message.contains("format_version 3 is newer"),
        "{}",
        e.message
    );

    let bad = dir.path().join("bad.labely");
    std::fs::write(&bad, "not json").unwrap();
    assert_eq!(
        err(&mut s, "doc.open", json!({"path": bad.to_str().unwrap()})).code,
        ErrorCode::BadParams
    );
    let e = err(
        &mut s,
        "doc.open",
        json!({"path": dir.path().join("missing.labely").to_str().unwrap()}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(s.doc_ids().count(), 0);
}

#[test]
fn open_validates_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = labely_testkit::test_session();
    let rect = |id: u64| json!({"id": id, "type": "rect", "x_mm": 1.0, "y_mm": 1.0, "width_mm": 5.0, "height_mm": 5.0});
    let doc = |elements: serde_json::Value| {
        json!({
            "format_version": 2,
            "name": "x",
            "label": {"width_mm": 50.0, "height_mm": 30.0},
            "pages": [{"elements": elements}],
            "next_id": 1,
        })
        .to_string()
    };

    // A stale `next_id` is repaired: the next element gets a fresh id.
    let stale = dir.path().join("stale.labely");
    std::fs::write(&stale, doc(json!([rect(1)]))).unwrap();
    ok(&mut s, "doc.open", json!({"path": stale.to_str().unwrap()}));
    let added = ok(
        &mut s,
        "element.add_rect",
        json!({"x_mm": 1.0, "y_mm": 1.0, "width_mm": 2.0, "height_mm": 2.0}),
    );
    assert_eq!(added["id"], 2);

    // Duplicate ids cannot be repaired.
    let dup = dir.path().join("dup.labely");
    std::fs::write(&dup, doc(json!([rect(1), rect(1)]))).unwrap();
    let e = err(&mut s, "doc.open", json!({"path": dup.to_str().unwrap()}));
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(
        e.message.contains("duplicate element id 1"),
        "{}",
        e.message
    );
    assert_eq!(s.doc_ids().count(), 1);
}

/// Assets and data rows are shared in memory (`Arc`) but the file is what it always was: a
/// document written before the change opens, and saving it gives the same JSON back.
#[test]
fn assets_and_rows_roundtrip_in_the_same_shape() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old.labely"), dir.path().join("new.labely"));
    let key = "4c4b6a3be1314ab86138bef4314dde022e600960d8689a2c8f8631802d20dab6";
    let file = json!({
        "format_version": 2,
        "name": "Shared",
        "label": {"width_mm": 40.0, "height_mm": 30.0},
        "pages": [{"elements": [{
            "id": 1, "x_mm": 0.0, "y_mm": 0.0, "width_mm": 5.0, "height_mm": 5.0,
            "type": "image", "asset": key
        }]}],
        "assets": {key: {"mime": "image/png", "data_base64": "iVBORw0KGgoBAA=="}},
        "data": {"origin": "a.csv", "columns": ["a", "b"], "rows": [["1", "2"], ["3"], []]},
        "next_id": 2
    });
    std::fs::write(&old, serde_json::to_string_pretty(&file).unwrap()).unwrap();

    let mut s = labely_testkit::test_session();
    ok(&mut s, "doc.open", json!({"path": old.to_str().unwrap()}));
    let doc = s.doc(None).unwrap().clone();
    assert_eq!(doc.assets[key].data_base64, "iVBORw0KGgoBAA==");
    assert_eq!(doc.data.as_ref().unwrap().rows.len(), 3);
    assert_eq!(doc.data.as_ref().unwrap().cell(1, "b"), Some(""));

    ok(&mut s, "doc.save", json!({"path": new.to_str().unwrap()}));
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&new).unwrap()).unwrap();
    assert_eq!(saved["assets"], file["assets"]);
    assert_eq!(saved["data"], file["data"]);
    ok(&mut s, "doc.open", json!({"path": new.to_str().unwrap()}));
    assert_eq!(*s.doc(None).unwrap(), doc);
}
