//! PDF import: `pdf.page` and `element.add_pdf_page` (ADR-0053).
//!
//! A PDF page, or a part of it, becomes an image element. The renderer service rasterises
//! it; this module does the geometry (crop, frame, pixels) and the limits.

use base64::Engine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::check_mm;
use super::element::{AddOutput, Frame, add, sha256_hex};
use super::render::pick_dpi;
use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::document::{Asset, Crop, Dither, ElementId, ElementKind, ImageFit, ImageProps};
use crate::services::{
    MAX_PDF_BYTES, MAX_PDF_PIXELS, MAX_PDF_SIDE_PX, PdfError, PdfRaster, PdfRequest,
};

/// Default and largest side of the `pdf.page` preview, pixels.
pub const DEFAULT_PREVIEW_PX: u32 = 1024;
pub const MAX_PREVIEW_PX: u32 = 2048;

const MM_PER_INCH: f64 = 25.4;

/// Read the PDF named by exactly one of `path` and `data_base64`.
fn read_pdf(
    ctx: &Ctx<'_>,
    path: Option<&str>,
    data_base64: Option<&str>,
) -> Result<(Vec<u8>, &'static str), CommandError> {
    let (bytes, param) = match (path, data_base64) {
        (Some(path), None) => {
            let checked = ctx.check_path("path", path, false)?;
            let too_big = std::fs::metadata(&checked).is_ok_and(|m| m.len() > MAX_PDF_BYTES as u64);
            if too_big {
                return Err(too_many_bytes("path"));
            }
            let bytes = std::fs::read(checked).map_err(|e| {
                let err = if e.kind() == std::io::ErrorKind::NotFound {
                    CommandError::not_found(format!("cannot read {path}: {e}"))
                } else {
                    CommandError::bad_params(format!("cannot read {path}: {e}"))
                };
                err.with_param("path")
            })?;
            (bytes, "path")
        }
        (None, Some(b64)) => {
            // Four base64 characters carry three bytes.
            if b64.len() / 4 * 3 > MAX_PDF_BYTES + 3 {
                return Err(too_many_bytes("data_base64"));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| {
                    CommandError::bad_params(format!("`data_base64` is not valid base64: {e}"))
                        .with_param("data_base64")
                })?;
            (bytes, "data_base64")
        }
        _ => {
            return Err(
                CommandError::bad_params("pass exactly one of `path` or `data_base64`")
                    .with_param("path"),
            );
        }
    };
    if bytes.is_empty() {
        return Err(CommandError::bad_params("the PDF is empty").with_param(param));
    }
    if bytes.len() > MAX_PDF_BYTES {
        return Err(too_many_bytes(param));
    }
    Ok((bytes, param))
}

fn too_many_bytes(param: &str) -> CommandError {
    CommandError::bad_params(format!("the PDF is larger than {MAX_PDF_BYTES} bytes"))
        .with_param(param)
}

/// A renderer error as a command error; `param` is where the PDF came from.
fn pdf_error(e: PdfError, param: &str) -> CommandError {
    match e {
        PdfError::Unsupported => CommandError::disabled(e.to_string()),
        PdfError::Encrypted => CommandError::bad_params(e.to_string())
            .with_param(param)
            .with_hint("save a copy without the password (print it to PDF) and import that"),
        PdfError::Invalid(_) => CommandError::bad_params(e.to_string()).with_param(param),
        PdfError::NoSuchPage { pages, .. } => CommandError::bad_params(e.to_string())
            .with_param("page")
            .with_hint(format!("page is 1 … {pages}")),
        PdfError::TooLarge(_) => CommandError::bad_params(e.to_string()).with_param(param),
    }
}

/// 0-based index of the 1-based `page` param.
fn page_index(page: Option<usize>) -> Result<usize, CommandError> {
    match page {
        None => Ok(0),
        Some(0) => Err(CommandError::bad_params("`page` is 1-based")
            .with_param("page")
            .with_hint("the first page is 1")),
        Some(n) => Ok(n - 1),
    }
}

fn check_crop(crop: Option<&Crop>) -> Result<(), CommandError> {
    match crop {
        Some(c) => c
            .validate()
            .map_err(|m| CommandError::bad_params(m).with_param("crop")),
        None => Ok(()),
    }
}

/// Size in mm of the part of the page that `crop` keeps.
fn cropped_mm(info: &PdfRaster, crop: Option<&Crop>) -> (f64, f64) {
    let (fw, fh) = crop.map_or((1.0, 1.0), |c| (c.right - c.left, c.bottom - c.top));
    (info.page_width_mm * fw, info.page_height_mm * fh)
}

/// Round to 0.001 mm: page sizes come from 32-bit point values.
fn round_mm(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}

fn check_pixels(w: f64, h: f64) -> Result<(u32, u32), CommandError> {
    let side = f64::from(MAX_PDF_SIDE_PX);
    if !(w.is_finite() && h.is_finite()) || w > side || h > side || w * h > MAX_PDF_PIXELS as f64 {
        return Err(CommandError::bad_params(format!(
            "the page would be {w:.0}×{h:.0} px; the limit is {MAX_PDF_SIDE_PX} px a side and \
             {MAX_PDF_PIXELS} px in all"
        ))
        .with_hint("use a lower dpi, a smaller frame or a crop"));
    }
    Ok((w.max(1.0) as u32, h.max(1.0) as u32))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PdfPageParams {
    /// PDF file (at most 32 MiB). Pass exactly one of `path` or `data_base64`.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub data_base64: Option<String>,
    /// Page to look at, 1-based (default 1).
    #[serde(default)]
    pub page: Option<usize>,
    /// Part of the page to preview, as fractions 0–1 of the page as displayed (left < right,
    /// top < bottom; the origin is the top-left corner). The whole page when absent.
    #[serde(default)]
    pub crop: Option<Crop>,
    /// Longest side of the preview PNG in pixels (default 1024, at most 2048). 0 returns
    /// the page count and size only.
    #[serde(default)]
    pub max_px: Option<u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PdfPageOutput {
    /// Pages in the file.
    pub pages: usize,
    /// The page described, 1-based.
    pub page: usize,
    /// Size of the page as displayed (after its rotation and crop box), mm.
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    /// Size of the previewed part (the crop, or the page), mm.
    pub width_mm: f64,
    pub height_mm: f64,
    /// 8-bit gray PNG of the previewed part, standard base64; absent with max_px 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub png_base64: Option<String>,
    /// Size of the PNG, pixels; 0 without one.
    pub width_px: u32,
    pub height_px: u32,
}

/// `pdf.page`
#[derive(Debug)]
pub struct PdfPage;

impl Command for PdfPage {
    const ID: &'static str = "pdf.page";
    type Params = PdfPageParams;
    type Output = PdfPageOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "PDF page",
            "Read a PDF (path or data_base64): the page count, the size of one page in mm and \
             a gray PNG preview of it (or of `crop`), at most max_px on its longest side. Use \
             it to pick the page and the crop for element.add_pdf_page. Password-protected \
             files are refused.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: PdfPageParams) -> Result<PdfPageOutput, CommandError> {
        let (bytes, param) = read_pdf(ctx, p.path.as_deref(), p.data_base64.as_deref())?;
        let page = page_index(p.page)?;
        check_crop(p.crop.as_ref())?;
        let max_px = p.max_px.unwrap_or(DEFAULT_PREVIEW_PX);
        if max_px > MAX_PREVIEW_PX {
            return Err(CommandError::bad_params(format!(
                "`max_px` must be 0 … {MAX_PREVIEW_PX}, got {max_px}"
            ))
            .with_param("max_px"));
        }
        let renderer = ctx.services().renderer.clone();
        let mut req = PdfRequest {
            page,
            crop: None,
            pixels: None,
        };
        let info = renderer
            .rasterise_pdf(&bytes, &req)
            .map_err(|e| pdf_error(e, param))?;
        let (wmm, hmm) = cropped_mm(&info, p.crop.as_ref());
        let mut out = PdfPageOutput {
            pages: info.pages,
            page: page + 1,
            page_width_mm: round_mm(info.page_width_mm),
            page_height_mm: round_mm(info.page_height_mm),
            width_mm: round_mm(wmm),
            height_mm: round_mm(hmm),
            png_base64: None,
            width_px: 0,
            height_px: 0,
        };
        if max_px == 0 {
            return Ok(out);
        }
        let scale = f64::from(max_px) / wmm.max(hmm);
        let (w, h) = check_pixels((wmm * scale).round(), (hmm * scale).round())?;
        req.crop = p.crop;
        req.pixels = Some((w, h));
        let raster = renderer
            .rasterise_pdf(&bytes, &req)
            .map_err(|e| pdf_error(e, param))?;
        let png = raster
            .png
            .ok_or_else(|| CommandError::internal("the renderer returned no image"))?;
        out.png_base64 = Some(base64::engine::general_purpose::STANDARD.encode(png));
        out.width_px = w;
        out.height_px = h;
        Ok(out)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddPdfPageParams {
    /// Document id; defaults to the active document.
    #[serde(default)]
    pub doc_id: Option<String>,
    /// PDF file (at most 32 MiB). Pass exactly one of `path` or `data_base64`.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub data_base64: Option<String>,
    /// Page to import, 1-based (default 1).
    #[serde(default)]
    pub page: Option<usize>,
    /// Part of the page to import, as fractions 0–1 of the page as displayed (left < right,
    /// top < bottom; the origin is the top-left corner). The whole page when absent.
    #[serde(default)]
    pub crop: Option<Crop>,
    /// Left edge of the frame, mm; centred on the label when absent.
    #[serde(default)]
    pub x_mm: Option<f64>,
    /// Top edge of the frame, mm; centred on the label when absent.
    #[serde(default)]
    pub y_mm: Option<f64>,
    /// Frame width, mm. With neither width nor height the part is placed at its true size,
    /// shrunk to fit the label; with one of them the other follows the aspect ratio.
    #[serde(default)]
    pub width_mm: Option<f64>,
    /// Frame height, mm.
    #[serde(default)]
    pub height_mm: Option<f64>,
    /// Clockwise rotation about the frame centre, degrees (default 0).
    #[serde(default)]
    pub rotation_deg: Option<f64>,
    /// Optional element name.
    #[serde(default)]
    pub name: Option<String>,
    /// Dots per inch the page is rasterised at, so that one pixel is one printer dot in
    /// the frame; defaults to the label's printer model dpi, else 203.
    #[serde(default)]
    pub dpi: Option<u32>,
    /// `contain` (default), `cover` or `stretch`.
    #[serde(default)]
    pub fit: Option<ImageFit>,
    /// `threshold` (default here: text and barcodes stay sharp), `floyd_steinberg`,
    /// `atkinson` or `bayer`.
    #[serde(default)]
    pub dither: Option<Dither>,
    /// 0–255 (default 128).
    #[serde(default)]
    pub threshold: Option<u8>,
    /// -1.0 … 1.0 (default 0).
    #[serde(default)]
    pub brightness: Option<f64>,
    /// -1.0 … 1.0 (default 0).
    #[serde(default)]
    pub contrast: Option<f64>,
    #[serde(default)]
    pub invert: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddPdfPageOutput {
    /// Id of the new image element.
    pub id: ElementId,
    /// Pages in the file.
    pub pages: usize,
    /// The page imported, 1-based.
    pub page: usize,
    /// Frame of the element, mm.
    pub x_mm: f64,
    pub y_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    /// Size of the embedded raster, pixels, and the dpi it was made for.
    pub width_px: u32,
    pub height_px: u32,
    pub dpi: u32,
}

/// `element.add_pdf_page`
#[derive(Debug)]
pub struct AddPdfPage;

impl Command for AddPdfPage {
    const ID: &'static str = "element.add_pdf_page";
    type Params = AddPdfPageParams;
    type Output = AddPdfPageOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Add PDF page",
            "Rasterise one page of a PDF (path or data_base64), or the `crop` part of it, and \
             place it as an image element: a shipping label cut out of an A4 page. The raster \
             is made at `dpi` for the frame, so a pixel is a printer dot. Without a frame the \
             part is placed at its true size, shrunk to fit the label, and centred. pdf.page \
             gives the page count and a preview. Returns {id} and the frame.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: AddPdfPageParams) -> Result<AddPdfPageOutput, CommandError> {
        let (bytes, param) = read_pdf(ctx, p.path.as_deref(), p.data_base64.as_deref())?;
        let page = page_index(p.page)?;
        check_crop(p.crop.as_ref())?;
        for (name, v, positive) in [
            ("x_mm", p.x_mm, false),
            ("y_mm", p.y_mm, false),
            ("width_mm", p.width_mm, true),
            ("height_mm", p.height_mm, true),
        ] {
            if let Some(v) = v {
                check_mm(name, v, positive)?;
            }
        }
        let doc = ctx.doc(p.doc_id.as_deref())?;
        let (label_w, label_h) = (doc.label.width_mm, doc.label.height_mm);
        let dpi = pick_dpi(ctx, doc, p.dpi)?;

        let renderer = ctx.services().renderer.clone();
        let mut req = PdfRequest {
            page,
            crop: None,
            pixels: None,
        };
        let info = renderer
            .rasterise_pdf(&bytes, &req)
            .map_err(|e| pdf_error(e, param))?;
        let (cw, ch) = cropped_mm(&info, p.crop.as_ref());

        // The frame, and how much the part is scaled inside it.
        let (width_mm, height_mm) = match (p.width_mm, p.height_mm) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ch / cw),
            (None, Some(h)) => (h * cw / ch, h),
            (None, None) => {
                let s = (label_w / cw).min(label_h / ch).min(1.0);
                (cw * s, ch * s)
            }
        };
        let scale = match p.fit.unwrap_or_default() {
            ImageFit::Contain | ImageFit::Stretch => (width_mm / cw).min(height_mm / ch),
            ImageFit::Cover => (width_mm / cw).max(height_mm / ch),
        };
        let dots = |mm: f64| (mm * scale * f64::from(dpi) / MM_PER_INCH).round();
        let (width_px, height_px) = check_pixels(dots(cw), dots(ch))?;

        req.crop = p.crop;
        req.pixels = Some((width_px, height_px));
        let raster = renderer
            .rasterise_pdf(&bytes, &req)
            .map_err(|e| pdf_error(e, param))?;
        let png = raster
            .png
            .ok_or_else(|| CommandError::internal("the renderer returned no image"))?;

        let key = sha256_hex(&png);
        let mut props = ImageProps {
            asset: key.clone(),
            fit: ImageFit::default(),
            dither: Dither::Threshold,
            threshold: 128,
            brightness: 0.0,
            contrast: 0.0,
            invert: false,
            crop: None,
        };
        if let Some(v) = p.fit {
            props.fit = v;
        }
        if let Some(v) = p.dither {
            props.dither = v;
        }
        if let Some(v) = p.threshold {
            props.threshold = v;
        }
        if let Some(v) = p.brightness {
            props.brightness = v;
        }
        if let Some(v) = p.contrast {
            props.contrast = v;
        }
        if let Some(v) = p.invert {
            props.invert = v;
        }
        let frame = Frame {
            x_mm: p.x_mm.unwrap_or((label_w - width_mm) / 2.0),
            y_mm: p.y_mm.unwrap_or((label_h - height_mm) / 2.0),
            width_mm,
            height_mm,
            rotation_deg: p.rotation_deg.unwrap_or(0.0),
            name: p.name,
        };
        let (x_mm, y_mm) = (frame.x_mm, frame.y_mm);
        let doc = ctx.doc_mut(p.doc_id.as_deref())?;
        doc.assets.entry(key).or_insert_with(|| {
            Asset {
                mime: "image/png".to_owned(),
                data_base64: base64::engine::general_purpose::STANDARD.encode(&png),
            }
            .into()
        });
        let AddOutput { id } = add(ctx, p.doc_id.as_deref(), frame, ElementKind::Image(props))?;
        Ok(AddPdfPageOutput {
            id,
            pages: info.pages,
            page: page + 1,
            x_mm,
            y_mm,
            width_mm,
            height_mm,
            width_px,
            height_px,
            dpi,
        })
    }
}
