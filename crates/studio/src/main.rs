//! `labely-studio [FILE|LINK] [--print-mode FILE] [--no-mcp] [--mcp-port N] [--agent-root DIR]…
//! [--lang CODE]`

// A release build on Windows is a GUI program, so the installed app opens no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use labely_studio::{LabelyApp, StudioOptions};

fn parse_args() -> Result<StudioOptions, String> {
    let mut o = StudioOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--no-mcp" => o.mcp = false,
            // Open the file for printing, with editing locked (ADR-0058).
            "--print-mode" => {
                o.open = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or("--print-mode needs a file")?,
                );
                o.print_mode = true;
            }
            "--mcp-port" => {
                o.mcp_port = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--mcp-port needs a number")?;
            }
            "--agent-root" => o.agent_roots.push(
                args.next()
                    .map(PathBuf::from)
                    .ok_or("--agent-root needs a directory")?,
            ),
            "--lang" => {
                let lang = args
                    .next()
                    .as_deref()
                    .and_then(labely_i18n::Lang::parse)
                    .ok_or_else(|| format!("--lang takes {}", labely_i18n::Lang::codes()))?;
                o.lang = Some(lang);
            }
            "-h" | "--help" => {
                println!(
                    "labely-studio [FILE|labely://LINK] [--print-mode FILE] [--no-mcp] [--mcp-port N] [--agent-root DIR]... [--lang {}]",
                    labely_i18n::Lang::codes()
                );
                std::process::exit(0);
            }
            // A `labely://` link the system opens the studio with (Windows, Linux).
            l if labely_studio::share::is_link(l) => labely_studio::share::queue_link(l.to_owned()),
            f if !f.starts_with('-') => o.open = Some(PathBuf::from(f)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(o)
}

#[cfg(target_os = "macos")]
mod mac_menu;
#[cfg(target_os = "macos")]
mod mac_open_url;
#[cfg(target_os = "macos")]
mod mac_terminate;

fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_env("LABELY_LOG"))
        .with_writer(std::io::stderr)
        .init();
    let opts = parse_args()?;
    // `labely://` links from the system, also the one that launches the studio (ADR-0057).
    #[cfg(target_os = "macos")]
    mac_open_url::install();
    #[cfg_attr(target_os = "macos", allow(unused_mut))]
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Labely")
        // Matches `labely-studio.desktop`, so Linux shells show the packaged name and icon.
        .with_app_id("labely-studio")
        .with_inner_size([1200.0, 760.0])
        .with_min_inner_size([640.0, 420.0]);
    // The window icon on Windows and Linux. macOS takes it from the app bundle.
    #[cfg(not(target_os = "macos"))]
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/256x256.png"))
    {
        viewport = viewport.with_icon(icon);
    }
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    // winit's default menu quits on Cmd+Q without a close request, so unsaved documents
    // would be lost. `mac_menu` replaces it with one whose Quit item asks first.
    #[cfg(target_os = "macos")]
    {
        native.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS as _;
            builder.with_default_menu(false);
        }));
    }
    eframe::run_native(
        "Labely",
        native,
        Box::new(move |cc| {
            #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
            let mut app = LabelyApp::new(Some(&cc.egui_ctx), opts);
            #[cfg(target_os = "macos")]
            mac_open_url::set_context(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            if let Err(e) = mac_menu::install(&app.i18n, &cc.egui_ctx) {
                tracing::warn!("no application menu: {e}");
            }
            // The Dock's Quit, a logout and a shutdown skip the window and the menu; they
            // are asked about unsaved documents and print jobs as well.
            #[cfg(target_os = "macos")]
            match mac_terminate::install(&cc.egui_ctx) {
                Ok(()) => app.system_quit_reply = Some(mac_terminate::reply),
                Err(e) => tracing::warn!("a quit from the system is not asked about: {e}"),
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string())
}
