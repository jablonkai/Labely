//! `--data -` reads CSV from stdin.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/name-badge.labely"
);

/// Run `labely --json <args>` with `stdin` piped in; return the parsed envelope.
fn labely(args: &[&str], stdin: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_labely"))
        .arg("--json")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn labely");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait labely");
    assert!(
        out.status.success(),
        "labely failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("JSON envelope")
}

fn path_str(p: &Path) -> &str {
    p.to_str().expect("UTF-8 temp path")
}

#[test]
fn export_pdf_reads_csv_from_stdin() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("out.pdf");
    let env = labely(
        &["export", TEMPLATE, "-o", path_str(&pdf), "--data", "-"],
        "name,role\nAda,Eng\nBob,Ops\nCy,QA\n",
    );
    assert_eq!(env["result"]["pages"], 3, "{env}");
    assert!(pdf.is_file());
}

/// `--sheet` and its flags become the `sheet` of `export.pdf` (issue #216).
#[test]
fn export_pdf_lays_labels_out_on_a_sheet() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("sheet.pdf");
    let env = labely(
        &[
            "export",
            TEMPLATE,
            "-o",
            path_str(&pdf),
            "--data",
            "-",
            "--sheet",
            "letter",
            "--rows",
            "2",
            "--cols",
            "1",
            "--margin-top",
            "12.5",
            "--margin-left",
            "10",
            "--gap-y",
            "3",
            "--start",
            "2",
        ],
        "name,role\nAda,Eng\nBob,Ops\nCy,QA\n",
    );
    let r = &env["result"];
    // Three labels from the second cell of a sheet of two: two sheets.
    assert_eq!(
        (r["labels"].as_u64(), r["pages"].as_u64()),
        (Some(3), Some(2)),
        "{env}"
    );
    let sheet = &r["sheet"];
    assert_eq!(
        (sheet["rows"].as_u64(), sheet["columns"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(
        (sheet["margin_top_mm"].as_f64(), sheet["gap_y_mm"].as_f64()),
        (Some(12.5), Some(3.0))
    );
    assert_eq!(sheet["start"], 2);
    let text = String::from_utf8_lossy(&std::fs::read(&pdf).expect("pdf")).into_owned();
    assert_eq!(text.matches("/MediaBox [0 0 612.000 792.000]").count(), 2);

    // A grid that does not fit is refused, and a sheet needs a PDF.
    let fail = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_labely"))
            .arg("--json")
            .args(args)
            .output()
            .expect("run labely");
        assert!(!out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    let big = dir.path().join("big.pdf");
    let e = fail(&[
        "export",
        TEMPLATE,
        "-o",
        path_str(&big),
        "--sheet",
        "a4",
        "--columns",
        "40",
    ]);
    assert!(e.contains("sheet.columns"), "{e}");
    assert!(!big.exists());
    let e = fail(&[
        "export",
        TEMPLATE,
        "-o",
        path_str(&dir.path().join("a.png")),
        "--sheet",
        "a4",
    ]);
    assert!(e.contains("--sheet is for PDF"), "{e}");
    fail(&["export", TEMPLATE, "-o", path_str(&big), "--rows", "2"]);
}

#[test]
fn print_reads_csv_from_stdin() {
    let dir = tempfile::tempdir().expect("tempdir");
    let printer = format!("fake:{}", path_str(dir.path()));
    let env = labely(
        &["print", TEMPLATE, "-p", &printer, "--data", "-"],
        "name\nAda\nBob\n",
    );
    assert_eq!(env["result"]["labels"], 2, "{env}");
    assert_eq!(env["result"]["state"], "done", "{env}");
}
