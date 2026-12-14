//! PDF pages as gray rasters, for `pdf.page` and `element.add_pdf_page` (ADR-0053).
//!
//! The rasteriser is `hayro` (pure Rust). A PDF is untrusted input, so this module bounds
//! the file size, what its streams decode to ([`limits`]), the page size and the output
//! pixels before it draws, and turns a panic inside the rasteriser into an error.

use std::panic::{AssertUnwindSafe, catch_unwind};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use labely_core::services::{
    GrayImage, MAX_PDF_BYTES, MAX_PDF_PAGE_MM, MAX_PDF_PIXELS, MAX_PDF_SIDE_PX, PdfError,
    PdfRaster, PdfRequest,
};

pub mod limits;

const MM_PER_PT: f64 = 25.4 / 72.0;

/// Read `bytes` as a PDF and draw what `req` asks for.
pub fn rasterise(bytes: &[u8], req: &PdfRequest) -> Result<PdfRaster, PdfError> {
    if bytes.len() > MAX_PDF_BYTES {
        return Err(PdfError::TooLarge(format!(
            "the PDF is {} bytes; the limit is {MAX_PDF_BYTES}",
            bytes.len()
        )));
    }
    if !bytes
        .get(..1024.min(bytes.len()))
        .is_some_and(|head| head.windows(5).any(|w| w == b"%PDF-"))
    {
        return Err(PdfError::Invalid("no %PDF- header".to_owned()));
    }
    let data = bytes.to_vec();
    // hayro denies panics in its own code, but a hostile file must not take the caller down
    // if one slips through.
    catch_unwind(AssertUnwindSafe(|| draw(data, req)))
        .unwrap_or_else(|_| Err(PdfError::Invalid("the rasteriser failed on it".to_owned())))
}

fn draw(data: Vec<u8>, req: &PdfRequest) -> Result<PdfRaster, PdfError> {
    limits::check_bytes(&data)?;
    let pdf = Pdf::new(data).map_err(|e| match e {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => PdfError::Encrypted,
        LoadPdfError::Decryption(e) => PdfError::Invalid(format!("encryption: {e}")),
        LoadPdfError::Invalid => PdfError::Invalid("the file structure is damaged".to_owned()),
    })?;
    limits::check_objects(&pdf)?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return Err(PdfError::Invalid("it has no pages".to_owned()));
    }
    let page = pages.get(req.page).ok_or(PdfError::NoSuchPage {
        page: req.page.saturating_add(1),
        pages: count,
    })?;
    let (wpt, hpt) = page.render_dimensions();
    let (wpt, hpt) = (f64::from(wpt), f64::from(hpt));
    let (wmm, hmm) = (wpt * MM_PER_PT, hpt * MM_PER_PT);
    let side_ok = |mm: f64| mm.is_finite() && mm > 0.0 && mm <= MAX_PDF_PAGE_MM;
    if !side_ok(wmm) || !side_ok(hmm) {
        return Err(PdfError::TooLarge(format!(
            "page {} is {wmm:.0}×{hmm:.0} mm; the limit is {MAX_PDF_PAGE_MM} mm a side",
            req.page + 1
        )));
    }
    let mut out = PdfRaster {
        pages: count,
        page_width_mm: wmm,
        page_height_mm: hmm,
        png: None,
    };
    let Some((w, h)) = req.pixels else {
        return Ok(out);
    };
    if w == 0
        || h == 0
        || w > MAX_PDF_SIDE_PX
        || h > MAX_PDF_SIDE_PX
        || u64::from(w) * u64::from(h) > MAX_PDF_PIXELS
    {
        return Err(PdfError::TooLarge(format!(
            "a {w}×{h} px raster is outside 1 … {MAX_PDF_SIDE_PX} px a side and \
             {MAX_PDF_PIXELS} px in all"
        )));
    }
    // Part of the page to draw, in points from its top-left corner.
    let (x0, y0, cw, ch) = match &req.crop {
        Some(c) => {
            c.validate().map_err(PdfError::Invalid)?;
            (
                c.left * wpt,
                c.top * hpt,
                (c.right - c.left) * wpt,
                (c.bottom - c.top) * hpt,
            )
        }
        None => (0.0, 0.0, wpt, hpt),
    };
    let (sx, sy) = (f64::from(w) / cw, f64::from(h) / ch);
    if !sx.is_finite() || !sy.is_finite() {
        return Err(PdfError::Invalid("the crop is empty".to_owned()));
    }
    // MAX_PDF_SIDE_PX fits u16, which is what the rasteriser's canvas takes.
    let (cw16, ch16) = (
        w.min(u32::from(u16::MAX)) as u16,
        h.min(u32::from(u16::MAX)) as u16,
    );
    let mut ctx = RenderContext::new(cw16, ch16);
    let transform = Affine::scale_non_uniform(sx, sy)
        * Affine::translate((-x0, -y0))
        * page.initial_transform(true).to_kurbo();
    let cache = RenderCache::new();
    render_into(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &mut ctx,
        transform,
    );
    ctx.flush();
    let mut pixmap = Pixmap::new(ctx.width(), ctx.height());
    ctx.render_with(
        &mut pixmap,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..Default::default()
        },
    );
    let gray = GrayImage {
        width: u32::from(pixmap.width()),
        height: u32::from(pixmap.height()),
        // The canvas is opaque white, so premultiplied and straight colour are the same.
        data: pixmap
            .data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, _]| {
                let luma =
                    (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 + 500) / 1000;
                luma.min(255) as u8
            })
            .collect(),
    };
    out.png = Some(crate::gray_to_png(&gray).map_err(|e| PdfError::Invalid(e.to_string()))?);
    Ok(out)
}
