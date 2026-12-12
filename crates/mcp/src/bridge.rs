//! Bridge mode: `labely mcp` on stdio forwarding every tool call to the running studio, so an
//! agent edits the document the user sees.
//!
//! The studio can stop or restart while the bridge runs. A bridge that [follows](Bridge::follow)
//! the connection file reads it before every call and connects again, once per call, when the
//! studio it was talking to is gone. A call is never sent twice: one that was cut off returns
//! an error envelope, because the studio may have applied it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use labely_core::{CommandError, Envelope, ErrorCode};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RunningService, ServiceError};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::common::client_side_sse::SseRetryPolicy;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::{ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

use crate::connection::{self, ConnectionInfo};
use crate::{LabelyMcp, McpError};

/// Longest wait for the studio to answer the MCP handshake and list its tools.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait when checking that the previous studio still listens.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Added to the first result after the bridge moved to another studio process.
const RESTART_NOTE: &str = "The studio restarted and the bridge reconnected. The earlier \
document, selection and undo history may be gone: call document_get before you continue.";

type Client = RunningService<RoleClient, ()>;

/// Never resume a response stream that broke.
#[derive(Debug)]
struct NoResume;

impl SseRetryPolicy for NoResume {
    fn retry(&self, _current_times: usize) -> Option<Duration> {
        None
    }
}

/// The studio the bridge talks to.
struct Link {
    info: ConnectionInfo,
    /// `None` after the connection was lost; the next call connects again.
    client: Option<Arc<Client>>,
}

/// Stdio server whose tools are the studio's.
pub struct Bridge {
    link: tokio::sync::Mutex<Link>,
    /// Connection file to read again before every call.
    source: Option<PathBuf>,
    tools: RwLock<Vec<Tool>>,
    /// The next result carries [`RESTART_NOTE`].
    restarted: AtomicBool,
    info: ServerConfig,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // No `ConnectionInfo` here: it holds the bearer token.
        f.debug_struct("Bridge").finish_non_exhaustive()
    }
}

/// Open an MCP client to the studio at `info` and list its tools.
async fn open(info: &ConnectionInfo) -> Result<(Client, Vec<Tool>), McpError> {
    let unreachable = |e: &dyn std::fmt::Display| {
        McpError::Transport(format!("cannot reach the studio at {}: {e}", info.url))
    };
    let mut config = StreamableHttpClientTransportConfig::with_uri(info.url.clone())
        .auth_header(info.token.clone());
    // A response stream that breaks means the studio is gone. The default policy would try
    // to resume it forever, and the call would never return.
    config.retry_config = Arc::new(NoResume);
    let transport = StreamableHttpClientTransport::from_config(config);
    let handshake = async {
        let client = ().serve(transport).await.map_err(|e| unreachable(&e))?;
        let tools = client.list_all_tools().await.map_err(|e| unreachable(&e))?;
        Ok((client, tools))
    };
    match tokio::time::timeout(CONNECT_TIMEOUT, handshake).await {
        Ok(r) => r,
        Err(_) => Err(unreachable(&format_args!(
            "no answer within {} s",
            CONNECT_TIMEOUT.as_secs()
        ))),
    }
}

/// Connect to the studio described by `info`.
pub async fn connect(info: &ConnectionInfo) -> Result<Bridge, McpError> {
    let (client, tools) = open(info).await?;
    let mut server = LabelyMcp::info_template();
    if let Some(peer) = client.peer_info() {
        server.instructions = peer.instructions.clone();
    }
    Ok(Bridge {
        link: tokio::sync::Mutex::new(Link {
            info: info.clone(),
            client: Some(Arc::new(client)),
        }),
        source: None,
        tools: RwLock::new(tools),
        restarted: AtomicBool::new(false),
        info: server,
    })
}

/// Whether something still accepts connections at `url` (`http://host:port/...`).
async fn listening(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let addr = rest.split('/').next().unwrap_or(rest);
    matches!(
        tokio::time::timeout(PROBE_TIMEOUT, tokio::net::TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

/// Whether the request never reached a server: no connection could be made.
fn refused(e: &ServiceError) -> bool {
    let ServiceError::TransportSend(e) = e else {
        return false;
    };
    matches!(
        e.error.downcast_ref::<StreamableHttpError<reqwest::Error>>(),
        Some(StreamableHttpError::Client(e)) if e.is_connect()
    )
}

/// The studio cannot be reached; nothing was sent.
fn not_reachable() -> CommandError {
    CommandError::new(
        ErrorCode::Disabled,
        "the studio is not reachable, so the command was not run",
    )
    .with_hint(
        "Start the Labely studio with its MCP server on, then call again: the bridge reconnects \
         by itself. To work without the studio, restart `labely mcp` with --headless.",
    )
}

/// The connection broke after the call was sent.
fn lost_in_flight() -> CommandError {
    CommandError::new(
        ErrorCode::Cancelled,
        "the connection to the studio was lost during this call; the studio may or may not \
         have applied it",
    )
    .with_hint(
        "The call is not repeated automatically. Call document_get to see the current state \
         (the bridge reconnects by itself), then repeat the command only if it is still needed.",
    )
}

fn failure(e: CommandError) -> CallToolResponse {
    crate::error_result(&Envelope::failure(e)).into()
}

/// Put [`RESTART_NOTE`] into the envelope: `warnings` on success, the error `hint` otherwise.
fn annotate(result: &mut CallToolResult) {
    let Some(Value::Object(env)) = result.structured_content.as_mut() else {
        return;
    };
    if let Some(Value::Object(error)) = env.get_mut("error") {
        let hint = match error.get("hint").and_then(Value::as_str) {
            Some(hint) => format!("{RESTART_NOTE} {hint}"),
            None => RESTART_NOTE.to_owned(),
        };
        error.insert("hint".to_owned(), Value::String(hint));
    } else if let Value::Array(warnings) = env
        .entry("warnings")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        warnings.push(Value::String(RESTART_NOTE.to_owned()));
    }
    let text = Value::Object(env.clone()).to_string();
    if let Some(first @ ContentBlock::Text(_)) = result.content.first_mut() {
        *first = ContentBlock::text(text);
    }
}

impl Bridge {
    /// Read the connection file at `path` again before every call, so the bridge finds a
    /// studio that restarted on another port or with a new token.
    #[must_use]
    pub fn follow(mut self, path: PathBuf) -> Self {
        self.source = Some(path);
        self
    }

    /// Serve stdin/stdout until the client disconnects.
    pub async fn serve_stdio(self) -> Result<(), McpError> {
        let running = self
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| McpError::Transport(e.to_string()))?;
        running
            .waiting()
            .await
            .map_err(|e| McpError::Transport(e.to_string()))?;
        Ok(())
    }

    /// The client to forward a call to. Connects again, once, when the studio it was
    /// connected to is gone.
    async fn client(&self) -> Result<Arc<Client>, CommandError> {
        let mut link = self.link.lock().await;
        let on_file = self
            .source
            .as_deref()
            .and_then(|path| connection::read(path).ok().flatten());
        let live = link.client.clone().filter(|c| !c.is_closed());
        let target = match (live, on_file) {
            (Some(client), None) => return Ok(client),
            (Some(client), Some(file)) if file == link.info => return Ok(client),
            // The file names another address, but the studio of this session still listens:
            // a second studio started. Stay with the first one.
            (Some(client), Some(file))
                if file.url != link.info.url && listening(&link.info.url).await =>
            {
                return Ok(client);
            }
            (_, Some(file)) => file,
            (None, None) if self.source.is_none() => link.info.clone(),
            (None, None) => return Err(not_reachable()),
        };
        link.client = None;
        match open(&target).await {
            Ok((client, tools)) => {
                if target.pid != link.info.pid {
                    self.restarted.store(true, Ordering::Relaxed);
                }
                let client = Arc::new(client);
                link.info = target;
                link.client = Some(client.clone());
                *self.tools.write().unwrap_or_else(PoisonError::into_inner) = tools;
                tracing::info!("reconnected to the studio at {}", link.info.url);
                Ok(client)
            }
            Err(e) => {
                tracing::warn!("{e}");
                Err(not_reachable())
            }
        }
    }

    /// Forget `client` after it failed, so the next call connects again.
    async fn forget(&self, client: &Arc<Client>) {
        let mut link = self.link.lock().await;
        if link.client.as_ref().is_some_and(|c| Arc::ptr_eq(c, client)) {
            link.client = None;
        }
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        self.info.clone()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self.tools.read().unwrap_or_else(PoisonError::into_inner);
        Ok(ListToolsResult::with_all_items(tools.clone()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        let tools = self.tools.read().unwrap_or_else(PoisonError::into_inner);
        tools.iter().find(|t| t.name == name).cloned()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let client = match self.client().await {
            Ok(client) => client,
            Err(e) => return Ok(failure(e)),
        };
        match client.call_tool(request).await {
            Ok(mut result) => {
                if self.restarted.swap(false, Ordering::Relaxed) {
                    annotate(&mut result);
                }
                Ok(result.into())
            }
            // The studio answered, with a protocol error.
            Err(ServiceError::McpError(e)) => Err(e),
            Err(e) => {
                self.forget(&client).await;
                tracing::warn!("studio call failed: {e}");
                Ok(failure(if refused(&e) {
                    not_reachable()
                } else {
                    lost_in_flight()
                }))
            }
        }
    }
}
