//! An agent on the open document over MCP, and what it may touch.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{GatedHub, ScriptedPicker, harness, options, tap};

#[test]
fn agent_edits_the_open_document_live() {
    let dir = tempfile::tempdir().unwrap();
    let conn = dir.path().join("mcp-connection.json");
    let root = dir.path().canonicalize().unwrap();
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            mcp: true,
            mcp_port: 0,
            agent_roots: vec![root.clone()],
            connection_file: Some(conn.clone()),
            ..options()
        },
    ));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    assert!(h.state().mcp_url().is_some(), "{:?}", h.state().ui.status);
    let info = labely_mcp::connection::read(&conn)
        .unwrap()
        .expect("connection file");

    let printed = root.join("out");
    let address = format!("fake:{}", printed.display());
    let agent = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            use rmcp::ServiceExt;
            use rmcp::model::CallToolRequestParams;
            use rmcp::transport::StreamableHttpClientTransport;
            use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
            let t = StreamableHttpClientTransport::from_config(
                StreamableHttpClientTransportConfig::with_uri(info.url.clone())
                    .auth_header(info.token.clone()),
            );
            let client = ().serve(t).await.unwrap();
            let call = |name: &str, a: serde_json::Value| {
                let p = CallToolRequestParams::new(name.to_owned())
                    .with_arguments(a.as_object().cloned().unwrap());
                let c = &client;
                async move { c.call_tool(p).await.unwrap().structured_content.unwrap() }
            };
            let mut out = Vec::new();
            out.push(call("document_new", json!({"width_mm": 40, "height_mm": 25})).await);
            out.push(
                call(
                    "command_batch",
                    json!({"steps": [
                        {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 36, "height_mm": 8, "text": "From the agent"}},
                        {"id": "element.add_code2d", "params": {"x_mm": 2, "y_mm": 11, "width_mm": 12, "height_mm": 12, "data": "42"}},
                        {"id": "selection.set", "params": {"ids": ["$1.id"]}}
                    ]}),
                )
                .await,
            );
            out.push(call("render_preview", json!({})).await);
            out.push(call("check", json!({})).await);
            out.push(call("command_run", json!({"id": "device.connect", "params": {"address": address}})).await);
            out.push(call("print", json!({"address": address})).await);
            // The user ticks "Allow agents to print"; then the same call goes through.
            let mut last = json!(null);
            for _ in 0..200 {
                last = call("print", json!({"address": address})).await;
                if last["ok"] == true {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            out.push(last);
            client.cancel().await.ok();
            out
        })
    });
    while !agent.is_finished() {
        if h.state()
            .ui
            .agent_log
            .iter()
            .any(|l| l.contains("print.submit"))
        {
            h.state_mut().ui.allow_agent_print = true;
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let out = agent.join().unwrap();
    for (i, env) in out.iter().take(5).enumerate() {
        assert_eq!(env["ok"], true, "call {i}: {env}");
    }
    assert_eq!(
        out[5]["error"]["code"], "forbidden",
        "printing is off until the user allows it"
    );
    assert_eq!(out[6]["ok"], true, "after the user allowed it: {}", out[6]);
    assert!(printed.join("job-0001/page-01.png").is_file());
    h.run();
    let app = h.state();
    let doc = app.session.doc(None).unwrap();
    assert_eq!(doc.elements().count(), 2, "the user sees the agent's label");
    assert_eq!(app.selection().len(), 1);
    assert!(app.ui.agent_log.iter().any(|l| l.contains("command.batch")));
    assert!(
        h.query_by_label_contains("From the agent").is_some(),
        "layers list shows it"
    );
}

/// Issue #265: agents get one folder by default, the user adds and removes folders in the
/// settings, and Labely's own files and hidden ones stay closed.
#[test]
fn agent_folders_are_narrow_and_the_users_choice() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let default = home.join("Documents").join("Labely");
    let more = home.join("more");
    std::fs::create_dir_all(more.join(".ssh")).unwrap();
    std::fs::write(more.join(".ssh/id_rsa"), "name\nsecret\n").unwrap();
    std::fs::write(home.join("list.csv"), "name\nAda\n").unwrap();
    let prefs = more.join("studio.json");
    let picker = std::sync::Arc::new(ScriptedPicker::default());
    let opts = || StudioOptions {
        agent_default_folder: Some(default.clone()),
        prefs_file: Some(prefs.clone()),
        file_picker: Some(picker.clone()),
        ..options()
    };
    let save = |app: &mut LabelyApp, path: &std::path::Path| {
        let env = app.run_as_agent("doc.save", json!({ "path": path }));
        env.error.map(|e| e.code.as_str().to_owned())
    };
    let forbidden = Some("forbidden".to_owned());

    let mut app = LabelyApp::new(None, opts());
    assert!(!default.exists(), "not created before an agent needs it");
    app.run_as_agent("doc.new", json!({"width_mm": 30, "height_mm": 15}));
    assert_eq!(save(&mut app, &default.join("a.labely")), None);
    assert_eq!(save(&mut app, &home.join("a.labely")), forbidden);
    assert_eq!(save(&mut app, &more.join("a.labely")), forbidden);
    let csv = json!({ "path": home.join("list.csv") });
    assert!(!app.run_as_agent("data.attach_csv", csv.clone()).ok);
    assert!(
        app.run("data.attach_csv", csv).ok,
        "the user is not limited"
    );

    // Settings: add a folder, then remove the default one. `POST /print` jobs hold a clone.
    let jobs = app.agent_folders.clone();
    let mut h = harness(app);
    h.run();
    h.state_mut().ui.home = true;
    h.run();
    h.get_by_label("Settings").click();
    h.run();
    picker.answer(Some(&more));
    tap(&mut h, "Add folder…");
    h.run();
    let name = default.display().to_string();
    let path = h.get_by_label(&name).rect();
    let remove = h.get_by_label(&format!("Remove {name}")).rect();
    assert!(path.width() > 20.0 && path.right() <= remove.left());
    tap(&mut h, &format!("Remove {name}"));
    h.run();
    let app = h.state_mut();
    assert_eq!(app.agent_folders.list(), std::slice::from_ref(&more));
    assert_eq!(jobs.list(), std::slice::from_ref(&more));
    assert_eq!(save(app, &more.join("b.labely")), None);
    assert_eq!(save(app, &default.join("b.labely")), forbidden);
    assert_eq!(
        save(app, &prefs),
        forbidden,
        "the preferences hold the list"
    );
    let key = json!({ "path": more.join(".ssh/id_rsa") });
    assert!(!app.run_as_agent("data.attach_csv", key).ok);
    drop(h);

    // Kept for the next run; `--agent-root` replaces them for one.
    let app = LabelyApp::new(None, opts());
    assert_eq!(app.agent_folders.list(), [more]);
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            agent_roots: vec![home.clone()],
            ..opts()
        },
    );
    app.remove_agent_folder(&home);
    assert_eq!(app.agent_folders.list(), [home]);
}

/// A window on `hub` that serves agents, and its connection details.
fn agent_harness(
    hub: &std::sync::Arc<GatedHub>,
    dir: &std::path::Path,
) -> (
    Harness<'static, LabelyApp>,
    labely_mcp::connection::ConnectionInfo,
) {
    let conn = dir.join("mcp-connection.json");
    let mut h = harness(hub.app(StudioOptions {
        mcp_port: 0,
        agent_roots: vec![dir.to_path_buf()],
        connection_file: Some(conn.clone()),
        ..options()
    }));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    let info = labely_mcp::connection::read(&conn).unwrap().unwrap();
    (h, info)
}

/// An agent on a thread of its own that makes one `command_run` call.
fn agent_call(
    info: &labely_mcp::connection::ConnectionInfo,
    id: &str,
    params: serde_json::Value,
) -> std::thread::JoinHandle<Option<serde_json::Value>> {
    use rmcp::ServiceExt;
    use rmcp::model::CallToolRequestParams;
    use rmcp::transport::StreamableHttpClientTransport;
    use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
    let config = StreamableHttpClientTransportConfig::with_uri(info.url.clone())
        .auth_header(info.token.clone());
    let args = json!({"id": id, "params": params});
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let t = StreamableHttpClientTransport::from_config(config);
            let client = ().serve(t).await.ok()?;
            let p = CallToolRequestParams::new("command_run")
                .with_arguments(args.as_object().cloned().unwrap());
            client.call_tool(p).await.ok()?.structured_content
        })
    })
}

/// Step frames, as the window does, until `done`.
fn frames_until(h: &mut Harness<'static, LabelyApp>, mut done: impl FnMut(&LabelyApp) -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !done(h.state()) {
        assert!(std::time::Instant::now() < until, "nothing happened");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

/// Issue #261: an agent's scan that does not come back leaves the window and other agent
/// calls alone.
#[test]
fn slow_agent_device_commands_do_not_freeze_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let hub = GatedHub::new(&["sim:found"]);
    hub.open_later();
    let (mut h, info) = agent_harness(&hub, dir.path());
    let scan = agent_call(&info, "device.scan", json!({}));
    frames_until(&mut h, |_| hub.called());

    let edit = agent_call(&info, "doc.new", json!({"width_mm": 40, "height_mm": 25}));
    frames_until(&mut h, |_| edit.is_finished());
    assert_eq!(edit.join().unwrap().unwrap()["ok"], true);
    assert!(h.state().session.doc(None).is_some());
    // The print switch holds off the UI thread as well.
    let print = agent_call(&info, "print.submit", json!({"address": "sim:found"}));
    frames_until(&mut h, |_| print.is_finished());
    assert_eq!(print.join().unwrap().unwrap()["error"]["code"], "forbidden");
    assert!(!hub.is_open() && !scan.is_finished(), "the window froze");

    hub.set_open(true);
    frames_until(&mut h, |app| {
        app.ui.agent_log.iter().any(|l| l == "✔ device.scan")
    });
    let env = scan.join().unwrap().unwrap();
    assert_eq!(env["result"]["devices"][0]["address"], "sim:found");
}

/// Issue #342: a batch with printer commands does not freeze the window either, and never
/// overwrites what the user does meanwhile.
#[test]
fn agent_batches_with_printer_commands_do_not_freeze_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let hub = GatedHub::new(&["sim:found"]);
    hub.set_open(true);
    let (mut h, info) = agent_harness(&hub, dir.path());
    let app = h.state_mut();
    assert!(app.run("device.connect", json!({"address": "sim:"})).ok);
    let size = json!({"width_mm": 40, "height_mm": 25});
    assert!(app.run("doc.new", size).ok);
    let rect = json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5});
    let count = |app: &LabelyApp| app.session.doc(None).unwrap().elements().count();

    // (step that waits, atomic, the user edits meanwhile) -> elements the batch adds
    for (id, atomic, edits, added) in [
        ("device.scan", false, true, 2),
        ("device.settings", true, false, 2),
        ("device.settings", true, true, 0),
    ] {
        let what = format!("{id} atomic {atomic} edits {edits}");
        hub.set_open(false);
        hub.open_later();
        hub.calls.store(0, std::sync::atomic::Ordering::SeqCst);
        let before = count(h.state());
        let add = json!({"id": "element.add_rect", "params": rect});
        let batch = json!({"atomic": atomic, "steps": [add, {"id": id, "params": {}}, add]});
        let agent = agent_call(&info, "command.batch", batch);
        frames_until(&mut h, |_| hub.called());
        h.step();
        assert!(!hub.is_open() && !agent.is_finished(), "{what}: it froze");
        if edits {
            assert!(h.state_mut().run("element.add_rect", rect.clone()).ok);
        }
        hub.set_open(true);
        frames_until(&mut h, |_| agent.is_finished());
        let env = agent.join().unwrap().unwrap();
        assert_eq!(env["ok"], added > 0, "{what}: {env}");
        if added == 0 {
            assert_eq!(env["error"]["code"], "cancelled", "{what}: {env}");
        }
        assert_eq!(
            count(h.state()),
            before + added + usize::from(edits),
            "{what}"
        );
    }
    h.step();
    assert!(
        h.state()
            .ui
            .agent_log
            .iter()
            .any(|l| l == "✖ command.batch"),
        "{:?}",
        h.state().ui.agent_log
    );
}

/// Issue #261: an agent that waits for a printer does not hold up closing the studio.
#[test]
fn the_studio_closes_while_an_agent_waits_for_a_printer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = GatedHub::new(&[]);
    hub.open_later();
    let (mut h, info) = agent_harness(&hub, dir.path());
    // Not joined: rmcp's client retries a lost studio for ever.
    let _agent = agent_call(&info, "device.scan", json!({}));
    frames_until(&mut h, |_| hub.called());
    drop(h);
    assert!(!hub.is_open(), "closing waited for the agent");
    hub.set_open(true);
}
