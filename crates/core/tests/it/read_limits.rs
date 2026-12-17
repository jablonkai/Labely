//! Commands refuse files and base64 over their limits, and files that are no regular file,
//! without reading them (#267).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use labely_core::ErrorCode;
use labely_core::commands::element::{MAX_IMAGE_BYTES, sha256_hex};
use labely_core::file::MAX_DOCUMENT_BYTES;
use labely_core::services::MAX_PDF_BYTES;
use serde_json::{Value, json};

use crate::{elements, err, ok, session_with_doc};

const MIB: usize = 1024 * 1024;

/// Every command that reads a file, with its limit in bytes.
fn readers(path: &str) -> Vec<(&'static str, Value, usize)> {
    let framed = json!({"path": path, "x_mm": 0, "y_mm": 0, "width_mm": 5, "height_mm": 5});
    vec![
        ("element.add_image", framed, MAX_IMAGE_BYTES),
        (
            "data.attach_images",
            json!({"paths": [path]}),
            MAX_IMAGE_BYTES,
        ),
        ("code.decode", json!({"path": path}), 5 * MIB),
        ("pdf.page", json!({"path": path}), MAX_PDF_BYTES),
        ("doc.open", json!({"path": path}), MAX_DOCUMENT_BYTES),
        ("data.attach_csv", json!({"path": path}), 32 * MIB),
        ("font.add", json!({"path": path}), 64 * MIB),
    ]
}

#[test]
fn files_over_the_limit_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big");
    let mut s = session_with_doc();
    for (id, params, max) in readers(path.to_str().unwrap()) {
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(max as u64 + 1).unwrap();
        let e = err(&mut s, id, params);
        assert_eq!(e.code, ErrorCode::BadParams, "{id}");
        let limit = format!("larger than {} MiB", max / MIB);
        assert!(e.message.contains(&limit), "{id}: {}", e.message);
        assert!(e.param.is_some(), "{id}");
    }
}

/// Opening a pipe without a writer blocks, so it has to be refused before that.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&path).status();
    assert!(made.unwrap().success());
    for (id, params, _) in readers(path.to_str().unwrap()) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(err(&mut session_with_doc(), id, params));
        });
        let e = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(e.code, ErrorCode::BadParams, "{id}");
        assert!(
            e.message.contains("not a regular file"),
            "{id}: {}",
            e.message
        );
    }
}

/// The text is not valid base64, which only decoding it would tell.
#[test]
fn base64_over_the_limit_is_refused_undecoded() {
    let mut s = session_with_doc();
    for (id, params, max) in readers("") {
        let mut params = params;
        if !matches!(id, "element.add_image" | "code.decode" | "pdf.page") {
            continue;
        }
        let map = params.as_object_mut().unwrap();
        map.remove("path");
        map.insert("data_base64".into(), "!".repeat(max / 3 * 4 + 8).into());
        let e = err(&mut s, id, params);
        let limit = format!("larger than {} MiB", max / MIB);
        assert!(e.message.contains(&limit), "{id}: {}", e.message);
        assert_eq!(e.param.as_deref(), Some("data_base64"), "{id}");
    }
}

#[test]
fn paste_refuses_an_asset_over_the_image_limit() {
    let mut s = session_with_doc();
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(MAX_IMAGE_BYTES, 0);
    let mut paste = |bytes: &[u8]| {
        let key = sha256_hex(bytes);
        let element = json!({
            "id": 1, "type": "image", "asset": key,
            "x_mm": 0.0, "y_mm": 0.0, "width_mm": 5.0, "height_mm": 5.0,
        });
        let asset = json!({"mime": "image/png", "data_base64": STANDARD.encode(bytes)});
        let params = json!({"elements": [element], "assets": {key: asset}});
        s.execute("element.paste", params)
    };
    let at_limit = paste(&bytes);
    assert!(at_limit.ok, "{:?}", at_limit.error);
    bytes.push(0);
    let e = paste(&bytes).error.unwrap();
    assert_eq!(e.code, ErrorCode::BadParams);
    assert_eq!(e.param.as_deref(), Some("assets"));
    assert!(e.message.contains("is larger than"), "{}", e.message);

    assert_eq!(elements(&s).len(), 1);
    assert_eq!(s.doc(None).unwrap().assets.len(), 1);
    ok(&mut s, "history.undo", json!({}));
    assert!(elements(&s).is_empty());
}
