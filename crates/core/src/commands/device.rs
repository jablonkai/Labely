//! `device.*` and `print.submit`.

use std::collections::BTreeMap;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DEFAULT_DPI;
use crate::command::{Command, CommandError, CommandMeta, Ctx, ErrorCode};
use crate::document::MediaType;
use crate::jobs::{JobSpec, JobState};
use crate::services::{
    CutMode, DeviceError, DeviceInfo, DeviceSettings, DeviceStatus, GrayImage, ModelInfo,
    PagePlane, PageSource, PlaneKind, PrintPage, PrintRequest, RenderOutput,
};

/// Longest allowed scan.
pub const MAX_SCAN_MS: u64 = 60_000;

/// Explicit address, else the single connected device.
pub(crate) fn pick_address(ctx: &Ctx<'_>, address: Option<String>) -> Result<String, CommandError> {
    if let Some(a) = address {
        return Ok(a);
    }
    let connected = ctx.services().devices.connected();
    match connected.as_slice() {
        [one] => Ok(one.address.clone()),
        [] => Err(
            CommandError::new(ErrorCode::DeviceUnavailable, "no printer is connected")
                .with_hint("run device.scan, then device.connect {address}"),
        ),
        many => Err(
            CommandError::bad_params("several printers are connected; pass `address`")
                .with_param("address")
                .with_accepted(many.iter().map(|d| d.address.clone())),
        ),
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScanParams {
    /// How long to scan, milliseconds (default 5000, max 60000).
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DevicesOutput {
    pub devices: Vec<DeviceInfo>,
}

/// `device.scan`
#[derive(Debug)]
pub struct DeviceScan;

impl Command for DeviceScan {
    const ID: &'static str = "device.scan";
    type Params = ScanParams;
    type Output = DevicesOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Scan for printers",
            "Discover printers for timeout_ms milliseconds (default 5000). Returns {devices} \
             with addresses usable in device.connect.",
        )
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: ScanParams) -> Result<DevicesOutput, CommandError> {
        let t = p.timeout_ms.unwrap_or(5000);
        if t > MAX_SCAN_MS {
            return Err(
                CommandError::bad_params(format!("timeout_ms must be ≤ {MAX_SCAN_MS}"))
                    .with_param("timeout_ms"),
            );
        }
        Ok(DevicesOutput {
            devices: ctx.services().devices.scan(t)?,
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddressParams {
    /// Device address, e.g. `ble:…`, `usb:…`; defaults to the single connected printer.
    #[serde(default)]
    pub address: Option<String>,
}

/// `device.list`
#[derive(Debug)]
pub struct DeviceList;

impl Command for DeviceList {
    const ID: &'static str = "device.list";
    type Params = crate::command::NoParams;
    type Output = DevicesOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device("Connected printers", "List currently connected printers.").read_only()
    }

    fn run(ctx: &mut Ctx<'_>, _: crate::command::NoParams) -> Result<DevicesOutput, CommandError> {
        Ok(DevicesOutput {
            devices: ctx.services().devices.connected(),
        })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ModelsOutput {
    pub models: Vec<ModelInfo>,
}

/// `device.models`
#[derive(Debug)]
pub struct DeviceModels;

impl Command for DeviceModels {
    const ID: &'static str = "device.models";
    type Params = crate::command::NoParams;
    type Output = ModelsOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Printer models",
            "List the printer models Labely knows, with resolution, print width, density range \
             and media. The ids go in a label's printer_model and in `?model=<id>` addresses.",
        )
        .read_only()
    }

    fn run(ctx: &mut Ctx<'_>, _: crate::command::NoParams) -> Result<ModelsOutput, CommandError> {
        Ok(ModelsOutput {
            models: ctx.services().devices.models(),
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectParams {
    /// Address from device.scan, e.g. `ble:…` or `usb:…`.
    pub address: String,
}

/// `device.connect`
#[derive(Debug)]
pub struct DeviceConnect;

impl Command for DeviceConnect {
    const ID: &'static str = "device.connect";
    type Params = ConnectParams;
    type Output = DeviceInfo;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Connect printer",
            "Connect to a printer by address (from device.scan). Returns the device with its model.",
        )
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: ConnectParams) -> Result<DeviceInfo, CommandError> {
        if let Some(rest) = p.address.strip_prefix("fake:") {
            // FakePrinter writes PNGs into this directory: it is a file write.
            ctx.check_path("address", crate::address::fake_dir(rest), true)?;
        }
        Ok(ctx.services().devices.connect(&p.address)?)
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DisconnectOutput {
    pub address: String,
}

/// `device.disconnect`
#[derive(Debug)]
pub struct DeviceDisconnect;

impl Command for DeviceDisconnect {
    const ID: &'static str = "device.disconnect";
    type Params = AddressParams;
    type Output = DisconnectOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Disconnect printer",
            "Disconnect a printer (default: the single connected one).",
        )
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: AddressParams) -> Result<DisconnectOutput, CommandError> {
        let address = pick_address(ctx, p.address)?;
        ctx.services().devices.disconnect(&address)?;
        Ok(DisconnectOutput { address })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct StatusOutput {
    pub address: String,
    pub status: DeviceStatus,
}

/// `device.status`
#[derive(Debug)]
pub struct DeviceStatusCmd;

impl Command for DeviceStatusCmd {
    const ID: &'static str = "device.status";
    type Params = AddressParams;
    type Output = StatusOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Printer status",
            "Read battery %, lid, paper presence and RFID paper info (default: the single \
             connected printer).",
        )
        .read_only()
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: AddressParams) -> Result<StatusOutput, CommandError> {
        let address = pick_address(ctx, p.address)?;
        let status = ctx.services().devices.status(&address)?;
        Ok(StatusOutput { address, status })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalibrateParams {
    /// Printer address; defaults to the single connected printer.
    #[serde(default)]
    pub address: Option<String>,
    /// Paper type to calibrate for; defaults to the active document's label media, else gap.
    #[serde(default)]
    pub media: Option<MediaType>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CalibrateOutput {
    pub address: String,
    pub media: MediaType,
}

/// `device.calibrate`
#[derive(Debug)]
pub struct DeviceCalibrate;

impl Command for DeviceCalibrate {
    const ID: &'static str = "device.calibrate";
    type Params = CalibrateParams;
    type Output = CalibrateOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Calibrate paper",
            "Calibrate the printer's label sensor: it feeds labels until it finds a label \
             edge (gap or black mark). Run it after loading a new kind of paper when labels \
             print out of position. media defaults to the active label's. Feeds paper, so \
             it needs print permission like print.submit.",
        )
        .needs_print()
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: CalibrateParams) -> Result<CalibrateOutput, CommandError> {
        let address = pick_address(ctx, p.address)?;
        let media = p
            .media
            .or_else(|| ctx.doc(None).ok().map(|d| d.label.media))
            .unwrap_or_default();
        if media == MediaType::Continuous {
            return Err(CommandError::bad_params(
                "continuous paper has no label edge to calibrate on",
            )
            .with_param("media")
            .with_accepted(["gap", "black_mark", "transparent"].map(String::from)));
        }
        if ctx.session().jobs().is_busy() {
            return Err(CommandError::new(
                ErrorCode::DeviceUnavailable,
                "print jobs are queued or printing",
            )
            .with_hint("wait for the jobs to finish (job.list) or cancel them"));
        }
        ctx.services().devices.calibrate(&address, media)?;
        Ok(CalibrateOutput { address, media })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SettingsOutput {
    pub address: String,
    /// Settings the printer reported; missing ones are unsupported or unknown.
    pub settings: DeviceSettings,
}

/// `device.settings`
#[derive(Debug)]
pub struct DeviceSettingsCmd;

impl Command for DeviceSettingsCmd {
    const ID: &'static str = "device.settings";
    type Params = AddressParams;
    type Output = SettingsOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Printer settings",
            "Read the printer's settings: auto_off_level (1–4; NIIMBOT 15, 30, 45, 60 min), \
             sound_power and sound_bluetooth beeps. Settings the printer does not report are \
             left out.",
        )
        .read_only()
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: AddressParams) -> Result<SettingsOutput, CommandError> {
        let address = pick_address(ctx, p.address)?;
        let settings = ctx.services().devices.settings(&address)?;
        Ok(SettingsOutput { address, settings })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSettingsParams {
    /// Printer address; defaults to the single connected printer.
    #[serde(default)]
    pub address: Option<String>,
    /// Auto power-off level 1–4 (1 = shortest).
    #[serde(default)]
    pub auto_off_level: Option<u8>,
    /// Beep on power on and off.
    #[serde(default)]
    pub sound_power: Option<bool>,
    /// Beep when a Bluetooth host connects.
    #[serde(default)]
    pub sound_bluetooth: Option<bool>,
}

/// `device.set_settings`
#[derive(Debug)]
pub struct DeviceSetSettings;

impl Command for DeviceSetSettings {
    const ID: &'static str = "device.set_settings";
    type Params = SetSettingsParams;
    type Output = SettingsOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Change printer settings",
            "Change printer settings; only the given fields change. auto_off_level 1–4, \
             sound_power and sound_bluetooth on/off. Returns the settings read back.",
        )
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, p: SetSettingsParams) -> Result<SettingsOutput, CommandError> {
        let address = pick_address(ctx, p.address)?;
        if let Some(l) = p.auto_off_level
            && !(1..=4).contains(&l)
        {
            return Err(
                CommandError::bad_params("auto_off_level must be 1–4").with_param("auto_off_level")
            );
        }
        let patch = DeviceSettings {
            auto_off_level: p.auto_off_level,
            sound_power: p.sound_power,
            sound_bluetooth: p.sound_bluetooth,
        };
        if patch == DeviceSettings::default() {
            return Err(CommandError::bad_params("no setting to change")
                .with_hint("pass auto_off_level, sound_power or sound_bluetooth"));
        }
        let settings = ctx.services().devices.set_settings(&address, &patch)?;
        Ok(SettingsOutput { address, settings })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Printer address; defaults to the single connected printer.
    #[serde(default)]
    pub address: Option<String>,
    /// Number of copies, 1–999 (default 1). They are the same label unless a serial
    /// restarts per record (`data.set_serial`), which numbers them.
    #[serde(default)]
    pub copies: Option<u16>,
    /// Print density; defaults to the label's density, else the model default.
    #[serde(default)]
    pub density: Option<u8>,
    /// Data records to print, 1-based: `all` (default), `3`, `1,4,6-9`. Needs a data source.
    #[serde(default)]
    pub records: Option<String>,
    /// Labels to print without a data source, 1–5000 (default 1); serials advance per label.
    #[serde(default)]
    pub count: Option<u32>,
    /// Column holding each record's copy count (0 skips the record); overrides `copies`.
    #[serde(default)]
    pub copies_column: Option<String>,
    /// Move the print right (positive) or left, in mm, −10 to 10 (default 0).
    #[serde(default)]
    pub offset_x_mm: Option<f32>,
    /// Move the print down (positive, later in the feed) or up, in mm, −10 to 10 (default 0).
    #[serde(default)]
    pub offset_y_mm: Option<f32>,
    /// Mirror the print left to right, for transparent or iron-on media (default false).
    #[serde(default)]
    pub mirror: Option<bool>,
    /// Turn the print 180° so labels leave the printer the other way round (default false).
    #[serde(default)]
    pub rotate_180: Option<bool>,
    /// Print photos and shades in 16 gray levels instead of 1-bit dots (default false).
    /// Only for models whose `gray` is true (device.list); others reject it.
    #[serde(default)]
    pub grayscale: Option<bool>,
    /// Cut after each label: `none`, `partial`, `full` or `half` (label cut, backing kept).
    /// Defaults to the printer's own behaviour. Only the modes in the model's `cut`
    /// (device.list) are accepted; `none` is always accepted.
    #[serde(default)]
    pub cut: Option<CutMode>,
    /// Wait until the job has printed (default true). With false the job is queued and the
    /// command returns at once; follow it with job.get or job.wait.
    #[serde(default)]
    pub wait: Option<bool>,
    /// Variable values for this job only, by name. They replace the document's values in
    /// the bindings and leave the document as it is; meant for the variables marked
    /// `ask_at_print` (see `variable.set`).
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

/// Largest print offset either way, in mm.
pub const MAX_OFFSET_MM: f32 = 10.0;

/// Job-wide changes to every rendered page: offset, mirror and 180° turn.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PageTransform {
    dx: i64,
    dy: i64,
    mirror: bool,
    rotate_180: bool,
}

impl PageTransform {
    fn from_params(p: &PrintParams, dpi: u32) -> Result<Self, CommandError> {
        let dots = |mm: Option<f32>, name: &'static str| -> Result<i64, CommandError> {
            let mm = mm.unwrap_or(0.0);
            if !mm.is_finite() || mm.abs() > MAX_OFFSET_MM {
                return Err(CommandError::bad_params(format!(
                    "{name} must be between −{MAX_OFFSET_MM} and {MAX_OFFSET_MM} mm"
                ))
                .with_param(name));
            }
            Ok((f64::from(mm) * f64::from(dpi) / 25.4).round() as i64)
        };
        Ok(Self {
            dx: dots(p.offset_x_mm, "offset_x_mm")?,
            dy: dots(p.offset_y_mm, "offset_y_mm")?,
            mirror: p.mirror.unwrap_or(false),
            rotate_180: p.rotate_180.unwrap_or(false),
        })
    }

    /// Offset first (in label coordinates), then mirror, then the 180° turn.
    fn apply(&self, mut b: crate::raster::Bitmap1) -> crate::raster::Bitmap1 {
        if self.dx != 0 || self.dy != 0 {
            b = b.shifted(self.dx, self.dy);
        }
        if self.mirror {
            b = b.mirror_h();
        }
        if self.rotate_180 {
            b = b.rotate_180();
        }
        b
    }

    /// As [`Self::apply`], for a gray map.
    fn apply_gray(&self, mut g: crate::raster::Gray4) -> crate::raster::Gray4 {
        if self.dx != 0 || self.dy != 0 {
            g = g.shifted(self.dx, self.dy);
        }
        if self.mirror {
            g = g.mirror_h();
        }
        if self.rotate_180 {
            g = g.rotate_180();
        }
        g
    }
}

/// `page` with the dots of `red` cleared: the black plane of a two-colour page.
fn without(
    mut page: crate::raster::Bitmap1,
    red: &crate::raster::Bitmap1,
) -> crate::raster::Bitmap1 {
    for y in 0..page.height().min(red.height()) {
        for x in 0..page.width().min(red.width()) {
            if red.get(x, y) {
                page.set(x, y, false);
            }
        }
    }
    page
}

/// The gray map of a rendered page: the renderer's gray stage, else the 1-bit page.
fn gray_of(out: &RenderOutput, preview: Option<GrayImage>) -> crate::raster::Gray4 {
    use crate::raster::Gray4;
    match preview {
        Some(g) if g.width == out.bitmap.width() && g.height == out.bitmap.height() => {
            Gray4::from_gray8(g.width, g.height, &g.data)
        }
        _ => {
            let b = &out.bitmap;
            let mut g = Gray4::new(b.width(), b.height());
            for y in 0..b.height() {
                for x in 0..b.width() {
                    if b.get(x, y) {
                        g.set(x, y, Gray4::BLACK);
                    }
                }
            }
            g
        }
    }
}

/// The pages of a print job, rendered when the driver asks for them (issue #100).
///
/// It holds the document as it was when the job was submitted and at most one rendered
/// page: the one the driver is sending. A label with several copies of its own is rendered
/// once and handed out again for every copy.
struct JobPages {
    doc: Arc<crate::document::Document>,
    renderer: Arc<dyn crate::services::Renderer>,
    dpi: u32,
    grayscale: bool,
    /// Some page has a red element, so every page comes with a red plane.
    red: bool,
    transform: PageTransform,
    /// The clock of the date bindings, taken when the job was submitted.
    now: chrono::NaiveDateTime,
    /// Per label: data row, job position, copy of its record, times each of its pages is
    /// handed out, and the index of its first page in the job.
    labels: Vec<(Option<usize>, u64, u64, usize, usize)>,
    count: usize,
    /// The page rendered last, by its distinct index.
    last: std::sync::Mutex<Option<(usize, Arc<PrintPage>)>>,
}

impl std::fmt::Debug for JobPages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobPages")
            .field("doc", &self.doc.name)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl JobPages {
    fn new(
        doc: Arc<crate::document::Document>,
        renderer: Arc<dyn crate::services::Renderer>,
        dpi: u32,
        grayscale: bool,
        transform: PageTransform,
        plan: &[JobLabel],
        uniform: bool,
    ) -> Self {
        let per_label = doc.pages.len();
        let mut count = 0;
        let labels = plan
            .iter()
            .map(|l| {
                let repeats = if uniform { 1 } else { usize::from(l.copies) };
                let first = count;
                count += per_label * repeats;
                (l.row, l.n, l.copy, repeats, first)
            })
            .collect();
        // As the renderer decides it: a page has a red plane when it has a visible red
        // element.
        let red = !grayscale
            && doc.pages.iter().any(|p| {
                p.elements
                    .iter()
                    .any(|e| !e.hidden && e.color == crate::document::InkColor::Red)
            });
        Self {
            now: crate::datetime::clock(&doc),
            doc,
            renderer,
            dpi,
            grayscale,
            red,
            transform,
            labels,
            count,
            last: std::sync::Mutex::new(None),
        }
    }

    /// Render the first page and keep it for the driver. The error is the message of a
    /// document that cannot be rendered.
    fn prime(&self) -> Result<(), String> {
        self.get(0).map(drop)
    }

    /// Page `index` of the job: (label, page of the document).
    fn locate(&self, index: usize) -> Option<(usize, usize)> {
        if index >= self.count {
            return None;
        }
        let label = self
            .labels
            .partition_point(|l| l.4 <= index)
            .checked_sub(1)?;
        let (_, _, _, repeats, first) = *self.labels.get(label)?;
        Some((label, (index - first) / repeats.max(1)))
    }

    fn get(&self, index: usize) -> Result<Arc<PrintPage>, String> {
        let (label, page) = self
            .locate(index)
            .ok_or_else(|| format!("the job has no page {index}"))?;
        let key = label * self.doc.pages.len() + page;
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((k, p)) = last.as_ref()
            && *k == key
        {
            return Ok(p.clone());
        }
        // Drop the page before this one first: two are never held at once.
        *last = None;
        let rendered = Arc::new(self.render(label, page)?);
        *last = Some((key, rendered.clone()));
        Ok(rendered)
    }

    fn render(&self, label: usize, page: usize) -> Result<PrintPage, String> {
        let (row, n, copy, ..) = *self
            .labels
            .get(label)
            .ok_or_else(|| format!("the job has no label {label}"))?;
        let doc = &*self.doc;
        let opts = crate::services::RenderOptions {
            dpi: self.dpi,
            page,
            values: super::binding_values_at(doc, row, n, copy, Some(self.now)),
        };
        // A label fitted to its content (ADR-0050) comes at its own length, with room for a
        // print moved down: the driver feeds as many rows as the page has.
        let after = u32::try_from(self.transform.dy).unwrap_or(0);
        let rendered = crate::fit::render_label(&*self.renderer, doc, &opts, self.grayscale, after)
            .map(|r| (r.out, r.gray));
        let (out, preview) = rendered.map_err(|e| {
            let at = match row {
                Some(r) => format!(" of record {}", r + 1),
                None if self.labels.len() > 1 => format!(" of label {}", n + 1),
                None => String::new(),
            };
            format!("cannot render page {page}{at}: {e}")
        })?;
        let t = &self.transform;
        if self.grayscale {
            let gray = t.apply_gray(gray_of(&out, preview));
            return Ok(PrintPage {
                bitmap: t.apply(out.bitmap),
                plane: PagePlane::Gray(gray),
            });
        }
        if !self.red {
            return Ok(PrintPage {
                bitmap: t.apply(out.bitmap),
                plane: PagePlane::None,
            });
        }
        let (black, red) = match out.red {
            Some(red) => (without(out.bitmap, &red), red),
            None => {
                let blank = crate::raster::Bitmap1::new(out.bitmap.width(), out.bitmap.height());
                (out.bitmap, blank)
            }
        };
        Ok(PrintPage {
            bitmap: t.apply(black),
            plane: PagePlane::Red(t.apply(red)),
        })
    }
}

impl PageSource for JobPages {
    fn count(&self) -> usize {
        self.count
    }

    fn planes(&self) -> PlaneKind {
        if self.grayscale {
            PlaneKind::Gray
        } else if self.red {
            PlaneKind::Red
        } else {
            PlaneKind::None
        }
    }

    /// A page that cannot be rendered fails the job; so does a renderer that panics,
    /// without taking the driver and its connection with it.
    fn page(&self, index: usize) -> Result<Arc<PrintPage>, DeviceError> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.get(index)))
            .unwrap_or_else(|payload| {
                let what = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("no message");
                Err(format!(
                    "cannot render page {index} of the job: the renderer panicked: {what}"
                ))
            })
            .map_err(DeviceError::Other)
    }
}

/// Most distinct labels (records × pages, with per-record copies expanded) in one job.
pub const MAX_JOB_LABELS: usize = 5000;

/// What a print form picks to print: the `records`, `count`, `copies` and `copies_column` of
/// `print.submit`, with `None` for a parameter that is left out.
#[derive(Debug, Clone, Copy, Default)]
pub struct JobPick<'a> {
    pub records: Option<&'a str>,
    pub count: Option<u32>,
    pub copies: Option<u16>,
    pub copies_column: Option<&'a str>,
}

/// One distinct label of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct JobLabel {
    /// Data row, `None` without data.
    row: Option<usize>,
    /// Position of the record (or `count` label) in the job, 0-based.
    n: u64,
    /// Copy of the record this label is, 0-based; 0 unless the copies are numbered.
    copy: u64,
    /// Times the label is printed.
    copies: u16,
}

/// The labels of a job as `print.submit` plans them.
struct JobPlan {
    /// The distinct labels.
    labels: Vec<JobLabel>,
    /// The `copies` of the job.
    copies: u16,
    /// Every label has `copies` copies, so the printer repeats the pages itself.
    uniform: bool,
}

/// The `copies` of a job, 1–999 (default 1).
fn job_copies(copies: Option<u16>) -> Result<u16, CommandError> {
    let copies = copies.unwrap_or(1);
    if !(1..=999).contains(&copies) {
        return Err(CommandError::bad_params("copies must be 1–999").with_param("copies"));
    }
    Ok(copies)
}

fn too_many(total: usize) -> CommandError {
    CommandError::bad_params(format!(
        "the job has {total} labels; at most {MAX_JOB_LABELS} are printed at once"
    ))
    .with_param("records")
    .with_hint("print fewer records per job")
}

/// Plan the job `pick` asks for, or say why `print.submit` refuses it.
fn plan_job(
    doc: &crate::document::Document,
    pick: JobPick<'_>,
    copies: u16,
) -> Result<JobPlan, CommandError> {
    let labels = plan_labels(doc, pick, copies)?;
    let uniform = labels.iter().all(|l| l.copies == copies);
    let total: usize = if uniform {
        labels.len() * doc.pages.len()
    } else {
        labels.iter().map(|l| usize::from(l.copies)).sum::<usize>() * doc.pages.len()
    };
    if total > MAX_JOB_LABELS {
        return Err(too_many(total));
    }
    if labels.is_empty() {
        return Err(CommandError::bad_params(
            "every selected record has 0 copies; nothing to print",
        )
        .with_param("copies_column"));
    }
    Ok(JobPlan {
        labels,
        copies,
        uniform,
    })
}

impl JobPlan {
    /// Pages the printer prints: every label, page and copy.
    fn pages_total(&self, doc: &crate::document::Document) -> u64 {
        let per_label = doc.pages.len() as u64;
        if self.uniform {
            self.labels.len() as u64 * per_label * u64::from(self.copies)
        } else {
            self.labels.iter().map(|l| u64::from(l.copies)).sum::<u64>() * per_label
        }
    }
}

/// How many labels `print.submit` prints for `doc` with `pick` (the `pages_total` of the
/// queued job), or the error it refuses the job with. A frontend shows this before printing.
pub fn print_total(
    doc: &crate::document::Document,
    pick: JobPick<'_>,
) -> Result<u64, CommandError> {
    let copies = job_copies(pick.copies)?;
    Ok(plan_job(doc, pick, copies)?.pages_total(doc))
}

/// The distinct labels of a job. A serial with `restart: record` numbers the copies of a
/// record, so then every copy is a label of its own (ADR-0059).
fn plan_labels(
    doc: &crate::document::Document,
    p: JobPick<'_>,
    copies: u16,
) -> Result<Vec<JobLabel>, CommandError> {
    let labels = plan_records(doc, p, copies)?;
    let numbered = doc
        .serials
        .values()
        .any(|s| s.restart == crate::document::SerialRestart::Record);
    if !numbered {
        return Ok(labels);
    }
    let total = labels.iter().map(|l| usize::from(l.copies)).sum::<usize>() * doc.pages.len();
    if total > MAX_JOB_LABELS {
        return Err(too_many(total));
    }
    Ok(labels
        .into_iter()
        .flat_map(|l| {
            (0..u64::from(l.copies)).map(move |copy| JobLabel {
                copy,
                copies: 1,
                ..l
            })
        })
        .collect())
}

/// The records (or `count` labels) of a job, each with its copies.
fn plan_records(
    doc: &crate::document::Document,
    p: JobPick<'_>,
    copies: u16,
) -> Result<Vec<JobLabel>, CommandError> {
    let Some(data) = &doc.data else {
        if p.records.is_some() || p.copies_column.is_some() {
            return Err(CommandError::bad_params(
                "`records` and `copies_column` need a data source",
            )
            .with_hint("attach data with data.attach_csv or data.attach_xlsx"));
        }
        let count = p.count.unwrap_or(1);
        if !(1..=MAX_JOB_LABELS as u32).contains(&count) {
            return Err(
                CommandError::bad_params(format!("count must be 1–{MAX_JOB_LABELS}"))
                    .with_param("count"),
            );
        }
        return Ok((0..u64::from(count))
            .map(|n| JobLabel {
                row: None,
                n,
                copy: 0,
                copies,
            })
            .collect());
    };
    if p.count.is_some() {
        return Err(CommandError::bad_params(
            "`count` is for documents without data; use `records` to pick records",
        )
        .with_param("count"));
    }
    let rows = super::parse_records(p.records.unwrap_or("all"), data.rows.len()).map_err(|e| {
        CommandError::bad_params(e)
            .with_param("records")
            .with_hint("records are 1-based, e.g. `1,3,5-7` or `all`")
    })?;
    if rows.is_empty() {
        return Err(CommandError::bad_params("no records to print").with_param("records"));
    }
    let mut out = Vec::with_capacity(rows.len());
    for (n, row) in rows.into_iter().enumerate() {
        let c = match p.copies_column {
            None => copies,
            Some(col) => {
                let Some(cell) = data.cell(row, col) else {
                    return Err(CommandError::not_found(format!("no column `{col}`"))
                        .with_param("copies_column")
                        .with_accepted(data.columns.clone()));
                };
                let cell = cell.trim();
                match cell.parse::<u16>() {
                    Ok(c) if c <= 999 => c,
                    _ if cell.is_empty() => 0,
                    _ => {
                        return Err(CommandError::bad_params(format!(
                            "record {}: copies `{cell}` in column `{col}` is not 0–999",
                            row + 1
                        ))
                        .with_param("copies_column"));
                    }
                }
            }
        };
        if c > 0 {
            out.push(JobLabel {
                row: Some(row),
                n: n as u64,
                copy: 0,
                copies: c,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintOutput {
    /// Queue id for job.get, job.wait and job.cancel.
    pub job_id: String,
    /// `done` after a waited print; `queued` or `printing` with `wait: false`.
    pub state: JobState,
    pub address: String,
    /// Distinct labels rendered (records or count, times pages).
    pub labels: u32,
    /// Pages printed so far (0 while queued).
    pub pages_printed: u32,
    pub duration_ms: u64,
    pub copies: u16,
    pub density: u8,
    pub dpi: u32,
}

/// `print.submit`
#[derive(Debug)]
pub struct PrintSubmit;

impl Command for PrintSubmit {
    const ID: &'static str = "print.submit";
    type Params = PrintParams;
    type Output = PrintOutput;

    fn meta() -> CommandMeta {
        CommandMeta::device(
            "Print",
            "Render and print at the connected model's dpi: one label per data record \
             (`records` like `1,3,5-7`, default all) or `count` labels without data, with \
             bindings and serials filled in. copies 1–999 (default 1) or per record from \
             `copies_column`; density defaults to the label's, else the model's. Jobs go \
             through the print queue; by default the command waits until the job has \
             printed, `wait: false` returns {job_id} at once. offset_x_mm/offset_y_mm (±10) \
             move the print, mirror flips it for transparent media, rotate_180 turns it \
             for the other output direction. grayscale prints 16 gray levels instead of \
             dithered dots, on models with `gray`. cut picks the cut after each label from \
             the model's `cut` list. Elements whose color is red print red on \
             models with `red` and black on the others. `variables` gives variable \
             values for this job only, without changing the document. A label with \
             fit_length (doc.set_label) is fed at the length fitted to each record. Run \
             doc.check first.",
        )
        .needs_print()
        .detached()
    }

    fn run(ctx: &mut Ctx<'_>, mut p: PrintParams) -> Result<PrintOutput, CommandError> {
        let doc = ctx.doc_arc(p.doc_id.as_deref())?;
        let doc = super::job_doc(ctx, doc, std::mem::take(&mut p.variables))?;
        let address = pick_address(ctx, p.address.clone())?;
        let devices = ctx.services().devices.clone();
        let model = devices
            .connected()
            .into_iter()
            .find(|d| d.address == address)
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::DeviceUnavailable,
                    format!("printer {address} is not connected"),
                )
                .with_param("address")
                .with_hint("run device.connect {address} first")
            })?
            .model;
        let copies = job_copies(p.copies)?;
        let dpi = model.as_ref().map_or(DEFAULT_DPI, |m| m.dpi);
        let density = match (&model, p.density.or(doc.label.density)) {
            (Some(m), Some(d)) if !(m.density_min..=m.density_max).contains(&d) => {
                return Err(CommandError::bad_params(format!(
                    "density {d} is outside the {} range {}–{}",
                    m.name, m.density_min, m.density_max
                ))
                .with_param("density"));
            }
            (_, Some(d)) => d,
            (Some(m), None) => m.density_default,
            (None, None) => 3,
        };
        if let Some(m) = &model
            && doc.label.width_mm > m.max_width_mm + 0.01
        {
            ctx.warn(format!(
                "label width {} mm exceeds the {} print width {} mm; the print will be clipped",
                doc.label.width_mm, m.name, m.max_width_mm
            ));
        }
        let grayscale = p.grayscale.unwrap_or(false);
        if grayscale && !model.as_ref().is_some_and(|m| m.gray) {
            let name = model.as_ref().map_or("this printer", |m| m.name.as_str());
            return Err(
                CommandError::bad_params(format!("{name} does not print gray levels"))
                    .with_param("grayscale")
                    .with_hint("print without grayscale; see `gray` in device.list"),
            );
        }
        if let Some(cut) = p.cut
            && cut != CutMode::None
            && !model.as_ref().is_some_and(|m| m.cut.contains(&cut))
        {
            let name = model.as_ref().map_or("this printer", |m| m.name.as_str());
            return Err(CommandError::bad_params(format!(
                "{name} cannot make a {} cut",
                cut.as_str()
            ))
            .with_param("cut")
            .with_hint("print without cut; see `cut` in device.list"));
        }
        let transform = PageTransform::from_params(&p, dpi)?;
        let pick = JobPick {
            records: p.records.as_deref(),
            count: p.count,
            copies: p.copies,
            copies_column: p.copies_column.as_deref(),
        };
        let JobPlan {
            labels, uniform, ..
        } = plan_job(&doc, pick, copies)?;
        let distinct = (labels.len() * doc.pages.len()) as u32;
        let pages = JobPages::new(
            doc.clone(),
            ctx.services().renderer.clone(),
            dpi,
            grayscale,
            transform,
            &labels,
            uniform,
        );
        // The first page is rendered here, so a document that cannot be rendered at all
        // is refused before it is queued. The worker renders the other pages, each when
        // the driver asks for it.
        pages.prime().map_err(CommandError::bad_params)?;
        let request = PrintRequest {
            copies: if uniform { copies } else { 1 },
            density,
            media: doc.label.media,
            cut: p.cut,
            pages: Arc::new(pages),
        };
        let spec = JobSpec {
            address: address.clone(),
            model: model.as_ref().map(|m| m.id.clone()),
            labels: distinct,
            copies,
            density,
            pages_total: (request.pages.count() * usize::from(request.copies)) as u32,
            doc,
        };
        let queue = ctx.session().jobs().clone();
        if p.wait.unwrap_or(true) && queue.is_paused() {
            return Err(CommandError::bad_params(
                "the print queue is paused; a waited print would never start",
            )
            .with_param("wait")
            .with_hint("run job.resume, or pass wait: false to queue the job"));
        }
        let job = queue.submit(spec, request)?;
        let job = if p.wait.unwrap_or(true) {
            let done = queue.wait(&job.id, None)?;
            if let Some(e) = done.error {
                return Err(e);
            }
            done
        } else {
            job
        };
        Ok(PrintOutput {
            job_id: job.id,
            state: job.state,
            address,
            labels: distinct,
            pages_printed: job.pages_done,
            duration_ms: job.duration_ms.unwrap_or(0),
            copies,
            density,
            dpi,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::document::{DataSource, Document, LabelSpec, SerialKind, SerialRestart, SerialSpec};

    /// The serial values each printed label shows, in print order.
    fn printed(doc: &Document, pick: JobPick<'_>) -> Vec<String> {
        let copies = job_copies(pick.copies).unwrap();
        let plan = plan_job(doc, pick, copies).unwrap();
        let mut out = Vec::new();
        for l in &plan.labels {
            let v = crate::commands::binding_values_at(doc, l.row, l.n, l.copy, None);
            let times = if plan.uniform { plan.copies } else { l.copies };
            for _ in 0..times {
                out.push(format!("{}{}", v["job"], v["rec"]));
            }
        }
        assert_eq!(out.len() as u64, plan.pages_total(doc));
        out
    }

    fn doc() -> Document {
        let mut d = Document::new("t", LabelSpec::default());
        d.serials.insert("job".into(), SerialSpec::default());
        d.serials.insert(
            "rec".into(),
            SerialSpec {
                kind: SerialKind::AlphaUpper,
                restart: SerialRestart::Record,
                ..Default::default()
            },
        );
        d
    }

    #[test]
    fn a_serial_restarts_for_each_record_and_counts_its_copies() {
        let mut d = doc();
        d.data = Some(DataSource {
            origin: None,
            columns: vec!["name".into(), "qty".into()],
            rows: Arc::new(vec![
                vec!["Ada".into(), "3".into()],
                vec!["Bob".into(), "0".into()],
                vec!["Cy".into(), "2".into()],
            ]),
        });
        // copies_column: the job serial advances per record (Bob's position too), the
        // record serial counts the copies of each record.
        let pick = JobPick {
            copies_column: Some("qty"),
            ..Default::default()
        };
        assert_eq!(printed(&d, pick), ["1A", "1B", "1C", "3A", "3B"]);
        // `copies` and a record selection, in the order picked.
        let pick = JobPick {
            records: Some("3,1"),
            copies: Some(2),
            ..Default::default()
        };
        assert_eq!(printed(&d, pick), ["1A", "1B", "2A", "2B"]);
        // Each copy is a label of its own, so the printer is sent one copy of each.
        let plan = plan_job(&d, pick, 2).unwrap();
        assert!(!plan.uniform && plan.labels.iter().all(|l| l.copies == 1));
    }

    #[test]
    fn without_data_each_count_label_is_a_record() {
        let d = doc();
        let pick = JobPick {
            count: Some(2),
            copies: Some(3),
            ..Default::default()
        };
        assert_eq!(printed(&d, pick), ["1A", "1B", "1C", "2A", "2B", "2C"]);
    }

    #[test]
    fn per_job_serials_keep_the_copies_alike() {
        let mut d = doc();
        d.serials.remove("rec");
        d.serials.insert("rec".into(), SerialSpec::default());
        let pick = JobPick {
            count: Some(2),
            copies: Some(2),
            ..Default::default()
        };
        assert_eq!(printed(&d, pick), ["11", "11", "22", "22"]);
        // The printer repeats the copies: one label each.
        let plan = plan_job(&d, pick, 2).unwrap();
        assert!(plan.uniform && plan.labels.len() == 2);
    }

    #[test]
    fn numbered_copies_count_towards_the_job_limit() {
        let d = doc();
        let pick = JobPick {
            count: Some(10),
            copies: Some(999),
            ..Default::default()
        };
        let e = plan_job(&d, pick, 999).err().unwrap();
        assert!(e.message.contains("9990 labels"), "{}", e.message);
    }
}
