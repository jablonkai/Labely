//! Inspector sections of the redesign (design screens 2 and 5): compact position fields, text
//! style, arrange, and the label tab (size, paper, printer, grid, check). Every change is a
//! `element.set_props` or `doc.set_label` edit, as before.

use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, Ui, vec2};
use labely_core::document::{LabelSpec, TailSide};
use labely_core::gs1::{self, Field, Problem, ProblemKind};
use labely_core::qr::{self, Content, Kind, Security};
use labely_core::{Document, Element, InkColor};
use labely_i18n::Arg;
use serde_json::{Map, Value, json};

use crate::app::LabelyApp;
use crate::prefs::Units;
use crate::{icons, menu, panels, theme};

/// Edits collected while drawing; applied after the frame's widgets.
pub type Edits = Vec<(String, Value)>;

/// Bordered numeric field with a short prefix and a unit; returns the drag response.
pub fn field(
    ui: &mut Ui,
    prefix: &str,
    value: &mut f64,
    units: Option<Units>,
    suffix: &str,
    width: f32,
) -> egui::Response {
    let inner = egui::Frame::new()
        .fill(theme::pal().surface)
        .stroke(Stroke::new(1.0, theme::pal().border))
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.set_width(width - 22.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let lbl = ui
                    .label(RichText::new(prefix).size(11.5).color(theme::pal().muted))
                    .id;
                let v = ui.visuals_mut();
                for w in [
                    &mut v.widgets.inactive,
                    &mut v.widgets.hovered,
                    &mut v.widgets.active,
                ] {
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_fill = Color32::TRANSPARENT;
                    w.bg_stroke = Stroke::NONE;
                }
                let drag = match units {
                    Some(u) => panels::length_drag(value, u),
                    None => egui::DragValue::new(value)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(suffix.to_owned()),
                };
                ui.add_sized([ui.available_width(), 24.0], drag)
                    .labelled_by(lbl)
            })
            .inner
        });
    inner.inner
}

/// iOS-style switch; returns its response (changed when flipped).
pub fn switch(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(34.0, 18.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, "")
    });
    let t = ui.ctx().animate_bool_responsive(resp.id, value);
    let bg = if value {
        theme::pal().primary
    } else {
        theme::pal().border
    };
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    let x = egui::lerp(rect.left() + 9.0..=rect.right() - 9.0, t);
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 7.0, Color32::WHITE);
    resp
}

/// A label on the left and a switch on the right; true when flipped.
pub fn switch_row(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        let lbl = ui.label(RichText::new(label).color(theme::pal().text2)).id;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            switch(ui, on).labelled_by(lbl).changed()
        })
        .inner
    })
    .inner
}

/// Segmented control; returns the picked index when it changes.
pub fn segmented(ui: &mut Ui, items: &[(String, Option<&str>)], selected: usize) -> Option<usize> {
    let mut picked = None;
    egui::Frame::new()
        .fill(theme::pal().bg)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let n = items.len().max(1) as f32;
                let w = ((ui.available_width() - 2.0 * (n - 1.0)) / n).max(28.0);
                for (i, (text, icon)) in items.iter().enumerate() {
                    let active = i == selected;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                    let label = text.clone();
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, active, &label)
                    });
                    if active {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(6), theme::pal().surface);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(6),
                            theme::pal().border_soft,
                        );
                    }
                    let fg = if active {
                        theme::pal().text
                    } else {
                        theme::pal().muted
                    };
                    match icon {
                        Some(name) => {
                            icons::paint(
                                ui.painter(),
                                egui::Rect::from_center_size(rect.center(), vec2(16.0, 16.0)),
                                name,
                                fg,
                                1.6,
                            );
                            resp.clone().on_hover_text(text);
                        }
                        None => {
                            theme::fit_text(
                                ui.painter(),
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                text,
                                if active {
                                    theme::bold(12.5)
                                } else {
                                    theme::regular(12.5)
                                },
                                fg,
                                rect.width() - 8.0,
                            );
                        }
                    }
                    if resp.clicked() && !active {
                        picked = Some(i);
                    }
                }
            });
        });
    picked
}

fn divider(ui: &mut Ui) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [r.left_center(), r.right_center()],
        Stroke::new(1.0, theme::pal().border_soft),
    );
    ui.add_space(4.0);
}

fn num(whole: &Value, key: &str) -> f64 {
    whole.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Name, X / Y / width / height, rotation with quarter turn, flips.
pub fn frame_section(app: &mut LabelyApp, ui: &mut Ui, whole: &Value, edits: &mut Edits) {
    theme::section(ui, &app.i18n.t("props-frame"));
    let units = app.units();
    let gap = 8.0;
    let w = (ui.available_width() - gap) / 2.0;
    let mut name = whole
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-name")).color(theme::pal().text2))
            .id;
        if ui
            .add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY))
            .labelled_by(lbl)
            .changed()
        {
            edits.push(("name".into(), json!(name)));
        }
    });
    for pair in [["x_mm", "y_mm"], ["width_mm", "height_mm"]] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for key in pair {
                let mut v = num(whole, key);
                let prefix = app
                    .i18n
                    .t(&format!("field-{}", key.trim_end_matches("_mm")));
                if field(ui, &prefix, &mut v, Some(units), "", w).changed() {
                    edits.push((key.into(), json!(v)));
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut deg = num(whole, "rotation_deg");
        if field(ui, &app.i18n.t("field-rotation"), &mut deg, None, "°", w)
            .on_hover_text(app.i18n.t("prop-rotation-deg"))
            .changed()
        {
            edits.push(("rotation_deg".into(), json!(deg)));
        }
        let turn = app.i18n.t("action-rotate-quarter");
        if icons::button(ui, "rotate", &turn, false).clicked() {
            edits.push(("rotation_deg".into(), json!((deg + 90.0).rem_euclid(360.0))));
        }
        for (key, icon) in [("flip_h", "flip"), ("flip_v", "flip_v")] {
            let on = whole.get(key).and_then(Value::as_bool).unwrap_or(false);
            let tip = app.i18n.t(&format!("prop-{}", key.replace('_', "-")));
            if icons::button(ui, icon, &tip, on).clicked() {
                edits.push((key.into(), json!(!on)));
            }
        }
    });
    divider(ui);
}

/// Font, size, bold / italic / underline, alignment and fit of a text element.
pub fn text_section(app: &mut LabelyApp, ui: &mut Ui, whole: &Value, edits: &mut Edits) {
    theme::section(ui, &app.i18n.t("props-text"));
    let mut names = app.session.services().renderer.fonts();
    let cur = whole
        .get("font_family")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if !cur.is_empty() && !names.contains(&cur) {
        names.insert(0, cur.clone());
    }
    let mut pick = cur.clone();
    let gap = 8.0;
    let full = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-font")).color(theme::pal().text2))
            .id;
        egui::ComboBox::from_id_salt("font")
            .selected_text(cur.clone())
            .width(ui.available_width() - 28.0)
            .show_ui(ui, |ui| {
                for n in &names {
                    ui.selectable_value(&mut pick, n.clone(), n);
                }
            })
            .response
            .labelled_by(lbl);
    });
    if pick != cur {
        edits.push(("font_family".into(), json!(pick)));
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let mut size = num(whole, "font_size_pt");
        let w = (full - gap) / 2.0;
        if field(ui, &app.i18n.t("field-size"), &mut size, None, " pt", w).changed() {
            edits.push(("font_size_pt".into(), json!(size.max(1.0))));
        }
    });
    ui.horizontal(|ui| {
        let fits = ["none", "shrink", "fill"];
        let fit = whole.get("fit").and_then(Value::as_str).unwrap_or("none");
        let mut pick = fit.to_owned();
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-fit")).color(theme::pal().text2))
            .id;
        egui::ComboBox::from_id_salt("text-fit")
            .selected_text(app.i18n.t(&format!("fit-{fit}")))
            .width(ui.available_width() - 28.0)
            .show_ui(ui, |ui| {
                for f in fits {
                    ui.selectable_value(&mut pick, f.to_owned(), app.i18n.t(&format!("fit-{f}")));
                }
            })
            .response
            .labelled_by(lbl);
        if pick != fit {
            edits.push(("fit".into(), json!(pick)));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let w = (full - gap) / 2.0;
        ui.allocate_ui(vec2(w, 32.0), |ui| {
            let styles = ["bold", "italic", "underline"];
            let on: Vec<bool> = styles
                .iter()
                .map(|k| whole.get(*k).and_then(Value::as_bool).unwrap_or(false))
                .collect();
            egui::Frame::new()
                .fill(theme::pal().bg)
                .corner_radius(CornerRadius::same(theme::RADIUS))
                .inner_margin(Margin::same(3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, k) in styles.iter().enumerate() {
                            let tip = app.i18n.t(&format!("prop-{k}"));
                            if icons::button_sized(ui, k, &tip, on[i], 26.0).clicked() {
                                edits.push(((*k).into(), json!(!on[i])));
                            }
                        }
                    });
                });
        });
        let align = whole.get("align").and_then(Value::as_str).unwrap_or("left");
        let order = ["left", "center", "right", "justify"];
        let items: Vec<(String, Option<&str>)> = order
            .iter()
            .zip(["t_left", "t_center", "t_right", "t_justify"])
            .map(|(a, i)| (app.i18n.t(&format!("halign-{a}")), Some(i)))
            .collect();
        let sel = order.iter().position(|a| *a == align).unwrap_or(0);
        if let Some(i) = segmented(ui, &items, sel) {
            edits.push(("align".into(), json!(order[i])));
        }
    });
    divider(ui);
}

const SYMBOLOGIES: &[(&str, &str)] = &[
    ("code128", "Code 128"),
    ("code128_a", "Code 128 A"),
    ("code128_b", "Code 128 B"),
    ("code128_c", "Code 128 C"),
    ("gs1_128", "GS1-128"),
    ("code39", "Code 39"),
    ("code93", "Code 93"),
    ("ean13", "EAN-13"),
    ("ean8", "EAN-8"),
    ("upc_a", "UPC-A"),
    ("upc_e", "UPC-E"),
    ("itf", "ITF"),
    ("itf14", "ITF-14"),
    ("codabar", "Codabar"),
    ("msi", "MSI Mod 10"),
    ("msi_1010", "MSI Mod 10/10"),
    ("msi_plain", "MSI"),
];

/// Modulo-10 check digit of EAN/UPC data without its last digit.
fn gtin_check(body: &str) -> Option<u32> {
    let mut sum = 0;
    for (i, c) in body.chars().rev().enumerate() {
        let d = c.to_digit(10)?;
        sum += if i % 2 == 0 { d * 3 } else { d };
    }
    Some((10 - sum % 10) % 10)
}

/// `Some(Ok(check digit))` when EAN/UPC data is complete and valid, `Some(Err(()))` when it
/// is not, `None` for other symbologies or bound data.
fn gtin_status(symbology: &str, data: &str) -> Option<Result<u32, ()>> {
    let len = match symbology {
        "ean13" => 13,
        "ean8" => 8,
        "upc_a" => 12,
        _ => return None,
    };
    if data.contains("{{") {
        return None;
    }
    let n = data.chars().count();
    if n != len || !data.chars().all(|c| c.is_ascii_digit()) {
        return (n != len - 1 || !data.chars().all(|c| c.is_ascii_digit())).then_some(Err(()));
    }
    let (body, last) = data.split_at(len - 1);
    match (
        gtin_check(body),
        last.chars().next().and_then(|c| c.to_digit(10)),
    ) {
        (Some(c), Some(l)) if c == l => Some(Ok(c)),
        _ => Some(Err(())),
    }
}

/// Barcode: type, value with an EAN/UPC check, readable text and its place.
pub fn barcode_section(app: &mut LabelyApp, ui: &mut Ui, whole: &Value, edits: &mut Edits) {
    theme::section(ui, &app.i18n.t("props-barcode"));
    let sym = whole
        .get("symbology")
        .and_then(Value::as_str)
        .unwrap_or("code128")
        .to_owned();
    let shown = SYMBOLOGIES
        .iter()
        .find(|(k, _)| *k == sym)
        .map_or(sym.as_str(), |(_, v)| v)
        .to_owned();
    let mut pick = sym.clone();
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-symbology")).color(theme::pal().text2))
            .id;
        egui::ComboBox::from_id_salt("symbology")
            .selected_text(shown)
            .width(ui.available_width() - 28.0)
            .show_ui(ui, |ui| {
                for (k, v) in SYMBOLOGIES {
                    ui.selectable_value(&mut pick, (*k).to_owned(), *v);
                }
            })
            .response
            .labelled_by(lbl);
    });
    if pick != sym {
        edits.push(("symbology".into(), json!(pick)));
    }
    let data = whole
        .get("data")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mut text = data.clone();
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-value")).color(theme::pal().text2))
            .id;
        if ui
            .add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
            .labelled_by(lbl)
            .changed()
        {
            edits.push(("data".into(), json!(text)));
        }
    });
    match gtin_status(&sym, &data) {
        Some(Ok(c)) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                icons::show(ui, "check", 13.0, theme::pal().green);
                ui.label(
                    RichText::new(
                        app.i18n
                            .t_args("barcode-valid", &[("digit", Arg::Num(f64::from(c)))]),
                    )
                    .size(11.5)
                    .color(theme::pal().green),
                );
            });
        }
        Some(Err(())) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                icons::show(ui, "warn", 13.0, theme::pal().amber);
                ui.label(
                    RichText::new(app.i18n.t("barcode-invalid"))
                        .size(11.5)
                        .color(theme::pal().amber),
                );
            });
        }
        None => {}
    }
    if sym == "gs1_128" {
        gs1_section(app, ui, &data, edits);
        divider(ui);
    }
    let hr = whole
        .get("human_readable")
        .and_then(Value::as_str)
        .unwrap_or("below")
        .to_owned();
    let mut readable = hr != "none";
    if switch_row(ui, &app.i18n.t("prop-readable"), &mut readable) {
        edits.push((
            "human_readable".into(),
            json!(if readable { "below" } else { "none" }),
        ));
    }
    if readable {
        ui.horizontal(|ui| {
            ui.label(RichText::new(app.i18n.t("prop-text-place")).color(theme::pal().text2));
            ui.add_space((ui.available_width() - 150.0).max(0.0));
            let items = [
                (app.i18n.t("place-below"), None),
                (app.i18n.t("place-above"), None),
            ];
            if let Some(i) = segmented(ui, &items, usize::from(hr == "above")) {
                let v = if i == 1 { "above" } else { "below" };
                edits.push(("human_readable".into(), json!(v)));
            }
        });
    }
}

/// The studio text of a GS1 problem. Core messages stay English for agents (ADR-0009).
pub fn gs1_problem_text(i18n: &labely_i18n::I18n, p: &Problem) -> String {
    let key = match p.kind {
        ProblemKind::Syntax => "gs1-problem-syntax",
        ProblemKind::UnknownAi => "gs1-problem-unknown-ai",
        ProblemKind::Length => "gs1-problem-length",
        ProblemKind::Digits => "gs1-problem-digits",
        ProblemKind::Charset => "gs1-problem-charset",
        ProblemKind::CheckDigit => "gs1-problem-check-digit",
        ProblemKind::Date => "gs1-problem-date",
    };
    i18n.t_args(
        key,
        &[
            ("ai", Arg::Str(p.ai.as_deref().unwrap_or(""))),
            ("expected", Arg::Str(p.expected.as_deref().unwrap_or(""))),
        ],
    )
}

/// `(01) GTIN (Global Trade Item Number)`, with the localised title when the AI is known.
fn gs1_ai_label(i18n: &labely_i18n::I18n, ai: &str) -> String {
    match gs1::lookup(ai) {
        Some(d) => format!("({ai}) {}", i18n.t(&format!("gs1-ai-{}", d.key))),
        None => format!("({ai})"),
    }
}

/// One status line under a GS1 field: amber for a warning, red for an error.
fn gs1_status(ui: &mut Ui, text: &str, error: bool) {
    let color = if error {
        theme::pal().red
    } else {
        theme::pal().amber
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        icons::show(ui, "warn", 13.0, color);
        ui.label(RichText::new(text).size(11.5).color(color));
    });
}

/// AIs offered first when a field is added.
const GS1_NEW_AIS: &[&str] = &["01", "10", "17", "21", "11", "15", "3103", "00", "37"];

/// GS1 data as a list of AI fields (ADR-0056): pick the AI, type the value, reorder or remove,
/// with the rules of `labely_core::gs1` checked live. Every change writes the bracketed
/// element string to `data`, the same `element.set_props` edit as typing it.
pub fn gs1_section(app: &mut LabelyApp, ui: &mut Ui, data: &str, edits: &mut Edits) {
    divider(ui);
    theme::section(ui, &app.i18n.t("props-gs1"));
    let mut fields = if data.trim().is_empty() {
        Vec::new()
    } else {
        match gs1::parse(data) {
            Ok(f) => f,
            Err(p) => {
                gs1_status(ui, &gs1_problem_text(&app.i18n, &p), true);
                return;
            }
        }
    };
    let i18n = &app.i18n;
    let mut changed = false;
    // (index, -1 up / +1 down / 0 remove)
    let mut moved: Option<(usize, i8)> = None;
    let count = fields.len();
    for (i, f) in fields.iter_mut().enumerate() {
        ui.push_id(("gs1", i), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let def = gs1::lookup(&f.ai);
                let decimals = def.and_then(|d| d.decimals);
                let reserve = 3.0 * 26.0 + if decimals.is_some() { 46.0 } else { 0.0 } + 6.0;
                let shown = gs1_ai_label(i18n, &f.ai);
                let r = egui::ComboBox::from_id_salt("gs1-ai")
                    .selected_text(shown.clone())
                    .width((ui.available_width() - reserve).max(60.0))
                    .show_ui(ui, |ui| {
                        for (name, d) in gs1::ai_names() {
                            let ai = match d.decimals {
                                // Keep the decimal digit when switching between such AIs.
                                Some(max) => {
                                    let n = f.ai.get(3..4).filter(|n| {
                                        n.bytes().all(|b| b.is_ascii_digit() && b - b'0' <= max)
                                    });
                                    format!("{}{}", d.ai, n.unwrap_or("0"))
                                }
                                None => d.ai.to_owned(),
                            };
                            let text = format!("({name}) {}", i18n.t(&format!("gs1-ai-{}", d.key)));
                            let on = def.is_some_and(|cur| cur.ai == d.ai);
                            if ui.selectable_label(on, text).clicked() && ai != f.ai {
                                f.ai = ai;
                                changed = true;
                            }
                        }
                    })
                    .response;
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &shown));
                if let (Some(d), Some(max)) = (def, decimals) {
                    let mut n = f.ai.bytes().last().map_or(0, |b| b.saturating_sub(b'0'));
                    let r = ui
                        .add(egui::DragValue::new(&mut n).range(0..=max).prefix(", "))
                        .on_hover_text(i18n.t("gs1-decimals"));
                    if r.changed() {
                        f.ai = format!("{}{n}", d.ai);
                        changed = true;
                    }
                }
                ui.add_enabled_ui(i > 0, |ui| {
                    if icons::button_sized(ui, "up", &i18n.t("gs1-move-up"), false, 24.0).clicked()
                    {
                        moved = Some((i, -1));
                    }
                });
                ui.add_enabled_ui(i + 1 < count, |ui| {
                    if icons::button_sized(ui, "down", &i18n.t("gs1-move-down"), false, 24.0)
                        .clicked()
                    {
                        moved = Some((i, 1));
                    }
                });
                if icons::button_sized(ui, "close", &i18n.t("gs1-remove"), false, 24.0).clicked() {
                    moved = Some((i, 0));
                }
            });
            let mut value = f.value.clone();
            let lbl = gs1_ai_label(i18n, &f.ai);
            let r = ui.add(
                egui::TextEdit::singleline(&mut value)
                    .id_salt("gs1-value")
                    .desired_width(f32::INFINITY),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &lbl));
            if r.changed() {
                f.value = value;
                changed = true;
            }
            if let Some(p) = gs1::validate(f) {
                gs1_status(ui, &gs1_problem_text(i18n, &p), p.is_error());
            }
            ui.add_space(4.0);
        });
    }
    match moved {
        Some((i, 0)) => {
            fields.remove(i);
            changed = true;
        }
        Some((i, -1)) if i > 0 => {
            fields.swap(i, i - 1);
            changed = true;
        }
        Some((i, 1)) if i + 1 < fields.len() => {
            fields.swap(i, i + 1);
            changed = true;
        }
        _ => {}
    }
    let label = i18n.t("gs1-add");
    if icons::text_button(ui, "plus", &label, None, theme::pal().text2, None).clicked() {
        let ai = GS1_NEW_AIS
            .iter()
            .find(|a| !fields.iter().any(|f| f.ai == **a))
            .unwrap_or(&"10");
        fields.push(Field {
            ai: (*ai).to_owned(),
            value: String::new(),
        });
        changed = true;
    }
    if !fields.is_empty() && fields.iter().all(|f| gs1::validate(f).is_none()) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            icons::show(ui, "check", 13.0, theme::pal().green);
            ui.label(
                RichText::new(i18n.t("gs1-valid"))
                    .size(11.5)
                    .color(theme::pal().green),
            );
        });
    }
    if changed {
        edits.push(("data".into(), json!(gs1::build(&fields))));
    }
}

/// What the content helper shows for one code: the data it last saw, the fields read from
/// it or typed since, and whether rebuilding the fields gives that data back.
#[derive(Clone)]
struct QrState {
    data: String,
    content: Content,
    exact: bool,
}

/// The studio text of a content problem. Core messages stay English for agents (ADR-0009).
pub fn qr_problem_text(i18n: &labely_i18n::I18n, c: &Content, p: &qr::Problem) -> String {
    let key = match p.kind {
        qr::ProblemKind::Empty if c.kind == Kind::Contact => "qr-problem-contact-empty",
        qr::ProblemKind::Empty => "qr-problem-empty",
        qr::ProblemKind::Email => "qr-problem-email",
        qr::ProblemKind::Phone => "qr-problem-phone",
        qr::ProblemKind::SsidLength => "qr-problem-ssid-length",
        qr::ProblemKind::PasswordLength if c.security == Security::Wep => "qr-problem-wep-length",
        qr::ProblemKind::PasswordLength => "qr-problem-wpa-length",
    };
    i18n.t(key)
}

/// A labelled text field of the content helper with its problem below; true when edited.
fn qr_field(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    multiline: bool,
    problem: Option<(String, bool)>,
) -> bool {
    ui.label(RichText::new(label).size(11.5).color(theme::pal().text2));
    let edit = if multiline {
        egui::TextEdit::multiline(value).desired_rows(2)
    } else {
        egui::TextEdit::singleline(value)
    };
    let r = ui.add(
        edit.id_salt(("qr-field", label))
            .desired_width(f32::INFINITY),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    if let Some((text, error)) = problem {
        gs1_status(ui, &text, error);
    }
    ui.add_space(2.0);
    r.changed()
}

/// The content helper of a QR, Data Matrix or Aztec code (ADR-0060): pick text, link, Wi-Fi,
/// contact, e-mail, phone or SMS and fill in its fields; each edit writes the escaped string
/// from `labely_core::qr::build` to `data`. Data the helper does not know shows as text, and
/// it is rewritten only when a field is edited.
pub fn qr_section(
    app: &mut LabelyApp,
    ui: &mut Ui,
    id: labely_core::ElementId,
    data: &str,
    edits: &mut Edits,
) {
    divider(ui);
    theme::section(ui, &app.i18n.t("props-qr"));
    // Element ids repeat between documents.
    let key = egui::Id::unique(("qr-content", app.session.active_doc_id(), id.0));
    let mut st = ui
        .data(|d| d.get_temp::<QrState>(key))
        .filter(|s| s.data == data)
        .unwrap_or_else(|| {
            let p = qr::parse(data);
            QrState {
                data: data.to_owned(),
                content: p.content,
                exact: p.exact,
            }
        });
    let i18n = &app.i18n;
    let kind_name = |k: Kind| i18n.t(&format!("qr-kind-{}", k.id()));
    let mut kind = st.content.kind;
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(i18n.t("qr-type")).color(theme::pal().text2))
            .id;
        let shown = kind_name(kind);
        let r = egui::ComboBox::from_id_salt("qr-kind")
            .selected_text(shown.clone())
            .width(ui.available_width() - 28.0)
            .show_ui(ui, |ui| {
                for k in Kind::ALL {
                    ui.selectable_value(&mut kind, k, kind_name(k));
                }
            })
            .response
            .labelled_by(lbl);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &shown));
    });
    // Switching the type writes nothing yet: the data changes with the first edited field.
    if kind != st.content.kind {
        let from = st.content.kind;
        st.content.kind = kind;
        match kind {
            Kind::Text => st.content.text = data.to_owned(),
            Kind::Url if from == Kind::Text && st.content.url.is_empty() => {
                st.content.url = data.trim().to_owned();
            }
            _ => {}
        }
    }
    let problems = qr::check(&st.content);
    let c = st.content.clone();
    let problem = |field: &str| {
        problems
            .iter()
            .find(|p| p.field == field)
            .map(|p| (qr_problem_text(i18n, &c, p), p.is_error()))
    };
    let mut changed = false;
    let text = |ui: &mut Ui, field: &str, label: &str, value: &mut String, multi: bool| {
        qr_field(ui, &i18n.t(label), value, multi, problem(field))
    };
    let f = &mut st.content;
    match kind {
        Kind::Text => changed |= text(ui, "text", "qr-text", &mut f.text, true),
        Kind::Url => changed |= text(ui, "url", "qr-url", &mut f.url, false),
        Kind::Wifi => {
            changed |= text(ui, "ssid", "qr-ssid", &mut f.ssid, false);
            ui.horizontal(|ui| {
                ui.label(RichText::new(i18n.t("qr-security")).color(theme::pal().text2));
                ui.add_space((ui.available_width() - 190.0).max(0.0));
                let all = [Security::Wpa, Security::Wep, Security::Nopass];
                let items: Vec<(String, Option<&str>)> =
                    ["qr-security-wpa", "qr-security-wep", "qr-security-nopass"]
                        .iter()
                        .map(|k| (i18n.t(k), None))
                        .collect();
                let at = all.iter().position(|s| *s == f.security).unwrap_or(0);
                if let Some(i) = segmented(ui, &items, at) {
                    f.security = all[i];
                    changed = true;
                }
            });
            if f.security != Security::Nopass {
                changed |= text(ui, "password", "qr-password", &mut f.password, false);
            }
            if switch_row(ui, &i18n.t("qr-hidden"), &mut f.hidden) {
                changed = true;
            }
        }
        Kind::Contact => {
            changed |= text(ui, "name", "qr-name", &mut f.name, false);
            changed |= text(
                ui,
                "organisation",
                "qr-organisation",
                &mut f.organisation,
                false,
            );
            changed |= text(ui, "phone", "qr-phone", &mut f.phone, false);
            changed |= text(ui, "email", "qr-email", &mut f.email, false);
            changed |= text(ui, "address", "qr-address", &mut f.address, true);
        }
        Kind::Email => {
            changed |= text(ui, "email", "qr-email", &mut f.email, false);
            changed |= text(ui, "subject", "qr-subject", &mut f.subject, false);
            changed |= text(ui, "message", "qr-message", &mut f.message, true);
        }
        Kind::Phone => changed |= text(ui, "phone", "qr-phone", &mut f.phone, false),
        Kind::Sms => {
            changed |= text(ui, "phone", "qr-phone", &mut f.phone, false);
            changed |= text(ui, "message", "qr-message", &mut f.message, true);
        }
    }
    if changed {
        let new = qr::build(&st.content);
        if new != data {
            edits.push(("data".into(), json!(new)));
        }
        st.data = new;
        st.exact = true;
    } else if !st.exact && st.content.kind != Kind::Text {
        ui.label(
            RichText::new(i18n.t("qr-rewrite"))
                .size(11.5)
                .color(theme::pal().muted),
        );
    }
    ui.data_mut(|d| d.insert_temp(key, st));
}

/// Insert a bound value into a text element: date, time or serial number.
pub fn insert_chips(app: &mut LabelyApp, ui: &mut Ui, text: &str, edits: &mut Edits) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (icon, key, value) in [
            ("date", "action-insert-date", "{{now:%Y-%m-%d}}"),
            ("clock", "action-insert-time", "{{now:%H:%M}}"),
            ("serial", "action-insert-serial", "{{serial}}"),
        ] {
            let label = app.i18n.t(key);
            if icons::text_button(ui, icon, &label, None, theme::pal().text2, None)
                .on_hover_text(value)
                .clicked()
            {
                if value == "{{serial}}" {
                    // The counter must exist; the menu action creates it.
                    let doc_has = app
                        .session
                        .doc(None)
                        .is_some_and(|d| d.serials.contains_key("serial"));
                    if !doc_has {
                        app.run_reporting("data.set_serial", json!({}));
                    }
                }
                let sep = if text.is_empty() || text.ends_with(' ') {
                    ""
                } else {
                    " "
                };
                edits.push(("text".into(), json!(format!("{text}{sep}{value}"))));
            }
        }
    });
}

/// A connected printer, or the document's printer model, prints red.
pub fn red_printer(app: &LabelyApp) -> bool {
    let devices = &app.session.services().devices;
    if devices
        .connected()
        .iter()
        .any(|d| d.model.as_ref().is_some_and(|m| m.red))
    {
        return true;
    }
    let model = app
        .session
        .doc_arc(None)
        .and_then(|d| d.label.printer_model.clone());
    model.is_some_and(|id| devices.models().iter().any(|m| m.id == id && m.red))
}

/// Stacking order buttons, the ink colour on two-colour printers and the locked / hidden
/// switches.
pub fn arrange_section(app: &mut LabelyApp, ui: &mut Ui, e: &Element, edits: &mut Edits) {
    divider(ui);
    theme::section(ui, &app.i18n.t("props-arrange"));
    let gap = 6.0;
    let w = (ui.available_width() - 3.0 * gap) / 4.0;
    let mut reorder = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (icon, to, key) in [
            ("to_front", "front", "layer-front"),
            ("up", "forward", "layer-forward"),
            ("down", "backward", "layer-backward"),
            ("to_back", "back", "layer-back"),
        ] {
            let text = app.i18n.t(key);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
            ui.painter().rect(
                rect,
                CornerRadius::same(theme::RADIUS),
                if resp.hovered() {
                    theme::pal().bg
                } else {
                    theme::pal().surface
                },
                Stroke::new(1.0, theme::pal().border),
                egui::StrokeKind::Inside,
            );
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 16.0), vec2(15.0, 15.0)),
                icon,
                theme::pal().text2,
                1.5,
            );
            let short = app.i18n.t(&format!("{key}-short"));
            theme::fit_text(
                ui.painter(),
                rect.center_bottom() - vec2(0.0, 11.0),
                egui::Align2::CENTER_CENTER,
                short,
                theme::regular(10.5),
                theme::pal().text2,
                rect.width() - 6.0,
            );
            if resp.on_hover_text(&text).clicked() {
                reorder = Some(to);
            }
        }
    });
    if let Some(to) = reorder {
        app.run_reporting("element.reorder", json!({"id": e.id, "to": to}));
    }
    if e.color == InkColor::Red || red_printer(app) {
        ui.add_space(4.0);
        ui.label(RichText::new(app.i18n.t("prop-ink")).color(theme::pal().text2));
        let items = [
            (app.i18n.t("ink-black"), None),
            (app.i18n.t("ink-red"), None),
        ];
        let at = usize::from(e.color == InkColor::Red);
        if let Some(i) = segmented(ui, &items, at) {
            edits.push(("color".into(), json!(if i == 1 { "red" } else { "black" })));
        }
    }
    ui.add_space(4.0);
    for key in ["locked", "hidden"] {
        let mut on = if key == "locked" { e.locked } else { e.hidden };
        if switch_row(ui, &app.i18n.t(&format!("prop-{key}")), &mut on) {
            edits.push((key.into(), json!(on)));
        }
    }
    // Only where a `{{binding}}` can stand: text, codes, images and tables.
    if !labely_core::binding::bindable_strings(e).is_empty() {
        let mut on = e.hide_when_empty;
        let row = ui.scope(|ui| switch_row(ui, &app.i18n.t("prop-hide-when-empty"), &mut on));
        row.response
            .on_hover_text(app.i18n.t("prop-hide-when-empty-hint"));
        if row.inner {
            edits.push(("hide_when_empty".into(), json!(on)));
        }
    }
}

// ---------- label tab ----------

/// The label tab: size and orientation, paper, printer, grid and snapping, check.
pub fn label_tab(app: &mut LabelyApp, ui: &mut Ui, doc: &Document) {
    let units = app.units();
    let mut edits: Edits = Vec::new();
    let gap = 8.0;
    let w = (ui.available_width() - gap) / 2.0;

    theme::section(ui, &app.i18n.t("props-label"));
    let mut name = doc.name.clone();
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-name")).color(theme::pal().text2))
            .id;
        if ui
            .add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY))
            .labelled_by(lbl)
            .changed()
        {
            edits.push(("name".into(), json!(name)));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (key, v) in [
            ("width_mm", doc.label.width_mm),
            ("height_mm", doc.label.height_mm),
        ] {
            let mut v = v;
            let prefix = app
                .i18n
                .t(&format!("field-{}", key.trim_end_matches("_mm")));
            if field(ui, &prefix, &mut v, Some(units), "", w).changed() {
                edits.push((key.into(), json!(v)));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let landscape = doc.label.width_mm >= doc.label.height_mm;
        ui.allocate_ui(vec2(w, 32.0), |ui| {
            let items = [
                (app.i18n.t("orientation-landscape"), None),
                (app.i18n.t("orientation-portrait"), None),
            ];
            if segmented(ui, &items, usize::from(!landscape)).is_some() {
                menu::invoke(app, "doc.rotate_label");
            }
        });
        let mut r = doc.label.corner_radius_mm;
        if field(ui, &app.i18n.t("field-radius"), &mut r, Some(units), "", w)
            .on_hover_text(app.i18n.t("prop-corner-radius-mm"))
            .changed()
        {
            edits.push(("corner_radius_mm".into(), json!(r.max(0.0))));
        }
    });
    divider(ui);

    theme::section(ui, &app.i18n.t("home-paper"));
    let media = serde_json::to_value(doc.label.media)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut pick = media.clone();
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-media")).color(theme::pal().text2))
            .id;
        let w = ui.available_width() - 28.0;
        media_combo(app, ui, "media", &mut pick, w).labelled_by(lbl);
    });
    if pick != media {
        edits.push(("media".into(), json!(pick)));
    }
    // A continuous roll has no label edge, so the length can follow the content (ADR-0050).
    if doc.label.media == labely_core::document::MediaType::Continuous {
        let fit = doc.label.fit_length;
        let mut on = fit.is_some();
        let row = ui.scope(|ui| switch_row(ui, &app.i18n.t("prop-fit-length"), &mut on));
        row.response
            .on_hover_text(app.i18n.t("prop-fit-length-hint"));
        if row.inner {
            edits.push(("fit_length".into(), json!(on)));
        }
        if let Some(fit) = fit {
            for (param, key, v) in [
                ("fit_min_mm", "prop-fit-min", fit.min_mm),
                ("fit_max_mm", "prop-fit-max", fit.max_mm),
                ("fit_margin_mm", "prop-fit-margin", fit.margin_mm),
            ] {
                let mut v = v;
                let changed = ui
                    .horizontal(|ui| {
                        let lbl = ui
                            .label(RichText::new(app.i18n.t(key)).color(theme::pal().text2))
                            .id;
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            field(ui, "", &mut v, Some(units), "", 96.0)
                                .labelled_by(lbl)
                                .changed()
                        })
                        .inner
                    })
                    .inner;
                if changed {
                    edits.push((param.into(), json!(v.max(0.0))));
                }
            }
        }
    }
    // A cable label's tail: blank media at one edge that wraps the cable (ADR-0054). It and
    // the length fit exclude each other, so it is offered only without an active fit.
    if doc.label.active_fit().is_none() {
        let tail = doc.label.tail;
        let mut on = tail.is_some();
        let row = ui.scope(|ui| switch_row(ui, &app.i18n.t("prop-tail"), &mut on));
        row.response.on_hover_text(app.i18n.t("prop-tail-hint"));
        if row.inner {
            let len = if on { default_tail_mm(&doc.label) } else { 0.0 };
            edits.push(("tail_length_mm".into(), json!(len)));
        }
        if let Some(t) = tail {
            let sides = [
                (TailSide::Top, "top"),
                (TailSide::Bottom, "bottom"),
                (TailSide::Left, "left"),
                (TailSide::Right, "right"),
            ];
            let mut pick = t.side;
            ui.horizontal(|ui| {
                let lbl = ui
                    .label(RichText::new(app.i18n.t("prop-tail-side")).color(theme::pal().text2))
                    .id;
                let name = |s: TailSide| {
                    sides
                        .iter()
                        .find(|(v, _)| *v == s)
                        .map_or_else(String::new, |(_, k)| app.i18n.t(&format!("crop-{k}")))
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("tail_side")
                        .selected_text(name(pick))
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for (s, _) in sides {
                                ui.selectable_value(&mut pick, s, name(s));
                            }
                        })
                        .response
                        .labelled_by(lbl);
                });
            });
            if pick != t.side {
                edits.push(("tail_side".into(), json!(pick)));
            }
            let mut v = t.length_mm;
            let changed = ui
                .horizontal(|ui| {
                    let lbl = ui
                        .label(
                            RichText::new(app.i18n.t("prop-tail-length")).color(theme::pal().text2),
                        )
                        .id;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        field(ui, "", &mut v, Some(units), "", 96.0)
                            .labelled_by(lbl)
                            .changed()
                    })
                    .inner
                })
                .inner;
            // 0 would remove the tail; the switch does that.
            if changed && v > 0.0 {
                edits.push(("tail_length_mm".into(), json!(v)));
            }
        }
    }
    label_colors(app, ui);
    divider(ui);

    theme::section(ui, &app.i18n.t("prop-printer-model"));
    let models = app.session.services().devices.models();
    let current = doc.label.printer_model.clone().unwrap_or_default();
    let mut pick = current.clone();
    let shown = models
        .iter()
        .find(|m| m.id == current)
        .map_or_else(|| app.i18n.t("model-none"), |m| m.name.clone());
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("prop-printer-model")).color(theme::pal().text2))
            .id;
        egui::ComboBox::from_id_salt("printer_model")
            .selected_text(shown)
            .width(ui.available_width() - 28.0)
            .show_ui(ui, |ui| {
                for m in &models {
                    ui.selectable_value(
                        &mut pick,
                        m.id.clone(),
                        format!("{} ({} dpi)", m.name, m.dpi),
                    );
                }
            })
            .response
            .labelled_by(lbl);
    });
    if pick != current {
        edits.push(("printer_model".into(), json!(pick)));
    }
    if let Some(m) = models.iter().find(|m| m.id == current) {
        let mut d = doc.label.density.unwrap_or(m.density_default);
        ui.horizontal(|ui| {
            let lbl = ui
                .label(RichText::new(app.i18n.t("prop-density")).color(theme::pal().text2))
                .id;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{d} / {}", m.density_max)).font(theme::bold(12.5)));
                ui.spacing_mut().slider_width = ui.available_width() - 8.0;
                if ui
                    .add(egui::Slider::new(&mut d, m.density_min..=m.density_max).show_value(false))
                    .labelled_by(lbl)
                    .changed()
                {
                    edits.push(("density".into(), json!(d)));
                }
            });
        });
    }
    divider(ui);

    theme::section(ui, &app.i18n.t("props-grid-snap"));
    ui.horizontal(|ui| {
        let lbl = ui
            .label(RichText::new(app.i18n.t("action-show-grid")).color(theme::pal().text2))
            .id;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            switch(ui, &mut app.ui.show_grid).labelled_by(lbl);
            let mut g = app.ui.grid_mm;
            if field(ui, &app.i18n.t("field-grid"), &mut g, Some(units), "", 84.0)
                .on_hover_text(app.i18n.t("prop-grid-mm"))
                .changed()
            {
                app.ui.grid_mm = g.clamp(0.5, 20.0);
            }
        });
    });
    switch_row(ui, &app.i18n.t("action-snap"), &mut app.ui.snap);
    divider(ui);

    apply_label(app, edits);
    check_cards(app, ui);
}

fn circle_points(c: egui::Pos2, r: f32) -> Vec<egui::Pos2> {
    (0..=32)
        .map(|i| {
            let a = i as f32 / 32.0 * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Paper type combo box.
/// Length of a tail switched on in the inspector: a third of the height (a new tail is at the
/// bottom), in whole mm when that leaves room.
fn default_tail_mm(label: &LabelSpec) -> f64 {
    let third = label.height_mm / 3.0;
    let whole = third.round();
    if whole > 0.0 && whole < label.height_mm {
        whole
    } else {
        third
    }
}

pub fn media_combo(
    app: &LabelyApp,
    ui: &mut Ui,
    id: &str,
    pick: &mut String,
    width: f32,
) -> egui::Response {
    let shown = app.i18n.t(&format!("media-{}", pick.replace('_', "-")));
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(width)
        .show_ui(ui, |ui| {
            for m in ["gap", "black_mark", "continuous", "transparent"] {
                let text = app.i18n.t(&format!("media-{}", m.replace('_', "-")));
                ui.selectable_value(pick, m.to_owned(), text);
            }
        })
        .response
}

/// Label colour swatches with the current colour's name (a studio preference).
pub fn label_colors(app: &mut LabelyApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut chosen = None;
        let mut current = "";
        for (key, rgb) in crate::menu::LABEL_COLORS {
            let active = app.ui.label_color == rgb;
            if active {
                current = key;
            }
            let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
            let name = app.i18n.t(key);
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, &name)
            });
            let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            if active {
                ui.painter().circle_stroke(
                    rect.center(),
                    11.5,
                    Stroke::new(2.0, theme::pal().primary),
                );
            }
            if key == "color-transparent" {
                ui.painter().add(egui::Shape::dashed_line(
                    &circle_points(rect.center(), 8.5),
                    Stroke::new(1.0, theme::pal().muted),
                    2.0,
                    2.0,
                ));
            } else {
                ui.painter()
                    .circle(rect.center(), 8.5, c, Stroke::new(1.0, theme::pal().border));
            }
            if resp.on_hover_text(app.i18n.t(key)).clicked() {
                chosen = Some(rgb);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(app.i18n.t(current))
                    .size(12.0)
                    .color(theme::pal().text2),
            );
        });
        if let Some(rgb) = chosen {
            app.ui.label_color = rgb;
            app.prefs.label_color = Some(rgb);
            app.save_prefs();
        }
    });
}

fn apply_label(app: &mut LabelyApp, edits: Edits) {
    for (key, value) in edits {
        let mut p = Map::new();
        p.insert(key.clone(), value);
        p.insert(
            "coalesce".into(),
            json!(app.edit_key(&format!("label-{key}"))),
        );
        if app.run_reporting("doc.set_label", Value::Object(p)).ok {
            app.ui.fit_pending |= key.ends_with("_mm");
        }
    }
}

/// Check results as tinted cards, with a re-run link.
pub fn check_cards(app: &mut LabelyApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        theme::section(ui, &app.i18n.t("panel-check"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(app.i18n.t("action-run-check"))
                            .size(12.0)
                            .color(theme::pal().primary),
                    )
                    .frame(false),
                )
                .clicked()
            {
                menu::invoke(app, "doc.check");
                app.ui.show_check = false;
            }
        });
    });
    let Some(check) = app.check_result().cloned() else {
        ui.label(
            RichText::new(app.i18n.t("check-not-run"))
                .size(12.0)
                .color(theme::pal().muted),
        );
        return;
    };
    let issues = check["issues"].as_array().cloned().unwrap_or_default();
    if issues.is_empty() {
        card(
            ui,
            theme::pal().green_tint,
            "check",
            theme::pal().green,
            &app.i18n.t("check-clean"),
            "",
        );
        return;
    }
    for issue in issues {
        let (tint, icon, color) = match issue["severity"].as_str() {
            Some("error") => (theme::pal().red_tint, "warn", theme::pal().red),
            Some("warning") => (theme::pal().amber_tint, "warn", theme::pal().amber),
            _ => (theme::pal().bg, "info", theme::pal().muted),
        };
        let r = card(
            ui,
            tint,
            icon,
            color,
            issue["message"].as_str().unwrap_or(""),
            issue["hint"].as_str().unwrap_or(""),
        );
        if r.clicked()
            && let Some(id) = issue["element_id"].as_u64()
        {
            app.select(&[labely_core::ElementId(id)]);
        }
    }
    let n = check["issues"].as_array().map_or(0, Vec::len);
    ui.label(
        RichText::new(
            app.i18n
                .t_args("check-count", &[("count", Arg::Num(n as f64))]),
        )
        .size(11.5)
        .color(theme::pal().muted),
    );
}

fn card(
    ui: &mut Ui,
    fill: Color32,
    icon: &str,
    color: Color32,
    title: &str,
    hint: &str,
) -> egui::Response {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                icons::show(ui, icon, 16.0, color);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(theme::bold(12.5))
                                .color(theme::pal().text),
                        )
                        .wrap(),
                    );
                    if !hint.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(hint).size(11.5).color(theme::pal().text2),
                            )
                            .wrap(),
                        );
                    }
                });
            });
        })
        .response
        .interact(Sense::click())
}

/// The text value of an element, for the insert chips.
pub fn text_of(e: &Element) -> Option<String> {
    match &e.kind {
        labely_core::ElementKind::Text(t) => Some(t.text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every AI title and problem text exists in every locale.
    #[test]
    fn gs1_texts_exist_in_every_locale() {
        for lang in labely_i18n::Lang::ALL {
            let i18n = labely_i18n::I18n::new(lang);
            for d in gs1::TABLE {
                let key = format!("gs1-ai-{}", d.key);
                assert_ne!(i18n.t(&key), key, "{lang:?} {key}");
            }
            for data in [
                "(1A)",
                "(7003)x",
                "(01)1",
                "(01)A",
                "(10)a b",
                "(01)09501101530004",
                "(17)251301",
            ] {
                for p in gs1::check(data) {
                    let text = gs1_problem_text(&i18n, &p);
                    assert!(!text.starts_with("gs1-problem"), "{lang:?} {text}");
                    if let Some(ai) = &p.ai {
                        assert!(text.contains(ai.as_str()), "{lang:?} {text}");
                    }
                }
            }
        }
    }

    #[test]
    fn gtin_check_digits() {
        assert_eq!(gtin_status("ean13", "5901234123457"), Some(Ok(7)));
        assert_eq!(gtin_status("ean13", "5901234123458"), Some(Err(())));
        // Without the check digit the renderer adds it.
        assert_eq!(gtin_status("ean13", "590123412345"), None);
        assert_eq!(gtin_status("ean8", "96385074"), Some(Ok(4)));
        assert_eq!(gtin_status("upc_a", "036000291452"), Some(Ok(2)));
        assert_eq!(gtin_status("ean13", "{{EAN}}"), None);
        assert_eq!(gtin_status("code128", "abc"), None);
        assert_eq!(gtin_status("ean13", "12AB"), Some(Err(())));
    }
}
