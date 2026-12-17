//! `labely mcp --headless`: what its file policy refuses (ADR-0012).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// Issue #265: below its root an agent gets no hidden files and not Labely's own data.
#[test]
fn headless_refuses_hidden_files_and_app_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for sub in [".ssh", "data"] {
        std::fs::create_dir(root.join(sub)).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_labely"))
        .args(["mcp", "--headless", "--root"])
        .arg(&root)
        .env("LABELY_DATA_DIR", root.join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |v: Value| writeln!(input, "{v}").unwrap();
    let mut answer = |id: u64| {
        output
            .by_ref()
            .map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap())
            .find(|v| v["id"] == id)
            .unwrap()
    };
    send(
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}}),
    );
    answer(1);
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let mut id = 1;
    let mut call = |name: &str, args: Value| {
        id += 1;
        send(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args}}));
        answer(id)["result"]["structuredContent"].clone()
    };
    call("document_new", json!({"width_mm": 30, "height_mm": 15}));
    let mut save = |rel: &str| call("document_save", json!({ "path": root.join(rel) }));
    assert_eq!(save("a.labely")["ok"], true);
    for rel in [".ssh/authorized_keys", ".zshrc", "data/studio.json"] {
        assert_eq!(save(rel)["error"]["code"], "forbidden", "{rel}");
    }
    // The template library in the same directory is reached by name.
    let saved = call(
        "command_run",
        json!({"id": "template.save", "params": {"name": "Jar"}}),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    drop(call);
    drop(input);
    child.wait().unwrap();
}
