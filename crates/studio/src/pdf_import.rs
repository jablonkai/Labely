//! Import a PDF page as an image element (ADR-0053): pick the page, drag a crop on its
//! preview, import. The engine does the work: `pdf.page` for the preview and
//! `element.add_pdf_page` for the import.

use base64::Engine as _;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::{icons, theme};

/// Longest side of the preview the dialog asks the engine for, pixels.
const PREVIEW_PX: u32 = 900;
/// Smallest crop side, as a fraction of the page.
const MIN_CROP: f64 = 0.01;

/// State of the import dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfForm {
    pub path: String,
    pub pages: usize,
    /// 1-based.
    pub page: usize,
    /// Size of the page shown, mm.
    pub page_mm: (f64, f64),
    /// Left, top, right and bottom edge of the crop, as fractions of the page.
    pub crop: [f64; 4],
    /// Where the crop drag on the preview started, as fractions of the page.
    drag_from: Option<[f64; 2]>,
}

impl PdfForm {
    fn whole_page(&self) -> bool {
        self.crop == [0.0, 0.0, 1.0, 1.0]
    }

    /// Params of `element.add_pdf_page`.
    pub fn params(&self) -> serde_json::Value {
        let mut p = json!({"path": self.path, "page": self.page});
        if !self.whole_page() {
            let [left, top, right, bottom] = self.crop;
            p["crop"] = json!({"left": left, "top": top, "right": right, "bottom": bottom});
        }
        p
    }
}

/// The preview of one page, kept while the dialog shows it.
pub struct Preview {
    path: String,
    page: usize,
    texture: Option<egui::TextureHandle>,
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preview")
            .field("path", &self.path)
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

/// Read `path` and open the dialog on its first page; a file that cannot be read is
/// reported in the status bar.
pub fn open(app: &mut LabelyApp, path: &std::path::Path) {
    let path = path.display().to_string();
    let env = app.run_reporting("pdf.page", json!({"path": path, "max_px": 0}));
    let Some(r) = env.result.filter(|_| env.ok) else {
        return;
    };
    app.ui.dialog = Some(Dialog::PdfImport(PdfForm {
        path,
        pages: r["pages"].as_u64().unwrap_or(1) as usize,
        page: 1,
        page_mm: page_mm(&r),
        crop: [0.0, 0.0, 1.0, 1.0],
        drag_from: None,
    }));
}

fn page_mm(r: &serde_json::Value) -> (f64, f64) {
    (
        r["page_width_mm"].as_f64().unwrap_or(0.0),
        r["page_height_mm"].as_f64().unwrap_or(0.0),
    )
}

/// The texture of the form's page, rendered when the page changes.
fn preview(
    app: &mut LabelyApp,
    ctx: &egui::Context,
    f: &mut PdfForm,
) -> Option<egui::TextureHandle> {
    if let Some(p) = &app.pdf_preview
        && p.path == f.path
        && p.page == f.page
    {
        return p.texture.clone();
    }
    let env = app.run_reporting(
        "pdf.page",
        json!({"path": f.path, "page": f.page, "max_px": PREVIEW_PX}),
    );
    let texture = env.result.filter(|_| env.ok).and_then(|r| {
        f.page_mm = page_mm(&r);
        let png = base64::engine::general_purpose::STANDARD
            .decode(r["png_base64"].as_str()?)
            .ok()?;
        let image = eframe::icon_data::from_png_bytes(&png).ok()?;
        let size = [image.width as usize, image.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
        Some(ctx.load_texture("pdf-page", image, egui::TextureOptions::LINEAR))
    });
    app.pdf_preview = Some(Preview {
        path: f.path.clone(),
        page: f.page,
        texture: texture.clone(),
    });
    texture
}

/// The page with the crop on it; dragging draws a new crop.
fn page_view(ui: &mut Ui, f: &mut PdfForm, texture: Option<&egui::TextureHandle>) {
    let area = vec2(ui.available_width(), 380.0);
    let aspect = if f.page_mm.1 > 0.0 {
        (f.page_mm.0 / f.page_mm.1) as f32
    } else {
        1.0
    };
    let size = if area.x / area.y > aspect {
        vec2(area.y * aspect, area.y)
    } else {
        vec2(area.x, area.x / aspect)
    };
    ui.vertical_centered(|ui| {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let at = |p: Pos2| {
            [
                f64::from(((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0)),
                f64::from(((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0)),
            ]
        };
        if resp.drag_started() {
            f.drag_from = resp.interact_pointer_pos().map(at);
        }
        if resp.dragged()
            && let (Some(a), Some(b)) = (f.drag_from, resp.interact_pointer_pos().map(at))
            && (a[0] - b[0]).abs() >= MIN_CROP
            && (a[1] - b[1]).abs() >= MIN_CROP
        {
            f.crop = [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ];
        }
        if resp.drag_stopped() {
            f.drag_from = None;
        }

        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::WHITE);
        if let Some(t) = texture {
            egui::Image::new(t).paint_at(ui, rect);
        }
        let [l, t, r, b] = f.crop.map(|v| v as f32);
        let crop = Rect::from_min_max(
            rect.min + vec2(l * rect.width(), t * rect.height()),
            rect.min + vec2(r * rect.width(), b * rect.height()),
        );
        let shade = Color32::from_black_alpha(110);
        for part in [
            Rect::from_min_max(rect.min, Pos2::new(rect.right(), crop.top())),
            Rect::from_min_max(Pos2::new(rect.left(), crop.bottom()), rect.max),
            Rect::from_min_max(
                Pos2::new(rect.left(), crop.top()),
                Pos2::new(crop.left(), crop.bottom()),
            ),
            Rect::from_min_max(
                Pos2::new(crop.right(), crop.top()),
                Pos2::new(rect.right(), crop.bottom()),
            ),
        ] {
            p.rect_filled(part, 0.0, shade);
        }
        p.rect_stroke(
            crop,
            0.0,
            Stroke::new(1.5, theme::pal().primary),
            StrokeKind::Inside,
        );
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, theme::pal().border),
            StrokeKind::Outside,
        );
    });
}

/// The four crop edges as percentages, as in the image inspector.
fn crop_fields(app: &LabelyApp, ui: &mut Ui, f: &mut PdfForm) {
    let [l, t, r, b] = f.crop;
    let mut v = [l * 100.0, (1.0 - r) * 100.0, t * 100.0, (1.0 - b) * 100.0];
    let mut changed = false;
    egui::Grid::new("pdf-crop").num_columns(4).show(ui, |ui| {
        for (i, key) in ["crop-left", "crop-right", "crop-top", "crop-bottom"]
            .into_iter()
            .enumerate()
        {
            let label = ui.label(app.i18n.t(key)).id;
            // The opposite edge; keep at least 1% of the page.
            let max = (99.0 - v[i ^ 1]).max(0.0);
            changed |= ui
                .add(
                    egui::DragValue::new(&mut v[i])
                        .range(0.0..=max)
                        .suffix(" %")
                        .max_decimals(0),
                )
                .labelled_by(label)
                .changed();
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
    if changed {
        f.crop = [
            v[0] / 100.0,
            v[2] / 100.0,
            1.0 - v[1] / 100.0,
            1.0 - v[3] / 100.0,
        ];
    }
}

/// The dialog; returns true when it closes.
pub fn show(app: &mut LabelyApp, ui: &mut Ui, f: &mut PdfForm) -> bool {
    ui.set_width(520.0);
    let title = app.i18n.t("pdf-title");
    let mut close = crate::dialogs::dialog_header(app, ui, &title);
    let texture = preview(app, ui.ctx(), f);

    if f.pages > 1 {
        ui.horizontal(|ui| {
            let prev = ui.add_enabled(
                f.page > 1,
                egui::Button::new("‹").min_size(vec2(32.0, 28.0)),
            );
            if prev.on_hover_text(app.i18n.t("pdf-prev")).clicked() {
                f.page -= 1;
            }
            ui.label(app.i18n.t_args(
                "pdf-page-of",
                &[
                    ("page", Arg::Num(f.page as f64)),
                    ("pages", Arg::Num(f.pages as f64)),
                ],
            ));
            let next = ui.add_enabled(
                f.page < f.pages,
                egui::Button::new("›").min_size(vec2(32.0, 28.0)),
            );
            if next.on_hover_text(app.i18n.t("pdf-next")).clicked() {
                f.page += 1;
            }
        });
        ui.add_space(6.0);
    }
    page_view(ui, f, texture.as_ref());
    ui.add_space(6.0);
    ui.label(
        RichText::new(app.i18n.t("pdf-crop-hint"))
            .size(12.0)
            .color(theme::pal().muted),
    );
    ui.add_space(6.0);
    crop_fields(app, ui, f);
    ui.horizontal(|ui| {
        let [l, t, r, b] = f.crop;
        ui.label(app.i18n.t_args(
            "pdf-selection",
            &[
                ("width", Arg::Str(&format!("{:.0}", f.page_mm.0 * (r - l)))),
                ("height", Arg::Str(&format!("{:.0}", f.page_mm.1 * (b - t)))),
            ],
        ));
        if ui
            .add_enabled(
                !f.whole_page(),
                egui::Button::new(app.i18n.t("action-reset-crop")),
            )
            .clicked()
        {
            f.crop = [0.0, 0.0, 1.0, 1.0];
        }
    });
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        theme::trailing(ui, |ui| {
            let go = icons::text_button(
                ui,
                "image",
                &app.i18n.t("pdf-import"),
                Some(theme::pal().primary),
                Color32::WHITE,
                None,
            );
            if go.clicked() && crate::menu::add(app, "element.add_pdf_page", f.params()) {
                close = true;
            }
            if ui
                .add(egui::Button::new(app.i18n.t("action-cancel")).min_size(vec2(0.0, 32.0)))
                .clicked()
            {
                close = true;
            }
        });
    });
    if close {
        app.pdf_preview = None;
    }
    close
}
