//! Built-in commands. Registered in [`crate::registry`].

pub mod arrange;
pub mod data;
pub mod decor;
pub mod device;
pub mod doc;
pub mod element;
pub mod export;
pub mod gs1;
pub mod history;
pub mod images;
pub mod jobs;
pub mod meta;
pub mod paper;
pub mod pdf;
pub mod qr;
pub mod render;
pub mod selection;
pub mod share;
pub mod table;
pub mod template;
pub mod variable;

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::command::{CommandError, Ctx};
use crate::document::Document;
use crate::read::{Base64Error, ReadError};
use crate::services::{ModelInfo, RenderOptions};

/// Resolution used when no model is known.
pub const DEFAULT_DPI: u32 = 203;

const MIB: usize = 1024 * 1024;

/// Read a file of at most `max` bytes (whole MiB) below the session's file roots; `param`
/// names it in errors.
pub(crate) fn read_file(
    ctx: &Ctx<'_>,
    param: &str,
    path: &str,
    max: usize,
) -> Result<Vec<u8>, CommandError> {
    crate::read::read_bounded(&ctx.check_path(param, path, false)?, max).map_err(|e| {
        match e {
            ReadError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
                CommandError::not_found(format!("cannot read {path}: {e}"))
            }
            ReadError::Io(e) => CommandError::bad_params(format!("cannot read {path}: {e}")),
            ReadError::TooLarge => {
                CommandError::bad_params(format!("{path} is larger than {} MiB", max / MIB))
            }
        }
        .with_param(param)
    })
}

/// Decode the standard base64 in `param`, at most `max` bytes (whole MiB).
pub(crate) fn decode_base64(param: &str, data: &str, max: usize) -> Result<Vec<u8>, CommandError> {
    crate::read::decode_base64(data, max).map_err(|e| {
        CommandError::bad_params(match e {
            Base64Error::Invalid(e) => format!("`{param}` is not valid base64: {e}"),
            Base64Error::TooLarge => format!("`{param}` is larger than {} MiB", max / MIB),
        })
        .with_param(param)
    })
}

/// Registry entry for the document's `label.printer_model`.
pub(crate) fn doc_model(ctx: &Ctx<'_>, doc: &Document) -> Option<ModelInfo> {
    let id = doc.label.printer_model.as_deref()?;
    ctx.services()
        .devices
        .models()
        .into_iter()
        .find(|m| m.id == id)
}

/// The document a print, export or preview job renders: `doc` with the job's `variables`
/// laid over its own (issue #212). The open document is not touched, so the values of a
/// job never reach the undo history or the saved file.
pub(crate) fn job_doc(
    ctx: &mut Ctx<'_>,
    doc: Arc<Document>,
    variables: BTreeMap<String, String>,
) -> Result<Arc<Document>, CommandError> {
    if variables.is_empty() {
        return Ok(doc);
    }
    // A variable counts as used through `{{name}}` and through `{{name|upper}}` alike.
    let mut bound = bound_names(&doc);
    let keys: Vec<String> = bound.iter().map(|n| crate::binding::key(n)).collect();
    bound.extend(keys);
    let mut unused = Vec::new();
    for name in variables.keys() {
        if name.trim().is_empty()
            || name.trim() != name
            || name.contains("{{")
            || name.contains("}}")
        {
            return Err(CommandError::bad_params(format!(
                "variable name `{name}` must be non-empty, trimmed and contain no braces"
            ))
            .with_param("variables"));
        }
        if !doc.variables.contains_key(name)
            && name != crate::datetime::CLOCK_VARIABLE
            && !bound.contains(name)
        {
            unused.push(format!("`{name}`"));
        }
    }
    if !unused.is_empty() {
        ctx.warn(format!(
            "{} in `variables` is no variable of the document and no element uses it",
            unused.join(", ")
        ));
    }
    let mut job = Document::clone(&doc);
    job.variables.extend(variables);
    Ok(Arc::new(job))
}

/// Binding values for the label at job position `n` (0-based) showing data row `row`
/// (0-based), as its first copy. Data columns win over serials, serials over variables.
pub fn binding_values(doc: &Document, row: Option<usize>, n: u64) -> BTreeMap<String, String> {
    binding_values_at(doc, row, n, 0, None)
}

/// [`binding_values`] with a job's `variables` laid over the document's, as `print.submit`,
/// `export.*` and `render.preview` fill them for their `variables` param. For a frontend
/// that renders its own print preview.
pub fn binding_values_with(
    doc: &Document,
    row: Option<usize>,
    n: u64,
    variables: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let now = variables
        .get(crate::datetime::CLOCK_VARIABLE)
        .and_then(|v| crate::datetime::parse_clock(v));
    let mut values = binding_values_at(doc, row, n, 0, now);
    let columns = doc.data.as_ref().filter(|_| row.is_some());
    for (name, value) in variables {
        // Variables stay below the data columns, the serials and the date bindings.
        if !doc.serials.contains_key(name)
            && !columns.is_some_and(|d| d.columns.contains(name))
            && !crate::datetime::is_date_binding(name)
        {
            values.insert(name.clone(), value.clone());
        }
    }
    values
}

/// [`binding_values`] for copy `copy` (0-based) of the label, with the date bindings taken
/// at `now` instead of the document's clock, so every label of a print job shows the same
/// time. Every serial value of a preview, export or print comes from here: a serial with
/// `restart: record` counts `copy`, the others `n` (ADR-0059).
pub(crate) fn binding_values_at(
    doc: &Document,
    row: Option<usize>,
    n: u64,
    copy: u64,
    now: Option<chrono::NaiveDateTime>,
) -> BTreeMap<String, String> {
    let mut values = doc.variables.clone();
    for (name, spec) in &doc.serials {
        values.insert(name.clone(), spec.value_at(n, copy));
    }
    if let (Some(d), Some(r)) = (&doc.data, row) {
        values.extend(d.record(r));
    }
    // A date binding is a value under its own text, without the modifiers at its end.
    let dates: Vec<String> = bound_names(doc)
        .iter()
        .map(|n| crate::binding::key(n))
        .filter(|k| crate::datetime::is_date_binding(k))
        .collect();
    if !dates.is_empty() {
        let now = now.unwrap_or_else(|| crate::datetime::clock(doc));
        for k in dates {
            if let Ok(v) = crate::datetime::eval(&k, now) {
                values.insert(k, v);
            }
        }
    }
    values
}

/// Every `{{name}}` used in the [`crate::binding::bindable_strings`], as written: with its
/// modifiers (`qty:03|default=1`). [`crate::binding::key`] gives the name.
pub fn bound_names(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in doc.elements() {
        for s in crate::binding::bindable_strings(e) {
            crate::binding::names(s, &mut out);
        }
    }
    out
}

/// Render options for the first label: record 1 when data is attached, serials at start.
pub(crate) fn render_options(doc: &Document, dpi: u32, page: usize) -> RenderOptions {
    render_options_for(doc, dpi, page, doc.data.as_ref().map(|_| 0), 0)
}

/// Render options for data row `row` at job position `n`.
pub(crate) fn render_options_for(
    doc: &Document,
    dpi: u32,
    page: usize,
    row: Option<usize>,
    n: u64,
) -> RenderOptions {
    RenderOptions {
        dpi,
        page,
        values: binding_values(doc, row, n),
    }
}

/// Parse a 1-based record selection such as `1,3,5-7` or `all` into 0-based row indices,
/// in the given order. `count` is the number of records. A record may be repeated, up to
/// [`device::MAX_JOB_LABELS`] records in all; every record can be picked once even if there
/// are more, as a `copies_column` may leave most of them out.
pub fn parse_records(spec: &str, count: usize) -> Result<Vec<usize>, String> {
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("all") {
        return Ok((0..count).collect());
    }
    let num = |s: &str| -> Result<usize, String> {
        let n: usize = s
            .trim()
            .parse()
            .map_err(|_| format!("`{}` is not a record number", s.trim()))?;
        if n == 0 || n > count {
            return Err(format!("record {n} is out of range 1–{count}"));
        }
        Ok(n - 1)
    };
    let max = count.max(device::MAX_JOB_LABELS);
    let mut out = Vec::new();
    for part in spec.split(',') {
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => {
                let a = num(a)?;
                let b = if b.trim().is_empty() {
                    count - 1
                } else {
                    num(b)?
                };
                (a, b)
            }
            None => {
                let n = num(part)?;
                (n, n)
            }
        };
        if out.len() + a.abs_diff(b) >= max {
            return Err(format!("the selection has more than {max} records"));
        }
        if a <= b {
            out.extend(a..=b);
        } else {
            out.extend((b..=a).rev());
        }
    }
    Ok(out)
}

/// Substitute `{{name}}` from `values` and apply the binding modifiers (ADR-0049); unknown
/// names are left as is.
pub fn interpolate(text: &str, values: &BTreeMap<String, String>) -> String {
    crate::binding::interpolate(text, |name| values.get(name).map(String::as_str))
}

/// Whether `e` is left out of the label that shows `values` (`hide_when_empty`).
pub fn hidden_when_empty(e: &crate::Element, values: &BTreeMap<String, String>) -> bool {
    crate::binding::hides_element(e, |name| values.get(name).map(String::as_str))
}

pub(crate) fn check_dpi(dpi: u32) -> Result<u32, CommandError> {
    if (72..=1200).contains(&dpi) {
        Ok(dpi)
    } else {
        Err(
            CommandError::bad_params(format!("dpi {dpi} is out of range 72–1200"))
                .with_param("dpi"),
        )
    }
}

/// Largest length a command accepts, mm.
pub(crate) const MAX_MM: f64 = 10_000.0;

/// A finite number, optionally strictly positive.
pub(crate) fn check_mm(name: &str, v: f64, positive: bool) -> Result<f64, CommandError> {
    if !v.is_finite() {
        return Err(
            CommandError::bad_params(format!("`{name}` must be a finite number")).with_param(name),
        );
    }
    if positive && v <= 0.0 {
        return Err(
            CommandError::bad_params(format!("`{name}` must be > 0 mm, got {v}")).with_param(name),
        );
    }
    if v.abs() > MAX_MM {
        return Err(
            CommandError::bad_params(format!("`{name}` = {v} mm is implausibly large"))
                .with_param(name),
        );
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation() {
        let mut v = BTreeMap::new();
        v.insert("name".to_owned(), "Ada".to_owned());
        assert_eq!(interpolate("Hi {{name}}, {{ name }}!", &v), "Hi Ada, Ada!");
        assert_eq!(interpolate("{{missing}} {{name", &v), "{{missing}} {{name");
        assert_eq!(interpolate("plain", &v), "plain");
    }

    #[test]
    fn record_ranges() {
        assert_eq!(parse_records("all", 3).unwrap(), [0, 1, 2]);
        assert_eq!(parse_records("", 2).unwrap(), [0, 1]);
        assert_eq!(parse_records("1, 3,5-7", 9).unwrap(), [0, 2, 4, 5, 6]);
        assert_eq!(parse_records("3-1", 3).unwrap(), [2, 1, 0]);
        assert_eq!(parse_records("8-", 9).unwrap(), [7, 8]);
        // Repeats are fine, but not without end; every record may always be picked once.
        assert_eq!(parse_records("1,1,2-1", 2).unwrap(), [0, 0, 1, 0]);
        let all = 2 * device::MAX_JOB_LABELS;
        assert_eq!(parse_records("1-", all).unwrap().len(), all);
        assert!(parse_records("1-,1", all).is_err());
        let spec = "1-,".repeat(100) + "1";
        assert!(parse_records(&spec, 100).unwrap_err().contains("5000"));
        assert!(parse_records("0", 3).is_err());
        assert!(parse_records("4", 3).unwrap_err().contains("1–3"));
        assert!(parse_records("x", 3).is_err());
    }
}
