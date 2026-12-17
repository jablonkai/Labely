//! `labely-studio [FILE|LINK] [--print-mode FILE] [--no-mcp] [--mcp-port N] [--agent-root DIR]…
//! [--lang CODE]`

// A release build on Windows is a GUI program, so the installed app opens no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use labely_studio::{LabelyApp, StudioOptions};

/// What the command line asks for.
#[derive(Debug, Default)]
struct Args {
    options: StudioOptions,
    /// `labely://` links the system opens the studio with (Windows, Linux).
    links: Vec<String>,
    /// Print the usage line and stop.
    help: bool,
}

/// Parse the arguments after the program name.
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let o = &mut parsed.options;
    let mut args = args.into_iter();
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
                parsed.help = true;
                return Ok(parsed);
            }
            l if labely_studio::share::is_link(l) => parsed.links.push(l.to_owned()),
            f if !f.starts_with('-') => o.open = Some(PathBuf::from(f)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(parsed)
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
    let args = parse_args(std::env::args().skip(1))?;
    if args.help {
        println!(
            "labely-studio [FILE|labely://LINK] [--print-mode FILE] [--no-mcp] [--mcp-port N] [--agent-root DIR]... [--lang {}]",
            labely_i18n::Lang::codes()
        );
        return Ok(());
    }
    let opts = args.options;
    for link in args.links {
        labely_studio::share::queue_link(link);
    }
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::Path;

    use labely_i18n::Lang;

    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        parse_args(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn arguments_set_the_options() {
        let a = parse(&[]).unwrap();
        assert!(a.options.mcp && a.options.native_dialogs);
        assert!(!a.options.print_mode && !a.help && a.links.is_empty());
        assert_eq!((a.options.open, a.options.lang), (None, None));

        let a = parse(&[
            "--no-mcp",
            "--mcp-port",
            "9000",
            "--agent-root",
            "one",
            "shelf.labely",
            "--agent-root",
            "two",
            "LABELY://open#v1.abc",
        ])
        .unwrap();
        assert!(!a.options.mcp && !a.options.print_mode);
        assert_eq!(a.options.mcp_port, 9000);
        assert_eq!(a.options.agent_roots, [Path::new("one"), Path::new("two")]);
        assert_eq!(a.options.open.as_deref(), Some(Path::new("shelf.labely")));
        assert_eq!(a.links, ["LABELY://open#v1.abc"]);

        let a = parse(&["--print-mode", "shelf.labely"]).unwrap();
        assert!(a.options.print_mode);
        assert_eq!(a.options.open.as_deref(), Some(Path::new("shelf.labely")));
    }

    #[test]
    fn lang_takes_every_shipped_language() {
        for lang in Lang::ALL {
            let a = parse(&["--lang", lang.code()]).unwrap();
            assert_eq!(a.options.lang, Some(lang));
        }
        let lang = |code: &str| parse(&["--lang", code]).map(|a| a.options.lang);
        assert_eq!(lang("hu_HU.UTF-8"), Ok(Some(Lang::Hu)));
        let refused = Err(format!("--lang takes {}", Lang::codes()));
        assert_eq!(lang("xx"), refused);
        assert_eq!(parse(&["--lang"]).map(|a| a.options.lang), refused);
    }

    #[test]
    fn wrong_arguments_are_refused() {
        for (args, message) in [
            (&["--print-mode"][..], "--print-mode needs a file"),
            (&["--mcp-port"], "--mcp-port needs a number"),
            (&["--mcp-port", "70000"], "--mcp-port needs a number"),
            (&["--agent-root"], "--agent-root needs a directory"),
            (&["--nope"], "unknown option --nope"),
            (&["--nope", "--help"], "unknown option --nope"),
        ] {
            assert_eq!(parse(args).unwrap_err(), message, "{args:?}");
        }
        // Help wins over what follows it.
        for flag in ["-h", "--help"] {
            assert!(parse(&[flag, "--nope"]).unwrap().help);
        }
    }
}
