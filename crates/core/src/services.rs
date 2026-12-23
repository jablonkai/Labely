//! Service traits injected into a `Session` (ADR-0003). Core defines them; `labely-render`
//! and `labely-printers` implement them; `labely-testkit` provides fakes.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::document::{Crop, Document, ElementId, MediaType};
use crate::raster::{Bitmap1, Gray4};

/// Render settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenderOptions {
    /// Output resolution in dots per inch.
    pub dpi: u32,
    /// Page index.
    #[serde(default)]
    pub page: usize,
    /// Values substituted for `{{name}}` bindings (variables and data-record fields).
    #[serde(default)]
    pub values: std::collections::BTreeMap<String, String>,
}

impl RenderOptions {
    pub fn at_dpi(dpi: u32) -> Self {
        Self {
            dpi,
            page: 0,
            values: Default::default(),
        }
    }
}

/// Per-element render diagnostics used by `doc.check`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RenderIssue {
    /// Text did not fit its box (after shrinking, if enabled).
    TextOverflow { element_id: ElementId },
    /// Text was shrunk to this size to fit.
    TextShrunk {
        element_id: ElementId,
        font_size_pt: f64,
    },
    /// The longest printed line is wider than the element's `max_length_mm`.
    TextTooLong {
        element_id: ElementId,
        length_mm: f64,
        max_length_mm: f64,
    },
    /// Barcode/2D data could not be encoded for the symbology.
    EncodeFailed {
        element_id: ElementId,
        message: String,
    },
    /// Narrowest bar/module in dots.
    ModuleWidth { element_id: ElementId, dots: f64 },
    /// Referenced asset missing or undecodable.
    BadAsset {
        element_id: ElementId,
        message: String,
    },
    /// Font not available; fallback used.
    FontFallback {
        element_id: ElementId,
        requested: String,
    },
    /// Placement of a drawn code: blank dots between the symbol and the left/right and the
    /// top/bottom sides of its box, before the element is rotated (a 1D code needs no quiet
    /// zone above and below, so its `slack_y_dots` is 0), and the quiet zone the symbology
    /// needs, in modules.
    CodeLayout {
        element_id: ElementId,
        module_dots: u32,
        slack_x_dots: u32,
        slack_y_dots: u32,
        quiet_modules: u32,
    },
    /// The text [`Renderer::decode_codes`] reads from a drawn barcode. It differs from the
    /// element's data where the encoder completes or rewrites it (EAN/UPC check digit,
    /// GS1-128 brackets).
    CodeText { element_id: ElementId, text: String },
    /// A dithered image ended up almost all white or all black.
    LowContrast {
        element_id: ElementId,
        black_percent: f64,
    },
}

/// Output of one render.
#[derive(Debug, Clone)]
pub struct RenderOutput {
    /// 1-bit raster of the whole label at `dpi`, label orientation.
    pub bitmap: Bitmap1,
    /// The dots of `bitmap` that print red (elements whose `color` is red, where nothing
    /// black lies on top). `None` when the page has no red element.
    pub red: Option<Bitmap1>,
    pub issues: Vec<RenderIssue>,
}

/// A barcode found by decoding a raster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DecodedCode {
    pub format: String,
    pub text: String,
}

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("page {0} does not exist")]
    NoSuchPage(usize),
    #[error("label size {width_mm}×{height_mm} mm is not printable")]
    BadSize { width_mm: f64, height_mm: f64 },
    #[error("{0}")]
    Other(String),
}

/// Largest side of a label raster, dots.
pub const MAX_LABEL_SIDE: u32 = 32_768;
/// Most dots of a label raster. The studio's zoomed canvas asks for up to 8192 × 8192; the
/// largest label of a built-in printer model (53 × 1000 mm at 300 dpi) has 7.4 million.
pub const MAX_LABEL_PIXELS: u64 = 8192 * 8192;

/// Whether a label of `width` × `height` dots is within the raster limits.
pub fn label_raster_fits(width: u32, height: u32) -> bool {
    let side = 1..=MAX_LABEL_SIDE;
    side.contains(&width)
        && side.contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_LABEL_PIXELS
}

/// 8-bit gray image (row-major, 0 = black, 255 = white) before 1-bit conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrayImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Largest PDF file the importer reads, bytes.
pub const MAX_PDF_BYTES: usize = 32 * 1024 * 1024;
/// Longest side of a rasterised PDF page, pixels.
pub const MAX_PDF_SIDE_PX: u32 = 8192;
/// Most pixels of a rasterised PDF page (A4 at 300 dpi is 8.7 million).
pub const MAX_PDF_PIXELS: u64 = 16_000_000;
/// Longest page side the importer accepts, mm (200 inches, the PDF implementation limit).
pub const MAX_PDF_PAGE_MM: f64 = 5080.0;

/// What [`Renderer::rasterise_pdf`] draws.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfRequest {
    /// 0-based page index.
    pub page: usize,
    /// Part of the page to draw, as fractions of the page as displayed (after its rotation
    /// and crop box); the whole page if absent.
    pub crop: Option<Crop>,
    /// Size of the output in pixels; `None` reads the page count and size only.
    pub pixels: Option<(u32, u32)>,
}

/// One rasterised PDF page, or just its facts.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfRaster {
    /// Pages in the file.
    pub pages: usize,
    /// Size of the requested page as displayed, mm.
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    /// 8-bit gray PNG of the requested part on white, when pixels were asked for.
    pub png: Option<Vec<u8>>,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum PdfError {
    #[error("this renderer cannot read PDF files")]
    Unsupported,
    #[error("the PDF is password-protected")]
    Encrypted,
    #[error("not a readable PDF: {0}")]
    Invalid(String),
    #[error("page {page} does not exist; the PDF has {pages}")]
    NoSuchPage {
        /// 1-based.
        page: usize,
        pages: usize,
    },
    #[error("{0}")]
    TooLarge(String),
}

/// Rasteriser.
pub trait Renderer: Send + Sync {
    fn render(&self, doc: &Document, opts: &RenderOptions) -> Result<RenderOutput, RenderError>;
    /// The page as 8-bit gray before 1-bit conversion, for on-screen display at any dpi.
    /// `None` when the renderer has no gray stage.
    fn render_preview_gray(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<Option<GrayImage>, RenderError> {
        let _ = (doc, opts);
        Ok(None)
    }
    /// [`Renderer::render`] and [`Renderer::render_preview_gray`] of one page in one pass.
    fn render_with_preview(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<(RenderOutput, Option<GrayImage>), RenderError> {
        Ok((
            self.render(doc, opts)?,
            self.render_preview_gray(doc, opts)?,
        ))
    }
    /// Decode every barcode/2D code visible in `bitmap` (for the readability check).
    fn decode_codes(&self, bitmap: &Bitmap1) -> Vec<DecodedCode>;
    /// Encode a 1-bit bitmap as PNG.
    fn to_png(&self, bitmap: &Bitmap1) -> Result<Vec<u8>, RenderError>;
    /// Installed font family names, sorted; empty when the renderer cannot list them.
    fn fonts(&self) -> Vec<String> {
        Vec::new()
    }
    /// Load a font file's bytes (TTF, OTF or a TTC collection) for the rest of the session.
    /// Returns the family names it added, sorted.
    fn add_font(&self, bytes: Vec<u8>) -> Result<Vec<String>, RenderError> {
        let _ = bytes;
        Err(RenderError::Other(
            "this renderer cannot load font files".to_owned(),
        ))
    }
    /// Names of the built-in icons, with their category.
    fn icons(&self) -> Vec<IconInfo> {
        Vec::new()
    }
    /// Read a PDF and draw one page, or a part of it (ADR-0053). The file is untrusted
    /// input: implementations bound the output size and return an error, never panic.
    fn rasterise_pdf(&self, bytes: &[u8], req: &PdfRequest) -> Result<PdfRaster, PdfError> {
        let _ = (bytes, req);
        Err(PdfError::Unsupported)
    }
    /// Decode every barcode and 2D code in an image file's bytes (PNG, JPEG, BMP, WebP).
    fn decode_image(&self, bytes: &[u8]) -> Result<Vec<DecodedCode>, RenderError> {
        let _ = bytes;
        Err(RenderError::Other(
            "image decoding is not supported".to_owned(),
        ))
    }
}

/// One built-in icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct IconInfo {
    pub name: String,
    pub category: String,
}

/// Printer model facts that commands need (subset of the registry entry).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub dpi: u32,
    pub head_dots: u32,
    pub max_width_mm: f64,
    pub density_min: u8,
    pub density_max: u8,
    pub density_default: u8,
    pub media: Vec<MediaType>,
    /// Prints 16 gray levels (`grayscale` in print.submit).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gray: bool,
    /// Prints red and black: elements whose `color` is red print red.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub red: bool,
    /// The cuts the model's cutter can make (`cut` in print.submit). Empty without a cutter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut: Vec<CutMode>,
}

/// What the cutter does after each label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    /// Leave the label uncut.
    None,
    /// Cut through, leaving a small bridge that tears off by hand.
    Partial,
    /// Cut the label off.
    Full,
    /// Cut the label but not its backing, so the labels stay on one strip.
    Half,
}

impl CutMode {
    /// The name used in commands and the registry.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Partial => "partial",
            Self::Full => "full",
            Self::Half => "half",
        }
    }
}

/// A known printer (discovered, connected or virtual).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DeviceInfo {
    /// Address usable with `device.connect`: `ble:<id>`, `usb:<port>`, `fake:<dir>`.
    pub address: String,
    pub name: String,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelInfo>,
    /// Firmware version reported at connect, such as "3.12".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    /// Hardware version reported at connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<String>,
    /// Device serial number reported at connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
}

/// Label stock reported by the printer (RFID).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PaperInfo {
    pub barcode: String,
    pub serial: String,
    pub total: u32,
    pub used: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaType>,
}

/// Live device status.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DeviceStatus {
    pub battery_percent: Option<u8>,
    pub lid_closed: Option<bool>,
    pub paper_present: Option<bool>,
    pub paper: Option<PaperInfo>,
}

/// Printer settings that can be read and changed. `None` means the printer does not report
/// (or support) that setting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DeviceSettings {
    /// Auto power-off level 1–4 (1 = shortest; NIIMBOT: 15, 30, 45, 60 min).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_off_level: Option<u8>,
    /// Beep on power on and off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_power: Option<bool>,
    /// Beep when a Bluetooth host connects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_bluetooth: Option<bool>,
}

/// Extra planes of the pages of a [`MemoryPages`], for printers that print more than
/// black. A driver that cannot use them prints the pages alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PagePlanes {
    /// Single colour: the pages are everything.
    #[default]
    None,
    /// One red plane per page, of the page's size. The pages hold the black plane. A
    /// printer without red prints the red dots black.
    Red(Vec<Bitmap1>),
    /// One gray map per page, of the page's size. The pages hold the 1-bit version for
    /// printers without gray levels.
    Gray(Vec<Gray4>),
}

/// Which extra plane every page of a job has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaneKind {
    #[default]
    None,
    Red,
    Gray,
}

/// The extra plane of one page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PagePlane {
    #[default]
    None,
    /// The red dots, of the page's size; the bitmap holds the black plane.
    Red(Bitmap1),
    /// The gray map, of the page's size; the bitmap holds the 1-bit version.
    Gray(Gray4),
}

/// One page of a job as a driver gets it: label orientation, at the model dpi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintPage {
    pub bitmap: Bitmap1,
    pub plane: PagePlane,
}

/// The pages of a job, handed out one at a time so a long job is never in memory as a
/// whole (issue #100). A driver asks for page `0..count()` in order, each right before it
/// sends it, and drops it before it asks for the next. A label with several copies of its
/// own is the same page several times in a row.
pub trait PageSource: Send + Sync + std::fmt::Debug {
    /// Pages in the job.
    fn count(&self) -> usize;
    /// The plane every page comes with.
    fn planes(&self) -> PlaneKind;
    /// Page `index`. An error fails the job.
    fn page(&self, index: usize) -> Result<Arc<PrintPage>, DeviceError>;
}

/// Pages that are already rendered.
#[derive(Debug, Clone, Default)]
pub struct MemoryPages {
    pub pages: Vec<Bitmap1>,
    pub planes: PagePlanes,
}

impl MemoryPages {
    pub fn new(pages: Vec<Bitmap1>, planes: PagePlanes) -> Self {
        Self { pages, planes }
    }
}

impl PageSource for MemoryPages {
    fn count(&self) -> usize {
        self.pages.len()
    }

    fn planes(&self) -> PlaneKind {
        match self.planes {
            PagePlanes::None => PlaneKind::None,
            PagePlanes::Red(_) => PlaneKind::Red,
            PagePlanes::Gray(_) => PlaneKind::Gray,
        }
    }

    fn page(&self, index: usize) -> Result<Arc<PrintPage>, DeviceError> {
        let bitmap = self
            .pages
            .get(index)
            .ok_or_else(|| DeviceError::Other(format!("the job has no page {index}")))?;
        let missing = |planes: usize| {
            DeviceError::Other(format!(
                "the job has {planes} extra planes for {} pages",
                self.pages.len()
            ))
        };
        let plane = match &self.planes {
            PagePlanes::None => PagePlane::None,
            PagePlanes::Red(red) if red.len() == self.pages.len() => {
                PagePlane::Red(red.get(index).cloned().ok_or_else(|| missing(red.len()))?)
            }
            PagePlanes::Gray(gray) if gray.len() == self.pages.len() => PagePlane::Gray(
                gray.get(index)
                    .cloned()
                    .ok_or_else(|| missing(gray.len()))?,
            ),
            PagePlanes::Red(red) => return Err(missing(red.len())),
            PagePlanes::Gray(gray) => return Err(missing(gray.len())),
        };
        Ok(Arc::new(PrintPage {
            bitmap: bitmap.clone(),
            plane,
        }))
    }
}

/// A job handed to a device.
#[derive(Debug, Clone)]
pub struct PrintRequest {
    /// The pages, label orientation, at the model dpi, with their red or gray planes.
    pub pages: Arc<dyn PageSource>,
    /// Copies of every page.
    pub copies: u16,
    pub density: u8,
    pub media: MediaType,
    /// The cut after each label. `None` leaves the printer to its default.
    pub cut: Option<CutMode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PrintReport {
    pub pages_printed: u32,
    pub duration_ms: u64,
}

/// Device-layer error, mapped to `device_unavailable` / `device_error` envelopes.
#[derive(Debug, Error, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum DeviceError {
    #[error("no device at {0}")]
    NotFound(String),
    #[error("device unavailable: {0}")]
    Unavailable(String),
    /// Unavailable for a cause that clients tell apart: the error's `reason`.
    #[error("device unavailable: {message}")]
    UnavailableFor {
        reason: UnavailableReason,
        message: String,
    },
    /// The link to a connected printer dropped. The hub forgets the connection, so the next
    /// `connect` opens a new link.
    #[error("device unavailable: printer disconnected")]
    Disconnected,
    #[error("printer error: {message}")]
    Printer { message: String, hint: String },
    #[error("timed out: {0}")]
    Timeout(String),
    /// The job was cancelled through its [`JobControl`].
    #[error("print cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

/// Why a device is unavailable, where the cause is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableReason {
    /// Bluetooth is switched off.
    BluetoothOff,
    /// The app may not use Bluetooth.
    BluetoothPermission,
    /// There is no device at the address.
    NotFound,
}

impl From<UnavailableReason> for crate::command::Reason {
    fn from(r: UnavailableReason) -> Self {
        match r {
            UnavailableReason::BluetoothOff => Self::BluetoothOff,
            UnavailableReason::BluetoothPermission => Self::BluetoothPermission,
            UnavailableReason::NotFound => Self::NotFound,
        }
    }
}

impl DeviceError {
    /// The stable `reason` of the command error this becomes, if it has one.
    pub fn reason(&self) -> Option<crate::command::Reason> {
        match self {
            Self::NotFound(_) => Some(crate::command::Reason::NotFound),
            Self::UnavailableFor { reason, .. } => Some((*reason).into()),
            _ => None,
        }
    }

    /// The error for a driver call that panicked, from the payload `catch_unwind` returned.
    pub fn from_panic(payload: &(dyn std::any::Any + Send)) -> Self {
        let what = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("no message");
        Self::Other(format!("the printer driver panicked: {what}"))
    }
}

/// Called with `(pages_done, pages_total)` when a driver reports new progress.
pub type ProgressHook = Box<dyn Fn(u32, u32) + Send + Sync>;

/// Shared between a running print and whoever queued it: progress out, cancel in.
#[derive(Default)]
pub struct JobControl {
    cancel: AtomicBool,
    done: AtomicU32,
    total: AtomicU32,
    page_started: AtomicBool,
    on_progress: OnceLock<ProgressHook>,
}

impl std::fmt::Debug for JobControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobControl")
            .field("cancel", &self.cancel)
            .field("done", &self.done)
            .field("total", &self.total)
            .field("page_started", &self.page_started)
            .finish_non_exhaustive()
    }
}

impl JobControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// A control that calls `hook` on the driver's thread whenever the progress changes.
    pub fn with_progress_hook(hook: ProgressHook) -> Self {
        let c = Self::default();
        let _ = c.on_progress.set(hook);
        c
    }

    /// Ask the driver to stop at the next page boundary.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Report progress (called by drivers).
    pub fn set_progress(&self, done: u32, total: u32) {
        let old_total = self.total.swap(total, Ordering::SeqCst);
        let old_done = self.done.swap(done, Ordering::SeqCst);
        if (old_done, old_total) != (done, total)
            && let Some(hook) = self.on_progress.get()
        {
            hook(done, total);
        }
    }

    /// Report that a page is about to be sent (called by drivers, before its first byte).
    /// Whatever happens next, a label may come out.
    pub fn start_page(&self) {
        self.page_started.store(true, Ordering::SeqCst);
    }

    /// Whether the driver began to send a page. A failed job that never did printed nothing
    /// and can be sent again.
    pub fn page_started(&self) -> bool {
        self.page_started.load(Ordering::SeqCst)
    }

    /// `(pages_done, pages_total)` reported so far.
    pub fn progress(&self) -> (u32, u32) {
        (
            self.done.load(Ordering::SeqCst),
            self.total.load(Ordering::SeqCst),
        )
    }
}

/// Printer management.
pub trait DeviceHub: Send + Sync {
    /// Known models in the registry.
    fn models(&self) -> Vec<ModelInfo>;
    /// Discover devices for up to `timeout_ms`.
    fn scan(&self, timeout_ms: u64) -> Result<Vec<DeviceInfo>, DeviceError>;
    /// The USB serial ports plugged in now, with their `usb:` addresses. Opens none of them.
    fn usb_ports(&self) -> Vec<DeviceInfo> {
        Vec::new()
    }
    /// Currently connected devices.
    fn connected(&self) -> Vec<DeviceInfo>;
    fn connect(&self, address: &str) -> Result<DeviceInfo, DeviceError>;
    fn disconnect(&self, address: &str) -> Result<(), DeviceError>;
    /// Forget connection `conn_id` at `address` because its link dropped. Unlike
    /// [`Self::disconnect`] it never fails and does not wait for a running print. `conn_id`
    /// is what the hub gave the link when it was opened; a newer connection at `address` is
    /// left alone, and the result is then `false`: the address is still connected. It is also
    /// `false` while `conn_id` is still being opened, and [`Self::connect`] then fails, and
    /// while a newer connection at `address` is being opened.
    fn evict(&self, address: &str, conn_id: u64) -> bool {
        let _ = conn_id;
        !self.connected().iter().any(|d| d.address == address)
    }
    fn status(&self, address: &str) -> Result<DeviceStatus, DeviceError>;
    /// Print and block until done. Drivers report progress to `control` and stop with
    /// [`DeviceError::Cancelled`] at the next page boundary once it is cancelled, without
    /// asking `job.pages` for another page.
    fn print(
        &self,
        address: &str,
        job: PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError>;
    /// Calibrate the label sensor for `media`: the printer feeds until it finds a label edge.
    fn calibrate(&self, address: &str, media: MediaType) -> Result<(), DeviceError> {
        let _ = media;
        Err(DeviceError::Unavailable(format!(
            "{address} does not support calibration"
        )))
    }
    /// Read the printer's settings.
    fn settings(&self, address: &str) -> Result<DeviceSettings, DeviceError> {
        let _ = address;
        Ok(DeviceSettings::default())
    }
    /// Change the settings given in `patch` (fields that are `None` stay), then return them.
    fn set_settings(
        &self,
        address: &str,
        patch: &DeviceSettings,
    ) -> Result<DeviceSettings, DeviceError> {
        let _ = patch;
        Err(DeviceError::Unavailable(format!(
            "{address} has no settings that Labely can change"
        )))
    }
}

/// Services available to commands.
#[derive(Clone)]
pub struct Services {
    pub renderer: Arc<dyn Renderer>,
    pub devices: Arc<dyn DeviceHub>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}
