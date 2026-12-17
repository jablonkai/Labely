//! Helpers shared by the test modules.

use egui::{Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_i18n::Lang;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

pub fn options() -> StudioOptions {
    StudioOptions {
        mcp: false,
        native_dialogs: false,
        lang: Some(Lang::En),
        // Never write the real app-data history from tests.
        history_dir: Some(std::env::temp_dir().join("labely-studio-test-history")),
        paper_file: Some(std::env::temp_dir().join("labely-studio-test-papers.json")),
        prefs_file: Some(fresh_prefs()),
        // Nor its recovery copies; a directory of its own per test.
        recovery_dir: Some(fresh_recovery()),
        // Nor a folder in the real Documents.
        agent_default_folder: Some(std::env::temp_dir().join("labely-studio-test-agents")),
        ..StudioOptions::default()
    }
}

pub fn fresh_recovery() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!(
        "labely-studio-test-recovery-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// A prefs file of its own per test: tests run in parallel.
pub fn fresh_prefs() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!(
        "labely-studio-test-prefs-{}-{n}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&p);
    p
}

pub fn harness(app: LabelyApp) -> Harness<'static, LabelyApp> {
    Harness::builder()
        .with_size(vec2(1280.0, 860.0))
        // Deterministic look: no system theme, so `System` resolves to light.
        .with_theme(egui::Theme::Light)
        .build_ui_state(|ui, app: &mut LabelyApp| app.show(ui), app)
}

/// Scroll a widget into view (the inspector is taller than the window), then click it.
pub fn tap(h: &mut Harness<'static, LabelyApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    h.get_by_label(label).click();
}

/// Handle the click just made, then let the printer I/O it started finish: it runs off the
/// UI thread, and its result is applied here instead of in a later frame.
pub fn settle_devices(h: &mut Harness<'static, LabelyApp>) {
    h.step();
    wait_devices(h.state_mut());
}

pub fn wait_devices(app: &mut LabelyApp) {
    assert!(
        labely_studio::devices::wait(app, std::time::Duration::from_secs(20)),
        "printer I/O did not finish"
    );
}

/// As [`settle_devices`], for exports, PDF pages and pasted images.
pub fn settle_work(h: &mut Harness<'static, LabelyApp>) {
    h.step();
    wait_work(h.state_mut());
    h.step();
}

pub fn wait_work(app: &mut LabelyApp) {
    assert!(
        labely_studio::work::wait(app, std::time::Duration::from_secs(20)),
        "the work did not finish"
    );
}

pub fn element_count(h: &Harness<'_, LabelyApp>) -> usize {
    h.state()
        .session
        .doc(None)
        .map_or(0, |d| d.elements().count())
}

pub fn drag(h: &mut Harness<'_, LabelyApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    h.drag_at(from);
    h.run();
    for i in 1..=4 {
        h.hover_at(from + (to - from) * (i as f32 / 4.0));
        h.run();
    }
    h.drop_at(to);
    h.run();
}

pub fn new_doc(h: &mut Harness<'_, LabelyApp>, name: &str) {
    let env = h.state_mut().run(
        "doc.new",
        json!({"name": name, "width_mm": 40, "height_mm": 20}),
    );
    assert!(env.ok, "{:?}", env.error);
    h.run();
}

/// Ask the window to close, as the close button does, and run that one frame. Returns
/// whether the app refused with `CancelClose`.
pub fn close_window(h: &mut Harness<'_, LabelyApp>) -> bool {
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    h.step();
    let refused = h
        .output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::CancelClose));
    h.run();
    refused
}

pub fn add_rect(h: &mut Harness<'_, LabelyApp>) {
    let env = h.state_mut().run(
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    assert!(env.ok, "{:?}", env.error);
    h.run();
}

/// Stands in for the native file dialogs: answers "save" requests from a script and notes
/// the file names the studio suggested.
#[derive(Debug, Default)]
pub struct ScriptedPicker {
    answers: std::sync::Mutex<std::collections::VecDeque<Option<std::path::PathBuf>>>,
    asked: std::sync::Mutex<Vec<String>>,
}

impl ScriptedPicker {
    /// The next save dialog returns `path`; `None` is the user cancelling it.
    pub fn answer(&self, path: Option<&std::path::Path>) {
        self.answers
            .lock()
            .unwrap()
            .push_back(path.map(std::path::Path::to_path_buf));
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl labely_studio::files::FilePicker for ScriptedPicker {
    fn open(&self, _exts: &[&str]) -> Option<std::path::PathBuf> {
        None
    }

    fn open_many(&self, _exts: &[&str]) -> Option<Vec<std::path::PathBuf>> {
        None
    }

    fn save(&self, _filter: &str, _exts: &[&str], file_name: &str) -> Option<std::path::PathBuf> {
        self.asked.lock().unwrap().push(file_name.to_owned());
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("a save dialog nobody scripted")
    }

    fn folder(&self) -> Option<std::path::PathBuf> {
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("a folder dialog nobody scripted")
    }
}

/// A hub whose scan and connect block until the test lets them through, like a printer that
/// is slow to answer or out of range.
pub struct GatedHub {
    inner: labely_printers::Hub,
    open: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
    /// Calls that reached the gate.
    pub calls: std::sync::atomic::AtomicUsize,
    found: Vec<labely_core::services::DeviceInfo>,
}

impl GatedHub {
    pub fn new(found: &[&str]) -> std::sync::Arc<Self> {
        let found = found
            .iter()
            .map(|a| labely_core::services::DeviceInfo {
                address: (*a).to_owned(),
                name: "Slow printer".to_owned(),
                connected: false,
                model: None,
                firmware: None,
                hardware: None,
                serial: None,
            })
            .collect();
        std::sync::Arc::new(Self {
            inner: labely_printers::Hub::new(),
            open: std::sync::Mutex::new(false),
            changed: std::sync::Condvar::new(),
            calls: std::sync::atomic::AtomicUsize::new(0),
            found,
        })
    }

    pub fn set_open(&self, open: bool) {
        *self.open.lock().unwrap() = open;
        self.changed.notify_all();
    }

    /// Open the gate after a while whatever happens, so a frozen window fails its test
    /// instead of hanging it.
    pub fn open_later(self: &std::sync::Arc<Self>) {
        let hub = std::sync::Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(20));
            if let Some(hub) = hub.upgrade() {
                hub.set_open(true);
            }
        });
    }

    pub fn is_open(&self) -> bool {
        *self.open.lock().unwrap()
    }

    pub fn called(&self) -> bool {
        self.calls.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    pub fn pass(&self) {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }

    pub fn app(self: &std::sync::Arc<Self>, opts: StudioOptions) -> LabelyApp {
        let services = labely_core::Services {
            renderer: labely_printers::desktop_services().renderer,
            devices: self.clone(),
        };
        LabelyApp::with_session(None, labely_core::Session::new(services), opts)
    }
}

impl labely_core::DeviceHub for GatedHub {
    fn models(&self) -> Vec<labely_core::services::ModelInfo> {
        self.inner.models()
    }
    fn scan(
        &self,
        _timeout_ms: u64,
    ) -> Result<Vec<labely_core::services::DeviceInfo>, labely_core::services::DeviceError> {
        self.pass();
        Ok(self.found.clone())
    }
    fn connected(&self) -> Vec<labely_core::services::DeviceInfo> {
        self.inner.connected()
    }
    fn connect(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceInfo, labely_core::services::DeviceError> {
        self.pass();
        self.inner.connect(address)
    }
    fn disconnect(&self, address: &str) -> Result<(), labely_core::services::DeviceError> {
        self.inner.disconnect(address)
    }
    fn evict(&self, address: &str, conn_id: u64) -> bool {
        self.inner.evict(address, conn_id)
    }
    fn status(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceStatus, labely_core::services::DeviceError> {
        self.inner.status(address)
    }
    fn print(
        &self,
        address: &str,
        job: labely_core::services::PrintRequest,
        control: &labely_core::services::JobControl,
    ) -> Result<labely_core::services::PrintReport, labely_core::services::DeviceError> {
        self.inner.print(address, job, control)
    }
    fn settings(
        &self,
        address: &str,
    ) -> Result<labely_core::services::DeviceSettings, labely_core::services::DeviceError> {
        self.pass();
        self.inner.settings(address)
    }
    fn set_settings(
        &self,
        address: &str,
        patch: &labely_core::services::DeviceSettings,
    ) -> Result<labely_core::services::DeviceSettings, labely_core::services::DeviceError> {
        self.pass();
        self.inner.set_settings(address, patch)
    }
    fn calibrate(
        &self,
        address: &str,
        media: labely_core::document::MediaType,
    ) -> Result<(), labely_core::services::DeviceError> {
        self.pass();
        self.inner.calibrate(address, media)
    }
}

/// The studio's renderer, which holds PNG files and PDF pages back at the hub's gate.
pub struct GatedRenderer {
    inner: std::sync::Arc<dyn labely_core::Renderer>,
    gate: std::sync::Arc<GatedHub>,
}

impl labely_core::Renderer for GatedRenderer {
    fn render(
        &self,
        doc: &labely_core::Document,
        opts: &labely_core::services::RenderOptions,
    ) -> Result<labely_core::services::RenderOutput, labely_core::services::RenderError> {
        self.inner.render(doc, opts)
    }
    fn decode_codes(
        &self,
        bitmap: &labely_core::raster::Bitmap1,
    ) -> Vec<labely_core::services::DecodedCode> {
        self.inner.decode_codes(bitmap)
    }
    fn to_png(
        &self,
        bitmap: &labely_core::raster::Bitmap1,
    ) -> Result<Vec<u8>, labely_core::services::RenderError> {
        self.gate.pass();
        self.inner.to_png(bitmap)
    }
    fn rasterise_pdf(
        &self,
        bytes: &[u8],
        req: &labely_core::services::PdfRequest,
    ) -> Result<labely_core::services::PdfRaster, labely_core::services::PdfError> {
        self.gate.pass();
        self.inner.rasterise_pdf(bytes, req)
    }
}

/// An app whose exports and PDF pages wait for `gate`.
pub fn gated_work_app(gate: &std::sync::Arc<GatedHub>) -> LabelyApp {
    let services = labely_core::Services {
        renderer: std::sync::Arc::new(GatedRenderer {
            inner: labely_printers::desktop_services().renderer,
            gate: gate.clone(),
        }),
        devices: gate.clone(),
    };
    gate.open_later();
    LabelyApp::with_session(None, labely_core::Session::new(services), options())
}

/// Step frames, as the window does, until the printer I/O in flight has come back.
pub fn frames_until_idle(h: &mut Harness<'static, LabelyApp>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while h.state().devices.busy() {
        assert!(
            std::time::Instant::now() < until,
            "printer I/O did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

/// A template with a variable asked at print time, saved to `dir`; returns its path.
pub fn asked_template(dir: &std::path::Path, ask: bool) -> std::path::PathBuf {
    let mut app = LabelyApp::new(None, options());
    app.run(
        "doc.new",
        json!({"name": "Shelf", "width_mm": 30, "height_mm": 20}),
    );
    app.run(
        "element.add_text",
        json!({"x_mm": 2, "y_mm": 2, "width_mm": 26, "height_mm": 10, "text": "{{lot}}"}),
    );
    let mut p = json!({"name": "lot", "value": "", "ask_at_print": ask});
    if ask {
        p["prompt"] = json!("Lot number");
    }
    let env = app.run("variable.set", p);
    assert!(env.ok, "{:?}", env.error);
    let path = dir.join("shelf.labely");
    assert!(app.run("doc.save", json!({ "path": path })).ok);
    path
}

/// A file dropped on the window, as the native integration hands it over.
#[derive(Debug)]
pub struct DroppedPath(std::path::PathBuf);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

pub fn drop_file(h: &mut Harness<'static, LabelyApp>, path: &std::path::Path, at: Option<Pos2>) {
    if let Some(p) = at {
        h.hover_at(p);
        h.run();
    }
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(DroppedPath(path.to_path_buf())));
    h.run();
}

/// A 4 × 2 px PNG.
pub fn tiny_png() -> Vec<u8> {
    let image = egui::ColorImage::new([4, 2], vec![egui::Color32::BLACK; 8]);
    labely_studio::menu::image_png(&image).unwrap()
}
