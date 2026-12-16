//! Length fitted to the content on continuous media (ADR-0050).
//!
//! A label whose [`LabelSpec::fit_length`](crate::LabelSpec) is set and whose media is
//! continuous ends a margin after its last printed dot, between a minimum and a maximum
//! length. The length is measured on the print raster of each label, so data records,
//! serials, job variables, `hide_when_empty` and `skipline` all count.
//!
//! `height_mm` (the feed axis of every document, whichever way the design is turned) stays
//! the length of the design: the editors draw it, and [`render`] replaces it for one label.
//! Every caller that shows or sends what is printed renders through this module:
//! `render.preview`, `export.*`, `print.submit` and `doc.check`.

use crate::document::{Document, FitLength};
use crate::services::{
    GrayImage, RenderError, RenderOptions, RenderOutput, Renderer, label_raster_fits,
};

/// Space measured past the lowest element box, mm: the strokes of lines and outlines reach
/// half their width over the box.
const REACH_PAD_MM: f64 = 5.0;

/// The fitted length of one label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Length of the label along the feed, mm.
    pub length_mm: f64,
    /// From the start of the label to its last printed dot, mm; 0 for a blank label.
    pub content_mm: f64,
    /// The content and its margin need more than `max_mm`: the label ends at `max_mm`.
    pub cut: bool,
}

/// One rendered label.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub out: RenderOutput,
    /// The gray stage, when it was asked for and the renderer has one.
    pub gray: Option<GrayImage>,
    /// The fitted length; `None` when the label has its fixed length.
    pub fit: Option<Fit>,
}

/// [`Renderer::render`] of the label as it is printed: at its fitted length when the
/// document fits the length to the content, else exactly what the renderer returns.
pub fn render(
    renderer: &dyn Renderer,
    doc: &Document,
    opts: &RenderOptions,
) -> Result<RenderOutput, RenderError> {
    render_label(renderer, doc, opts, false, 0).map(|r| r.out)
}

/// [`render`] with more to pick: `gray` asks for the gray stage too, and `after_dots` is
/// blank feed the fitted label gets on top of its margin (a print moved down by an offset).
pub fn render_label(
    renderer: &dyn Renderer,
    doc: &Document,
    opts: &RenderOptions,
    gray: bool,
    after_dots: u32,
) -> Result<Rendered, RenderError> {
    let plain = |doc: &Document| {
        if gray {
            renderer.render_with_preview(doc, opts)
        } else {
            renderer.render(doc, opts).map(|o| (o, None))
        }
    };
    let Some(fit) = doc.label.active_fit() else {
        let (out, gray) = plain(doc)?;
        return Ok(Rendered {
            out,
            gray,
            fit: None,
        });
    };
    let page = doc
        .pages
        .get(opts.page)
        .ok_or(RenderError::NoSuchPage(opts.page))?;
    let dpi = f64::from(opts.dpi.max(1));
    let dots = |mm: f64| (mm * dpi / 25.4).round();
    let mm = |dots: f64| dots * 25.4 / dpi;
    let (min, max) = limits(&fit, dots);
    // Nothing is drawn outside an element's box (but for half a stroke), so the probe is no
    // longer than the lowest box reaches: a short design is not rendered at `max_mm`.
    let reach_mm = page
        .elements
        .iter()
        .filter(|e| !e.hidden)
        .map(|e| e.bounds().3)
        .filter(|b| b.is_finite())
        .fold(0.0, f64::max);
    let probe = dots(reach_mm + REACH_PAD_MM).clamp(1.0, max);
    let mut probe_doc = doc.clone();
    probe_doc.label.height_mm = mm(probe);
    let (mut out, mut gray) = plain(&probe_doc)?;
    let content = out
        .bitmap
        .last_black_row()
        .map_or(0.0, |r| f64::from(r) + 1.0);
    let wanted = content + dots(fit.margin_mm.max(0.0)) + f64::from(after_dots);
    let length = wanted.clamp(min, max);
    let rows = length as u32;
    if !label_raster_fits(out.bitmap.width(), rows) {
        return Err(RenderError::BadSize {
            width_mm: doc.label.width_mm,
            height_mm: mm(length),
        });
    }
    out.bitmap = out.bitmap.with_height(rows);
    out.red = out.red.map(|r| r.with_height(rows));
    if let Some(g) = gray.as_mut() {
        g.data.resize(g.width as usize * rows as usize, 255);
        g.height = rows;
    }
    Ok(Rendered {
        out,
        gray,
        fit: Some(Fit {
            length_mm: mm(length),
            content_mm: mm(content),
            // More to print than fits, or ink up to the end of a canvas that stopped short.
            cut: wanted > max || (content >= max && dots(reach_mm) > max),
        }),
    })
}

/// `(min, max)` of `fit` in dots: at least one row, and `min` no more than `max`.
fn limits(fit: &FitLength, dots: impl Fn(f64) -> f64) -> (f64, f64) {
    let whole = |v: f64| if v.is_finite() { v.max(1.0) } else { 1.0 };
    let max = whole(dots(fit.max_mm));
    (whole(dots(fit.min_mm)).min(max), max)
}
