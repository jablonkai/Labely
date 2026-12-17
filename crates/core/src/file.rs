//! `.labely` load/save: pretty JSON with a `format_version` gate. Opening also reads
//! NiimBlue exports ([`niimblue`]) and ZPL labels ([`zpl`]).

pub mod niimblue;
pub mod zpl;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

use crate::commands::doc::validate_label;
use crate::commands::element::{clamp_element, validate_element};
use crate::document::{Document, FORMAT_VERSION};
use crate::read::{ReadError, read_bounded};

/// File extension of the native format.
pub const EXTENSION: &str = "labely";

/// Largest document file read or saved, embedded images included.
pub const MAX_DOCUMENT_BYTES: usize = 256 * 1024 * 1024;

/// Most memory the values of a document may take while it is parsed, by the estimate of
/// [`check_values`]. The largest data source (10,000 rows of 256 cells) takes 320 MiB of it
/// and 10,000 elements about 60 MiB.
const MAX_VALUE_BYTES: usize = 1024 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is larger than {} MiB, the most a document file may hold", MAX_DOCUMENT_BYTES / 1024 / 1024)]
    TooLarge { path: PathBuf },
    #[error("the document holds too many values to open: elements, table cells or data cells")]
    TooManyValues,
    #[error("not a valid .labely document: {0}")]
    Parse(String),
    #[error("not a valid NiimBlue label: {0}")]
    NiimBlue(String),
    #[error("not a valid ZPL label: {0}")]
    Zpl(String),
    #[error(
        "document format_version {found} is newer than this Labely supports ({supported}); upgrade Labely to open it"
    )]
    TooNew { found: u64, supported: u32 },
}

/// Parse a `.labely` JSON string.
pub fn from_json(text: &str) -> Result<Document, FileError> {
    from_value(parse(text.as_bytes())?)
}

fn from_value(v: Value) -> Result<Document, FileError> {
    let found = v
        .get("format_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| FileError::Parse("missing or invalid `format_version`".to_owned()))?;
    if found > u64::from(FORMAT_VERSION) {
        return Err(FileError::TooNew {
            found,
            supported: FORMAT_VERSION,
        });
    }
    let mut v = v;
    // v1 -> v2 only added optional fields (`data`, `serials`).
    if found < 2
        && let Some(m) = v.as_object_mut()
    {
        m.insert("format_version".to_owned(), Value::from(FORMAT_VERSION));
    }
    let mut doc: Document = serde_path_to_error::deserialize(v).map_err(|e| {
        let path = e.path().to_string();
        FileError::Parse(format!("at `{path}`: {}", e.into_inner()))
    })?;
    validate(&mut doc)?;
    Ok(doc)
}

/// Make a deserialized document satisfy what the commands assume: label and element values
/// within the validated limits, unique element ids, and `next_id` above every element and
/// group id. `next_id` is repaired and oversized props are lowered to their limits; anything
/// else is refused.
fn validate(doc: &mut Document) -> Result<(), FileError> {
    validate_label(&doc.label)
        .map_err(|e| FileError::Parse(format!("at `label`: {}", e.message)))?;
    let mut ids = HashSet::new();
    let mut max_id = 0u64;
    for (p, page) in doc.pages.iter_mut().enumerate() {
        for (i, e) in page.elements.iter_mut().enumerate() {
            let at = |m: &str| FileError::Parse(format!("at `pages[{p}].elements[{i}]`: {m}"));
            if !ids.insert(e.id) {
                return Err(at(&format!("duplicate element id {}", e.id.0)));
            }
            clamp_element(e);
            validate_element(e).map_err(|err| at(&err.message))?;
            max_id = max_id.max(e.id.0).max(e.group.unwrap_or(0));
        }
    }
    let above = max_id
        .checked_add(1)
        .ok_or_else(|| FileError::Parse(format!("element or group id {max_id} is too large")))?;
    doc.next_id = doc.next_id.max(above);
    Ok(())
}

/// Serialise to pretty JSON with a trailing newline.
pub fn to_json(doc: &Document) -> Result<String, FileError> {
    let mut s = serde_json::to_string_pretty(doc).map_err(|e| FileError::Parse(e.to_string()))?;
    s.push('\n');
    Ok(s)
}

pub fn load(path: &Path) -> Result<Document, FileError> {
    from_value(parse(&read(path)?)?)
}

fn read(path: &Path) -> Result<Vec<u8>, FileError> {
    read_bounded(path, MAX_DOCUMENT_BYTES).map_err(|e| match e {
        ReadError::Io(source) => FileError::Read {
            path: path.to_owned(),
            source,
        },
        ReadError::TooLarge => FileError::TooLarge {
            path: path.to_owned(),
        },
    })
}

fn parse(json: &[u8]) -> Result<Value, FileError> {
    check_values(json, MAX_VALUE_BYTES)?;
    serde_json::from_slice(json).map_err(|e| FileError::Parse(e.to_string()))
}

/// Refuse JSON whose values would take more than about `max` bytes of memory, not counting the
/// text of strings. `[0,0,…` and `{"":0},…` take far more memory than file.
fn check_values(json: &[u8], max: usize) -> Result<(), FileError> {
    let mut bytes = json.iter();
    let mut size = 0usize;
    while let Some(b) = bytes.next() {
        size += match b {
            // A value, in the spare room of a growing array too, and as parsed and as typed.
            b',' | b'[' => 128,
            // An object allocates room for 11 entries at once.
            b'{' => 640,
            // The key.
            b':' => 64,
            b'"' => {
                while let Some(b) = bytes.next() {
                    match b {
                        b'"' => break,
                        b'\\' => _ = bytes.next(),
                        _ => {}
                    }
                }
                0
            }
            _ => 0,
        };
        if size > max {
            return Err(FileError::TooManyValues);
        }
    }
    Ok(())
}

/// A document imported from another format and what did not come across.
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub doc: Document,
    pub warnings: Vec<String>,
}

/// A file opened by [`open`].
#[derive(Debug, Clone, PartialEq)]
pub enum Opened {
    Labely(Document),
    /// Imported from NiimBlue; it has no `.labely` file yet.
    NiimBlue(Import),
    /// Imported from ZPL; it has no `.labely` file yet.
    Zpl(Import),
}

/// Open a `.labely` document, or import a NiimBlue export or a ZPL label, told apart by
/// content. `dpi` converts imported dots to mm (default [`niimblue::DEFAULT_DPI`]).
pub fn open(path: &Path, dpi: Option<f64>) -> Result<Opened, FileError> {
    let bytes = read(path)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported");
    let dpi = dpi.unwrap_or(niimblue::DEFAULT_DPI);
    if zpl::detect(&bytes) {
        return zpl::import(&bytes, stem, dpi)
            .map(Opened::Zpl)
            .map_err(FileError::Zpl);
    }
    let v = parse(&bytes)?;
    if !niimblue::detect(&v) {
        return from_value(v).map(Opened::Labely);
    }
    niimblue::import(&v, stem, dpi)
        .map(Opened::NiimBlue)
        .map_err(FileError::NiimBlue)
}

/// Save; returns the number of bytes written. A document too large to open again is refused.
pub fn save(doc: &Document, path: &Path) -> Result<usize, FileError> {
    save_bounded(doc, path, MAX_DOCUMENT_BYTES, MAX_VALUE_BYTES)
}

fn save_bounded(
    doc: &Document,
    path: &Path,
    max: usize,
    max_values: usize,
) -> Result<usize, FileError> {
    let text = to_json(doc)?;
    if text.len() > max {
        return Err(FileError::TooLarge {
            path: path.to_owned(),
        });
    }
    check_values(text.as_bytes(), max_values)?;
    std::fs::write(path, &text).map_err(|source| FileError::Write {
        path: path.to_owned(),
        source,
    })?;
    Ok(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::LabelSpec;

    #[test]
    fn roundtrip_and_version_gate() {
        let d = Document::new("x", LabelSpec::default());
        let s = to_json(&d).unwrap();
        assert!(s.contains("\n  \"format_version\": 2"));
        assert_eq!(from_json(&s).unwrap(), d);
        let v1 = s.replace("\"format_version\": 2", "\"format_version\": 1");
        assert_eq!(from_json(&v1).unwrap(), d, "v1 migrates to v2");
        let newer = s.replace("\"format_version\": 2", "\"format_version\": 99");
        let e = from_json(&newer).unwrap_err();
        assert!(matches!(e, FileError::TooNew { found: 99, .. }), "{e}");
        assert!(e.to_string().contains("upgrade Labely"));
        assert!(matches!(from_json("{}"), Err(FileError::Parse(_))));
    }

    #[test]
    fn a_document_too_large_to_open_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.labely");
        std::fs::write(&path, "before").unwrap();
        let d = Document::new("x", LabelSpec::default());
        let len = to_json(&d).unwrap().len();
        let e = save_bounded(&d, &path, len - 1, MAX_VALUE_BYTES).unwrap_err();
        assert!(matches!(e, FileError::TooLarge { .. }), "{e}");
        let e = save_bounded(&d, &path, len, 1000).unwrap_err();
        assert!(matches!(e, FileError::TooManyValues), "{e}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "before");
        assert_eq!(save_bounded(&d, &path, len, MAX_VALUE_BYTES).unwrap(), len);
        assert_eq!(load(&path).unwrap(), d);
    }

    #[test]
    fn values_are_counted_outside_strings() {
        let fits = |json: &str, max| check_values(json.as_bytes(), max).is_ok();
        assert!(fits("[0,0,0]", 384) && !fits("[0,0,0]", 383));
        assert!(fits(r#"{"a":[]}"#, 832) && !fits(r#"{"a":[]}"#, 831));
        // Text does not count, also behind an escaped quote.
        assert!(fits(r#"["{[,:\"{[,:\\",0]"#, 256));
        assert!(!fits(r#"["{[,:\"{[,:\\",0]"#, 255));
        assert!(fits("\"never closed, [", 0) && fits("\"\\", 0));
    }

    #[test]
    fn a_small_file_of_very_many_values_is_not_parsed() {
        // 10 MB that would take 1 GB.
        let zz = "{\"\":0},".repeat(MAX_VALUE_BYTES / 832 + 1);
        let text = format!("{{\"format_version\":2,\"zz\":[{zz}0]}}");
        assert!(text.len() < 16 * 1024 * 1024);
        assert!(matches!(from_json(&text), Err(FileError::TooManyValues)));
    }

    #[test]
    fn large_ordinary_documents_are_within_the_value_limit() {
        // The largest data source, 2,000 elements and a 32 MiB image.
        let mut d = Document::new("x", LabelSpec::default());
        let mut small = from_json(&doc_json(1, serde_json::json!([rect(1)]))).unwrap();
        let e = small.pages[0].elements.remove(0);
        d.pages[0].elements = vec![e; 2000];
        for e in &mut d.pages[0].elements {
            e.id = crate::document::ElementId(d.next_id);
            d.next_id += 1;
        }
        d.data = Some(crate::document::DataSource {
            origin: None,
            columns: (0..256).map(|i| i.to_string()).collect(),
            rows: vec![vec![String::new(); 256]; 10_000].into(),
        });
        let image = "A,{[".repeat(8 * 1024 * 1024);
        let text = to_json(&d)
            .unwrap()
            .replacen("\"x\"", &format!("\"{image}\""), 1);
        assert!(check_values(text.as_bytes(), MAX_VALUE_BYTES / 2).is_ok());
    }

    /// A file with serials from before `kind` and `restart` (ADR-0059) loads unchanged and
    /// saves byte-identical.
    #[test]
    fn serials_without_kind_and_restart_save_byte_identical() {
        let text = include_str!("../templates/asset-tag.labely");
        assert!(text.contains("\"serials\""));
        assert!(!text.contains("\"kind\"") && !text.contains("\"restart\""));
        let d = from_json(text).unwrap();
        for s in d.serials.values() {
            assert_eq!(
                (s.kind, s.restart),
                (
                    crate::document::SerialKind::Decimal,
                    crate::document::SerialRestart::Job
                )
            );
        }
        // A Windows checkout may give the template CRLF line endings; the saved file uses LF.
        assert_eq!(to_json(&d).unwrap(), text.replace("\r\n", "\n"));
    }

    fn doc_json(next_id: u64, elements: Value) -> String {
        serde_json::json!({
            "format_version": 2,
            "name": "x",
            "label": {"width_mm": 50.0, "height_mm": 30.0},
            "pages": [{"elements": elements}],
            "next_id": next_id,
        })
        .to_string()
    }

    fn rect(id: u64) -> Value {
        serde_json::json!({
            "id": id, "type": "rect",
            "x_mm": 1.0, "y_mm": 1.0, "width_mm": 5.0, "height_mm": 5.0,
        })
    }

    fn parse_error(text: &str) -> String {
        match from_json(text) {
            Err(FileError::Parse(m)) => m,
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn load_repairs_next_id() {
        let d = from_json(&doc_json(1, serde_json::json!([rect(1), rect(7)]))).unwrap();
        assert_eq!(d.next_id, 8, "above the largest element id");
        let mut grouped = rect(2);
        grouped["group"] = Value::from(9);
        let d = from_json(&doc_json(3, serde_json::json!([grouped]))).unwrap();
        assert_eq!(d.next_id, 10, "above the largest group id");
        let d = from_json(&doc_json(40, serde_json::json!([rect(1)]))).unwrap();
        assert_eq!(d.next_id, 40, "a larger next_id is kept");
    }

    #[test]
    fn load_rejects_invalid_documents() {
        let m = parse_error(&doc_json(3, serde_json::json!([rect(1), rect(1)])));
        assert!(
            m.contains("pages[0].elements[1]") && m.contains("duplicate element id 1"),
            "{m}"
        );

        let mut zero = rect(1);
        zero["width_mm"] = Value::from(0.0);
        let m = parse_error(&doc_json(2, serde_json::json!([zero])));
        assert!(
            m.contains("pages[0].elements[0]") && m.contains("width_mm"),
            "{m}"
        );

        let table = serde_json::json!({
            "id": 1, "type": "table",
            "x_mm": 1.0, "y_mm": 1.0, "width_mm": 20.0, "height_mm": 10.0,
            "column_widths": [1.0], "row_heights": [], "cells": [],
        });
        let m = parse_error(&doc_json(2, serde_json::json!([table])));
        assert!(m.contains("a table needs"), "{m}");

        let label = doc_json(1, serde_json::json!([])).replace("50.0", "20000.0");
        let m = parse_error(&label);
        assert!(
            m.contains("`label`") && m.contains("implausibly large"),
            "{m}"
        );

        let m = parse_error(&doc_json(1, serde_json::json!([rect(u64::MAX)])));
        assert!(m.contains("too large"), "{m}");
    }
}
