//! Modal dialogs: which one is open, new document, closing and quitting, recovery, about.

use egui::{Color32, Context, CornerRadius, Margin, Modal, RichText, Sense, Stroke, Ui, vec2};
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::work::Kind;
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

/// Show the open dialog, if any.
pub fn show(app: &mut LabelyApp, ctx: &Context) {
    // A copy: what a dialog shows may ask which one is open ([`crate::print::print_form_shown`]).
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
            Dialog::Print => crate::print::print(app, ui),
            Dialog::Export(f) => crate::export::export(app, ui, f),
            Dialog::PdfImport(f) => crate::pdf_import::show(app, ui, f),
            Dialog::About => about(app, ui),
            Dialog::Share(v) => crate::share::show(app, ui, v),
            Dialog::OpenLink(text) => crate::share::show_open(app, ui, text),
            Dialog::ConfirmClose(doc_id) => confirm_close(app, ui, doc_id),
            Dialog::ConfirmEdit => crate::print::confirm_edit(app, ui),
            Dialog::ConfirmQuit => confirm_quit(app, ui),
            Dialog::QuitExport => quit_export(app, ui),
            Dialog::Recover => recover(app, ui),
        };
    });
    app.ui.dialog = if close {
        app.ui.dialog_next.pop_front()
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
                            crate::widgets::field(ui, &pre, &mut f.width_mm, Some(units), "", w);
                        r.on_hover_text(app.i18n.t("prop-width-mm"));
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(app.i18n.t("prop-height-mm")).font(theme::bold(12.5)),
                        );
                        let pre = app.i18n.t("field-height");
                        let r =
                            crate::widgets::field(ui, &pre, &mut f.height_mm, Some(units), "", w);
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
                            crate::widgets::segmented(ui, &items, usize::from(portrait))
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
