//! `labely watch`: print each data file dropped into a folder, then file it away (ADR-0051).
//!
//! The folder is polled, which behaves the same on every platform and on network shares. A
//! file is taken when it has stopped changing, moved to `processing` before anything is
//! printed, and from there to `done` or `failed`. A file is therefore printed at most once,
//! also when the watcher is killed or a move fails.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write as _;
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
    /// The candidates that are complete as far as can be seen at `tick`: not empty, and
    /// unchanged for `settle`. A one-shot run has only the modification time to go by. A
    /// watcher goes by what it has seen itself: the same size and time on two polls at least
    /// `settle` apart. The age of the modification time says nothing there, because the
    /// clock of a network share can be behind.
    fn ready(
        &mut self,
        found: &[Candidate],
        settle: Duration,
        once: bool,
        tick: Instant,
    ) -> Vec<Candidate> {
        let now = SystemTime::now();
        self.seen
            .retain(|name, _| found.iter().any(|c| &c.name == name));
        let mut out = Vec::new();
        for c in found {
            if once {
                let aged = now.duration_since(c.modified).is_ok_and(|a| a >= settle);
                if c.len > 0 && aged {
                    out.push(c.clone());
                }
                continue;
            }
            match self.seen.get(&c.name) {
                Some(&(len, modified, since)) if len == c.len && modified == c.modified => {
                    if c.len > 0 && tick.duration_since(since) >= settle {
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

/// A name in `dir` that is free: `name`, else `stem-2.ext`, `stem-3.ext`, …. It does not try
/// every number, as a system may send the same file name all day: it doubles the number until
/// one is free, then halves the gap to the last taken one. With `noted`, the name of the
/// error note beside the file must be free too.
fn free_name(dir: &Path, name: &OsString, noted: bool) -> PathBuf {
    let taken_at = |p: &Path| exists(p) || (noted && exists(&error_note(p)));
    let first = dir.join(name);
    if !taken_at(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name.as_os_str());
    let numbered = |n: u64| {
        let mut candidate = stem.to_os_string();
        candidate.push(format!("-{n}"));
        if let Some(ext) = path.extension() {
            candidate.push(".");
            candidate.push(ext);
        }
        dir.join(candidate)
    };
    let (mut taken, mut free) = (1u64, 2u64);
    while taken_at(&numbered(free)) {
        taken = free;
        free *= 2;
    }
    while free - taken > 1 {
        let middle = taken + (free - taken) / 2;
        if taken_at(&numbered(middle)) {
            taken = middle;
        } else {
            free = middle;
        }
    }
    numbered(free)
}

/// Move `from` into `dir` under a [`free_name`], without ever replacing a file that is there.
/// A hard link fails when its name is taken, which a rename does not; where links are not
/// supported (FAT, some shares) it falls back to a rename onto a name that was free a moment
/// ago, which is safe because the folder lock leaves one watcher per folder.
fn move_new(from: &Path, dir: &Path, name: &OsString, noted: bool) -> std::io::Result<PathBuf> {
    let mut to = free_name(dir, name, noted);
    for _ in 0..1000 {
        match std::fs::hard_link(from, &to) {
            Ok(()) => {
                if let Err(e) = std::fs::remove_file(from) {
                    tracing::warn!("cannot remove {}: {e}", from.display());
                }
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                to = free_name(dir, name, noted);
            }
            Err(_) => {
                std::fs::rename(from, &to)?;
                return Ok(to);
            }
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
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

/// Open the lock file, which an earlier run may have left there. A link in its place is
/// refused: opening it would create or lock a file elsewhere.
fn open_lock(path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true);
    // `create_new` does not follow a link, also not a dangling one.
    match opts.clone().create_new(true).open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        created => return created,
    }
    if !std::fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(std::io::Error::other("it is a link or not a regular file"));
    }
    // Never created, truncated or written here, so a link swapped in just now does no harm.
    opts.open(path)
}

/// Make the subfolder `dir` unless it is there. A link in its place (on Windows also a
/// junction) is refused: files would be taken from, or put into, a folder elsewhere.
fn ensure_subfolder(dir: &Path) -> std::io::Result<()> {
    let meta = match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return std::fs::create_dir(dir),
        other => other?,
    };
    if meta.file_type().is_dir() {
        return Ok(());
    }
    Err(std::io::Error::other(format!(
        "{} is a link or not a folder",
        dir.display()
    )))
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
        let lock =
            open_lock(&lock_path).with_context(|| format!("opening {}", lock_path.display()))?;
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
        for sub in [DONE, FAILED, PROCESSING] {
            ensure_subfolder(&dir.join(sub))
                .with_context(|| format!("preparing {}", dir.join(sub).display()))?;
        }
        // File commands may read the claimed files and the template, nothing else: a data
        // file comes from another system (ADR-0012), and a document holds its images and data
        // itself. A fake printer writes its pages to a directory, which is the user's own
        // choice.
        let mut roots = vec![dir.join(PROCESSING), template.clone()];
        if let Some(rest) = opts.printer.strip_prefix("fake:") {
            // Made now, so that the root is its real path: a root that does not exist is
            // only normalised by name, and a path through a link would then be refused.
            let spool = PathBuf::from(labely_core::address::fake_dir(rest));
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

    /// Connect to the printer, unless it is connected.
    fn connect(&self) -> Result<(), Failure> {
        let id = "device.connect";
        let params = json!({ "address": self.opts.printer });
        let env = step(&mut self.session(), id, params)?;
        // Every job would be refused as "printer unavailable", and its file would wait for ever.
        if env.result.is_some_and(|r| r["model"].is_null()) {
            return Err(Failure {
                id,
                error: CommandError::new(ErrorCode::DeviceError, "the printer model is not known")
                    .with_hint("add ?model=<id> to the address; `labely models` lists the ids"),
            });
        }
        Ok(())
    }

    /// Drop the connection, so that the next connect opens a new link.
    fn disconnect(&self) {
        self.session()
            .execute("device.disconnect", json!({ "address": self.opts.printer }));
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
        let mut left: Vec<OsString> = ensure_subfolder(&processing)
            .and_then(|()| std::fs::read_dir(&processing))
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
    /// `done`. An existing file or note is never overwritten. When the move fails the
    /// file stays in `processing`, where it is not printed again.
    fn file_away(&self, from: &Path, name: &OsString, error: Option<&str>) -> Option<PathBuf> {
        let sub = if error.is_some() { FAILED } else { DONE };
        let dir = self.dir.join(sub);
        let moved =
            ensure_subfolder(&dir).and_then(|()| move_new(from, &dir, name, error.is_some()));
        let to = match moved {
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
            // The name was free a moment ago; whatever took it since is not replaced.
            let written = std::fs::File::create_new(&note)
                .and_then(|mut f| f.write_all(format!("{text}\n").as_bytes()));
            if let Err(e) = written {
                tracing::warn!("cannot write {}: {e}", note.display());
            }
        }
        Some(to)
    }

    /// Print the template with the data file at `path`.
    fn print(&self, path: &Path) -> Result<Envelope, Failure> {
        let attach = attach_command(path);
        // It was a regular file when the folder was scanned, but may have been swapped before
        // the claim.
        if !std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file()) {
            return Err(Failure {
                id: attach,
                error: CommandError::new(ErrorCode::Forbidden, "the file is not a regular file")
                    .with_hint("links are not followed: put the file itself into the folder"),
            });
        }
        let mut session = self.session();
        step(&mut session, "doc.open", json!({ "path": self.template }))?;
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
        let work = free_name(&self.dir.join(PROCESSING), &c.name, false);
        // The claim. It fails while a writer holds the file (Windows), and for all but one
        // of several watchers.
        // `work` was free a moment ago and the folder lock keeps other watchers out.
        let claimed = [DONE, FAILED, PROCESSING]
            .iter()
            .try_for_each(|sub| ensure_subfolder(&self.dir.join(sub)))
            .and_then(|()| std::fs::rename(&source, &work));
        if let Err(e) = claimed {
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
        let maybe_printed = jobs
            .iter()
            .skip(jobs_before)
            .any(|j| j.pages_done > 0 || self.base.jobs().page_started(&j.id).unwrap_or(true));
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
            Err(f) => {
                let mut text = describe(self.i18n, f.id, &f.error);
                let gone = f.error.code == ErrorCode::DeviceUnavailable;
                // The link is dead, or it stopped in the middle of a page that the next job
                // must not be added to.
                if gone || maybe_printed {
                    self.disconnect();
                }
                // The printer went away before a page was sent to it: the file has not been
                // used, so it goes back and waits for the printer. A new file may have taken
                // its name meanwhile.
                if gone && !maybe_printed {
                    match move_new(&work, &self.dir, &c.name, false) {
                        Ok(to) => {
                            let mut file = shown;
                            if to != source {
                                file = format!("{file} ({})", self.shown(&to));
                            }
                            self.warn("cli-watch-requeued", &[("file", Arg::Str(&file))]);
                            tracing::debug!("{text}");
                            return Outcome::PrinterGone;
                        }
                        Err(e) => tracing::warn!("cannot put {shown} back: {e}"),
                    }
                }
                if maybe_printed {
                    text.push('\n');
                    text.push_str(&self.i18n.t("cli-watch-partial-note"));
                }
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
    poll(&mut w, &stop)?;
    w.summary();
    let unprinted = w.counts.failed + w.counts.blocked;
    if opts.once && unprinted > 0 {
        let count = unprinted.to_string();
        bail!(i18n.t_args("cli-watch-some-failed", &[("count", Arg::Str(&count))]));
    }
    Ok(())
}

/// Look at the folder and print what is ready, once or until `stop` is set.
fn poll(w: &mut Watcher<'_>, stop: &AtomicBool) -> Result<()> {
    let (opts, i18n) = (w.opts, w.i18n);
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
        let ready = settled.ready(&found, opts.settle, opts.once, Instant::now());
        w.blocked
            .retain(|name| found.iter().any(|c| &c.name == name));
        if opts.once {
            for c in found.iter().filter(|c| !ready.contains(c)) {
                let shown = c.name.to_string_lossy();
                w.say("cli-watch-waiting", &[("file", Arg::Str(&shown))]);
                w.emit(&json!({"file": shown, "waiting": true}));
            }
        }
        for c in &ready {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            // Before every file: a failed job can have dropped the connection.
            if let Err(f) = w.connect() {
                // The address was good at the start, so the printer is off, booting or in
                // trouble. Any other error will not go away by waiting.
                let transient = matches!(
                    f.error.code,
                    ErrorCode::DeviceUnavailable | ErrorCode::DeviceError
                );
                if opts.once || !transient {
                    w.summary();
                    return Err(w.fail(&f));
                }
                if !printer_down {
                    let text = describe(i18n, f.id, &f.error);
                    w.warn("cli-watch-printer-down", &[("error", Arg::Str(&text))]);
                }
                printer_down = true;
                break;
            }
            if printer_down {
                w.say("cli-watch-printer-back", &[]);
            }
            printer_down = false;
            match w.process(c) {
                Outcome::Printed | Outcome::Failed | Outcome::Busy | Outcome::Blocked => {}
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
        if opts.once || stop.load(Ordering::SeqCst) {
            break;
        }
        sleep(opts.interval, stop);
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use labely_core::services::{
        DeviceError, DeviceHub, DeviceInfo, DeviceStatus, JobControl, ModelInfo, PrintReport,
        PrintRequest,
    };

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
        let ready = Settled::default().ready(&found, settle, true, Instant::now());
        assert_eq!(ready, std::slice::from_ref(&found[0]));
        // A modification time in the future is not old enough.
        let mut ahead = candidate("ahead.csv", 5, Duration::ZERO);
        ahead.modified += Duration::from_secs(3600);
        assert!(
            Settled::default()
                .ready(&[ahead], settle, true, Instant::now())
                .is_empty()
        );
    }

    #[test]
    fn a_watcher_waits_for_the_settle_time_by_its_own_clock() {
        let mut settled = Settled::default();
        let settle = Duration::from_secs(60);
        let start = Instant::now();
        let mut look = |c: &Candidate, settle: Duration, after: u64| {
            let tick = start + Duration::from_secs(after);
            !settled
                .ready(std::slice::from_ref(c), settle, false, tick)
                .is_empty()
        };
        // An old modification time proves nothing: the share's clock can be behind.
        let old = candidate("a.csv", 5, Duration::from_secs(3600));
        assert!(!look(&old, settle, 0));
        assert!(!look(&old, settle, 1));
        assert!(!look(&old, settle, 59));
        assert!(look(&old, settle, 60));
        // It grew: the wait starts again.
        let mut grown = old.clone();
        grown.len = 9;
        assert!(!look(&grown, settle, 61));
        assert!(!look(&grown, settle, 120));
        assert!(look(&grown, settle, 121));
        // So it does when only the time changed.
        grown.modified += Duration::from_secs(1);
        assert!(!look(&grown, settle, 200));
        assert!(look(&grown, settle, 260));
        // A clock that is ahead makes no difference; with no settle time the second look is
        // enough.
        let mut ahead = candidate("c.csv", 5, Duration::ZERO);
        ahead.modified += Duration::from_secs(3600);
        assert!(!look(&ahead, Duration::ZERO, 300));
        assert!(look(&ahead, Duration::ZERO, 300));
        // An empty file is a file whose content has not arrived.
        let empty = candidate("d.csv", 0, Duration::from_secs(3600));
        assert!(!look(&empty, settle, 400));
        assert!(!look(&empty, settle, 4000));
        // Files that are gone are forgotten.
        assert!(settled.seen.len() == 1);
    }

    /// What the scripted printer does with its next print.
    enum Print {
        /// Fail with the error; `true`: after a page went out.
        Fail(bool, DeviceError),
        /// Put a new file there, then fail before a page went out.
        Arrives(PathBuf, DeviceError),
    }

    /// The fake printer behind a script of failures. It stops the watcher after `last`
    /// finished jobs, or when the watcher goes on for ever.
    struct Scripted {
        inner: labely_printers::Hub,
        connects: Mutex<VecDeque<DeviceError>>,
        prints: Mutex<VecDeque<Print>>,
        no_model: bool,
        last: usize,
        stop: Arc<AtomicBool>,
        log: Mutex<Vec<&'static str>>,
    }

    impl Scripted {
        fn new(connects: Vec<DeviceError>, prints: Vec<Print>, last: usize) -> Self {
            Self {
                inner: labely_printers::Hub::new(),
                connects: Mutex::new(connects.into()),
                prints: Mutex::new(prints.into()),
                no_model: false,
                last,
                stop: Arc::default(),
                log: Mutex::default(),
            }
        }

        fn note(&self, what: &'static str) {
            let mut log = self.log.lock().unwrap();
            log.push(what);
            let printed = log.iter().filter(|l| **l == "printed").count();
            if printed >= self.last || log.len() > 500 {
                self.stop.store(true, Ordering::SeqCst);
            }
        }

        fn count(&self, what: &str) -> usize {
            self.log
                .lock()
                .unwrap()
                .iter()
                .filter(|l| **l == what)
                .count()
        }
    }

    impl DeviceHub for Scripted {
        fn models(&self) -> Vec<ModelInfo> {
            self.inner.models()
        }
        fn scan(&self, timeout_ms: u64) -> Result<Vec<DeviceInfo>, DeviceError> {
            self.inner.scan(timeout_ms)
        }
        fn connected(&self) -> Vec<DeviceInfo> {
            self.inner.connected()
        }
        fn connect(&self, address: &str) -> Result<DeviceInfo, DeviceError> {
            if let Some(e) = self.connects.lock().unwrap().pop_front() {
                self.note("refused");
                return Err(e);
            }
            let mut info = self.inner.connect(address)?;
            if self.no_model {
                info.model = None;
            }
            Ok(info)
        }
        fn disconnect(&self, address: &str) -> Result<(), DeviceError> {
            self.note("disconnected");
            self.inner.disconnect(address)
        }
        fn status(&self, address: &str) -> Result<DeviceStatus, DeviceError> {
            self.inner.status(address)
        }
        fn print(
            &self,
            address: &str,
            job: PrintRequest,
            control: &JobControl,
        ) -> Result<PrintReport, DeviceError> {
            let next = self.prints.lock().unwrap().pop_front();
            let error = match next {
                None => {
                    let report = self.inner.print(address, job, control)?;
                    self.note("printed");
                    return Ok(report);
                }
                Some(Print::Fail(started, e)) => {
                    if started {
                        control.start_page();
                    }
                    e
                }
                Some(Print::Arrives(path, e)) => {
                    std::fs::write(path, "name\nNew\n").unwrap();
                    e
                }
            };
            self.note("failed");
            Err(error)
        }
    }

    /// Options of a daemon on `inbox` in `dir`, which is made, with a fake printer.
    fn options(dir: &tempfile::TempDir) -> Options {
        let inbox = dir.path().join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        Options {
            dir: inbox,
            template: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/templates/name-badge.labely"
            )
            .into(),
            printer: format!("fake:{}", dir.path().join("spool").display()),
            print: json!({}),
            once: false,
            interval: Duration::from_millis(1),
            settle: Duration::ZERO,
            json: true,
        }
    }

    /// A folder with `files`, watched as a daemon with `hub` as the printer until the script
    /// ends. Returns the result and the counts.
    fn watch(hub: &Arc<Scripted>, files: &[&str], dir: &tempfile::TempDir) -> (Result<()>, Counts) {
        let opts = options(dir);
        for name in files {
            std::fs::write(opts.dir.join(name), "name\nAda\n").unwrap();
        }
        let i18n = I18n::new(labely_i18n::Lang::En);
        let mut services = labely_printers::default_services();
        services.devices = hub.clone();
        let mut w = Watcher::new(&opts, &i18n, services).unwrap();
        // Not the user's own history.
        w.base.set_history_dir(None);
        let result = poll(&mut w, &hub.stop);
        (result, w.counts)
    }

    fn files_in(dir: &tempfile::TempDir, sub: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.path().join("inbox").join(sub))
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| e.file_type().unwrap().is_file())
            .map(|e| e.file_name().into_string().unwrap())
            .filter(|n| n != LOCK)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_printer_error_on_reconnect_does_not_end_the_watcher() {
        let booting = DeviceError::Printer {
            message: "firmware error".into(),
            hint: "power-cycle the printer".into(),
        };
        let hub = Arc::new(Scripted::new(
            vec![
                DeviceError::Other("bad reply".into()),
                DeviceError::Disconnected,
                booting,
            ],
            Vec::new(),
            1,
        ));
        let dir = tempfile::tempdir().unwrap();
        let (result, counts) = watch(&hub, &["a.csv"], &dir);
        result.unwrap();
        assert_eq!((counts.printed, counts.failed), (1, 0));
        assert_eq!(hub.count("refused"), 3);
        assert_eq!(files_in(&dir, DONE), ["a.csv"]);
    }

    #[test]
    fn an_error_that_waiting_cannot_cure_ends_the_watcher() {
        // Not an error of the printer.
        let hub = Arc::new(Scripted::new(vec![DeviceError::Cancelled], Vec::new(), 1));
        let dir = tempfile::tempdir().unwrap();
        let (result, _) = watch(&hub, &["a.csv"], &dir);
        let text = result.unwrap_err().to_string();
        assert!(text.contains("[cancelled] (device.connect)"), "{text}");
        assert_eq!(files_in(&dir, ""), ["a.csv"]);

        // `run` connects first, so a printer of no known model stops it at the start.
        let mut hub = Scripted::new(Vec::new(), Vec::new(), 1);
        hub.no_model = true;
        let dir = tempfile::tempdir().unwrap();
        let mut services = labely_printers::default_services();
        services.devices = Arc::new(hub);
        let text = run(&options(&dir), &I18n::new(labely_i18n::Lang::En), services)
            .unwrap_err()
            .to_string();
        assert!(text.contains("?model="), "{text}");
    }

    #[test]
    fn a_file_whose_page_went_out_is_never_printed_again() {
        // A dropped link, a stall without an answer and a write that timed out.
        for error in [
            DeviceError::Disconnected,
            DeviceError::Timeout("printing stalled at page 0 of 1".into()),
            DeviceError::Other("i/o error: timed out".into()),
        ] {
            let hub = Arc::new(Scripted::new(
                Vec::new(),
                vec![Print::Fail(true, error.clone())],
                1,
            ));
            let dir = tempfile::tempdir().unwrap();
            let (result, counts) = watch(&hub, &["a.csv", "b.csv"], &dir);
            result.unwrap();
            assert_eq!((counts.printed, counts.failed), (1, 1), "{error}");
            assert_eq!(files_in(&dir, DONE).len(), 1, "{error}");
            assert!(files_in(&dir, "").is_empty(), "{error}");
            let failed = files_in(&dir, FAILED);
            assert_eq!(failed.len(), 2, "{failed:?}");
            let note = dir.path().join("inbox").join(FAILED).join(&failed[1]);
            let note = std::fs::read_to_string(note).unwrap();
            assert!(note.contains("may be partly printed"), "{note}");
            // The next file goes over a new link.
            assert_eq!(hub.count("disconnected"), 1, "{error}");
        }
    }

    #[test]
    fn an_unprinted_file_goes_back_beside_a_new_one_of_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let arrives = dir.path().join("inbox").join("a.csv");
        let hub = Arc::new(Scripted::new(
            Vec::new(),
            vec![Print::Arrives(arrives, DeviceError::Disconnected)],
            2,
        ));
        let (result, counts) = watch(&hub, &["a.csv"], &dir);
        result.unwrap();
        assert_eq!((counts.printed, counts.failed), (2, 0));
        assert_eq!(files_in(&dir, DONE), ["a-2.csv", "a.csv"]);
        let done = dir.path().join("inbox").join(DONE);
        let read = |name: &str| std::fs::read_to_string(done.join(name)).unwrap();
        assert_eq!(read("a-2.csv"), "name\nAda\n");
        assert_eq!(read("a.csv"), "name\nNew\n");
        assert!(files_in(&dir, FAILED).is_empty());
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let name = OsString::from("orders.csv");
        assert_eq!(
            free_name(dir.path(), &name, false),
            dir.path().join("orders.csv")
        );
        std::fs::write(dir.path().join("orders.csv"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), &name, false),
            dir.path().join("orders-2.csv")
        );
        std::fs::write(dir.path().join("orders-2.csv"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), &name, false),
            dir.path().join("orders-3.csv")
        );
        // A move never replaces what is there.
        let from = dir.path().join("incoming");
        std::fs::write(&from, "new").unwrap();
        let to = move_new(&from, dir.path(), &name, false).unwrap();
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
        // However many there are, the next number follows the last one.
        for n in 3..=100 {
            let next = free_name(dir.path(), &name, false);
            assert_eq!(next, dir.path().join(format!("orders-{n}.csv")));
            std::fs::write(next, "x").unwrap();
        }
        let bare = OsString::from("orders");
        std::fs::write(dir.path().join("orders"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), &bare, false),
            dir.path().join("orders-2")
        );
    }

    #[test]
    fn a_file_does_not_take_a_name_whose_note_exists() {
        let dir = tempfile::tempdir().unwrap();
        let name = OsString::from("orders.csv");
        for taken in ["orders.csv.error.txt", "orders-2.csv"] {
            std::fs::write(dir.path().join(taken), "x").unwrap();
        }
        let free = |noted| free_name(dir.path(), &name, noted);
        assert_eq!(free(true), dir.path().join("orders-3.csv"));
        assert_eq!(free(false), dir.path().join("orders.csv"));
    }

    #[test]
    fn a_left_over_lock_file_is_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCK);
        std::fs::write(&path, "left").unwrap();
        open_lock(&path).unwrap().try_lock().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "left");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(open_lock(&path).is_err());
    }

    #[test]
    fn only_the_claimed_files_and_the_template_can_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut opts = options(&dir);
        let template = dir.path().join("t.labely");
        std::fs::copy(&opts.template, &template).unwrap();
        opts.template = template;
        let i18n = I18n::new(labely_i18n::Lang::En);
        let w = Watcher::new(&opts, &i18n, labely_printers::default_services()).unwrap();
        let check = |p: PathBuf| w.base.policy().check_path(p.to_str().unwrap(), false);
        assert!(check(opts.dir.join(PROCESSING).join("a.csv")).is_ok());
        assert!(check(opts.template.clone()).is_ok());
        for refused in [
            opts.dir.join("a.csv"),
            opts.dir.join(DONE).join("a.csv"),
            dir.path().join("beside-the-template.csv"),
        ] {
            assert!(check(refused.clone()).is_err(), "{}", refused.display());
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_is_swapped_for_a_link_after_the_start_is_not_followed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let opts = options(&dir);
        let i18n = I18n::new(labely_i18n::Lang::En);
        let mut w = Watcher::new(&opts, &i18n, labely_printers::default_services()).unwrap();
        w.base.set_history_dir(None);
        w.connect().unwrap();

        // A data file that became a link between the scan and the claim.
        let data = opts.dir.join(".private.csv");
        std::fs::write(&data, "name\nAda\n").unwrap();
        symlink(&data, opts.dir.join("a.csv")).unwrap();
        let a = candidate("a.csv", 9, Duration::ZERO);
        assert_eq!(w.process(&a), Outcome::Failed);
        let note = opts.dir.join(FAILED).join("a.csv.error.txt");
        let note = std::fs::read_to_string(note).unwrap();
        assert!(note.contains("not a regular file"), "{note}");
        assert_eq!(std::fs::read_to_string(&data).unwrap(), "name\nAda\n");

        // A subfolder that became a link: nothing is printed or moved.
        let outside = dir.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        for sub in [DONE, FAILED, PROCESSING] {
            let path = opts.dir.join(sub);
            let aside = opts.dir.join("aside");
            std::fs::rename(&path, &aside).unwrap();
            symlink(&outside, &path).unwrap();
            let name = format!("{sub}.csv");
            std::fs::write(opts.dir.join(&name), "name\nAda\n").unwrap();
            let c = candidate(&name, 9, Duration::ZERO);
            assert_eq!(w.process(&c), Outcome::Blocked, "{sub}");
            assert!(opts.dir.join(&name).is_file(), "{sub}");
            assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "{sub}");
            std::fs::remove_file(&path).unwrap();
            std::fs::rename(&aside, &path).unwrap();
            assert_eq!(w.process(&c), Outcome::Printed, "{sub}");
        }
    }
}
