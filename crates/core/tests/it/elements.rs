use labely_core::ErrorCode;
use serde_json::json;

use crate::{err, ok, session_with_doc};

fn table(s: &mut labely_core::Session) -> u64 {
    ok(
        s,
        "element.add_table",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20,
               "cells": [["a", "b", "c"], ["d"]]}),
    )["id"]
        .as_u64()
        .unwrap()
}

fn edit(s: &mut labely_core::Session, id: u64, e: serde_json::Value) -> serde_json::Value {
    ok(s, "element.table_edit", json!({"id": id, "edit": e}))["element"].clone()
}

#[test]
fn add_table_shapes_and_cells() {
    let mut s = session_with_doc();
    let id = table(&mut s);
    let e = &s
        .doc(None)
        .unwrap()
        .element(labely_core::ElementId(id))
        .unwrap()
        .clone();
    let v = serde_json::to_value(e).unwrap();
    assert_eq!(v["type"], "table");
    assert_eq!(v["column_widths"], json!([1.0, 1.0, 1.0]));
    assert_eq!(v["cells"][1][0]["text"], "d");
    assert_eq!(v["cells"][1][2], json!({}), "empty cells serialise as {{}}");
    let r = ok(
        &mut s,
        "element.add_table",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20, "row_count": 2, "column_count": 4}),
    );
    assert!(r["id"].is_u64());
    let e = err(
        &mut s,
        "element.add_table",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20, "row_count": 0}),
    );
    assert_eq!(e.param.as_deref(), Some("cells"));
}

#[test]
fn oversized_tables_are_refused_before_allocating() {
    let mut s = session_with_doc();
    let before = s.doc(None).unwrap().clone();
    let huge = usize::MAX;
    // 65 columns in one row and many short rows: small JSON, big grid.
    let mut wide = vec![vec![""; 65]];
    wide.resize(65, vec![]);
    for size in [
        json!({"row_count": huge, "column_count": huge}),
        json!({"row_count": huge}),
        json!({"column_count": huge}),
        json!({"row_count": 65}),
        json!({"column_count": 0}),
        json!({"cells": wide}),
    ] {
        let mut p = json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20});
        p.as_object_mut()
            .unwrap()
            .extend(size.as_object().unwrap().clone());
        let e = err(&mut s, "element.add_table", p);
        assert_eq!(e.code, ErrorCode::BadParams);
        assert!(e.message.contains("1–64 rows and columns"), "{}", e.message);
    }
    assert_eq!(*s.doc(None).unwrap(), before);
    ok(
        &mut s,
        "element.add_table",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20,
               "row_count": 64, "column_count": 64}),
    );
}

#[test]
fn huge_merges_are_refused() {
    let mut s = session_with_doc();
    let id = table(&mut s);
    let before = s.doc(None).unwrap().clone();
    let huge = usize::MAX;
    let merges = [
        json!({"row": huge, "col": 0, "rows": 2, "cols": 1}),
        json!({"row": 0, "col": huge, "rows": 1, "cols": 2}),
        json!({"row": 1, "col": 0, "rows": huge, "cols": 1}),
        json!({"row": 0, "col": 0, "rows": huge, "cols": huge}),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("merge.labely");
    for m in merges {
        let mut op = m.clone();
        op["op"] = json!("merge");
        let e = err(&mut s, "element.table_edit", json!({"id": id, "edit": op}));
        assert_eq!(e.code, ErrorCode::BadParams);
        assert!(e.message.contains("extends outside"), "{}", e.message);

        // doc.open refuses a file with the same merge.
        let mut file = serde_json::to_value(&before).unwrap();
        file["pages"][0]["elements"][0]["merges"] = json!([m]);
        std::fs::write(&path, file.to_string()).unwrap();
        let mut fresh = labely_testkit::test_session();
        let e = err(
            &mut fresh,
            "doc.open",
            json!({"path": path.to_str().unwrap()}),
        );
        assert!(e.message.contains("extends outside"), "{}", e.message);
    }
    assert_eq!(*s.doc(None).unwrap(), before);
}

#[test]
fn table_edits_rows_columns_and_merges() {
    let mut s = session_with_doc();
    let id = table(&mut s);
    let v = edit(
        &mut s,
        id,
        json!({"op": "merge", "row": 0, "col": 1, "rows": 2, "cols": 2}),
    );
    assert_eq!(
        v["merges"],
        json!([{"row": 0, "col": 1, "rows": 2, "cols": 2}])
    );
    // Inserting a column inside the merge widens it; before it shifts it.
    let v = edit(&mut s, id, json!({"op": "insert_column", "at": 2}));
    assert_eq!(v["merges"][0]["cols"], 3);
    let v = edit(
        &mut s,
        id,
        json!({"op": "insert_row", "at": 0, "height": 2.0}),
    );
    assert_eq!(v["merges"][0]["row"], 1);
    assert_eq!(v["row_heights"], json!([2.0, 1.0, 1.0]));
    // Deleting rows shrinks the merge until it is gone.
    edit(&mut s, id, json!({"op": "delete_row", "at": 1}));
    let v = edit(&mut s, id, json!({"op": "delete_column", "at": 1}));
    assert_eq!(
        v["merges"],
        json!([{"row": 1, "col": 1, "rows": 1, "cols": 2}])
    );
    let v = edit(&mut s, id, json!({"op": "split", "row": 1, "col": 2}));
    assert!(v.get("merges").is_none());

    let v = edit(
        &mut s,
        id,
        json!({"op": "set_cell", "row": 0, "col": 0, "text": "{{x}}", "bold": true, "align": "right"}),
    );
    assert_eq!(
        v["cells"][0][0],
        json!({"text": "{{x}}", "bold": true, "align": "right"})
    );
    let v = edit(
        &mut s,
        id,
        json!({"op": "resize_column", "at": 0, "width": 3}),
    );
    assert_eq!(v["column_widths"][0], 3.0);
    let v = edit(&mut s, id, json!({"op": "clear"}));
    assert!(v["cells"].to_string().find("text").is_none());

    // Errors.
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": id, "edit": {"op": "delete_row", "at": 9}}),
    );
    assert!(e.message.contains("out of range"));
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": id, "edit": {"op": "resize_row", "at": 0, "height": 0}}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    edit(
        &mut s,
        id,
        json!({"op": "merge", "row": 0, "col": 0, "rows": 2, "cols": 2}),
    );
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": id, "edit": {"op": "merge", "row": 1, "col": 1, "rows": 1, "cols": 2}}),
    );
    assert!(e.message.contains("overlaps"));
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": id, "edit": {"op": "split", "row": 2, "col": 2}}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    let t = crate::add_text(&mut s, "x");
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": t, "edit": {"op": "clear"}}),
    );
    assert!(e.message.contains("not a table"));
    // A table edit is one undo step.
    let before = s.doc(None).unwrap().clone();
    edit(&mut s, id, json!({"op": "insert_row", "at": 0}));
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(*s.doc(None).unwrap(), before);
}

#[test]
fn table_cells_take_bindings() {
    let mut kit = labely_testkit::test_kit();
    let s = &mut kit.session;
    ok(s, "doc.new", json!({"width_mm": 40, "height_mm": 30}));
    ok(
        s,
        "variable.set",
        json!({"name": "now", "value": "2026-05-06"}),
    );
    ok(
        s,
        "element.add_table",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20, "cells": [["{{now:%d/%m}}", "{{nope}}"]]}),
    );
    ok(s, "render.preview", json!({}));
    assert_eq!(
        kit.renderer.rendered_values().pop().unwrap()["now:%d/%m"],
        "06/05"
    );
    let issues = ok(s, "doc.check", json!({}))["issues"].clone();
    assert!(issues.to_string().contains("binding_missing"), "{issues}");
}

#[test]
fn check_reports_shapes_that_print_nothing() {
    let mut s = session_with_doc();
    let frame = |extra: serde_json::Value| {
        let mut v = json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5});
        if let (Some(v), Some(extra)) = (v.as_object_mut(), extra.as_object()) {
            v.extend(extra.clone());
        }
        v
    };
    // 1 and 2 draw nothing; 3 has an outline, 4 is filled, 5 is hidden.
    ok(&mut s, "element.add_rect", frame(json!({"stroke_mm": 0})));
    ok(
        &mut s,
        "element.add_ellipse",
        frame(json!({"stroke_mm": 0})),
    );
    ok(&mut s, "element.add_rect", frame(json!({})));
    ok(
        &mut s,
        "element.add_ellipse",
        frame(json!({"stroke_mm": 0, "fill": true})),
    );
    ok(&mut s, "element.add_rect", frame(json!({"stroke_mm": 0})));
    ok(
        &mut s,
        "element.set_props",
        json!({"id": 5, "props": {"hidden": true}}),
    );

    let r = ok(&mut s, "doc.check", json!({}));
    assert_eq!(r["ok"], true, "a warning does not fail the check: {r}");
    let found: Vec<&serde_json::Value> = r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["rule"] == "nothing_drawn")
        .collect();
    let ids: Vec<u64> = found
        .iter()
        .filter_map(|i| i["element_id"].as_u64())
        .collect();
    assert_eq!(ids, [1, 2], "{r}");
    assert_eq!(found[0]["severity"], "warning");
    assert_eq!(
        found[0]["message"],
        "rect element 1 has no outline and no fill, so it prints nothing"
    );
    assert_eq!(
        found[0]["hint"],
        "set stroke_mm above 0 or fill: true, or delete the element"
    );

    // Giving the shape a stroke or a fill clears the finding.
    ok(
        &mut s,
        "element.set_props",
        json!({"id": 1, "props": {"fill": true}}),
    );
    ok(
        &mut s,
        "element.set_props",
        json!({"id": 2, "props": {"stroke_mm": 0.3}}),
    );
    let r = ok(&mut s, "doc.check", json!({}));
    assert!(!r["issues"].to_string().contains("nothing_drawn"), "{r}");
}

#[test]
fn icons_borders_and_decode() {
    let mut s = session_with_doc();
    let r = ok(&mut s, "icon.list", json!({"category": "handling"}));
    assert_eq!(
        r["icons"],
        json!([{"name": "fragile", "category": "handling"}])
    );
    ok(
        &mut s,
        "element.add_icon",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 8, "height_mm": 8, "icon": "check"}),
    );
    let e = err(
        &mut s,
        "element.add_icon",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 8, "height_mm": 8, "icon": "nope"}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(e.accepted.unwrap().contains(&"fragile".to_owned()));
    let b = ok(
        &mut s,
        "element.add_border",
        json!({"x_mm": 0, "y_mm": 0, "width_mm": 40, "height_mm": 30, "style": "ticket"}),
    )["id"]
        .as_u64()
        .unwrap();
    let r = ok(
        &mut s,
        "element.set_props",
        json!({"id": b, "props": {"style": "double", "stroke_mm": 0.8}}),
    );
    assert_eq!(r["element"]["style"], "double");

    use base64::Engine;
    let img =
        base64::engine::general_purpose::STANDARD.encode("qr:https://x.y\nean13:4006381333931");
    let r = ok(&mut s, "code.decode", json!({"data_base64": img}));
    assert_eq!(
        r["codes"],
        json!([
            {"kind": "code2d", "symbology": "qr", "text": "https://x.y"},
            {"kind": "barcode", "symbology": "ean13", "text": "4006381333931"}
        ])
    );
    let e = err(&mut s, "code.decode", json!({}));
    assert_eq!(e.code, ErrorCode::BadParams);
}

/// Every cell-level `font_size_pt` is validated, not only the first one, on each path a cell
/// size can enter the document; the error names the offending cell (#109).
#[test]
fn every_cell_font_size_is_validated() {
    let mut s = session_with_doc();
    let id = table(&mut s);
    // A valid override in an earlier cell must not hide a bad one later.
    edit(
        &mut s,
        id,
        json!({"op": "set_cell", "row": 0, "col": 0, "font_size_pt": 9}),
    );
    let before = s.doc(None).unwrap().clone();
    let cell = "cells.1.2.font_size_pt";
    let check = |e: labely_core::CommandError, param: &str, got: &str| {
        assert_eq!(e.code, ErrorCode::BadParams, "{}", e.message);
        assert_eq!(e.param.as_deref(), Some(param), "{}", e.message);
        assert!(
            e.message
                .contains(&format!("`{cell}` must be > 0, got {got}")),
            "{}",
            e.message
        );
    };

    // element.table_edit set_cell.
    for (size, got) in [(json!(-5), "-5"), (json!(0), "0")] {
        let e = err(
            &mut s,
            "element.table_edit",
            json!({"id": id, "edit": {"op": "set_cell", "row": 1, "col": 2, "font_size_pt": size}}),
        );
        check(e, cell, got);
    }

    // element.set_props replacing `cells`.
    let cells = json!([
        [{"text": "a", "font_size_pt": 9}, {"text": "b"}, {"text": "c"}],
        [{"text": "d"}, {}, {"font_size_pt": -5}]
    ]);
    let e = err(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"cells": cells}}),
    );
    check(e, "props.cells.1.2.font_size_pt", "-5");

    // command.batch: the bad step fails and the batch changes nothing.
    let e = err(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "element.table_edit", "params": {"id": id, "edit": {"op": "set_cell", "row": 0, "col": 1, "font_size_pt": 7}}},
            {"id": "element.table_edit", "params": {"id": id, "edit": {"op": "set_cell", "row": 1, "col": 2, "font_size_pt": -5}}}
        ]}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(
        e.message.contains("`cells.1.2.font_size_pt` must be > 0"),
        "{}",
        e.message
    );
    assert_eq!(*s.doc(None).unwrap(), before, "nothing was saved");

    // element.paste.
    let mut copied = serde_json::to_value(&before.pages[0].elements).unwrap();
    copied[0]["cells"][1][2]["font_size_pt"] = json!(-5);
    let e = err(&mut s, "element.paste", json!({"elements": copied}));
    check(e, cell, "-5");
    assert_eq!(*s.doc(None).unwrap(), before, "nothing was pasted");

    // doc.open: a file with such a cell is refused.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cell.labely");
    let mut file = serde_json::to_value(&before).unwrap();
    file["pages"][0]["elements"][0]["cells"][1][2]["font_size_pt"] = json!(-5);
    std::fs::write(&path, file.to_string()).unwrap();
    let mut fresh = labely_testkit::test_session();
    let e = err(
        &mut fresh,
        "doc.open",
        json!({"path": path.to_str().unwrap()}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(
        e.message
            .contains("at `pages[0].elements[0]`: `cells.1.2.font_size_pt` must be > 0, got -5"),
        "{}",
        e.message
    );
    assert_eq!(fresh.doc_ids().count(), 0);

    // Valid sizes in every cell still pass, and the file opens.
    edit(
        &mut s,
        id,
        json!({"op": "set_cell", "row": 1, "col": 2, "font_size_pt": 6.5}),
    );
    file["pages"][0]["elements"][0]["cells"][1][2]["font_size_pt"] = json!(6.5);
    std::fs::write(&path, file.to_string()).unwrap();
    ok(
        &mut fresh,
        "doc.open",
        json!({"path": path.to_str().unwrap()}),
    );
}

/// Oversized numbers are refused in a command, and lowered to the limit in a file, which may
/// hold a harmless one from before the limits.
#[test]
fn oversized_props_are_refused_and_clamped_on_open() {
    let cases = [
        ("text", "font_size_pt", json!(1e18), json!(1000.0)),
        ("text", "line_spacing", json!(1e9), json!(100.0)),
        ("text", "letter_spacing_mm", json!(1e9), json!(100.0)),
        ("text", "letter_spacing_mm", json!(-1e9), json!(-100.0)),
        ("barcode", "text_size_pt", json!(1e9), json!(1000.0)),
        ("rect", "stroke_mm", json!(1e30), json!(10_000.0)),
        ("rect", "corner_radius_mm", json!(99_999.0), json!(10_000.0)),
        ("ellipse", "stroke_mm", json!(1e30), json!(10_000.0)),
        ("line", "stroke_mm", json!(1e30), json!(10_000.0)),
        (
            "line",
            "dash_mm",
            json!([1.0, 1e30]),
            json!([1.0, 10_000.0]),
        ),
        ("table", "stroke_mm", json!(1e30), json!(10_000.0)),
        ("table", "font_size_pt", json!(1e18), json!(1000.0)),
        ("border", "stroke_mm", json!(1e30), json!(10_000.0)),
        ("border", "corner_radius_mm", json!(1e30), json!(10_000.0)),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.labely");
    for (kind, key, big, limit) in cases {
        let mut s = session_with_doc();
        let mut params = json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 20});
        match kind {
            "text" => params["text"] = json!("a"),
            "barcode" => params["data"] = json!("a"),
            _ => {}
        }
        let id = ok(&mut s, &format!("element.add_{kind}"), params)["id"].clone();
        let set = |v: &serde_json::Value| json!({"id": id, "props": {key: v}});
        let e = err(&mut s, "element.set_props", set(&big));
        assert_eq!(e.code, ErrorCode::BadParams, "{kind}.{key}");
        assert_eq!(e.param, Some(format!("props.{key}")), "{kind}");
        ok(&mut s, "element.set_props", set(&limit));

        let mut file = serde_json::to_value(s.doc(None).unwrap()).unwrap();
        file["pages"][0]["elements"][0][key] = big;
        std::fs::write(&path, file.to_string()).unwrap();
        ok(&mut s, "doc.open", json!({"path": path.to_str().unwrap()}));
        let opened = serde_json::to_value(s.doc(None).unwrap()).unwrap();
        assert_eq!(
            opened["pages"][0]["elements"][0][key], limit,
            "{kind}.{key}"
        );
    }
}

#[test]
fn oversized_span_and_cell_fonts_are_refused_and_clamped_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.labely");
    let mut s = session_with_doc();
    let t = table(&mut s);
    let e = err(
        &mut s,
        "element.table_edit",
        json!({"id": t, "edit": {"op": "set_cell", "row": 0, "col": 1, "font_size_pt": 1e18}}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    let id = ok(
        &mut s,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 5, "text": "abc"}),
    )["id"]
        .clone();
    let spans = |pt: f64| json!([{"start": 0, "end": 1, "font_size_pt": pt}]);
    let e = err(
        &mut s,
        "element.set_props",
        json!({"id": id, "props": {"spans": spans(1e18)}}),
    );
    assert_eq!(e.param.as_deref(), Some("props.spans.0.font_size_pt"));

    let mut file = serde_json::to_value(s.doc(None).unwrap()).unwrap();
    let elements = &mut file["pages"][0]["elements"];
    elements[0]["cells"][0][1]["font_size_pt"] = json!(1e18);
    elements[1]["spans"] = spans(1e18);
    std::fs::write(&path, file.to_string()).unwrap();
    ok(&mut s, "doc.open", json!({"path": path.to_str().unwrap()}));
    let opened = serde_json::to_value(s.doc(None).unwrap()).unwrap();
    let elements = &opened["pages"][0]["elements"];
    assert_eq!(elements[0]["cells"][0][1]["font_size_pt"], 1000.0);
    assert_eq!(elements[1]["spans"][0]["font_size_pt"], 1000.0);
}

#[test]
fn duplicates_out_of_range_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("far.labely");
    let mut s = session_with_doc();
    let mut add = |x: f64, y: f64| {
        ok(
            &mut s,
            "element.add_rect",
            json!({"x_mm": x, "y_mm": y, "width_mm": 5, "height_mm": 5}),
        )["id"]
            .clone()
    };
    let near = add(1.0, 1.0);
    let right = add(9_999.0, 1.0);
    let top = add(1.0, -9_999.0);
    let before = s.doc(None).unwrap().clone();

    // The default offset is 2 mm.
    let e = err(&mut s, "element.duplicate", json!({"id": right}));
    assert_eq!(e.code, ErrorCode::BadParams);
    assert_eq!(e.param.as_deref(), Some("x_mm"));
    let e = err(&mut s, "element.duplicate", json!({"id": top, "dy_mm": -2}));
    assert_eq!(e.param.as_deref(), Some("y_mm"));
    // A selection is duplicated in a batch: one bad copy and none are made.
    let steps = json!([
        {"id": "element.duplicate", "params": {"id": near}},
        {"id": "element.duplicate", "params": {"id": right}},
    ]);
    err(&mut s, "command.batch", json!({"steps": steps}));
    assert_eq!(*s.doc(None).unwrap(), before, "nothing was duplicated");

    // A copy right at the limit is fine, and the file opens again.
    ok(
        &mut s,
        "element.duplicate",
        json!({"id": right, "dx_mm": 1}),
    );
    let path = path.to_str().unwrap();
    ok(&mut s, "doc.save", json!({"path": path}));
    ok(&mut s, "doc.open", json!({"path": path}));
}

fn far_rect(s: &mut labely_core::Session, x: f64, y: f64) -> u64 {
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": x, "y_mm": y, "width_mm": 5, "height_mm": 5}),
    )["id"]
        .as_u64()
        .unwrap()
}

/// Save the active document and open the file again.
fn reopen(s: &mut labely_core::Session) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.labely");
    let path = path.to_str().unwrap();
    ok(s, "doc.save", json!({"path": path}));
    ok(s, "doc.open", json!({"path": path}));
}

/// Issue #340: the command is refused, changes nothing, and the file still opens.
fn refused(s: &mut labely_core::Session, id: &str, params: serde_json::Value, element: u64) {
    let before = s.doc(None).unwrap().clone();
    let journal = s.journal().len();
    let e = err(s, id, params);
    assert_eq!(e.code, ErrorCode::BadParams, "{id}");
    let named = format!("element {element}");
    assert!(e.message.contains(&named), "{id}: {}", e.message);
    assert_eq!(*s.doc(None).unwrap(), before, "{id}");
    assert_eq!(s.journal().len(), journal, "{id}");
    reopen(s);
}

#[test]
fn rotating_the_label_past_the_range_is_refused() {
    // Turning clockwise maps y to 30 - y - 5, anticlockwise x to 40 - x - 5.
    for (x, y, bad, good) in [(1.0, -9_990.0, "cw", "ccw"), (-9_990.0, 1.0, "ccw", "cw")] {
        let mut s = session_with_doc();
        let id = far_rect(&mut s, x, y);
        refused(&mut s, "doc.rotate_label", json!({"direction": bad}), id);
        ok(&mut s, "doc.rotate_label", json!({"direction": good}));
        reopen(&mut s);
    }
}

#[test]
fn mirror_copies_past_the_range_are_refused() {
    for (axis, far, label) in [
        ("horizontal", (-9_990.0, 1.0), "width_mm"),
        ("vertical", (1.0, -9_990.0), "height_mm"),
    ] {
        let (x, y) = far;
        let mut s = session_with_doc();
        let id = far_rect(&mut s, x, y);
        let mirror = json!({"id": id, "axis": axis});
        refused(&mut s, "element.mirror", mirror.clone(), id + 1);

        ok(
            &mut s,
            "element.move",
            json!({"id": id, "x_mm": 1, "y_mm": 1}),
        );
        let copy = ok(&mut s, "element.mirror", mirror)["id"].as_u64().unwrap();
        for (cmd, params) in [
            ("element.move", json!({"id": id, "x_mm": x, "y_mm": y})),
            (
                "element.set_props",
                json!({"id": id, "props": {"x_mm": x, "y_mm": y}}),
            ),
            (
                "command.batch",
                json!({"steps": [
                    {"id": "element.move", "params": {"id": id, "x_mm": x, "y_mm": y}},
                ]}),
            ),
        ] {
            refused(&mut s, cmd, params, copy);
        }

        // A larger label pushes the copy of an element left of or above it outwards.
        let (near_x, near_y) = (x / 2.0, y / 2.0);
        ok(
            &mut s,
            "element.move",
            json!({"id": id, "x_mm": near_x, "y_mm": near_y}),
        );
        refused(&mut s, "doc.set_label", json!({label: 9_000}), copy);

        // Unlinked, the copy stays where it is.
        ok(
            &mut s,
            "element.set_props",
            json!({"id": copy, "props": {"mirror": null}}),
        );
        ok(&mut s, "doc.set_label", json!({label: 9_000}));
        reopen(&mut s);
    }
}

#[test]
fn pasted_mirror_copies_past_the_range_are_refused() {
    let mut s = session_with_doc();
    let id = far_rect(&mut s, 1.0, 1.0);
    ok(&mut s, "element.mirror", json!({"id": id}));
    let mut elements = serde_json::to_value(&s.doc(None).unwrap().pages[0].elements).unwrap();
    elements[0]["x_mm"] = json!(-9_990);
    refused(
        &mut s,
        "element.paste",
        json!({"elements": elements}),
        id + 3,
    );
}

/// A document that is out of range already can still be edited and repaired.
#[test]
fn out_of_range_documents_can_be_repaired() {
    let mut s = session_with_doc();
    let far = far_rect(&mut s, 1.0, 1.0);
    let other = far_rect(&mut s, 2.0, 2.0);
    let copy = ok(&mut s, "element.mirror", json!({"id": far}))["id"]
        .as_u64()
        .unwrap();
    ok(&mut s, "element.lock", json!({"ids": [far]}));
    let mut doc = s.doc(None).unwrap().clone();
    for e in &mut doc.pages[0].elements {
        if e.id.0 == far {
            e.x_mm = 20_000.0;
        } else if e.id.0 == copy {
            e.x_mm = -19_965.0;
        }
    }
    s.adopt_unsaved(doc, None);

    ok(
        &mut s,
        "element.move",
        json!({"id": other, "x_mm": 3, "y_mm": 3}),
    );
    ok(&mut s, "doc.set_label", json!({"width_mm": 50}));
    ok(&mut s, "doc.rotate_label", json!({}));
    ok(&mut s, "history.undo", json!({}));
    ok(
        &mut s,
        "element.lock",
        json!({"ids": [far], "locked": false}),
    );
    ok(
        &mut s,
        "element.move",
        json!({"id": far, "x_mm": 1, "y_mm": 1}),
    );
    // Undo may go back to the broken state, and redo to the repaired one.
    ok(&mut s, "history.undo", json!({}));
    ok(&mut s, "history.redo", json!({}));
    reopen(&mut s);
}

/// A drag is a run of coalesced moves: the ones past the limit are skipped, the rest go on
/// in the same undo step.
#[test]
fn a_drag_past_the_range_stops_at_the_last_valid_position() {
    let mut s = session_with_doc();
    let id = far_rect(&mut s, 1.0, 1.0);
    ok(&mut s, "element.mirror", json!({"id": id}));
    let drag = |x: f64| json!({"id": id, "x_mm": x, "y_mm": 1, "coalesce": "drag"});
    let x = |s: &labely_core::Session| s.doc(None).unwrap().elements().next().unwrap().x_mm;
    ok(&mut s, "element.move", drag(-9_000.0));
    err(&mut s, "element.move", drag(-9_990.0));
    assert_eq!(x(&s), -9_000.0);
    ok(&mut s, "element.move", drag(-8_000.0));
    assert_eq!(x(&s), -8_000.0);
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(x(&s), 1.0);
}
