//! The studio's MCP server: Streamable HTTP on loopback; calls reach the UI thread over a
//! channel with a deadline (ADR-0005). A command that waits for a printer or the print queue
//! (`CommandMeta::detached`) comes back with a detached session and runs on the thread of
//! the call, without a deadline. A batch with such commands does not hold the UI thread either:
//! a non-atomic one sends its steps as calls of their own, an atomic one runs on a copy that
//! the UI thread takes over at its end. `POST /print` jobs that bring their template run in a
//! session of their own, off the UI thread (ADR-0051).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use labely_core::commands::meta::execute_split;
use labely_core::{CommandError, Envelope, Session};
use labely_mcp::connection::{self, ConnectionInfo};
use labely_mcp::http::HttpServer;
use labely_mcp::{Executor, LabelyMcp};
use serde_json::Value;

use crate::agent_folders::AgentFolders;

/// How long an agent call may wait for the UI thread. A detached command waits only for its
/// start, so a print may take longer.
pub const DEADLINE: Duration = Duration::from_secs(30);

/// One agent command waiting for the UI thread.
#[derive(Debug)]
pub struct McpCall {
    pub id: String,
    pub params: Value,
    /// Set when the command ran already, on a copy, and only its edit is to be taken over.
    pub edit: Option<Box<BatchEdit>>,
    deadline: Instant,
    reply: SyncSender<Answer>,
}

/// What an atomic batch did on a copy of the session ([`Session::adopt_batch`]).
#[derive(Debug)]
pub struct BatchEdit {
    pub base: Session,
    pub edited: Session,
    /// The answer once the edit is taken over.
    pub env: Envelope,
}

/// What the UI thread answers to a call.
enum Answer {
    Done(Box<Envelope>),
    /// Run the command on the calling thread.
    Run(Box<DetachedCall>),
}

/// A detached agent command, checked against the policy its session carries.
struct DetachedCall {
    session: Session,
    /// A second copy from the same moment, when the edits are to be taken over.
    base: Option<Session>,
    params: Value,
    report: Report,
}

impl DetachedCall {
    /// `adopt` hands the edits of a successful batch to the UI thread.
    fn run(mut self, adopt: impl FnOnce(BatchEdit) -> Envelope) -> Envelope {
        let mut env = self.session.execute(&self.report.done.id, self.params);
        if env.ok
            && let Some(base) = self.base
        {
            env = adopt(BatchEdit {
                base,
                edited: self.session,
                env,
            });
        }
        self.report.done.ok = env.ok;
        env
    }
}

/// A detached agent command that ended, for the agent log.
#[derive(Debug, Clone)]
pub struct AgentDone {
    pub id: String,
    pub ok: bool,
}

/// Tells the UI thread that a detached command ended, also when it panicked or its caller
/// had given up before it started.
struct Report {
    done: AgentDone,
    tx: Sender<AgentDone>,
    ctx: egui::Context,
}

impl Drop for Report {
    fn drop(&mut self) {
        // The app may be gone already.
        let _ = self.tx.send(self.done.clone());
        self.ctx.request_repaint();
    }
}

impl McpCall {
    pub fn expired(&self) -> bool {
        Instant::now() > self.deadline
    }

    pub fn reply(self, env: Envelope) {
        // The caller may have timed out already.
        let _ = self.reply.send(Answer::Done(Box::new(env)));
    }

    /// Let the calling thread run the command on `session`, a detached copy under the agent
    /// policy; `done` hears how it ended. With `base`, another copy from the same moment, the
    /// edits come back as a call with [`McpCall::edit`].
    pub fn run_detached(
        self,
        session: Session,
        base: Option<Session>,
        done: Sender<AgentDone>,
        ctx: &egui::Context,
    ) {
        let report = Report {
            done: AgentDone {
                id: self.id,
                ok: false,
            },
            tx: done,
            ctx: ctx.clone(),
        };
        let _ = self.reply.send(Answer::Run(Box::new(DetachedCall {
            session,
            base,
            params: self.params,
            report,
        })));
    }
}

/// What a `POST /print` job with a template runs on: the studio's services and print queue
/// under the agent policy, and the live state of "Allow agents to print".
#[derive(Debug)]
pub struct PrintJobs {
    /// A session without documents; each job gets a sibling.
    pub seed: Session,
    /// The folders agents may use now.
    pub folders: AgentFolders,
    /// Mirrors `UiState::allow_agent_print`; the app stores it every frame.
    pub allow_print: Arc<AtomicBool>,
}

struct StudioExecutor {
    tx: std::sync::Mutex<Sender<McpCall>>,
    ctx: egui::Context,
    jobs: Mutex<PrintJobs>,
    /// [`DEADLINE`], shorter in tests.
    deadline: Duration,
}

impl StudioExecutor {
    /// Ask the UI thread, and wait until the deadline for its answer.
    fn ask(&self, id: &str, params: Value, edit: Option<Box<BatchEdit>>) -> Answer {
        let failed = |e| Answer::Done(Box::new(Envelope::failure(e)));
        let (reply, rx) = sync_channel(1);
        let call = McpCall {
            id: id.to_owned(),
            params,
            edit,
            deadline: Instant::now() + self.deadline,
            reply,
        };
        let sent = self
            .tx
            .lock()
            .map(|tx| tx.send(call).is_ok())
            .unwrap_or(false);
        if !sent {
            return failed(CommandError::internal("the studio is shutting down"));
        }
        self.ctx.request_repaint();
        rx.recv_timeout(self.deadline).unwrap_or_else(|_| {
            failed(
                CommandError::new(
                    labely_core::ErrorCode::Cancelled,
                    "the studio did not answer in time",
                )
                .with_hint("the user may be dragging or in a dialog; retry shortly"),
            )
        })
    }

    fn call(&self, id: &str, params: Value) -> Envelope {
        match self.ask(id, params, None) {
            Answer::Done(env) => *env,
            Answer::Run(call) => {
                call.run(
                    |edit| match self.ask(id, Value::Null, Some(Box::new(edit))) {
                        Answer::Done(env) => *env,
                        Answer::Run(_) => {
                            Envelope::failure(CommandError::internal("the batch was not applied"))
                        }
                    },
                )
            }
        }
    }
}

impl Executor for StudioExecutor {
    fn execute(&self, id: &str, params: Value) -> Envelope {
        execute_split(id, &params, &mut |id, params| self.call(id, params))
            .unwrap_or_else(|| self.call(id, params))
    }

    fn job_session(&self) -> Option<Session> {
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        let mut policy = jobs.folders.policy();
        policy.allow_print = jobs.allow_print.load(Ordering::Relaxed);
        Some(jobs.seed.sibling(policy))
    }
}

/// Running MCP server plus its inbox.
pub struct McpHost {
    pub inbox: Receiver<McpCall>,
    pub url: String,
    pub conn_path: PathBuf,
    server: HttpServer,
    /// `None` only while dropping.
    rt: Option<tokio::runtime::Runtime>,
}

impl std::fmt::Debug for McpHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpHost").field("url", &self.url).finish()
    }
}

impl McpHost {
    /// Serve on `127.0.0.1:port` (any free port if taken) and write the connection file.
    pub fn start(
        ctx: egui::Context,
        port: u16,
        conn_path: PathBuf,
        jobs: PrintJobs,
    ) -> Result<Self, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let (tx, inbox) = channel();
        let exec = StudioExecutor {
            tx: std::sync::Mutex::new(tx),
            ctx,
            jobs: Mutex::new(jobs),
            deadline: DEADLINE,
        };
        let token = connection::new_token().map_err(|e| e.to_string())?;
        let server = LabelyMcp::new(std::sync::Arc::new(exec));
        let srv = rt.block_on(async {
            match labely_mcp::http::serve(server.clone(), port, token.clone()).await {
                Ok(s) => Ok(s),
                Err(_) if port != 0 => labely_mcp::http::serve(server, 0, token.clone()).await,
                Err(e) => Err(e),
            }
        });
        let server = srv.map_err(|e| e.to_string())?;
        connection::write(
            &conn_path,
            &ConnectionInfo {
                url: server.url.clone(),
                token,
                pid: std::process::id(),
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            inbox,
            url: server.url.clone(),
            conn_path,
            server,
            rt: Some(rt),
        })
    }
}

impl Drop for McpHost {
    fn drop(&mut self) {
        self.server.shutdown();
        connection::remove_own(&self.conn_path);
        // Dropping a runtime waits for its blocking calls, and an agent may be waiting for a
        // long print.
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use labely_core::Policy;
    use serde_json::json;

    use super::*;
    use crate::app::StudioOptions;
    use crate::prefs::Prefs;

    /// Issue #261: the deadline covers the wait for the UI thread, not the print.
    #[test]
    fn a_print_longer_than_the_deadline_is_answered() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new(labely_printers::desktop_services());
        let address = format!("fake:{}?delay_ms=1500", dir.path().join("out").display());
        for (id, params) in [
            ("doc.new", json!({"width_mm": 20, "height_mm": 10})),
            ("device.connect", json!({"address": address})),
        ] {
            let env = session.execute(id, params);
            assert!(env.ok, "{id}: {:?}", env.error);
        }
        let (tx, inbox) = channel();
        let exec = StudioExecutor {
            tx: Mutex::new(tx),
            ctx: egui::Context::default(),
            jobs: Mutex::new(PrintJobs {
                seed: session.sibling(Policy::default()),
                folders: AgentFolders::new(&StudioOptions::default(), &Prefs::default()),
                allow_print: Arc::default(),
            }),
            deadline: Duration::from_millis(1000),
        };
        let agent =
            std::thread::spawn(move || exec.execute("print.submit", json!({"address": address})));
        let (done, ended) = channel();
        inbox.recv().unwrap().run_detached(
            session.detached(),
            None,
            done,
            &egui::Context::default(),
        );
        let env = agent.join().unwrap();
        assert!(env.ok, "{:?}", env.error);
        assert_eq!(env.result.unwrap()["state"], "done");
        let end = ended.recv().unwrap();
        assert_eq!((end.id.as_str(), end.ok), ("print.submit", true));
    }
}
