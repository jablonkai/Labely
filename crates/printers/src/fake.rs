//! FakePrinter: "prints" each page to a PNG plus a `job.json` describing the job. It only ever
//! creates files and job folders, so a link somebody put in their place is not followed.

use std::fs::{File, FileType};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use labely_core::Bitmap1;
use labely_core::document::MediaType;
use labely_core::services::{
    DeviceError, DeviceSettings, DeviceStatus, JobControl, PrintReport, PrintRequest,
};
use serde::Serialize;

use crate::driver::{Driver, Identity, prepare_for_head};
use crate::registry::Model;

/// Writes `<dir>/job-NNNN/page-NN.png` (head orientation, as a real printer would receive
/// it) and `job.json`.
#[derive(Debug)]
pub struct FakePrinter {
    dir: PathBuf,
    model: Model,
    jobs: u32,
    /// Simulated time per printed page, so queue, progress and cancel can be watched.
    page_delay: Duration,
    settings: DeviceSettings,
    calibrations: u32,
}

#[derive(Serialize)]
struct JobRecord<'a> {
    model: &'a str,
    copies: u16,
    density: u8,
    media: labely_core::document::MediaType,
    pages: Vec<PageRecord>,
}

#[derive(Serialize)]
struct PageRecord {
    file: String,
    width_dots: u32,
    height_dots: u32,
    black_dots: u64,
}

impl FakePrinter {
    pub fn new(dir: impl Into<PathBuf>, model: Model) -> Self {
        Self {
            dir: dir.into(),
            model,
            jobs: 0,
            page_delay: Duration::ZERO,
            settings: DeviceSettings {
                auto_off_level: Some(2),
                sound_power: Some(true),
                sound_bluetooth: Some(true),
            },
            calibrations: 0,
        }
    }

    /// Take `delay` per printed page (address option `delay_ms`).
    pub fn with_page_delay(mut self, delay: Duration) -> Self {
        self.page_delay = delay;
        self
    }

    pub fn model(&self) -> &Model {
        &self.model
    }
}

fn io(e: impl std::fmt::Display) -> DeviceError {
    DeviceError::Other(format!("fake printer: {e}"))
}

/// Create `<dir>/<name(n)>` with `create`, where `n` counts up from `count` + 1 past what
/// earlier runs left there (entries of the kind `ours`). Anything else in its place, such as a
/// link, is an error. `create` must fail with `AlreadyExists` on an existing path.
fn create_next<T>(
    dir: &Path,
    count: &mut u32,
    name: impl Fn(u32) -> String,
    ours: fn(&FileType) -> bool,
    create: impl Fn(&Path) -> std::io::Result<T>,
) -> Result<(PathBuf, T), DeviceError> {
    loop {
        *count += 1;
        let path = dir.join(name(*count));
        match create(&path) {
            Ok(made) => return Ok((path, made)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = std::fs::symlink_metadata(&path).map_err(io)?;
                if !ours(&meta.file_type()) {
                    return Err(io(format!("{} is in the way", path.display())));
                }
            }
            Err(e) => return Err(io(e)),
        }
    }
}

/// Encode a 1-bit bitmap as a grayscale-1 PNG (black = 0) in a new file.
fn write_png(path: &Path, bitmap: &Bitmap1) -> Result<(), DeviceError> {
    let file = File::create_new(path).map_err(io)?;
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(file),
        bitmap.width(),
        bitmap.height(),
    );
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::One);
    let mut w = enc.write_header().map_err(io)?;
    // PNG 1-bit: 1 = white. Bitmap1: 1 = black. Invert.
    let inverted: Vec<u8> = bitmap.data().iter().map(|b| !b).collect();
    w.write_image_data(&inverted).map_err(io)?;
    w.finish().map_err(io)
}

impl Driver for FakePrinter {
    fn connect(&mut self) -> Result<Identity, DeviceError> {
        std::fs::create_dir_all(&self.dir).map_err(io)?;
        Ok(Identity {
            name: format!("FakePrinter ({})", self.model.name),
            model: Some(self.model.clone()),
            protocol: None,
            firmware: None,
            hardware: None,
            serial: None,
        })
    }

    fn status(&mut self) -> Result<DeviceStatus, DeviceError> {
        Ok(DeviceStatus {
            battery_percent: Some(100),
            lid_closed: Some(true),
            paper_present: Some(true),
            paper: None,
        })
    }

    fn print(
        &mut self,
        job: &PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError> {
        let started = Instant::now();
        std::fs::create_dir_all(&self.dir).map_err(io)?;
        let (job_dir, ()) = create_next(
            &self.dir,
            &mut self.jobs,
            |n| format!("job-{n:04}"),
            FileType::is_dir,
            |path| std::fs::create_dir(path),
        )?;
        let copies = u32::from(job.copies.max(1));
        let count = job.pages.count();
        let total = count as u32 * copies;
        control.set_progress(0, total);
        let mut pages = Vec::new();
        for i in 0..count {
            if control.is_cancelled() {
                break;
            }
            let head = prepare_for_head(&job.pages.page(i)?.bitmap, &self.model);
            let file = format!("page-{:02}.png", i + 1);
            control.start_page();
            write_png(&job_dir.join(&file), &head)?;
            pages.push(PageRecord {
                file,
                width_dots: head.width(),
                height_dots: head.height(),
                black_dots: head.count_black(),
            });
            if !self.page_delay.is_zero() {
                std::thread::sleep(self.page_delay * copies);
            }
            control.set_progress((i as u32 + 1) * copies, total);
        }
        let record = JobRecord {
            model: &self.model.id,
            copies: job.copies,
            density: job.density,
            media: job.media,
            pages,
        };
        let json = serde_json::to_vec_pretty(&record).map_err(io)?;
        File::create_new(job_dir.join("job.json"))
            .and_then(|mut f| f.write_all(&json))
            .map_err(io)?;
        if control.is_cancelled() {
            return Err(DeviceError::Cancelled);
        }
        Ok(PrintReport {
            pages_printed: total,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Writes `<dir>/calibrate-NNNN.json` so tests can see the request.
    fn calibrate(&mut self, media: MediaType) -> Result<(), DeviceError> {
        let json = serde_json::to_vec(&serde_json::json!({ "media": media })).map_err(io)?;
        let (_, mut file) = create_next(
            &self.dir,
            &mut self.calibrations,
            |n| format!("calibrate-{n:04}.json"),
            FileType::is_file,
            |path| File::create_new(path),
        )?;
        file.write_all(&json).map_err(io)
    }

    fn settings(&mut self) -> Result<DeviceSettings, DeviceError> {
        Ok(self.settings.clone())
    }

    fn set_settings(&mut self, patch: &DeviceSettings) -> Result<(), DeviceError> {
        if let Some(l) = patch.auto_off_level {
            if !(1..=4).contains(&l) {
                return Err(DeviceError::Other(format!("auto-off level {l} is not 1–4")));
            }
            self.settings.auto_off_level = Some(l);
        }
        if let Some(v) = patch.sound_power {
            self.settings.sound_power = Some(v);
        }
        if let Some(v) = patch.sound_bluetooth {
            self.settings.sound_bluetooth = Some(v);
        }
        Ok(())
    }

    fn close(&mut self) {}
}
