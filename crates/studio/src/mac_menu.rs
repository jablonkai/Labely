//! The macOS application menu. winit's default menu is switched off, because its Quit item
//! terminates the process without a close request; this one asks the app to quit instead,
//! so unsaved documents and print jobs are asked about first.

use labely_i18n::I18n;
use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

const QUIT_ID: &str = "labely-quit";

/// Build the menu and make it the application's. Call on the main thread, once the
/// application runs. The texts are in the language the studio started with.
pub fn install(i18n: &I18n, ctx: &egui::Context) -> Result<(), muda::Error> {
    let about = AboutMetadata {
        name: Some("Labely".to_owned()),
        version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        ..AboutMetadata::default()
    };
    let quit = MenuItem::with_id(
        QUIT_ID,
        i18n.t("app-menu-quit"),
        true,
        Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
    );
    let app_menu = Submenu::new("Labely", true);
    app_menu.append_items(&[
        &PredefinedMenuItem::about(Some(&i18n.t("settings-about-more")), Some(about)),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::services(Some(&i18n.t("app-menu-services"))),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::hide(Some(&i18n.t("app-menu-hide"))),
        &PredefinedMenuItem::hide_others(Some(&i18n.t("app-menu-hide-others"))),
        &PredefinedMenuItem::show_all(Some(&i18n.t("app-menu-show-all"))),
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    let menu = Menu::new();
    menu.append(&app_menu)?;
    menu.init_for_nsapp();
    let ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if event.id() == QUIT_ID {
            labely_studio::app::ask_quit();
            ctx.request_repaint();
        }
    })));
    // The menu lives as long as the process.
    std::mem::forget(menu);
    Ok(())
}
