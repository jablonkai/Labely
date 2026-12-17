//! Modal dialogs: new document, templates, print, about.

use std::collections::BTreeMap;

use egui::{Color32, Context, CornerRadius, Margin, Modal, RichText, Sense, Stroke, Ui, vec2};
use labely_core::commands::device::JobPick;
use labely_core::services::CutMode;
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::work::{self, Kind};
use crate::{icons, theme};

/// `doc.new` form.
#[derive(Debug, Clone, PartialEq)]
pub struct NewDocForm {
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub printer_model: String,
    /// `MediaType` in snake case.
    pub media: String,
}

impl Default for NewDocForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            width_mm: 50.0,
            height_mm: 30.0,
            printer_model: "niimbot.b21_pro".to_owned(),
            media: "gap".to_owned(),
        }
    }
}

/// Print dialog state.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintForm {
    /// Document the [`DocPrint`] fields are for; `None` until the form is first used.
    pub doc_id: Option<String>,
    pub address: String,
    pub copies: u16,
    /// 0 = model default.
    pub density: u8,
    /// Data records, e.g. `1,3,5-7`; empty = all.
    pub records: String,
    /// Labels to print without data.
    pub count: u32,
    /// Print offset in mm, right and down.
    pub offset_x_mm: f32,
    pub offset_y_mm: f32,
    /// Mirror the print left to right.
    pub mirror: bool,
    /// Turn the print 180°.
    pub rotate_180: bool,
    /// Print gray levels; sent only to a printer whose model has them.
    pub grayscale: bool,
    /// The cut after each label; `None` leaves the printer to its default. Sent only to a
    /// printer whose cutter makes it.
    pub cut: Option<CutMode>,
    /// Data column holding the copies of each record; empty = `copies` for every record.
    pub copies_column: String,
    /// Address whose saved offsets are loaded into the form.
    pub offsets_for: Option<String>,
    /// What was typed for the variables asked at print time, by name (issue #212). Job
    /// parameters: they never reach the document.
    pub variables: BTreeMap<String, String>,
}

impl Default for PrintForm {
    fn default() -> Self {
        Self {
            doc_id: None,
            // Empty until a printer is picked: a job must never go to a printer the user did
            // not choose. `fake:<dir>` is only ever typed in or set by tests.
            address: String::new(),
            copies: 1,
            density: 0,
            records: String::new(),
            count: 1,
            offset_x_mm: 0.0,
            offset_y_mm: 0.0,
            mirror: false,
            rotate_180: false,
            grayscale: false,
            cut: None,
            copies_column: String::new(),
            offsets_for: None,
            variables: BTreeMap::new(),
        }
    }
}

impl PrintForm {
    /// The `variables` of the job for `doc`: what the form holds for the variables the
    /// document asks for. The others keep the document's value.
    pub fn job_variables(&self, doc: &labely_core::Document) -> BTreeMap<String, String> {
        self.variables
            .iter()
            .filter(|(name, _)| {
                doc.ask_at_print.contains_key(*name) && doc.variables.contains_key(*name)
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }
}

/// The fields of [`PrintForm`] that mean something for one document only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocPrint {
    pub records: String,
    pub copies_column: String,
    pub variables: BTreeMap<String, String>,
}

/// Make the print form the active document's: what it holds for another one (typed values,
/// records, copies column) is kept until that one is in front again. Call it before the form
/// is shown or filled in.
pub fn bind_print_form(app: &mut LabelyApp) {
    let Some(active) = app.session.active_doc_id() else {
        return;
    };
    let form = &mut app.ui.print;
    if form.doc_id.as_deref() == Some(active) {
        return;
    }
    if let Some(old) = form.doc_id.replace(active.to_owned()) {
        let new = app.ui.print_kept.remove(active).unwrap_or_default();
        let kept = DocPrint {
            records: std::mem::replace(&mut form.records, new.records),
            copies_column: std::mem::replace(&mut form.copies_column, new.copies_column),
            variables: std::mem::replace(&mut form.variables, new.variables),
        };
        app.ui.print_kept.insert(old, kept);
        let session = &app.session;
        app.ui
            .print_kept
            .retain(|id, _| session.doc(Some(id)).is_some());
    }
}

/// Export dialog state.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportForm {
    pub pdf: bool,
    pub dpi: u32,
    /// Every record instead of the current one.
    pub all: bool,
    /// Target file; `{record}` is replaced by the record number for PNG.
    pub path: String,
    /// PDF: the labels multi-up on sheets.
    pub sheet: SheetForm,
    /// The export this dialog started, in `LabelyApp::work`.
    pub job: Option<u64>,
}

/// The sheet options of the export dialog: the `sheet` of `export.pdf` (ADR-0052). They last
/// as long as the dialog; nothing of them is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetForm {
    pub on: bool,
    /// 0 A4, 1 US Letter, 2 custom.
    pub page: usize,
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    /// 0: as many as fit.
    pub rows: u32,
    /// 0: as many as fit.
    pub columns: u32,
    /// The grid centred on the page instead of the two margins.
    pub centred: bool,
    pub margin_top_mm: f64,
    pub margin_left_mm: f64,
    pub gap_x_mm: f64,
    pub gap_y_mm: f64,
    /// First cell filled on the first sheet, 1-based.
    pub start: u32,
}

impl Default for SheetForm {
    fn default() -> Self {
        Self {
            on: false,
            page: 0,
            page_width_mm: 210.0,
            page_height_mm: 297.0,
            rows: 0,
            columns: 0,
            centred: true,
            margin_top_mm: 10.0,
            margin_left_mm: 10.0,
            gap_x_mm: 0.0,
            gap_y_mm: 0.0,
            start: 1,
        }
    }
}

impl SheetForm {
    /// The `sheet` parameter; `None` while the switch is off.
    pub fn params(&self) -> Option<serde_json::Value> {
        if !self.on {
            return None;
        }
        let page = match self.page {
            0 => "a4",
            1 => "letter",
            _ => "custom",
        };
        let mut p = json!({
            "page": page,
            "gap_x_mm": self.gap_x_mm,
            "gap_y_mm": self.gap_y_mm,
            "start": self.start,
        });
        if self.page >= 2 {
            p["page_width_mm"] = json!(self.page_width_mm);
            p["page_height_mm"] = json!(self.page_height_mm);
        }
        if self.rows > 0 {
            p["rows"] = json!(self.rows);
        }
        if self.columns > 0 {
            p["columns"] = json!(self.columns);
        }
        if !self.centred {
            p["margin_top_mm"] = json!(self.margin_top_mm);
            p["margin_left_mm"] = json!(self.margin_left_mm);
        }
        Some(p)
    }
}

impl ExportForm {
    pub fn new(app: &LabelyApp, pdf: bool) -> Self {
        let path = app
            .session
            .doc_path(None)
            .map(|p| {
                let mut p = p.to_path_buf();
                p.set_extension(if pdf { "pdf" } else { "png" });
                p.display().to_string()
            })
            .unwrap_or_default();
        Self {
            pdf,
            dpi: 300,
            all: false,
            path,
            sheet: SheetForm::default(),
            job: None,
        }
    }

    /// Path with the right extension; for several PNG files, `{record}` (or a `-001` suffix)
    /// numbers them.
    fn target(&self, record: Option<usize>) -> String {
        let ext = if self.pdf { "pdf" } else { "png" };
        let mut p = std::path::PathBuf::from(self.path.trim());
        if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case(ext)) {
            p.set_extension(ext);
        }
        let s = p.display().to_string();
        match record {
            None => s.replace("{record}", ""),
            Some(r) if s.contains("{record}") => s.replace("{record}", &format!("{r:03}")),
            Some(r) => {
                let stem = p
                    .file_stem()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                p.with_file_name(format!("{stem}-{r:03}.{ext}"))
                    .display()
                    .to_string()
            }
        }
    }
}

/// Show the open dialog, if any.
pub fn show(app: &mut LabelyApp, ctx: &Context) {
    // A copy: what a dialog shows may ask which one is open ([`print_form_shown`]).
    let Some(mut next) = app.ui.dialog.clone() else {
        return;
    };
    let mut close = false;
    // One id per dialog kind, so each sizes itself instead of inheriting another's size.
    let kind = std::mem::discriminant(&next);
    Modal::new(egui::Id::unique(("labely-dialog", kind))).show(ctx, |ui| {
        ui.set_min_width(320.0);
        close = match &mut next {
            Dialog::NewDoc(form) => new_doc(app, ui, form),
            Dialog::SaveTemplate(f) => crate::templates::save(app, ui, f),
            Dialog::Papers(v) => crate::paper::library(app, ui, v),
            Dialog::Device(v) => crate::paper::device(app, ui, v),
            Dialog::Print => print(app, ui),
            Dialog::Export(f) => export(app, ui, f),
            Dialog::PdfImport(f) => crate::pdf_import::show(app, ui, f),
            Dialog::About => about(app, ui),
            Dialog::Share(v) => crate::share::show(app, ui, v),
            Dialog::OpenLink(text) => crate::share::show_open(app, ui, text),
            Dialog::ConfirmClose(doc_id) => confirm_close(app, ui, doc_id),
            Dialog::ConfirmEdit => confirm_edit(app, ui),
            Dialog::ConfirmQuit => confirm_quit(app, ui),
            Dialog::QuitExport => quit_export(app, ui),
            Dialog::Recover => recover(app, ui),
        };
    });
    app.ui.dialog = if close {
        app.ui.dialog_next.take()
    } else {
        Some(next)
    };
}

/// Dialog title with a close button; returns true when closed.
pub(crate) fn dialog_header(app: &LabelyApp, ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(theme::bold(17.0))
                .color(theme::pal().text),
        );
        theme::trailing(ui, |ui| {
            close = icons::button(ui, "close", &app.i18n.t("action-cancel"), false).clicked();
        });
    });
    ui.add_space(10.0);
    close
}

/// Label outline with dimension lines, as in the new-label preview.
fn size_preview(ui: &mut Ui, w_mm: f64, h_mm: f64, area: egui::Vec2, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
    let p = ui.painter();
    let (w, h) = (w_mm.max(1.0) as f32, h_mm.max(1.0) as f32);
    let scale = ((area.x - 70.0) / w).min((area.y - 60.0) / h);
    let label = egui::Rect::from_center_size(rect.center() + vec2(10.0, 10.0), vec2(w, h) * scale);
    let line = Stroke::new(1.0, theme::pal().text2);
    let top = label.top() - 18.0;
    p.line_segment(
        [
            egui::pos2(label.left(), top),
            egui::pos2(label.right(), top),
        ],
        line,
    );
    for x in [label.left(), label.right()] {
        p.line_segment([egui::pos2(x, top - 4.0), egui::pos2(x, top + 4.0)], line);
    }
    p.text(
        egui::pos2(label.center().x, top - 6.0),
        egui::Align2::CENTER_BOTTOM,
        format!("{} mm", crate::home::mm(w_mm)),
        theme::regular(11.5),
        theme::pal().text2,
    );
    let left = label.left() - 18.0;
    p.line_segment(
        [
            egui::pos2(left, label.top()),
            egui::pos2(left, label.bottom()),
        ],
        line,
    );
    for y in [label.top(), label.bottom()] {
        p.line_segment([egui::pos2(left - 4.0, y), egui::pos2(left + 4.0, y)], line);
    }
    p.text(
        egui::pos2(left - 8.0, label.center().y),
        egui::Align2::RIGHT_CENTER,
        crate::home::mm(h_mm),
        theme::regular(11.5),
        theme::pal().text2,
    );
    p.add(egui::Shape::rect_filled(
        label.translate(vec2(0.0, 3.0)),
        CornerRadius::same(8),
        Color32::from_black_alpha(18),
    ));
    p.rect(
        label,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, theme::pal().border),
        egui::StrokeKind::Inside,
    );
    let inner = label.shrink(6.0);
    let pts = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
    ];
    p.add(egui::Shape::dashed_line(
        &pts,
        Stroke::new(1.0, theme::pal().primary_tint2),
        4.0,
        3.0,
    ));
}

/// Returns true when the dialog should close.
fn new_doc(app: &mut LabelyApp, ui: &mut Ui, f: &mut NewDocForm) -> bool {
    ui.set_width(760.0);
    let title = app.i18n.t("cmd-doc-new");
    let mut close = dialog_header(app, ui, title.trim_end_matches(['…', '.']));
    let units = app.units();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(450.0, 360.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(450.0);
                ui.label(RichText::new(app.i18n.t("newdoc-size")).font(theme::bold(12.5)));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (w, h) in crate::home::QUICK_SIZES {
                        let active = f.width_mm == w && f.height_mm == h;
                        let text = format!("{} × {} mm", crate::home::mm(w), crate::home::mm(h));
                        if crate::home::chip(ui, &text, active).clicked() {
                            f.width_mm = w;
                            f.height_mm = h;
                        }
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let w = 130.0;
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(app.i18n.t("prop-width-mm")).font(theme::bold(12.5)),
                        );
                        let pre = app.i18n.t("field-width");
                        let r =
                            crate::inspector::field(ui, &pre, &mut f.width_mm, Some(units), "", w);
                        r.on_hover_text(app.i18n.t("prop-width-mm"));
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(app.i18n.t("prop-height-mm")).font(theme::bold(12.5)),
                        );
                        let pre = app.i18n.t("field-height");
                        let r =
                            crate::inspector::field(ui, &pre, &mut f.height_mm, Some(units), "", w);
                        r.on_hover_text(app.i18n.t("prop-height-mm"));
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(app.i18n.t("newdoc-orientation")).font(theme::bold(12.5)),
                        );
                        let items = [
                            (app.i18n.t("orientation-landscape"), None),
                            (app.i18n.t("orientation-portrait"), None),
                        ];
                        let portrait = f.height_mm > f.width_mm;
                        if let Some(i) =
                            crate::inspector::segmented(ui, &items, usize::from(portrait))
                            && (i == 1) != portrait
                        {
                            std::mem::swap(&mut f.width_mm, &mut f.height_mm);
                        }
                    });
                });
                f.width_mm = f.width_mm.clamp(5.0, 300.0);
                f.height_mm = f.height_mm.clamp(5.0, 1000.0);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let l = ui
                            .label(RichText::new(app.i18n.t("prop-media")).font(theme::bold(12.5)))
                            .id;
                        crate::inspector::media_combo(app, ui, "new_media", &mut f.media, 190.0)
                            .labelled_by(l);
                    });
                    ui.vertical(|ui| {
                        let l = ui
                            .label(
                                RichText::new(app.i18n.t("prop-printer-model"))
                                    .font(theme::bold(12.5)),
                            )
                            .id;
                        let models = app.session.services().devices.models();
                        let shown = models
                            .iter()
                            .find(|m| m.id == f.printer_model)
                            .map_or_else(|| app.i18n.t("model-none"), |m| m.name.clone());
                        egui::ComboBox::from_id_salt("new_model")
                            .selected_text(shown)
                            .width(190.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut f.printer_model,
                                    String::new(),
                                    app.i18n.t("model-none"),
                                );
                                for m in &models {
                                    ui.selectable_value(
                                        &mut f.printer_model,
                                        m.id.clone(),
                                        &m.name,
                                    );
                                }
                            })
                            .response
                            .labelled_by(l);
                    });
                });
                ui.add_space(10.0);
                ui.label(RichText::new(app.i18n.t("newdoc-color")).font(theme::bold(12.5)));
                ui.allocate_ui(vec2(300.0, 30.0), |ui| {
                    crate::inspector::label_colors(app, ui)
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui
                        .label(RichText::new(app.i18n.t("prop-name")).font(theme::bold(12.5)))
                        .id;
                    ui.add(
                        egui::TextEdit::singleline(&mut f.name)
                            .hint_text(app.i18n.t("newdoc-name-hint"))
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(l);
                });
            },
        );
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 360.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let [r, g, b] = app.ui.label_color;
                let fill = Color32::from_rgb(r, g, b);
                size_preview(
                    ui,
                    f.width_mm,
                    f.height_mm,
                    vec2(ui.available_width(), 200.0),
                    fill,
                );
                ui.add_space(8.0);
                let connected = app.session.services().devices.connected();
                if let Some(d) = connected.first() {
                    theme::card().inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let name = d.model.as_ref().map_or(d.name.clone(), |m| m.name.clone());
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            ui.painter()
                                .circle_filled(r.center(), 4.0, theme::pal().green);
                            ui.label(
                                RichText::new(
                                    app.i18n
                                        .t_args("newdoc-connected", &[("name", Arg::Str(&name))]),
                                )
                                .font(theme::bold(12.5)),
                            );
                        });
                        let paper = app
                            .ui
                            .detected
                            .as_ref()
                            .and_then(|d| d.get("paper"))
                            .and_then(|p| {
                                Some((p["width_mm"].as_f64()?, p["height_mm"].as_f64()?))
                            });
                        match paper {
                            Some((w, h)) => {
                                ui.label(
                                    RichText::new(app.i18n.t_args(
                                        "newdoc-loaded",
                                        &[("width", Arg::Num(w)), ("height", Arg::Num(h))],
                                    ))
                                    .size(11.5)
                                    .color(theme::pal().text2),
                                );
                                if crate::home::chip(ui, &app.i18n.t("newdoc-use-size"), true)
                                    .clicked()
                                {
                                    f.width_mm = w;
                                    f.height_mm = h;
                                }
                            }
                            None => {
                                if crate::home::chip(ui, &app.i18n.t("newdoc-read-paper"), false)
                                    .clicked()
                                {
                                    crate::devices::start(
                                        app,
                                        crate::devices::Task::Detect {
                                            address: Some(d.address.clone()),
                                            apply: false,
                                            tell: true,
                                        },
                                    );
                                }
                            }
                        }
                    });
                }
            },
        );
    });
    ui.add_space(8.0);
    ui.separator();
    ui.horizontal(|ui| {
        if icons::text_button(
            ui,
            "grid",
            &app.i18n.t("newdoc-from-template"),
            None,
            theme::pal().primary,
            None,
        )
        .clicked()
        {
            crate::templates::open_library(app);
            close = true;
        }
        theme::trailing(ui, |ui| {
            if ui
                .add(theme::primary_button(app.i18n.t("action-create")))
                .clicked()
            {
                let mut p = json!({
                    "width_mm": f.width_mm, "height_mm": f.height_mm, "media": f.media,
                });
                if !f.name.trim().is_empty() {
                    p["name"] = json!(f.name.trim());
                }
                if !f.printer_model.is_empty() {
                    p["printer_model"] = json!(f.printer_model);
                }
                if app.run_reporting("doc.new", p).ok {
                    app.ui.fit_pending = true;
                    close = true;
                }
            }
            if ui
                .add(egui::Button::new(app.i18n.t("action-cancel")).min_size(vec2(0.0, 32.0)))
                .clicked()
            {
                close = true;
            }
        });
    });
    close
}

/// Export to PNG or PDF (design screen 12). The files are written off the UI thread, from
/// the label as it was when Export was pressed. The dialog stays open until that is done, so
/// a failure leaves the form; closed meanwhile, the export goes on and the status line tells
/// how it ended.
fn export(app: &mut LabelyApp, ui: &mut Ui, f: &mut ExportForm) -> bool {
    ui.set_width(500.0);
    let running = app.work.running(Kind::Export);
    let mine = running && f.job.is_some();
    let title = app.i18n.t("export-title");
    let mut close = dialog_header(app, ui, &title);
    let records = app
        .session
        .doc(None)
        .and_then(|d| d.data.as_ref().map(|d| d.rows.len()))
        .unwrap_or(0);
    ui.add_enabled_ui(!mine, |ui| export_fields(app, ui, f, records));
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        // Share as a link or a QR code instead of a file (ADR-0057).
        for (icon, key, qr) in [("link", "share-link", false), ("qr", "share-qr", true)] {
            if icons::text_button(ui, icon, &app.i18n.t(key), None, theme::pal().text, None)
                .clicked()
                && let Some(d) = crate::share::open_share(app, qr)
            {
                app.ui.dialog_next = Some(d);
                close = true;
            }
        }
        theme::trailing(ui, |ui| {
            let go = ui
                .add_enabled_ui(!running, |ui| {
                    icons::text_button(
                        ui,
                        "download",
                        &app.i18n.t("export-action"),
                        Some(theme::pal().primary),
                        Color32::WHITE,
                        None,
                    )
                })
                .inner;
            if go.clicked() {
                if f.path.trim().is_empty() {
                    browse_export(app, f);
                }
                if !f.path.trim().is_empty() {
                    start_export(app, f, records);
                }
            }
            let cancel = if mine {
                "action-close"
            } else {
                "action-cancel"
            };
            if ui
                .add(egui::Button::new(app.i18n.t(cancel)).min_size(vec2(0.0, 32.0)))
                .clicked()
            {
                close = true;
            }
            if running {
                ui.add(egui::Spinner::new().size(14.0));
            }
        });
    });
    close
}

/// What to export and where to.
fn export_fields(app: &mut LabelyApp, ui: &mut Ui, f: &mut ExportForm, records: usize) {
    let bold = |t: String| RichText::new(t).font(theme::bold(12.5));
    let full = |ui: &mut Ui, items: &[(String, Option<&str>)], sel: usize| {
        ui.scope(|ui| {
            ui.set_width(ui.available_width());
            crate::inspector::segmented(ui, items, sel)
        })
        .inner
    };
    ui.label(bold(app.i18n.t("export-format")));
    if let Some(i) = full(
        ui,
        &[("PNG".into(), None), ("PDF".into(), None)],
        usize::from(f.pdf),
    ) {
        f.pdf = i == 1;
    }
    ui.add_space(8.0);
    ui.label(bold(app.i18n.t("export-resolution")));
    const DPIS: [u32; 3] = [203, 300, 600];
    let items: Vec<_> = DPIS.iter().map(|d| (format!("{d} dpi"), None)).collect();
    let sel = DPIS.iter().position(|d| *d == f.dpi).unwrap_or(0);
    if let Some(i) = full(ui, &items, sel) {
        f.dpi = DPIS[i];
    }
    if records > 0 {
        ui.add_space(8.0);
        ui.label(bold(app.i18n.t("export-records")));
        let items = [
            (app.i18n.t("export-current"), None),
            (
                app.i18n
                    .t_args("export-all", &[("count", Arg::Num(records as f64))]),
                None,
            ),
        ];
        if let Some(i) = full(ui, &items, usize::from(f.all)) {
            f.all = i == 1;
        }
    }
    if f.pdf {
        ui.add_space(8.0);
        export_sheet(app, ui, &mut f.sheet);
    }
    ui.add_space(8.0);
    let l = ui.label(bold(app.i18n.t("export-path"))).id;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 40.0;
        ui.add(
            egui::TextEdit::singleline(&mut f.path)
                .hint_text(app.i18n.t("export-path-hint"))
                .desired_width(w),
        )
        .labelled_by(l);
        if icons::button(ui, "folder", &app.i18n.t("export-browse"), false).clicked() {
            browse_export(app, f);
        }
    });
    let many_png = !f.pdf && f.all && records > 1;
    if many_png && !f.path.trim().is_empty() {
        ui.label(
            RichText::new(app.i18n.t_args(
                "export-files",
                &[
                    ("count", Arg::Num(records as f64)),
                    ("first", Arg::Str(&file_name(&f.target(Some(1))))),
                    ("last", Arg::Str(&file_name(&f.target(Some(records))))),
                ],
            ))
            .size(11.5)
            .color(theme::pal().muted),
        );
    }
}

/// The sheet options of a PDF export: page, grid, margins, gaps and the first cell. Core
/// checks the grid against the label, so the line below the fields is its answer.
fn export_sheet(app: &LabelyApp, ui: &mut Ui, f: &mut SheetForm) {
    let t = |key: &str| app.i18n.t(key);
    ui.checkbox(&mut f.on, t("export-sheet"))
        .on_hover_text(t("export-sheet-sub"));
    if !f.on {
        return;
    }
    let mm = |ui: &mut Ui, v: &mut f64, max: f64, label: egui::Id| {
        ui.add_sized(
            [88.0, 24.0],
            egui::DragValue::new(v)
                .range(0.0..=max)
                .speed(0.1)
                .max_decimals(2)
                .suffix(" mm"),
        )
        .labelled_by(label);
    };
    let auto = t("export-sheet-auto");
    let count = |ui: &mut Ui, v: &mut u32, label: egui::Id| {
        let auto = auto.clone();
        ui.add_sized(
            [88.0, 24.0],
            egui::DragValue::new(v)
                .range(0..=labely_core::sheet::MAX_CELLS_PER_SIDE)
                .speed(0.05)
                .custom_formatter(move |n, _| {
                    if n < 1.0 {
                        auto.clone()
                    } else {
                        format!("{n:.0}")
                    }
                }),
        )
        .labelled_by(label);
    };
    let small = |ui: &mut Ui, key: &str| {
        ui.label(RichText::new(t(key)).size(12.0).color(theme::pal().text2))
            .id
    };
    small(ui, "export-sheet-page");
    let pages = [
        ("A4".to_owned(), None),
        (t("export-sheet-letter"), None),
        (t("export-sheet-custom"), None),
    ];
    let picked = ui
        .scope(|ui| {
            ui.set_width(ui.available_width());
            crate::inspector::segmented(ui, &pages, f.page.min(2))
        })
        .inner;
    if let Some(i) = picked {
        f.page = i;
    }
    egui::Grid::new("export-sheet")
        .num_columns(4)
        .spacing(vec2(10.0, 6.0))
        .show(ui, |ui| {
            if f.page >= 2 {
                let (min, max) = labely_core::sheet::PAGE_MM;
                let l = small(ui, "export-sheet-page-width");
                mm(ui, &mut f.page_width_mm, max, l);
                let l = small(ui, "export-sheet-page-height");
                mm(ui, &mut f.page_height_mm, max, l);
                f.page_width_mm = f.page_width_mm.max(min);
                f.page_height_mm = f.page_height_mm.max(min);
                ui.end_row();
            }
            let l = small(ui, "export-sheet-columns");
            count(ui, &mut f.columns, l);
            let l = small(ui, "export-sheet-rows");
            count(ui, &mut f.rows, l);
            ui.end_row();
            let l = small(ui, "export-sheet-gap-x");
            mm(ui, &mut f.gap_x_mm, 500.0, l);
            let l = small(ui, "export-sheet-gap-y");
            mm(ui, &mut f.gap_y_mm, 500.0, l);
            ui.end_row();
            if !f.centred {
                let l = small(ui, "export-sheet-margin-left");
                mm(ui, &mut f.margin_left_mm, 1000.0, l);
                let l = small(ui, "export-sheet-margin-top");
                mm(ui, &mut f.margin_top_mm, 1000.0, l);
                ui.end_row();
            }
            let l = small(ui, "export-sheet-start");
            ui.add_sized(
                [88.0, 24.0],
                egui::DragValue::new(&mut f.start)
                    .range(1..=10_000)
                    .speed(0.05),
            )
            .labelled_by(l)
            .on_hover_text(t("export-sheet-start-sub"));
            ui.end_row();
        });
    ui.checkbox(&mut f.centred, t("export-sheet-centre"));
    // What core makes of it for this label: the grid, or why it is refused.
    let layout = app.session.doc(None).and_then(|d| {
        let p: labely_core::sheet::SheetParams = serde_json::from_value(f.params()?).ok()?;
        Some(p.layout(d.label.width_mm, d.label.height_mm))
    });
    match layout {
        Some(Ok(l)) => ui.label(
            RichText::new(app.i18n.t_args(
                "export-sheet-summary",
                &[
                    ("columns", Arg::Num(f64::from(l.columns))),
                    ("rows", Arg::Num(f64::from(l.rows))),
                ],
            ))
            .size(11.5)
            .color(theme::pal().muted),
        ),
        Some(Err(e)) => ui.label(RichText::new(e.message).size(11.5).color(theme::pal().red)),
        None => ui.label(""),
    };
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Ask for the export target.
fn browse_export(app: &mut LabelyApp, f: &mut ExportForm) {
    let Some(picker) = crate::files::picker(app) else {
        return;
    };
    let ext = if f.pdf { "pdf" } else { "png" };
    let name = app
        .session
        .doc(None)
        .map_or_else(|| "label".to_owned(), |d| d.name.clone());
    if let Some(path) = picker.save(&ext.to_uppercase(), &[ext], &format!("{name}.{ext}")) {
        f.path = path.display().to_string();
    }
}

/// Start the export commands of the form on a worker thread.
fn start_export(app: &mut LabelyApp, f: &mut ExportForm, records: usize) {
    let steps: Vec<(&'static str, serde_json::Value)> = if f.pdf {
        let mut p = json!({"path": f.target(None), "dpi": f.dpi});
        if records > 0 && !f.all {
            p["records"] = json!(app.ui.record.clamp(1, records).to_string());
        }
        if let Some(sheet) = f.sheet.params() {
            p["sheet"] = sheet;
        }
        vec![("export.pdf", p)]
    } else if f.all && records > 1 {
        (1..=records)
            .map(|r| {
                let p = json!({"path": f.target(Some(r)), "dpi": f.dpi, "record": r});
                ("export.png", p)
            })
            .collect()
    } else {
        let p = json!({"path": f.target(None), "dpi": f.dpi, "record": app.ui.record.max(1)});
        vec![("export.png", p)]
    };
    // The first failure ends it.
    let write = move |mut session: labely_core::Session| {
        steps
            .into_iter()
            .map(|(id, p)| session.execute(id, p))
            .find(|env| !env.ok)
    };
    f.job = work::start(app, Kind::Export, write, exported);
}

/// The export `id` ended, with the envelope of the command that failed, if any.
fn exported(app: &mut LabelyApp, id: u64, failed: Option<labely_core::Envelope>) {
    if let Some(env) = failed {
        crate::devices::report(app, &env);
        // A quit that waited would take the message with it.
        if app.ui.quit.take().is_some() {
            app.ui.dialog = None;
        }
        return;
    }
    app.set_status(app.i18n.t("status-exported"), false);
    if matches!(&app.ui.dialog, Some(Dialog::Export(f)) if f.job == Some(id)) {
        app.ui.dialog = app.ui.dialog_next.take();
    }
}

/// What the form asks `print.submit` to print: the parameters [`submit_connected`] sends.
fn job_pick<'a>(doc: &labely_core::Document, form: &'a PrintForm) -> JobPick<'a> {
    let records = form.records.trim();
    let data = doc.data.is_some();
    JobPick {
        records: (data && !records.is_empty()).then_some(records),
        count: (!data && form.count > 1).then_some(form.count),
        copies: Some(form.copies),
        copies_column: (data && !form.copies_column.is_empty())
            .then_some(form.copies_column.as_str()),
    }
}

/// How many labels the form prints for `doc`, or why `print.submit` would refuse the job.
/// Core plans the job, so the count and the reason are the ones the job will have.
fn total_labels(doc: &labely_core::Document, form: &PrintForm) -> Result<u64, String> {
    labely_core::commands::device::print_total(doc, job_pick(doc, form)).map_err(|e| e.message)
}

/// Muted caption above a field.
fn caption(ui: &mut Ui, text: &str) -> egui::Id {
    ui.label(
        RichText::new(text)
            .font(theme::bold(12.5))
            .color(theme::pal().text),
    )
    .id
}

/// Open the print dialog on a connected printer: the form's own when it is still connected,
/// else the one selected on the printers page, else the first. With none connected the
/// address stays as it is.
pub fn open_print(app: &mut LabelyApp) {
    prepare_print(app);
    app.ui.dialog = Some(Dialog::Print);
}

/// Get the print form ready for a new print, in the dialog or on the operator screen: a
/// connected printer (see [`open_print`]) and the document's own values.
pub fn prepare_print(app: &mut LabelyApp) {
    bind_print_form(app);
    let connected = app.session.services().devices.connected();
    let is_connected = |a: &str| connected.iter().any(|d| d.address == a);
    if !is_connected(&app.ui.print.address) {
        let pick = app
            .ui
            .printer
            .clone()
            .filter(|a| is_connected(a))
            .or_else(|| connected.first().map(|d| d.address.clone()));
        if let Some(address) = pick {
            app.ui.print.address = address;
        }
    }
    // A print starts from the document's values, not from the last job's answers.
    app.ui.print.variables.clear();
}

/// The print form is on screen: in the print dialog or on the operator screen (ADR-0058).
/// Its typed values are in the print raster then.
pub fn print_form_shown(app: &LabelyApp) -> bool {
    app.ui.dialog == Some(Dialog::Print) || app.operating()
}

/// The fields of the variables asked at print time, above the preview (issue #212). What
/// is typed goes into the form and from there into the preview and the job.
fn asked_fields(
    app: &LabelyApp,
    ui: &mut Ui,
    doc: &labely_core::Document,
    form: &mut PrintForm,
    operator: bool,
) {
    let asked = doc.asked_variables();
    if asked.is_empty() {
        // The operator screen says so, so nobody looks for a field that is not there.
        if operator {
            ui.label(
                RichText::new(app.i18n.t("operator-nothing"))
                    .size(12.5)
                    .color(theme::pal().muted),
            );
            ui.add_space(10.0);
        }
        return;
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    caption(ui, &app.i18n.t("print-ask"));
    egui::ScrollArea::vertical()
        .id_salt("print-ask")
        .max_height(132.0)
        .show(ui, |ui| {
            for v in asked {
                let l = ui
                    .label(RichText::new(&v.label).size(11.5).color(theme::pal().muted))
                    .id;
                let mut text = form.variables.get(&v.name).unwrap_or(&v.value).clone();
                let r = ui
                    .add(egui::TextEdit::singleline(&mut text).desired_width(360.0))
                    .labelled_by(l);
                if r.changed() {
                    form.variables.insert(v.name, text);
                }
            }
        });
    ui.label(
        RichText::new(app.i18n.t("print-ask-hint"))
            .size(11.5)
            .color(theme::pal().muted),
    );
    ui.add_space(10.0);
}

/// The print dialog (design screen 3): preview with record paging on the left, printer and
/// options on the right, the labels count on the print button.
fn print(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    ui.set_width(820.0);
    let close = dialog_header(app, ui, &app.i18n.t("menu-print"));
    print_body(app, ui, false) || close
}

/// The operator screen (ADR-0058): the print dialog's form on its own, for a document opened
/// for printing. Nothing on it edits the document; "Edit template…" leaves it, after asking.
pub fn operator(app: &mut LabelyApp, ui: &mut Ui) {
    let name = app
        .session
        .doc(None)
        .map_or_else(String::new, |d| d.name.clone());
    egui::ScrollArea::both()
        .id_salt("operator")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                theme::card().show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(820.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new(&name)
                                        .font(theme::bold(17.0))
                                        .color(theme::pal().text),
                                );
                                ui.label(
                                    RichText::new(app.i18n.t("operator-title"))
                                        .font(theme::bold(12.0))
                                        .color(theme::pal().primary),
                                );
                                ui.label(
                                    RichText::new(app.i18n.t("operator-subtitle"))
                                        .size(12.0)
                                        .color(theme::pal().muted),
                                );
                            });
                            theme::trailing(ui, |ui| {
                                if icons::text_button(
                                    ui,
                                    "pencil",
                                    &app.i18n.t("operator-edit"),
                                    None,
                                    theme::pal().text,
                                    None,
                                )
                                .clicked()
                                {
                                    app.ui.dialog = Some(Dialog::ConfirmEdit);
                                }
                            });
                        });
                        ui.add_space(10.0);
                        // A queued job leaves the screen as it is, for the next label.
                        print_body(app, ui, true);
                    });
                });
            });
        });
}

/// Leave the operator screen for the editor? Not a lock: it keeps an accidental click from
/// changing the design (ADR-0058).
fn confirm_edit(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    ui.heading(app.i18n.t("operator-edit-title"));
    ui.label(app.i18n.t("operator-edit-text"));
    ui.add_space(8.0);
    let mut done = false;
    ui.horizontal(|ui| {
        if ui.button(app.i18n.t("operator-edit-confirm")).clicked() {
            app.edit_template();
            done = true;
        }
        if ui.button(app.i18n.t("action-cancel")).clicked() {
            done = true;
        }
    });
    done
}

/// The print form under the header: the asked variables and the preview on the left, the
/// printer and options on the right, then Print. True when a job was queued or, in the
/// dialog, Cancel was clicked. `operator` is the operator screen: no Cancel, and a note when
/// there is nothing to fill in.
fn print_body(app: &mut LabelyApp, ui: &mut Ui, operator: bool) -> bool {
    bind_print_form(app);
    let connected = app.session.services().devices.connected();
    let mut form = app.ui.print.clone();
    load_offsets(app, &mut form);
    let mut close = false;
    let doc = app.session.doc_arc(None);
    let records = doc
        .as_ref()
        .and_then(|d| d.data.as_ref())
        .map(|d| d.rows.len());
    ui.horizontal_top(|ui| {
        // Left: the asked variables, then the preview.
        ui.allocate_ui_with_layout(
            vec2(392.0, 400.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                if let Some(doc) = &doc {
                    // In a scope of its own: its spacing is not the preview's.
                    ui.scope(|ui| asked_fields(app, ui, doc, &mut form, operator));
                }
                // The preview shows what was typed, in the frame it was typed in.
                app.ui.print.variables.clone_from(&form.variables);
                crate::canvas::sync_raster(app, ui.ctx());
                egui::Frame::new()
                    .fill(theme::pal().bg)
                    .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        ui.set_min_height(380.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(app.i18n.t("print-preview"))
                                    .font(theme::bold(13.0))
                                    .color(theme::pal().text),
                            );
                            theme::trailing(ui, |ui| {
                                ui.label(
                                    RichText::new(app.i18n.t("print-1bit"))
                                        .size(11.5)
                                        .color(theme::pal().muted),
                                );
                            });
                        });
                        ui.add_space(10.0);
                        let (area, _) = ui.allocate_exact_size(vec2(328.0, 250.0), Sense::hover());
                        ui.painter().rect_filled(
                            area,
                            CornerRadius::same(theme::RADIUS),
                            theme::pal().canvas,
                        );
                        print_preview(app, ui, &form, area.shrink(18.0));
                        if let Some(r) = &app.raster {
                            ui.add_space(6.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(app.i18n.t_args(
                                        "print-raster-caption",
                                        &[("dpi", Arg::Num(f64::from(r.dpi)))],
                                    ))
                                    .size(11.5)
                                    .color(theme::pal().muted),
                                );
                            });
                        }
                        if let Some(n) = records.filter(|n| *n > 0) {
                            ui.add_space(8.0);
                            let mut record = app.ui.record.clamp(1, n);
                            ui.horizontal(|ui| {
                                if icons::button(
                                    ui,
                                    "chev_left",
                                    &app.i18n.t("data-record-prev"),
                                    false,
                                )
                                .clicked()
                                {
                                    record = record.saturating_sub(1).max(1);
                                }
                                theme::trailing(ui, |ui| {
                                    if icons::button(
                                        ui,
                                        "chev_right",
                                        &app.i18n.t("data-record-next"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        record = (record + 1).min(n);
                                    }
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new(app.i18n.t_args(
                                                "print-record-of",
                                                &[
                                                    ("record", Arg::Num(record as f64)),
                                                    ("count", Arg::Num(n as f64)),
                                                ],
                                            ))
                                            .font(theme::bold(12.5)),
                                        );
                                    });
                                });
                            });
                            app.ui.record = record;
                        }
                    });
            },
        );
        ui.add_space(16.0);
        // Right: printer and options.
        let w = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2(w, 400.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 8.0;
                let l = caption(ui, &app.i18n.t("print-printer"));
                let device = connected.iter().find(|d| d.address == form.address);
                egui::Frame::new()
                    .stroke(Stroke::new(1.5, theme::pal().primary))
                    .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(theme::RADIUS),
                                theme::pal().primary_tint,
                            );
                            icons::paint(
                                ui.painter(),
                                r.shrink(8.0),
                                "printer",
                                theme::pal().primary,
                                1.5,
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                match device {
                                    Some(d) => {
                                        let name = d
                                            .model
                                            .as_ref()
                                            .map_or(d.name.clone(), |m| m.name.clone());
                                        ui.label(RichText::new(name).font(theme::bold(13.0)));
                                        let mut sub = app.i18n.t("home-printer-connected");
                                        if let Some(b) = crate::shell::battery(app, &d.address) {
                                            sub.push_str(&format!(" · {b}%"));
                                        }
                                        ui.label(
                                            RichText::new(sub).size(11.5).color(theme::pal().green),
                                        );
                                    }
                                    None => {
                                        ui.label(
                                            RichText::new(app.i18n.t("print-address"))
                                                .font(theme::bold(13.0)),
                                        );
                                        ui.label(
                                            RichText::new(app.i18n.t("print-not-connected"))
                                                .size(11.5)
                                                .color(theme::pal().muted),
                                        );
                                    }
                                }
                            });
                        });
                        ui.add(
                            egui::TextEdit::singleline(&mut form.address)
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(l);
                        if !connected.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for d in &connected {
                                    let name =
                                        d.model.as_ref().map_or(d.name.clone(), |m| m.name.clone());
                                    if ui
                                        .selectable_label(form.address == d.address, name)
                                        .clicked()
                                    {
                                        form.address = d.address.clone();
                                    }
                                }
                            });
                        }
                    });
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    let l = caption(ui, &app.i18n.t("print-copies"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icons::button(ui, "minus", &app.i18n.t("print-fewer"), false).clicked() {
                            form.copies = form.copies.saturating_sub(1).max(1);
                        }
                        ui.add_sized(
                            [48.0, 28.0],
                            egui::DragValue::new(&mut form.copies).range(1..=999),
                        )
                        .labelled_by(l);
                        if icons::button(ui, "plus", &app.i18n.t("print-more"), false).clicked() {
                            form.copies = (form.copies + 1).min(999);
                        }
                    });
                    let ui = &mut cols[1];
                    if records.is_none() {
                        let l = caption(ui, &app.i18n.t("print-count"));
                        ui.add_sized(
                            [ui.available_width(), 28.0],
                            egui::DragValue::new(&mut form.count).range(1..=5000),
                        )
                        .labelled_by(l);
                    } else {
                        let columns: Vec<String> = doc
                            .as_ref()
                            .and_then(|d| d.data.as_ref().map(|s| s.columns.clone()))
                            .unwrap_or_default();
                        if !form.copies_column.is_empty() && !columns.contains(&form.copies_column)
                        {
                            form.copies_column.clear();
                        }
                        let l = caption(ui, &app.i18n.t("print-copies-column"));
                        let none = app.i18n.t("print-copies-column-none");
                        let shown = if form.copies_column.is_empty() {
                            none.clone()
                        } else {
                            form.copies_column.clone()
                        };
                        egui::ComboBox::from_id_salt("print-copies-column")
                            .selected_text(shown)
                            .width(ui.available_width() - 28.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut form.copies_column, String::new(), none);
                                for c in &columns {
                                    ui.selectable_value(&mut form.copies_column, c.clone(), c);
                                }
                            })
                            .response
                            .labelled_by(l)
                            .on_hover_text(app.i18n.t("print-copies-column-hint"));
                    }
                });
                let max = doc
                    .as_ref()
                    .and_then(|d| d.label.printer_model.clone())
                    .and_then(|id| {
                        app.session
                            .services()
                            .devices
                            .models()
                            .into_iter()
                            .find(|m| m.id == id)
                    })
                    .map_or(5, |m| m.density_max);
                ui.horizontal(|ui| {
                    let l = caption(ui, &app.i18n.t("prop-density"));
                    theme::trailing(ui, |ui| {
                        let shown = if form.density == 0 {
                            app.i18n.t("print-density-auto")
                        } else {
                            format!("{} / {max}", form.density)
                        };
                        ui.label(RichText::new(shown).font(theme::bold(12.5)));
                        ui.spacing_mut().slider_width = ui.available_width() - 12.0;
                        ui.add(egui::Slider::new(&mut form.density, 0..=max).show_value(false))
                            .labelled_by(l)
                            .on_hover_text(app.i18n.t("print-density-default"));
                    });
                });
                if records.is_some() {
                    let l = caption(ui, &app.i18n.t("print-records"));
                    ui.add(
                        egui::TextEdit::singleline(&mut form.records)
                            .hint_text(app.i18n.t("print-records-hint"))
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(l);
                    // Core's reason when it would refuse the job, else the hint.
                    match doc.as_ref().map(|d| total_labels(d, &form)) {
                        Some(Err(e)) => {
                            ui.label(RichText::new(e).size(11.5).color(theme::pal().red));
                        }
                        _ => {
                            ui.label(
                                RichText::new(app.i18n.t("print-records-hint"))
                                    .size(11.5)
                                    .color(theme::pal().muted),
                            );
                        }
                    }
                } else if let Some(Err(e)) = doc.as_ref().map(|d| total_labels(d, &form)) {
                    ui.label(RichText::new(e).size(11.5).color(theme::pal().red));
                }
                if device
                    .and_then(|d| d.model.as_ref())
                    .is_some_and(|m| m.gray)
                {
                    ui.checkbox(&mut form.grayscale, app.i18n.t("print-grayscale"))
                        .on_hover_text(app.i18n.t("print-grayscale-hint"));
                }
                let cuts = device
                    .and_then(|d| d.model.as_ref())
                    .map(|m| m.cut.clone())
                    .unwrap_or_default();
                if !cuts.is_empty() {
                    ui.horizontal(|ui| {
                        let l = ui.label(app.i18n.t("print-cut")).id;
                        egui::ComboBox::from_id_salt("print_cut")
                            .selected_text(app.i18n.t(cut_key(form.cut)))
                            .width(190.0)
                            .show_ui(ui, |ui| {
                                let choices = [None, Some(CutMode::None)]
                                    .into_iter()
                                    .chain(cuts.iter().copied().map(Some));
                                for choice in choices {
                                    ui.selectable_value(
                                        &mut form.cut,
                                        choice,
                                        app.i18n.t(cut_key(choice)),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(app.i18n.t("print-cut-hint"))
                            .labelled_by(l);
                    });
                }
                egui::CollapsingHeader::new(app.i18n.t("print-advanced"))
                    .id_salt("print-advanced")
                    .show(ui, |ui| {
                        let l = ui.label(app.i18n.t("print-offset")).id;
                        ui.horizontal(|ui| {
                            for (v, key) in [
                                (&mut form.offset_x_mm, "print-offset-x"),
                                (&mut form.offset_y_mm, "print-offset-y"),
                            ] {
                                let mut mm = f64::from(*v);
                                let r = ui.add(
                                    crate::panels::length_drag(&mut mm, app.units())
                                        .range(-10.0..=10.0)
                                        .prefix(format!("{} ", app.i18n.t(key))),
                                );
                                *v = mm as f32;
                                r.labelled_by(l);
                            }
                        });
                        ui.checkbox(&mut form.mirror, app.i18n.t("print-mirror"));
                        ui.checkbox(&mut form.rotate_180, app.i18n.t("print-rotate-180"));
                    });
                // Check summary and the labels count.
                let total = doc
                    .as_ref()
                    .and_then(|d| total_labels(d, &form).ok())
                    .unwrap_or(0);
                let issues = app
                    .check_result()
                    .and_then(|c| c["issues"].as_array().map(Vec::len));
                let (fill, icon, color, text) = match issues {
                    Some(0) => (
                        theme::pal().green_tint,
                        "check",
                        theme::pal().green,
                        app.i18n.t("print-check-ok"),
                    ),
                    Some(n) => (
                        theme::pal().amber_tint,
                        "warn",
                        theme::pal().amber,
                        app.i18n
                            .t_args("check-count", &[("count", Arg::Num(n as f64))]),
                    ),
                    None => (
                        theme::pal().bg,
                        "info",
                        theme::pal().muted,
                        app.i18n.t("check-not-run"),
                    ),
                };
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(CornerRadius::same(theme::RADIUS))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::show(ui, icon, 15.0, color);
                            ui.label(RichText::new(text).size(12.5).color(theme::pal().text2));
                            theme::trailing(ui, |ui| {
                                ui.label(
                                    RichText::new(app.i18n.t_args(
                                        "print-labels",
                                        &[("count", Arg::Num(total as f64))],
                                    ))
                                    .font(theme::bold(13.0)),
                                );
                            });
                        });
                    });
            },
        );
    });
    app.ui.print = form.clone();
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(4.0);
    // `None` when core would refuse the job: nothing to print then.
    let total = doc
        .as_ref()
        .map_or(Some(0), |d| total_labels(d, &form).ok());
    ui.horizontal(|ui| {
        icons::show(ui, "sparkle", 14.0, theme::pal().muted);
        let note = if app.ui.allow_agent_print {
            "print-agents-allowed"
        } else {
            "print-agents-note"
        };
        ui.label(
            RichText::new(app.i18n.t(note))
                .size(12.0)
                .color(theme::pal().muted),
        );
        theme::trailing(ui, |ui| {
            let label = app.i18n.t_args(
                "action-print-n",
                &[("count", Arg::Num(total.unwrap_or(0) as f64))],
            );
            // No printer, no print; and one print per click while the printer connects.
            let connecting = app.devices.connecting_to_print();
            let has_printer = !form.address.trim().is_empty() && !connecting;
            let can_print = has_printer && total.is_some();
            let print = ui
                .add_enabled_ui(can_print, |ui| {
                    icons::text_button(
                        ui,
                        "printer",
                        &label,
                        Some(theme::pal().primary),
                        Color32::WHITE,
                        None,
                    )
                })
                .inner;
            if can_print && print.clicked() && submit(app, &form, &connected) {
                close = true;
            }
            if !operator
                && icons::text_button(
                    ui,
                    "close",
                    &app.i18n.t("action-cancel"),
                    None,
                    theme::pal().text,
                    None,
                )
                .clicked()
            {
                close = true;
            }
        });
    });
    close
}

/// Fill the offsets from the ones last used with the form's printer, once per address, since
/// they correct the printer's own misalignment.
fn load_offsets(app: &LabelyApp, form: &mut PrintForm) {
    if form.offsets_for.as_deref() == Some(form.address.as_str()) {
        return;
    }
    let [x, y] = app
        .prefs
        .print_offsets
        .get(&form.address)
        .copied()
        .unwrap_or_default();
    form.offset_x_mm = x;
    form.offset_y_mm = y;
    form.offsets_for = Some(form.address.clone());
}

/// Remember the form's offsets for its printer.
fn save_offsets(app: &mut LabelyApp, form: &PrintForm) {
    let offsets = [form.offset_x_mm, form.offset_y_mm];
    let stored = app.prefs.print_offsets.get(&form.address).copied();
    if stored.unwrap_or_default() == offsets {
        return;
    }
    if offsets == [0.0, 0.0] {
        app.prefs.print_offsets.remove(&form.address);
    } else {
        app.prefs
            .print_offsets
            .insert(form.address.clone(), offsets);
    }
    app.save_prefs();
}

/// Queue the print job; true when it was queued. A printer that is not connected yet is
/// connected first, off the UI thread: the job is queued when that is through, the dialog is
/// still open and the document is the same, and the dialog closes then.
fn submit(
    app: &mut LabelyApp,
    form: &PrintForm,
    connected: &[labely_core::services::DeviceInfo],
) -> bool {
    if form.address.trim().is_empty() {
        return false;
    }
    let (Some(doc_id), Some(doc)) = (
        app.session.active_doc_id().map(str::to_owned),
        app.session.doc_arc(None),
    ) else {
        return false;
    };
    if !connected.iter().any(|d| d.address == form.address) {
        let then = crate::devices::AfterConnect {
            print: Some(Box::new(crate::devices::PendingPrint {
                doc_id,
                doc,
                form: form.clone(),
            })),
            ..Default::default()
        };
        crate::menu::connect(app, &form.address, then);
        return false;
    }
    submit_connected(app, &doc_id, form)
}

/// Queue the print job of `doc_id` on the form's printer, which is connected; true when it
/// was queued.
pub(crate) fn submit_connected(app: &mut LabelyApp, doc_id: &str, form: &PrintForm) -> bool {
    let mut p = json!({
        "doc_id": doc_id,
        "address": form.address,
        "copies": form.copies,
        "wait": false,
    });
    if form.density > 0 {
        p["density"] = json!(form.density);
    }
    let doc = app.session.doc(Some(doc_id));
    if doc.is_some_and(|d| d.data.is_some()) {
        // Keep in step with `job_pick`, which the dialog counts the labels from.
        if !form.records.trim().is_empty() {
            p["records"] = json!(form.records.trim());
        }
        if !form.copies_column.is_empty() {
            p["copies_column"] = json!(form.copies_column);
        }
    } else if form.count > 1 {
        p["count"] = json!(form.count);
    }
    if let Some(doc) = doc {
        let variables = form.job_variables(doc);
        if !variables.is_empty() {
            p["variables"] = json!(variables);
        }
    }
    if form.offset_x_mm != 0.0 {
        p["offset_x_mm"] = json!(form.offset_x_mm);
    }
    if form.offset_y_mm != 0.0 {
        p["offset_y_mm"] = json!(form.offset_y_mm);
    }
    if form.mirror {
        p["mirror"] = json!(true);
    }
    if form.rotate_180 {
        p["rotate_180"] = json!(true);
    }
    if form.grayscale && gray_printer(app, &form.address) {
        p["grayscale"] = json!(true);
    }
    if let Some(cut) = form.cut
        && cut_printer(app, &form.address, cut)
    {
        p["cut"] = json!(cut);
    }
    if app.run_reporting("print.submit", p).ok {
        save_offsets(app, form);
        app.set_status(app.i18n.t("status-queued"), false);
        app.ui.show_printers = true;
        true
    } else {
        false
    }
}

/// The connected printer at `address` prints gray levels.
fn gray_printer(app: &LabelyApp, address: &str) -> bool {
    app.session
        .services()
        .devices
        .connected()
        .iter()
        .any(|d| d.address == address && d.model.as_ref().is_some_and(|m| m.gray))
}

/// The connected printer at `address` accepts `cut`.
fn cut_printer(app: &LabelyApp, address: &str, cut: CutMode) -> bool {
    cut == CutMode::None
        || app
            .session
            .services()
            .devices
            .connected()
            .iter()
            .any(|d| d.address == address && d.model.as_ref().is_some_and(|m| m.cut.contains(&cut)))
}

/// The text key of a cut choice in the print dialog.
fn cut_key(cut: Option<CutMode>) -> &'static str {
    match cut {
        None => "print-cut-default",
        Some(CutMode::None) => "print-cut-none",
        Some(CutMode::Partial) => "print-cut-partial",
        Some(CutMode::Full) => "print-cut-full",
        Some(CutMode::Half) => "print-cut-half",
    }
}

/// Save, discard or keep a document with unsaved changes. While the window is closing
/// (`UiState::quit`), the document stays open: "Don’t save" only skips it, and "Cancel" or a
/// save that did not happen keeps the window.
fn confirm_close(app: &mut LabelyApp, ui: &mut Ui, doc_id: &str) -> bool {
    let name = app
        .session
        .doc(Some(doc_id))
        .map_or_else(String::new, |d| d.name.clone());
    ui.heading(app.i18n.t("close-title"));
    ui.label(
        app.i18n
            .t_args("close-unsaved", &[("name", Arg::Str(&name))]),
    );
    ui.add_space(8.0);
    let quitting = app.ui.quit.is_some();
    let mut done = false;
    ui.horizontal(|ui| {
        if ui.button(app.i18n.t("action-save")).clicked() {
            app.activate(doc_id);
            crate::menu::save(app);
            let saved = !app.session.is_dirty(Some(doc_id));
            if quitting {
                if !saved {
                    app.ui.quit = None;
                }
            } else if saved {
                app.close_doc(doc_id);
            }
            done = true;
        }
        if ui.button(app.i18n.t("action-discard")).clicked() {
            match &mut app.ui.quit {
                Some(quit) => quit.discard.push(doc_id.to_owned()),
                None => app.close_doc(doc_id),
            }
            done = true;
        }
        if ui.button(app.i18n.t("action-cancel")).clicked() {
            app.ui.quit = None;
            done = true;
        }
    });
    done
}

/// Quit although print jobs are queued or printing? Goes away when they finish.
fn confirm_quit(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    if !app.session.jobs().is_busy() {
        return true;
    }
    ui.heading(app.i18n.t("quit-jobs-title"));
    ui.label(app.i18n.t("quit-jobs-text"));
    ui.add_space(8.0);
    let mut done = false;
    ui.horizontal(|ui| {
        if ui.button(app.i18n.t("action-quit")).clicked() {
            if let Some(quit) = &mut app.ui.quit {
                quit.stop_jobs = true;
            }
            done = true;
        }
        if ui.button(app.i18n.t("action-cancel")).clicked() {
            app.ui.quit = None;
            done = true;
        }
    });
    done
}

/// The quit waits for an export, which is never cut off; "Cancel" keeps the studio open.
fn quit_export(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    if !app.work.running(Kind::Export) {
        return true;
    }
    ui.heading(app.i18n.t("status-exporting"));
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0));
        ui.label(app.i18n.t("quit-export-text"));
    });
    ui.add_space(8.0);
    let cancel = ui.button(app.i18n.t("action-cancel")).clicked();
    if cancel {
        app.ui.quit = None;
    }
    cancel
}

/// Restore the unsaved documents a crashed studio left, or delete the copies? (ADR-0046)
fn recover(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    if app.recovery.found().is_empty() {
        return true;
    }
    ui.heading(app.i18n.t("recover-title"));
    ui.label(app.i18n.t("recover-text"));
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .max_height(180.0)
        .show(ui, |ui| {
            for found in app.recovery.found() {
                ui.label(RichText::new(&found.name).strong());
                if let Some(path) = &found.path {
                    ui.label(RichText::new(path.display().to_string()).weak().small());
                }
            }
        });
    ui.add_space(8.0);
    let mut done = false;
    ui.horizontal(|ui| {
        if ui.button(app.i18n.t("recover-restore")).clicked() {
            app.restore_recovered();
            done = true;
        }
        if ui.button(app.i18n.t("recover-discard")).clicked() {
            app.recovery.discard();
            done = true;
        }
    });
    done
}

fn about(app: &mut LabelyApp, ui: &mut Ui) -> bool {
    ui.heading("Labely");
    ui.label(format!(
        "{} {}",
        app.i18n.t("about-version"),
        env!("CARGO_PKG_VERSION")
    ));
    ui.label(app.i18n.t("about-text"));
    if let Some(h) = &app.mcp {
        ui.label(format!("MCP: {}", h.url));
        ui.label(format!("{}", h.conn_path.display()));
    }
    ui.button(app.i18n.t("action-close")).clicked()
}

fn print_preview(app: &LabelyApp, ui: &mut Ui, form: &PrintForm, area: egui::Rect) {
    let Some(r) = &app.raster else {
        return;
    };
    let (w, h) = (r.size[0] as f32, r.size[1] as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let scale = (area.width() / w).min(area.height() / h).min(2.0);
    // Mirroring flips x; a 180° turn flips both axes.
    let flip_x = form.mirror != form.rotate_180;
    let flip_y = form.rotate_180;
    let (u0, u1) = if flip_x { (1.0, 0.0) } else { (0.0, 1.0) };
    let (v0, v1) = if flip_y { (1.0, 0.0) } else { (0.0, 1.0) };
    let rect = egui::Rect::from_center_size(area.center(), vec2(w * scale, h * scale));
    ui.painter().add(
        egui::Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(28),
        }
        .as_shape(rect, CornerRadius::same(6)),
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), Color32::WHITE);
    egui::Image::new((r.texture.id(), rect.size()))
        .uv(egui::Rect::from_min_max(
            egui::pos2(u0, v0),
            egui::pos2(u1, v1),
        ))
        .paint_at(ui, rect);
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_targets() {
        let f = super::ExportForm {
            pdf: false,
            dpi: 300,
            all: true,
            path: "/x/Tag.png".into(),
            sheet: super::SheetForm::default(),
            job: None,
        };
        assert_eq!(f.target(None), "/x/Tag.png");
        // The record suffix rebuilds the file name, so it uses the platform separator.
        let expected = std::path::Path::new("/x").join("Tag-007.png");
        assert_eq!(f.target(Some(7)), expected.display().to_string());
        let f = super::ExportForm {
            path: "/x/Tag-{record}".into(),
            ..f
        };
        assert_eq!(f.target(Some(12)), "/x/Tag-012.png");
        let f = super::ExportForm {
            pdf: true,
            path: "/x/Tag.png".into(),
            ..f
        };
        assert_eq!(f.target(None), "/x/Tag.pdf");
    }

    /// The sheet of the export form is the `sheet` of `export.pdf`: off sends none, and what
    /// is left automatic is left out.
    #[test]
    fn sheet_form_params() {
        let mut f = super::SheetForm::default();
        assert_eq!(f.params(), None);
        f.on = true;
        assert_eq!(
            f.params(),
            Some(serde_json::json!({"page": "a4", "gap_x_mm": 0.0, "gap_y_mm": 0.0, "start": 1}))
        );
        let f = super::SheetForm {
            page: 2,
            page_width_mm: 100.0,
            page_height_mm: 150.0,
            rows: 4,
            columns: 2,
            centred: false,
            margin_top_mm: 5.0,
            margin_left_mm: 7.5,
            gap_x_mm: 2.0,
            start: 3,
            ..f
        };
        let p = f.params().unwrap_or_default();
        assert_eq!(
            p,
            serde_json::json!({
                "page": "custom", "page_width_mm": 100.0, "page_height_mm": 150.0, "rows": 4,
                "columns": 2, "margin_top_mm": 5.0, "margin_left_mm": 7.5, "gap_x_mm": 2.0,
                "gap_y_mm": 0.0, "start": 3,
            })
        );
        // Core takes exactly these names.
        assert!(serde_json::from_value::<labely_core::sheet::SheetParams>(p).is_ok());
    }

    /// The count is core's: open ranges, `all`, en dashes and reversed ranges count, and what
    /// core refuses is an error and not zero labels.
    #[test]
    fn label_count_follows_core() {
        let mut doc = labely_core::Document::new("Count", labely_core::LabelSpec::default());
        doc.data = Some(labely_core::document::DataSource {
            origin: None,
            columns: vec!["n".into()],
            rows: (1..=100)
                .map(|r| vec![r.to_string()])
                .collect::<Vec<_>>()
                .into(),
        });
        let count = |records: &str| {
            let form = super::PrintForm {
                records: records.into(),
                ..Default::default()
            };
            super::total_labels(&doc, &form)
        };
        assert_eq!(count(""), Ok(100));
        assert_eq!(count("all"), Ok(100));
        assert_eq!(count("5-"), Ok(96));
        assert_eq!(count("5–7"), Ok(3));
        assert_eq!(count("7-5"), Ok(3));
        assert_eq!(count("1,3-4"), Ok(3));
        assert!(count("101").is_err());
        assert!(count("0").is_err());
        assert!(count("x").is_err());
        // Copies from a column are read from the picked rows.
        let form = super::PrintForm {
            records: "99-".into(),
            copies_column: "n".into(),
            ..Default::default()
        };
        assert_eq!(super::total_labels(&doc, &form), Ok(199));
    }

    /// A copies column counts as `print.submit` reads it: an empty cell and 0 skip the record,
    /// and a cell core refuses, a job over the limit and a job of nothing are errors.
    #[test]
    fn label_count_follows_core_copies_column() {
        let doc = |cells: &[&str]| {
            let mut doc = labely_core::Document::new("Count", labely_core::LabelSpec::default());
            doc.data = Some(labely_core::document::DataSource {
                origin: None,
                columns: vec!["n".into()],
                rows: cells
                    .iter()
                    .map(|c| vec![(*c).to_string()])
                    .collect::<Vec<_>>()
                    .into(),
            });
            doc
        };
        let count = |cells: &[&str], records: &str| {
            let form = super::PrintForm {
                records: records.into(),
                copies: 3,
                copies_column: "n".into(),
                ..Default::default()
            };
            super::total_labels(&doc(cells), &form)
        };
        // The column overrides the form's copies; empty and 0 print nothing.
        assert_eq!(count(&["2", "", " 4 ", "0"], ""), Ok(6));
        assert_eq!(count(&["2", "", "x"], "1-2"), Ok(2));
        assert_eq!(
            count(&["2", "", "x"], ""),
            Err("record 3: copies `x` in column `n` is not 0–999".into())
        );
        assert!(count(&["-1"], "").is_err());
        assert!(count(&["5000"], "").is_err());
        assert_eq!(
            count(&["999"; 6], ""),
            Err("the job has 5994 labels; at most 5000 are printed at once".into())
        );
        assert_eq!(count(&["999"; 5], ""), Ok(4995));
        assert_eq!(
            count(&["", "0"], ""),
            Err("every selected record has 0 copies; nothing to print".into())
        );
        // Without a column every record has the form's copies.
        let form = super::PrintForm {
            copies: 3,
            ..Default::default()
        };
        assert_eq!(super::total_labels(&doc(&["", "x"]), &form), Ok(6));
    }
}
