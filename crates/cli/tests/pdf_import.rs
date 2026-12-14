//! PDF page import through `labely run` (issue #217, ADR-0053).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

use serde_json::{Value, json};

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/name-badge.labely"
);

/// Run `labely --json <args>`; return the parsed envelope, whether it succeeded or not.
fn labely(args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_labely"))
        .arg("--json")
        .args(args)
        .output()
        .expect("run labely");
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("no JSON envelope: {}", String::from_utf8_lossy(&out.stderr)))
}

fn run_cmd(file: &str, id: &str, params: &Value, extra: &[&str]) -> Value {
    let params = params.to_string();
    let mut args = vec!["run", file, "--cmd", id, "--params", &params];
    args.extend_from_slice(extra);
    labely(&args)
}

/// Whether some object in `v` is an image element with this id.
#[cfg(feature = "pdf")]
fn has_image(v: &Value, id: &Value) -> bool {
    match v {
        Value::Object(m) => {
            (m.get("type") == Some(&json!("image")) && m.get("id") == Some(id))
                || m.values().any(|x| has_image(x, id))
        }
        Value::Array(a) => a.iter().any(|x| has_image(x, id)),
        _ => false,
    }
}

#[cfg(feature = "pdf")]
#[test]
fn run_imports_a_cropped_pdf_page_and_saves_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("badge.pdf");
    let pdf = pdf.to_str().expect("UTF-8 temp path");
    let env = labely(&["export", TEMPLATE, "-o", pdf]);
    assert_eq!(env["result"]["pages"], 1, "{env}");

    let env = run_cmd(
        TEMPLATE,
        "pdf.page",
        &json!({"path": pdf, "max_px": 0}),
        &[],
    );
    assert_eq!(env["result"]["pages"], 1, "{env}");
    let (w, h) = (
        env["result"]["page_width_mm"].as_f64().unwrap(),
        env["result"]["page_height_mm"].as_f64().unwrap(),
    );

    let saved = dir.path().join("out.labely");
    let saved_str = saved.to_str().expect("UTF-8 temp path");
    let crop = json!({"left": 0.0, "top": 0.0, "right": 0.5, "bottom": 1.0});
    let env = run_cmd(
        TEMPLATE,
        "element.add_pdf_page",
        &json!({"path": pdf, "crop": crop}),
        &["--save", saved_str],
    );
    assert_eq!(env["ok"], true, "{env}");
    let r = &env["result"];
    // The left half of the page at its true size: it fits the label it came from.
    assert!(
        (r["width_mm"].as_f64().unwrap() - w / 2.0).abs() < 0.05,
        "{r}"
    );
    assert!((r["height_mm"].as_f64().unwrap() - h).abs() < 0.05, "{r}");

    let doc: Value = serde_json::from_slice(&std::fs::read(&saved).expect("saved")).unwrap();
    assert!(
        has_image(&doc, &r["id"]),
        "the saved document has the image {}",
        r["id"]
    );
}

#[cfg(feature = "pdf")]
#[test]
fn run_reports_a_broken_pdf() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("broken.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\nnot a PDF").expect("write");
    let env = run_cmd(TEMPLATE, "element.add_pdf_page", &json!({"path": pdf}), &[]);
    assert_eq!(env["ok"], false, "{env}");
    assert_eq!(env["error"]["code"], "bad_params", "{env}");
    assert_eq!(env["error"]["param"], "path", "{env}");
}

/// Built without the `pdf` feature, both commands say so.
#[cfg(not(feature = "pdf"))]
#[test]
fn run_without_the_pdf_feature_answers_disabled() {
    let env = run_cmd(
        TEMPLATE,
        "pdf.page",
        &json!({"data_base64": "JVBERi0xLjcK"}),
        &[],
    );
    assert_eq!(env["error"]["code"], "disabled", "{env}");
}
