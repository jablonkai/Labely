//! Import a PDF page as an image element (ADR-0053): pick the page, drag a crop on its
//! preview, import. The engine does the work: `pdf.page` for the preview and
//! `element.add_pdf_page` for the import. Both read and draw the page, which can take long,
//! so they run off the UI thread (`work.rs`).

use std::path::Path;

use base64::Engine as _;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use labely_core::Session;
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::work::{self, Kind};
use crate::{icons, theme};

/// Longest side of the preview the dialog asks the engine for, pixels.
const PREVIEW_PX: u32 = 900;
/// Smallest crop side, as a fraction of the page.
const MIN_CROP: f64 = 0.01;

/// State of the import dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfForm {
    /// The label the page goes onto.
    pub doc_id: String,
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
    /// The import this dialog started, in `LabelyApp::work`.
    job: Option<u64>,
}

impl PdfForm {
    fn whole_page(&self) -> bool {
        self.crop == [0.0, 0.0, 1.0, 1.0]
    }

    /// Params of `element.add_pdf_page`.
    pub fn params(&self) -> serde_json::Value {
        let mut p = json!({"doc_id": self.doc_id, "path": self.path, "page": self.page});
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
    page_mm: (f64, f64),
    /// What the worker drew; it becomes the texture in the next frame.
    image: Option<egui::ColorImage>,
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

/// Read `path` and open the dialog on its first page for the label in front, in a later
/// frame; a file that cannot be read is reported in the status bar. A PDF opened before this
/// one is read or its dialog is closed has its turn first.
pub fn open(app: &mut LabelyApp, path: &Path) {
    let Some(doc_id) = app.session.active_doc_id().map(str::to_owned) else {
        return;
    };
    let path = path.display().to_string();
    let params = json!({"path": path, "max_px": 0});
    let read = move |mut s: Session| s.execute("pdf.page", params);
    work::queue(app, Kind::PdfOpen, read, move |app, _, env| {
        crate::devices::report(app, &env);
        let Some(r) = env.result.filter(|_| env.ok && app.ui.quit.is_none()) else {
            return;
        };
        // Another label came to the front meanwhile: this page is not for that one.
        if !app.can_edit_active() || app.session.active_doc_id() != Some(doc_id.as_str()) {
            let name = Path::new(&path)
                .file_name()
                .map_or_else(Default::default, |n| n.to_string_lossy());
            let text = app
                .i18n
                .t_args("status-drop-needs-editor", &[("name", Arg::Str(&name))]);
            return app.set_status(text, true);
        }
        let dialog = Dialog::PdfImport(PdfForm {
            doc_id,
            path,
            pages: r["pages"].as_u64().unwrap_or(1) as usize,
            page: 1,
            page_mm: page_mm(&r),
            crop: [0.0, 0.0, 1.0, 1.0],
            drag_from: None,
            job: None,
        });
        if app.ui.dialog.is_none() {
            app.ui.dialog = Some(dialog);
        } else {
            app.ui.dialog_next.push_back(dialog);
        }
    });
}

fn page_mm(r: &serde_json::Value) -> (f64, f64) {
    (
        r["page_width_mm"].as_f64().unwrap_or(0.0),
        r["page_height_mm"].as_f64().unwrap_or(0.0),
    )
}

/// The preview of the form's page and whether it is there yet. A page is drawn when it is
/// first shown, one at a time: paging on, the next one drawn is the one on screen then.
fn preview(
    app: &mut LabelyApp,
    ctx: &egui::Context,
    f: &mut PdfForm,
) -> (Option<egui::TextureHandle>, bool) {
    if let Some(p) = &mut app.pdf_preview
        && p.path == f.path
        && p.page == f.page
    {
        f.page_mm = p.page_mm;
        if let Some(image) = p.image.take() {
            p.texture = Some(ctx.load_texture("pdf-page", image, egui::TextureOptions::LINEAR));
        }
        return (p.texture.clone(), true);
    }
    let (path, page, old_mm) = (f.path.clone(), f.page, f.page_mm);
    let params = json!({"path": path, "page": page, "max_px": PREVIEW_PX});
    let draw = move |mut s: Session| {
        let env = s.execute("pdf.page", params);
        let image = env.result.as_ref().and_then(page_image);
        (env, image)
    };
    work::start(app, Kind::PdfPage, draw, move |app, _, (env, image)| {
        // The dialog is closed, or shows another page by now.
        if !matches!(&app.ui.dialog, Some(Dialog::PdfImport(f)) if f.path == path && f.page == page)
        {
            return;
        }
        crate::devices::report(app, &env);
        app.pdf_preview = Some(Preview {
            path,
            page,
            page_mm: env.result.as_ref().map_or(old_mm, page_mm),
            image,
            texture: None,
        });
    });
    (None, false)
}

/// The picture in a `pdf.page` result.
fn page_image(r: &serde_json::Value) -> Option<egui::ColorImage> {
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["png_base64"].as_str()?)
        .ok()?;
    let image = eframe::icon_data::from_png_bytes(&png).ok()?;
    let size = [image.width as usize, image.height as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba))
}

/// Draw the page for the label and add it. The command runs on a copy of the session; its
/// edit, with its undo step, comes back only to the label it was made on.
fn start_import(app: &mut LabelyApp, f: &mut PdfForm) {
    let Some(base) = app.session.doc_arc(Some(&f.doc_id)) else {
        return;
    };
    let (doc_id, params) = (f.doc_id.clone(), f.params());
    let import = move |mut s: Session| {
        let env = s.execute("element.add_pdf_page", params);
        (env, s)
    };
    f.job = work::start(
        app,
        Kind::PdfImport,
        import,
        move |app, id, (env, edited)| {
            // The dialog was cancelled meanwhile.
            if !matches!(&app.ui.dialog, Some(Dialog::PdfImport(f)) if f.job == Some(id)) {
                return;
            }
            if !env.ok {
                return crate::devices::report(app, &env);
            }
            if !app.session.adopt_edit(&doc_id, &base, edited) {
                // The label changed under the dialog, such as its paper: fit the page to it anew.
                if let Some(Dialog::PdfImport(mut f)) = app.ui.dialog.take() {
                    start_import(app, &mut f);
                    app.ui.dialog = Some(Dialog::PdfImport(f));
                }
                return;
            }
            app.select(&env.created);
            app.pdf_preview = None;
            app.ui.dialog = app.ui.dialog_next.pop_front();
        },
    );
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
    if app.session.active_doc_id() != Some(f.doc_id.as_str()) {
        // Opened after a dialog that put another label in front.
        return true;
    }
    ui.set_width(520.0);
    let title = app.i18n.t("pdf-title");
    let mut close = crate::dialogs::dialog_header(app, ui, &title);
    let (texture, drawn) = preview(app, ui.ctx(), f);
    let importing = app.work.running(Kind::PdfImport);

    if f.pages > 1 {
        ui.horizontal(|ui| {
            if importing {
                ui.disable();
            }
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
    ui.add_enabled_ui(drawn && !importing, |ui| page_view(ui, f, texture.as_ref()));
    ui.add_space(6.0);
    ui.label(
        RichText::new(app.i18n.t("pdf-crop-hint"))
            .size(12.0)
            .color(theme::pal().muted),
    );
    ui.add_space(6.0);
    ui.add_enabled_ui(drawn && !importing, |ui| crop_fields(app, ui, f));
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
                !f.whole_page() && !importing,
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
            let go = ui
                .add_enabled_ui(drawn && !importing, |ui| {
                    icons::text_button(
                        ui,
                        "image",
                        &app.i18n.t("pdf-import"),
                        Some(theme::pal().primary),
                        Color32::WHITE,
                        None,
                    )
                })
                .inner;
            if go.clicked() {
                start_import(app, f);
            }
            if ui
                .add(egui::Button::new(app.i18n.t("action-cancel")).min_size(vec2(0.0, 32.0)))
                .clicked()
            {
                close = true;
            }
            if !drawn || importing {
                ui.add(egui::Spinner::new().size(14.0));
            }
        });
    });
    if close {
        app.pdf_preview = None;
    }
    close
}
