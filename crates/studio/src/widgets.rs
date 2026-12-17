//! Input widgets shared by the inspector, the panels, the dialogs and the home pages.

use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, Ui, vec2};

use crate::prefs::Units;
use crate::{icons, theme};

/// A drag field for a length kept in mm, shown and typed in `units`.
pub fn length_drag(mm: &mut f64, units: Units) -> egui::DragValue<'_> {
    egui::DragValue::new(mm)
        .speed(0.1)
        .custom_formatter(move |v, _| {
            let s = format!("{:.*}", units.decimals(), units.from_mm(v));
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s.is_empty() || s == "-" {
                "0".to_owned()
            } else {
                s.to_owned()
            }
        })
        .custom_parser(move |t| units.parse(t))
        .suffix(format!(" {}", units.symbol()))
}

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
                    Some(u) => length_drag(value, u),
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
