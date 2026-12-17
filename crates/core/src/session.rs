//! `Session`: open documents, undo history, journal. `execute` is the only mutation path.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::command::{CommandError, CommandKind, Ctx, ErrorCode};
use crate::commands::element::validate_element;
use crate::commands::meta::{batch_runs_on_copy, execute_split};
use crate::document::{Document, ElementId};
use crate::envelope::Envelope;
use crate::policy::Policy;
use crate::registry::Registry;
use crate::services::Services;

/// Maximum undo steps kept per document.
pub const UNDO_CAP: usize = 200;

/// Id of the batch command (it keeps its own `terse` param).
pub(crate) const BATCH_ID: &str = "command.batch";

/// One undo step: the document as it was before the step.
#[derive(Debug, Clone)]
pub(crate) struct HistoryStep {
    pub(crate) doc: Arc<Document>,
    pub(crate) label: String,
    pub(crate) coalesce: Option<String>,
}

/// An open document with its history. `Session::execute` clones it before every command, so
/// the history lists are shared: a clone copies no steps until one side changes them.
#[derive(Debug, Clone)]
pub(crate) struct OpenDoc {
    pub(crate) doc: Arc<Document>,
    pub(crate) path: Option<PathBuf>,
    /// Content at the last save/open; `None` for never-saved documents.
    pub(crate) saved: Option<Arc<Document>>,
    pub(crate) undo: Arc<VecDeque<HistoryStep>>,
    pub(crate) redo: Arc<Vec<HistoryStep>>,
    /// Selected element ids (view state; not part of undo).
    pub(crate) selection: Vec<ElementId>,
}

impl OpenDoc {
    pub(crate) fn new(doc: Document, path: Option<PathBuf>) -> Self {
        let doc = Arc::new(doc);
        let saved = path.as_ref().map(|_| doc.clone());
        Self {
            doc,
            path,
            saved,
            undo: Arc::default(),
            redo: Arc::default(),
            selection: Vec::new(),
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        match &self.saved {
            Some(s) => !(Arc::ptr_eq(s, &self.doc) || **s == *self.doc),
            None => true,
        }
    }

    pub(crate) fn push_undo(&mut self, step: HistoryStep) {
        let undo = Arc::make_mut(&mut self.undo);
        // Room first: a step past the cap would make the list grow.
        while undo.len() >= UNDO_CAP {
            undo.pop_front();
        }
        undo.push_back(step);
    }
}

/// Everything restorable: documents, histories, active document.
#[derive(Debug, Clone, Default)]
pub(crate) struct State {
    pub(crate) docs: BTreeMap<String, OpenDoc>,
    pub(crate) active: Option<String>,
    pub(crate) next_doc: u64,
    /// `(doc_id, key)` of the last coalescing edit.
    pub(crate) coalesce: Option<(String, String)>,
}

impl State {
    pub(crate) fn add_doc(&mut self, open: OpenDoc) -> String {
        self.next_doc += 1;
        let id = format!("doc{}", self.next_doc);
        self.docs.insert(id.clone(), open);
        self.active = Some(id.clone());
        id
    }
}

/// A journaled command invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub id: String,
    pub params: Value,
}

/// Run command `id` on a session that several threads share behind a mutex.
///
/// Like [`Session::execute`] with the lock held, except for the commands that wait for a
/// printer or the print queue, which declare `CommandMeta::detached`: `print.submit` (a
/// waited print), `job.wait`, `paper.detect` and the `device.*` commands that talk to a
/// printer. Those run on a [`Session::detached`] copy with the lock released, so
/// `job.cancel`, edits and renders are served meanwhile. They must not change session state (documents, history, journal): a
/// change made on the copy is lost. A print started this way prints the documents as they
/// were when it was called; later edits do not reach it.
///
/// A `command.batch` with such steps does not hold the lock either: a non-atomic one runs
/// step by step ([`execute_split`]), an atomic one on a copy that is taken over at its end
/// ([`Session::adopt_batch`]).
pub fn execute_shared(session: &Mutex<Session>, id: &str, params: Value) -> Envelope {
    execute_split(id, &params, &mut |id, params| {
        execute_one(session, id, params)
    })
    .unwrap_or_else(|| execute_one(session, id, params))
}

fn execute_one(session: &Mutex<Session>, id: &str, params: Value) -> Envelope {
    let mut s = session.lock().unwrap_or_else(PoisonError::into_inner);
    if batch_runs_on_copy(id, &params) {
        let (base, mut copy) = (s.detached(), s.detached());
        drop(s);
        let env = copy.execute(id, params);
        if !env.ok {
            return env;
        }
        let mut s = session.lock().unwrap_or_else(PoisonError::into_inner);
        return match s.adopt_batch(&base, copy) {
            Ok(()) => env,
            Err(e) => Envelope::failure(e),
        };
    }
    if !s.registry.get(id).is_some_and(|e| e.meta.detached) {
        return s.execute(id, params);
    }
    let mut detached = s.detached();
    drop(s);
    detached.execute(id, params)
}

/// Editing session. Create with [`Session::new`], drive with [`Session::execute`].
pub struct Session {
    pub(crate) state: State,
    pub(crate) journal: Vec<JournalEntry>,
    pub(crate) batch_depth: u32,
    services: Services,
    registry: &'static Registry,
    policy: Policy,
    /// Root of the local template library (`template.*`), if the frontend set one.
    template_dir: Option<PathBuf>,
    /// The user's paper library file (`paper.*`), if the frontend set one.
    paper_file: Option<PathBuf>,
    /// Print queue and history (`print.submit`, `job.*`).
    jobs: crate::jobs::PrintQueue,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("docs", &self.state.docs.keys().collect::<Vec<_>>())
            .field("active", &self.state.active)
            .field("journal_len", &self.journal.len())
            .finish_non_exhaustive()
    }
}

impl Session {
    pub fn new(services: Services) -> Self {
        let jobs = crate::jobs::PrintQueue::new(services.devices.clone());
        Self {
            state: State::default(),
            journal: Vec::new(),
            batch_depth: 0,
            services,
            registry: Registry::builtin(),
            policy: Policy::default(),
            template_dir: None,
            paper_file: None,
            jobs,
        }
    }

    /// Session with a policy (e.g. [`Policy::restricted`] for MCP).
    pub fn with_policy(services: Services, policy: Policy) -> Self {
        let mut s = Self::new(services);
        s.policy = policy;
        s
    }

    /// A copy for one command that must not hold up this session (see [`execute_shared`]):
    /// the same documents (shared, not copied), services, policy, directories and print
    /// queue, with no undo history and an empty journal. Changes made on the copy do not
    /// come back, unless [`Session::adopt_edit`] or [`Session::adopt_batch`] takes them over.
    pub fn detached(&self) -> Self {
        let mut state = self.state.clone();
        for open in state.docs.values_mut() {
            open.undo = Arc::default();
            open.redo = Arc::default();
        }
        Self {
            state,
            journal: Vec::new(),
            batch_depth: 0,
            services: self.services.clone(),
            registry: self.registry,
            policy: self.policy.clone(),
            template_dir: self.template_dir.clone(),
            paper_file: self.paper_file.clone(),
            jobs: self.jobs.clone(),
        }
    }

    /// A session of its own beside this one, for a job that brings its own document (a
    /// watch folder file, `POST /print` with a template; ADR-0051): the same services (so
    /// the same printer connections), directories and print queue, no documents, and
    /// `policy`.
    pub fn sibling(&self, policy: Policy) -> Self {
        Self {
            state: State::default(),
            journal: Vec::new(),
            batch_depth: 0,
            services: self.services.clone(),
            registry: self.registry,
            policy,
            template_dir: self.template_dir.clone(),
            paper_file: self.paper_file.clone(),
            jobs: self.jobs.clone(),
        }
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
    }

    /// Set the directory of the local template library (ADR-0018). Template commands address
    /// templates by name inside it, so it is not subject to the policy's file roots.
    pub fn set_template_dir(&mut self, dir: Option<PathBuf>) {
        self.template_dir = dir;
    }

    pub fn template_dir(&self) -> Option<&std::path::Path> {
        self.template_dir.as_deref()
    }

    /// Set the file holding the user's papers and RFID barcode links (ADR-0020). Like the
    /// template library it is addressed by id, so it is not subject to the policy's file
    /// roots. Without it only the bundled papers are available.
    pub fn set_paper_file(&mut self, path: Option<PathBuf>) {
        self.paper_file = path;
    }

    pub fn paper_file(&self) -> Option<&std::path::Path> {
        self.paper_file.as_deref()
    }

    /// The user's papers, or an empty library when no paper file is set.
    pub fn user_papers(&self) -> Result<crate::paper::UserPapers, crate::CommandError> {
        match &self.paper_file {
            Some(p) => crate::paper::UserPapers::load(p),
            None => Ok(crate::paper::UserPapers::default()),
        }
    }

    /// Set the print-history directory (ADR-0019); `None` keeps no history. Like the template
    /// library it is addressed by entry id, so it is not subject to the policy's file roots.
    pub fn set_history_dir(&mut self, dir: Option<PathBuf>) {
        self.jobs.set_history_dir(dir);
    }

    /// The print queue, shared with its worker thread.
    pub fn jobs(&self) -> &crate::jobs::PrintQueue {
        &self.jobs
    }

    /// Selected element ids of a document (default: active) that still exist.
    pub fn selection(&self, doc_id: Option<&str>) -> Vec<ElementId> {
        self.open(doc_id)
            .map(|o| {
                o.selection
                    .iter()
                    .copied()
                    .filter(|id| o.doc.element(*id).is_some())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the document (default: active) has unsaved changes.
    pub fn is_dirty(&self, doc_id: Option<&str>) -> bool {
        self.open(doc_id).is_some_and(OpenDoc::dirty)
    }

    /// File path of the document (default: active), if it has one.
    pub fn doc_path(&self, doc_id: Option<&str>) -> Option<&std::path::Path> {
        self.open(doc_id).and_then(|o| o.path.as_deref())
    }

    /// Label of the step `history.undo` would revert.
    pub fn undo_label(&self, doc_id: Option<&str>) -> Option<&str> {
        self.open(doc_id)
            .and_then(|o| o.undo.back())
            .map(|s| s.label.as_str())
    }

    pub fn services(&self) -> &Services {
        &self.services
    }

    pub fn registry(&self) -> &'static Registry {
        self.registry
    }

    /// Successful `journal` commands, in order.
    pub fn journal(&self) -> &[JournalEntry] {
        &self.journal
    }

    pub fn active_doc_id(&self) -> Option<&str> {
        self.state.active.as_deref()
    }

    pub fn doc_ids(&self) -> impl Iterator<Item = &str> {
        self.state.docs.keys().map(String::as_str)
    }

    /// A document by id, or the active one.
    pub fn doc(&self, doc_id: Option<&str>) -> Option<&Document> {
        let id = doc_id.or(self.state.active.as_deref())?;
        self.state.docs.get(id).map(|o| &*o.doc)
    }

    /// Shared handle to a document (default: active). Edits replace the `Arc`, so
    /// `Arc::ptr_eq` tells a viewer whether it must redraw.
    pub fn doc_arc(&self, doc_id: Option<&str>) -> Option<Arc<Document>> {
        self.open(doc_id).map(|o| o.doc.clone())
    }

    pub fn can_undo(&self, doc_id: Option<&str>) -> bool {
        self.open(doc_id).is_some_and(|o| !o.undo.is_empty())
    }

    pub fn can_redo(&self, doc_id: Option<&str>) -> bool {
        self.open(doc_id).is_some_and(|o| !o.redo.is_empty())
    }

    /// Add `doc` as an open, active document with unsaved changes and return its id. `path`
    /// is the file a later `doc.save` writes; nothing is read from or written to it here.
    ///
    /// For a frontend that brings back its own recovery copy after a crash (ADR-0046). It is
    /// not a command: agents cannot reach it, and it adds no undo step and no journal entry.
    pub fn adopt_unsaved(&mut self, doc: Document, path: Option<PathBuf>) -> String {
        let mut open = OpenDoc::new(doc, path);
        open.saved = None;
        self.state.coalesce = None;
        self.state.add_doc(open)
    }

    /// Take over the edit that `edited`, a [`Session::detached`] copy of this session, made to
    /// document `doc_id` since: its content, undo steps and journal entries, as if the command
    /// had run here. For a frontend that runs a slow edit off its UI thread.
    ///
    /// False, with nothing changed, when the document is closed or is no longer `base`, the
    /// one the copy was made with: the edit does not know about what changed meanwhile.
    pub fn adopt_edit(&mut self, doc_id: &str, base: &Arc<Document>, edited: Session) -> bool {
        let (mut state, journal) = (edited.state, edited.journal);
        let (Some(open), Some(new)) = (self.state.docs.get_mut(doc_id), state.docs.remove(doc_id))
        else {
            return false;
        };
        if !Arc::ptr_eq(&open.doc, base) {
            return false;
        }
        for step in new.undo.iter() {
            open.push_undo(step.clone());
            open.redo = Arc::default();
        }
        open.doc = new.doc;
        self.state.coalesce = state.coalesce;
        self.journal.extend(journal);
        true
    }

    /// Take over what an atomic batch did on `edited`: documents, undo steps, journal, and the
    /// selection and active document where it set them. `base` and `edited` are
    /// [`Session::detached`] copies of this session made at the same moment.
    ///
    /// All or nothing: an error, with nothing changed, when a document the batch touched was
    /// closed or edited here since, or when both sides opened one (they share its id).
    pub fn adopt_batch(&mut self, base: &Session, edited: Session) -> Result<(), CommandError> {
        let (was, new) = (&base.state, edited.state);
        let activated = new.active != was.active;
        let opened = new.next_doc != was.next_doc;
        let fits = new.docs.iter().all(|(id, open)| {
            let Some(prev) = was.docs.get(id) else {
                return true;
            };
            let changed = !Arc::ptr_eq(&prev.doc, &open.doc);
            match self.state.docs.get(id) {
                Some(live) => !changed || Arc::ptr_eq(&live.doc, &prev.doc),
                None => {
                    let shown = activated && new.active.as_ref() == Some(id);
                    !changed && !shown && open.selection == prev.selection
                }
            }
        });
        if !fits || (opened && self.state.next_doc != was.next_doc) {
            return Err(CommandError::new(
                ErrorCode::Cancelled,
                "a document was edited, opened or closed while the batch waited for the \
                 printer; nothing was changed",
            )
            .with_hint("read the document again, then repeat the batch"));
        }
        for (id, open) in new.docs {
            let (Some(prev), Some(live)) = (was.docs.get(&id), self.state.docs.get_mut(&id)) else {
                if !was.docs.contains_key(&id) {
                    self.state.docs.insert(id, open);
                }
                continue;
            };
            if open.selection != prev.selection {
                live.selection = open.selection;
            }
            if Arc::ptr_eq(&open.doc, &prev.doc) {
                continue;
            }
            for step in open.undo.iter() {
                live.push_undo(step.clone());
                live.redo = Arc::default();
            }
            live.doc = open.doc;
            self.state.coalesce = None;
        }
        if opened {
            self.state.next_doc = new.next_doc;
        }
        if activated {
            self.state.active = new.active;
        }
        self.journal.extend(edited.journal);
        Ok(())
    }

    fn open(&self, doc_id: Option<&str>) -> Option<&OpenDoc> {
        let id = doc_id.or(self.state.active.as_deref())?;
        self.state.docs.get(id)
    }

    /// Execute command `id`. The only way to change session state, apart from
    /// [`Session::adopt_unsaved`], and [`Session::adopt_edit`] and [`Session::adopt_batch`],
    /// which take over what a command did on a copy.
    ///
    /// Envelope-level params, removed before the command sees them: `terse: bool` (drop
    /// `result`) and `coalesce: "<key>"` (merge consecutive same-key edits into one undo step).
    pub fn execute(&mut self, id: &str, params: Value) -> Envelope {
        let Some(entry) = self.registry.get(id).copied() else {
            return Envelope::failure(self.registry.unknown(id));
        };
        let mut params = match params {
            Value::Null => Value::Object(Map::new()),
            v @ Value::Object(_) => v,
            other => {
                return Envelope::failure(
                    CommandError::bad_params(format!(
                        "params for `{id}` must be a JSON object, got {}",
                        type_name(&other)
                    ))
                    .with_hint("pass {} for commands without params"),
                );
            }
        };
        let (terse, coalesce) = match take_envelope_params(id, &mut params) {
            Ok(v) => v,
            Err(e) => return Envelope::failure(e),
        };
        if entry.meta.needs_print
            && let Err(e) = self.policy.check_print(id)
        {
            return Envelope::failure(e);
        }

        let before = self.state.clone();
        let journal_len = self.journal.len();
        let journal_params = entry.meta.journal.then(|| params.clone());
        let depth = self.batch_depth;

        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut ctx = Ctx::new(self);
            let r = (entry.run)(&mut ctx, params);
            (r, std::mem::take(&mut ctx.warnings))
        }));
        self.batch_depth = depth;

        match outcome {
            Err(panic) => {
                self.state = before;
                self.journal.truncate(journal_len);
                Envelope::failure(
                    CommandError::internal(format!(
                        "command `{id}` panicked: {}; state was restored",
                        panic_message(panic.as_ref())
                    ))
                    .with_hint("this is a bug in Labely; please report it"),
                )
            }
            Ok((Err(e), _)) => {
                self.state = before;
                self.journal.truncate(journal_len);
                Envelope::failure(e)
            }
            Ok((Ok(result), warnings)) => {
                if entry.meta.kind == CommandKind::Edit {
                    self.sync_mirrors(&before);
                }
                // Undo and redo are not checked: they only bring back an earlier state.
                if entry.meta.kind == CommandKind::Edit
                    && entry.meta.undoable
                    && let Err(e) = self.check_elements(&before)
                {
                    self.state = before;
                    self.journal.truncate(journal_len);
                    return Envelope::failure(e);
                }
                let (changed, created) = diff_state(&before, &self.state);
                if entry.meta.kind == CommandKind::Edit && entry.meta.undoable {
                    self.record_history(&before, id, coalesce);
                }
                if let Some(params) = journal_params {
                    self.journal.push(JournalEntry {
                        id: id.to_owned(),
                        params,
                    });
                }
                let result = (!terse).then_some(result);
                Envelope::success(result, changed, created, warnings)
            }
        }
    }

    /// Re-derive linked mirror copies in every document an edit replaced.
    fn sync_mirrors(&mut self, before: &State) {
        for (doc_id, open) in &mut self.state.docs {
            if before
                .docs
                .get(doc_id)
                .is_some_and(|p| Arc::ptr_eq(&p.doc, &open.doc))
            {
                continue;
            }
            if open.doc.elements().any(|e| e.mirror.is_some()) {
                let mut doc = (*open.doc).clone();
                doc.sync_mirrors();
                if doc != *open.doc {
                    open.doc = Arc::new(doc);
                }
            }
        }
    }

    /// Refuse an edit that leaves an element the file loader would refuse, such as a mirror
    /// copy or a turned element past the coordinate range: the saved file would not open.
    /// An element that was already invalid is let through, so it can be repaired in steps.
    fn check_elements(&self, before: &State) -> Result<(), CommandError> {
        for (doc_id, open) in &self.state.docs {
            let prev = before.docs.get(doc_id).map(|p| &p.doc);
            if prev.is_some_and(|p| Arc::ptr_eq(p, &open.doc)) {
                continue;
            }
            for e in open.doc.elements() {
                let Err(err) = validate_element(e) else {
                    continue;
                };
                let was_invalid = prev
                    .and_then(|p| p.element(e.id))
                    .is_some_and(|old| validate_element(old).is_err());
                if was_invalid {
                    continue;
                }
                let (what, hint) = match e.mirror {
                    Some(m) => (
                        format!("element {}, the mirror copy of element {},", e.id.0, m.of.0),
                        "a mirror copy follows its source and the label size; unlink it with \
                         element.set_props {props: {mirror: null}} or delete it",
                    ),
                    None => (
                        format!("element {}", e.id.0),
                        "move the element closer to the label first",
                    ),
                };
                return Err(CommandError::bad_params(format!(
                    "{what} would become invalid: {}",
                    err.message
                ))
                .with_hint(hint));
            }
        }
        Ok(())
    }

    /// Push one undo step per document that `before` had and that changed.
    fn record_history(&mut self, before: &State, label: &str, coalesce: Option<String>) {
        let mut touched = None;
        for (doc_id, open) in &mut self.state.docs {
            let Some(prev) = before.docs.get(doc_id) else {
                continue;
            };
            if Arc::ptr_eq(&prev.doc, &open.doc) || *prev.doc == *open.doc {
                continue;
            }
            let merge = match (&coalesce, &before.coalesce) {
                (Some(key), Some((last_doc, last_key))) => {
                    last_doc == doc_id
                        && last_key == key
                        && open
                            .undo
                            .back()
                            .is_some_and(|s| s.coalesce.as_ref() == Some(key))
                }
                _ => false,
            };
            if !merge {
                open.push_undo(HistoryStep {
                    doc: prev.doc.clone(),
                    label: label.to_owned(),
                    coalesce: coalesce.clone(),
                });
            }
            open.redo = Arc::default();
            touched = Some(doc_id.clone());
        }
        if let Some(doc_id) = touched {
            self.state.coalesce = coalesce.map(|k| (doc_id, k));
        }
    }

    /// After a successful atomic batch: replace the steps' history with one step per document.
    pub(crate) fn collapse_history(&mut self, before: &State, label: &str) {
        for (doc_id, open) in &mut self.state.docs {
            match before.docs.get(doc_id) {
                Some(prev) => {
                    open.undo = prev.undo.clone();
                    open.redo = prev.redo.clone();
                    if !(Arc::ptr_eq(&prev.doc, &open.doc) || *prev.doc == *open.doc) {
                        open.push_undo(HistoryStep {
                            doc: prev.doc.clone(),
                            label: label.to_owned(),
                            coalesce: None,
                        });
                        open.redo = Arc::default();
                    }
                }
                None => {
                    open.undo = Arc::default();
                    open.redo = Arc::default();
                }
            }
        }
        self.state.coalesce = None;
    }
}

pub(crate) fn take_envelope_params(
    id: &str,
    params: &mut Value,
) -> Result<(bool, Option<String>), CommandError> {
    let Value::Object(map) = params else {
        return Ok((false, None));
    };
    let terse = if id == BATCH_ID {
        false
    } else {
        match map.remove("terse") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => b,
            Some(other) => {
                return Err(CommandError::bad_params(format!(
                    "`terse` must be a boolean, got {}",
                    type_name(&other)
                ))
                .with_param("terse"));
            }
        }
    };
    let coalesce = match map.remove("coalesce") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() => Some(s),
        Some(_) => {
            return Err(
                CommandError::bad_params("`coalesce` must be a non-empty string key")
                    .with_param("coalesce"),
            );
        }
    };
    Ok((terse, coalesce))
}

/// Element ids changed (modified/removed) and created between two states.
fn diff_state(before: &State, after: &State) -> (Vec<ElementId>, Vec<ElementId>) {
    let mut changed = BTreeSet::new();
    let mut created = BTreeSet::new();
    for (doc_id, open) in &after.docs {
        let prev = before.docs.get(doc_id);
        if let Some(prev) = prev
            && Arc::ptr_eq(&prev.doc, &open.doc)
        {
            continue;
        }
        let old: BTreeMap<ElementId, _> = prev
            .map(|p| p.doc.elements().map(|e| (e.id, e)).collect())
            .unwrap_or_default();
        let new: BTreeMap<ElementId, _> = open.doc.elements().map(|e| (e.id, e)).collect();
        for (id, e) in &new {
            match old.get(id) {
                None => {
                    created.insert(*id);
                }
                Some(o) if *o != *e => {
                    changed.insert(*id);
                }
                Some(_) => {}
            }
        }
        changed.extend(old.keys().filter(|id| !new.contains_key(id)));
        // Z-order changes leave elements equal; report the moved ones too.
        if let Some(prev) = prev {
            let a = prev
                .doc
                .elements()
                .map(|e| e.id)
                .filter(|id| new.contains_key(id));
            let b = open
                .doc
                .elements()
                .map(|e| e.id)
                .filter(|id| old.contains_key(id));
            for (x, y) in a.zip(b) {
                if x != y {
                    changed.insert(x);
                    changed.insert(y);
                }
            }
        }
    }
    (changed.into_iter().collect(), created.into_iter().collect())
}

pub(crate) fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `execute` writes session state only for edits and journaled commands. A detached
    /// command's writes would be lost with its copy, so it must be neither.
    #[test]
    fn detached_commands_write_no_session_state() {
        let mut detached = 0;
        for e in Registry::builtin()
            .entries()
            .iter()
            .filter(|e| e.meta.detached)
        {
            let m = e.meta;
            assert!(
                m.kind == CommandKind::Device && !m.journal && !m.undoable,
                "{}: {m:?}",
                e.id
            );
            detached += 1;
        }
        assert!(detached > 0, "no command is detached");
    }

    struct NoServices;

    impl crate::services::Renderer for NoServices {
        fn render(
            &self,
            _: &Document,
            _: &crate::services::RenderOptions,
        ) -> Result<crate::services::RenderOutput, crate::services::RenderError> {
            unreachable!()
        }
        fn decode_codes(&self, _: &crate::raster::Bitmap1) -> Vec<crate::services::DecodedCode> {
            unreachable!()
        }
        fn to_png(
            &self,
            _: &crate::raster::Bitmap1,
        ) -> Result<Vec<u8>, crate::services::RenderError> {
            unreachable!()
        }
    }

    impl crate::services::DeviceHub for NoServices {
        fn models(&self) -> Vec<crate::services::ModelInfo> {
            Vec::new()
        }
        fn scan(
            &self,
            _: u64,
        ) -> Result<Vec<crate::services::DeviceInfo>, crate::services::DeviceError> {
            unreachable!()
        }
        fn connected(&self) -> Vec<crate::services::DeviceInfo> {
            Vec::new()
        }
        fn connect(
            &self,
            _: &str,
        ) -> Result<crate::services::DeviceInfo, crate::services::DeviceError> {
            unreachable!()
        }
        fn disconnect(&self, _: &str) -> Result<(), crate::services::DeviceError> {
            unreachable!()
        }
        fn status(
            &self,
            _: &str,
        ) -> Result<crate::services::DeviceStatus, crate::services::DeviceError> {
            unreachable!()
        }
        fn print(
            &self,
            _: &str,
            _: crate::services::PrintRequest,
            _: &crate::services::JobControl,
        ) -> Result<crate::services::PrintReport, crate::services::DeviceError> {
            unreachable!()
        }
    }

    /// A faulty query: it changes everything it can reach, then fails or panics.
    struct BadQuery;

    impl crate::command::Command for BadQuery {
        const ID: &'static str = "test.bad_query";
        type Params = serde_json::Map<String, Value>;
        type Output = ();

        fn meta() -> crate::command::CommandMeta {
            crate::command::CommandMeta::query("Bad", "Bad")
        }

        fn run(ctx: &mut Ctx<'_>, p: Self::Params) -> Result<(), CommandError> {
            ctx.doc_mut(None)?.name = "changed".to_owned();
            let state = &mut ctx.session().state;
            for open in state.docs.values_mut() {
                Arc::make_mut(&mut open.undo).pop_back();
                Arc::make_mut(&mut open.redo).clear();
            }
            state.active = None;
            state.coalesce = None;
            assert!(!p.contains_key("panic"), "bad query");
            Err(CommandError::internal("bad query"))
        }
    }

    #[test]
    fn a_failing_query_leaves_documents_and_history_alone() {
        let services = Services {
            renderer: Arc::new(NoServices),
            devices: Arc::new(NoServices),
        };
        let mut s = Session::new(services);
        let run = |s: &mut Session, id: &str, p: Value| {
            let env = s.execute(id, p);
            assert!(env.ok, "{id}: {:?}", env.error);
        };
        run(
            &mut s,
            "doc.new",
            serde_json::json!({"width_mm": 50, "height_mm": 30}),
        );
        for x in 1..4 {
            run(
                &mut s,
                "element.add_text",
                serde_json::json!({"text": "a", "x_mm": x, "y_mm": 1, "width_mm": 9, "height_mm": 5}),
            );
        }
        run(&mut s, "history.undo", serde_json::json!({}));
        let builtin = s.registry;
        for params in [serde_json::json!({}), serde_json::json!({"panic": true})] {
            let before = s.state.clone();
            let journal = s.journal.clone();
            s.registry = Box::leak(Box::new(Registry::new(vec![crate::registry::Entry::of::<
                BadQuery,
            >()])));
            assert!(!s.execute("test.bad_query", params).ok);
            s.registry = builtin;
            assert_eq!(s.state.active, before.active);
            assert_eq!(s.journal, journal);
            let (a, b) = (&s.state.docs["doc1"], &before.docs["doc1"]);
            assert!(Arc::ptr_eq(&a.doc, &b.doc));
            // The snapshot shares the history lists instead of copying their steps.
            assert!(Arc::ptr_eq(&a.undo, &b.undo) && Arc::ptr_eq(&a.redo, &b.redo));
            assert_eq!((a.undo.len(), a.redo.len()), (2, 1));
        }
        run(&mut s, "history.redo", serde_json::json!({}));
        assert_eq!(s.doc(None).map(|d| d.elements().count()), Some(3));
    }

    /// Issue #277: an edit made on a copy comes back with its undo step and journal entry,
    /// and only onto the document the copy was made with.
    #[test]
    fn an_edit_made_on_a_copy_is_taken_over_once() {
        let mut s = Session::new(Services {
            renderer: Arc::new(NoServices),
            devices: Arc::new(NoServices),
        });
        let text = |s: &mut Session, x: u32| {
            let p = serde_json::json!(
                {"text": "a", "x_mm": x, "y_mm": 1, "width_mm": 9, "height_mm": 5}
            );
            assert!(s.execute("element.add_text", p).ok);
        };
        let new = serde_json::json!({"width_mm": 50, "height_mm": 30});
        assert!(s.execute("doc.new", new).ok);
        text(&mut s, 1);
        assert!(s.execute("history.undo", Value::Null).ok);
        let base = s.doc_arc(None).unwrap();
        let journal = s.journal.len();
        let (mut a, mut b) = (s.detached(), s.detached());
        text(&mut a, 2);
        text(&mut b, 3);

        assert!(s.adopt_edit("doc1", &base, a));
        assert_eq!(s.doc(None).unwrap().elements().count(), 1);
        assert_eq!(s.journal.len(), journal + 1);
        assert_eq!(s.undo_label(None), Some("element.add_text"));
        assert!(!s.can_redo(None));

        // The label changed since the second copy was made.
        assert!(!s.adopt_edit("doc1", &base, b));
        assert_eq!(s.doc(None).unwrap().elements().next().unwrap().x_mm, 2.0);
        assert!(s.execute("history.undo", Value::Null).ok);
        assert_eq!(s.doc(None).unwrap().elements().count(), 0);

        let (base, mut c) = (s.doc_arc(None).unwrap(), s.detached());
        text(&mut c, 4);
        assert!(s.execute("doc.close", Value::Null).ok);
        assert!(!s.adopt_edit("doc1", &base, c));
    }
}
