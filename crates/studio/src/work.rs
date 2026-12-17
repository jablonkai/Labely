//! Slow work other than printer I/O (see `devices.rs`) off the UI thread: exports, reading
//! PDF pages and encoding a pasted image.
//!
//! [`start`] runs a closure on a worker thread with a [`Session::detached`] copy, so it sees
//! the documents as they were when the user asked. What it returns is applied on the UI
//! thread by [`poll`], in a later frame; that part must check that its document is still
//! there.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Context;
use labely_core::{CommandError, Envelope, Session};

use crate::app::LabelyApp;

/// What a worker does. Work of one kind runs once at a time: [`start`] refuses a second one,
/// [`queue`] keeps it for later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Write PNG or PDF files.
    Export,
    /// Read a PDF to open the import dialog.
    PdfOpen,
    /// Draw the preview of a PDF page.
    PdfPage,
    /// Draw a PDF page for the label and add it.
    PdfImport,
    /// Encode an image from the clipboard.
    PasteImage,
}

impl Kind {
    fn text_key(self) -> &'static str {
        match self {
            Self::Export => "status-exporting",
            Self::PdfOpen | Self::PdfPage => "status-reading-pdf",
            Self::PdfImport | Self::PasteImage => "status-adding-image",
        }
    }
}

type Apply = Box<dyn FnOnce(&mut LabelyApp) + Send>;
/// Starts queued work; false when there is no thread for it.
type Begin = Box<dyn FnOnce(&mut LabelyApp) -> bool + Send>;

struct Done {
    id: u64,
    apply: Apply,
}

/// The work in flight and the channel its results come back on.
pub struct Work {
    tx: Sender<Done>,
    rx: Receiver<Done>,
    running: Vec<(u64, Kind)>,
    /// What [`queue`] holds until the work of its kind before it is done, oldest first.
    waiting: VecDeque<(Kind, Begin)>,
    next_id: u64,
    /// The UI context, known from the first frame on: a worker wakes the idle window with it.
    wake: Arc<OnceLock<Context>>,
}

impl Default for Work {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            running: Vec::new(),
            waiting: VecDeque::new(),
            next_id: 0,
            wake: Arc::default(),
        }
    }
}

impl std::fmt::Debug for Work {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Work")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl Work {
    pub fn busy(&self) -> bool {
        !self.running.is_empty()
    }

    /// Work of `kind` is in flight.
    pub fn running(&self, kind: Kind) -> bool {
        self.running.iter().any(|(_, k)| *k == kind)
    }
}

/// Run `job` on a worker thread and give its result to `apply`, with the id returned here.
/// `None` when it did not start: work of that kind is still in flight, or there is no thread.
pub fn start<T: Send + 'static>(
    app: &mut LabelyApp,
    kind: Kind,
    job: impl FnOnce(Session) -> T + Send + 'static,
    apply: impl FnOnce(&mut LabelyApp, u64, T) + Send + 'static,
) -> Option<u64> {
    if app.work.running(kind) {
        return None;
    }
    app.work.next_id += 1;
    let id = app.work.next_id;
    let session = app.session.detached();
    let tx = app.work.tx.clone();
    let wake = Arc::clone(&app.work.wake);
    let spawned = std::thread::Builder::new()
        .name("labely-work".to_owned())
        .spawn(move || {
            // Commands catch their own panics; a panic elsewhere must not leave the work
            // "in flight" for ever.
            let out = catch_unwind(AssertUnwindSafe(|| job(session)));
            let apply: Apply = match out {
                Ok(out) => Box::new(move |app| apply(app, id, out)),
                Err(_) => Box::new(|app| {
                    let e = CommandError::internal("a background task panicked");
                    crate::devices::report(app, &Envelope::failure(e));
                }),
            };
            // The app is gone when the window closed meanwhile; nobody wants the result.
            let _ = tx.send(Done { id, apply });
            if let Some(ctx) = wake.get() {
                ctx.request_repaint();
            }
        });
    match spawned {
        Ok(_) => {
            app.work.running.push((id, kind));
            Some(id)
        }
        Err(e) => {
            app.set_status(e.to_string(), true);
            None
        }
    }
}

/// As [`start`], but behind work of that kind in flight instead of not at all. The results
/// are applied in the order of the calls.
pub fn queue<T: Send + 'static>(
    app: &mut LabelyApp,
    kind: Kind,
    job: impl FnOnce(Session) -> T + Send + 'static,
    apply: impl FnOnce(&mut LabelyApp, u64, T) + Send + 'static,
) {
    if app.work.running(kind) {
        let begin: Begin = Box::new(move |app| start(app, kind, job, apply).is_some());
        app.work.waiting.push_back((kind, begin));
    } else {
        start(app, kind, job, apply);
    }
}

fn finish(app: &mut LabelyApp, done: Done) {
    let at = app.work.running.iter().position(|(id, _)| *id == done.id);
    if let Some((_, kind)) = at.map(|at| app.work.running.remove(at)) {
        // The next one of this kind, or the one after it when it cannot start.
        while let Some(next) = app.work.waiting.iter().position(|(k, _)| *k == kind)
            && let Some((_, begin)) = app.work.waiting.remove(next)
            && !begin(app)
        {}
    }
    (done.apply)(app);
}

/// Apply the results that arrived since the last frame. As agent edits, they wait while a
/// canvas gesture is in progress.
pub fn poll(app: &mut LabelyApp, ctx: &Context) {
    let _ = app.work.wake.set(ctx.clone());
    while app.ui.gesture.is_none()
        && let Ok(done) = app.work.rx.try_recv()
    {
        finish(app, done);
    }
    if app.work.busy() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// Block until everything in flight has finished and is applied, or `timeout` passed; true
/// when nothing is left. For tests and scripts: the frame loop uses [`poll`].
pub fn wait(app: &mut LabelyApp, timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    while app.work.busy() {
        let left = until.saturating_duration_since(Instant::now());
        match app.work.rx.recv_timeout(left) {
            Ok(done) => finish(app, done),
            Err(_) => return false,
        }
    }
    true
}

/// Text for the work in flight.
pub fn busy_text(app: &LabelyApp) -> Option<String> {
    let (_, kind) = app.work.running.first()?;
    Some(app.i18n.t(kind.text_key()))
}
