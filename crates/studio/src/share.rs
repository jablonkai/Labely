//! Share a label as a `labely://` link or its QR code, and open such links (ADR-0057). The
//! engine does the work: `doc.share_link` and `doc.open_link`.

use std::sync::Mutex;

use base64::Engine as _;
use egui::{Color32, RichText, Ui, vec2};
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::{icons, theme};

/// Links the system handed over (command line, macOS open-URL event), opened next frame.
static LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Open `url` in the studio at the next frame. For the command line and the operating
/// system's open-URL events, which arrive outside the frame loop; request a repaint after it.
pub fn queue_link(url: String) {
    if let Ok(mut links) = LINKS.lock() {
        links.push(url);
    }
}

/// Whether a command-line argument is a share link rather than a file.
pub fn is_link(arg: &str) -> bool {
    arg.get(..labely_core::share::SCHEME.len() + 1)
        .is_some_and(|s| s.eq_ignore_ascii_case("labely:"))
}

/// Open the links [`queue_link`] got.
pub fn poll(app: &mut LabelyApp) {
    let links = LINKS
        .lock()
        .map(|mut l| std::mem::take(&mut *l))
        .unwrap_or_default();
    for url in links {
        open_link(app, &url);
    }
}

/// Open `url` as a new unsaved document; a bad link is reported in the status line.
pub fn open_link(app: &mut LabelyApp, url: &str) -> bool {
    let ok = app.run_reporting("doc.open_link", json!({ "url": url })).ok;
    if ok {
        app.ui.fit_pending = true;
        app.ui.home = false;
        app.set_status(app.i18n.t("share-opened"), false);
    }
    ok
}

/// The QR code picture, uploaded once.
#[derive(Clone, PartialEq)]
pub struct QrTexture(pub egui::TextureHandle);

impl std::fmt::Debug for QrTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QrTexture")
    }
}

/// State of the share dialog: what `doc.share_link` answered.
#[derive(Debug, Clone, PartialEq)]
pub struct ShareView {
    /// Absent when the label is too large for a link.
    pub url: Option<String>,
    pub bytes: u64,
    pub link_limit: u64,
    pub qr_limit: u64,
    /// The QR code as PNG; absent when the link does not fit one.
    pub png: Option<Vec<u8>>,
    /// The dialog was opened for the QR code rather than the link.
    pub qr: bool,
    pub texture: Option<QrTexture>,
}

/// Encode the active document and open the share dialog; `qr` shows the QR code first.
pub fn open_share(app: &mut LabelyApp, qr: bool) -> Option<Dialog> {
    let env = app.run_reporting("doc.share_link", json!({ "qr_png": true }));
    let r = env.result.filter(|_| env.ok)?;
    let png = r["qr_png_base64"]
        .as_str()
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
    let num = |k: &str| r[k].as_u64().unwrap_or(0);
    Some(Dialog::Share(ShareView {
        url: r["url"].as_str().map(str::to_owned),
        bytes: num("bytes"),
        link_limit: num("link_limit"),
        qr_limit: num("qr_limit"),
        png,
        qr,
        texture: None,
    }))
}

fn texture(ctx: &egui::Context, png: &[u8]) -> Option<egui::TextureHandle> {
    let image = eframe::icon_data::from_png_bytes(png).ok()?;
    let size = [image.width as usize, image.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
    Some(ctx.load_texture("share-qr", image, egui::TextureOptions::NEAREST))
}

fn note(ui: &mut Ui, text: String, error: bool) -> egui::Id {
    let color = if error {
        theme::pal().red
    } else {
        theme::pal().muted
    };
    ui.label(RichText::new(text).size(12.0).color(color)).id
}

/// The share dialog: the link to copy, the QR code to save, or why neither fits.
pub fn show(app: &mut LabelyApp, ui: &mut Ui, v: &mut ShareView) -> bool {
    ui.set_width(420.0);
    let title = app.i18n.t("share-title");
    let mut close = crate::dialogs::dialog_header(app, ui, &title);
    let args = |limit: u64| {
        [
            ("bytes", Arg::Num(v.bytes as f64)),
            ("limit", Arg::Num(limit as f64)),
        ]
    };
    let Some(url) = v.url.clone() else {
        note(
            ui,
            app.i18n.t_args("share-too-large", &args(v.link_limit)),
            true,
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            theme::trailing(ui, |ui| {
                if ui.button(app.i18n.t("action-save-as")).clicked() {
                    crate::menu::save_as(app);
                    close = true;
                }
            });
        });
        return close;
    };
    let sub = note(ui, app.i18n.t("share-sub"), false);
    ui.add_space(8.0);
    if v.qr || v.png.is_none() {
        if let Some(png) = &v.png {
            if v.texture.is_none() {
                v.texture = texture(ui.ctx(), png).map(QrTexture);
            }
            if let Some(t) = &v.texture {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(&t.0).fit_to_exact_size(vec2(260.0, 260.0)));
                });
            }
        } else {
            note(ui, app.i18n.t_args("share-no-qr", &args(v.qr_limit)), true);
        }
        ui.add_space(8.0);
    }
    let mut shown = url.clone();
    ui.add(egui::TextEdit::singleline(&mut shown).desired_width(f32::INFINITY))
        .labelled_by(sub);
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        theme::trailing(ui, |ui| {
            let copy = icons::text_button(
                ui,
                "link",
                &app.i18n.t("share-copy"),
                Some(theme::pal().primary),
                Color32::WHITE,
                None,
            );
            if copy.clicked() {
                ui.ctx().copy_text(url.clone());
                app.set_status(app.i18n.t("share-copied"), false);
                close = true;
            }
            if let Some(png) = v.png.clone()
                && ui.button(app.i18n.t("share-save-qr")).clicked()
            {
                save_qr(app, &png);
            }
            if !v.qr && v.png.is_some() && ui.button(app.i18n.t("share-qr")).clicked() {
                v.qr = true;
            }
        });
    });
    close
}

/// Ask for a `.png` path and write the QR code there.
fn save_qr(app: &mut LabelyApp, png: &[u8]) {
    let Some(picker) = crate::files::picker(app) else {
        return;
    };
    let name = app
        .session
        .doc(None)
        .map_or_else(|| "label".to_owned(), |d| d.name.clone());
    let Some(path) = picker.save("PNG", &["png"], &format!("{name}-qr.png")) else {
        return;
    };
    match std::fs::write(&path, png) {
        Ok(()) => app.set_status(app.i18n.t("share-qr-saved"), false),
        Err(e) => app.set_status(format!("{}: {e}", path.display()), true),
    }
}

/// The "Open link…" dialog: paste a link, open it.
pub fn show_open(app: &mut LabelyApp, ui: &mut Ui, text: &mut String) -> bool {
    ui.set_width(460.0);
    let title = app.i18n.t("share-open-title");
    let mut close = crate::dialogs::dialog_header(app, ui, &title);
    let sub = note(ui, app.i18n.t("share-open-sub"), false);
    let field = ui
        .add(
            egui::TextEdit::singleline(text)
                .hint_text("labely://open#v1.…")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(sub);
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        theme::trailing(ui, |ui| {
            let go = ui.add_enabled(
                !text.trim().is_empty(),
                egui::Button::new(app.i18n.t("share-open")).min_size(vec2(0.0, 32.0)),
            );
            if (go.clicked() || enter) && !text.trim().is_empty() && open_link(app, text.trim()) {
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
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_told_from_files() {
        assert!(is_link("labely://open#v1.abc"));
        assert!(is_link("LABELY://open#v1.abc"));
        assert!(!is_link("label.labely"));
        assert!(!is_link("/tmp/labely"));
        assert!(!is_link("lab"));
    }
}
