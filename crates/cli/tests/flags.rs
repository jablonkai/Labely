//! Flags that must not be ignored without a word (issue #285).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::{Command, Output};

use serde_json::Value;

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/name-badge.labely"
);

fn labely(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_labely"))
        .args(args)
        .output()
        .expect("run labely")
}

#[test]
fn a_png_export_refuses_a_count_of_several() {
    let dir = tempfile::tempdir().expect("tempdir");
    let png = dir.path().join("out.png");
    let png = png.to_str().expect("UTF-8 temp path");
    for count in ["0", "5"] {
        let out = labely(&["export", TEMPLATE, "-o", png, "--count", count]);
        assert!(!out.status.success(), "--count {count}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.contains("--count"), "{text}");
        assert!(!std::path::Path::new(png).exists());
    }
    // One label is what a PNG holds.
    let out = labely(&["export", TEMPLATE, "-o", png, "--count", "1"]);
    assert!(out.status.success());
    let pdf = dir.path().join("out.pdf");
    let pdf = pdf.to_str().expect("UTF-8 temp path");
    let out = labely(&["--json", "export", TEMPLATE, "-o", pdf, "--count", "5"]);
    let env: Value = serde_json::from_slice(&out.stdout).expect("JSON envelope");
    assert_eq!(env["result"]["pages"], 5, "{env}");
}

#[test]
fn models_prints_json_when_asked() {
    let out = labely(&["models", "--json"]);
    assert!(out.status.success());
    let env: Value = serde_json::from_slice(&out.stdout).expect("JSON envelope");
    assert_eq!(env["ok"], true);
    let models = env["result"]["models"].as_array().expect("models");
    let text = String::from_utf8(labely(&["models"]).stdout).expect("UTF-8");
    assert_eq!(models.len(), text.lines().count());
    assert!(models.iter().any(|m| m["id"] == "generic.zpl_203"));
}
