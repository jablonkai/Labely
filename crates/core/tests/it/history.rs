use std::sync::Arc;

use labely_core::ErrorCode;
use labely_core::document::ElementId;
use serde_json::json;

use crate::{add_text, elements, err, ok, session_with_doc};

#[test]
fn undo_redo_roundtrip() {
    let mut s = session_with_doc();
    let id = add_text(&mut s, "a");
    ok(
        &mut s,
        "element.move",
        json!({"id": id, "x_mm": 5, "y_mm": 6}),
    );
    assert_eq!(elements(&s)[0]["x_mm"], 5.0);

    let r = ok(&mut s, "history.undo", json!({}));
    assert_eq!(r["label"], "element.move");
    assert_eq!(elements(&s)[0]["x_mm"], 1.0);
    ok(&mut s, "history.undo", json!({}));
    assert!(elements(&s).is_empty());
    let e = err(&mut s, "history.undo", json!({}));
    assert_eq!(e.code, ErrorCode::Disabled);

    ok(&mut s, "history.redo", json!({}));
    ok(&mut s, "history.redo", json!({}));
    assert_eq!(elements(&s)[0]["x_mm"], 5.0);
    assert!(!s.can_redo(None));

    // A new edit clears redo.
    ok(&mut s, "history.undo", json!({}));
    ok(
        &mut s,
        "element.rotate",
        json!({"id": id, "rotation_deg": -90}),
    );
    assert_eq!(elements(&s)[0]["rotation_deg"], 270.0);
    assert!(!s.can_redo(None));
}

#[test]
fn queries_and_failures_push_nothing() {
    let mut s = session_with_doc();
    let id = add_text(&mut s, "a");
    ok(&mut s, "doc.get", json!({}));
    ok(&mut s, "render.preview", json!({}));
    let before = s.doc(None).unwrap().clone();
    let e = err(
        &mut s,
        "element.resize",
        json!({"id": id, "width_mm": -1, "height_mm": 2}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert_eq!(*s.doc(None).unwrap(), before);
    ok(&mut s, "history.undo", json!({}));
    assert!(!s.can_undo(None), "only add_text was an undo step");
}

#[test]
fn coalesce_merges_consecutive_same_key_edits() {
    let mut s = session_with_doc();
    let id = add_text(&mut s, "a");
    for x in 2..6 {
        ok(
            &mut s,
            "element.move",
            json!({"id": id, "x_mm": x, "y_mm": 1, "coalesce": "drag"}),
        );
    }
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(elements(&s)[0]["x_mm"], 1.0, "four moves were one step");

    // A different key (or no key) breaks the chain.
    ok(&mut s, "history.redo", json!({}));
    ok(
        &mut s,
        "element.move",
        json!({"id": id, "x_mm": 8, "y_mm": 1, "coalesce": "drag"}),
    );
    ok(
        &mut s,
        "element.move",
        json!({"id": id, "x_mm": 9, "y_mm": 1}),
    );
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(elements(&s)[0]["x_mm"], 8.0);
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(elements(&s)[0]["x_mm"], 5.0);
}

#[test]
fn undo_cap_is_200() {
    let mut s = session_with_doc();
    let id = add_text(&mut s, "a");
    for i in 0..250 {
        ok(
            &mut s,
            "element.move",
            json!({"id": id, "x_mm": i, "y_mm": 0}),
        );
    }
    let mut n = 0;
    while s.execute("history.undo", json!({})).ok {
        n += 1;
    }
    assert_eq!(n, 200);
}

#[test]
fn per_document_history() {
    let mut s = session_with_doc();
    let first = s.active_doc_id().unwrap().to_owned();
    add_text(&mut s, "a");
    let second = ok(&mut s, "doc.new", json!({"width_mm": 20, "height_mm": 10}))["doc_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first, second);
    assert!(!s.can_undo(Some(&second)));
    ok(&mut s, "history.undo", json!({"doc_id": first}));
    assert_eq!(s.doc(Some(&first)).unwrap().elements().count(), 0);
    let e = err(&mut s, "history.undo", json!({"doc_id": "nope"}));
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(e.accepted.unwrap().contains(&first));
}

fn add_image(s: &mut labely_core::Session, tag: u8) -> (u64, String) {
    use base64::Engine as _;
    let png = [0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', tag, 0];
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);
    let r = ok(
        s,
        "element.add_image",
        json!({"x_mm": 0, "y_mm": 0, "width_mm": 5, "height_mm": 5, "data_base64": b64}),
    );
    let id = r["id"].as_u64().unwrap();
    let doc = s.doc(None).unwrap();
    let key = match &doc.element(ElementId(id)).unwrap().kind {
        labely_core::ElementKind::Image(i) => i.asset.clone(),
        other => panic!("not an image: {other:?}"),
    };
    (id, key)
}

/// An edit copies the document for its undo step, but not the image payloads and not the
/// data rows: every snapshot points at the same allocations.
#[test]
fn undo_snapshots_share_assets_and_rows() {
    let mut s = session_with_doc();
    let (id, key) = add_image(&mut s, 1);
    ok(
        &mut s,
        "data.attach_csv",
        json!({"text": "a;b\n1;2\n3;4\n"}),
    );
    let first = s.doc_arc(None).unwrap();
    let asset = Arc::clone(&first.assets[&key]);
    let rows = Arc::clone(&first.data.as_ref().unwrap().rows);
    // The asset is held by this test, the live document and the undo snapshot from before
    // the data was attached; the rows by this test and the live document.
    assert_eq!(Arc::strong_count(&asset), 3);
    assert_eq!(Arc::strong_count(&rows), 2);
    drop(first);

    const EDITS: usize = 10;
    for i in 0..EDITS {
        ok(
            &mut s,
            "element.move",
            json!({"id": id, "x_mm": i + 1, "y_mm": 0}),
        );
    }
    let now = s.doc_arc(None).unwrap();
    assert_eq!(now.element(ElementId(id)).unwrap().x_mm, 10.0);
    assert!(Arc::ptr_eq(&asset, &now.assets[&key]));
    assert!(Arc::ptr_eq(&rows, &now.data.as_ref().unwrap().rows));
    // One more holder per document copy (ten undo snapshots and the live document), all of
    // them on the one payload.
    assert_eq!(Arc::strong_count(&asset), 3 + EDITS);
    assert_eq!(Arc::strong_count(&rows), 2 + EDITS);
    drop(now);

    // Undo and redo move between snapshots and still hand out the same payloads.
    for _ in 0..EDITS {
        ok(&mut s, "history.undo", json!({}));
    }
    let undone = s.doc_arc(None).unwrap();
    assert_eq!(undone.element(ElementId(id)).unwrap().x_mm, 0.0);
    assert!(Arc::ptr_eq(&asset, &undone.assets[&key]));
    assert!(Arc::ptr_eq(&rows, &undone.data.as_ref().unwrap().rows));
    drop(undone);
    for _ in 0..EDITS {
        ok(&mut s, "history.redo", json!({}));
    }
    let redone = s.doc_arc(None).unwrap();
    assert_eq!(redone.element(ElementId(id)).unwrap().x_mm, 10.0);
    assert!(Arc::ptr_eq(&asset, &redone.assets[&key]));
    assert_eq!(Arc::strong_count(&asset), 3 + EDITS);
    assert_eq!(Arc::strong_count(&rows), 2 + EDITS);
}

/// Changing the assets or the rows leaves the snapshots as they were: the new document gets
/// its own map and rows, and undo brings the old ones back.
#[test]
fn asset_and_row_edits_copy_on_write() {
    let mut s = session_with_doc();
    let (id1, key1) = add_image(&mut s, 1);
    ok(
        &mut s,
        "data.attach_csv",
        json!({"text": "a;b\n1;2\n3;4\n"}),
    );
    let before = s.doc_arc(None).unwrap();
    let rows = Arc::clone(&before.data.as_ref().unwrap().rows);

    // A second image: the first payload is shared, the snapshot's map is untouched.
    let (id2, key2) = add_image(&mut s, 2);
    assert_ne!(key1, key2);
    let two = s.doc_arc(None).unwrap();
    assert_eq!(before.assets.len(), 1);
    assert_eq!(two.assets.len(), 2);
    assert!(Arc::ptr_eq(&before.assets[&key1], &two.assets[&key1]));

    // New rows replace the source; the snapshot keeps the old ones.
    ok(&mut s, "data.attach_csv", json!({"text": "a;b\n9;9\n"}));
    let replaced = s.doc_arc(None).unwrap();
    let new_rows = &replaced.data.as_ref().unwrap().rows;
    assert!(!Arc::ptr_eq(&rows, new_rows));
    assert_eq!(**new_rows, [["9", "9"]]);
    assert_eq!(*rows, [["1", "2"], ["3", "4"]]);
    assert_eq!(*before.data.as_ref().unwrap().rows, *rows);

    // Deleting the images and detaching the data prunes the assets of the live document only.
    ok(&mut s, "element.delete", json!({"ids": [id1, id2]}));
    ok(&mut s, "data.detach", json!({}));
    assert!(s.doc(None).unwrap().assets.is_empty());
    assert_eq!(two.assets.len(), 2);
    assert_eq!(replaced.assets.len(), 2);

    ok(&mut s, "history.undo", json!({}));
    ok(&mut s, "history.undo", json!({}));
    assert!(Arc::ptr_eq(&s.doc_arc(None).unwrap(), &replaced));
    ok(&mut s, "history.undo", json!({}));
    let back = s.doc_arc(None).unwrap();
    assert!(
        Arc::ptr_eq(&back, &two),
        "undo restores the snapshot itself"
    );
    assert!(Arc::ptr_eq(&back.data.as_ref().unwrap().rows, &rows));
    ok(&mut s, "history.undo", json!({}));
    assert!(Arc::ptr_eq(&s.doc_arc(None).unwrap(), &before));
    ok(&mut s, "history.redo", json!({}));
    ok(&mut s, "history.redo", json!({}));
    assert_eq!(*s.doc(None).unwrap(), *replaced);
}
