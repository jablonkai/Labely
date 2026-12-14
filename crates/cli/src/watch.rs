//! `labely watch`: print each data file dropped into a folder, then file it away (ADR-0051).
//!
//! The folder is polled, which behaves the same on every platform and on network shares. A
//! file is taken when it has stopped changing, moved to `processing` before anything is
//! printed, and from there to `done` or `failed`. A file is therefore printed at most once,
//! also when the watcher is killed or a move fails.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use labely_core::session::Session;
use labely_core::{CommandError, Envelope, ErrorCode, Policy};
use labely_i18n::{Arg, I18n};
use serde_json::{Value, json};

/// Subfolder of the files that printed.
pub const DONE: &str = "done";
/// Subfolder of the files that did not print, each with an `.error.txt` beside it.
pub const FAILED: &str = "failed";
/// Subfolder a file is in while it prints.
pub const PROCESSING: &str = "processing";

/// The lock file in the watched folder: one watcher per folder. Hidden, so never a data file.
pub const LOCK: &str = ".labely-watch.lock";

/// File extensions that are data files; every other file in the folder is left alone.
const DATA_EXTENSIONS: [&str; 8] = ["csv", "tsv", "xlsx", "xlsm", "xls", "ods", "vcf", "vcard"];

/// What `labely watch` was asked to do.
#[derive(Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub template: PathBuf,
    pub printer: String,
    /// `print.submit` params without the address.
    pub print: Value,
    /// Print what is ready and exit.
    pub once: bool,
    pub interval: Duration,
    /// How long a file must have been unchanged before it is taken.
    pub settle: Duration,
    /// One JSON object per line on stdout instead of text.
    pub json: bool,
}

/// The command that attaches a data file, by its extension: `data.attach_xlsx` for a
/// spreadsheet, `data.attach_vcard` for contacts (.vcf), else `data.attach_csv`.
pub fn attach_command(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "ods" => "data.attach_xlsx",
        "vcf" | "vcard" => "data.attach_vcard",
        _ => "data.attach_csv",
    }
}

/// A data file somebody may still be writing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    name: OsString,
    len: u64,
    modified: SystemTime,
}

/// Whether a file name is one the watcher takes: a data extension, and not hidden or a
/// temporary name (`.name`, `~$name`, `name~`).
fn is_data_name(name: &str) -> bool {
    if name.starts_with('.') || name.starts_with('~') || name.ends_with('~') {
        return false;
    }
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|e| DATA_EXTENSIONS.contains(&e.as_str()))
}

/// The data files directly in `dir`, oldest first. Subfolders (so `done`, `failed` and
/// `processing`), links and other files are not looked at.
fn scan(dir: &Path) -> std::io::Result<Vec<Candidate>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        if !name.to_str().is_some_and(is_data_name) {
            continue;
        }
        // Not followed: a link is not a data file.
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        out.push(Candidate {
            name,
            len: meta.len(),
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    out.sort_by(|a, b| (a.modified, &a.name).cmp(&(b.modified, &b.name)));
    Ok(out)
}

/// Remembers what each file looked like, to tell a finished file from a growing one.
#[derive(Debug, Default)]
struct Settled {
    seen: HashMap<OsString, (u64, SystemTime, Instant)>,
}

impl Settled {
    /// The candidates that are complete as far as can be seen: not empty, and unchanged for
    /// `settle`. A one-shot run has only the modification time to go by. A watcher also
    /// wants the same size and time on two polls in a row, and then accepts either an old
    /// enough modification time or having seen the file unchanged for long enough itself
    /// (for a writer whose clock is ahead).
    fn ready(&mut self, found: &[Candidate], settle: Duration, once: bool) -> Vec<Candidate> {
        let now = SystemTime::now();
        let tick = Instant::now();
        self.seen
            .retain(|name, _| found.iter().any(|c| &c.name == name));
        let mut out = Vec::new();
        for c in found {
            let aged = now.duration_since(c.modified).is_ok_and(|a| a >= settle);
            if once {
                if c.len > 0 && aged {
                    out.push(c.clone());
                }
                continue;
            }
            match self.seen.get(&c.name) {
                Some(&(len, modified, since)) if len == c.len && modified == c.modified => {
                    if c.len > 0 && (aged || tick.duration_since(since) >= settle) {
                        out.push(c.clone());
                    }
                }
                _ => {
                    self.seen.insert(c.name.clone(), (c.len, c.modified, tick));
                }
            }
        }
        out
    }
}

/// A name in `dir` that is free: `name`, else `stem-2.ext`, `stem-3.ext`, ….
fn free_name(dir: &Path, name: &OsString) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name.as_os_str());
    let mut n = 2u64;
    loop {
        let mut candidate = stem.to_os_string();
        candidate.push(format!("-{n}"));
        if let Some(ext) = path.extension() {
            candidate.push(".");
            candidate.push(ext);
        }
        let p = dir.join(candidate);
        if !exists(&p) {
            return p;
        }
        n += 1;
    }
}

/// Move `from` into `dir` under a free name, without ever replacing a file that is there.
/// A hard link fails when its name is taken, which a rename does not; where links are not
/// supported (FAT, some shares) it falls back to a rename onto a name that was free a moment
/// ago, which is safe because the folder lock leaves one watcher per folder.
fn move_new(from: &Path, dir: &Path, name: &OsString) -> std::io::Result<PathBuf> {
    let mut to = free_name(dir, name);
    for _ in 0..1000 {
        match std::fs::hard_link(from, &to) {
            Ok(()) => {
                if let Err(e) = std::fs::remove_file(from) {
                    tracing::warn!("cannot remove {}: {e}", from.display());
                }
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                to = free_name(dir, name);
            }
            Err(_) => break,
        }
    }
    std::fs::rename(from, &to)?;
    Ok(to)
}

/// Whether a failed claim means "not now": the file is gone (taken or removed), or, on
/// Windows, a writer still holds it. Any other error will not go away by waiting.
fn is_busy(e: &std::io::Error) -> bool {
    if e.kind() == std::io::ErrorKind::NotFound {
        return true;
    }
    // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33))
}

/// Whether something is at `p`, a dangling link included.
fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn error_note(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".error.txt");
    file.with_file_name(name)
}

/// What happened to one file.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Printed,
    Failed,
    /// Somebody still holds the file; it stays where it is.
    Busy,
    /// The file cannot be claimed and waiting will not help; it stays where it is.
    Blocked,
    /// The printer is gone and nothing was printed; the file is back in the folder.
    PrinterGone,
}

#[derive(Debug, Default)]
struct Counts {
    printed: u64,
    failed: u64,
    /// Files that could not be claimed (not counting the busy ones).
    blocked: u64,
}

struct Watcher<'a> {
    opts: &'a Options,
    i18n: &'a I18n,
    /// Canonical watch folder.
    dir: PathBuf,
    /// Canonical template path.
    template: String,
    /// Holds the services (so the printer connection) and the print queue; every file is
    /// printed in a sibling of it.
    base: Session,
    counts: Counts,
    /// Files whose failed claim has been reported, so it is said once and not on every poll.
    blocked: std::collections::HashSet<OsString>,
    /// The exclusive lock on [`LOCK`], held until the watcher ends. The system releases it
    /// when the process dies, so a crash leaves no stale lock.
    _lock: std::fs::File,
}

/// `title [code] (command): message`, with the hint on a second line.
fn describe(i18n: &I18n, id: &str, e: &CommandError) -> String {
    let code = e.code.as_str();
    let mut text = format!("{} [{code}] ({id}): {}", i18n.error_title(code), e.message);
    if let Some(h) = &e.hint {
        text.push_str(&format!("\n{}: {h}", i18n.t("cli-hint")));
    }
    text
}

fn internal(id: &str) -> CommandError {
    CommandError::internal(format!("{id} failed without an error"))
}

/// Run a command; the error names the command it came from.
fn step(session: &mut Session, id: &'static str, params: Value) -> Result<Envelope, Failure> {
    let env = session.execute(id, params);
    if env.ok {
        return Ok(env);
    }
    Err(Failure {
        id,
        error: env.error.unwrap_or_else(|| internal(id)),
    })
}

#[derive(Debug)]
struct Failure {
    id: &'static str,
    error: CommandError,
}

impl<'a> Watcher<'a> {
    fn new(opts: &'a Options, i18n: &'a I18n, services: labely_core::Services) -> Result<Self> {
        let dir = opts
            .dir
            .canonicalize()
            .with_context(|| format!("watch folder {}", opts.dir.display()))?;
        if !dir.is_dir() {
            bail!("{} is not a folder", opts.dir.display());
        }
        let lock_path = dir.join(LOCK);
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .with_context(|| format!("creating {}", lock_path.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let shown = dir.display().to_string();
                bail!(i18n.t_args("cli-watch-locked", &[("dir", Arg::Str(&shown))]));
            }
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(e).with_context(|| format!("locking {}", lock_path.display()));
            }
        }
        let template = opts
            .template
            .canonicalize()
            .with_context(|| format!("template {}", opts.template.display()))?;
        // File commands may read the folder and the template's folder, nothing else: a data
        // file comes from another system (ADR-0012). A fake printer writes its pages to a
        // directory, which is the user's own choice.
        let mut roots = vec![dir.clone()];
        roots.extend(template.parent().map(Path::to_path_buf));
        if let Some(rest) = opts.printer.strip_prefix("fake:") {
            // Made now, so that the root is its real path: a root that does not exist is
            // only normalised by name, and a path through a link would then be refused.
            let spool = PathBuf::from(labely_core::address::split_query(rest).0);
            std::fs::create_dir_all(&spool)
                .with_context(|| format!("creating {}", spool.display()))?;
            roots.push(spool.canonicalize().unwrap_or(spool));
        }
        let mut policy = Policy::restricted(roots);
        policy.allow_print = true;
        let mut base = Session::with_policy(services, policy);
        let data = labely_mcp::connection::data_dir();
        base.set_template_dir(Some(data.join("templates")));
        base.set_history_dir(Some(data.join("history")));
        base.set_paper_file(Some(data.join("papers.json")));
        for sub in [DONE, FAILED, PROCESSING] {
            std::fs::create_dir_all(dir.join(sub))
                .with_context(|| format!("creating {}", dir.join(sub).display()))?;
        }
        let template = template
            .to_str()
            .with_context(|| format!("{} is not a UTF-8 path", template.display()))?
            .to_owned();
        Ok(Self {
            opts,
            i18n,
            dir,
            template,
            base,
            counts: Counts::default(),
            blocked: std::collections::HashSet::new(),
            _lock: lock,
        })
    }

    fn session(&self) -> Session {
        self.base.sibling(self.base.policy().clone())
    }

    fn fail(&self, f: &Failure) -> anyhow::Error {
        anyhow::anyhow!(describe(self.i18n, f.id, &f.error))
    }

    fn connect(&self) -> Result<(), Failure> {
        step(
            &mut self.session(),
            "device.connect",
            json!({ "address": self.opts.printer }),
        )
        .map(|_| ())
    }

    /// A line for the person watching; nothing in JSON mode.
    fn say(&self, key: &str, args: &[(&str, Arg<'_>)]) {
        if !self.opts.json {
            println!("{}", self.i18n.t_args(key, args));
        }
    }

    /// A problem, on stderr in either mode.
    fn warn(&self, key: &str, args: &[(&str, Arg<'_>)]) {
        eprintln!(
            "{}: {}",
            self.i18n.t("cli-warning"),
            self.i18n.t_args(key, args)
        );
    }

    fn emit(&self, line: &Value) {
        if self.opts.json {
            println!("{line}");
        }
    }

    /// `done/name` for messages.
    fn shown(&self, path: &Path) -> String {
        path.strip_prefix(&self.dir)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// Files a killed watcher left in `processing` may be partly printed, so they are not
    /// printed again: they go to `failed` with a note.
    fn recover(&mut self) -> Result<()> {
        let processing = self.dir.join(PROCESSING);
        let mut left: Vec<OsString> = std::fs::read_dir(&processing)
            .with_context(|| format!("reading {}", processing.display()))?
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        left.sort();
        for name in left {
            let shown = name.to_string_lossy().into_owned();
            let note = self.i18n.t("cli-watch-interrupted-note");
            let to = self.file_away(&processing.join(&name), &name, Some(&note));
            let to = to.map(|p| self.shown(&p)).unwrap_or_default();
            self.counts.failed += 1;
            self.warn(
                "cli-watch-interrupted",
                &[("file", Arg::Str(&shown)), ("to", Arg::Str(&to))],
            );
            self.emit(&json!({
                "file": shown, "ok": false, "moved_to": to,
                "error": {"code": "cancelled", "message": note},
            }));
        }
        Ok(())
    }

    /// Move a file out of `processing`: to `failed` with `error` written beside it, or to
    /// `done`. An existing file of the same name is never overwritten. When the move fails
    /// the file stays in `processing`, where it is not printed again.
    fn file_away(&self, from: &Path, name: &OsString, error: Option<&str>) -> Option<PathBuf> {
        let sub = if error.is_some() { FAILED } else { DONE };
        let to = match move_new(from, &self.dir.join(sub), name) {
            Ok(to) => to,
            Err(e) => {
                let err = e.to_string();
                self.warn(
                    "cli-watch-move-failed",
                    &[
                        ("file", Arg::Str(&self.shown(from))),
                        ("to", Arg::Str(sub)),
                        ("error", Arg::Str(&err)),
                    ],
                );
                return None;
            }
        };
        if let Some(text) = error {
            let note = error_note(&to);
            if let Err(e) = std::fs::write(&note, format!("{text}\n")) {
                tracing::warn!("cannot write {}: {e}", note.display());
            }
        }
        Some(to)
    }

    /// Print the template with the data file at `path`.
    fn print(&self, path: &Path) -> Result<Envelope, Failure> {
        let mut session = self.session();
        step(&mut session, "doc.open", json!({ "path": self.template }))?;
        let attach = attach_command(path);
        let attached = step(&mut session, attach, json!({ "path": path }))?;
        let mut params = self.opts.print.clone();
        params["address"] = json!(self.opts.printer);
        let mut env = step(&mut session, "print.submit", params)?;
        let mut warnings = attached.warnings;
        warnings.append(&mut env.warnings);
        env.warnings = warnings;
        Ok(env)
    }

    /// Take one settled file: claim it, print it, file it away.
    fn process(&mut self, c: &Candidate) -> Outcome {
        let shown = c.name.to_string_lossy().into_owned();
        let source = self.dir.join(&c.name);
        let work = free_name(&self.dir.join(PROCESSING), &c.name);
        // The claim. It fails while a writer holds the file (Windows), and for all but one
        // of several watchers.
        // `work` was free a moment ago and the folder lock keeps other watchers out.
        if let Err(e) = std::fs::rename(&source, &work) {
            if is_busy(&e) {
                tracing::debug!("{} is not ready: {e}", source.display());
                return Outcome::Busy;
            }
            if self.blocked.insert(c.name.clone()) {
                let err = e.to_string();
                self.counts.blocked += 1;
                self.warn(
                    "cli-watch-claim-failed",
                    &[("file", Arg::Str(&shown)), ("error", Arg::Str(&err))],
                );
                self.emit(&json!({
                    "file": shown, "ok": false, "blocked": true,
                    "error": {"code": "internal", "message": err},
                }));
            }
            return Outcome::Blocked;
        }
        self.blocked.remove(&c.name);
        let jobs_before = self.base.jobs().list().len();
        let result = self.print(&work);
        let jobs = self.base.jobs().list();
        let pages_done: u32 = jobs.iter().skip(jobs_before).map(|j| j.pages_done).sum();
        self.base.jobs().clear_finished();
        match result {
            Ok(env) => {
                let to = self.file_away(&work, &c.name, None);
                let to = to.map(|p| self.shown(&p)).unwrap_or_default();
                let labels = env
                    .result
                    .as_ref()
                    .and_then(|r| r["labels"].as_u64())
                    .unwrap_or(0)
                    .to_string();
                self.counts.printed += 1;
                self.say(
                    "cli-watch-printed",
                    &[
                        ("file", Arg::Str(&shown)),
                        ("labels", Arg::Str(&labels)),
                        ("to", Arg::Str(&to)),
                    ],
                );
                for w in &env.warnings {
                    eprintln!("{}: {shown}: {w}", self.i18n.t("cli-warning"));
                }
                self.emit(&json!({
                    "file": shown, "ok": true, "moved_to": to,
                    "result": env.result, "warnings": env.warnings,
                }));
                Outcome::Printed
            }
            // The printer went away before a page was printed: the file has not been used,
            // so it goes back and waits for the printer.
            Err(f)
                if f.error.code == ErrorCode::DeviceUnavailable
                    && pages_done == 0
                    && !exists(&source)
                    && std::fs::rename(&work, &source).is_ok() =>
            {
                // Drop a dead connection, so the next connect really reconnects.
                self.session()
                    .execute("device.disconnect", json!({ "address": self.opts.printer }));
                self.warn("cli-watch-requeued", &[("file", Arg::Str(&shown))]);
                tracing::debug!("{}", describe(self.i18n, f.id, &f.error));
                Outcome::PrinterGone
            }
            Err(f) => {
                let text = describe(self.i18n, f.id, &f.error);
                let to = self.file_away(&work, &c.name, Some(&text));
                let to = to.map(|p| self.shown(&p)).unwrap_or_default();
                self.counts.failed += 1;
                eprintln!(
                    "{}",
                    self.i18n.t_args(
                        "cli-watch-failed",
                        &[
                            ("file", Arg::Str(&shown)),
                            ("to", Arg::Str(&to)),
                            ("error", Arg::Str(&text)),
                        ],
                    )
                );
                self.emit(&json!({
                    "file": shown, "ok": false, "moved_to": to,
                    "command": f.id, "error": f.error,
                }));
                Outcome::Failed
            }
        }
    }

    /// The totals; `waiting` is the data files still in the folder.
    fn summary(&self) {
        let waiting = scan(&self.dir).map_or(0, |found| found.len());
        let (p, f, w) = (
            self.counts.printed.to_string(),
            self.counts.failed.to_string(),
            waiting.to_string(),
        );
        self.say(
            "cli-watch-summary",
            &[
                ("printed", Arg::Str(&p)),
                ("failed", Arg::Str(&f)),
                ("waiting", Arg::Str(&w)),
            ],
        );
        self.emit(&json!({"summary": {
            "printed": self.counts.printed,
            "failed": self.counts.failed,
            "waiting": waiting,
        }}));
    }
}

/// The signals that stop the watcher: Ctrl-C, and SIGTERM on Unix.
struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    ctrl_c: tokio::signal::windows::CtrlC,
}

impl Signals {
    /// Install the handlers. From here on a signal no longer kills the process.
    fn install() -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt())?,
                terminate: signal(SignalKind::terminate())?,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                ctrl_c: tokio::signal::windows::ctrl_c()?,
            })
        }
    }

    async fn next(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
        #[cfg(windows)]
        self.ctrl_c.recv().await;
    }
}

/// A flag that the first signal sets; a second signal exits at once. Returns when the
/// handlers are installed.
fn stop_flag(message: String) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let (ready, installed) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("labely-signal".to_owned())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let signals = Signals::install();
                let _ = ready.send(());
                let mut signals = match signals {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::warn!("no signal handler: {e}");
                        return;
                    }
                };
                signals.next().await;
                flag.store(true, Ordering::SeqCst);
                eprintln!("{message}");
                signals.next().await;
                std::process::exit(130);
            });
        });
    match spawned {
        // Without a handler a signal ends the process the usual way.
        Ok(_) => {
            let _ = installed.recv_timeout(Duration::from_secs(5));
        }
        Err(e) => tracing::warn!("no signal handler: {e}"),
    }
    stop
}

/// Sleep for `time`, or until `stop` is set.
fn sleep(time: Duration, stop: &AtomicBool) {
    let end = Instant::now() + time;
    while !stop.load(Ordering::SeqCst) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// Run `labely watch` until it is interrupted, or once over what is there.
pub fn run(opts: &Options, i18n: &I18n, services: labely_core::Services) -> Result<()> {
    let mut w = Watcher::new(opts, i18n, services)?;
    // A wrong template or printer address stops the watcher before it touches a file.
    step(&mut w.session(), "doc.open", json!({ "path": w.template })).map_err(|f| w.fail(&f))?;
    w.connect().map_err(|f| w.fail(&f))?;
    let stop = if opts.once {
        Arc::new(AtomicBool::new(false))
    } else {
        stop_flag(i18n.t("cli-watch-stopping"))
    };
    w.recover()?;
    if !opts.once {
        w.say(
            "cli-watch-started",
            &[("dir", Arg::Str(&w.dir.display().to_string()))],
        );
    }
    let mut settled = Settled::default();
    let mut printer_down = false;
    loop {
        let found = match scan(&w.dir) {
            Ok(found) => found,
            // A share that is away for a moment: try again on the next poll.
            Err(e) if !opts.once => {
                tracing::warn!("cannot read {}: {e}", w.dir.display());
                Vec::new()
            }
            Err(e) => return Err(e).with_context(|| format!("reading {}", w.dir.display())),
        };
        let ready = settled.ready(&found, opts.settle, opts.once);
        w.blocked
            .retain(|name| found.iter().any(|c| &c.name == name));
        if opts.once {
            for c in found.iter().filter(|c| !ready.contains(c)) {
                let shown = c.name.to_string_lossy();
                w.say("cli-watch-waiting", &[("file", Arg::Str(&shown))]);
                w.emit(&json!({"file": shown, "waiting": true}));
            }
        }
        if !ready.is_empty() {
            match w.connect() {
                Ok(()) => {
                    if printer_down {
                        w.say("cli-watch-printer-back", &[]);
                    }
                    printer_down = false;
                    for c in &ready {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        match w.process(c) {
                            Outcome::Printed
                            | Outcome::Failed
                            | Outcome::Busy
                            | Outcome::Blocked => {}
                            Outcome::PrinterGone => {
                                if opts.once {
                                    w.summary();
                                    bail!(i18n.t("error-device-unavailable"));
                                }
                                printer_down = true;
                                break;
                            }
                        }
                    }
                }
                Err(f) if f.error.code == ErrorCode::DeviceUnavailable && !opts.once => {
                    if !printer_down {
                        let text = describe(i18n, f.id, &f.error);
                        w.warn("cli-watch-printer-down", &[("error", Arg::Str(&text))]);
                    }
                    printer_down = true;
                }
                Err(f) => return Err(w.fail(&f)),
            }
        }
        if opts.once || stop.load(Ordering::SeqCst) {
            break;
        }
        sleep(opts.interval, &stop);
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
    w.summary();
    let unprinted = w.counts.failed + w.counts.blocked;
    if opts.once && unprinted > 0 {
        let count = unprinted.to_string();
        bail!(i18n.t_args("cli-watch-some-failed", &[("count", Arg::Str(&count))]));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn candidate(name: &str, len: u64, age: Duration) -> Candidate {
        Candidate {
            name: name.into(),
            len,
            modified: SystemTime::now() - age,
        }
    }

    #[test]
    fn names() {
        for (name, ok) in [
            ("orders.csv", true),
            ("Orders.XLSX", true),
            ("a.b.tsv", true),
            ("sheet.ods", true),
            ("contacts.vcf", true),
            (".orders.csv", false),
            ("~$orders.xlsx", false),
            ("orders.csv~", false),
            ("orders.csv.part", false),
            ("orders.tmp", false),
            ("orders.csv.crdownload", false),
            ("orders", false),
            ("csv", false),
            ("label.labely", false),
        ] {
            assert_eq!(is_data_name(name), ok, "{name}");
        }
        assert_eq!(attach_command(Path::new("a.XLS")), "data.attach_xlsx");
        assert_eq!(attach_command(Path::new("a.csv")), "data.attach_csv");
        assert_eq!(
            attach_command(Path::new("friends.VCF")),
            "data.attach_vcard"
        );
    }

    #[test]
    fn a_one_shot_run_takes_files_that_are_old_enough() {
        let settle = Duration::from_secs(60);
        let found = [
            candidate("old.csv", 5, Duration::from_secs(3600)),
            candidate("fresh.csv", 5, Duration::ZERO),
            candidate("empty.csv", 0, Duration::from_secs(3600)),
        ];
        let ready = Settled::default().ready(&found, settle, true);
        assert_eq!(ready, std::slice::from_ref(&found[0]));
        // A modification time in the future is not old enough.
        let mut ahead = candidate("ahead.csv", 5, Duration::ZERO);
        ahead.modified += Duration::from_secs(3600);
        assert!(Settled::default().ready(&[ahead], settle, true).is_empty());
    }

    #[test]
    fn a_watcher_wants_two_identical_looks() {
        let mut settled = Settled::default();
        let old = candidate("a.csv", 5, Duration::from_secs(3600));
        let settle = Duration::from_secs(60);
        assert!(
            settled
                .ready(std::slice::from_ref(&old), settle, false)
                .is_empty()
        );
        assert_eq!(
            settled.ready(std::slice::from_ref(&old), settle, false),
            std::slice::from_ref(&old)
        );
        // It grew: the wait starts again.
        let mut grown = old.clone();
        grown.len = 9;
        assert!(
            settled
                .ready(std::slice::from_ref(&grown), settle, false)
                .is_empty()
        );
        assert_eq!(
            settled.ready(std::slice::from_ref(&grown), settle, false),
            [grown]
        );
        // A fresh file waits for the settle time, however often it is seen.
        let fresh = candidate("b.csv", 5, Duration::ZERO);
        assert!(
            settled
                .ready(std::slice::from_ref(&fresh), settle, false)
                .is_empty()
        );
        assert!(
            settled
                .ready(std::slice::from_ref(&fresh), settle, false)
                .is_empty()
        );
        // With no settle time the second look is enough, also for a clock that is ahead.
        let mut ahead = candidate("c.csv", 5, Duration::ZERO);
        ahead.modified += Duration::from_secs(3600);
        assert!(
            settled
                .ready(std::slice::from_ref(&ahead), Duration::ZERO, false)
                .is_empty()
        );
        assert_eq!(
            settled.ready(std::slice::from_ref(&ahead), Duration::ZERO, false),
            [ahead]
        );
        // An empty file is a file whose content has not arrived.
        let empty = candidate("d.csv", 0, Duration::from_secs(3600));
        assert!(
            settled
                .ready(std::slice::from_ref(&empty), settle, false)
                .is_empty()
        );
        assert!(settled.ready(&[empty], settle, false).is_empty());
        // Files that are gone are forgotten.
        assert!(settled.seen.len() == 1);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let name = OsString::from("orders.csv");
        assert_eq!(free_name(dir.path(), &name), dir.path().join("orders.csv"));
        std::fs::write(dir.path().join("orders.csv"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), &name),
            dir.path().join("orders-2.csv")
        );
        std::fs::write(dir.path().join("orders-2.csv"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), &name),
            dir.path().join("orders-3.csv")
        );
        // A move never replaces what is there.
        let from = dir.path().join("incoming");
        std::fs::write(&from, "new").unwrap();
        let to = move_new(&from, dir.path(), &name).unwrap();
        assert_eq!(to, dir.path().join("orders-3.csv"));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("orders.csv")).unwrap(),
            "x"
        );
        assert!(!from.exists());
        std::fs::remove_file(&to).unwrap();
        assert!(is_busy(&std::io::Error::from(std::io::ErrorKind::NotFound)));
        assert!(!is_busy(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
        assert_eq!(
            error_note(&dir.path().join("orders-3.csv")),
            dir.path().join("orders-3.csv.error.txt")
        );
        let bare = OsString::from("orders");
        std::fs::write(dir.path().join("orders"), "x").unwrap();
        assert_eq!(free_name(dir.path(), &bare), dir.path().join("orders-2"));
    }
}
