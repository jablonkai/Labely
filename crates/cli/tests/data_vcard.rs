//! `--data contacts.vcf` attaches a vCard file with `data.attach_vcard` (issue #219).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

use serde_json::Value;

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/contact-address.labely"
);

const CONTACTS: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada Lovelace\r\n\
ADR;TYPE=home:;;12 Sample Street;London;;N1 1AA;UK\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Bob\r\nORG:Example Ltd\r\nEND:VCARD\r\n";

#[test]
fn export_pdf_takes_a_vcard_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vcf = dir.path().join("friends.VCF");
    std::fs::write(&vcf, CONTACTS).expect("write vcf");
    let pdf = dir.path().join("out.pdf");
    let out = Command::new(env!("CARGO_BIN_EXE_labely"))
        .current_dir(dir.path())
        .args(["--json", "export", TEMPLATE, "-o"])
        .arg(&pdf)
        .arg("--data")
        .arg(&vcf)
        .output()
        .expect("run labely");
    assert!(
        out.status.success(),
        "labely failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let env: Value = serde_json::from_slice(&out.stdout).expect("JSON envelope");
    assert_eq!(env["result"]["pages"], 2, "{env}");
    assert!(pdf.is_file());
}
