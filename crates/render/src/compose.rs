//! Composes element layers onto the page, dot by dot over the part each layer covers.

use labely_core::document::Dither;
use labely_core::raster::Bitmap1;
use tiny_skia::{
    FillRule, FilterQuality, Paint, Path, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

use crate::dither;

/// A rectangle of page dots, `x0..x1` × `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

impl Area {
    /// The part of `x0..x1` × `y0..y1` on a `w`×`h` page; `None` when it is off the page.
    fn clip(x0: i64, y0: i64, x1: i64, y1: i64, w: u32, h: u32) -> Option<Self> {
        let on = |v: i64, max: u32| v.clamp(0, i64::from(max)) as u32;
        let a = Self {
            x0: on(x0, w),
            y0: on(y0, h),
            x1: on(x1, w),
            y1: on(y1, h),
        };
        (a.x0 < a.x1 && a.y0 < a.y1).then_some(a)
    }

    fn union(self, o: Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
}

/// A page-sized layer for elements drawn through a transform. One is reused for every
/// element of a page: it remembers the area it was drawn on, and only that is composed and
/// cleared.
pub(crate) struct PageLayer {
    pm: Pixmap,
    drawn: Option<Area>,
}

impl PageLayer {
    pub fn new(pm: Pixmap) -> Self {
        Self { pm, drawn: None }
    }

    pub fn fill_path(&mut self, path: &Path, paint: &Paint<'_>, ts: Transform) {
        self.mark(path.bounds(), 0.0, ts);
        self.pm.fill_path(path, paint, FillRule::Winding, ts, None);
    }

    pub fn stroke_path(&mut self, path: &Path, paint: &Paint<'_>, st: &Stroke, ts: Transform) {
        self.mark(path.bounds(), st.width / 2.0 * st.miter_limit.max(1.0), ts);
        self.pm.stroke_path(path, paint, st, ts, None);
    }

    pub fn draw_pixmap(&mut self, src: &Pixmap, ts: Transform) {
        match Rect::from_xywh(0.0, 0.0, src.width() as f32, src.height() as f32) {
            Some(r) => self.mark(r, 0.0, ts),
            None => return,
        }
        let paint = PixmapPaint {
            quality: FilterQuality::Nearest,
            ..PixmapPaint::default()
        };
        self.pm.draw_pixmap(0, 0, src.as_ref(), &paint, ts, None);
    }

    /// Add `r`, grown by `grow` and placed by `ts`, to the drawn area. It may come out larger
    /// than what is drawn, never smaller.
    fn mark(&mut self, r: Rect, grow: f32, ts: Transform) {
        let (w, h) = (self.pm.width(), self.pm.height());
        let grow = f64::from(grow);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut largest = 0.0f64;
        for x in [f64::from(r.left()) - grow, f64::from(r.right()) + grow] {
            for y in [f64::from(r.top()) - grow, f64::from(r.bottom()) + grow] {
                for (i, (a, b, t)) in [(ts.sx, ts.kx, ts.tx), (ts.ky, ts.sy, ts.ty)]
                    .into_iter()
                    .enumerate()
                {
                    let (a, b, t) = (f64::from(a) * x, f64::from(b) * y, f64::from(t));
                    largest = largest.max(a.abs()).max(b.abs()).max(t.abs());
                    lo[i] = lo[i].min(a + b + t);
                    hi[i] = hi[i].max(a + b + t);
                }
            }
        }
        // tiny-skia computes in f32, so far from the origin it may be dots off.
        let slack = 2.0 + largest * 1e-5;
        let area = if slack.is_finite() {
            Area::clip(
                (lo[0] - slack).floor() as i64,
                (lo[1] - slack).floor() as i64,
                (hi[0] + slack).ceil() as i64,
                (hi[1] + slack).ceil() as i64,
                w,
                h,
            )
        } else {
            Area::clip(0, 0, i64::from(w), i64::from(h), w, h)
        };
        self.drawn = match (self.drawn, area) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        };
    }

    /// Make the layer transparent again.
    pub fn clear(&mut self) {
        let Some(a) = self.drawn.take() else { return };
        let stride = self.pm.width() as usize * 4;
        for row in self
            .pm
            .data_mut()
            .chunks_exact_mut(stride)
            .take(a.y1 as usize)
            .skip(a.y0 as usize)
        {
            row[a.x0 as usize * 4..a.x1 as usize * 4].fill(0);
        }
    }

    #[cfg(test)]
    pub fn pixmap(&self) -> &Pixmap {
        &self.pm
    }
}

/// How a layer becomes 1-bit.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Conv {
    Threshold,
    Dither(Dither, u8),
}

/// The page under construction.
pub(crate) struct Page {
    pub bitmap: Bitmap1,
    /// The red plane, when a visible element is red.
    pub red: Option<Bitmap1>,
    /// The 8-bit gray preview, row-major.
    pub gray: Vec<u8>,
}

impl Page {
    /// Compose what was drawn on `layer`; see [`Page::compose`].
    pub fn compose_layer(&mut self, layer: &PageLayer, is_red: bool, conv: Conv) -> (u64, u64) {
        match layer.drawn {
            Some(area) => self.compose(&layer.pm, (0, 0), area, is_red, conv),
            None => (0, 0),
        }
    }

    /// Compose `src` with its top-left corner on page dot `(x, y)`; see [`Page::compose`].
    pub fn compose_at(
        &mut self,
        src: &Pixmap,
        (x, y): (i64, i64),
        is_red: bool,
        conv: Conv,
    ) -> (u64, u64) {
        let (x1, y1) = (x + i64::from(src.width()), y + i64::from(src.height()));
        match Area::clip(x, y, x1, y1, self.bitmap.width(), self.bitmap.height()) {
            Some(area) => self.compose(src, (x, y), area, is_red, conv),
            None => (0, 0),
        }
    }

    /// Source-over the part of `src` in `area` onto the gray preview, and its 1-bit conversion
    /// onto the bitmap. On a page with a red plane the covered dots of a red layer print red
    /// where they are ink, and an upper layer of any colour replaces what lies below.
    /// Returns (covered dots, black dots among them).
    fn compose(
        &mut self,
        src: &Pixmap,
        (ox, oy): (i64, i64),
        area: Area,
        is_red: bool,
        conv: Conv,
    ) -> (u64, u64) {
        let Self { bitmap, red, gray } = self;
        let page_w = bitmap.width() as usize;
        let (mut n_cov, mut n_black) = (0u64, 0u64);
        let mut ink = |x: u32, y: u32, black: bool| {
            bitmap.set(x, y, black);
            if let Some(plane) = red.as_mut() {
                plane.set(x, y, is_red && black);
            }
            n_cov += 1;
            n_black += u64::from(black);
        };
        // Error diffusion needs the whole layer; a threshold is applied as the dots go by.
        let (method, threshold) = match conv {
            Conv::Threshold => (Dither::Threshold, 128),
            Conv::Dither(m, t) => (m, t),
        };
        let streamed = method == Dither::Threshold;
        let (w, h) = ((area.x1 - area.x0) as usize, (area.y1 - area.y0) as usize);
        let n = if streamed { 0 } else { w * h };
        let mut covered = vec![false; n];
        let mut value = vec![255u8; n];

        let sx = (i64::from(area.x0) - ox) as usize;
        let sy = (i64::from(area.y0) - oy) as usize;
        let src_rows = src.data().chunks_exact(src.width() as usize * 4).skip(sy);
        let gray_rows = gray.chunks_exact_mut(page_w).skip(area.y0 as usize);
        for (row, (from, to)) in src_rows.zip(gray_rows).take(h).enumerate() {
            let from = from.as_chunks::<4>().0.iter().skip(sx);
            let to = to.iter_mut().skip(area.x0 as usize);
            for (col, (px, dst)) in from.zip(to).take(w).enumerate() {
                let (pg, a) = (u16::from(px[0]), u16::from(px[3]));
                if a == 0 {
                    continue;
                }
                *dst = (pg + (u16::from(*dst) * (255 - a) + 127) / 255).min(255) as u8;
                if a < 128 {
                    continue;
                }
                let v = ((u32::from(pg) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
                if streamed {
                    ink(area.x0 + col as u32, area.y0 + row as u32, v < threshold);
                } else {
                    covered[row * w + col] = true;
                    value[row * w + col] = v;
                }
            }
        }
        if !streamed {
            let origin = (area.x0 as usize, area.y0 as usize);
            let black =
                dither::dither_masked(&value, Some(&covered), w, h, origin, method, threshold);
            for (i, _) in covered.iter().enumerate().filter(|(_, c)| **c) {
                ink(area.x0 + (i % w) as u32, area.y0 + (i / w) as u32, black[i]);
            }
        }
        (n_cov, n_black)
    }
}
