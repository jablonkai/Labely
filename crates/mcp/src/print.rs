//! `POST /print` beside the MCP endpoint: one HTTP call prints a template with data
//! (ADR-0051).
//!
//! The body is the `print.submit` params plus two fields: `template`, the document to print
//! (`doc.open`), and `data`, its records (`data.attach_csv` or `data.attach_xlsx` params, or
//! `rows`). A job with a template runs in a session of its own ([`Executor::job_session`]),
//! so the documents open in the host are not touched. Without a template the host's open
//! document is printed as it is, as a queued job that is not waited for; `GET
//! /print/{job_id}` gives its state. The session policy holds either way: file roots for every
//! path, and no print until the user allows agent printing.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use http_body_util::BodyExt as _;
use labely_core::{CommandError, Envelope, ErrorCode};
use serde_json::{Map, Value, json};

use crate::Executor;

/// Largest request body, in bytes.
pub const BODY_LIMIT: usize = 2 * 1024 * 1024;

/// A body over the limit is read and dropped up to this size, so the client gets the 413
/// instead of a reset connection. A longer body is cut off.
const DRAIN_LIMIT: usize = 8 * BODY_LIMIT;

/// One parsed request.
#[derive(Debug, PartialEq)]
struct Job {
    template: Option<String>,
    /// `(command id, params)` that attaches the data.
    data: Option<(&'static str, Value)>,
    /// `print.submit` params.
    print: Map<String, Value>,
}

fn bad(message: impl Into<String>, param: &'static str) -> CommandError {
    CommandError::bad_params(message).with_param(param)
}

impl Job {
    fn parse(body: &[u8]) -> Result<Self, CommandError> {
        let hint = "send a JSON object: {\"template\": path, \"data\": {\"rows\": [{column: \
                    value}]} or {\"path\": file} or {\"text\": csv}, \"address\": printer, \
                    \"copies\": n, \"variables\": {name: value}}";
        let mut print = match serde_json::from_slice::<Value>(body) {
            Ok(Value::Object(m)) => m,
            Ok(_) => {
                return Err(
                    CommandError::bad_params("the body must be a JSON object").with_hint(hint)
                );
            }
            Err(e) => {
                return Err(
                    CommandError::bad_params(format!("the body is not valid JSON: {e}"))
                        .with_hint(hint),
                );
            }
        };
        let template = match print.remove("template") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s),
            Some(_) => return Err(bad("`template` must be a file path", "template")),
        };
        let data = match print.remove("data") {
            None | Some(Value::Null) => None,
            Some(Value::Object(d)) => Some(data_command(d)?),
            Some(_) => {
                return Err(bad(
                    "`data` must be an object with `rows`, `path` or `text`",
                    "data",
                ));
            }
        };
        if template.is_some() && print.contains_key("doc_id") {
            return Err(bad(
                "`doc_id` cannot be combined with `template`: the template is the document",
                "doc_id",
            ));
        }
        if template.is_none() {
            // The host's own session may answer on a deadline (the studio's UI thread has
            // 30 s). A waited print that outlives it would look like a failure while the
            // labels come out, and a caller that retries would print them twice. So this
            // path never waits: the job is queued and the answer carries its `job_id`.
            match print.get("wait") {
                None | Some(Value::Null) | Some(Value::Bool(false)) => {}
                Some(_) => {
                    return Err(bad(
                        "`wait: true` needs `template`: the open document is printed as a \
                         queued job",
                        "wait",
                    )
                    .with_hint("leave `wait` out and follow the job with GET /print/<job_id>"));
                }
            }
            print.insert("wait".into(), json!(false));
        }
        if template.is_none() && data.is_some() {
            return Err(bad(
                "`data` needs `template`: it would replace the data of the open document",
                "data",
            )
            .with_hint("give the template's path, or attach the data with data.attach_csv"));
        }
        Ok(Self {
            template,
            data,
            print,
        })
    }
}

/// The command that attaches `data`: inline `rows` become CSV text, a spreadsheet path goes
/// to `data.attach_xlsx`, a .vcf path to `data.attach_vcard`, everything else is
/// `data.attach_csv` params.
fn data_command(mut data: Map<String, Value>) -> Result<(&'static str, Value), CommandError> {
    if let Some(rows) = data.remove("rows") {
        if data.contains_key("path") || data.contains_key("text") {
            return Err(bad(
                "give one of `rows`, `path` or `text` in `data`",
                "data",
            ));
        }
        data.insert("text".into(), Value::String(rows_to_csv(&rows)?));
        data.insert("delimiter".into(), json!(","));
        data.insert("header".into(), json!(true));
        return Ok(("data.attach_csv", Value::Object(data)));
    }
    let ext = data
        .get("path")
        .and_then(Value::as_str)
        .and_then(|p| std::path::Path::new(p).extension())
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let id = match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "ods" => "data.attach_xlsx",
        "vcf" | "vcard" => "data.attach_vcard",
        _ => "data.attach_csv",
    };
    Ok((id, Value::Object(data)))
}

/// `[{column: value, …}, …]` as CSV with a header row. Columns are the keys of all rows, in
/// order of first use; a row without a column has an empty cell there.
fn rows_to_csv(rows: &Value) -> Result<String, CommandError> {
    let param = "data";
    let Some(rows) = rows.as_array() else {
        return Err(bad("`data.rows` must be an array of objects", param));
    };
    let mut columns: Vec<&str> = Vec::new();
    for row in rows {
        let Some(row) = row.as_object() else {
            return Err(bad("every item of `data.rows` must be an object", param));
        };
        for key in row.keys() {
            if !columns.contains(&key.as_str()) {
                columns.push(key);
            }
        }
    }
    if columns.is_empty() {
        return Err(bad("`data.rows` has no columns", param));
    }
    let mut out = String::new();
    let line = |out: &mut String, cells: &mut dyn Iterator<Item = &str>| {
        for (i, cell) in cells.enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        }
        out.push('\n');
    };
    line(&mut out, &mut columns.iter().copied());
    for row in rows {
        let mut cells = Vec::with_capacity(columns.len());
        for column in &columns {
            cells.push(match row.get(*column) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(v @ (Value::Number(_) | Value::Bool(_))) => v.to_string(),
                Some(_) => {
                    return Err(bad(
                        format!("`data.rows`: the value of `{column}` must be text or a number"),
                        param,
                    ));
                }
            });
        }
        line(&mut out, &mut cells.iter().map(String::as_str));
    }
    Ok(out)
}

/// Run the job's commands in order; the first failure is the answer, with its command id.
fn run(exec: &dyn Executor, job: Job) -> (Envelope, Option<&'static str>) {
    let mut own = None;
    if job.template.is_some() {
        own = exec.job_session();
        if own.is_none() {
            let e = CommandError::new(
                ErrorCode::Disabled,
                "this server prints only the open document: it has no sessions for templates",
            );
            return (Envelope::failure(e), None);
        }
    }
    let mut step = |id: &str, params: Value| match own.as_mut() {
        Some(session) => session.execute(id, params),
        None => exec.execute(id, params),
    };
    let mut warnings = Vec::new();
    let mut before = Vec::new();
    if let Some(path) = job.template {
        before.push(("doc.open", json!({ "path": path })));
    }
    before.extend(job.data);
    if let Some(address) = job.print.get("address").and_then(Value::as_str) {
        before.push(("device.connect", json!({ "address": address })));
    }
    for (id, params) in before {
        let env = step(id, params);
        if !env.ok {
            return (env, Some(id));
        }
        warnings.extend(env.warnings);
    }
    let mut env = step("print.submit", Value::Object(job.print));
    if !env.ok {
        return (env, Some("print.submit"));
    }
    warnings.append(&mut env.warnings);
    env.warnings = warnings;
    // The elements of the job's own document mean nothing to the caller.
    env.changed.clear();
    env.created.clear();
    (env, None)
}

/// HTTP status of a failed command.
fn status_of(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::BadParams | ErrorCode::UnknownCommand => StatusCode::BAD_REQUEST,
        ErrorCode::Forbidden => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::NoDocument | ErrorCode::Disabled => StatusCode::CONFLICT,
        ErrorCode::DeviceError => StatusCode::BAD_GATEWAY,
        ErrorCode::DeviceUnavailable | ErrorCode::Cancelled => StatusCode::SERVICE_UNAVAILABLE,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// A JSON answer. No CORS header is ever set, so a web page cannot read it.
pub(crate) fn json_response(status: StatusCode, body: &Value) -> Response {
    let mut r = Response::new(Body::from(body.to_string()));
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    r
}

/// A failure envelope with `status`.
pub(crate) fn failure(status: StatusCode, error: CommandError) -> Response {
    json_response(status, &Envelope::failure(error).to_value())
}

fn is_json(h: &HeaderMap) -> bool {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
}

enum BodyError {
    TooLarge,
    Read(String),
}

async fn read_body(mut body: Body) -> Result<Vec<u8>, BodyError> {
    let mut buf = Vec::new();
    let mut total = 0usize;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| BodyError::Read(e.to_string()))?;
        let Ok(data) = frame.into_data() else {
            continue;
        };
        total = total.saturating_add(data.len());
        if total > DRAIN_LIMIT {
            return Err(BodyError::TooLarge);
        }
        if total <= BODY_LIMIT {
            buf.extend_from_slice(&data);
        }
    }
    if total > BODY_LIMIT {
        return Err(BodyError::TooLarge);
    }
    Ok(buf)
}

/// `GET /print/{job_id}`: the state of a job (`job.get`), for a caller that printed with
/// `wait: false` or without a template. The guard has checked `Origin`, `Host` and the token.
pub(crate) async fn job(
    State(exec): State<Arc<dyn Executor>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let env = tokio::task::spawn_blocking(move || exec.execute("job.get", json!({ "id": id })))
        .await
        .unwrap_or_else(|e| {
            Envelope::failure(CommandError::internal(format!("job.get failed: {e}")))
        });
    let status = match env.error.as_ref() {
        None => StatusCode::OK,
        Some(e) => status_of(e.code),
    };
    json_response(status, &env.to_value())
}

/// The `POST /print` handler. The guard has checked `Origin`, `Host` and the token.
pub(crate) async fn handle(State(exec): State<Arc<dyn Executor>>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    // A form or text/plain post is what a web page can send without a preflight.
    if !is_json(&parts.headers) {
        return failure(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            CommandError::bad_params("Content-Type must be application/json"),
        );
    }
    // Refuse before reading anything when the user has not allowed agent printing.
    let refused = {
        let exec = exec.clone();
        tokio::task::spawn_blocking(move || {
            exec.job_session()
                .and_then(|s| s.policy().check_print("print.submit").err())
        })
        .await
        .ok()
        .flatten()
    };
    if let Some(e) = refused {
        return failure(StatusCode::FORBIDDEN, e);
    }
    let too_large = || {
        failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            CommandError::bad_params(format!(
                "the body is larger than {} MiB",
                BODY_LIMIT / 1024 / 1024
            ))
            .with_hint("pass a large table as a file: \"data\": {\"path\": …}"),
        )
    };
    let bytes = match read_body(body).await {
        Ok(b) => b,
        Err(BodyError::TooLarge) => return too_large(),
        Err(BodyError::Read(e)) => {
            return failure(
                StatusCode::BAD_REQUEST,
                CommandError::bad_params(format!("cannot read the body: {e}")),
            );
        }
    };
    let job = match Job::parse(&bytes) {
        Ok(j) => j,
        Err(e) => return failure(StatusCode::BAD_REQUEST, e),
    };
    let (env, step) = tokio::task::spawn_blocking(move || run(exec.as_ref(), job))
        .await
        .unwrap_or_else(|e| {
            let e = CommandError::internal(format!("print job failed: {e}"));
            (Envelope::failure(e), None)
        });
    let status = match env.error.as_ref() {
        None => StatusCode::OK,
        Some(e) => status_of(e.code),
    };
    let mut body = env.to_value();
    if let (Some(step), Some(o)) = (step, body.as_object_mut()) {
        o.insert("step".into(), json!(step));
    }
    json_response(status, &body)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn rows_become_quoted_csv() {
        let csv = rows_to_csv(&json!([
            {"name": "Ada \"the\" first", "qty": 2},
            {"qty": 1.5, "note": "a,b\nc", "name": null, "ok": true}
        ]))
        .unwrap();
        let mut lines = csv.split_inclusive('\n');
        let header = lines.next().unwrap();
        for column in ["\"name\"", "\"qty\"", "\"note\"", "\"ok\""] {
            assert!(header.contains(column), "{header}");
        }
        assert!(csv.contains("\"Ada \"\"the\"\" first\""), "{csv}");
        assert!(csv.contains("\"a,b\nc\""), "{csv}");
        assert!(csv.contains("\"1.5\"") && csv.contains("\"true\""), "{csv}");
        for bad in [json!({}), json!([1]), json!([{}]), json!([{"a": [1]}])] {
            assert_eq!(rows_to_csv(&bad).unwrap_err().code, ErrorCode::BadParams);
        }
    }

    #[test]
    fn a_request_is_print_params_plus_template_and_data() {
        let job = Job::parse(
            br#"{"template": "a.labely", "data": {"path": "Orders.XLSX", "sheet": "S"},
                 "address": "sim:", "copies": 2, "variables": {"who": "Ada"}}"#,
        )
        .unwrap();
        assert_eq!(job.template.as_deref(), Some("a.labely"));
        assert_eq!(
            job.data,
            Some((
                "data.attach_xlsx",
                json!({"path": "Orders.XLSX", "sheet": "S"})
            ))
        );
        assert_eq!(
            Value::Object(job.print),
            json!({"address": "sim:", "copies": 2, "variables": {"who": "Ada"}})
        );
        let csv = Job::parse(br#"{"template": "a.labely", "data": {"path": "o.tsv"}}"#).unwrap();
        assert_eq!(csv.data.unwrap().0, "data.attach_csv");
        let vcf =
            Job::parse(br#"{"template": "a.labely", "data": {"path": "Friends.vcf"}}"#).unwrap();
        assert_eq!(vcf.data.unwrap().0, "data.attach_vcard");
        let rows = Job::parse(br#"{"template": "a", "data": {"rows": [{"n": "x"}]}}"#).unwrap();
        assert_eq!(
            rows.data,
            Some((
                "data.attach_csv",
                json!({"text": "\"n\"\n\"x\"\n", "delimiter": ",", "header": true})
            ))
        );
        // Without a template the open document is printed; nothing is attached to it, and
        // the job is never waited for.
        let open = Job::parse(b"{}").unwrap();
        assert_eq!(open.template, None);
        assert_eq!(Value::Object(open.print), json!({"wait": false}));
        let waited = Job::parse(br#"{"template": "a", "wait": true}"#).unwrap();
        assert_eq!(waited.print["wait"], true);
        for bad in [
            &b"[]"[..],
            b"{",
            br#"{"template": 1}"#,
            br#"{"template": "a", "data": []}"#,
            br#"{"template": "a", "doc_id": "doc1"}"#,
            br#"{"wait": true}"#,
            br#"{"data": {"text": "a\n1\n"}}"#,
            br#"{"template": "a", "data": {"rows": [{"n": 1}], "path": "x.csv"}}"#,
        ] {
            assert_eq!(
                Job::parse(bad).unwrap_err().code,
                ErrorCode::BadParams,
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn statuses() {
        assert_eq!(status_of(ErrorCode::Forbidden), 403);
        assert_eq!(status_of(ErrorCode::BadParams), 400);
        assert_eq!(status_of(ErrorCode::NotFound), 404);
        assert_eq!(status_of(ErrorCode::DeviceUnavailable), 503);
        let mut h = HeaderMap::new();
        assert!(!is_json(&h));
        for (v, ok) in [
            ("application/json", true),
            ("Application/JSON; charset=utf-8", true),
            ("text/plain", false),
            ("application/x-www-form-urlencoded", false),
        ] {
            h.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(v));
            assert_eq!(is_json(&h), ok, "{v}");
        }
    }
}
