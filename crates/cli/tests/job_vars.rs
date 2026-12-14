//! `--var name=value` on `labely export` and `labely print` (issue #212).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/name-badge.labely"
);

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_labely"))
        .arg("--json")
        .args(args)
        .output()
        .expect("run labely")
}

/// Run `labely --json <args>`; return the parsed envelope.
fn labely(args: &[&str]) -> Value {
    let out = run(args);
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

/// The name badge with its name bound to `{{who}}`, a variable asked at print.
fn document(dir: &Path) -> PathBuf {
    let text = std::fs::read_to_string(TEMPLATE)
        .expect("template")
        .replace("\"Alex Example\"", "\"{{who}}\"");
    let mut doc: Value = serde_json::from_str(&text).expect("template JSON");
    doc["variables"] = serde_json::json!({"who": "Alex Example"});
    doc["ask_at_print"] = serde_json::json!({"who": {"label": "Name"}});
    let path = dir.join("badge.labely");
    std::fs::write(&path, serde_json::to_string_pretty(&doc).expect("JSON")).expect("write");
    path
}

#[test]
fn export_takes_variable_values_and_leaves_the_file_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = document(dir.path());
    let before = std::fs::read(&doc).expect("read");
    let export = |name: &str, vars: &[&str]| -> Vec<u8> {
        let out = dir.path().join(name);
        let mut args = vec!["export", path_str(&doc), "-o", path_str(&out)];
        for v in vars {
            args.extend(["--var", v]);
        }
        let env = labely(&args);
        assert_eq!(env["warnings"], serde_json::json!([]), "{env}");
        std::fs::read(&out).expect("exported file")
    };
    let default = export("default.png", &[]);
    assert_eq!(
        default,
        std::fs::read({
            let out = dir.path().join("template.png");
            labely(&["export", TEMPLATE, "-o", path_str(&out)]);
            out
        })
        .expect("template export"),
        "the document's own value is the default"
    );
    let same = export("same.png", &["who=Alex Example"]);
    assert_eq!(same, default);
    let other = export("other.png", &["who=Grace Hopper"]);
    assert_ne!(other, default, "the value reached the label");
    // A later flag wins, and the value may hold `=`.
    assert_eq!(export("last.png", &["who=x", "who=Grace Hopper"]), other);
    assert_ne!(export("eq.png", &["who=a=b"]), default);
    // PDF takes them too.
    let pdf = dir.path().join("out.pdf");
    let env = labely(&[
        "export",
        path_str(&doc),
        "-o",
        path_str(&pdf),
        "--var",
        "who=Grace Hopper",
    ]);
    assert_eq!(env["result"]["pages"], 1, "{env}");
    assert_eq!(std::fs::read(&doc).expect("read"), before);
}

#[test]
fn print_takes_variable_values() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = document(dir.path());
    let before = std::fs::read(&doc).expect("read");
    // Print into a spool directory of its own; return the page the fake printer got.
    let print = |name: &str, vars: &[&str]| -> Vec<u8> {
        let spool = dir.path().join(name);
        std::fs::create_dir(&spool).expect("spool dir");
        let printer = format!("fake:{}", path_str(&spool));
        let mut args = vec!["print", path_str(&doc), "-p", &printer];
        for v in vars {
            args.extend(["--var", v]);
        }
        let env = labely(&args);
        assert_eq!(env["result"]["state"], "done", "{env}");
        assert_eq!(env["warnings"], serde_json::json!([]), "{env}");
        std::fs::read(spool.join("job-0001").join("page-01.png")).expect("printed page")
    };
    let default = print("default", &[]);
    assert_eq!(print("same", &["who=Alex Example"]), default);
    assert_ne!(print("other", &["who=Grace Hopper"]), default);
    assert_eq!(std::fs::read(&doc).expect("read"), before);
}

#[test]
fn a_var_without_a_name_or_value_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = document(dir.path());
    let out = dir.path().join("out.png");
    for bad in ["who", "=x"] {
        let o = run(&["export", path_str(&doc), "-o", path_str(&out), "--var", bad]);
        assert!(!o.status.success(), "`--var {bad}` was accepted");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("NAME=VALUE"),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    assert!(!out.exists());
}
