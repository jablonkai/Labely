//! Autosave and crash recovery (ADR-0046): unsaved documents are copied to
//! `<app-data>/recovery/<session>/` a few seconds after a change, and a later start offers the
//! copies a crashed studio left behind.
//!
//! A copy is one header line (`{"recovery":1,"path":…}`) followed by the document as
//! `doc.save` writes it. The studio writes them itself, into its own data directory; no
//! command and no agent reaches them. Nothing about printers or print jobs is stored.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use labely_core::{Document, Session, file};
use serde::{Deserialize, Serialize};

/// Directory of the recovery copies under `<app-data>`.
pub const RECOVERY_DIR: &str = "recovery";

/// How long after the first change not yet copied the copies are written.
pub const AUTOSAVE_AFTER: Duration = Duration::from_secs(3);

/// File extension of a recovery copy.
const EXT: &str = "labely-recovery";
/// A copy that could not be read is renamed to this extension and not offered again.
const UNREADABLE_EXT: &str = "unreadable";
/// The file a running studio keeps locked in its session directory.
const LOCK_FILE: &str = "lock";
const VERSION: u32 = 1;

/// First line of a recovery copy.
#[derive(Debug, Serialize, Deserialize)]
struct Header {
    /// Format version of the copy.
    recovery: u32,
    /// The file the document was opened from or last saved to.
    #[serde(default)]
    path: Option<PathBuf>,
}

/// An unsaved document as the frame loop sees it: id, content and file.
pub type Unsaved = (String, Arc<Document>, Option<PathBuf>);

/// A recovery copy found at start-up, offered to the user.
#[derive(Debug)]
pub struct Found {
    /// Document name, for the list in the dialog.
    pub name: String,
    /// The file the document belongs to, if it has one.
    pub path: Option<PathBuf>,
    doc: Document,
    file: PathBuf,
}

/// The copy of one open document.
#[derive(Debug)]
struct Copy {
    doc: Arc<Document>,
    path: Option<PathBuf>,
    file: PathBuf,
}

enum Job {
    Write {
        doc: Arc<Document>,
        header: String,
        to: PathBuf,
    },
    Remove(PathBuf),
    /// Answer when every job before this one is done.
    Sync(Sender<()>),
}

/// The recovery copies of this studio and the ones found at start-up.
pub struct Recovery {
    root: PathBuf,
    /// This studio's session directory; created with the first copy.
    dir: PathBuf,
    /// Held for as long as this studio runs, so no other studio takes the copies.
    lock: Option<File>,
    copies: BTreeMap<String, Copy>,
    /// When the oldest change not yet copied was seen.
    stale_since: Option<Instant>,
    found: Vec<Found>,
    /// Session directories of crashed studios, locked while their copies are offered.
    orphans: Vec<(PathBuf, File)>,
    /// Those of them, still locked, where the copy of a restored document stayed because it
    /// could not be moved to `dir`.
    kept: Vec<(PathBuf, File)>,
    /// The documents brought back by [`Self::restore`].
    restored: BTreeSet<String>,
    skipped: Vec<PathBuf>,
    tx: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
    /// The studio quit: nothing is written any more.
    finished: bool,
}

impl std::fmt::Debug for Recovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recovery")
            .field("dir", &self.dir)
            .field("copies", &self.copies.keys().collect::<Vec<_>>())
            .field("found", &self.found.len())
            .finish_non_exhaustive()
    }
}

impl Recovery {
    /// Look in `root` for copies a crashed studio left. Directories of running studios are
    /// left alone. Nothing is created until a document needs a copy.
    pub fn new(root: PathBuf) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let name = format!(
            "{}-{millis}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let mut me = Self {
            dir: root.join(name),
            root,
            lock: None,
            copies: BTreeMap::new(),
            stale_since: None,
            found: Vec::new(),
            orphans: Vec::new(),
            kept: Vec::new(),
            restored: BTreeSet::new(),
            skipped: Vec::new(),
            tx: None,
            worker: None,
            finished: false,
        };
        me.scan();
        me
    }

    /// This studio's session directory (it exists only while it holds copies).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The copies a crashed studio left, waiting for the user's answer.
    pub fn found(&self) -> &[Found] {
        &self.found
    }

    /// `doc_id` was brought back by [`Self::restore`].
    pub fn is_restored(&self, doc_id: &str) -> bool {
        self.restored.contains(doc_id)
    }

    /// Copies that could not be read at start-up, where they are now; reported once.
    pub fn take_skipped(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.skipped)
    }

    fn scan(&mut self) {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            // No lock file: not a session directory, or one that is just being made.
            let Ok(lock) = File::options()
                .read(true)
                .write(true)
                .open(dir.join(LOCK_FILE))
            else {
                continue;
            };
            // Locked: that studio still runs. Any other error: unknown, so hands off.
            if lock.try_lock().is_err() {
                continue;
            }
            let before = self.found.len();
            for file in files_with(&dir, EXT) {
                match read_copy(&file) {
                    Ok((header, doc)) => self.found.push(Found {
                        name: doc.name.clone(),
                        path: header.path,
                        doc,
                        file,
                    }),
                    Err(e) => {
                        tracing::warn!("recovery copy {} skipped: {e}", file.display());
                        // Kept for a rescue by hand, under a name that is not offered again.
                        let aside = file.with_extension(UNREADABLE_EXT);
                        let renamed = std::fs::rename(&file, &aside).is_ok();
                        self.skipped.push(if renamed { aside } else { file });
                    }
                }
            }
            if self.found.len() > before {
                self.orphans.push((dir, lock));
            } else {
                // Nothing to offer: tidy up (a directory with unreadable copies stays).
                remove_session_dir(&dir, lock);
            }
        }
    }

    /// Bring the found documents back as unsaved documents of `session`. Each keeps its
    /// name and its file; the file itself is not touched until the user saves. Returns the
    /// new document ids.
    pub fn restore(&mut self, session: &mut Session) -> Vec<String> {
        let mut ids = Vec::new();
        let ready = self.ensure_dir();
        for f in std::mem::take(&mut self.found) {
            let id = session.adopt_unsaved(f.doc, f.path.clone());
            self.restored.insert(id.clone());
            // The copy moves to this studio, so the document stays covered without a gap. One
            // that cannot move stays where it is and is this document's copy there.
            let moved = self.dir.join(format!("{id}.{EXT}"));
            let file = if ready && std::fs::rename(&f.file, &moved).is_ok() {
                moved
            } else {
                f.file
            };
            // A copy that is gone is written again with the next autosave.
            if file.is_file()
                && let Some(doc) = session.doc_arc(Some(&id))
            {
                self.copies.insert(
                    id.clone(),
                    Copy {
                        doc,
                        path: f.path,
                        file,
                    },
                );
            }
            ids.push(id);
        }
        self.drop_orphans();
        ids
    }

    /// Delete the found copies.
    pub fn discard(&mut self) {
        for f in std::mem::take(&mut self.found) {
            let _ = std::fs::remove_file(&f.file);
        }
        self.drop_orphans();
    }

    fn drop_orphans(&mut self) {
        for (dir, lock) in std::mem::take(&mut self.orphans) {
            if self.copies.values().any(|c| c.file.starts_with(&dir)) {
                self.kept.push((dir, lock));
            } else {
                remove_session_dir(&dir, lock);
            }
        }
    }

    /// Keep the copies in step with `unsaved`, the documents with unsaved changes, at time
    /// `now`. Copies of documents that are no longer in it (saved, closed) are removed at
    /// once. Changed documents are written [`AUTOSAVE_AFTER`] after the first change; until
    /// then the time left is returned, for one delayed repaint. `None`: nothing to wait for.
    pub fn tick(&mut self, unsaved: &[Unsaved], now: Instant) -> Option<Duration> {
        if self.finished {
            return None;
        }
        let gone: Vec<String> = self
            .copies
            .keys()
            .filter(|id| !unsaved.iter().any(|(u, _, _)| u == *id))
            .cloned()
            .collect();
        for id in gone {
            if let Some(copy) = self.copies.remove(&id) {
                self.send(Job::Remove(copy.file));
            }
        }
        let stale: Vec<&Unsaved> = unsaved
            .iter()
            .filter(|(id, doc, path)| {
                self.copies
                    .get(id)
                    .is_none_or(|c| !Arc::ptr_eq(&c.doc, doc) || c.path != *path)
            })
            .collect();
        if stale.is_empty() {
            self.stale_since = None;
            return None;
        }
        let waited = now.saturating_duration_since(*self.stale_since.get_or_insert(now));
        if waited < AUTOSAVE_AFTER {
            return Some(AUTOSAVE_AFTER - waited);
        }
        self.stale_since = None;
        let ready = self.ensure_dir();
        for (id, doc, path) in stale {
            if !ready && !self.copies.contains_key(id) {
                continue;
            }
            let header = Header {
                recovery: VERSION,
                path: path.clone(),
            };
            // A path that is not Unicode cannot be written; the copy then has no file.
            let Ok(header) = serde_json::to_string(&header).or_else(|_| {
                serde_json::to_string(&Header {
                    recovery: VERSION,
                    path: None,
                })
            }) else {
                continue;
            };
            let file = self.copy_file(id);
            self.send(Job::Write {
                doc: Arc::clone(doc),
                header,
                to: file.clone(),
            });
            self.copies.insert(
                id.clone(),
                Copy {
                    doc: Arc::clone(doc),
                    path: path.clone(),
                    file,
                },
            );
        }
        None
    }

    /// Wait until every write and removal asked for so far is on disk.
    pub fn flush(&mut self) {
        if self.tx.is_none() {
            return;
        }
        let (done, wait) = channel();
        self.send(Job::Sync(done));
        let _ = wait.recv();
    }

    /// The studio quits with every question answered: remove this session's copies and its
    /// directory. Copies still on offer stay for the next start.
    pub fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.tx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        for copy in std::mem::take(&mut self.copies).into_values() {
            let _ = std::fs::remove_file(copy.file);
        }
        for (dir, lock) in std::mem::take(&mut self.kept) {
            remove_session_dir(&dir, lock);
        }
        if let Some(lock) = self.lock.take() {
            drop(lock);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Where the copy of `doc_id` is, or goes when it has none yet.
    fn copy_file(&self, doc_id: &str) -> PathBuf {
        self.copies.get(doc_id).map_or_else(
            || self.dir.join(format!("{doc_id}.{EXT}")),
            |c| c.file.clone(),
        )
    }

    /// Create and lock this studio's session directory.
    fn ensure_dir(&mut self) -> bool {
        if self.lock.is_some() {
            return true;
        }
        let path = self.dir.join(LOCK_FILE);
        // Twice: a studio starting at the same moment may have taken the fresh directory
        // for an abandoned one and removed it before the lock was held.
        for _ in 0..2 {
            let data = self.root.parent().unwrap_or(&self.root);
            let made = labely_core::data_dir::create(data, &self.dir).and_then(|()| {
                File::options()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(&path)
            });
            let lock = match made {
                Ok(lock) => lock,
                Err(e) => {
                    tracing::warn!("no recovery directory {}: {e}", self.dir.display());
                    return false;
                }
            };
            match lock.try_lock() {
                Ok(()) if path.is_file() => {
                    self.lock = Some(lock);
                    return true;
                }
                Ok(()) | Err(TryLockError::WouldBlock) => {}
                // No file locks here: the copies are written, but no studio offers them.
                Err(TryLockError::Error(e)) => {
                    tracing::warn!("recovery directory {} not locked: {e}", self.dir.display());
                    self.lock = Some(lock);
                    return true;
                }
            }
        }
        false
    }

    /// Hand `job` to the writer thread; without one it runs here.
    fn send(&mut self, job: Job) {
        if self.tx.is_none() {
            let (tx, rx) = channel::<Job>();
            let spawned = std::thread::Builder::new()
                .name("labely-recovery".to_owned())
                .spawn(move || {
                    for job in rx {
                        run_job(job);
                    }
                });
            match spawned {
                Ok(worker) => {
                    self.tx = Some(tx);
                    self.worker = Some(worker);
                }
                Err(e) => tracing::warn!("no recovery writer thread: {e}"),
            }
        }
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                Err(back) => back.0,
            },
            None => job,
        };
        run_job(job);
    }
}

fn run_job(job: Job) {
    match job {
        Job::Write { doc, header, to } => {
            if let Err(e) = write_copy(&doc, &header, &to) {
                tracing::warn!("recovery copy {} not written: {e}", to.display());
            }
        }
        Job::Remove(file) => {
            let _ = std::fs::remove_file(file);
        }
        Job::Sync(done) => {
            let _ = done.send(());
        }
    }
}

/// Write the copy next to its place and rename it over, so a crash never leaves half a copy.
fn write_copy(doc: &Document, header: &str, to: &Path) -> Result<(), String> {
    let json = file::to_json(doc).map_err(|e| e.to_string())?;
    let tmp = to.with_extension("tmp");
    let write = || -> std::io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(header.as_bytes())?;
        f.write_all(b"\n")?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, to)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Read a copy; the document passes the same checks as an opened `.labely` file.
fn read_copy(path: &Path) -> Result<(Header, Document), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let (head, body) = text.split_once('\n').ok_or("no header line")?;
    let header: Header = serde_json::from_str(head).map_err(|e| format!("header: {e}"))?;
    if header.recovery != VERSION {
        return Err(format!("recovery version {}", header.recovery));
    }
    let doc = file::from_json(body).map_err(|e| e.to_string())?;
    Ok((header, doc))
}

/// Files in `dir` with the extension `ext`, in name order.
fn files_with(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext))
        .collect();
    files.sort();
    files
}

/// Remove an abandoned session directory whose lock we hold. It stays when it still holds
/// files other than the lock.
fn remove_session_dir(dir: &Path, lock: File) {
    let only_lock = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .all(|e| e.file_name() == LOCK_FILE || e.path().extension() == Some("tmp".as_ref()))
        })
        .unwrap_or(false);
    // Windows does not delete a file that is open, so the lock is let go first.
    drop(lock);
    if only_lock {
        let _ = std::fs::remove_dir_all(dir);
    }
}
