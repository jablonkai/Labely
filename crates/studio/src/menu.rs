//! Menus and shortcuts, generated from `CommandMeta.menu` / `.shortcut`, and the actions that
//! turn a menu pick into a command (adding defaults, asking for a file, opening a dialog).

use std::sync::Arc;

use egui::{Context, Key, KeyboardShortcut, Modifiers, Ui};
use labely_core::{ElementId, Registry};
use labely_i18n::{I18n, Lang};
use serde_json::{Value, json};

use crate::app::{Dialog, LabelyApp};
use crate::devices::{self, AfterConnect, Task};
use crate::dialogs::NewDocForm;
use crate::work::{self, Kind};

/// Label colours shown on the canvas (not printed): i18n key and RGB.
pub const LABEL_COLORS: [(&str, [u8; 3]); 6] = [
    ("color-white", [255, 255, 255]),
    ("color-yellow", [255, 236, 140]),
    ("color-pink", [255, 196, 214]),
    ("color-blue", [180, 220, 255]),
    ("color-green", [196, 236, 190]),
    ("color-transparent", [228, 228, 228]),
];

/// Menu order.
pub const MENUS: &[&str] = &[
    "file", "edit", "insert", "arrange", "label", "data", "view", "print",
];

/// Localised label of a command: `cmd-<id>` with dots and underscores as dashes.
pub fn command_label(i18n: &I18n, id: &str) -> String {
    let key = format!("cmd-{}", id.replace(['.', '_'], "-"));
    if i18n.has(&key) {
        i18n.t(&key)
    } else {
        Registry::builtin()
            .get(id)
            .map_or_else(|| id.to_owned(), |e| e.meta.label.to_owned())
    }
}

/// Parse `Ctrl+Shift+Z`, `Delete`, `T` into an egui shortcut (`Ctrl` is Cmd on macOS).
pub fn parse_shortcut(s: &str) -> Option<KeyboardShortcut> {
    let mut mods = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part {
            "Ctrl" | "Cmd" => mods |= Modifiers::COMMAND,
            "Shift" => mods |= Modifiers::SHIFT,
            "Alt" => mods |= Modifiers::ALT,
            k => key = Key::from_name(k),
        }
    }
    key.map(|k| KeyboardShortcut::new(mods, k))
}

/// Commands placed in `menu`, in registry order.
fn menu_commands(menu: &str) -> impl Iterator<Item = &'static labely_core::registry::Entry> + '_ {
    Registry::builtin()
        .entries()
        .iter()
        .filter(move |e| e.meta.menu == Some(menu))
}

/// Whether a menu item can run now. What acts on the document needs the editor in front:
/// on the home tab it would act on a hidden label, or one opened for printing (ADR-0058).
fn enabled(app: &LabelyApp, id: &str) -> bool {
    let can_edit = app.can_edit_active();
    let has_sel = can_edit && !app.selection().is_empty();
    match id {
        "doc.new" | "doc.open" | "template.new" | "device.scan" | "paper.list" | "job.history" => {
            true
        }
        "paper.detect" | "device.calibrate" => {
            !app.session.services().devices.connected().is_empty()
        }
        "history.undo" => can_edit && app.session.can_undo(None),
        "history.redo" => can_edit && app.session.can_redo(None),
        "element.delete" | "element.duplicate" | "element.reorder" | "element.ungroup"
        | "element.lock" | "element.mirror" => has_sel,
        "element.group" => can_edit && app.selection().len() >= 2,
        _ => can_edit,
    }
}

/// The File menu commands the operator screen keeps: none of them changes the document
/// (ADR-0058).
const OPERATOR_COMMANDS: [&str; 4] = ["doc.new", "doc.open", "template.new", "doc.close"];

/// The top menu bar. On the operator screen only a File menu whose items leave the document
/// as it is.
pub fn menu_bar(app: &mut LabelyApp, ui: &mut Ui) {
    if app.operating() {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(app.i18n.t("menu-file"), |ui| operator_items(app, ui));
        });
        return;
    }
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in MENUS {
            let title = app.i18n.t(&format!("menu-{menu}"));
            ui.menu_button(title, |ui| {
                for e in menu_commands(menu) {
                    let mut button = egui::Button::new(command_label(&app.i18n, e.id));
                    if let Some(sc) = e.meta.shortcut.and_then(parse_shortcut) {
                        button = button.shortcut_text(ui.ctx().format_shortcut(&sc));
                    }
                    if ui.add_enabled(enabled(app, e.id), button).clicked() {
                        invoke(app, e.id);
                        ui.close();
                    }
                }
                extra_items(app, ui, menu);
            });
        }
    });
}

/// The File menu of the operator screen.
fn operator_items(app: &mut LabelyApp, ui: &mut Ui) {
    for id in OPERATOR_COMMANDS {
        let mut button = egui::Button::new(command_label(&app.i18n, id));
        let shortcut = Registry::builtin()
            .get(id)
            .and_then(|e| e.meta.shortcut)
            .and_then(parse_shortcut);
        if let Some(sc) = shortcut {
            button = button.shortcut_text(ui.ctx().format_shortcut(&sc));
        }
        if ui.add(button).clicked() {
            invoke(app, id);
            ui.close();
        }
    }
    if ui.button(app.i18n.t("operator-open")).clicked() {
        ui.close();
        open_for_printing(app);
    }
    ui.separator();
    if ui.button(app.i18n.t("operator-edit")).clicked() {
        app.ui.dialog = Some(Dialog::ConfirmEdit);
        ui.close();
    }
}

/// Ask for a document and open it for printing (ADR-0058).
pub fn open_for_printing(app: &mut LabelyApp) {
    if let Some(path) = pick_file(app, &["labely", "json", "zpl"]) {
        app.open_for_printing(&path);
    }
}

/// Studio-only items (view state, settings) after the generated ones.
fn extra_items(app: &mut LabelyApp, ui: &mut Ui, menu: &str) {
    let can_edit = app.can_edit_active();
    match menu {
        "file" => {
            if ui.button(app.i18n.t("operator-open")).clicked() {
                ui.close();
                open_for_printing(app);
            }
            let button = egui::Button::new(app.i18n.t("action-save-as"))
                .shortcut_text(ui.ctx().format_shortcut(&SAVE_AS));
            if ui.add_enabled(can_edit, button).clicked() {
                save_as(app);
                ui.close();
            }
            if ui.button(app.i18n.t("share-open-link")).clicked() {
                app.ui.dialog = Some(Dialog::OpenLink(String::new()));
                ui.close();
            }
            if ui
                .add_enabled(can_edit, egui::Button::new(app.i18n.t("share-link")))
                .clicked()
            {
                if let Some(d) = crate::share::open_share(app, false) {
                    app.ui.dialog = Some(d);
                }
                ui.close();
            }
            if ui.button(app.i18n.t("action-add-font")).clicked() {
                add_font(app);
                ui.close();
            }
            ui.separator();
            let recent = app.prefs.recent.clone();
            ui.add_enabled_ui(!recent.is_empty(), |ui| {
                ui.menu_button(app.i18n.t("menu-recent"), |ui| {
                    for path in &recent {
                        if ui.button(path.display().to_string()).clicked() {
                            app.open_recent(path);
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button(app.i18n.t("action-clear-recent")).clicked() {
                        app.prefs.recent.clear();
                        app.save_prefs();
                        ui.close();
                    }
                });
            });
        }
        "insert" => {
            ui.separator();
            for (key, text) in [
                ("action-insert-date", "{{now:%Y-%m-%d}}"),
                ("action-insert-time", "{{now:%H:%M}}"),
                ("action-insert-serial", "{{serial}}"),
            ] {
                if ui
                    .add_enabled(can_edit, egui::Button::new(app.i18n.t(key)))
                    .clicked()
                {
                    insert_bound_text(app, text);
                    ui.close();
                }
            }
            if ui
                .add_enabled(
                    can_edit,
                    egui::Button::new(app.i18n.t("action-insert-code-from-image")),
                )
                .clicked()
            {
                ui.close();
                if let Some(path) = pick_file(app, &["png", "jpg", "jpeg", "bmp", "webp"]) {
                    insert_code_from_image(app, &json!({ "path": path }));
                }
            }
        }
        "edit" => {
            ui.separator();
            let has_sel = can_edit && !app.selection().is_empty();
            for (key, sc, cut) in [("action-copy", Key::C, false), ("action-cut", Key::X, true)] {
                let text = ui
                    .ctx()
                    .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, sc));
                if ui
                    .add_enabled(
                        has_sel,
                        egui::Button::new(app.i18n.t(key)).shortcut_text(text),
                    )
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    copy_selection(app, &ctx, cut);
                    ui.close();
                }
            }
            let text = ui
                .ctx()
                .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::V));
            let can_paste = can_edit && app.ui.clipboard.is_some();
            if ui
                .add_enabled(
                    can_paste,
                    egui::Button::new(app.i18n.t("action-paste")).shortcut_text(text),
                )
                .clicked()
            {
                if let Some(copied) = app.ui.clipboard.clone() {
                    paste_text(app, &copied.text);
                }
                ui.close();
            }
            if ui
                .add_enabled(can_edit, egui::Button::new(app.i18n.t("action-select-all")))
                .clicked()
            {
                select_all(app);
                ui.close();
            }
        }
        "arrange" => {
            ui.separator();
            let n = if can_edit { app.selection().len() } else { 0 };
            if ui
                .add_enabled(
                    n >= 1,
                    egui::Button::new(app.i18n.t("action-mirror-vertical")),
                )
                .clicked()
            {
                mirror_selection(app, "vertical");
                ui.close();
            }
            ui.add_enabled_ui(n >= 1, |ui| {
                ui.menu_button(app.i18n.t("menu-align"), |ui| {
                    for edge in ["left", "center", "right", "top", "middle", "bottom"] {
                        if ui.button(app.i18n.t(&format!("align-{edge}"))).clicked() {
                            let ids = app.selection();
                            app.run_reporting("element.align", json!({"ids": ids, "edge": edge}));
                            ui.close();
                        }
                    }
                });
            });
            for axis in ["horizontal", "vertical"] {
                if ui
                    .add_enabled(
                        n >= 3,
                        egui::Button::new(app.i18n.t(&format!("distribute-{axis}"))),
                    )
                    .clicked()
                {
                    let ids = app.selection();
                    app.run_reporting("element.distribute", json!({"ids": ids, "axis": axis}));
                    ui.close();
                }
            }
            ui.separator();
            ui.checkbox(&mut app.ui.snap, app.i18n.t("action-snap"));
        }
        "view" => {
            ui.separator();
            ui.checkbox(&mut app.ui.show_rulers, app.i18n.t("action-show-rulers"));
            ui.menu_button(app.i18n.t("menu-units"), |ui| {
                for u in crate::prefs::Units::ALL {
                    if ui
                        .radio(app.prefs.units == u, app.i18n.t(u.key()))
                        .clicked()
                    {
                        app.prefs.units = u;
                        app.save_prefs();
                        ui.close();
                    }
                }
            });
            ui.checkbox(&mut app.ui.show_grid, app.i18n.t("action-show-grid"));
            ui.horizontal(|ui| {
                let l = ui.label(app.i18n.t("prop-grid-mm")).id;
                ui.add(
                    egui::DragValue::new(&mut app.ui.grid_mm)
                        .range(0.5..=20.0)
                        .speed(0.1),
                )
                .labelled_by(l);
            });
            ui.menu_button(app.i18n.t("menu-label-color"), |ui| {
                for (key, rgb) in LABEL_COLORS {
                    if ui
                        .radio(app.ui.label_color == rgb, app.i18n.t(key))
                        .clicked()
                    {
                        app.ui.label_color = rgb;
                        app.prefs.label_color = Some(rgb);
                        app.save_prefs();
                        ui.close();
                    }
                }
            });
            if ui.button(app.i18n.t("action-zoom-in")).clicked() {
                app.ui.zoom_about(1.25, egui::Vec2::ZERO);
            }
            if ui.button(app.i18n.t("action-zoom-out")).clicked() {
                app.ui.zoom_about(1.0 / 1.25, egui::Vec2::ZERO);
            }
            if ui.button(app.i18n.t("action-zoom-fit")).clicked() {
                app.ui.fit_pending = true;
                ui.close();
            }
            ui.separator();
            ui.checkbox(&mut app.ui.show_layers, app.i18n.t("panel-layers"));
            ui.checkbox(&mut app.ui.show_props, app.i18n.t("panel-properties"));
            ui.checkbox(&mut app.ui.show_check, app.i18n.t("panel-check"));
            ui.checkbox(&mut app.ui.show_printers, app.i18n.t("panel-printers"));
            ui.checkbox(&mut app.ui.show_data, app.i18n.t("panel-data"));
            ui.checkbox(&mut app.ui.show_preview, app.i18n.t("panel-preview"));
            ui.separator();
            ui.menu_button(app.i18n.t("menu-language"), |ui| language_items(app, ui));
            if ui.button(app.i18n.t("action-about")).clicked() {
                app.ui.dialog = Some(Dialog::About);
                ui.close();
            }
        }
        "print" => {
            ui.separator();
            ui.checkbox(
                &mut app.ui.allow_agent_print,
                app.i18n.t("action-allow-agent-print"),
            );
            if ui
                .checkbox(
                    &mut app.prefs.auto_apply_paper,
                    app.i18n.t("action-auto-apply-paper"),
                )
                .on_hover_text(app.i18n.t("action-auto-apply-paper-hint"))
                .changed()
            {
                app.save_prefs();
            }
        }
        _ => {}
    }
}

/// The language choices of a menu: the system language, then every UI language by its own name.
pub fn language_items(app: &mut LabelyApp, ui: &mut Ui) {
    let cur = app.lang_choice();
    let choices = std::iter::once(None).chain(Lang::ALL.into_iter().map(Some));
    for lang in choices {
        let name = lang.map_or_else(|| app.i18n.t("language-system"), |l| l.native_name().into());
        if ui.radio(cur == lang, name).clicked() {
            app.set_lang(lang);
            ui.close();
        }
    }
}

/// The commands whose shortcuts also act while the home tab covers the document.
const HOME_SHORTCUTS: [&str; 3] = ["doc.new", "doc.open", "template.new"];

/// Run shortcuts unless a text field has focus or a dialog is open. While the editor is not
/// in front (also on the operator screen), only [`HOME_SHORTCUTS`] act: the document is not
/// edited.
pub fn shortcuts(app: &mut LabelyApp, ctx: &Context) {
    if ctx.egui_wants_keyboard_input() || app.ui.dialog.is_some() {
        return;
    }
    // The operator screen edits nothing: only the home shortcuts act there (ADR-0058).
    let editing = app.can_edit_active();
    // Before the registry loop: Cmd+S would otherwise also match Cmd+Shift+S.
    if editing && ctx.input_mut(|i| i.consume_shortcut(&SAVE_AS)) {
        save_as(app);
        return;
    }
    let mut fired = Vec::new();
    for e in Registry::builtin().entries() {
        if !editing && !HOME_SHORTCUTS.contains(&e.id) {
            continue;
        }
        let Some(sc) = e.meta.shortcut.and_then(parse_shortcut) else {
            continue;
        };
        if enabled(app, e.id) && ctx.input_mut(|i| i.consume_shortcut(&sc)) {
            fired.push(e.id);
        }
    }
    for id in fired {
        invoke(app, id);
    }
    if !editing {
        return;
    }
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::A))) {
        select_all(app);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.select(&[]);
    }
    // Cmd+C/X/V reach egui as clipboard events, not key presses.
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        match ev {
            egui::Event::Copy => copy_selection(app, ctx, false),
            egui::Event::Cut => copy_selection(app, ctx, true),
            egui::Event::Paste(text) => paste_text(app, &text),
            // The integration sends `PasteImage` only when the clipboard holds no text, so
            // text wins when both are there (a browser copies an image's URL or alt text
            // with it): Labely element JSON and plain text paste as before.
            egui::Event::PasteImage(image) => paste_image(app, image),
            _ => {}
        }
    }
    let step = if ctx.input(|i| i.modifiers.shift) {
        5.0
    } else {
        0.5
    };
    let mut d = (0.0, 0.0);
    ctx.input(|i| {
        for (k, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            if i.key_pressed(k) {
                d = (d.0 + dx * step, d.1 + dy * step);
            }
        }
    });
    if d != (0.0, 0.0) {
        nudge(app, d.0, d.1);
    }
}

/// Marker of studio clipboard text.
pub const CLIPBOARD_FORMAT: &str = "labely/elements";

/// The last studio copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    /// Document it came from.
    pub doc_id: String,
    /// What was put on the system clipboard.
    pub text: String,
    /// How often it was pasted back into that document.
    pub pastes: u32,
}

/// Put the selected elements (and the images they use) on the clipboard as JSON.
pub fn copy_selection(app: &mut LabelyApp, ctx: &Context, cut: bool) {
    let ids = app.selection();
    let (Some(doc), Some(doc_id)) = (app.session.doc(None), app.session.active_doc_id()) else {
        return;
    };
    if ids.is_empty() {
        return;
    }
    let elements: Vec<_> = doc.elements().filter(|e| ids.contains(&e.id)).collect();
    let mut assets = serde_json::Map::new();
    for e in &elements {
        if let labely_core::ElementKind::Image(img) = &e.kind
            && let Some(a) = doc.assets.get(&img.asset)
        {
            assets.insert(img.asset.clone(), json!(a));
        }
    }
    let text = json!({
        "format": CLIPBOARD_FORMAT,
        "elements": elements,
        "assets": assets,
    })
    .to_string();
    let doc_id = doc_id.to_owned();
    ctx.copy_text(text.clone());
    app.ui.clipboard = Some(Copied {
        doc_id,
        text,
        pastes: 0,
    });
    if cut {
        app.run_reporting("element.delete", json!({ "ids": ids }));
    }
}

/// Paste studio clipboard text; any other text becomes a text element.
pub fn paste_text(app: &mut LabelyApp, text: &str) {
    let Some(doc_id) = app.session.active_doc_id().map(str::to_owned) else {
        return;
    };
    let parsed: Option<Value> = serde_json::from_str(text).ok();
    let Some(v) = parsed.filter(|v| v["format"] == CLIPBOARD_FORMAT) else {
        let t = text.trim();
        if !t.is_empty() {
            let mut p = json!({"x_mm": 1, "y_mm": 1, "width_mm": 30, "height_mm": 8});
            p["text"] = json!(t);
            add(app, "element.add_text", p);
        }
        return;
    };
    // Into the document it came from, each paste lands 1 mm further off the originals.
    let same_doc = |c: &&mut Copied| c.doc_id == doc_id && c.text == text;
    let offset = app
        .ui
        .clipboard
        .as_mut()
        .filter(same_doc)
        .map_or(0.0, |c| f64::from(c.pastes) + 1.0);
    let env = app.run_reporting(
        "element.paste",
        json!({
            "elements": v["elements"],
            "assets": v["assets"],
            "dx_mm": offset,
            "dy_mm": offset,
        }),
    );
    if let Some(ids) = env
        .result
        .as_ref()
        .and_then(|r| r.get("ids"))
        .and_then(Value::as_array)
    {
        let ids: Vec<ElementId> = ids
            .iter()
            .filter_map(Value::as_u64)
            .map(ElementId)
            .collect();
        app.select(&ids);
    }
    if env.ok
        && let Some(c) = app.ui.clipboard.as_mut().filter(same_doc)
    {
        c.pastes += 1;
    }
}

/// Encode a clipboard image as an RGBA PNG.
pub fn image_png(image: &egui::ColorImage) -> Result<Vec<u8>, png::EncodingError> {
    let [w, h] = image.size;
    let (w, h) = (
        u32::try_from(w).unwrap_or(u32::MAX),
        u32::try_from(h).unwrap_or(u32::MAX),
    );
    let rgba: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    Ok(out)
}

/// Paste a clipboard image as an image element in the middle of the label, sized like
/// Insert → Image…. The engine bounds the size and reports an image that is too large.
///
/// A screenshot takes long to encode, so that runs off the UI thread; the image then goes to
/// the label it was pasted on, also when another one is in front by then. Images pasted
/// meanwhile follow in their order.
pub fn paste_image(app: &mut LabelyApp, image: Arc<egui::ColorImage>) {
    use base64::Engine as _;
    let Some(doc_id) = app.session.active_doc_id().map(str::to_owned) else {
        return;
    };
    let Some(mut p) = add_defaults(app, "element.add_image") else {
        return;
    };
    let encode =
        move |_| image_png(&image).map(|png| base64::engine::general_purpose::STANDARD.encode(png));
    work::queue(app, Kind::PasteImage, encode, move |app, _, data| {
        let data = match data {
            Ok(data) => data,
            Err(e) => return app.set_status(e.to_string(), true),
        };
        p["doc_id"] = json!(doc_id);
        p["data_base64"] = json!(data);
        p["mime"] = json!("image/png");
        let env = app.run_reporting("element.add_image", p);
        if env.ok && app.session.active_doc_id() == Some(doc_id.as_str()) {
            app.select(&env.created);
        }
    });
}

fn select_all(app: &mut LabelyApp) {
    let ids: Vec<_> = app
        .session
        .doc(None)
        .map(|d| d.elements().map(|e| e.id).collect())
        .unwrap_or_default();
    app.select(&ids);
}

fn nudge(app: &mut LabelyApp, dx: f64, dy: f64) {
    let Some(doc) = app.session.doc_arc(None) else {
        return;
    };
    let key = app.edit_key("nudge");
    for id in app.selection() {
        if let Some(e) = doc.element(id).filter(|e| !e.locked) {
            app.run(
                "element.move",
                json!({"id": id, "x_mm": e.x_mm + dx, "y_mm": e.y_mm + dy, "coalesce": key}),
            );
        }
    }
}

/// Default params for `element.add_*` at the middle of the label.
pub fn add_defaults(app: &LabelyApp, id: &str) -> Option<Value> {
    let doc = app.session.doc(None)?;
    let (w, h) = (doc.label.width_mm, doc.label.height_mm);
    let boxed = |bw: f64, bh: f64| {
        let (bw, bh) = (bw.min(w * 0.9), bh.min(h * 0.9));
        json!({"x_mm": ((w - bw) / 2.0 * 10.0).round() / 10.0, "y_mm": ((h - bh) / 2.0 * 10.0).round() / 10.0, "width_mm": bw, "height_mm": bh})
    };
    let mut p = match id {
        "element.add_text" => boxed(w * 0.8, 8.0),
        "element.add_barcode" => boxed(w * 0.7, h * 0.4),
        "element.add_code2d" => {
            let s = (h * 0.6).min(w * 0.6);
            boxed(s, s)
        }
        "element.add_rect" | "element.add_ellipse" => boxed(w * 0.4, h * 0.4),
        "element.add_line" => boxed(w * 0.6, 0.0),
        "element.add_image" => boxed(w * 0.4, h * 0.6),
        "element.add_table" => boxed(w * 0.8, h * 0.6),
        "element.add_icon" => {
            let s = (h * 0.5).min(w * 0.5);
            boxed(s, s)
        }
        "element.add_border" => json!({"x_mm": 0.0, "y_mm": 0.0, "width_mm": w, "height_mm": h}),
        _ => return None,
    };
    let extra = match id {
        "element.add_text" => json!({"text": app.i18n.t("default-text")}),
        "element.add_barcode" => json!({"data": "123456789012"}),
        "element.add_code2d" => json!({"data": "https://labely.org"}),
        "element.add_icon" => json!({"icon": "check"}),
        _ => json!({}),
    };
    if let (Some(p), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    Some(p)
}

/// Do what the menu item or shortcut for command `id` means.
pub fn invoke(app: &mut LabelyApp, id: &str) {
    match id {
        "doc.new" => {
            app.ui.dialog = Some(Dialog::NewDoc(NewDocForm::default()));
        }
        "doc.open" => {
            if let Some(path) = pick_file(app, &OPEN_EXTS) {
                open_document(app, &path);
            }
        }
        "doc.save" => save(app),
        "doc.close" => {
            if let Some(id) = app.session.active_doc_id().map(str::to_owned) {
                app.request_close(&id);
            }
        }
        "doc.rotate_label" => {
            if app.run_reporting("doc.rotate_label", json!({})).ok {
                app.ui.fit_pending = true;
            }
        }
        "template.new" => {
            crate::templates::open_library(app);
        }
        "template.save" => {
            let form = crate::templates::SaveForm::new(app);
            app.ui.dialog = Some(Dialog::SaveTemplate(form));
        }
        "export.png" | "export.pdf" => export(app, id),
        "data.attach_images" => {
            let Some(picker) = crate::files::picker(app) else {
                return;
            };
            let Some(paths) = picker.open_many(&["png", "jpg", "jpeg", "bmp", "webp"]) else {
                return;
            };
            if app.run_reporting(id, json!({ "paths": paths })).ok {
                app.doc_view_mut().record = 1;
                app.ui.show_data = true;
            }
        }
        "doc.set_label" => app.select(&[]),
        "doc.check" => {
            app.run_check();
            app.ui.show_check = true;
        }
        "render.preview" => app.ui.show_preview = !app.ui.show_preview,
        "print.submit" => crate::print::open_print(app),
        "job.history" => crate::jobs::open_history(app),
        "paper.list" => crate::paper::open_library(app, None),
        "paper.detect" => {
            app.ui.show_printers = true;
            devices::start(
                app,
                Task::Detect {
                    address: None,
                    apply: true,
                    tell: true,
                },
            );
        }
        "device.calibrate" => crate::paper::open_device(app, None),
        "device.scan" => {
            app.ui.show_printers = true;
            scan(app);
        }
        "selection.set" => select_all(app),
        "element.delete" => {
            let ids = app.selection();
            app.run_reporting("element.delete", json!({ "ids": ids }));
        }
        "element.duplicate" => {
            let steps = app
                .selection()
                .into_iter()
                .map(|sel| json!({"id": sel, "dx_mm": 1.0, "dy_mm": 1.0}))
                .collect();
            let created = app.run_each("element.duplicate", steps);
            app.select(&created);
        }
        "element.group" => {
            let ids = app.selection();
            app.run_reporting("element.group", json!({ "ids": ids }));
        }
        "element.ungroup" => {
            let ids = app.selection();
            app.run_reporting("element.ungroup", json!({ "ids": ids }));
        }
        "element.lock" => {
            let ids = app.selection();
            let all_locked = app.session.doc(None).is_some_and(|d| {
                ids.iter()
                    .all(|id| d.element(*id).is_some_and(|e| e.locked))
            });
            app.run_reporting("element.lock", json!({"ids": ids, "locked": !all_locked}));
        }
        "element.mirror" => mirror_selection(app, "horizontal"),
        "element.reorder" => {
            let steps = app
                .selection()
                .into_iter()
                .map(|sel| json!({"id": sel, "to": "front"}))
                .collect();
            app.run_each("element.reorder", steps);
        }
        "data.attach_csv" | "data.attach_xlsx" | "data.attach_vcard" => {
            let exts: &[&str] = match id {
                "data.attach_csv" => &["csv", "tsv", "txt"],
                "data.attach_vcard" => &["vcf", "vcard"],
                _ => &["xlsx", "xlsm", "xls", "ods"],
            };
            if let Some(path) = pick_file(app, exts) {
                attach_data(app, id, path, None, true);
            }
        }
        "data.set_serial" => {
            let name = app.session.doc(None).map_or_else(
                || "serial".to_owned(),
                |d| {
                    (1..)
                        .map(|i| {
                            if i == 1 {
                                "serial".to_owned()
                            } else {
                                format!("serial{i}")
                            }
                        })
                        .find(|n| !d.serials.contains_key(n))
                        .unwrap_or_default()
                },
            );
            if app.run_reporting(id, json!({ "name": name })).ok {
                app.ui.show_data = true;
            }
        }
        "element.add_image" => {
            let Some(path) = pick_file(app, &["png", "jpg", "jpeg", "bmp", "webp"]) else {
                return;
            };
            if let Some(mut p) = add_defaults(app, id) {
                p["path"] = json!(path);
                add(app, id, p);
            }
        }
        "element.add_pdf_page" => {
            if let Some(path) = pick_file(app, &["pdf"]) {
                crate::pdf_import::open(app, &path);
            }
        }
        _ if id.starts_with("element.add_") => {
            if let Some(p) = add_defaults(app, id) {
                add(app, id, p);
            }
        }
        _ => {
            app.run_reporting(id, json!({}));
        }
    }
}

/// Decode the codes in an image and add the first one as a barcode or 2D-code element.
pub fn insert_code_from_image(app: &mut LabelyApp, source: &Value) {
    let env = app.run_reporting("code.decode", source.clone());
    let Some(code) = env
        .result
        .as_ref()
        .and_then(|r| r["codes"].as_array())
        .and_then(|c| c.first())
        .cloned()
    else {
        if env.ok {
            app.set_status(app.i18n.t("status-no-code-found"), true);
        }
        return;
    };
    let id = if code["kind"] == "code2d" {
        "element.add_code2d"
    } else {
        "element.add_barcode"
    };
    if let Some(mut p) = add_defaults(app, id) {
        p["data"] = code["text"].clone();
        p["symbology"] = code["symbology"].clone();
        add(app, id, p);
    }
}

/// Add a text element holding `text`, creating the `serial` counter first if it is used.
/// Add a linked mirror copy of every selected element that is not itself a copy, and select
/// the copies.
pub fn mirror_selection(app: &mut LabelyApp, axis: &str) {
    let Some(doc) = app.session.doc_arc(None) else {
        return;
    };
    let steps: Vec<Value> = app
        .selection()
        .into_iter()
        .filter(|id| doc.element(*id).is_some_and(|e| e.mirror.is_none()))
        .map(|id| json!({"id": id, "axis": axis}))
        .collect();
    let created = app.run_each("element.mirror", steps);
    if !created.is_empty() {
        app.select(&created);
    }
}

/// A data column (or serial) being dragged from the data panel onto the canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDrag(pub String);

/// Element kinds that can be generated from a column: the add command and its bound property.
pub const FROM_COLUMN: [(&str, &str, &str); 3] = [
    ("kind-text", "element.add_text", "text"),
    ("kind-barcode", "element.add_barcode", "data"),
    ("kind-code2d", "element.add_code2d", "data"),
];

/// Add a text, barcode or 2D-code element bound to `column`, centred on `at` (mm) if given.
/// Drag payload: a new element of the `element.add_*` command it names.
#[derive(Debug, Clone)]
pub struct ElementDrag(pub &'static str);

/// Element types offered in the palette, by their add command.
pub const PALETTE: [(&str, &str); 9] = [
    ("element.add_text", "text"),
    ("element.add_barcode", "barcode"),
    ("element.add_code2d", "code2d"),
    ("element.add_table", "table"),
    ("element.add_rect", "rect"),
    ("element.add_ellipse", "ellipse"),
    ("element.add_line", "line"),
    ("element.add_icon", "icon"),
    ("element.add_border", "border"),
];

/// Drop a new element centred on `(x, y)` mm. A border always covers the whole label.
pub fn drop_element(app: &mut LabelyApp, id: &str, x: f64, y: f64) {
    let Some(mut p) = add_defaults(app, id) else {
        return;
    };
    if id != "element.add_border" {
        let w = p["width_mm"].as_f64().unwrap_or(0.0);
        let h = p["height_mm"].as_f64().unwrap_or(0.0);
        p["x_mm"] = json!(((x - w / 2.0) * 10.0).round() / 10.0);
        p["y_mm"] = json!(((y - h / 2.0) * 10.0).round() / 10.0);
    }
    add(app, id, p);
}

pub fn add_from_column(app: &mut LabelyApp, id: &str, column: &str, at: Option<(f64, f64)>) {
    let Some((_, _, prop)) = FROM_COLUMN.iter().find(|(_, c, _)| *c == id) else {
        return;
    };
    let Some(mut p) = add_defaults(app, id) else {
        return;
    };
    p[*prop] = json!(format!("{{{{{column}}}}}"));
    if let Some((x, y)) = at {
        let w = p["width_mm"].as_f64().unwrap_or(0.0);
        let h = p["height_mm"].as_f64().unwrap_or(0.0);
        p["x_mm"] = json!(((x - w / 2.0) * 10.0).round() / 10.0);
        p["y_mm"] = json!(((y - h / 2.0) * 10.0).round() / 10.0);
    }
    add(app, id, p);
}

/// Drop `column` at `(x, y)` mm: bind the text, barcode or 2D code under the pointer, or
/// add a new text element there.
pub fn drop_column(app: &mut LabelyApp, column: &str, x: f64, y: f64, zoom: f32) {
    let target = app.session.doc(None).and_then(|d| {
        crate::canvas::hit(d, x, y, zoom).filter(|id| {
            d.element(*id).is_some_and(|e| {
                matches!(
                    e.kind,
                    labely_core::ElementKind::Text(_)
                        | labely_core::ElementKind::Barcode(_)
                        | labely_core::ElementKind::Code2d(_)
                )
            })
        })
    });
    match target {
        Some(id) => {
            if app
                .run_reporting("data.bind", json!({"id": id, "column": column}))
                .ok
            {
                app.select(&[id]);
            }
        }
        None => add_from_column(app, "element.add_text", column, Some((x, y))),
    }
}

pub fn insert_bound_text(app: &mut LabelyApp, text: &str) {
    let needs_serial = text.contains("{{serial}}")
        && app
            .session
            .doc(None)
            .is_some_and(|d| !d.serials.contains_key("serial"));
    if needs_serial && !app.run_reporting("data.set_serial", json!({})).ok {
        return;
    }
    if let Some(mut p) = add_defaults(app, "element.add_text") {
        p["text"] = json!(text);
        add(app, "element.add_text", p);
    }
}

/// Run an `element.add_*` command and select what it made; false when it failed.
pub(crate) fn add(app: &mut LabelyApp, id: &str, p: Value) -> bool {
    let env = app.run_reporting(id, p);
    if env.ok {
        let created = env.created.clone();
        app.select(&created);
    }
    env.ok
}

/// Attach a CSV or spreadsheet; a spreadsheet is remembered so the data panel can switch
/// its sheet or header row.
pub fn attach_data(
    app: &mut LabelyApp,
    id: &str,
    path: std::path::PathBuf,
    sheet: Option<String>,
    header: bool,
) {
    let mut p = json!({ "path": path });
    if id == "data.attach_xlsx" {
        if let Some(s) = &sheet {
            p["sheet"] = json!(s);
        }
        p["header"] = json!(header);
    }
    let env = app.run_reporting(id, p);
    if !env.ok {
        return;
    }
    app.doc_view_mut().record = 1;
    app.ui.show_data = true;
    let result = env.result.clone().unwrap_or_default();
    app.ui.workbook = match (id, app.session.active_doc_id()) {
        ("data.attach_xlsx", Some(doc_id)) => Some(crate::app::Workbook {
            path,
            doc_id: doc_id.to_owned(),
            sheets: result["sheets"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            sheet: result["sheet"].as_str().map(str::to_owned).or(sheet),
            header,
        }),
        _ => None,
    };
}

/// Connect to `address` and read its status, off the UI thread; `then` follows a connect
/// that worked. On failure the printers panel shows troubleshooting tips.
pub fn connect(app: &mut LabelyApp, address: &str, then: AfterConnect) {
    let address = address.to_owned();
    devices::start(app, Task::Connect { address, then });
}

/// Read and remember a connected printer's status (battery, lid, labels), off the UI thread.
pub fn refresh_status(app: &mut LabelyApp, address: &str) {
    let address = address.to_owned();
    devices::start(app, Task::Status { address });
}

/// File → Add Font: load a font file now and at every start.
pub fn add_font(app: &mut LabelyApp) {
    let Some(path) = pick_file(app, &["ttf", "otf", "ttc"]) else {
        return;
    };
    let env = app.run_reporting("font.add", json!({ "path": path }));
    if !env.ok {
        return;
    }
    let added: Vec<String> = env
        .result
        .as_ref()
        .and_then(|r| r["added"].as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if !app.prefs.fonts.contains(&path) {
        app.prefs.fonts.push(path);
        app.save_prefs();
    }
    let text = app.i18n.t_args(
        "status-font-added",
        &[("fonts", labely_i18n::Arg::Str(&added.join(", ")))],
    );
    app.set_status(text, false);
}

pub fn save(app: &mut LabelyApp) {
    if app.session.doc_path(None).is_some() {
        app.run_reporting("doc.save", json!({}));
        return;
    }
    save_as(app);
}

/// Shortcut of File → Save As.
pub const SAVE_AS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);

/// Ask for a path and save there, also when the document already has one.
pub fn save_as(app: &mut LabelyApp) {
    if app.session.active_doc_id().is_none() {
        return;
    }
    let Some(picker) = crate::files::picker(app) else {
        return;
    };
    let name = app
        .session
        .doc(None)
        .map_or_else(|| "label".to_owned(), |d| d.name.clone());
    if let Some(path) = picker.save("Labely", &["labely"], &format!("{name}.labely")) {
        let env = app.run_reporting("doc.save", json!({ "path": path }));
        if env.ok {
            app.set_status(app.i18n.t("status-saved"), false);
        }
    }
}

/// Open the export dialog with the format of `id` picked.
fn export(app: &mut LabelyApp, id: &str) {
    let form = crate::export::ExportForm::new(app, id == "export.pdf");
    app.ui.dialog = Some(Dialog::Export(form));
}

/// Files File → Open… (and a drop on the window) opens.
pub const OPEN_EXTS: [&str; 4] = ["labely", "json", "zpl", "pdf"];

/// Open `path` as File → Open… does: a document, or a PDF page onto the label in the editor.
pub fn open_document(app: &mut LabelyApp, path: &std::path::Path) {
    // A PDF is not a document: its page goes onto the open label (ADR-0053).
    let is_pdf = path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("pdf"));
    // Not onto one behind the home tab or opened for printing (ADR-0058).
    if is_pdf && app.can_edit_active() {
        crate::pdf_import::open(app, path);
    } else if is_pdf {
        let name = path
            .file_name()
            .map_or_else(Default::default, |n| n.to_string_lossy());
        let text = app.i18n.t_args(
            "status-drop-needs-editor",
            &[("name", labely_i18n::Arg::Str(&name))],
        );
        app.set_status(text, true);
    } else if app.run_reporting("doc.open", json!({ "path": path })).ok {
        app.ui.fit_pending = true;
    }
}

pub fn pick_file(app: &mut LabelyApp, exts: &[&str]) -> Option<std::path::PathBuf> {
    crate::files::picker(app)?.open(exts)
}

/// Disconnect `address`, off the UI thread.
pub fn disconnect(app: &mut LabelyApp, address: &str) {
    let address = address.to_owned();
    devices::start(app, Task::Disconnect { address });
}

/// Search for printers, off the UI thread; the result lands in `ui.scanned`.
pub fn scan(app: &mut LabelyApp) {
    devices::start(app, Task::Scan);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse() {
        let s = parse_shortcut("Ctrl+Shift+Z").unwrap();
        assert_eq!(s.logical_key, Key::Z);
        assert!(s.modifiers.command && s.modifiers.shift);
        assert_eq!(parse_shortcut("Delete").unwrap().logical_key, Key::Delete);
        for e in Registry::builtin().entries() {
            if let Some(sc) = e.meta.shortcut {
                assert!(parse_shortcut(sc).is_some(), "{}: {sc}", e.id);
            }
            if let Some(m) = e.meta.menu {
                assert!(MENUS.contains(&m), "{} has unknown menu {m}", e.id);
            }
        }
    }

    #[test]
    fn clipboard_image_encodes_as_rgba_png() {
        let px = egui::Color32::from_rgba_unmultiplied(10, 20, 30, 128);
        let image = egui::ColorImage::new([2, 1], vec![px, egui::Color32::WHITE]);
        let bytes = image_png(&image).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(&buf[4..8], &[255, 255, 255, 255]);
        assert_eq!(buf[7], 255);
        assert_eq!(buf[3], 128);
    }

    #[test]
    fn every_menu_command_has_a_label_in_every_language() {
        for lang in Lang::ALL {
            let i18n = I18n::new(lang);
            for e in Registry::builtin()
                .entries()
                .iter()
                .filter(|e| e.meta.menu.is_some())
            {
                let key = format!("cmd-{}", e.id.replace(['.', '_'], "-"));
                assert!(i18n.has(&key), "{}: missing {key}", lang.code());
            }
            for m in MENUS {
                assert!(i18n.has(&format!("menu-{m}")));
            }
        }
    }
}
