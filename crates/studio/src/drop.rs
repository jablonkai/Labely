//! Files dropped on the window (issue #224): an image becomes an image element where it was
//! dropped, a document opens, a data file is attached. A hint shows while a file hovers.
//!
//! The files go to the engine by path, as File → Open… passes them, so the session's file
//! policy applies (ADR-0012).

use std::path::{Path, PathBuf};

use labely_i18n::Arg;
use serde_json::json;

use crate::app::LabelyApp;
use crate::menu;

/// Images `element.add_image` reads.
const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "webp"];

/// Later images of one drop land this far (mm) right and down of the one before.
const STEP_MM: f64 = 3.0;

/// What a dropped file becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    /// A document: File → Open….
    Open,
    /// A page of it goes onto the label in the editor (ADR-0053).
    Pdf,
    /// Data: the `data.attach_*` command that reads it.
    Data(&'static str),
    Unsupported,
}

/// The kind of a file, by its extension.
pub fn kind(path: &Path) -> Kind {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let ext = ext.as_str();
    if IMAGE_EXTS.contains(&ext) {
        Kind::Image
    } else if ext == "pdf" {
        Kind::Pdf
    } else if menu::OPEN_EXTS.contains(&ext) {
        Kind::Open
    } else {
        match ext {
            "csv" | "tsv" => Kind::Data("data.attach_csv"),
            "xlsx" | "xlsm" | "xls" | "ods" => Kind::Data("data.attach_xlsx"),
            "vcf" | "vcard" => Kind::Data("data.attach_vcard"),
            _ => Kind::Unsupported,
        }
    }
}

/// The status message that refuses a file of this kind now; `None` when it can be used. The
/// drop and its hint both ask here, so the hint never promises what the drop refuses.
fn refusal(app: &LabelyApp, kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Unsupported => Some("status-drop-unsupported"),
        // Not onto a label behind the home tab or opened for printing (ADR-0058).
        Kind::Image | Kind::Pdf | Kind::Data(_) if !app.can_edit_active() => {
            Some("status-drop-needs-editor")
        }
        Kind::Image | Kind::Open | Kind::Pdf | Kind::Data(_) => None,
    }
}

/// Whether `path` cannot be used now; the status bar then says why.
pub(crate) fn refused(app: &mut LabelyApp, path: &Path) -> bool {
    let Some(key) = refusal(app, kind(path)) else {
        return false;
    };
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into(),
    );
    let text = app.i18n.t_args(key, &[("name", Arg::Str(&name))]);
    app.set_status(text, true);
    true
}

/// Handle the files dropped this frame. Every image is added (each a step further on); of
/// documents and data files only the first usable one is used, since one opens or attaches
/// over the next. Nothing happens while a dialog is open.
pub fn handle(app: &mut LabelyApp, ctx: &egui::Context) {
    if app.ui.dialog.is_some() || ctx.input(|i| i.raw.dropped_files.is_empty()) {
        return;
    }
    let (files, pointer) = ctx.input(|i| {
        let files: Vec<PathBuf> = i
            .raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        (files, i.pointer.latest_pos())
    });
    drop_files(app, &files, pointer);
}

/// Use dropped `files`; `pointer` is where they were dropped, in screen points.
pub fn drop_files(app: &mut LabelyApp, files: &[PathBuf], pointer: Option<egui::Pos2>) {
    let mut at = drop_point(app, pointer);
    let mut opened = false;
    let mut attached = false;
    for path in files {
        match kind(path) {
            Kind::Open | Kind::Pdf if opened => {}
            Kind::Data(_) if attached => {}
            _ if refused(app, path) => {}
            Kind::Image => {
                if let Some((x, y)) = at {
                    add_image(app, path, x, y);
                    at = Some((x + STEP_MM, y + STEP_MM));
                }
            }
            Kind::Open | Kind::Pdf => {
                opened = true;
                menu::open_document(app, path);
                at = drop_point(app, None);
            }
            Kind::Data(id) => {
                attached = true;
                menu::attach_data(app, id, path.clone(), None, true);
            }
            Kind::Unsupported => {}
        }
    }
}

/// Where a dropped image is centred, in label mm: under the pointer when that is on the
/// label, else the middle of the label (the pointer is not always known during a drop).
fn drop_point(app: &LabelyApp, pointer: Option<egui::Pos2>) -> Option<(f64, f64)> {
    let doc = app.session.doc(None)?;
    let (w, h) = (doc.label.width_mm, doc.label.height_mm);
    let under = pointer
        .zip(app.ui.last_view)
        .map(|(p, view)| view.to_mm(p))
        .filter(|&(x, y)| (0.0..=w).contains(&x) && (0.0..=h).contains(&y));
    Some(under.unwrap_or((w / 2.0, h / 2.0)))
}

/// Add the image at `path` centred on `(x, y)` mm, sized like Insert → Image….
fn add_image(app: &mut LabelyApp, path: &Path, x: f64, y: f64) {
    let id = "element.add_image";
    let Some(mut p) = menu::add_defaults(app, id) else {
        return;
    };
    let w = p["width_mm"].as_f64().unwrap_or(0.0);
    let h = p["height_mm"].as_f64().unwrap_or(0.0);
    p["x_mm"] = json!(((x - w / 2.0) * 10.0).round() / 10.0);
    p["y_mm"] = json!(((y - h / 2.0) * 10.0).round() / 10.0);
    p["path"] = json!(path);
    menu::add(app, id, p);
}

/// While files hover over the window, dim it and say what a drop will do: with several
/// files, what the first usable one does.
pub fn hint(app: &LabelyApp, ctx: &egui::Context) {
    if app.ui.dialog.is_some() {
        return;
    }
    let hovered = ctx.input(|i| i.raw.hovered_files.clone());
    if hovered.is_empty() {
        return;
    }
    // Some platforms give only a MIME type while hovering.
    let usable = hovered
        .iter()
        .map(|f| match &f.path {
            Some(p) => kind(p),
            None if f.mime.starts_with("image/") => Kind::Image,
            None if f.mime == "application/pdf" => Kind::Pdf,
            None => Kind::Open,
        })
        .find(|&k| refusal(app, k).is_none());
    let key = match usable {
        Some(Kind::Image) => "drop-hint-image",
        Some(Kind::Open | Kind::Pdf) => "drop-hint-open",
        Some(Kind::Data(_)) => "drop-hint-data",
        Some(Kind::Unsupported) | None => "drop-hint-unsupported",
    };
    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop-dim"));
    ctx.layer_painter(layer)
        .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(90));
    egui::Area::new(egui::Id::unique("file-drop-hint"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(20, 14))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(app.i18n.t(key)).size(16.0).strong());
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind(Path::new("/a/logo.PNG")), Kind::Image);
        assert_eq!(kind(Path::new("photo.jpeg")), Kind::Image);
        assert_eq!(kind(Path::new("x.labely")), Kind::Open);
        assert_eq!(kind(Path::new("x.zpl")), Kind::Open);
        assert_eq!(kind(Path::new("x.PDF")), Kind::Pdf);
        assert_eq!(kind(Path::new("x.csv")), Kind::Data("data.attach_csv"));
        assert_eq!(kind(Path::new("x.ods")), Kind::Data("data.attach_xlsx"));
        assert_eq!(kind(Path::new("x.vcf")), Kind::Data("data.attach_vcard"));
        assert_eq!(kind(Path::new("x.svg")), Kind::Unsupported);
        assert_eq!(kind(Path::new("noext")), Kind::Unsupported);
    }
}
