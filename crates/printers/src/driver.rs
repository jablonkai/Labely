//! Driver trait and shared raster preparation.

use labely_core::document::MediaType;
use labely_core::services::{
    DeviceError, DeviceSettings, DeviceStatus, JobControl, PrintReport, PrintRequest,
};
use labely_core::{Bitmap1, Gray4};

use crate::registry::Model;

/// Identity learned at connect time.
#[derive(Debug, Clone)]
pub struct Identity {
    pub name: String,
    pub model: Option<Model>,
    /// Protocol generation (driver specific).
    pub protocol: Option<u8>,
    pub firmware: Option<String>,
    pub hardware: Option<String>,
    pub serial: Option<String>,
}

/// A printer driver bound to one connection.
pub trait Driver: Send {
    fn connect(&mut self) -> Result<Identity, DeviceError>;
    fn status(&mut self) -> Result<DeviceStatus, DeviceError>;
    /// Print `job`, reporting progress to `control`. Once `control` is cancelled the driver
    /// stops at the next page boundary, or at once while it waits for a busy printer, leaves
    /// the printer idle and returns [`DeviceError::Cancelled`].
    fn print(
        &mut self,
        job: &PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError>;
    /// Calibrate the label sensor for `media`.
    fn calibrate(&mut self, media: MediaType) -> Result<(), DeviceError> {
        let _ = media;
        Err(DeviceError::Unavailable(
            "this printer does not support calibration".into(),
        ))
    }
    /// Read the settings the driver knows; unknown ones are `None`.
    fn settings(&mut self) -> Result<DeviceSettings, DeviceError> {
        Ok(DeviceSettings::default())
    }
    /// Apply the `Some` fields of `patch`.
    fn set_settings(&mut self, patch: &DeviceSettings) -> Result<(), DeviceError> {
        let _ = patch;
        Err(DeviceError::Unavailable(
            "this printer has no settings that Labely can change".into(),
        ))
    }
    fn close(&mut self);
}

/// Fit a label bitmap to the model's head (docs/protocol.md §7.1): make the width a multiple
/// of 8 that fits the head, cropping symmetrically if the label is wider than the head.
///
/// The bitmap is never turned. A document's width is the side across the printhead for every
/// model, so image row `y` is printer row `y` and column 0 is the first dot of the row.
/// `print_direction: left` only says that the vendor app designs the label lying on its side;
/// it does not change what is sent.
pub fn prepare_for_head(bitmap: &Bitmap1, model: &Model) -> Bitmap1 {
    let w = bitmap.width();
    let head = model.head_dots;
    let padded = w.div_ceil(8) * 8;
    if padded <= head {
        return bitmap.pad_to_width(padded, 0);
    }
    let target = (head / 8) * 8;
    let crop = w.saturating_sub(target);
    let left = crop / 2;
    let mut out = Bitmap1::new(target, bitmap.height());
    for y in 0..bitmap.height() {
        for x in 0..target {
            if bitmap.get(x + left, y) {
                out.set(x, y, true);
            }
        }
    }
    out
}

/// As [`prepare_for_head`], for a gray map.
pub fn prepare_gray_for_head(gray: &Gray4, model: &Model) -> Gray4 {
    let w = gray.width();
    let padded = w.div_ceil(8) * 8;
    let (target, left) = if padded <= model.head_dots {
        (padded, 0)
    } else {
        let target = (model.head_dots / 8) * 8;
        (target, w.saturating_sub(target) / 2)
    };
    let mut out = Gray4::new(target, gray.height());
    for y in 0..gray.height() {
        for x in 0..target {
            out.set(x, y, gray.get(x + left, y));
        }
    }
    out
}

/// The dots of `a` and `b` on one bitmap of `a`'s size.
pub(crate) fn union(a: &Bitmap1, b: &Bitmap1) -> Bitmap1 {
    let mut out = a.clone();
    for y in 0..a.height().min(b.height()) {
        for x in 0..a.width().min(b.width()) {
            if b.get(x, y) {
                out.set(x, y, true);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{PrintDirection, Registry};

    /// The dots of `b`, row by row.
    fn dots(b: &Bitmap1) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for y in 0..b.height() {
            for x in 0..b.width() {
                if b.get(x, y) {
                    out.push((x, y));
                }
            }
        }
        out
    }

    /// An "L" with no symmetry: a quarter turn, a half turn or a mirror all move its dots.
    fn asymmetric(width: u32, height: u32) -> Bitmap1 {
        let mut b = Bitmap1::new(width, height);
        for (x, y) in [(0, 0), (1, 0), (2, 0), (0, 1), (0, 2), (0, 3), (5, 7)] {
            b.set(x, y, true);
        }
        b
    }

    const L_DOTS: [(u32, u32); 7] = [(0, 0), (1, 0), (2, 0), (0, 1), (0, 2), (0, 3), (5, 7)];

    #[test]
    fn left_model_keeps_the_label_orientation() {
        // A 12 × 40 mm D11 label at 203 dpi: the 96-dot side is across the head (issue #89).
        let m = Registry::builtin().by_id("niimbot.d11").unwrap();
        assert_eq!(m.print_direction, PrintDirection::Left);
        assert_eq!(m.head_dots, 96);
        let p = prepare_for_head(&asymmetric(96, 320), m);
        assert_eq!((p.width(), p.height()), (96, 320));
        let mut expected = L_DOTS.to_vec();
        expected.sort_by_key(|&(x, y)| (y, x));
        assert_eq!(dots(&p), expected, "row y is printer row y, column 0 first");
    }

    #[test]
    fn left_model_crops_a_too_wide_label_on_its_width() {
        // 15 mm = 120 dots on the 96-dot head: 12 dots go on each side, no row is lost.
        let m = Registry::builtin().by_id("niimbot.d11").unwrap();
        let mut b = Bitmap1::new(120, 320);
        b.set(11, 0, true);
        b.set(12, 1, true);
        b.set(107, 318, true);
        b.set(108, 319, true);
        let p = prepare_for_head(&b, m);
        assert_eq!((p.width(), p.height()), (96, 320));
        assert_eq!(dots(&p), vec![(0, 1), (95, 318)]);
    }

    #[test]
    fn left_model_gray_keeps_the_label_orientation() {
        let m = Registry::builtin().by_id("niimbot.d11").unwrap();
        let mut g = Gray4::new(96, 320);
        g.set(2, 0, 9);
        g.set(0, 3, 5);
        let p = prepare_gray_for_head(&g, m);
        assert_eq!((p.width(), p.height()), (96, 320));
        assert_eq!((p.get(2, 0), p.get(0, 3)), (9, 5));
        assert_eq!((p.get(0, 2), p.get(3, 0), p.get(92, 2)), (0, 0, 0));
    }

    #[test]
    fn top_model_keeps_the_label_orientation() {
        let m = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
        assert_eq!(m.print_direction, PrintDirection::Top);
        let label = asymmetric(96, 320);
        let p = prepare_for_head(&label, m);
        assert_eq!(p, label);
    }

    #[test]
    fn every_left_model_is_sent_like_a_top_model() {
        let label = asymmetric(64, 100);
        let mut seen = 0;
        for m in Registry::builtin().models() {
            if m.print_direction != PrintDirection::Left || m.head_dots < 64 {
                continue;
            }
            seen += 1;
            assert_eq!(prepare_for_head(&label, m), label, "{}", m.id);
        }
        assert!(seen > 0);
    }

    #[test]
    fn gray_is_fitted_like_a_bitmap() {
        let m = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
        let mut g = Gray4::new(591, 4);
        g.set(3, 0, 9);
        let p = prepare_gray_for_head(&g, m);
        assert_eq!((p.width(), p.get(0, 0)), (584, 9));
        assert_eq!(prepare_gray_for_head(&Gray4::new(355, 5), m).width(), 360);
    }

    #[test]
    fn b21_pro_50mm_crops_to_584() {
        let m = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
        let mut b = Bitmap1::new(591, 10);
        b.set(3, 0, true);
        b.set(4, 0, true);
        let p = prepare_for_head(&b, m);
        assert_eq!(p.width(), 584);
        assert!(p.get(0, 0), "dot 3 lands at 0 after cropping 3 on the left");
    }

    #[test]
    fn narrow_label_pads_to_multiple_of_8() {
        let m = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
        let p = prepare_for_head(&Bitmap1::new(355, 5), m);
        assert_eq!(p.width(), 360);
    }
}
