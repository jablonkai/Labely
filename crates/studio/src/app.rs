//! `LabelyApp`: session, view state and the frame loop. Every edit goes through
//! [`LabelyApp::run`], which calls `Session::execute` (ADR-0004).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::{Context, Ui};
use labely_core::{Document, ElementId, Envelope, Policy, Session};
use labely_i18n::{Arg, I18n, Lang};
use serde_json::{Value, json};

use crate::agent_folders::AgentFolders;
use crate::mcp_host::{AgentDone, McpCall, McpHost};
use crate::prefs::{PREFS_FILE, Prefs, Units};
use crate::recovery::{RECOVERY_DIR, Recovery};
use crate::work::Kind;
use crate::{canvas, dialogs, menu, panels};

/// How often the window is repainted while a detached agent command runs.
const AGENT_POLL: Duration = Duration::from_millis(100);

/// The native Quit menu item was picked; the next frame starts the quit.
static QUIT_ASKED: AtomicBool = AtomicBool::new(false);

/// Ask the studio to quit, as closing its window does: unsaved documents and unfinished
/// print jobs are asked about first. For native menus, which run outside the frame loop;
/// request a repaint after it.
pub fn ask_quit() {
    QUIT_ASKED.store(true, Ordering::Relaxed);
}

/// The system asked the studio to quit and waits for the answer; the next frame starts
/// the quit.
static SYSTEM_QUIT_ASKED: AtomicBool = AtomicBool::new(false);

/// Every quit question is answered and the window closes.
static QUIT_CONFIRMED: AtomicBool = AtomicBool::new(false);

/// What the system is told when it asks the studio to quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemQuit {
    /// Nothing is left to ask: quit now.
    Now,
    /// The user is asked first; the answer goes to [`LabelyApp::system_quit_reply`].
    Later,
}

/// The system asks the studio to quit without a close request: on macOS the Dock's Quit, a
/// logout, a restart or a shutdown (`terminate:`). Like [`ask_quit`], and the system gets
/// the user's answer, so a logout goes on after it or is cancelled. Request a repaint after
/// [`SystemQuit::Later`].
pub fn ask_system_quit() -> SystemQuit {
    if QUIT_CONFIRMED.load(Ordering::Relaxed) {
        return SystemQuit::Now;
    }
    SYSTEM_QUIT_ASKED.store(true, Ordering::Relaxed);
    SystemQuit::Later
}

/// Spreadsheet-style column name: 0 → A, 26 → AA.
pub fn column_name(i: usize) -> String {
    labely_core::commands::data::column_letter(i)
}

/// Start-up options.
#[derive(Debug, Clone)]
pub struct StudioOptions {
    /// Start the MCP server (Streamable HTTP on loopback).
    pub mcp: bool,
    pub mcp_port: u16,
    /// Directories agents may read and write in this run; default: the ones from the
    /// preferences, else [`Self::agent_default_folder`].
    pub agent_roots: Vec<PathBuf>,
    /// The folder agents may use until the user picks others; default `Documents/Labely` in
    /// the home directory.
    pub agent_default_folder: Option<PathBuf>,
    /// Document to open at start.
    pub open: Option<PathBuf>,
    /// Open [`Self::open`] for printing, with editing locked (`--print-mode`, ADR-0058).
    pub print_mode: bool,
    /// UI language of this run, over the saved one (`--lang`); `None`: the saved one, else the
    /// system's.
    pub lang: Option<Lang>,
    /// Show native file dialogs (off in tests).
    pub native_dialogs: bool,
    /// Asked for files in place of the native dialogs (tests); it also works with
    /// `native_dialogs` off.
    pub file_picker: Option<std::sync::Arc<dyn crate::files::FilePicker>>,
    /// MCP connection file; default `<app-data>/mcp-connection.json`.
    pub connection_file: Option<PathBuf>,
    /// Template library; default `<app-data>/templates`.
    pub template_dir: Option<PathBuf>,
    /// Print history; default `<app-data>/history`.
    pub history_dir: Option<PathBuf>,
    /// The user's papers and RFID links; default `<app-data>/papers.json`.
    pub paper_file: Option<PathBuf>,
    /// Studio preferences (recent files, units); default `<app-data>/studio.json`.
    pub prefs_file: Option<PathBuf>,
    /// Recovery copies of unsaved documents (ADR-0046); default `<app-data>/recovery`.
    pub recovery_dir: Option<PathBuf>,
}

/// File name of the user's paper library under `<app-data>`.
pub const PAPER_FILE: &str = "papers.json";

impl Default for StudioOptions {
    fn default() -> Self {
        Self {
            mcp: true,
            mcp_port: labely_mcp::connection::DEFAULT_PORT,
            agent_roots: Vec::new(),
            agent_default_folder: None,
            open: None,
            print_mode: false,
            lang: None,
            native_dialogs: true,
            file_picker: None,
            connection_file: None,
            template_dir: None,
            history_dir: None,
            paper_file: None,
            prefs_file: None,
            recovery_dir: None,
        }
    }
}

/// A canvas drag in progress; one coalesced undo step.
#[derive(Debug, Clone)]
pub enum Gesture {
    Move {
        start: egui::Pos2,
        originals: Vec<(ElementId, f64, f64)>,
        /// Union of the moving elements' bounding boxes at the start, mm.
        bounds: (f64, f64, f64, f64),
        key: String,
    },
    Resize {
        id: ElementId,
        handle: (i8, i8),
        orig: canvas::Frame,
        key: String,
    },
    Rotate {
        id: ElementId,
        center: egui::Pos2,
        start_angle: f32,
        orig_deg: f64,
        key: String,
    },
    /// Rubber-band selection from empty canvas; `base` stays selected (Shift adds).
    Marquee {
        start: egui::Pos2,
        current: egui::Pos2,
        base: Vec<ElementId>,
    },
    /// The view is being dragged (middle button, or Space with the primary button).
    Pan,
}

/// A status line message.
#[derive(Debug, Clone)]
pub struct Status {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

/// Which modal is open.
#[derive(Debug, Clone, PartialEq)]
pub enum Dialog {
    NewDoc(dialogs::NewDocForm),
    SaveTemplate(crate::templates::SaveForm),
    Papers(crate::paper::PaperView),
    Device(crate::paper::DeviceView),
    Print,
    Export(dialogs::ExportForm),
    /// Import a PDF page as an image (ADR-0053).
    PdfImport(crate::pdf_import::PdfForm),
    About,
    /// Share the label as a link or QR code (ADR-0057).
    Share(crate::share::ShareView),
    /// Paste a `labely://` link to open.
    OpenLink(String),
    /// Close a document that has unsaved changes?
    ConfirmClose(String),
    /// Leave the operator screen for the full editor (ADR-0058)?
    ConfirmEdit,
    /// Quit while print jobs are queued or printing?
    ConfirmQuit,
    /// The quit waits for an export to finish.
    QuitExport,
    /// Restore the unsaved documents a crashed studio left? They are in
    /// [`LabelyApp::recovery`].
    Recover,
}

/// The window was asked to close and the user is answering the questions before it does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quit {
    /// Documents the user chose not to save.
    pub discard: Vec<String>,
    /// The user accepted that the print jobs stop.
    pub stop_jobs: bool,
    /// Every question is answered: the next close request goes through.
    pub confirmed: bool,
}

/// What the pane next to the editor's icon rail shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftTab {
    #[default]
    Insert,
    Layers,
    Data,
    Templates,
}

/// View state; never part of a document.
#[derive(Debug)]
pub struct UiState {
    /// Screen points per mm.
    pub zoom: f32,
    /// Offset of the label from its centred place on the canvas, screen points.
    pub pan: egui::Vec2,
    pub fit_pending: bool,
    pub show_layers: bool,
    pub show_props: bool,
    pub show_check: bool,
    pub show_printers: bool,
    pub show_preview: bool,
    pub show_data: bool,
    /// Snap moved elements to the label, other elements and the grid.
    pub snap: bool,
    pub show_grid: bool,
    /// Grid spacing, mm.
    pub grid_mm: f64,
    /// Label colour shown on the canvas (not printed).
    pub label_color: [u8; 3],
    /// Snap guides of the current drag, mm: (vertical x lines, horizontal y lines).
    pub guides: (Vec<f64>, Vec<f64>),
    /// Focused table cell (row, column) in the properties panel.
    pub table_cell: (usize, usize),
    /// Data record shown on the canvas, 1-based.
    pub record: usize,
    pub gesture: Option<Gesture>,
    pub gesture_seq: u64,
    /// Edit session counter behind [`LabelyApp::edit_key`].
    pub edit_seq: u64,
    /// Active document and selection the edit session belongs to.
    pub edit_at: (Option<String>, Vec<ElementId>),
    /// Widget that had keyboard focus when the edit session began.
    pub edit_focus: Option<egui::Id>,
    pub dialog: Option<Dialog>,
    pub status: Option<Status>,
    /// Last `doc.check` result per document, with the content it was run on; read it with
    /// [`LabelyApp::check_result`].
    pub checks: std::collections::BTreeMap<String, (Arc<Document>, Value)>,
    pub print: dialogs::PrintForm,
    /// What the print form held for the documents that are not in front.
    pub print_kept: std::collections::BTreeMap<String, dialogs::DocPrint>,
    /// Last `device.scan` result.
    pub scanned: Vec<Value>,
    /// Last `paper.detect` result with an RFID tag.
    pub detected: Option<Value>,
    pub allow_agent_print: bool,
    /// Recent agent commands, newest last.
    pub agent_log: VecDeque<String>,
    /// Canvas mapping of the last frame (for tests and tools).
    pub last_view: Option<crate::canvas::View>,
    /// Last seen state of each print job, to report finished jobs once.
    pub jobs_seen: std::collections::BTreeMap<String, labely_core::jobs::JobState>,
    /// Show rulers along the canvas edges.
    pub show_rulers: bool,
    /// The text property field, for reading its selection when styling spans.
    pub text_edit_id: Option<egui::Id>,
    /// The last studio copy, for Edit → Paste (egui cannot read the system clipboard on
    /// demand) and to offset pastes into the document it came from.
    pub clipboard: Option<menu::Copied>,
    /// The spreadsheet last attached in the studio, for switching sheet or header row.
    pub workbook: Option<Workbook>,
    /// Last `device.status` result per printer address.
    pub device_status: std::collections::BTreeMap<String, Value>,
    /// Address of the last printer that failed to connect, for the troubleshooting tips.
    pub connect_failed: Option<String>,
    /// The home tab is in front (documents stay open behind it).
    pub home: bool,
    /// Active document of the last frame; switching documents leaves the home tab.
    pub last_active: Option<String>,
    pub home_page: crate::home::Page,
    pub left_tab: LeftTab,
    /// The inspector shows the label even with a selection.
    pub inspector_label: bool,
    /// Template listing for the home screen and the templates pane.
    pub template_cache: Option<Vec<labely_core::commands::template::TemplateInfo>>,
    /// Loaded roll the template cache was read for.
    pub template_cache_paper: Option<String>,
    pub layer_query: String,
    /// Value typed or scanned into the records table's find box.
    pub record_query: String,
    /// Record the last find landed on, offered for printing.
    pub found_record: Option<usize>,
    pub home_query: String,
    /// The zoom was set by fitting the label; refit when the canvas changes size.
    pub fitted: bool,
    /// Settings page: highlighted section, and the one to scroll to.
    pub settings_section: String,
    pub settings_jump: Option<String>,
    /// Printer shown on the printers page.
    pub printer: Option<String>,
    /// Address typed on the printers page.
    pub manual_address: String,
    /// Model picked for the typed address; empty leaves the printer to be recognised.
    pub manual_model: String,
    /// Model picked for a found `usb:` port, by address.
    pub scan_models: std::collections::BTreeMap<String, String>,
    /// Template library page.
    pub gallery: crate::templates::Gallery,
    /// Print history page, loaded when it is opened.
    pub history: Option<crate::jobs::HistoryView>,
    /// Dialog to open when the current one closes (e.g. "From a template instead").
    pub dialog_next: Option<Dialog>,
    /// Templates pane: search text and the Starter / Mine switch.
    pub template_query: String,
    pub templates_own: bool,
    /// Canvas size of the last frame.
    pub canvas_size: Option<egui::Vec2>,
    /// The window is closing; `None` while nobody asked it to.
    pub quit: Option<Quit>,
    /// The system asked for the quit and waits to hear whether it goes ahead.
    pub system_quit: bool,
    /// Documents opened for printing (ADR-0058): the operator screen shows them, with
    /// editing locked. How a document is opened, never part of it.
    pub operator: std::collections::BTreeSet<String>,
}

/// A spreadsheet attached from the studio.
#[derive(Debug, Clone, PartialEq)]
pub struct Workbook {
    pub path: PathBuf,
    /// Document it was attached to.
    pub doc_id: String,
    pub sheets: Vec<String>,
    pub sheet: Option<String>,
    pub header: bool,
}

impl UiState {
    pub const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 1.0..=80.0;

    /// Multiply the zoom by `factor`, keeping the label point at `anchor` in place. `anchor`
    /// is a screen offset from where the centred label's middle sits; zero is the middle of
    /// the canvas.
    pub fn zoom_about(&mut self, factor: f32, anchor: egui::Vec2) {
        let zoom = (self.zoom * factor).clamp(*Self::ZOOM_RANGE.start(), *Self::ZOOM_RANGE.end());
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
        self.fitted = false;
    }
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            zoom: 8.0,
            pan: egui::Vec2::ZERO,
            fit_pending: true,
            show_layers: true,
            show_props: true,
            show_check: false,
            show_printers: false,
            show_preview: false,
            show_data: false,
            table_cell: (0, 0),
            snap: true,
            show_grid: false,
            grid_mm: 1.0,
            label_color: [255, 255, 255],
            guides: (Vec::new(), Vec::new()),
            record: 1,
            gesture: None,
            gesture_seq: 0,
            edit_seq: 0,
            edit_at: (None, Vec::new()),
            edit_focus: None,
            dialog: None,
            status: None,
            checks: Default::default(),
            print: dialogs::PrintForm::default(),
            print_kept: Default::default(),
            scanned: Vec::new(),
            detected: None,
            allow_agent_print: false,
            agent_log: VecDeque::new(),
            last_view: None,
            jobs_seen: Default::default(),
            show_rulers: true,
            text_edit_id: None,
            clipboard: None,
            workbook: None,
            device_status: Default::default(),
            connect_failed: None,
            home: false,
            last_active: None,
            home_page: crate::home::Page::Home,
            left_tab: LeftTab::Insert,
            inspector_label: false,
            template_cache: None,
            template_cache_paper: None,
            layer_query: String::new(),
            record_query: String::new(),
            found_record: None,
            home_query: String::new(),
            fitted: false,
            settings_section: "general".to_owned(),
            settings_jump: None,
            printer: None,
            manual_address: String::new(),
            manual_model: String::new(),
            scan_models: std::collections::BTreeMap::new(),
            gallery: crate::templates::Gallery::default(),
            history: None,
            dialog_next: None,
            template_query: String::new(),
            templates_own: false,
            canvas_size: None,
            quit: None,
            system_quit: false,
            operator: Default::default(),
        }
    }
}

/// Cached 1-bit raster of the active document.
pub struct Raster {
    pub doc: Arc<Document>,
    pub dpi: u32,
    /// Binding values it was rendered with.
    pub values: std::collections::BTreeMap<String, String>,
    /// Rendered at the length fitted to the content (ADR-0050), as it is printed.
    pub fitted: bool,
    pub texture: egui::TextureHandle,
    pub size: [usize; 2],
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Raster")
            .field("dpi", &self.dpi)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Cached anti-aliased gray render of the active document at screen resolution, for the
/// canvas.
pub struct Smooth {
    pub doc: Arc<Document>,
    pub dpi: u32,
    pub values: std::collections::BTreeMap<String, String>,
    pub texture: egui::TextureHandle,
    pub size: [usize; 2],
}

impl std::fmt::Debug for Smooth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smooth")
            .field("dpi", &self.dpi)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// The studio application.
pub struct LabelyApp {
    pub session: Session,
    pub ui: UiState,
    pub i18n: I18n,
    pub opts: StudioOptions,
    pub(crate) raster: Option<Raster>,
    pub(crate) smooth: Option<Smooth>,
    pub(crate) mcp: Option<McpHost>,
    /// Template thumbnails by reference (`None`: could not render).
    pub(crate) thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// Page preview of the PDF import dialog.
    pub(crate) pdf_preview: Option<crate::pdf_import::Preview>,
    /// Frame number of the last thumbnail render and the time that frame spent on them.
    pub(crate) thumb_work: (u64, Duration),
    pending: VecDeque<McpCall>,
    /// Detached agent commands in flight, and the channel that reports their end.
    agent_running: usize,
    agent_done: (Sender<AgentDone>, Receiver<AgentDone>),
    /// Printer I/O running off the UI thread.
    pub devices: crate::devices::DeviceWork,
    /// Exports, PDF reading and image encoding running off the UI thread.
    pub work: crate::work::Work,
    pub agent_folders: AgentFolders,
    /// "Allow agents to print" as the `POST /print` jobs see it (ADR-0051).
    agent_print: Arc<AtomicBool>,
    /// Remembered between runs; saved on change.
    pub prefs: Prefs,
    prefs_path: PathBuf,
    /// Fonts and style are installed (once per context).
    themed: bool,
    /// Window title last sent to the viewport; it is sent again only when it changes.
    sent_title: Option<String>,
    /// Recovery copies of the unsaved documents, and the ones found at start-up.
    pub recovery: Recovery,
    /// Tells the system whether a quit it asked for goes ahead (`true`) or was cancelled
    /// (macOS `replyToApplicationShouldTerminate:`). Called on the UI thread.
    pub system_quit_reply: Option<fn(bool)>,
}

impl std::fmt::Debug for LabelyApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabelyApp").finish_non_exhaustive()
    }
}

/// The language saved in `prefs`; `None` follows the system.
fn saved_lang(prefs: &Prefs) -> Option<Lang> {
    let code = prefs.lang.as_deref()?;
    Lang::ALL.into_iter().find(|l| l.code() == code)
}

impl LabelyApp {
    /// Build the app; `ctx` is needed to start the MCP server (it wakes the UI).
    pub fn new(ctx: Option<&Context>, opts: StudioOptions) -> Self {
        Self::with_session(ctx, Session::new(labely_printers::desktop_services()), opts)
    }

    pub fn with_session(ctx: Option<&Context>, session: Session, opts: StudioOptions) -> Self {
        let prefs_path = opts
            .prefs_file
            .clone()
            .unwrap_or_else(|| labely_mcp::connection::data_dir().join(PREFS_FILE));
        let prefs = Prefs::load(&prefs_path);
        let agent_folders = AgentFolders::new(&opts, &prefs);
        let lang = opts
            .lang
            .or_else(|| saved_lang(&prefs))
            .unwrap_or_else(Lang::detect);
        let mut ui = UiState::default();
        if let Some(rgb) = prefs.label_color {
            ui.label_color = rgb;
        }
        let recovery = Recovery::new(
            opts.recovery_dir
                .clone()
                .unwrap_or_else(|| labely_mcp::connection::data_dir().join(RECOVERY_DIR)),
        );
        let mut app = Self {
            recovery,
            system_quit_reply: None,
            prefs,
            prefs_path,
            session,
            ui,
            i18n: I18n::new(lang),
            raster: None,
            smooth: None,
            mcp: None,
            thumbs: Default::default(),
            pdf_preview: None,
            thumb_work: Default::default(),
            pending: VecDeque::new(),
            agent_running: 0,
            agent_done: channel(),
            devices: Default::default(),
            work: Default::default(),
            agent_folders,
            agent_print: Arc::new(AtomicBool::new(false)),
            opts,
            themed: false,
            sent_title: None,
        };
        let templates = app
            .opts
            .template_dir
            .clone()
            .unwrap_or_else(|| labely_mcp::connection::data_dir().join("templates"));
        app.session.set_template_dir(Some(templates));
        let history = app
            .opts
            .history_dir
            .clone()
            .unwrap_or_else(|| labely_mcp::connection::data_dir().join("history"));
        app.session.set_history_dir(Some(history));
        let papers = app
            .opts
            .paper_file
            .clone()
            .unwrap_or_else(|| labely_mcp::connection::data_dir().join(PAPER_FILE));
        app.session.set_paper_file(Some(papers));
        // Font files from earlier runs; a file that is gone is skipped (and kept, in case
        // its drive is only unplugged).
        for path in app.prefs.fonts.clone() {
            if path.is_file() {
                app.run("font.add", json!({ "path": path }));
            }
        }
        if let Some(path) = app.opts.open.clone() {
            if app.opts.print_mode {
                app.open_for_printing(&path);
            } else {
                app.run_reporting("doc.open", json!({ "path": path }));
            }
        }
        if let Some(path) = app.recovery.take_skipped().first() {
            let text = app.i18n.t_args(
                "status-recovery-skipped",
                &[("path", Arg::Str(&path.display().to_string()))],
            );
            app.set_status(text, true);
        }
        if app.opts.mcp
            && let Some(ctx) = ctx
        {
            app.start_mcp(ctx);
        }
        app
    }

    /// Start the MCP server (no-op when running).
    pub fn start_mcp(&mut self, ctx: &Context) {
        if self.mcp.is_some() {
            return;
        }
        let path = self
            .opts
            .connection_file
            .clone()
            .unwrap_or_else(labely_mcp::connection::default_path);
        // `POST /print` jobs with a template: the agent's folders, and printing only while
        // "Allow agents to print" is ticked (`serve_agents` keeps the flag current).
        self.agent_print
            .store(self.ui.allow_agent_print, Ordering::Relaxed);
        let jobs = crate::mcp_host::PrintJobs {
            seed: self.session.sibling(Policy::restricted(Vec::new())),
            folders: self.agent_folders.clone(),
            allow_print: Arc::clone(&self.agent_print),
        };
        match McpHost::start(ctx.clone(), self.opts.mcp_port, path, jobs) {
            Ok(h) => self.mcp = Some(h),
            Err(e) => {
                let text = self.i18n.t_args("mcp-failed", &[("error", Arg::Str(&e))]);
                self.set_status(text, true);
            }
        }
    }

    /// The MCP endpoint, when the server runs.
    pub fn mcp_url(&self) -> Option<&str> {
        self.mcp.as_ref().map(|h| h.url.as_str())
    }

    /// Run a command as the user. The single mutation path of the studio.
    pub fn run(&mut self, id: &str, params: Value) -> Envelope {
        let library = crate::templates::writes_library(id, &params);
        let env = self.session.execute(id, params);
        if library {
            crate::templates::library_changed(self);
        }
        if env.ok
            && matches!(id, "doc.open" | "doc.save")
            && let Some(path) = self
                .session
                .doc_path(None)
                .map(std::path::Path::to_path_buf)
            && self.prefs.push_recent(&path)
        {
            self.save_prefs();
        }
        env
    }

    /// Write the preferences; a failure only shows in the status line.
    pub fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save(&self.prefs_path) {
            self.set_status(format!("{}: {e}", self.prefs_path.display()), true);
        }
    }

    /// The language picked in the preferences; `None` follows the system.
    pub fn lang_choice(&self) -> Option<Lang> {
        saved_lang(&self.prefs)
    }

    /// Switch the UI language and save it; `None` follows the system language.
    pub fn set_lang(&mut self, lang: Option<Lang>) {
        self.i18n = I18n::new(lang.unwrap_or_else(Lang::detect));
        self.prefs.lang = lang.map(|l| l.code().to_owned());
        self.save_prefs();
    }

    /// Length unit for inputs, rulers and the status line.
    pub fn units(&self) -> Units {
        self.prefs.units
    }

    /// Open `path` from the recent list; a file that is gone leaves the list.
    pub fn open_recent(&mut self, path: &std::path::Path) {
        if !path.exists() {
            self.prefs.remove_recent(path);
            self.save_prefs();
            let text = self.i18n.t_args(
                "status-recent-missing",
                &[("path", Arg::Str(&path.display().to_string()))],
            );
            self.set_status(text, true);
            return;
        }
        if self.run_reporting("doc.open", json!({ "path": path })).ok {
            self.ui.fit_pending = true;
        }
    }

    /// Open `path` for printing (ADR-0058): the operator screen, with the fields of the
    /// variables asked at print time, the preview, the count and Print. True when it opened.
    pub fn open_for_printing(&mut self, path: &std::path::Path) -> bool {
        if !self.run_reporting("doc.open", json!({ "path": path })).ok {
            return false;
        }
        if let Some(id) = self.session.active_doc_id().map(str::to_owned) {
            self.ui.operator.insert(id);
        }
        self.ui.home = false;
        self.ui.fit_pending = true;
        self.ui.record = 1;
        crate::dialogs::prepare_print(self);
        self.run_check();
        true
    }

    /// Run `doc.check` on the active document and keep its result for [`Self::check_result`].
    pub fn run_check(&mut self) {
        let env = self.run_reporting("doc.check", json!({}));
        let session = &self.session;
        self.ui
            .checks
            .retain(|id, _| session.doc(Some(id)).is_some());
        if let (Some(id), Some(doc), Some(result)) =
            (session.active_doc_id(), session.doc_arc(None), env.result)
        {
            self.ui.checks.insert(id.to_owned(), (doc, result));
        }
    }

    /// The `doc.check` result of the active document; `None` when it was not checked or was
    /// edited since.
    pub fn check_result(&self) -> Option<&Value> {
        let (doc, result) = self.ui.checks.get(self.session.active_doc_id()?)?;
        Arc::ptr_eq(doc, &self.session.doc_arc(None)?).then_some(result)
    }

    /// The operator screen is in front: the active document was opened for printing.
    pub fn operating(&self) -> bool {
        self.editing() && self.locked()
    }

    /// The active document was opened for printing, also while the home tab covers it: only
    /// "Edit template…" lets the user change it (ADR-0058).
    pub fn locked(&self) -> bool {
        self.session
            .active_doc_id()
            .is_some_and(|id| self.ui.operator.contains(id))
    }

    /// The full editor is in front, so commands may act on the active document: it is not
    /// behind the home tab and was not opened for printing.
    pub fn can_edit_active(&self) -> bool {
        self.editing() && !self.locked()
    }

    /// Leave the operator screen for the full editor; the typed values are dropped.
    pub fn edit_template(&mut self) {
        if let Some(id) = self.session.active_doc_id() {
            self.ui.operator.remove(id);
        }
        dialogs::bind_print_form(self);
        self.ui.print.variables.clear();
        self.ui.fit_pending = true;
    }

    /// Close `doc_id`, asking first when it has unsaved changes.
    pub fn request_close(&mut self, doc_id: &str) {
        if self.needs_save(doc_id) {
            self.ui.dialog = Some(Dialog::ConfirmClose(doc_id.to_owned()));
        } else {
            self.close_doc(doc_id);
        }
    }

    /// `doc_id` has unsaved changes worth asking about. A new document nobody has worked on
    /// has none: no file, no content, nothing to undo, and not brought back after a crash.
    pub fn needs_save(&self, doc_id: &str) -> bool {
        let empty_new = self.session.doc_path(Some(doc_id)).is_none()
            && !self.session.can_undo(Some(doc_id))
            && !self.recovery.is_restored(doc_id)
            && self.session.doc(Some(doc_id)).is_some_and(|d| {
                d.elements().next().is_none()
                    && d.data.is_none()
                    && d.serials.is_empty()
                    && d.variables.is_empty()
            });
        self.session.is_dirty(Some(doc_id)) && !empty_new
    }

    /// Close the window, asking first about unsaved documents and unfinished print jobs.
    pub fn request_quit(&mut self) {
        if self.ui.quit.is_none() {
            self.ui.quit = Some(Quit::default());
            self.ui.dialog = None;
            self.ui.dialog_next = None;
            self.pdf_preview = None;
        }
    }

    /// Quit because the system asked for it ([`ask_system_quit`]): the same questions as
    /// [`Self::request_quit`], and [`Self::system_quit_reply`] hears how they ended.
    pub fn request_system_quit(&mut self) {
        self.ui.system_quit = true;
        self.request_quit();
    }

    /// Handle a close request and move a pending quit on: one dialog per unsaved document,
    /// then one for unfinished print jobs, then the window closes. An export in flight is
    /// never cut off: the window closes when it is written, or stays open when it fails.
    fn quit_step(&mut self, ctx: &Context) {
        // The Dock's Quit, a logout or a shutdown on macOS arrives here.
        if SYSTEM_QUIT_ASKED.swap(false, Ordering::Relaxed) {
            self.request_system_quit();
        }
        self.quit_questions(ctx);
        self.answer_system_quit();
    }

    /// Tell the system how the quit it asked for ended, once: it goes ahead when every
    /// question is answered, and is cancelled when the user picked "Cancel" or a save did
    /// not happen.
    fn answer_system_quit(&mut self) {
        if !self.ui.system_quit {
            return;
        }
        let goes_ahead = match &self.ui.quit {
            None => false,
            Some(quit) if quit.confirmed => true,
            Some(_) => return,
        };
        self.ui.system_quit = false;
        if let Some(reply) = self.system_quit_reply {
            reply(goes_ahead);
        }
    }

    fn quit_questions(&mut self, ctx: &Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        // The Quit item of the macOS application menu (and its Cmd+Q) arrives here.
        let quit_key = QUIT_ASKED.swap(false, Ordering::Relaxed);
        let confirmed = self.ui.quit.as_ref().is_some_and(|q| q.confirmed);
        if closing && !confirmed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if closing || quit_key {
            self.request_quit();
        }
        // A pasted image about to arrive is a change to ask about.
        if confirmed || self.ui.dialog.is_some() || self.work.running(Kind::PasteImage) {
            return;
        }
        let Some(quit) = self.ui.quit.clone() else {
            return;
        };
        let unsaved = self
            .session
            .doc_ids()
            .find(|id| !quit.discard.iter().any(|d| d == id) && self.needs_save(id))
            .map(str::to_owned);
        if let Some(id) = unsaved {
            // Bring it to the front, so the user sees what the question is about.
            self.activate(&id);
            self.ui.home = false;
            self.ui.dialog = Some(Dialog::ConfirmClose(id));
        } else if self.session.jobs().is_busy() && !quit.stop_jobs {
            self.ui.dialog = Some(Dialog::ConfirmQuit);
        } else if self.work.running(Kind::Export) {
            self.ui.dialog = Some(Dialog::QuitExport);
        } else {
            if let Some(q) = &mut self.ui.quit {
                q.confirmed = true;
            }
            QUIT_CONFIRMED.store(true, Ordering::Relaxed);
            // A clean quit: what was not saved, the user chose not to keep.
            self.recovery.finish();
            // Now, not in `Drop`: a quit from the system on macOS ends the process without it,
            // and the connection file would stay. Agent calls still waiting get an error.
            self.pending.clear();
            self.mcp = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Keep the recovery copies in step with the unsaved documents at time `now`
    /// (ADR-0046). Returns how long until changed documents are due to be written; `None`
    /// when nothing waits, so an idle window asks for no frame.
    pub fn autosave(&mut self, now: Instant) -> Option<Duration> {
        let unsaved: Vec<crate::recovery::Unsaved> = self
            .session
            .doc_ids()
            .filter(|id| self.needs_save(id))
            .filter_map(|id| {
                let doc = self.session.doc_arc(Some(id))?;
                let path = self.session.doc_path(Some(id)).map(PathBuf::from);
                Some((id.to_owned(), doc, path))
            })
            .collect();
        self.recovery.tick(&unsaved, now)
    }

    /// Bring back the documents a crashed studio left, as unsaved documents.
    pub fn restore_recovered(&mut self) {
        if !self.recovery.restore(&mut self.session).is_empty() {
            self.ui.home = false;
            self.ui.fit_pending = true;
        }
    }

    pub fn close_doc(&mut self, doc_id: &str) {
        if self
            .run_reporting("doc.close", json!({ "doc_id": doc_id }))
            .ok
        {
            self.ui.operator.remove(doc_id);
            self.ui.fit_pending = true;
        }
    }

    /// Switch the active document.
    pub fn activate(&mut self, doc_id: &str) {
        if self.session.active_doc_id() != Some(doc_id)
            && self
                .run_reporting("doc.activate", json!({ "doc_id": doc_id }))
                .ok
        {
            self.ui.fit_pending = true;
            self.ui.record = 1;
        }
    }

    /// Run and put failures in the status line.
    pub fn run_reporting(&mut self, id: &str, params: Value) -> Envelope {
        let env = self.run(id, params);
        if let Some(e) = &env.error {
            let text = format!("{}: {}", self.i18n.error_title(e.code.as_str()), e.message);
            self.set_status(text, true);
        }
        env
    }

    /// What an agent may do: the allowed folders, printing only when allowed.
    fn agent_policy(&self) -> Policy {
        let mut agent = self.agent_folders.policy();
        agent.allow_print = self.ui.allow_agent_print;
        agent
    }

    fn log_agent(&mut self, id: &str, ok: bool) {
        let mark = if ok { "✔" } else { "✖" };
        self.ui.agent_log.push_back(format!("{mark} {id}"));
        while self.ui.agent_log.len() > 50 {
            self.ui.agent_log.pop_front();
        }
    }

    /// Run a command for an agent on this thread, under [`Self::agent_policy`].
    pub fn run_as_agent(&mut self, id: &str, params: Value) -> Envelope {
        let library = crate::templates::writes_library(id, &params);
        let agent = self.agent_policy();
        let user = self.session.policy().clone();
        self.session.set_policy(agent);
        let env = self.session.execute(id, params);
        self.session.set_policy(user);
        if library {
            crate::templates::library_changed(self);
        }
        self.log_agent(id, env.ok);
        if id.starts_with("doc.") && env.ok {
            self.ui.fit_pending = true;
        }
        env
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.ui.status = Some(Status {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    pub fn selection(&self) -> Vec<ElementId> {
        self.session.selection(None)
    }

    /// Select `ids`, widened to whole groups.
    pub fn select(&mut self, ids: &[ElementId]) {
        let Some(doc) = self.session.doc(None) else {
            return;
        };
        let ids = labely_core::commands::arrange::expand_groups(doc, ids);
        self.run("selection.set", json!({ "ids": ids }));
    }

    /// Next coalescing key for a gesture or a property edit session.
    pub fn next_key(&mut self, what: &str) -> String {
        self.ui.gesture_seq += 1;
        format!("{what}-{}", self.ui.gesture_seq)
    }

    /// Coalescing key for an edit that repeats while the user keeps at it: typing or dragging
    /// in a field, nudging. It is the same within one edit session and new after the
    /// selection or the active document changed, the keyboard focus moved or the pointer was
    /// pressed, so one undo step never spans two user actions.
    pub fn edit_key(&mut self, what: &str) -> String {
        let at = (
            self.session.active_doc_id().map(str::to_owned),
            self.selection(),
        );
        if at != self.ui.edit_at {
            self.ui.edit_at = at;
            self.ui.edit_seq += 1;
        }
        format!("{what}-e{}", self.ui.edit_seq)
    }

    /// End the edit session when the keyboard focus moved or the pointer was pressed.
    fn watch_edit_session(&mut self, ctx: &Context) {
        let focus = ctx.memory(|m| m.focused());
        let (pressed, down) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_down()));
        // A drag that takes the focus on its way is still the session its press began.
        if pressed || (focus != self.ui.edit_focus && !down) {
            self.ui.edit_seq += 1;
        }
        self.ui.edit_focus = focus;
    }

    /// Run one command once per entry of `params` as atomic batches, so an action on a
    /// multi-selection is one undo step. Returns the created elements.
    pub fn run_each(&mut self, id: &str, params: Vec<Value>) -> Vec<ElementId> {
        let mut created = Vec::new();
        for chunk in params.chunks(labely_core::commands::meta::MAX_BATCH_STEPS) {
            let steps: Vec<Value> = chunk
                .iter()
                .map(|p| json!({"id": id, "params": p}))
                .collect();
            let env = self.run_reporting(
                "command.batch",
                json!({"steps": steps, "label": id, "terse": true}),
            );
            created.extend(env.created);
        }
        created
    }

    /// Answer agent calls, unless a gesture or dialog is in progress (then they wait). A
    /// command that waits for a printer or the print queue only starts here and runs off the
    /// UI thread, as `labely_core::execute_shared` does it headless.
    fn serve_agents(&mut self, ctx: &Context) {
        self.agent_print
            .store(self.ui.allow_agent_print, Ordering::Relaxed);
        while let Ok(done) = self.agent_done.1.try_recv() {
            self.agent_running = self.agent_running.saturating_sub(1);
            self.log_agent(&done.id, done.ok);
        }
        if self.agent_running > 0 {
            // The user watches what it does, such as a job that joins the print queue.
            ctx.request_repaint_after(AGENT_POLL);
        }
        let Some(host) = &self.mcp else { return };
        while let Ok(call) = host.inbox.try_recv() {
            self.pending.push_back(call);
        }
        if self.pending.is_empty() {
            return;
        }
        if self.ui.gesture.is_some() || self.ui.dialog.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        while let Some(call) = self.pending.pop_front() {
            if call.expired() {
                continue;
            }
            let detached = self
                .session
                .registry()
                .get(&call.id)
                .is_some_and(|e| e.meta.detached);
            if detached {
                let mut session = self.session.detached();
                session.set_policy(self.agent_policy());
                self.agent_running += 1;
                call.run_detached(session, self.agent_done.0.clone(), ctx);
                ctx.request_repaint_after(AGENT_POLL);
            } else {
                let env = self.run_as_agent(&call.id, call.params.clone());
                call.reply(env);
            }
        }
    }

    /// The editor is in front: a document is open and the home tab is not selected.
    pub fn editing(&self) -> bool {
        self.session.active_doc_id().is_some() && !self.ui.home
    }

    /// One frame of the window: its title, then [`Self::show`]. The title is sent only when
    /// it changed, because a viewport command asks for a repaint and sending it every frame
    /// would keep the idle window repainting.
    pub fn frame(&mut self, ui: &mut Ui) {
        let title = self.title();
        if self.sent_title.as_deref() != Some(title.as_str()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.sent_title = Some(title);
        }
        self.show(ui);
    }

    /// Lay out the whole window.
    pub fn show(&mut self, ui: &mut Ui) {
        use crate::{home, shell, theme};
        let ctx = ui.ctx().clone();
        if !self.themed {
            // Fonts take effect next frame; the bold family must exist before it is used.
            theme::apply(&ctx);
            theme::set_pref(&ctx, self.prefs.theme);
            self.themed = true;
            ctx.request_repaint();
            return;
        }
        theme::sync(&ctx);
        let active = self.session.active_doc_id().map(str::to_owned);
        if active != self.ui.last_active {
            self.ui.home = false;
            if active.is_none() {
                // No view shows a label: let go of its renders, and of the document in them.
                self.raster = None;
                self.smooth = None;
            }
            self.ui
                .checks
                .retain(|id, _| self.session.doc(Some(id)).is_some());
            self.ui.last_active = active;
            self.ui.inspector_label = false;
        }
        if self.ui.show_data && self.ui.left_tab != LeftTab::Data {
            self.ui.left_tab = LeftTab::Data;
            self.ui.show_layers = true;
        }
        self.watch_edit_session(&ctx);
        self.serve_agents(&ctx);
        crate::jobs::watch(self, &ctx);
        crate::devices::poll(self, &ctx);
        crate::work::poll(self, &ctx);
        self.quit_step(&ctx);
        crate::share::poll(self);
        menu::shortcuts(self, &ctx);
        crate::drop::handle(self, &ctx);
        let line = |side: bool| {
            egui::Frame::new()
                .fill(theme::pal().surface)
                .stroke(if side {
                    egui::Stroke::new(1.0, theme::pal().border)
                } else {
                    egui::Stroke::NONE
                })
        };
        egui::Panel::top("menu")
            .frame(shell::bar_frame(theme::pal().chrome, 8, 2))
            .show(ui, |ui| menu::menu_bar(self, ui));
        egui::Panel::top("tabs")
            .frame(shell::bar_frame(theme::pal().chrome, 10, 6))
            .show(ui, |ui| shell::title_bar(self, ui));
        egui::Panel::bottom("status")
            .frame(shell::bar_frame(theme::pal().chrome, 14, 4))
            .show(ui, |ui| shell::status_bar(self, ui));
        if self.operating() {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::pal().bg))
                .show(ui, |ui| dialogs::operator(self, ui));
        } else if self.editing() {
            egui::Panel::top("toolbar")
                .frame(shell::bar_frame(theme::pal().surface, 12, 6))
                .show(ui, |ui| shell::toolbar(self, ui));
            egui::Panel::left("rail")
                .exact_size(72.0)
                .resizable(false)
                .frame(line(true).inner_margin(egui::Margin::symmetric(6, 10)))
                .show(ui, |ui| shell::rail(self, ui));
            if self.ui.show_layers {
                egui::Panel::left("layers")
                    .resizable(true)
                    .default_size(268.0)
                    .min_size(220.0)
                    .frame(shell::pane_frame())
                    .show(ui, |ui| shell::side_pane(self, ui));
            }
            if self.ui.show_props {
                // Fixed width: wide field contents must not push the canvas aside.
                egui::Panel::right("props")
                    .resizable(false)
                    .exact_size(296.0)
                    .frame(shell::pane_frame().inner_margin(egui::Margin::same(14)))
                    .show(ui, |ui| shell::inspector(self, ui));
            }
            if self.ui.show_check || self.ui.show_printers {
                egui::Panel::bottom("tools")
                    .resizable(true)
                    .default_size(160.0)
                    .frame(shell::pane_frame())
                    .show(ui, |ui| panels::tools(self, ui));
            }
            let has_data = self.session.doc(None).is_some_and(|d| d.data.is_some());
            if has_data && self.ui.show_layers && self.ui.left_tab == LeftTab::Data {
                egui::Panel::bottom("records")
                    .resizable(true)
                    .default_size(190.0)
                    .min_size(110.0)
                    .frame(shell::pane_frame().inner_margin(egui::Margin::symmetric(14, 10)))
                    .show(ui, |ui| crate::data::records_table(self, ui));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::pal().canvas))
                .show(ui, |ui| canvas::canvas(self, ui));
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::pal().bg))
                .show(ui, |ui| home::home(self, ui));
        }
        if self.ui.show_preview {
            panels::preview_window(self, &ctx);
        }
        // Recovery copies found at start-up are offered as soon as no other dialog is open.
        if self.ui.dialog.is_none() && self.ui.quit.is_none() && !self.recovery.found().is_empty() {
            self.ui.dialog = Some(Dialog::Recover);
        }
        dialogs::show(self, &ctx);
        crate::drop::hint(self, &ctx);
        if let Some(wait) = self.autosave(Instant::now()) {
            ctx.request_repaint_after(wait);
        }
    }

    /// The cached 1-bit raster; present only while a view shows it.
    pub fn raster(&self) -> Option<&Raster> {
        self.raster.as_ref()
    }

    /// Title for the window: document name and dirty mark.
    pub fn title(&self) -> String {
        match self.session.doc(None) {
            Some(d) => {
                let dirty = if self.session.is_dirty(None) {
                    " •"
                } else {
                    ""
                };
                format!("{}{dirty} — Labely", d.name)
            }
            None => "Labely".to_owned(),
        }
    }
}

impl eframe::App for LabelyApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}
