//! MCP end to end: an agent builds, previews, checks and prints a label (Phase 2 exit
//! criterion), over an in-memory transport and over HTTP.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use labely_core::{Policy, Session};
use labely_mcp::{LabelyMcp, LocalExecutor};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use serde_json::{Value, json};

fn server(root: &std::path::Path) -> (LabelyMcp, Arc<LocalExecutor>) {
    let session = Session::with_policy(
        labely_printers::default_services(),
        Policy::restricted(vec![root.to_path_buf()]),
    );
    let exec = Arc::new(LocalExecutor::new(session));
    (LabelyMcp::new(exec.clone()), exec)
}

fn args(v: Value) -> serde_json::Map<String, Value> {
    v.as_object().cloned().unwrap()
}

fn envelope(r: &CallToolResult) -> Value {
    r.structured_content.clone().unwrap()
}

async fn call<S>(
    client: &rmcp::service::RunningService<rmcp::RoleClient, S>,
    name: &str,
    a: Value,
) -> CallToolResult
where
    S: rmcp::Service<rmcp::RoleClient>,
{
    client
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(args(a)))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_builds_previews_checks_and_prints() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (srv, exec) = server(&root);
    let (a, b) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let s = srv.serve(a).await.unwrap();
        s.waiting().await.ok();
    });
    let client = ().serve(b).await.unwrap();

    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    for n in [
        "command_list",
        "command_run",
        "command_batch",
        "render_preview",
        "check",
        "print",
    ] {
        assert!(names.contains(&n.to_owned()), "{n} missing in {names:?}");
    }
    let info = client.peer_info().unwrap();
    assert!(
        info.instructions
            .as_deref()
            .unwrap()
            .contains("command_batch")
    );

    let r = call(
        &client,
        "document_new",
        json!({"width_mm": 50, "height_mm": 30, "printer_model": "niimbot.b21_pro"}),
    )
    .await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));

    let r = call(
        &client,
        "command_batch",
        json!({"label": "agent label", "steps": [
            {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 46, "height_mm": 7, "text": "Hello MCP", "font_size_pt": 14}},
            {"id": "element.add_barcode", "params": {"x_mm": 2, "y_mm": 11, "width_mm": 30, "height_mm": 12, "data": "LBL-0042"}},
            {"id": "element.add_code2d", "params": {"x_mm": 36, "y_mm": 11, "width_mm": 12, "height_mm": 12, "data": "https://example.org"}},
            {"id": "element.set_props", "params": {"id": "$0.id", "props": {"bold": true}}},
            {"id": "selection.set", "params": {"ids": ["$0.id", "$1.id"]}}
        ]}),
    )
    .await;
    let env = envelope(&r);
    assert_eq!(env["ok"], true, "{env}");
    assert_eq!(env["created"].as_array().unwrap().len(), 3);

    let r = call(&client, "render_preview", json!({})).await;
    assert!(r.content.iter().any(
        |c| matches!(c, ContentBlock::Image(i) if i.mime_type == "image/png" && !i.data.is_empty())
    ));
    let env = envelope(&r);
    assert_eq!(env["result"]["dpi"], 300);
    assert!(
        env["result"].get("png_base64").is_none(),
        "png is only in the image block"
    );

    let r = call(&client, "check", json!({})).await;
    let env = envelope(&r);
    assert_eq!(env["result"]["ok"], true, "{env}");

    let out = root.join("printed");
    let address = format!("fake:{}?model=niimbot.b21_pro", out.display());
    let r = call(&client, "print", json!({"address": address})).await;
    assert_eq!(r.is_error, Some(true));
    assert_eq!(envelope(&r)["error"]["code"], "forbidden");

    exec.with_session(|s| {
        let mut p = s.policy().clone();
        p.allow_print = true;
        s.set_policy(p);
    });
    let r = call(
        &client,
        "command_run",
        json!({"id": "device.connect", "params": {"address": "fake:/"}}),
    )
    .await;
    assert_eq!(
        envelope(&r)["error"]["code"],
        "forbidden",
        "fake printers only write below the roots"
    );
    let r = call(
        &client,
        "command_run",
        json!({"id": "device.connect", "params": {"address": address}}),
    )
    .await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));
    let r = call(&client, "print", json!({"address": address})).await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));
    assert!(
        out.join("job-0001/page-01.png").is_file(),
        "FakePrinter wrote the page"
    );

    // File roots.
    let r = call(
        &client,
        "document_save",
        json!({"path": "/tmp/../etc/labely-escape.labely"}),
    )
    .await;
    assert_eq!(envelope(&r)["error"]["code"], "forbidden");
    let r = call(
        &client,
        "document_save",
        json!({"path": root.join("a.labely")}),
    )
    .await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));

    // An atomic batch refuses steps it cannot roll back, before anything is written.
    let r = call(
        &client,
        "command_batch",
        json!({"steps": [
            {"id": "doc.save", "params": {"path": root.join("b.labely")}},
            {"id": "element.move", "params": {"id": 999, "x_mm": 1, "y_mm": 1}}
        ]}),
    )
    .await;
    assert_eq!(r.is_error, Some(true));
    let env = envelope(&r);
    assert_eq!(env["error"]["code"], "bad_params", "{env}");
    assert_eq!(env["error"]["param"], "steps.0.id");
    assert!(!root.join("b.labely").exists());

    // Generic tool, errors with hints, undo.
    let r = call(
        &client,
        "command_run",
        json!({"id": "element.add_txt", "params": {}}),
    )
    .await;
    let env = envelope(&r);
    assert_eq!(env["error"]["code"], "unknown_command");
    assert_eq!(env["error"]["accepted"][0], "element.add_text");
    let r = call(&client, "undo", json!({})).await;
    assert_eq!(envelope(&r)["result"]["label"], "agent label");

    client.cancel().await.ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn http_requires_token_and_local_origin() {
    let dir = tempfile::tempdir().unwrap();
    let (srv, _) = server(dir.path());
    let token = labely_mcp::connection::new_token().unwrap();
    let http = labely_mcp::http::serve(srv, 0, token.clone())
        .await
        .unwrap();

    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let post = |auth: Option<String>, origin: Option<&'static str>| {
        let c = reqwest::Client::new();
        let mut rq = c
            .post(&http.url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(body);
        if let Some(a) = auth {
            rq = rq.header("authorization", format!("Bearer {a}"));
        }
        if let Some(o) = origin {
            rq = rq.header("origin", o);
        }
        rq.send()
    };
    assert_eq!(post(None, None).await.unwrap().status(), 401);
    assert_eq!(
        post(Some("wrong".into()), None).await.unwrap().status(),
        401
    );
    assert_eq!(
        post(Some(token.clone()), Some("https://evil.example"))
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        post(Some(token.clone()), Some("http://localhost:5173"))
            .await
            .unwrap()
            .status(),
        200
    );

    // A real client through the bridge's transport.
    let info = labely_mcp::connection::ConnectionInfo {
        url: http.url.clone(),
        token,
        pid: 0,
    };
    let bridge = labely_mcp::bridge::connect(&info).await.unwrap();
    let (a, b) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let s = bridge.serve(a).await.unwrap();
        s.waiting().await.ok();
    });
    let client = ().serve(b).await.unwrap();
    let r = call(
        &client,
        "document_new",
        json!({"width_mm": 40, "height_mm": 20}),
    )
    .await;
    assert_eq!(envelope(&r)["ok"], true);
    let r = call(&client, "document_get", json!({})).await;
    assert_eq!(
        envelope(&r)["result"]["document"]["label"]["width_mm"],
        40.0
    );
    client.cancel().await.ok();
    http.shutdown();
}

/// Headless MCP: `job.cancel` and an edit are served while a waited `print` is in flight.
#[tokio::test(flavor = "multi_thread")]
async fn a_waited_print_can_be_cancelled_by_another_call() {
    let kit = labely_testkit::test_kit();
    let devices = kit.devices.clone();
    let server = LabelyMcp::new(Arc::new(LocalExecutor::new(kit.session)));
    let run = |id: &str, params: Value| {
        let (server, a) = (server.clone(), args(json!({"id": id, "params": params})));
        async move { envelope(&server.call("command_run", a).await) }
    };
    let new = json!({"width_mm": 40, "height_mm": 20, "printer_model": "test.fake"});
    assert_eq!(run("doc.new", new).await["ok"], true);
    let address = json!({"address": labely_testkit::FAKE_ADDRESS});
    assert_eq!(run("device.connect", address).await["ok"], true);

    devices.hold_prints(true);
    let print = tokio::spawn(run("print.submit", json!({})));
    let held = tokio::task::spawn_blocking(move || devices.wait_held());
    assert!(held.await.unwrap(), "the print reached the printer");

    let rect = json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5});
    let calls = async {
        assert_eq!(run("element.add_rect", rect).await["ok"], true);
        run("job.cancel", json!({"id": "job-1"})).await
    };
    let cancel = tokio::time::timeout(std::time::Duration::from_secs(5), calls)
        .await
        .expect("calls are served during the waited print");
    assert_eq!(cancel["ok"], true, "{cancel}");
    let printed = print.await.unwrap();
    assert_eq!(printed["error"]["code"], "cancelled", "{printed}");
}

/// A studio-side MCP server behind a TCP relay, so that `kill` ends it like a dead process:
/// the port and every open connection close at once, also in the middle of a call.
struct Studio {
    info: labely_mcp::connection::ConnectionInfo,
    http: labely_mcp::http::HttpServer,
    relay: tokio::task::JoinHandle<()>,
}

impl Studio {
    async fn start(exec: Arc<dyn labely_mcp::Executor>, pid: u32) -> Self {
        let token = labely_mcp::connection::new_token().unwrap();
        let http = labely_mcp::http::serve(LabelyMcp::new(exec), 0, token.clone())
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server = http.addr;
        let relay = tokio::spawn(async move {
            // Dropped with this task, which aborts every connection.
            let mut connections = tokio::task::JoinSet::new();
            while let Ok((mut agent, _)) = listener.accept().await {
                connections.spawn(async move {
                    if let Ok(mut studio) = tokio::net::TcpStream::connect(server).await {
                        tokio::io::copy_bidirectional(&mut agent, &mut studio)
                            .await
                            .ok();
                    }
                });
            }
        });
        let info = labely_mcp::connection::ConnectionInfo { url, token, pid };
        Self { info, http, relay }
    }

    async fn kill(self) {
        self.relay.abort();
        (&mut { self.relay }).await.ok();
        self.http.shutdown();
    }
}

/// A headless session that counts the commands it runs.
struct Counting {
    inner: LocalExecutor,
    calls: std::sync::atomic::AtomicUsize,
}

impl Counting {
    fn new() -> Arc<Self> {
        let session = Session::with_policy(
            labely_printers::default_services(),
            Policy::restricted(Vec::new()),
        );
        Arc::new(Self {
            inner: LocalExecutor::new(session),
            calls: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl labely_mcp::Executor for Counting {
    fn execute(&self, id: &str, params: Value) -> labely_core::Envelope {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.execute(id, params)
    }
}

type BridgeClient = rmcp::service::RunningService<rmcp::RoleClient, ()>;

/// An agent connected through a bridge that follows the connection file at `path`.
async fn bridged(studio: &Studio, path: &std::path::Path) -> BridgeClient {
    labely_mcp::connection::write(path, &studio.info).unwrap();
    let bridge = labely_mcp::bridge::connect(&studio.info)
        .await
        .unwrap()
        .follow(path.to_path_buf());
    let (a, b) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let s = bridge.serve(a).await.unwrap();
        s.waiting().await.ok();
    });
    ().serve(b).await.unwrap()
}

/// A call that must answer, whatever happened to the studio.
async fn call_soon(client: &BridgeClient, name: &str, a: Value) -> CallToolResult {
    tokio::time::timeout(std::time::Duration::from_secs(8), call(client, name, a))
        .await
        .expect("the bridge answers instead of hanging")
}

/// The text block is the envelope, and neither holds a bearer token.
fn assert_clean(r: &CallToolResult, tokens: &[&str]) {
    let env = envelope(r);
    let text = match r.content.first() {
        Some(ContentBlock::Text(t)) => t.text.clone(),
        other => panic!("no text block: {other:?}"),
    };
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), env);
    for token in tokens {
        assert!(!text.contains(token), "a token leaked: {text}");
    }
}

const LABEL: fn() -> Value = || json!({"width_mm": 40, "height_mm": 20});

/// The studio restarts on another port with a new token: the next call goes to the new one.
#[tokio::test(flavor = "multi_thread")]
async fn bridge_follows_a_restarted_studio() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-connection.json");
    let first = Studio::start(Counting::new(), 1001).await;
    let client = bridged(&first, &path).await;
    let r = call_soon(&client, "document_new", LABEL()).await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));
    assert_eq!(envelope(&r)["warnings"], json!([]));

    let old = first.info.clone();
    first.kill().await;
    let exec = Counting::new();
    let second = Studio::start(exec.clone(), 1002).await;
    assert_ne!(second.info.url, old.url);
    assert_ne!(second.info.token, old.token);
    labely_mcp::connection::write(&path, &second.info).unwrap();

    let r = call_soon(
        &client,
        "document_new",
        json!({"width_mm": 50, "height_mm": 30}),
    )
    .await;
    let env = envelope(&r);
    assert_eq!(env["ok"], true, "{env}");
    let warning = env["warnings"][0].as_str().unwrap();
    assert!(warning.contains("studio restarted"), "{warning}");
    assert_clean(&r, &[&old.token, &second.info.token]);
    assert_eq!(exec.calls(), 1);

    // The note comes once.
    let r = call_soon(&client, "document_get", json!({})).await;
    let env = envelope(&r);
    assert_eq!(env["result"]["document"]["label"]["width_mm"], 50.0);
    assert_eq!(env["warnings"], json!([]));
    client.cancel().await.ok();
}

/// What the old studio held is gone after a restart, and the error says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_that_lost_the_document_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-connection.json");
    let first = Studio::start(Counting::new(), 1001).await;
    let client = bridged(&first, &path).await;
    let r = call_soon(&client, "document_new", LABEL()).await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));

    let old = first.info.clone();
    first.kill().await;
    let second = Studio::start(Counting::new(), 1002).await;
    labely_mcp::connection::write(&path, &second.info).unwrap();

    let r = call_soon(&client, "document_get", json!({})).await;
    assert_eq!(r.is_error, Some(true));
    let env = envelope(&r);
    assert_eq!(env["error"]["code"], "no_document", "{env}");
    let hint = env["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("studio restarted"), "{hint}");
    assert!(
        hint.contains("doc.new"),
        "the studio's own hint stays: {hint}"
    );
    assert_clean(&r, &[&old.token, &second.info.token]);
    client.cancel().await.ok();
}

/// A "studio" whose commands never finish until the test ends.
struct Stuck {
    calls: std::sync::atomic::AtomicUsize,
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl labely_mcp::Executor for Stuck {
    fn execute(&self, _id: &str, _params: Value) -> labely_core::Envelope {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.entered.send(()).ok();
        self.release.lock().unwrap().recv().ok();
        labely_core::Envelope::failure(labely_core::CommandError::internal("released"))
    }
}

/// The studio dies while it runs a call: the call fails with an envelope and is not sent
/// again, neither to the old studio nor to the next one.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_flight_fails_once_and_is_not_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-connection.json");
    let (entered, entered_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    let stuck = Arc::new(Stuck {
        calls: std::sync::atomic::AtomicUsize::new(0),
        entered,
        release: std::sync::Mutex::new(release_rx),
    });
    let first = Studio::start(stuck.clone(), 1001).await;
    let client = Arc::new(bridged(&first, &path).await);

    let pending = tokio::spawn({
        let client = client.clone();
        async move { call_soon(&client, "document_new", LABEL()).await }
    });
    let reached = tokio::task::spawn_blocking(move || {
        entered_rx.recv_timeout(std::time::Duration::from_secs(5))
    });
    reached.await.unwrap().expect("the call reached the studio");
    let old = first.info.clone();
    first.kill().await;

    let r = pending.await.unwrap();
    assert_eq!(r.is_error, Some(true));
    let env = envelope(&r);
    assert_eq!(env["error"]["code"], "cancelled", "{env}");
    let message = env["error"]["message"].as_str().unwrap();
    assert!(message.contains("may or may not"), "{message}");
    assert!(
        env["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("document_get")
    );
    assert_clean(&r, &[&old.token]);

    let exec = Counting::new();
    let second = Studio::start(exec.clone(), 1002).await;
    labely_mcp::connection::write(&path, &second.info).unwrap();
    let r = call_soon(&client, "document_get", json!({})).await;
    assert_eq!(envelope(&r)["error"]["code"], "no_document");
    assert_eq!(exec.calls(), 1, "only document_get reached the new studio");
    assert_eq!(stuck.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    drop(release);
}

/// The studio is gone and stays gone: every call answers with a hint, with the stale
/// connection file and without one. When a studio comes back, calls work again.
#[tokio::test(flavor = "multi_thread")]
async fn a_studio_that_is_gone_gives_an_envelope_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-connection.json");
    let first = Studio::start(Counting::new(), 1001).await;
    let client = bridged(&first, &path).await;
    let old = first.info.clone();
    first.kill().await;

    // The first call finds the port closed, the second a stale file, the third no file.
    for round in 0..3 {
        if round == 2 {
            std::fs::remove_file(&path).unwrap();
        }
        let r = call_soon(&client, "document_new", LABEL()).await;
        assert_eq!(r.is_error, Some(true));
        let env = envelope(&r);
        assert_eq!(env["ok"], false);
        assert_eq!(env["error"]["code"], "disabled", "round {round}: {env}");
        let hint = env["error"]["hint"].as_str().unwrap();
        assert!(hint.contains("--headless"), "{hint}");
        assert_clean(&r, &[&old.token]);
    }

    let second = Studio::start(Counting::new(), 1002).await;
    labely_mcp::connection::write(&path, &second.info).unwrap();
    let r = call_soon(&client, "document_new", LABEL()).await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));
    client.cancel().await.ok();
}

/// A second studio rewrites the connection file while the first still runs: the session
/// stays with the first.
#[tokio::test(flavor = "multi_thread")]
async fn bridge_stays_with_a_studio_that_still_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-connection.json");
    let first = Studio::start(Counting::new(), 1001).await;
    let client = bridged(&first, &path).await;
    let r = call_soon(&client, "document_new", LABEL()).await;
    assert_eq!(envelope(&r)["ok"], true, "{:?}", envelope(&r));

    let exec = Counting::new();
    let second = Studio::start(exec.clone(), 1002).await;
    labely_mcp::connection::write(&path, &second.info).unwrap();
    let r = call_soon(&client, "document_get", json!({})).await;
    let env = envelope(&r);
    assert_eq!(
        env["result"]["document"]["label"]["width_mm"], 40.0,
        "{env}"
    );
    assert_eq!(env["warnings"], json!([]));
    assert_eq!(exec.calls(), 0);
    client.cancel().await.ok();
}
