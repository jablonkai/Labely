//! Streamable HTTP server for the studio: loopback only, `Origin` and `Host` checks, bearer token.
//!
//! The routes share the guard: `/mcp` (ADR-0005), and `POST /print` with `GET
//! /print/{job_id}` ([`crate::print`], ADR-0051). No route sets a CORS header.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio_util::sync::CancellationToken;

use labely_core::{CommandError, ErrorCode};

use crate::{LabelyMcp, McpError};

/// A running HTTP server.
#[derive(Debug)]
pub struct HttpServer {
    pub addr: SocketAddr,
    /// `http://<addr>/mcp`
    pub url: String,
    /// `http://<addr>/print`
    pub print_url: String,
    cancel: CancellationToken,
}

impl HttpServer {
    pub fn shutdown(&self) {
        self.cancel.cancel();
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Bind `127.0.0.1:port` (0 = any free port) and serve on the current tokio runtime.
pub async fn serve(server: LabelyMcp, port: u16, token: String) -> Result<HttpServer, McpError> {
    let cancel = CancellationToken::new();
    let exec = server.exec.clone();
    let config = StreamableHttpServerConfig::default()
        .with_json_response(true)
        .with_cancellation_token(cancel.child_token());
    let service: StreamableHttpService<LabelyMcp, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(server.clone()), Default::default(), config);
    let token = Arc::new(token);
    let app = axum::Router::new()
        .route("/print", axum::routing::post(crate::print::handle))
        .route("/print/{job_id}", axum::routing::get(crate::print::job))
        .with_state(exec)
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(token, guard));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let stop = cancel.clone();
    tokio::spawn(async move {
        let r = axum::serve(listener, app)
            .with_graceful_shutdown(async move { stop.cancelled_owned().await })
            .await;
        if let Err(e) = r {
            tracing::warn!("MCP HTTP server stopped: {e}");
        }
    });
    Ok(HttpServer {
        addr,
        url: format!("http://{addr}/mcp"),
        print_url: format!("http://{addr}/print"),
        cancel,
    })
}

/// Reject non-local `Origin`s and `Host`s (DNS rebinding) and requests without the bearer
/// token. `/print` gets its refusals as JSON envelopes, `/mcp` as text. rmcp checks the `Host`
/// of `/mcp` again, with the same hosts but a looser parser, so this rule decides.
async fn guard(State(token): State<Arc<String>>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let json = path == "/print" || path.starts_with("/print/");
    let refused = if origin_ok(req.headers()) {
        check_host(req.uri(), req.headers()).err()
    } else {
        Some(Refusal {
            status: StatusCode::FORBIDDEN,
            code: ErrorCode::Forbidden,
            message: "origin not allowed",
            hint: "only local pages and programs without an Origin may call",
        })
    };
    if let Some(r) = refused {
        if json {
            let error = CommandError::new(r.code, r.message).with_hint(r.hint);
            return crate::print::failure(r.status, error);
        }
        return (r.status, r.message).into_response();
    }
    let auth = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if !auth.is_some_and(|a| constant_time_eq(a.as_bytes(), token.as_bytes())) {
        if json {
            let mut r = crate::print::failure(
                StatusCode::UNAUTHORIZED,
                CommandError::new(ErrorCode::Forbidden, "missing or wrong bearer token")
                    .with_hint("send `Authorization: Bearer <token>`; see mcp-connection.json"),
            );
            r.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
            return r;
        }
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "missing or wrong bearer token; see mcp-connection.json",
        )
            .into_response();
    }
    next.run(req).await
}

struct Refusal {
    status: StatusCode,
    code: ErrorCode,
    message: &'static str,
    hint: &'static str,
}

/// Every `Origin` is `http(s)://` and a loopback authority; `null` is not.
fn origin_ok(h: &HeaderMap) -> bool {
    h.get_all(header::ORIGIN).iter().all(|o| {
        o.to_str()
            .ok()
            .and_then(|o| {
                o.strip_prefix("http://")
                    .or_else(|| o.strip_prefix("https://"))
            })
            .is_some_and(is_loopback)
    })
}

/// The request names one host, and it is loopback. An absolute-form target (or HTTP/2
/// `:authority`) puts the host in the URI: it may replace `Host`, but both are checked.
fn check_host(uri: &Uri, h: &HeaderMap) -> Result<(), Refusal> {
    let mut hosts = h.get_all(header::HOST).iter();
    let (host, authority) = (hosts.next(), uri.authority());
    if hosts.next().is_some() || (host.is_none() && authority.is_none()) {
        return Err(Refusal {
            status: StatusCode::BAD_REQUEST,
            code: ErrorCode::BadParams,
            message: "exactly one Host header is needed",
            hint: "send `Host: 127.0.0.1:<port>`",
        });
    }
    if host.is_none_or(|v| v.to_str().is_ok_and(is_loopback))
        && authority.is_none_or(|a| is_loopback(a.as_str()))
    {
        return Ok(());
    }
    Err(Refusal {
        status: StatusCode::FORBIDDEN,
        code: ErrorCode::Forbidden,
        message: "host not allowed",
        hint: "call the server as 127.0.0.1 or localhost",
    })
}

/// `authority` is exactly `host` or `host:port` with a loopback host, in any letter case.
fn is_loopback(authority: &str) -> bool {
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|host| {
        let Some((h, rest)) = authority.split_at_checked(host.len()) else {
            return false;
        };
        h.eq_ignore_ascii_case(host)
            && (rest.is_empty()
                || rest.strip_prefix(':').is_some_and(|port| {
                    port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
                }))
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn origins() {
        let mut h = HeaderMap::new();
        assert!(origin_ok(&h));
        for (o, ok) in [
            ("http://localhost:3000", true),
            ("http://127.0.0.1", true),
            ("http://[::1]:8080", true),
            ("https://evil.example", false),
            ("http://localhost.evil.example", false),
            ("null", false),
            ("", false),
            ("http://LOCALHOST:3000", true),
            ("https://localhost", true),
            ("http://[::1].evil.example", false),
            ("http://[::1]evil.example", false),
            ("http://localhost:80@evil.example", false),
            ("http://localhost@evil.example", false),
            ("http://user@localhost", false),
            ("http://localhost:", false),
            ("http://localhost:+80", false),
            ("http://localhost:65536", false),
            ("http://localhost/", false),
            ("http://localhost:80/path", false),
            ("http://localhost http://evil.example", false),
            ("http://::1", false),
            ("ftp://localhost", false),
            ("localhost", false),
        ] {
            h.insert(header::ORIGIN, HeaderValue::from_static(o));
            assert_eq!(origin_ok(&h), ok, "{o}");
        }
        // Every header counts, not only the first.
        h.insert(header::ORIGIN, HeaderValue::from_static("http://localhost"));
        h.append(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!origin_ok(&h));
    }

    #[test]
    fn hosts() {
        let status = |uri: &'static str, hosts: &[&'static str]| {
            let mut h = HeaderMap::new();
            for v in hosts {
                h.append(header::HOST, HeaderValue::from_static(v));
            }
            check_host(&Uri::from_static(uri), &h).map_or_else(|r| r.status.as_u16(), |()| 200)
        };
        for (host, expected) in [
            ("127.0.0.1:7878", 200),
            ("LocalHost:1", 200),
            ("localhost", 200),
            ("[::1]:7878", 200),
            ("evil.example:7878", 403),
            ("localhost.evil.example", 403),
            ("[::1].evil.example", 403),
            ("user@localhost", 403),
            ("localhost:80@evil.example", 403),
            ("127.0.0.1.evil.example", 403),
            ("", 403),
        ] {
            assert_eq!(status("/mcp", &[host]), expected, "{host}");
        }
        assert_eq!(status("/mcp", &[]), 400);
        assert_eq!(status("/mcp", &["localhost", "localhost"]), 400);
        assert_eq!(status("/mcp", &["localhost", "evil.example"]), 400);
        // Absolute form, or HTTP/2 without a `Host`.
        assert_eq!(status("http://localhost:7878/mcp", &[]), 200);
        assert_eq!(status("http://evil.example/mcp", &[]), 403);
        assert_eq!(status("http://evil.example/mcp", &["localhost"]), 403);
        assert_eq!(status("http://localhost/mcp", &["evil.example"]), 403);
    }

    #[test]
    fn token_comparison() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
    }
}
