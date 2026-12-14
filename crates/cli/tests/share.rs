//! `labely share` and `labely open-link` (issue #221, ADR-0057).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const TEMPLATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/templates/jar.labely");

fn labely(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_labely"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run labely")
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "labely failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn share_prints_a_link_and_a_readable_qr_code_and_open_link_saves_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let url = stdout(&labely(dir.path(), &["share", TEMPLATE, "--qr", "q.png"]));
    let url = url.trim();
    assert!(url.starts_with("labely://open#v1."), "{url}");

    // The QR code reads back as the link with Labely's own decoder.
    let out = labely(
        dir.path(),
        &[
            "--json",
            "run",
            "--cmd",
            "code.decode",
            "--params",
            r#"{"path":"q.png"}"#,
        ],
    );
    let env: Value = serde_json::from_str(&stdout(&out)).unwrap();
    let codes = env["result"]["codes"].as_array().unwrap();
    assert!(codes.iter().any(|c| c["text"] == url), "{env}");

    stdout(&labely(dir.path(), &["open-link", url, "-o", "jar.labely"]));
    let saved: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("jar.labely")).unwrap()).unwrap();
    let original: Value = serde_json::from_slice(&std::fs::read(TEMPLATE).unwrap()).unwrap();
    assert_eq!(saved, original);
}

#[test]
fn open_link_refuses_a_damaged_link() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = labely(
        dir.path(),
        &["open-link", "labely://open#v1.AAAA", "-o", "x.labely"],
    );
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("doc.open_link"), "{err}");
    assert!(!dir.path().join("x.labely").exists());
}
