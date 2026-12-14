//! `gs1.parse`, `gs1.build` and the `gs1_data` rule of `doc.check` (ADR-0056).

use labely_core::ErrorCode;
use serde_json::json;

use crate::{err, ok, session_with_doc};

#[test]
fn parse_splits_fields_and_names_problems() {
    let mut s = labely_testkit::test_session();
    let r = ok(
        &mut s,
        "gs1.parse",
        json!({"data": "(01)09501101530003(3103)001250(10)LOT7"}),
    );
    assert_eq!(r["ok"], true);
    assert_eq!(r["fields"][1]["ai"], "3103");
    assert_eq!(r["fields"][1]["title"], "Net weight (kg)");
    assert_eq!(r["problems"], json!([]));

    let r = ok(
        &mut s,
        "gs1.parse",
        json!({"data": "0109501101530004\u{1d}7003x"}),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["data"], "(01)09501101530004(7003)x");
    assert_eq!(
        r["problems"],
        json!([
            {"ai": "01", "kind": "check_digit", "expected": "3",
             "message": "AI (01) check digit should be 3, not 4"},
            {"ai": "7003", "kind": "unknown_ai",
             "message": "AI (7003) is not in Labely's AI table; only its characters were checked"},
        ])
    );
    assert!(r["fields"][1].get("title").is_none());

    let r = ok(&mut s, "gs1.parse", json!({"data": "(1A)x"}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["fields"], json!([]));
    assert_eq!(r["problems"][0]["kind"], "syntax");
}

#[test]
fn build_escapes_and_checks() {
    let mut s = labely_testkit::test_session();
    let r = ok(
        &mut s,
        "gs1.build",
        json!({"fields": [
            {"ai": "01", "value": "09501101530003"},
            {"ai": "17", "value": "251301"},
            {"ai": "10", "value": "A(1)"},
        ]}),
    );
    assert_eq!(r["data"], "(01)09501101530003(17)251301(10)A\\(1\\)");
    assert_eq!(r["ok"], false);
    assert_eq!(r["problems"][0]["ai"], "17");
    assert_eq!(r["problems"][0]["kind"], "date");
    assert_eq!(r["fields"][2]["value"], "A(1)");

    let e = err(&mut s, "gs1.build", json!({"fields": []}));
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(
        &mut s,
        "gs1.build",
        json!({"fields": [{"ai": "1", "value": "x"}]}),
    );
    assert_eq!(e.param.as_deref(), Some("fields[0].ai"));
}

#[test]
fn doc_check_reports_gs1_rules_per_ai() {
    let mut s = session_with_doc();
    let code = ok(
        &mut s,
        "element.add_code2d",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 20, "height_mm": 20,
            "symbology": "gs1_qr", "data": "(01)09501101530003(10)LOT 7(7003)x"}),
    )["id"]
        .as_u64()
        .unwrap();
    // A plain QR with the same text is not GS1 data.
    ok(
        &mut s,
        "element.add_code2d",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 10, "height_mm": 10,
            "symbology": "qr", "data": "(01)1"}),
    );
    let r = ok(&mut s, "doc.check", json!({}));
    let gs1: Vec<(String, String, u64)> = r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["rule"] == "gs1_data")
        .map(|i| {
            (
                i["severity"].as_str().unwrap().to_owned(),
                i["detail"].as_str().unwrap().to_owned(),
                i["element_id"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        gs1,
        vec![
            (
                "error".to_owned(),
                "AI (10) contains ` `, which is outside the GS1 character set".to_owned(),
                code
            ),
            (
                "warning".to_owned(),
                "AI (7003) is not in Labely's AI table; only its characters were checked"
                    .to_owned(),
                code
            ),
        ]
    );
    assert_eq!(r["ok"], false);
}

/// The batch example in docs/agents/batch-examples.md: the built data feeds the next step.
#[test]
fn built_data_feeds_a_batch_step() {
    let mut s = session_with_doc();
    let r = ok(
        &mut s,
        "command.batch",
        json!({"steps": [
            {"id": "gs1.build", "params": {"fields": [
                {"ai": "01", "value": "09501101530003"}, {"ai": "17", "value": "271231"},
                {"ai": "10", "value": "LOT7"}]}},
            {"id": "element.add_code2d", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 16,
                "height_mm": 16, "data": "$0.data", "symbology": "gs1_data_matrix"}}
        ]}),
    );
    assert_eq!(r["failed"], 0, "{r}");
    let doc = ok(&mut s, "doc.get", json!({}));
    let e = doc["document"]["pages"][0]["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["symbology"] == "gs1_data_matrix")
        .cloned()
        .unwrap();
    assert_eq!(e["data"], "(01)09501101530003(17)271231(10)LOT7");
}
