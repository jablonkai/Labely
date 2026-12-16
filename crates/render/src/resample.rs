//! Triangle-filter resampling of a part of the scaled image.
//!
//! The dots are those of `image::imageops::resize` with `FilterType::Triangle`, which computes
//! the whole scaled image and a float copy as wide as the source and as high as the result.
//! Here one source row of floats is held at a time, and only the window is computed.

use image::RgbaImage;

/// The part of the scaled image to compute, in its dots.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Scale `img` to `size` and call `dot(x, y, rgba)` for every dot of `window`, with `x` and
/// `y` counted from the window's corner. The window must lie inside `size`.
pub(crate) fn triangle(
    img: &RgbaImage,
    size: (u32, u32),
    window: Window,
    mut dot: impl FnMut(u32, u32, [u8; 4]),
) {
    if img.dimensions() == size {
        for y in 0..window.height {
            for x in 0..window.width {
                dot(x, y, img.get_pixel(window.x + x, window.y + y).0);
            }
        }
        return;
    }
    let (iw, ih) = img.dimensions();
    let columns: Vec<Weights> = (0..window.width)
        .map(|x| Weights::new(window.x + x, iw, size.0))
        .collect();
    // The source columns the window needs.
    let first = columns.iter().map(|c| c.start).min().unwrap_or(0);
    let last = columns.iter().map(Weights::end).max().unwrap_or(0);
    let mut row = vec![[0f32; 4]; last.saturating_sub(first) as usize];
    for y in 0..window.height {
        let rows = Weights::new(window.y + y, ih, size.1);
        row.fill([0.0; 4]);
        for (sy, w) in (rows.start..).zip(&rows.weights) {
            for (sx, sum) in (first..).zip(row.iter_mut()) {
                add(sum, img.get_pixel(sx, sy).0.map(f32::from), *w);
            }
        }
        for (x, column) in (0..).zip(&columns) {
            let mut sum = [0.0; 4];
            let from = (column.start - first) as usize;
            for (px, w) in row[from..].iter().zip(&column.weights) {
                add(&mut sum, *px, *w);
            }
            dot(x, y, sum.map(|v| v.clamp(0.0, 255.0).round() as u8));
        }
    }
}

fn add(sum: &mut [f32; 4], px: [f32; 4], w: f32) {
    for (s, v) in sum.iter_mut().zip(px) {
        *s += v * w;
    }
}

/// The source dots that make up one dot of the result along an axis, and their shares.
struct Weights {
    start: u32,
    weights: Vec<f32>,
}

impl Weights {
    /// For dot `at` of an axis scaled from `from` to `to` dots.
    fn new(at: u32, from: u32, to: u32) -> Self {
        let ratio = from as f32 / to as f32;
        let support = ratio.max(1.0);
        let centre = (at as f32 + 0.5) * ratio;
        let start = ((centre - support).floor() as i64).clamp(0, i64::from(from) - 1);
        let end = ((centre + support).ceil() as i64).clamp(start + 1, i64::from(from));
        let centre = centre - 0.5;
        let mut weights: Vec<f32> = (start..end)
            .map(|i| (1.0 - ((i as f32 - centre) / support).abs()).max(0.0))
            .collect();
        let sum: f32 = weights.iter().sum();
        for w in &mut weights {
            *w /= sum;
        }
        Self {
            start: start as u32,
            weights,
        }
    }

    fn end(&self) -> u32 {
        self.start + self.weights.len() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_has_the_dots_of_the_whole_resize() {
        let img = RgbaImage::from_fn(37, 23, |x, y| {
            let v = x * 71 + y * 113 + x * y * 7;
            image::Rgba([v, v / 3, v / 7, 255 - v % 90].map(|c| (c % 256) as u8))
        });
        // Up, down, mixed, one dot and the same size.
        for (w, h) in [(144, 208), (11, 5), (90, 7), (1, 1), (37, 23)] {
            let whole = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
            let window = Window {
                x: w / 4,
                y: h / 3,
                width: w - w / 2,
                height: h - h / 2,
            };
            let mut dots = 0;
            triangle(&img, (w, h), window, |x, y, px| {
                assert_eq!(
                    px,
                    whole.get_pixel(window.x + x, window.y + y).0,
                    "{w}×{h}: {x}, {y}"
                );
                dots += 1;
            });
            assert_eq!(dots, window.width * window.height);
        }
    }
}
