//! The print form: the print dialog (design screen 3), the operator screen (ADR-0058) and the
//! job they queue.

use std::collections::BTreeMap;

use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, Ui, vec2};
use labely_core::commands::device::JobPick;
use labely_core::services::CutMode;
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::dialogs::dialog_header;
use crate::{icons, theme, widgets};

/// Print dialog state that is the same for every document; the rest is in [`DocPrint`].
#[derive(Debug, Clone, PartialEq)]
pub struct PrintForm {
    pub address: String,
    pub copies: u16,
    /// 0 = model default.
    pub density: u8,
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
    /// Address whose saved offsets are loaded into the form.
    pub offsets_for: Option<String>,
}

impl Default for PrintForm {
    fn default() -> Self {
        Self {
            // Empty until a printer is picked: a job must never go to a printer the user did
            // not choose. `fake:<dir>` is only ever typed in or set by tests.
            address: String::new(),
            copies: 1,
            density: 0,
            count: 1,
            offset_x_mm: 0.0,
            offset_y_mm: 0.0,
            mirror: false,
            rotate_180: false,
            grayscale: false,
            cut: None,
            offsets_for: None,
        }
    }
}

/// The part of the print form that means something for one document only; it stays with the
/// document ([`crate::doc_view::DocView`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocPrint {
    /// Data records, e.g. `1,3,5-7`; empty = all.
    pub records: String,
    /// Data column holding the copies of each record; empty = `copies` for every record.
    pub copies_column: String,
    /// What was typed for the variables asked at print time, by name (issue #212). Job
    /// parameters: they never reach the document.
    pub variables: BTreeMap<String, String>,
}

impl DocPrint {
    pub(crate) const fn new() -> Self {
        Self {
            records: String::new(),
            copies_column: String::new(),
            variables: BTreeMap::new(),
        }
    }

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

/// What the form asks `print.submit` to print: the parameters [`submit_connected`] sends.
fn job_pick<'a>(doc: &labely_core::Document, form: &PrintForm, own: &'a DocPrint) -> JobPick<'a> {
    let records = own.records.trim();
    let data = doc.data.is_some();
    JobPick {
        records: (data && !records.is_empty()).then_some(records),
        count: (!data && form.count > 1).then_some(form.count),
        copies: Some(form.copies),
        copies_column: (data && !own.copies_column.is_empty())
            .then_some(own.copies_column.as_str()),
    }
}

/// How many labels the form prints for `doc`, or why `print.submit` would refuse the job.
/// Core plans the job, so the count and the reason are the ones the job will have.
fn total_labels(
    doc: &labely_core::Document,
    form: &PrintForm,
    own: &DocPrint,
) -> Result<u64, String> {
    labely_core::commands::device::print_total(doc, job_pick(doc, form, own)).map_err(|e| e.message)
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
    app.doc_view_mut().print.variables.clear();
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
    own: &mut DocPrint,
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
                let mut text = own.variables.get(&v.name).unwrap_or(&v.value).clone();
                let r = ui
                    .add(egui::TextEdit::singleline(&mut text).desired_width(360.0))
                    .labelled_by(l);
                if r.changed() {
                    own.variables.insert(v.name, text);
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
pub(crate) fn print(app: &mut LabelyApp, ui: &mut Ui) -> bool {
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
pub(crate) fn confirm_edit(app: &mut LabelyApp, ui: &mut Ui) -> bool {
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
    let connected = app.session.services().devices.connected();
    let mut form = app.ui.print.clone();
    let mut own = app.doc_view().print.clone();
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
                    ui.scope(|ui| asked_fields(app, ui, doc, &mut own, operator));
                }
                // The preview shows what was typed, in the frame it was typed in.
                app.doc_view_mut()
                    .print
                    .variables
                    .clone_from(&own.variables);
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
                            let mut record = app.doc_view().record.clamp(1, n);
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
                            app.doc_view_mut().record = record;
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
                        if !own.copies_column.is_empty() && !columns.contains(&own.copies_column) {
                            own.copies_column.clear();
                        }
                        let l = caption(ui, &app.i18n.t("print-copies-column"));
                        let none = app.i18n.t("print-copies-column-none");
                        let shown = if own.copies_column.is_empty() {
                            none.clone()
                        } else {
                            own.copies_column.clone()
                        };
                        egui::ComboBox::from_id_salt("print-copies-column")
                            .selected_text(shown)
                            .width(ui.available_width() - 28.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut own.copies_column, String::new(), none);
                                for c in &columns {
                                    ui.selectable_value(&mut own.copies_column, c.clone(), c);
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
                        egui::TextEdit::singleline(&mut own.records)
                            .hint_text(app.i18n.t("print-records-hint"))
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(l);
                    // Core's reason when it would refuse the job, else the hint.
                    match doc.as_ref().map(|d| total_labels(d, &form, &own)) {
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
                } else if let Some(Err(e)) = doc.as_ref().map(|d| total_labels(d, &form, &own)) {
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
                                    widgets::length_drag(&mut mm, app.units())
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
                    .and_then(|d| total_labels(d, &form, &own).ok())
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
    app.doc_view_mut().print = own.clone();
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(4.0);
    // `None` when core would refuse the job: nothing to print then.
    let total = doc
        .as_ref()
        .map_or(Some(0), |d| total_labels(d, &form, &own).ok());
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
            if can_print && print.clicked() && submit(app, &form, &own, &connected) {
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
    own: &DocPrint,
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
                own: own.clone(),
            })),
            ..Default::default()
        };
        crate::menu::connect(app, &form.address, then);
        return false;
    }
    submit_connected(app, &doc_id, form, own)
}

/// Queue the print job of `doc_id` on the form's printer, which is connected; true when it
/// was queued.
pub(crate) fn submit_connected(
    app: &mut LabelyApp,
    doc_id: &str,
    form: &PrintForm,
    own: &DocPrint,
) -> bool {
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
        if !own.records.trim().is_empty() {
            p["records"] = json!(own.records.trim());
        }
        if !own.copies_column.is_empty() {
            p["copies_column"] = json!(own.copies_column);
        }
    } else if form.count > 1 {
        p["count"] = json!(form.count);
    }
    if let Some(doc) = doc {
        let variables = own.job_variables(doc);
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
            let own = super::DocPrint {
                records: records.into(),
                ..Default::default()
            };
            super::total_labels(&doc, &Default::default(), &own)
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
        let own = super::DocPrint {
            records: "99-".into(),
            copies_column: "n".into(),
            ..Default::default()
        };
        assert_eq!(
            super::total_labels(&doc, &Default::default(), &own),
            Ok(199)
        );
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
                copies: 3,
                ..Default::default()
            };
            let own = super::DocPrint {
                records: records.into(),
                copies_column: "n".into(),
                ..Default::default()
            };
            super::total_labels(&doc(cells), &form, &own)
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
        assert_eq!(
            super::total_labels(&doc(&["", "x"]), &form, &Default::default()),
            Ok(6)
        );
    }
}
