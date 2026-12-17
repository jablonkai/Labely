use labely_core::ErrorCode;
use serde_json::json;

use crate::{add_text, elements, err, ok, session_with_doc};

#[test]
fn refs_and_single_undo_step() {
    let mut s = session_with_doc();
    let r = ok(
        &mut s,
        "command.batch",
        json!({"label": "make label", "steps": [
            {"id": "element.add_text", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 5, "text": "$$5.00"}},
            {"id": "element.move", "params": {"id": "$0.id", "x_mm": 3, "y_mm": 4}},
            {"id": "element.duplicate", "params": {"id": "$last.element.id"}},
            {"id": "element.set_props", "params": {"id": "$2.id", "props": {"text": "copy"}}},
            {"id": "element.rotate", "params": {"id": "$0.created.0", "rotation_deg": 90}}
        ]}),
    );
    assert_eq!(r["completed"], 5);
    assert_eq!(r["failed"], 0);
    assert_eq!(r["created"], json!([1, 2]));
    let els = elements(&s);
    assert_eq!(els[0]["text"], "$5.00");
    assert_eq!(els[0]["x_mm"], 3.0);
    assert_eq!(els[0]["rotation_deg"], 90.0);
    assert_eq!(els[1]["text"], "copy");

    let u = ok(&mut s, "history.undo", json!({}));
    assert_eq!(u["label"], "make label");
    assert!(elements(&s).is_empty());
    assert!(!s.can_undo(None));
    ok(&mut s, "history.redo", json!({}));
    assert_eq!(elements(&s).len(), 2);
}

#[test]
fn atomic_failure_rolls_back_everything() {
    let mut s = session_with_doc();
    add_text(&mut s, "keep");
    let before = s.doc(None).unwrap().clone();
    let journal = s.journal().len();
    let e = err(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "element.add_text", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 5, "text": "x"}},
            {"id": "doc.new", "params": {"width_mm": 10, "height_mm": 10}},
            {"id": "element.move", "params": {"id": 999, "x_mm": 0, "y_mm": 0}}
        ]}),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(
        e.message.starts_with("step 2 (element.move) failed:"),
        "{}",
        e.message
    );
    assert!(e.message.ends_with("nothing was changed"), "{}", e.message);
    assert_eq!(*s.doc(None).unwrap(), before);
    assert_eq!(s.doc_ids().count(), 1, "doc.new was rolled back");
    assert_eq!(s.journal().len(), journal);
    ok(&mut s, "history.undo", json!({}));
    assert!(!s.can_undo(None));
}

#[test]
fn params_are_validated_before_running() {
    let mut s = session_with_doc();
    let e = err(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "element.add_text", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 5, "text": "x"}},
            {"id": "element.add_rect", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20}}
        ]}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(
        e.message.starts_with("step 1 (element.add_rect) failed"),
        "{}",
        e.message
    );
    assert_eq!(e.param.as_deref(), Some("height_mm"));
    assert!(elements(&s).is_empty());
}

#[test]
fn unresolved_ref_fails_before_step() {
    let mut s = session_with_doc();
    let e = err(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "element.add_text", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 5, "text": "x"}},
            {"id": "element.move", "params": {"id": "$0.nope", "x_mm": 0, "y_mm": 0}}
        ]}),
    );
    assert!(
        e.message.contains("unresolved reference `$0.nope`"),
        "{}",
        e.message
    );
    assert_eq!(e.param.as_deref(), Some("steps.1.params"));
    assert!(elements(&s).is_empty());
}

#[test]
fn refused_commands_in_atomic_batch() {
    let mut s = session_with_doc();
    for id in [
        "print.submit",
        "device.scan",
        "doc.open",
        "doc.close",
        "command.batch",
        "history.undo",
        "doc.save",
        "export.png",
        "export.pdf",
        "template.save",
        "template.delete",
        "template.move",
        "template.duplicate",
        "template.folder",
        "paper.add",
        "paper.delete",
        "paper.link",
        "paper.unlink",
        "device.connect",
        "device.disconnect",
        "device.set_settings",
        "device.calibrate",
        "job.cancel",
        "job.pause",
        "job.clear",
        "job.history_delete",
        "job.history_clear",
    ] {
        let e = err(
            &mut s,
            "command.batch",
            json!({"steps": [{"id": id, "params": {}}]}),
        );
        assert_eq!(e.code, ErrorCode::BadParams, "{id}");
        assert!(
            e.message.contains("cannot run inside an atomic batch"),
            "{id}: {}",
            e.message
        );
        assert_eq!(e.param.as_deref(), Some("steps.0.id"));
    }
    let e = err(
        &mut s,
        "command.batch",
        json!({"steps": [{"id": "element.ad_text", "params": {}}]}),
    );
    assert_eq!(e.code, ErrorCode::UnknownCommand);
    assert!(e.accepted.unwrap().contains(&"element.add_text".to_owned()));
}

/// #84: a file write is not rolled back, so an atomic batch refuses it before any step runs.
#[test]
fn atomic_batch_writes_no_file_before_a_failing_step() {
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("a.labely");
    let png = dir.path().join("a.png");
    let mut s = session_with_doc();
    add_text(&mut s, "keep");
    for (id, path) in [("doc.save", &saved), ("export.png", &png)] {
        let e = err(
            &mut s,
            "command.batch",
            json!({"steps": [
                {"id": id, "params": {"path": path}},
                {"id": "element.move", "params": {"id": 999, "x_mm": 1, "y_mm": 1}}
            ]}),
        );
        assert_eq!(e.code, ErrorCode::BadParams, "{id}");
        assert_eq!(e.param.as_deref(), Some("steps.0.id"));
        assert!(e.message.contains("nothing was changed"), "{}", e.message);
        assert!(!path.exists(), "{id} wrote {}", path.display());
    }
    assert!(s.is_dirty(None), "the document is still unsaved");

    // The same steps run in a non-atomic batch, and on their own.
    let r = ok(
        &mut s,
        "command.batch",
        json!({"atomic": false, "steps": [
            {"id": "doc.save", "params": {"path": saved}},
            {"id": "export.png", "params": {"path": png}}
        ]}),
    );
    assert_eq!(r["completed"], 2, "{r}");
    assert!(saved.is_file() && png.is_file());
}

/// Every command a rollback cannot take back is refused in an atomic batch. A new device
/// command, or a new edit that pushes no undo step, must declare a flag that refuses it
/// (`side_effects`, `standalone`) or be listed here: as changing session state only, or as
/// a device command that only reads (#172).
#[test]
fn commands_without_rollback_are_refused_in_atomic_batches() {
    use labely_core::CommandKind;
    const SESSION_ONLY: [&str; 3] = ["doc.activate", "template.new", "job.history_open"];
    for e in labely_core::Registry::builtin().entries() {
        let m = e.meta;
        let no_rollback =
            m.kind == CommandKind::Device || (m.kind == CommandKind::Edit && !m.undoable);
        let allowed = SESSION_ONLY.contains(&e.id) || READ_ONLY_DEVICE.contains(&e.id);
        if no_rollback && !allowed {
            assert!(m.refused_in_atomic(), "{} runs in an atomic batch", e.id);
        }
        if READ_ONLY_DEVICE.contains(&e.id) {
            assert!(!m.refused_in_atomic(), "{} is refused", e.id);
        }
    }
}

/// Device commands that only read, so an atomic batch runs them (#172).
const READ_ONLY_DEVICE: &[&str] = &[
    "device.list",
    "device.models",
    "device.status",
    "paper.detect",
    "device.settings",
];

/// A batch reads the model list and the connected printer and uses the results in later
/// steps, and stays atomic (#172).
#[test]
fn read_only_device_commands_run_in_atomic_batches() {
    let mut kit = labely_testkit::test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "device.connect",
        json!({"address": labely_testkit::FAKE_ADDRESS}),
    );
    let r = ok(
        s,
        "command.batch",
        json!({"steps": [
            {"id": "device.list", "params": {}},
            {"id": "device.models", "params": {}},
            {"id": "doc.new", "params": {"width_mm": 40, "height_mm": 20, "printer_model": "$0.devices.0.model.id"}},
            {"id": "device.status", "params": {"address": "$0.devices.0.address"}},
            {"id": "device.settings", "params": {}},
            {"id": "paper.detect", "params": {}},
            {"id": "doc.get", "params": {}}
        ]}),
    );
    assert_eq!(r["completed"], 7, "{r}");
    assert_eq!(r["failed"], 0);

    // A read that fails rolls the batch back like any other failing step.
    let before = ok(s, "doc.list", json!({}));
    let e = err(
        s,
        "command.batch",
        json!({"steps": [
            {"id": "doc.new", "params": {"width_mm": 30, "height_mm": 15}},
            {"id": "device.status", "params": {"address": "ble:nope"}}
        ]}),
    );
    assert_eq!(e.code, ErrorCode::DeviceUnavailable, "{}", e.message);
    assert_eq!(ok(s, "doc.list", json!({})), before);
}

/// The capability flags of every command (#114). The print gate, the atomic-batch refusal
/// and the detached run all read these flags, so this table is the policy. A new command
/// must be added here: to `PLAIN` when it declares no flag, else to every flag it declares.
#[test]
fn capability_flags_are_pinned() {
    use std::collections::BTreeSet;

    use labely_core::CommandKind;

    const NEEDS_PRINT: &[&str] = &["device.calibrate", "print.submit"];
    const TOUCHES_DEVICE: &[&str] = &[
        "device.scan",
        "device.list",
        "device.models",
        "device.connect",
        "device.disconnect",
        "device.status",
        "paper.detect",
        "device.calibrate",
        "device.settings",
        "device.set_settings",
        "print.submit",
        "job.wait",
        "job.cancel",
        "job.pause",
        "job.resume",
        "job.clear",
    ];
    const HAS_SIDE_EFFECTS: &[&str] = &[
        "doc.save",
        "template.save",
        "export.png",
        "export.pdf",
        "template.delete",
        "template.move",
        "template.duplicate",
        "template.folder",
        "paper.add",
        "paper.delete",
        "paper.link",
        "paper.unlink",
        "job.history_delete",
        "job.history_clear",
    ];
    const STANDALONE: &[&str] = &[
        "command.batch",
        "doc.open",
        "doc.open_link",
        "doc.close",
        "history.undo",
        "history.redo",
        "history.journal",
    ];
    const READ_ONLY: &[&str] = READ_ONLY_DEVICE;
    const DETACHED: &[&str] = &[
        "device.scan",
        "device.connect",
        "device.disconnect",
        "device.status",
        "paper.detect",
        "device.calibrate",
        "device.settings",
        "device.set_settings",
        "print.submit",
        "job.wait",
    ];
    /// Commands without any flag: a failed atomic batch takes them back in full.
    const PLAIN: &[&str] = &[
        "command.list",
        "gs1.parse",
        "gs1.build",
        "qr.parse",
        "qr.build",
        "pdf.page",
        "element.add_pdf_page",
        "doc.new",
        "doc.share_link",
        "doc.list",
        "doc.activate",
        "template.new",
        "template.list",
        "doc.get",
        "doc.set_label",
        "doc.rotate_label",
        "paper.list",
        "paper.apply",
        "doc.check",
        "element.add_text",
        "element.add_barcode",
        "element.add_code2d",
        "element.add_image",
        "element.add_rect",
        "element.add_ellipse",
        "element.add_line",
        "element.add_table",
        "element.add_icon",
        "element.add_border",
        "element.table_edit",
        "icon.list",
        "font.list",
        "font.add",
        "code.decode",
        "element.set_props",
        "element.move",
        "element.resize",
        "element.rotate",
        "element.delete",
        "element.duplicate",
        "element.mirror",
        "element.paste",
        "element.reorder",
        "element.align",
        "element.distribute",
        "element.group",
        "element.ungroup",
        "element.lock",
        "selection.set",
        "selection.get",
        "variable.set",
        "data.attach_csv",
        "data.attach_xlsx",
        "data.attach_vcard",
        "data.attach_images",
        "data.detach",
        "data.get",
        "data.bind",
        "data.preview_record",
        "data.find_record",
        "data.set_serial",
        "data.remove_serial",
        "render.preview",
        "job.list",
        "job.get",
        "job.history",
        "job.history_open",
    ];

    fn set(ids: &[&'static str]) -> BTreeSet<&'static str> {
        ids.iter().copied().collect()
    }
    let entries = labely_core::Registry::builtin().entries();
    let with = |flag: fn(&labely_core::CommandMeta) -> bool| -> BTreeSet<&'static str> {
        entries
            .iter()
            .filter(|e| flag(&e.meta))
            .map(|e| e.id)
            .collect()
    };
    assert_eq!(with(|m| m.needs_print), set(NEEDS_PRINT), "needs_print");
    assert_eq!(
        with(|m| m.touches_device),
        set(TOUCHES_DEVICE),
        "touches_device"
    );
    assert_eq!(
        with(|m| m.has_side_effects),
        set(HAS_SIDE_EFFECTS),
        "has_side_effects"
    );
    assert_eq!(with(|m| m.read_only), set(READ_ONLY), "read_only");
    assert_eq!(with(|m| m.standalone), set(STANDALONE), "standalone");
    assert_eq!(with(|m| m.detached), set(DETACHED), "detached");
    assert_eq!(
        with(|m| {
            !(m.needs_print || m.touches_device || m.has_side_effects || m.standalone || m.detached)
        }),
        set(PLAIN),
        "commands without a flag: add a new command to PLAIN or to its flags"
    );

    // What the frontends derive from the flags.
    let refused: BTreeSet<_> = [TOUCHES_DEVICE, HAS_SIDE_EFFECTS, STANDALONE]
        .concat()
        .into_iter()
        .filter(|id| !READ_ONLY.contains(id))
        .collect();
    assert_eq!(
        with(|m| m.refused_in_atomic()),
        refused,
        "refused_in_atomic"
    );
    for e in entries {
        let m = e.meta;
        assert_eq!(
            m.touches_device,
            m.kind == CommandKind::Device,
            "{}: touches_device follows the kind",
            e.id
        );
        assert!(!m.needs_print || m.touches_device, "{}", e.id);
        assert!(!m.detached || m.touches_device, "{}", e.id);
        // A query only reads: a command that writes a file or a library is not one (#173).
        assert!(
            !(m.kind == CommandKind::Query && m.has_side_effects),
            "{}: a query has side effects",
            e.id
        );
        // Only a device command is read-only by flag, and never one that feeds paper.
        assert!(!m.read_only || m.touches_device, "{}", e.id);
        assert!(!m.read_only || !m.needs_print, "{}", e.id);
    }
}

#[test]
fn non_atomic_keeps_successes_and_reports_failures() {
    let mut s = session_with_doc();
    let r = ok(
        &mut s,
        "command.batch",
        json!({"atomic": false, "stop_on_error": false, "steps": [
            {"id": "element.add_text", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 20, "height_mm": 5, "text": "x"}},
            {"id": "element.move", "params": {"id": 42, "x_mm": 0, "y_mm": 0}},
            {"id": "element.move", "params": {"id": "$1.id", "x_mm": 0, "y_mm": 0}},
            {"id": "doc.get", "params": {"terse": true}}
        ]}),
    );
    assert_eq!(r["completed"], 2);
    assert_eq!(r["failed"], 2);
    assert_eq!(r["results"][1]["error"]["code"], "not_found");
    assert!(
        r["results"][2]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("step 1 failed")
    );
    assert!(r["results"][3].get("result").is_none() || r["results"][3]["result"].is_null());
    assert_eq!(elements(&s).len(), 1);
    // Each successful edit is its own undo step.
    ok(&mut s, "history.undo", json!({}));
    assert!(!s.can_undo(None));
}

#[test]
fn terse_batch_and_limits() {
    let mut s = session_with_doc();
    let env = s.execute(
        "command.batch",
        json!({"terse": true, "steps": [
            {"id": "element.add_rect", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 2, "height_mm": 2}}
        ]}),
    );
    assert!(env.ok);
    assert_eq!(env.created.len(), 1);
    let r = env.result.unwrap();
    assert!(r["results"][0].get("result").is_none());

    let steps: Vec<_> = (0..129)
        .map(|_| json!({"id": "doc.get", "params": {}}))
        .collect();
    let e = err(&mut s, "command.batch", json!({"steps": steps}));
    assert!(e.message.contains("limit of 128"));
    let e = err(&mut s, "command.batch", json!({"steps": []}));
    assert_eq!(e.param.as_deref(), Some("steps"));
}

#[test]
fn batch_steps_are_journaled_individually() {
    let mut s = session_with_doc();
    let n = s.journal().len();
    ok(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "element.add_rect", "params": {"x_mm": 1, "y_mm": 1, "width_mm": 2, "height_mm": 2}},
            {"id": "element.move", "params": {"id": "$0.id", "x_mm": 3, "y_mm": 3}}
        ]}),
    );
    let j = &s.journal()[n..];
    assert_eq!(j.len(), 2);
    assert_eq!(j[1].id, "element.move");
    assert_eq!(j[1].params["id"], 1, "refs are journaled resolved");
}
