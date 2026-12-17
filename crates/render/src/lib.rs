//! labely-render: rasterises a [`Document`] page to a 1-bit [`Bitmap1`] at printer dpi
//! (ADR-0007).
//!
//! Pipeline: label mm → dots; each visible element is drawn (frame + rotation about its
//! centre) into an 8-bit RGBA layer with tiny-skia, converted to 1-bit (threshold for
//! text/shapes/codes, the element's dither for images) and composed in z-order. Only the
//! dots a layer covers are visited.
//! A code turned by a multiple of 90° is remapped dot for dot, so it keeps its module widths.
//! Shapes and codes use hard edges; text uses only the bundled Noto Sans faces by default, so
//! output is deterministic.

mod cache;
mod codes;
mod compose;
mod dither;
mod icons;
#[cfg(feature = "pdf")]
pub mod pdf;
mod resample;
mod shapes;
mod text;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use labely_core::document::{
    BarcodeProps, Code2dProps, DEFAULT_FONT, Element, ElementKind, HumanReadable, ImageFit,
    ImageProps, InkColor, MAX_FONT_PT, Symbology1d, Symbology2d, TableProps, TextDirection,
    TextFit, TextProps, VAlign,
};
use labely_core::raster::Bitmap1;
use labely_core::services::{
    DecodedCode, MAX_LABEL_PIXELS, MAX_LABEL_SIDE, RenderError, RenderIssue, RenderOptions,
    RenderOutput, Renderer, label_raster_fits,
};
use labely_core::{Document, document::HAlign};
use sha2::{Digest as _, Sha256};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use cache::ImageCache;
use compose::{Conv, Page, PageLayer};
pub use dither::dither;
use text::{TextEngine, TextStyle};

/// Largest side of an element's box in dots.
const MAX_DOTS: i64 = MAX_LABEL_SIDE as i64;
/// Most dots of an element that is drawn into a layer of its own. Twice the label's, as an
/// element may reach over the edges of its label.
const MAX_ELEMENT_PIXELS: u64 = 2 * MAX_LABEL_PIXELS;

/// Millimetres to whole dots: `round(mm / 25.4 * dpi)`.
pub fn mm_to_dots(mm: f64, dpi: u32) -> i64 {
    (mm / 25.4 * f64::from(dpi)).round() as i64
}

/// Points to (fractional) dots: `pt / 72 * dpi`.
pub fn pt_to_dots(pt: f64, dpi: u32) -> f64 {
    pt / 72.0 * f64::from(dpi)
}

pub use labely_core::services::GrayImage;

/// The production [`Renderer`].
#[derive(Debug)]
pub struct LabelRenderer {
    text: Mutex<TextEngine>,
    images: Mutex<ImageCache>,
}

/// Lock `m`; a render that panicked leaves nothing half-done that the next one could trip on.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for LabelRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl LabelRenderer {
    /// Renderer using only the bundled fonts (deterministic).
    pub fn new() -> Self {
        Self {
            text: Mutex::new(TextEngine::new(false)),
            images: Mutex::default(),
        }
    }

    /// Renderer that also loads system fonts. Output then depends on the machine.
    pub fn with_system_fonts() -> Self {
        Self {
            text: Mutex::new(TextEngine::new(true)),
            images: Mutex::default(),
        }
    }

    /// Render and also return the 8-bit gray preview.
    pub fn render_with_gray(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<(RenderOutput, GrayImage), RenderError> {
        render_page(self, doc, opts)
    }

    /// 8-bit gray preview of the page.
    pub fn render_gray(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<GrayImage, RenderError> {
        self.render_with_gray(doc, opts).map(|(_, g)| g)
    }
}

impl Renderer for LabelRenderer {
    fn render(&self, doc: &Document, opts: &RenderOptions) -> Result<RenderOutput, RenderError> {
        self.render_with_gray(doc, opts).map(|(o, _)| o)
    }

    fn render_preview_gray(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<Option<GrayImage>, RenderError> {
        self.render_with_gray(doc, opts).map(|(_, g)| Some(g))
    }

    fn render_with_preview(
        &self,
        doc: &Document,
        opts: &RenderOptions,
    ) -> Result<(RenderOutput, Option<GrayImage>), RenderError> {
        self.render_with_gray(doc, opts).map(|(o, g)| (o, Some(g)))
    }

    fn decode_codes(&self, bitmap: &Bitmap1) -> Vec<DecodedCode> {
        codes::decode(bitmap)
    }

    fn to_png(&self, bitmap: &Bitmap1) -> Result<Vec<u8>, RenderError> {
        bitmap_to_png(bitmap)
    }

    fn fonts(&self) -> Vec<String> {
        lock(&self.text).families()
    }

    fn add_font(&self, bytes: Vec<u8>) -> Result<Vec<String>, RenderError> {
        lock(&self.text).add_font(bytes).map_err(RenderError::Other)
    }

    fn icons(&self) -> Vec<labely_core::services::IconInfo> {
        icons::ICONS
            .iter()
            .map(|(name, category, _)| labely_core::services::IconInfo {
                name: (*name).to_owned(),
                category: (*category).to_owned(),
            })
            .collect()
    }

    fn decode_image(&self, bytes: &[u8]) -> Result<Vec<DecodedCode>, RenderError> {
        codes::decode_image(bytes).map_err(RenderError::Other)
    }

    fn rasterise_pdf(
        &self,
        bytes: &[u8],
        req: &labely_core::services::PdfRequest,
    ) -> Result<labely_core::services::PdfRaster, labely_core::services::PdfError> {
        #[cfg(feature = "pdf")]
        {
            pdf::rasterise(bytes, req)
        }
        #[cfg(not(feature = "pdf"))]
        {
            let _ = (bytes, req);
            Err(labely_core::services::PdfError::Unsupported)
        }
    }
}

/// Encode a [`Bitmap1`] as a 1-bit grayscale PNG (black = 0).
pub fn bitmap_to_png(bitmap: &Bitmap1) -> Result<Vec<u8>, RenderError> {
    let err = |e: png::EncodingError| RenderError::Other(format!("png: {e}"));
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, bitmap.width(), bitmap.height());
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::One);
    let mut w = enc.write_header().map_err(err)?;
    let data: Vec<u8> = bitmap.data().iter().map(|b| !b).collect();
    w.write_image_data(&data).map_err(err)?;
    w.finish().map_err(err)?;
    Ok(out)
}

/// Encode a [`GrayImage`] as an 8-bit grayscale PNG.
pub fn gray_to_png(img: &GrayImage) -> Result<Vec<u8>, RenderError> {
    let err = |e: png::EncodingError| RenderError::Other(format!("png: {e}"));
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(err)?;
    w.write_image_data(&img.data).map_err(err)?;
    w.finish().map_err(err)?;
    Ok(out)
}

fn pixmap(w: u32, h: u32) -> Result<Pixmap, RenderError> {
    Pixmap::new(w, h).ok_or_else(|| RenderError::Other(format!("cannot allocate {w}×{h} canvas")))
}

/// Write premultiplied gray `g` with alpha `a` into pixel `i`.
fn put(pm: &mut Pixmap, i: usize, g: u8, a: u8) {
    let pg = ((u16::from(g) * u16::from(a) + 127) / 255) as u8;
    if let Some(px) = pm.data_mut().get_mut(i * 4..i * 4 + 4) {
        px.copy_from_slice(&[pg, pg, pg, a]);
    }
}

struct Ctx<'a> {
    renderer: &'a LabelRenderer,
    doc: &'a Document,
    opts: &'a RenderOptions,
    dpi: u32,
    issues: Vec<RenderIssue>,
}

impl Ctx<'_> {
    fn lookup(&self, name: &str) -> Option<&str> {
        self.opts
            .values
            .get(name)
            .or_else(|| self.doc.variables.get(name))
            .map(String::as_str)
    }

    fn subst(&self, s: &str) -> String {
        text::substitute(s, |name| self.lookup(name))
    }

    /// Hidden, or left out of this label because its bindings are empty (`hide_when_empty`).
    fn skips(&self, e: &Element) -> bool {
        e.hidden || labely_core::binding::hides_element(e, |name| self.lookup(name))
    }

    fn px(&self, pt: f64) -> f32 {
        pt_to_dots(pt, self.dpi) as f32
    }
}

fn render_page(
    renderer: &LabelRenderer,
    doc: &Document,
    opts: &RenderOptions,
) -> Result<(RenderOutput, GrayImage), RenderError> {
    let page = doc
        .pages
        .get(opts.page)
        .ok_or(RenderError::NoSuchPage(opts.page))?;
    let (wmm, hmm) = (doc.label.width_mm, doc.label.height_mm);
    let bad = || RenderError::BadSize {
        width_mm: wmm,
        height_mm: hmm,
    };
    if opts.dpi == 0 || !wmm.is_finite() || !hmm.is_finite() {
        return Err(bad());
    }
    let (lw, lh) = (mm_to_dots(wmm, opts.dpi), mm_to_dots(hmm, opts.dpi));
    let (Ok(lw), Ok(lh)) = (u32::try_from(lw), u32::try_from(lh)) else {
        return Err(bad());
    };
    if !label_raster_fits(lw, lh) {
        return Err(bad());
    }
    let mut ctx = Ctx {
        renderer,
        doc,
        opts,
        dpi: opts.dpi,
        issues: Vec::new(),
    };
    let red = page
        .elements
        .iter()
        .any(|e| !e.hidden && e.color == InkColor::Red);
    let mut out = Page {
        bitmap: Bitmap1::new(lw, lh),
        red: red.then(|| Bitmap1::new(lw, lh)),
        gray: vec![255u8; (lw * lh) as usize],
    };
    let mut layer = None;
    for el in page.elements.iter() {
        if ctx.skips(el) {
            continue;
        }
        if let Some((drawn, conv)) = render_element(&mut ctx, &mut layer, el, lw, lh)? {
            let is_red = el.color == InkColor::Red;
            let (covered, black) = match (&drawn, &mut layer) {
                (Drawn::At(pm, at), _) => out.compose_at(pm, *at, is_red, conv),
                (Drawn::OnPage, Some(layer)) => {
                    let dots = out.compose_layer(layer, is_red, conv);
                    layer.clear();
                    dots
                }
                (Drawn::OnPage, None) => (0, 0),
            };
            if matches!(el.kind, ElementKind::Image(_)) && covered > 0 {
                let pct = black as f64 * 100.0 / covered as f64;
                if !(LOW_CONTRAST_PCT..=100.0 - LOW_CONTRAST_PCT).contains(&pct) {
                    ctx.issues.push(RenderIssue::LowContrast {
                        element_id: el.id,
                        black_percent: (pct * 10.0).round() / 10.0,
                    });
                }
            }
        }
    }
    Ok((
        RenderOutput {
            bitmap: out.bitmap,
            red: out.red,
            issues: ctx.issues,
        },
        GrayImage {
            width: lw,
            height: lh,
            data: out.gray,
        },
    ))
}

/// Images with less than this share (in %) of black or white dots are reported as low contrast.
const LOW_CONTRAST_PCT: f64 = 2.0;

/// Where [`render_element`] drew an element.
enum Drawn {
    /// Into a pixmap of its own whose top-left corner lies on this page dot.
    At(Pixmap, (i64, i64)),
    /// Onto the page-sized layer.
    OnPage,
}

/// The page-sized layer, allocated when the first element needs it.
fn page_layer(
    layer: &mut Option<PageLayer>,
    lw: u32,
    lh: u32,
) -> Result<&mut PageLayer, RenderError> {
    Ok(match layer {
        Some(l) => l,
        None => layer.insert(PageLayer::new(pixmap(lw, lh)?)),
    })
}

fn render_element(
    ctx: &mut Ctx<'_>,
    layer: &mut Option<PageLayer>,
    el: &Element,
    lw: u32,
    lh: u32,
) -> Result<Option<(Drawn, Conv)>, RenderError> {
    let dpi = ctx.dpi;
    let dpm = dpi as f32 / 25.4;
    let x0 = mm_to_dots(el.x_mm, dpi);
    let y0 = mm_to_dots(el.y_mm, dpi);
    let fw = mm_to_dots(el.x_mm + el.width_mm, dpi) - x0;
    let fh = mm_to_dots(el.y_mm + el.height_mm, dpi) - y0;
    let rot = if el.rotation_deg.is_finite() {
        el.rotation_deg as f32
    } else {
        0.0
    };
    let (sx, sy) = (
        if el.flip_h { -1.0 } else { 1.0 },
        if el.flip_v { -1.0 } else { 1.0 },
    );
    let ts = |w: f32, h: f32| {
        let mut t = Transform::from_translate(x0 as f32, y0 as f32);
        if rot != 0.0 {
            t = t.pre_rotate_at(rot, w / 2.0, h / 2.0);
        }
        if sx < 0.0 || sy < 0.0 {
            t = t
                .pre_translate(w / 2.0, h / 2.0)
                .pre_scale(sx, sy)
                .pre_translate(-w / 2.0, -h / 2.0);
        }
        t
    };
    if let ElementKind::Line(p) = &el.kind {
        shapes::draw_line(
            page_layer(layer, lw, lh)?,
            p,
            fw as f32,
            fh as f32,
            dpm,
            ts(fw as f32, fh as f32),
        );
        return Ok(Some((Drawn::OnPage, Conv::Threshold)));
    }
    if fw <= 0 || fh <= 0 || fw > MAX_DOTS || fh > MAX_DOTS {
        return Ok(None);
    }
    let (w, h) = (fw as u32, fh as u32);
    let frame_ts = ts(w as f32, h as f32);
    let own_layer = !matches!(
        el.kind,
        ElementKind::Rect(_) | ElementKind::Ellipse(_) | ElementKind::Border(_)
    );
    if own_layer && u64::from(w) * u64::from(h) > MAX_ELEMENT_PIXELS {
        ctx.issues.push(RenderIssue::BadAsset {
            element_id: el.id,
            message: format!("its box of {w}×{h} dots is too large to draw"),
        });
        return Ok(None);
    }
    let local = match &el.kind {
        ElementKind::Rect(p) | ElementKind::Ellipse(p) => {
            let ellipse = matches!(el.kind, ElementKind::Ellipse(_));
            let layer = page_layer(layer, lw, lh)?;
            shapes::draw_shape(layer, p, ellipse, w as f32, h as f32, dpm, frame_ts);
            return Ok(Some((Drawn::OnPage, Conv::Threshold)));
        }
        ElementKind::Line(_) => return Ok(None),
        ElementKind::Border(p) => {
            let layer = page_layer(layer, lw, lh)?;
            shapes::draw_border(layer, p, w as f32, h as f32, dpm, frame_ts);
            return Ok(Some((Drawn::OnPage, Conv::Threshold)));
        }
        ElementKind::Table(p) => Some((table_layer(ctx, el, p, w, h)?, Conv::Threshold)),
        ElementKind::Icon(p) => match icons::render(&p.icon, w, h, p.keep_aspect) {
            Some(mut pm) => {
                if p.invert {
                    invert_alpha(&mut pm);
                }
                Some((pm, Conv::Threshold))
            }
            None => {
                ctx.issues.push(RenderIssue::BadAsset {
                    element_id: el.id,
                    message: format!("unknown icon `{}`", p.icon),
                });
                None
            }
        },
        ElementKind::Text(p) => Some((text_layer(ctx, el, p, w, h)?, Conv::Threshold)),
        ElementKind::Barcode(p) => barcode_layer(ctx, el, p, w, h)?.map(|l| (l, Conv::Threshold)),
        ElementKind::Code2d(p) => code2d_layer(ctx, el, p, w, h)?.map(|l| (l, Conv::Threshold)),
        ElementKind::Image(p) => {
            image_layer(ctx, el, p, w, h)?.map(|l| (l, Conv::Dither(p.dither, p.threshold)))
        }
    };
    let Some((local, conv)) = local else {
        return Ok(None);
    };
    // A layer keeps every dot through a quarter turn: its dots are remapped by index and the
    // turned frame is snapped to whole dots. Resampling about the frame centre would put dot
    // centres on dot edges when `w - h` is odd, and drop or double a column. The layer is
    // copied as RGBA, so an image is still dithered after the turn.
    if let Some(turns) = quarter_turns(el.rotation_deg) {
        let turned = if turns == 0 && !el.flip_h && !el.flip_v {
            local
        } else {
            turn_quarters(&local, turns, el.flip_h, el.flip_v)?
        };
        let dx = x0 + (i64::from(w) - i64::from(turned.width())).div_euclid(2);
        let dy = y0 + (i64::from(h) - i64::from(turned.height())).div_euclid(2);
        return Ok(Some((Drawn::At(turned, (dx, dy)), conv)));
    }
    page_layer(layer, lw, lh)?.draw_pixmap(&local, frame_ts);
    Ok(Some((Drawn::OnPage, conv)))
}

/// The number of clockwise quarter turns in `deg`, when it is a multiple of 90°.
fn quarter_turns(deg: f64) -> Option<u8> {
    if !deg.is_finite() {
        return Some(0);
    }
    let q = deg.rem_euclid(360.0) / 90.0;
    ((q - q.round()).abs() < 1e-9).then(|| (q.round() as u8) % 4)
}

/// `src` flipped and then turned clockwise by `turns` quarter turns, dot for dot.
fn turn_quarters(
    src: &Pixmap,
    turns: u8,
    flip_h: bool,
    flip_v: bool,
) -> Result<Pixmap, RenderError> {
    let (w, h) = (src.width(), src.height());
    let odd = turns % 2 == 1;
    let (tw, th) = if odd { (h, w) } else { (w, h) };
    let mut out = pixmap(tw, th)?;
    let (from, to) = (src.pixels(), out.pixels_mut());
    for y in 0..h {
        for x in 0..w {
            let fx = if flip_h { w - 1 - x } else { x };
            let fy = if flip_v { h - 1 - y } else { y };
            let (tx, ty) = match turns % 4 {
                0 => (fx, fy),
                1 => (h - 1 - fy, fx),
                2 => (w - 1 - fx, h - 1 - fy),
                _ => (fy, w - 1 - fx),
            };
            if let (Some(s), Some(d)) = (
                from.get((y * w + x) as usize),
                to.get_mut((ty * tw + tx) as usize),
            ) {
                *d = *s;
            }
        }
    }
    Ok(out)
}

fn text_style(engine: &TextEngine, ctx: &mut Ctx<'_>, el: &Element, p: &TextProps) -> TextStyle {
    let family = engine.find_family(&p.font_family).unwrap_or_else(|| {
        ctx.issues.push(RenderIssue::FontFallback {
            element_id: el.id,
            requested: p.font_family.clone(),
        });
        DEFAULT_FONT.to_owned()
    });
    TextStyle {
        family,
        size_px: ctx.px(p.font_size_pt),
        max_px: ctx.px(MAX_FONT_PT),
        line_spacing: p.line_spacing as f32,
        letter_spacing_px: (p.letter_spacing_mm * f64::from(ctx.dpi) / 25.4) as f32,
        bold: p.bold,
        italic: p.italic,
        underline: p.underline,
        align: p.align,
        wrap: p.wrap,
    }
}

fn text_layer(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &TextProps,
    w: u32,
    h: u32,
) -> Result<Pixmap, RenderError> {
    let runs = match p.direction {
        TextDirection::Horizontal if !p.spans.is_empty() => span_runs(ctx, p),
        TextDirection::Horizontal => vec![plain_run(p, ctx.subst(&p.text))],
        TextDirection::Vertical => vec![plain_run(p, text::vertical(&ctx.subst(&p.text)))],
    };
    draw_runs(ctx, el, p, &runs, w, h)
}

/// The whole text in the element's own style.
fn plain_run(p: &TextProps, text: String) -> text::Run {
    text::Run {
        text,
        bold: p.bold,
        italic: p.italic,
        underline: p.underline,
        scale: 1.0,
    }
}

/// Split `p.text` at span edges (clamped to the text) and style each piece; bindings are
/// substituted per piece, after the `skipline` lines of the whole text are dropped.
fn span_runs(ctx: &Ctx<'_>, p: &TextProps) -> Vec<text::Run> {
    let chars: Vec<char> = p.text.chars().collect();
    let n = chars.len();
    // `skipline` drops whole lines; the spans keep their places in the text as written.
    let mask = labely_core::binding::line_mask(&p.text, |name| ctx.lookup(name));
    let piece = |a: usize, b: usize| -> String {
        (a..b)
            .filter(|&i| mask.as_ref().is_none_or(|m| m.get(i) == Some(&true)))
            .map(|i| chars[i])
            .collect()
    };
    let mut cuts = vec![0, n];
    for sp in &p.spans {
        cuts.push(sp.start.min(n));
        cuts.push(sp.end.min(n));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let base = p.font_size_pt.max(f64::MIN_POSITIVE);
    cuts.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let mut run = plain_run(p, String::new());
            for sp in p.spans.iter().filter(|sp| sp.start <= a && sp.end >= b) {
                run.bold = sp.bold.unwrap_or(run.bold);
                run.italic = sp.italic.unwrap_or(run.italic);
                run.underline = sp.underline.unwrap_or(run.underline);
                if let Some(pt) = sp.font_size_pt {
                    run.scale = (pt / base) as f32;
                }
            }
            run.text = labely_core::binding::substitute(&piece(a, b), |name| ctx.lookup(name));
            run
        })
        .filter(|r| !r.text.is_empty())
        .collect()
}

/// Lay out and draw already-substituted text `s` with `p`'s style into a `w`×`h` pixmap.
fn draw_text(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &TextProps,
    s: &str,
    w: u32,
    h: u32,
) -> Result<Pixmap, RenderError> {
    draw_runs(ctx, el, p, &[plain_run(p, s.to_owned())], w, h)
}

/// Lay out and draw styled runs with `p`'s paragraph settings into a `w`×`h` pixmap.
fn draw_runs(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &TextProps,
    runs: &[text::Run],
    w: u32,
    h: u32,
) -> Result<Pixmap, RenderError> {
    let renderer = ctx.renderer;
    let mut engine = lock(&renderer.text);
    let mut st = text_style(&engine, ctx, el, p);
    let (bw, bh) = (w as f32, h as f32);
    let fits = |l: &text::Laid| l.width <= bw + 0.5 && l.height <= bh + 0.5;
    let mut laid = engine.layout_runs(runs, &st, bw);
    let has_text = runs.iter().any(|r| !r.text.trim().is_empty());
    let search = match p.fit {
        TextFit::Shrink if !fits(&laid) && p.font_size_pt > 1.0 => {
            Some((p.font_size_pt.min(MAX_FONT_PT) * 10.0).floor() as i64 - 1)
        }
        // The box height bounds any size that fits.
        TextFit::Fill if has_text => {
            let box_pt = f64::from(h) / f64::from(ctx.dpi) * 72.0;
            Some((box_pt.min(MAX_FONT_PT) * 10.0).floor() as i64)
        }
        _ => None,
    };
    if let Some(hi) = search {
        // Largest size in 0.1 pt steps (down to 1 pt) that fits.
        let (mut lo, mut hi) = (10i64, hi);
        let mut best = None;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            st.size_px = ctx.px(mid as f64 / 10.0);
            if fits(&engine.layout_runs(runs, &st, bw)) {
                best = Some(mid);
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        let size = best.unwrap_or(10) as f64 / 10.0;
        st.size_px = ctx.px(size);
        laid = engine.layout_runs(runs, &st, bw);
        if size < p.font_size_pt {
            ctx.issues.push(RenderIssue::TextShrunk {
                element_id: el.id,
                font_size_pt: size,
            });
        }
    }
    if !fits(&laid) {
        ctx.issues
            .push(RenderIssue::TextOverflow { element_id: el.id });
    }
    if let Some(max) = p.max_length_mm {
        let length_mm = f64::from(laid.width) * 25.4 / f64::from(ctx.dpi);
        if length_mm > max + 0.05 {
            ctx.issues.push(RenderIssue::TextTooLong {
                element_id: el.id,
                length_mm: (length_mm * 10.0).round() / 10.0,
                max_length_mm: max,
            });
        }
    }
    let dy = match p.valign {
        VAlign::Top => 0.0,
        VAlign::Middle => (bh - laid.height) / 2.0,
        VAlign::Bottom => bh - laid.height,
    }
    .round() as i32;
    let mut cov = vec![0u8; (w * h) as usize];
    engine.draw(&mut laid, 0, dy, &mut cov, w, h);
    drop(engine);
    let mut pm = pixmap(w, h)?;
    for (i, c) in cov.iter().enumerate() {
        if p.invert {
            put(&mut pm, i, *c, 255);
        } else {
            put(&mut pm, i, 0, *c);
        }
    }
    Ok(pm)
}

/// Opaque black where the pixmap is transparent and transparent where it is inked.
fn invert_alpha(pm: &mut Pixmap) {
    for px in pm.data_mut().chunks_mut(4) {
        let a = 255 - px[3];
        px.copy_from_slice(&[0, 0, 0, a]);
    }
}

/// Cumulative edges in dots for relative `weights` spread over `total` dots.
fn edges(weights: &[f64], total: u32) -> Vec<u32> {
    let sum: f64 = weights.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut acc = 0.0;
    let mut out = vec![0];
    for w in weights {
        acc += w;
        out.push(((acc / sum) * f64::from(total)).round() as u32);
    }
    out
}

/// A table: grid lines (skipping lines inside merges) and shrink-to-fit cell text.
fn table_layer(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &TableProps,
    w: u32,
    h: u32,
) -> Result<Pixmap, RenderError> {
    let mut pm = pixmap(w, h)?;
    if p.validate().is_err() {
        ctx.issues.push(RenderIssue::BadAsset {
            element_id: el.id,
            message: "the table's cells, sizes or merges are inconsistent".to_owned(),
        });
        return Ok(pm);
    }
    let dpm = ctx.dpi as f32 / 25.4;
    let s = if p.stroke_mm > 0.0 {
        // Wider than the table looks the same and would overflow the cell arithmetic.
        (p.stroke_mm as f32 * dpm)
            .round()
            .clamp(1.0, w.max(h) as f32)
    } else {
        0.0
    };
    // Lines are centred on the edges but kept inside the frame.
    let si = s as u32;
    let xs = edges(&p.column_widths, w.saturating_sub(si));
    let ys = edges(&p.row_heights, h.saturating_sub(si));
    let (rows, cols) = (p.row_heights.len(), p.column_widths.len());
    let same = |r1: usize, c1: usize, r2: usize, c2: usize| match p.merge_at(r1, c1) {
        Some(m) => m.contains(r2, c2),
        None => false,
    };
    let pad = (0.4 * dpm).round() as u32 + si;
    for r in 0..rows {
        for c in 0..cols {
            if p.merge_at(r, c).is_some_and(|m| (m.row, m.col) != (r, c)) {
                continue;
            }
            let (r2, c2) = p
                .merge_at(r, c)
                .map_or((r + 1, c + 1), |m| (m.row + m.rows, m.col + m.cols));
            let (x0, y0, x1, y1) = (xs[c], ys[r], xs[c2], ys[r2]);
            let cell = &p.cells[r][c];
            if cell.invert {
                fill_black(&mut pm, x0, y0, x1 - x0 + si, y1 - y0 + si);
            }
            let text = ctx.subst(&cell.text);
            if text.is_empty() {
                continue;
            }
            let (cw, ch) = (
                (x1 - x0).saturating_sub(pad + si / 2),
                (y1 - y0).saturating_sub(si),
            );
            if cw < 2 || ch < 2 {
                continue;
            }
            let tp = TextProps {
                text: String::new(),
                font_family: p.font_family.clone(),
                font_size_pt: cell.font_size_pt.unwrap_or(p.font_size_pt),
                bold: cell.bold,
                align: cell.align.unwrap_or(p.align),
                valign: VAlign::Middle,
                fit: TextFit::Shrink,
                invert: false,
                ..Default::default()
            };
            let layer = draw_text(ctx, el, &tp, &text, cw, ch)?;
            let paint = PixmapPaint::default();
            if cell.invert {
                // White text: punch the glyphs out of the black cell.
                let mut white = layer;
                for px in white.data_mut().chunks_mut(4) {
                    let a = px[3];
                    px.copy_from_slice(&[a, a, a, a]);
                }
                pm.draw_pixmap(
                    (x0 + pad / 2 + si / 2) as i32,
                    (y0 + si) as i32,
                    white.as_ref(),
                    &paint,
                    Transform::identity(),
                    None,
                );
            } else {
                pm.draw_pixmap(
                    (x0 + pad / 2 + si / 2) as i32,
                    (y0 + si) as i32,
                    layer.as_ref(),
                    &paint,
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    if s > 0.0 {
        let id = Transform::identity();
        let sf = s;
        // Vertical lines, row by row so merged cells stay open.
        for (c, &x) in xs.iter().enumerate() {
            for r in 0..rows {
                let inner = c > 0 && c < cols && same(r, c - 1, r, c);
                if !inner {
                    shapes::bar(
                        &mut pm,
                        x as f32,
                        ys[r] as f32,
                        x as f32 + sf,
                        ys[r + 1] as f32 + sf,
                        id,
                    );
                }
            }
        }
        for (r, &y) in ys.iter().enumerate() {
            for c in 0..cols {
                let inner = r > 0 && r < rows && same(r - 1, c, r, c);
                if !inner {
                    shapes::bar(
                        &mut pm,
                        xs[c] as f32,
                        y as f32,
                        xs[c + 1] as f32 + sf,
                        y as f32 + sf,
                        id,
                    );
                }
            }
        }
    }
    Ok(pm)
}

/// White opaque pixmap.
fn white(w: u32, h: u32) -> Result<Pixmap, RenderError> {
    let mut pm = pixmap(w, h)?;
    pm.fill(tiny_skia::Color::WHITE);
    Ok(pm)
}

fn fill_black(pm: &mut Pixmap, x: u32, y: u32, w: u32, h: u32) {
    let pw = pm.width();
    for yy in y..(y + h).min(pm.height()) {
        for xx in x..(x + w).min(pw) {
            put(pm, (yy * pw + xx) as usize, 0, 255);
        }
    }
}

fn too_small(ctx: &mut Ctx<'_>, el: &Element, modules: u32, avail: u32) {
    ctx.issues.push(RenderIssue::ModuleWidth {
        element_id: el.id,
        dots: f64::from(avail) / f64::from(modules.max(1)),
    });
    ctx.issues.push(RenderIssue::EncodeFailed {
        element_id: el.id,
        message: format!("box too small: {modules} modules need at least {modules} dots"),
    });
}

/// Thickness of the ITF-14 bearer bars in modules; the GS1 General Specifications ask for at
/// least twice the narrow bar.
const ITF14_BEARER: u32 = 3;
/// Quiet zone inside the ITF-14 bearer frame, in modules (at least 10).
const ITF14_QUIET: u32 = 10;

fn barcode_layer(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &BarcodeProps,
    w: u32,
    h: u32,
) -> Result<Option<Pixmap>, RenderError> {
    let data = ctx.subst(&p.data);
    let modules = match codes::encode_1d(&data, p.symbology) {
        Ok(m) => m,
        Err(message) => {
            ctx.issues.push(RenderIssue::EncodeFailed {
                element_id: el.id,
                message,
            });
            return Ok(None);
        }
    };
    let encoded = codes::encoded_text(&data, p.symbology);
    ctx.issues.push(RenderIssue::CodeText {
        element_id: el.id,
        text: encoded.clone(),
    });
    // GS1-128 keeps its brackets in the human-readable line; the rest show what is encoded.
    let shown = if p.symbology == Symbology1d::Gs1128 {
        data
    } else {
        encoded
    };
    let n = modules.len() as u32;
    let text_px = ctx.px(p.text_size_pt);
    let th = match p.human_readable {
        HumanReadable::None => 0,
        _ => (text_px * 1.25).ceil().max(0.0) as u32,
    };
    let bar_h = h.saturating_sub(th);
    // ITF-14 is drawn inside a bearer-bar frame (ADR-0056): the frame keeps a slipping
    // scan line from reading a partial code, and the quiet zone lies inside it.
    let pad = if p.symbology == Symbology1d::Itf14 {
        ITF14_BEARER + ITF14_QUIET
    } else {
        0
    };
    let span = n + 2 * pad;
    let module = w / span.max(1);
    let bearer = (pad > 0).then_some(ITF14_BEARER * module);
    if module == 0 {
        too_small(ctx, el, span, w);
        return Ok(None);
    }
    ctx.issues.push(RenderIssue::ModuleWidth {
        element_id: el.id,
        dots: f64::from(module),
    });
    let frame_h = 2 * bearer.unwrap_or(0);
    if bar_h <= frame_h {
        let taken = match (th, bearer) {
            (0, _) => "bearer bars",
            (_, None) => "text",
            _ => "text and bearer bars",
        };
        ctx.issues.push(RenderIssue::EncodeFailed {
            element_id: el.id,
            message: format!(
                "box too low: with its {taken} the barcode needs more than {} dots of height, \
                 the box has {h}",
                th.saturating_add(frame_h)
            ),
        });
        return Ok(None);
    }
    let mut pm = white(w, h)?;
    let frame_x = (w - span * module) / 2;
    let x0 = frame_x + pad * module;
    ctx.issues.push(RenderIssue::CodeLayout {
        element_id: el.id,
        module_dots: module,
        slack_x_dots: frame_x,
        slack_y_dots: 0,
        quiet_modules: if bearer.is_some() { 0 } else { 10 },
    });
    let bar_y = if p.human_readable == HumanReadable::Above {
        th
    } else {
        0
    };
    let (inner_y, inner_h) = match bearer {
        Some(t) => {
            let fw = span * module;
            fill_black(&mut pm, frame_x, bar_y, fw, t);
            fill_black(&mut pm, frame_x, bar_y + bar_h - t, fw, t);
            fill_black(&mut pm, frame_x, bar_y, t, bar_h);
            fill_black(&mut pm, frame_x + fw - t, bar_y, t, bar_h);
            (bar_y + t, bar_h - 2 * t)
        }
        None => (bar_y, bar_h),
    };
    for (i, dark) in modules.iter().enumerate() {
        if *dark {
            fill_black(&mut pm, x0 + i as u32 * module, inner_y, module, inner_h);
        }
    }
    if th > 0 {
        let st = TextStyle {
            family: DEFAULT_FONT.to_owned(),
            size_px: text_px,
            max_px: ctx.px(MAX_FONT_PT),
            line_spacing: 1.0,
            letter_spacing_px: 0.0,
            bold: false,
            italic: false,
            underline: false,
            align: HAlign::Center,
            wrap: false,
        };
        let mut engine = lock(&ctx.renderer.text);
        let mut laid = engine.layout(&shown, &st, w as f32);
        let text_y = if p.human_readable == HumanReadable::Above {
            0
        } else {
            bar_h
        };
        let dy = text_y as i32 + ((th as f32 - laid.height) / 2.0).round() as i32;
        let mut cov = vec![0u8; (w * h) as usize];
        engine.draw(&mut laid, 0, dy, &mut cov, w, h);
        drop(engine);
        for (i, c) in cov.iter().enumerate() {
            if *c > 0 {
                let base = pm.data()[i * 4];
                put(&mut pm, i, base.min(255 - *c), 255);
            }
        }
    }
    Ok(Some(pm))
}

fn code2d_layer(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &Code2dProps,
    w: u32,
    h: u32,
) -> Result<Option<Pixmap>, RenderError> {
    let data = ctx.subst(&p.data);
    let m = match codes::encode_2d(&data, p.symbology, p.ecc) {
        Ok(m) => m,
        Err(message) => {
            ctx.issues.push(RenderIssue::EncodeFailed {
                element_id: el.id,
                message,
            });
            return Ok(None);
        }
    };
    if p.symbology.is_gs1() {
        // The decoder reads the element string: no brackets, GS between variable fields.
        if let Ok(text) = labely_core::gs1::element_string(&data, labely_core::gs1::GS) {
            ctx.issues.push(RenderIssue::CodeText {
                element_id: el.id,
                text,
            });
        }
    }
    let module = (w / m.width).min(h / m.height);
    if module == 0 {
        let (modules, avail) = if w * m.height < h * m.width {
            (m.width, w)
        } else {
            (m.height, h)
        };
        too_small(ctx, el, modules, avail);
        return Ok(None);
    }
    ctx.issues.push(RenderIssue::ModuleWidth {
        element_id: el.id,
        dots: f64::from(module),
    });
    let mut pm = white(w, h)?;
    let x0 = (w - m.width * module) / 2;
    let y0 = (h - m.height * module) / 2;
    ctx.issues.push(RenderIssue::CodeLayout {
        element_id: el.id,
        module_dots: module,
        slack_x_dots: x0,
        slack_y_dots: y0,
        quiet_modules: match p.symbology {
            Symbology2d::Qr | Symbology2d::Gs1Qr => 4,
            _ => 1,
        },
    });
    for y in 0..m.height {
        for x in 0..m.width {
            if m.get(x, y) {
                fill_black(&mut pm, x0 + x * module, y0 + y * module, module, module);
            }
        }
    }
    Ok(Some(pm))
}

fn image_layer(
    ctx: &mut Ctx<'_>,
    el: &Element,
    p: &ImageProps,
    w: u32,
    h: u32,
) -> Result<Option<Pixmap>, RenderError> {
    // The key may be a `{{column}}` binding filled per record (data.attach_images).
    let key = if p.asset.contains("{{") {
        ctx.subst(&p.asset)
    } else {
        p.asset.clone()
    };
    let img = match load_image(&ctx.renderer.images, ctx.doc, &key) {
        Ok(img) => img,
        Err(message) => {
            ctx.issues.push(RenderIssue::BadAsset {
                element_id: el.id,
                message,
            });
            return Ok(None);
        }
    };
    let img = match &p.crop {
        Some(c) if c.validate().is_ok() => {
            let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
            let x0 = (c.left * iw).floor() as u32;
            let y0 = (c.top * ih).floor() as u32;
            let x1 = ((c.right * iw).ceil() as u32).clamp(x0 + 1, img.width());
            let y1 = ((c.bottom * ih).ceil() as u32).clamp(y0 + 1, img.height());
            Arc::new(image::imageops::crop_imm(&*img, x0, y0, x1 - x0, y1 - y0).to_image())
        }
        _ => img,
    };
    let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
    let (fw, fh) = (f64::from(w), f64::from(h));
    let (dw, dh) = match p.fit {
        ImageFit::Stretch => (fw, fh),
        ImageFit::Contain => {
            let s = (fw / iw).min(fh / ih);
            (iw * s, ih * s)
        }
        ImageFit::Cover => {
            let s = (fw / iw).max(fh / ih);
            (iw * s, ih * s)
        }
    };
    let (dw, dh) = (
        dw.round().clamp(1.0, 65_536.0) as u32,
        dh.round().clamp(1.0, 65_536.0) as u32,
    );
    // The frame is centred on the scaled image: only what lies in it is computed, as `Cover`
    // may scale far past the frame.
    let (vw, vh) = (dw.min(w), dh.min(h));
    let (ox, oy) = ((w - vw) / 2, (h - vh) / 2);
    let window = resample::Window {
        x: (dw - vw) / 2,
        y: (dh - vh) / 2,
        width: vw,
        height: vh,
    };
    let lut = dither::adjust_lut(p.brightness, p.contrast, p.invert);
    let mut pm = pixmap(w, h)?;
    resample::triangle(&img, (dw, dh), window, |x, y, [r, g, b, a]| {
        let luma = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 + 500) / 1000;
        put(
            &mut pm,
            ((y + oy) * w + x + ox) as usize,
            lut[luma.min(255) as usize],
            a,
        );
    });
    Ok(Some(pm))
}

/// Decode the image asset `key`, or take it from `cache`. The decoding itself holds no lock.
fn load_image(
    cache: &Mutex<ImageCache>,
    doc: &Document,
    key: &str,
) -> Result<Arc<image::RgbaImage>, String> {
    let asset = doc
        .assets
        .get(key)
        .ok_or_else(|| format!("asset {key} not found"))?;
    let hash = Sha256::digest(asset.data_base64.as_bytes()).into();
    if let Some(img) = lock(cache).get(&hash) {
        return Ok(img);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(asset.data_base64.trim())
        .map_err(|e| format!("invalid base64: {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("cannot decode image: {e}"))?;
    if img.width() == 0 || img.height() == 0 {
        return Err("empty image".to_owned());
    }
    let img = Arc::new(img.into_rgba8());
    lock(cache).insert(hash, &img);
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use labely_core::document::Dither;

    #[test]
    fn mm_to_dots_rounds() {
        assert_eq!(mm_to_dots(50.0, 300), 591);
        assert_eq!(mm_to_dots(30.0, 300), 354);
        assert_eq!(mm_to_dots(50.0, 203), 400);
        assert_eq!(mm_to_dots(25.4, 203), 203);
        assert_eq!(mm_to_dots(0.0, 300), 0);
        assert!((pt_to_dots(72.0, 300) - 300.0).abs() < 1e-9);
    }

    #[test]
    fn png_is_one_bit() {
        let mut b = Bitmap1::new(9, 2);
        b.set(0, 0, true);
        let png = bitmap_to_png(&b).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let info = dec.info();
        assert_eq!((info.width, info.height), (9, 2));
        assert_eq!(info.bit_depth, png::BitDepth::One);
    }

    /// The page with every element flattened onto a page-sized layer of its own and every dot
    /// of that layer visited: what [`render_page`] must be equal to.
    fn straightforward(r: &LabelRenderer, doc: &Document, opts: &RenderOptions) -> Page {
        let (lw, lh) = (
            mm_to_dots(doc.label.width_mm, opts.dpi) as u32,
            mm_to_dots(doc.label.height_mm, opts.dpi) as u32,
        );
        let n = (lw * lh) as usize;
        let mut ctx = Ctx {
            renderer: r,
            doc,
            opts,
            dpi: opts.dpi,
            issues: Vec::new(),
        };
        let mut page = Page {
            bitmap: Bitmap1::new(lw, lh),
            red: Some(Bitmap1::new(lw, lh)),
            gray: vec![255; n],
        };
        for el in &doc.pages[0].elements {
            let mut own = None;
            let Some((drawn, conv)) = render_element(&mut ctx, &mut own, el, lw, lh).unwrap()
            else {
                continue;
            };
            let layer = match drawn {
                Drawn::OnPage => own.unwrap().pixmap().clone(),
                Drawn::At(pm, (x, y)) => {
                    let mut layer = pixmap(lw, lh).unwrap();
                    let paint = PixmapPaint::default();
                    let id = Transform::identity();
                    layer.draw_pixmap(x as i32, y as i32, pm.as_ref(), &paint, id, None);
                    layer
                }
            };
            let data = layer.data();
            let mut covered = vec![false; n];
            let mut value = vec![255u8; n];
            for i in 0..n {
                let (pg, a) = (u16::from(data[i * 4]), u16::from(data[i * 4 + 3]));
                if a == 0 {
                    continue;
                }
                let dst = u16::from(page.gray[i]);
                page.gray[i] = (pg + (dst * (255 - a) + 127) / 255).min(255) as u8;
                if a >= 128 {
                    covered[i] = true;
                    value[i] = ((u32::from(pg) * 255 + u32::from(a) / 2) / u32::from(a)) as u8;
                }
            }
            let (method, t) = match conv {
                Conv::Threshold => (Dither::Threshold, 128),
                Conv::Dither(m, t) => (m, t),
            };
            let (w, h) = (lw as usize, lh as usize);
            let black = dither::dither_masked(&value, Some(&covered), w, h, (0, 0), method, t);
            for i in (0..n).filter(|i| covered[*i]) {
                let (x, y) = ((i % w) as u32, (i / w) as u32);
                page.bitmap.set(x, y, black[i]);
                let red = el.color == InkColor::Red && black[i];
                page.red.as_mut().unwrap().set(x, y, red);
            }
        }
        page
    }

    /// The type and the properties of one element of every kind.
    fn kinds() -> Vec<serde_json::Value> {
        use serde_json::json;
        let mut out = vec![
            json!({"type": "text", "text": "Abc gj", "font_size_pt": 14.0}),
            json!({"type": "text", "text": "Inv", "font_size_pt": 12.0, "invert": true}),
            json!({"type": "rect", "stroke_mm": 0.7, "corner_radius_mm": 1.5}),
            json!({"type": "rect", "fill": true}),
            json!({"type": "ellipse", "stroke_mm": 0.4}),
            json!({"type": "line", "stroke_mm": 1.1}),
            json!({"type": "line", "stroke_mm": 0.3, "dash_mm": [1.0, 0.5]}),
            json!({"type": "icon", "icon": "fragile"}),
            json!({"type": "icon", "icon": "recycle", "invert": true}),
            json!({"type": "barcode", "data": "A1", "symbology": "code128"}),
            json!({"type": "code2d", "data": "A1", "symbology": "qr"}),
            json!({"type": "table", "column_widths": [1.0, 2.0], "row_heights": [1.0],
                "cells": [[{"text": "a"}, {"text": "b", "invert": true}]]}),
        ];
        for style in [
            "single",
            "double",
            "thick_thin",
            "dashed",
            "dotted",
            "corners",
            "ticket",
            "scallop",
        ] {
            out.push(json!({"type": "border", "style": style, "stroke_mm": 0.6}));
        }
        for dither in ["threshold", "floyd_steinberg", "atkinson", "bayer"] {
            out.push(json!({"type": "image", "asset": "a", "dither": dither}));
            out.push(json!({"type": "image", "asset": "a", "dither": dither, "invert": true, "fit": "cover"}));
        }
        out
    }

    /// A gradient that fades out to transparent.
    fn gradient() -> labely_core::document::Asset {
        let img = image::RgbaImage::from_fn(40, 30, |x, y| {
            image::Rgba([(x * 6) as u8, (y * 8) as u8, 90, (255 - x * 6) as u8])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        labely_core::document::Asset {
            mime: "image/png".into(),
            data_base64: base64::engine::general_purpose::STANDARD.encode(png.into_inner()),
        }
    }

    /// Overlapping, clipped, rotated, flipped, inverted and red elements come out as if each
    /// had been composed over the whole page.
    #[test]
    fn composing_the_covered_dots_equals_composing_the_page() {
        // Off every edge, across the corners, inside and past the page.
        let places = [
            (-6.0, -3.0),
            (3.3, 2.1),
            (12.7, 9.9),
            (24.0, -4.5),
            (25.1, 15.2),
            (-5.5, 14.8),
            (60.0, 5.0),
        ];
        let turns = [0.0, 33.0, 90.0, 180.0, 270.0, 359.5, 45.0];
        let r = LabelRenderer::new();
        let kinds = kinds();
        let mut inked = 0;
        for round in 0..14usize {
            let label = labely_core::LabelSpec {
                width_mm: 33.0,
                height_mm: 21.0,
                ..Default::default()
            };
            let mut doc = Document::new("t", label);
            doc.assets.insert("a".into(), Arc::new(gradient()));
            for (i, kind) in kinds.iter().enumerate() {
                let n = i + round;
                let (x, y) = places[(n * 3 + round / 7) % places.len()];
                let mut v = serde_json::json!({
                    "id": i + 1, "x_mm": x, "y_mm": y,
                    "width_mm": 11.0 + (n % 3) as f64 * 1.3,
                    "height_mm": 7.0 + (n % 4) as f64 * 0.9,
                    "rotation_deg": turns[(i + round * 2) % turns.len()],
                    "flip_h": n % 3 == 0, "flip_v": n % 5 == 0,
                    "color": if n % 4 == 1 { "red" } else { "black" },
                });
                for (name, value) in kind.as_object().unwrap() {
                    v[name] = value.clone();
                }
                // Another z-order each round, so that the last ones do not hide the rest.
                let at = if round % 2 == 0 {
                    doc.pages[0].elements.len()
                } else {
                    0
                };
                let el = serde_json::from_value(v).unwrap();
                doc.pages[0].elements.insert(at, el);
            }
            // Few enough at a time to leave gaps, and then all of them.
            for step in [5, 3, 1] {
                let mut part = doc.clone();
                let mut i = 0;
                part.pages[0].elements.retain(|_| {
                    i += 1;
                    (i + round) % step == 0
                });
                let opts = RenderOptions::at_dpi(203);
                let want = straightforward(&r, &part, &opts);
                let (got, gray) = r.render_with_gray(&part, &opts).unwrap();
                assert!(got.bitmap == want.bitmap, "bitmap, round {round}/{step}");
                assert!(gray.data == want.gray, "gray, round {round}/{step}");
                let red = part.pages[0]
                    .elements
                    .iter()
                    .any(|e| e.color == InkColor::Red);
                assert!(
                    got.red == want.red.filter(|_| red),
                    "red, round {round}/{step}"
                );
                inked += got
                    .bitmap
                    .data()
                    .iter()
                    .map(|b| b.count_ones())
                    .sum::<u32>();
            }
        }
        assert!(inked > 0);
    }

    /// Two documents may use one key for different images, and the cache must tell them apart.
    #[test]
    fn cached_images_are_told_apart_by_content() {
        let r = LabelRenderer::new();
        let doc = |level: u8| {
            let mut doc = Document::new("t", labely_core::LabelSpec::default());
            let mut asset = gradient();
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([level, level, level, 255]));
            let mut png = std::io::Cursor::new(Vec::new());
            img.write_to(&mut png, image::ImageFormat::Png).unwrap();
            asset.data_base64 = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
            doc.assets.insert("logo".into(), Arc::new(asset));
            doc
        };
        let (black, white) = (doc(0), doc(255));
        let load = |d: &Document| load_image(&r.images, d, "logo").unwrap();
        let first = load(&black);
        assert_eq!(first.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(load(&white).get_pixel(0, 0).0, [255; 4]);
        assert!(Arc::ptr_eq(&first, &load(&black)), "decoded once");
    }
}
