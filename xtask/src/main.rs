//! Project automation:
//! `cargo xtask <ci|layers|bless|i18n-check|schema-hash|bindings|xcframework|package>`.

use std::collections::BTreeMap;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Allowed workspace dependencies per crate (ADR-0003). Anything else is an upward edge.
const LAYERS: &[(&str, &[&str])] = &[
    ("labely-protocol", &[]),
    ("labely-core", &[]),
    ("labely-i18n", &[]),
    ("labely-render", &["labely-core"]),
    ("labely-transport", &[]),
    ("labely-testkit", &["labely-core"]),
    (
        "labely-printers",
        &[
            "labely-core",
            "labely-protocol",
            "labely-transport",
            "labely-render",
        ],
    ),
    (
        "labely-mcp",
        &["labely-core", "labely-printers", "labely-render"],
    ),
    (
        "labely-ffi",
        &[
            "labely-core",
            "labely-printers",
            "labely-render",
            "labely-transport",
        ],
    ),
    (
        "labely-cli",
        &[
            "labely-core",
            "labely-printers",
            "labely-render",
            "labely-transport",
            "labely-protocol",
            "labely-mcp",
            "labely-i18n",
        ],
    ),
    (
        "labely-studio",
        &[
            "labely-core",
            "labely-printers",
            "labely-render",
            "labely-transport",
            "labely-mcp",
            "labely-i18n",
        ],
    ),
];

/// External crates restricted to specific workspace crates (dev-dependencies are exempt).
const RESTRICTED: &[(&str, &[&str])] = &[
    ("btleplug", &["labely-transport"]),
    ("serialport", &["labely-transport"]),
    ("egui", &["labely-studio"]),
    ("eframe", &["labely-studio"]),
    ("winit", &["labely-studio"]),
    ("muda", &["labely-studio"]),
    ("rfd", &["labely-studio"]),
    ("rmcp", &["labely-mcp"]),
    ("uniffi", &["labely-ffi"]),
    ("fluent-bundle", &["labely-i18n"]),
];

/// Message ids of every `.ftl` file under `dir`, keyed by file name.
fn ftl_keys(dir: &std::path::Path) -> Result<BTreeMap<String, std::collections::BTreeSet<String>>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let keys = text
            .lines()
            .filter(|l| l.starts_with(|c: char| c.is_ascii_lowercase()))
            .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim().to_owned()))
            .collect();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.insert(name, keys);
    }
    Ok(out)
}

/// `name` attributes of every `<string>`/`<plurals>` in the Android `strings*.xml` files of
/// `dir` (a `res/values*` directory), keyed by file name. Empty when `dir` does not exist.
fn android_string_keys(
    dir: &std::path::Path,
) -> Result<BTreeMap<String, std::collections::BTreeSet<String>>> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for entry in entries {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.starts_with("strings") || !name.ends_with(".xml") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let keys = text
            .split('<')
            .filter(|t| t.starts_with("string ") || t.starts_with("plurals "))
            .filter_map(|t| {
                t.split_once("name=\"")?
                    .1
                    .split_once('"')
                    .map(|(k, _)| k.to_owned())
            })
            .collect();
        out.insert(name, keys);
    }
    Ok(out)
}

/// Differences between two key sets per file, reported against `label` (the second set).
fn key_diff(
    label: &str,
    en: &BTreeMap<String, std::collections::BTreeSet<String>>,
    hu: &BTreeMap<String, std::collections::BTreeSet<String>>,
    errors: &mut Vec<String>,
) {
    for (file, keys) in en {
        let other = hu.get(file).cloned().unwrap_or_default();
        for k in keys.difference(&other) {
            errors.push(format!("{label}/{file}: missing `{k}`"));
        }
        for k in other.difference(keys) {
            errors.push(format!("{label}/{file}: `{k}` is not in en"));
        }
    }
    for file in hu.keys().filter(|f| !en.contains_key(*f)) {
        errors.push(format!("{label}/{file}: no en counterpart"));
    }
}

/// The `labely-i18n` source that embeds every locale's Fluent files.
const I18N_LIB: &str = "crates/i18n/src/lib.rs";

/// The Xcode project whose `knownRegions` must list every locale.
const IOS_PROJECT: &str = "mobile/ios/Labely/Labely.xcodeproj/project.pbxproj";

/// Android string resource directories checked by `i18n-check`.
const ANDROID_RES: &[&str] = &["mobile/android/app/src/main/res"];

/// iOS string catalogs checked by `i18n-check` (ADR-0032).
const IOS_CATALOGS: &[&str] = &[
    "mobile/ios/Labely/Labely/Localizable.xcstrings",
    "mobile/ios/Labely/Labely/InfoPlist.xcstrings",
    "mobile/ios/Labely/Labely/AppShortcuts.xcstrings",
];

/// iOS Swift sources whose `L("key")` and `"intent_…"` literals must be in
/// `Localizable.xcstrings` (ADR-0032, ADR-0033).
const IOS_SOURCES: &str = "mobile/ios/Labely/Labely";

/// Every key of an Xcode string catalog must have a value (a string or plural variants) in
/// every language of `langs`. Returns the keys.
fn xcstrings_check(
    path: &std::path::Path,
    label: &str,
    langs: &[String],
    errors: &mut Vec<String>,
) -> Result<std::collections::BTreeSet<String>> {
    let catalog: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let strings = catalog["strings"]
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("{label}: no `strings`"))?;
    for (key, entry) in strings {
        for lang in langs {
            let lang = lang.as_str();
            let loc = &entry["localizations"][lang];
            let value = loc["stringUnit"]["value"]
                .as_str()
                .is_some_and(|v| !v.is_empty());
            if !value && !loc["variations"].is_object() {
                errors.push(format!("{label}: `{key}` has no {lang} value"));
            }
        }
    }
    Ok(strings.keys().cloned().collect())
}

/// `L("key")` string literals (without interpolation) in the Swift files of `dir`, and the
/// `"intent_…"` keys of the App Intents' `LocalizedStringResource`s.
fn swift_l_keys(dir: &std::path::Path) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "swift") {
            continue;
        }
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = std::fs::read_to_string(&path)?;
        for part in text.split("L(\"").skip(1) {
            if let Some((key, _)) = part.split_once('"')
                && !key.contains('\\')
            {
                out.push((file.clone(), key.to_owned()));
            }
        }
        for part in text.split("\"intent_").skip(1) {
            if let Some((rest, _)) = part.split_once('"')
                && rest.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            {
                out.push((file.clone(), format!("intent_{rest}")));
            }
        }
    }
    Ok(out)
}

/// The non-English locales: the subdirectories of `crates/i18n/locales` other than `en`,
/// sorted. English is the source every other locale is compared with (docs/i18n/README.md).
fn i18n_locales(root: &std::path::Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(root).with_context(|| format!("reading {}", root.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() && name != "en" {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}

/// The Android `values-…` qualifier of a locale code: `hu` → `hu`, `pt-BR` → `pt-rBR`.
fn android_qualifier(code: &str) -> String {
    match code.split_once('-') {
        Some((lang, region)) => format!("{lang}-r{region}"),
        None => code.to_owned(),
    }
}

/// Every locale must define the same message ids as English (ADR-0009) on every surface: the
/// Fluent files (also embedded in `labely-i18n`), the Android string resources and the iOS
/// string catalogs (also a known region of the Xcode project).
fn i18n_check() -> Result<()> {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = repo.join("crates/i18n/locales");
    let locales = i18n_locales(&root)?;
    let en = ftl_keys(&root.join("en"))?;
    let mut errors = Vec::new();
    let i18n_lib = std::fs::read_to_string(repo.join(I18N_LIB))?;
    for code in std::iter::once("en").chain(locales.iter().map(String::as_str)) {
        if !i18n_lib.contains(&format!("include_str!(\"../locales/{code}/")) {
            errors.push(format!("{I18N_LIB}: locale `{code}` is not embedded"));
        }
    }
    for code in &locales {
        key_diff(code, &en, &ftl_keys(&root.join(code))?, &mut errors);
    }
    let mut files = en.len() * (1 + locales.len());
    for res in ANDROID_RES {
        let en = android_string_keys(&repo.join(res).join("values"))?;
        for code in &locales {
            let dir = format!("values-{}", android_qualifier(code));
            if !repo.join(res).join(&dir).is_dir() {
                errors.push(format!("{res}/{dir}: missing (locale `{code}`)"));
                continue;
            }
            let other = android_string_keys(&repo.join(res).join(&dir))?;
            key_diff(&format!("{res}/{dir}"), &en, &other, &mut errors);
        }
        files += en.len() * (1 + locales.len());
    }
    let pbxproj = std::fs::read_to_string(repo.join(IOS_PROJECT))?;
    let regions = pbxproj
        .split_once("knownRegions = (")
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(list, _)| list)
        .unwrap_or_default();
    for code in &locales {
        let listed = regions
            .split(',')
            .any(|r| r.trim().trim_matches('"') == code);
        if !listed {
            errors.push(format!("{IOS_PROJECT}: `{code}` is not in knownRegions"));
        }
    }
    let langs: Vec<String> = std::iter::once("en".to_owned())
        .chain(locales.iter().cloned())
        .collect();
    for catalog in IOS_CATALOGS {
        let keys = xcstrings_check(&repo.join(catalog), catalog, &langs, &mut errors)?;
        if catalog.ends_with("/Localizable.xcstrings") {
            for (file, key) in swift_l_keys(&repo.join(IOS_SOURCES))? {
                if !keys.contains(&key) {
                    errors.push(format!(
                        "{IOS_SOURCES}/{file}: key `{key}` is not in {catalog}"
                    ));
                }
            }
        }
        files += 1;
    }
    if errors.is_empty() {
        eprintln!("i18n-check: ok ({files} files)");
        Ok(())
    } else {
        bail!("i18n key mismatch:\n  {}", errors.join("\n  "))
    }
}

fn cargo(args: &[&str], envs: &[(&str, &str)]) -> Result<()> {
    eprintln!("$ cargo {}", args.join(" "));
    let status = Command::new(env!("CARGO"))
        .args(args)
        .envs(envs.iter().copied())
        .status()
        .context("running cargo")?;
    if !status.success() {
        bail!("cargo {} failed", args.join(" "));
    }
    Ok(())
}

fn layers() -> Result<()> {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .context("cargo metadata")?;
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let allowed: BTreeMap<_, _> = LAYERS.iter().copied().collect();
    let mut errors = Vec::new();
    let empty = Vec::new();
    for pkg in meta["packages"].as_array().unwrap_or(&empty) {
        let name = pkg["name"].as_str().unwrap_or_default();
        if name == "xtask" {
            continue;
        }
        let Some(ok) = allowed.get(name) else {
            errors.push(format!("{name}: not listed in xtask LAYERS"));
            continue;
        };
        for dep in pkg["dependencies"].as_array().unwrap_or(&empty) {
            let dep_name = dep["name"].as_str().unwrap_or_default();
            let is_dev = dep["kind"].as_str() == Some("dev");
            if dep_name.starts_with("labely-") && !is_dev && !ok.contains(&dep_name) {
                errors.push(format!(
                    "{name} -> {dep_name}: violates the layer rules (ADR-0003)"
                ));
            }
            if !is_dev
                && let Some((_, owners)) = RESTRICTED.iter().find(|(c, _)| *c == dep_name)
                && !owners.contains(&name)
            {
                errors.push(format!("{name} -> {dep_name}: only allowed in {owners:?}"));
            }
        }
    }
    if errors.is_empty() {
        eprintln!("layers: ok");
        Ok(())
    } else {
        bail!("layer violations:\n  {}", errors.join("\n  "))
    }
}

/// Generate the UniFFI sources for `language` (kotlin or swift) from a host build of
/// `labely-ffi` into `out` (default `target/bindings/<language>`).
fn bindings(language: &str, out: Option<String>) -> Result<()> {
    if !matches!(language, "kotlin" | "swift") {
        bail!("bindings: language must be kotlin or swift, not '{language}'");
    }
    cargo(&["build", "-p", "labely-ffi", "--lib"], &[])?;
    let lib = format!(
        "target/debug/{}labely_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let out = out.unwrap_or_else(|| format!("target/bindings/{language}"));
    cargo(
        &[
            "run",
            "-q",
            "-p",
            "labely-ffi",
            "--features",
            "bindgen",
            "--bin",
            "uniffi-bindgen",
            "--",
            "generate",
            "--library",
            &lib,
            "--language",
            language,
            "--out-dir",
            &out,
        ],
        &[],
    )?;
    eprintln!("bindings: {language} → {out}");
    Ok(())
}

/// Swift package that wraps the XCFramework (ADR-0030).
const IOS_PACKAGE: &str = "mobile/ios/LabelyFFI";
/// Rust targets in the XCFramework: device, Apple-silicon simulator, and macOS for
/// `swift test` on the host.
const APPLE_TARGETS: &[&str] = &[
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
    "aarch64-apple-darwin",
];

/// Build `labely-ffi` as a static library for [`APPLE_TARGETS`], wrap it in
/// `LabelyFFIFFI.xcframework` and put it, with the generated Swift sources, into
/// [`IOS_PACKAGE`]. `--debug` skips `--release`.
fn xcframework(debug: bool) -> Result<()> {
    if std::env::consts::OS != "macos" {
        bail!("xcframework: needs macOS and Xcode");
    }
    let profile = if debug { "debug" } else { "release" };
    let envs = [
        ("IPHONEOS_DEPLOYMENT_TARGET", "18.0"),
        ("MACOSX_DEPLOYMENT_TARGET", "15.0"),
    ];
    for target in APPLE_TARGETS {
        let mut args = vec![
            "rustc",
            "-p",
            "labely-ffi",
            "--lib",
            "--crate-type",
            "staticlib",
            "--target",
            target,
        ];
        if !debug {
            args.push("--release");
        }
        cargo(&args, &envs)?;
    }

    let bindings_dir = "target/bindings/swift";
    bindings("swift", Some(bindings_dir.into()))?;
    let headers = std::path::Path::new("target/ios/headers");
    if headers.exists() {
        std::fs::remove_dir_all(headers)?;
    }
    std::fs::create_dir_all(headers)?;
    std::fs::copy(
        format!("{bindings_dir}/LabelyFFIFFI.h"),
        headers.join("LabelyFFIFFI.h"),
    )?;
    std::fs::copy(
        format!("{bindings_dir}/LabelyFFIFFI.modulemap"),
        headers.join("module.modulemap"),
    )?;

    let out = format!("{IOS_PACKAGE}/LabelyFFIFFI.xcframework");
    if std::path::Path::new(&out).exists() {
        std::fs::remove_dir_all(&out)?;
    }
    let mut args: Vec<String> = vec!["-create-xcframework".into()];
    for target in APPLE_TARGETS {
        args.extend([
            "-library".into(),
            format!("target/{target}/{profile}/liblabely_ffi.a"),
            "-headers".into(),
            headers.display().to_string(),
        ]);
    }
    args.extend(["-output".into(), out.clone()]);
    eprintln!("$ xcodebuild {}", args.join(" "));
    let status = Command::new("xcodebuild")
        .args(&args)
        .stdout(std::process::Stdio::null())
        .status()
        .context("running xcodebuild")?;
    if !status.success() {
        bail!("xcodebuild -create-xcframework failed");
    }

    let sources = format!("{IOS_PACKAGE}/Sources/LabelyFFI");
    std::fs::create_dir_all(&sources)?;
    std::fs::copy(
        format!("{bindings_dir}/LabelyFFI.swift"),
        format!("{sources}/LabelyFFI.swift"),
    )?;
    eprintln!("xcframework: {out} ({profile})");
    Ok(())
}

/// The cargo profile of release artefacts; dist builds the CLI with the same one.
const DIST_PROFILE: &str = "dist";

/// The packager config of the studio: the checked-in `packager.json` plus what only the build
/// knows. `signing_identity` is the macOS code-signing identity, if the build signs.
fn packager_config(
    base: &str,
    target_dir: &std::path::Path,
    signing_identity: Option<&str>,
) -> Result<serde_json::Value> {
    let mut config: serde_json::Value =
        serde_json::from_str(base).context("parsing packager.json")?;
    let obj = config
        .as_object_mut()
        .context("packager.json is not an object")?;
    obj.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    obj.insert(
        "binariesDir".into(),
        target_dir.join(DIST_PROFILE).to_string_lossy().into(),
    );
    obj.insert(
        "outDir".into(),
        target_dir.join("packager").to_string_lossy().into(),
    );
    if let Some(identity) = signing_identity {
        obj.entry("macos")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .context("packager.json: macos is not an object")?
            .insert("signingIdentity".into(), identity.into());
    }
    Ok(config)
}

/// The cargo-packager formats of ADR-0038 on the host OS. Without `--formats`, cargo-packager
/// builds NSIS on Windows rather than the MSI.
const fn default_formats() -> &'static str {
    if cfg!(target_os = "macos") {
        "app,dmg"
    } else if cfg!(target_os = "windows") {
        "wix"
    } else {
        "appimage,deb"
    }
}

/// The architecture in the name of cargo-packager's `AppRun-<arch>` download.
#[cfg(unix)]
fn apprun_arch(arch: &str) -> &str {
    match arch {
        "x86" => "i686",
        "arm" => "armhf",
        other => other,
    }
}

/// Where cargo-packager keeps the tools it downloads on Linux: `.cargo-packager` in the XDG
/// cache directory. A relative `XDG_CACHE_HOME` is ignored, as the `dirs` crate does.
#[cfg(unix)]
fn packager_tools_dir(
    xdg_cache_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    let cache = xdg_cache_home
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| {
            home.filter(|home| !home.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".cache"))
        })?;
    Some(cache.join(".cargo-packager"))
}

/// Whether a `--formats` list of cargo-packager builds the AppImage.
#[cfg(unix)]
fn builds_appimage(formats: &str) -> bool {
    formats
        .split(',')
        .any(|format| matches!(format.trim(), "appimage" | "all" | "default"))
}

/// Puts `AppRun-<arch>` into cargo-packager's tools directory with mode 0755.
///
/// cargo-packager 0.11.8 downloads the file only when it is missing and gives it mode 0764.
/// Its script copies the file into the AppDir, where it arrives as 0744, and appimagetool
/// refuses an `AppRun` below 0755. So the file is put there first, with `fetch` when it is
/// missing, and gets the mode the copy needs.
#[cfg(unix)]
fn ensure_apprun(
    tools_dir: &std::path::Path,
    arch: &str,
    fetch: impl FnOnce(&str, &std::path::Path) -> Result<()>,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tools_dir.join("AppImage");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let name = format!("AppRun-{}", apprun_arch(arch));
    let path = dir.join(&name);
    if !path.exists() {
        // A partial download must not be taken for the file.
        let partial = dir.join(format!("{name}.partial"));
        fetch(&name, &partial)?;
        std::fs::rename(&partial, &path)
            .with_context(|| format!("moving {} into place", path.display()))?;
    }
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .with_context(|| format!("setting the mode of {}", path.display()))
}

/// Downloads cargo-packager's `AppRun` (the URL is the one cargo-packager 0.11.8 uses).
#[cfg(unix)]
fn fetch_apprun(name: &str, to: &std::path::Path) -> Result<()> {
    let url = format!(
        "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/{name}"
    );
    eprintln!("$ curl -fsSL --retry 3 -o {} {url}", to.display());
    let status = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(to)
        .arg(&url)
        .status()
        .context("running curl")?;
    if !status.success() {
        bail!("downloading {url} failed");
    }
    Ok(())
}

/// Builds the studio and packages it with cargo-packager (ADR-0038): `.app` and `.dmg` on
/// macOS, MSI on Windows, AppImage and deb on Linux. `formats` replaces that list.
///
/// macOS signs when `LABELY_SIGNING_IDENTITY` is set, and notarises when the `APPLE_*`
/// variables of cargo-packager are set too.
fn package(formats: Option<String>) -> Result<()> {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let repo = repo.canonicalize().context("finding the repository")?;
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| repo.join("target"), std::path::PathBuf::from);
    cargo(
        &["build", "--profile", DIST_PROFILE, "-p", "labely-studio"],
        &[],
    )?;
    let base = std::fs::read_to_string(repo.join("crates/studio/packaging/packager.json"))
        .context("reading packager.json")?;
    // An unset CI secret arrives as an empty variable.
    let identity = std::env::var("LABELY_SIGNING_IDENTITY")
        .ok()
        .filter(|identity| !identity.is_empty());
    if identity.is_none() && cfg!(target_os = "macos") {
        eprintln!("package: LABELY_SIGNING_IDENTITY is not set, the app is not signed");
    }
    let config = packager_config(&base, &target_dir, identity.as_deref())?;
    let mut cmd = Command::new(env!("CARGO"));
    cmd.current_dir(&repo)
        .args(["packager", "--config", &config.to_string()]);
    let formats = formats.as_deref().unwrap_or(default_formats());
    #[cfg(unix)]
    if cfg!(target_os = "linux") && builds_appimage(formats) {
        let tools_dir =
            packager_tools_dir(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"))
                .context("finding the cache directory of cargo-packager")?;
        ensure_apprun(&tools_dir, std::env::consts::ARCH, fetch_apprun)?;
    }
    cmd.args(["--formats", formats]);
    eprintln!("$ cargo packager --config <packager.json> --formats {formats}");
    let status = cmd.status().context(
        "running cargo packager (install it with `cargo install cargo-packager --locked`)",
    )?;
    if !status.success() {
        bail!("cargo packager failed");
    }
    eprintln!("package: {}", target_dir.join("packager").display());
    Ok(())
}

fn ci() -> Result<()> {
    cargo(&["fmt", "--all", "--check"], &[])?;
    layers()?;
    i18n_check()?;
    cargo(
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        &[],
    )?;
    cargo(
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        &[],
    )?;
    cargo(&["test", "--workspace", "--all-features"], &[])?;
    // Without the `pdf` feature (ADR-0053) the crates still build, and PDF import answers
    // `disabled`. The workspace runs above turn it on, so this needs runs of its own.
    cargo(
        &[
            "clippy",
            "-p",
            "labely-render",
            "-p",
            "labely-printers",
            "-p",
            "labely-cli",
            "-p",
            "labely-studio",
            "-p",
            "labely-ffi",
            "--no-default-features",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        &[],
    )?;
    cargo(
        &["test", "-p", "labely-render", "--no-default-features"],
        &[],
    )?;
    cargo(
        &[
            "test",
            "-p",
            "labely-cli",
            "--no-default-features",
            "--test",
            "pdf_import",
        ],
        &[],
    )?;
    Ok(())
}

fn main() -> Result<()> {
    let task = std::env::args().nth(1).unwrap_or_default();
    match task.as_str() {
        "ci" => ci(),
        "layers" => layers(),
        "bless" => cargo(&["test", "-p", "labely-render"], &[("LABELY_BLESS", "1")]),
        "i18n-check" => i18n_check(),
        // Prints the current schema hash (pinned with API_VERSION in core's schema test).
        "schema-hash" => cargo(
            &[
                "test",
                "-p",
                "labely-core",
                "--test",
                "it",
                "api_version_matches_schema_hash",
                "--",
                "--nocapture",
            ],
            &[],
        ),
        "bindings" => bindings(
            &std::env::args().nth(2).unwrap_or_else(|| "kotlin".into()),
            std::env::args().nth(3),
        ),
        "xcframework" => xcframework(std::env::args().nth(2).as_deref() == Some("--debug")),
        "package" => package(std::env::args().nth(2)),
        _ => {
            eprintln!(
                "usage: cargo xtask <ci|layers|bless|i18n-check|schema-hash|bindings [kotlin|swift] [out-dir]|xcframework [--debug]|package [formats]>"
            );
            std::process::exit(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = include_str!("../../crates/studio/packaging/packager.json");

    #[test]
    fn android_qualifier_adds_the_region_prefix() {
        assert_eq!(android_qualifier("hu"), "hu");
        assert_eq!(android_qualifier("pt-BR"), "pt-rBR");
    }

    #[test]
    fn i18n_locales_lists_the_non_english_locales() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/i18n/locales");
        let locales = i18n_locales(&root)?;
        assert!(locales.iter().any(|l| l == "hu"));
        assert!(!locales.iter().any(|l| l == "en"));
        Ok(())
    }

    #[test]
    fn packager_config_adds_build_facts() -> Result<()> {
        let config = packager_config(BASE, std::path::Path::new("/t"), None)?;
        assert_eq!(config["version"], env!("CARGO_PKG_VERSION"));
        let t = std::path::Path::new("/t");
        assert_eq!(config["binariesDir"], t.join("dist").display().to_string());
        assert_eq!(config["outDir"], t.join("packager").display().to_string());
        assert_eq!(config["macos"]["signingIdentity"], serde_json::Value::Null);
        // The checked-in part stays.
        assert_eq!(config["identifier"], "org.labely.studio");
        Ok(())
    }

    #[test]
    fn packager_config_signs_with_the_given_identity() -> Result<()> {
        let config = packager_config(BASE, std::path::Path::new("/t"), Some("Developer ID"))?;
        assert_eq!(config["macos"]["signingIdentity"], "Developer ID");
        assert_eq!(config["macos"]["minimumSystemVersion"], "11.0");
        Ok(())
    }

    /// dist 0.34.0 writes `uses: $/...` for the custom jobs; the file is fixed by hand
    /// (ADR-0039), and a later `dist generate` must not bring the bug back.
    #[test]
    fn release_workflow_calls_the_custom_jobs() {
        let release = include_str!("../../.github/workflows/release.yml");
        assert!(!release.contains("uses: $/"), "run the fix of ADR-0039");
        for job in ["release-studio", "release-mobile", "release-checksums"] {
            assert!(
                release.contains(&format!("uses: ./.github/workflows/{job}.yml")),
                "{job} is not called"
            );
        }
    }

    /// The Xcode project repeats the workspace version; Android reads it from Cargo.toml.
    #[test]
    fn ios_version_is_the_workspace_version() {
        let project = include_str!("../../mobile/ios/Labely/Labely.xcodeproj/project.pbxproj");
        let expected = format!("MARKETING_VERSION = {};", env!("CARGO_PKG_VERSION"));
        let versions: Vec<&str> = project
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("MARKETING_VERSION"))
            .collect();
        assert!(!versions.is_empty());
        assert!(
            versions.iter().all(|line| *line == expected),
            "{versions:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn packager_tools_dir_follows_the_xdg_cache_directory() {
        let dir = |xdg: Option<&str>, home: Option<&str>| {
            packager_tools_dir(xdg.map(Into::into), home.map(Into::into))
        };
        let path = |p: &str| Some(std::path::PathBuf::from(p));
        assert_eq!(dir(Some("/c"), Some("/h")), path("/c/.cargo-packager"));
        assert_eq!(dir(None, Some("/h")), path("/h/.cache/.cargo-packager"));
        assert_eq!(
            dir(Some("rel"), Some("/h")),
            path("/h/.cache/.cargo-packager")
        );
        assert_eq!(dir(None, None), None);
    }

    #[cfg(unix)]
    #[test]
    fn builds_appimage_reads_the_formats_list() {
        assert!(builds_appimage("appimage,deb"));
        assert!(builds_appimage("deb, appimage"));
        assert!(builds_appimage("all"));
        assert!(!builds_appimage("deb"));
        assert!(!builds_appimage("app,dmg"));
    }

    /// appimagetool refuses an `AppRun` below mode 0755 (#171).
    #[cfg(unix)]
    #[test]
    fn ensure_apprun_leaves_an_executable_file() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let tools =
            std::env::temp_dir().join(format!("labely-xtask-apprun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tools);
        let mode = |path: &std::path::Path| -> Result<u32> {
            Ok(std::fs::metadata(path)?.permissions().mode() & 0o777)
        };

        // Missing: fetched, under the name cargo-packager looks for.
        ensure_apprun(&tools, "x86", |name, to| {
            assert_eq!(name, "AppRun-i686");
            std::fs::write(to, "fetched")?;
            Ok(())
        })?;
        let apprun = tools.join("AppImage/AppRun-i686");
        assert_eq!(std::fs::read_to_string(&apprun)?, "fetched");
        assert_eq!(mode(&apprun)?, 0o755);
        assert!(!tools.join("AppImage/AppRun-i686.partial").exists());

        // Already there with cargo-packager's mode: kept, and made executable for all.
        let cached = tools.join("AppImage/AppRun-aarch64");
        std::fs::write(&cached, "cached")?;
        std::fs::set_permissions(&cached, std::fs::Permissions::from_mode(0o764))?;
        ensure_apprun(&tools, "aarch64", |_, _| bail!("must not fetch"))?;
        assert_eq!(std::fs::read_to_string(&cached)?, "cached");
        assert_eq!(mode(&cached)?, 0o755);

        // A failed fetch leaves no file behind.
        assert!(ensure_apprun(&tools, "arm", |_, _| bail!("offline")).is_err());
        assert!(!tools.join("AppImage/AppRun-armhf").exists());

        std::fs::remove_dir_all(&tools)?;
        Ok(())
    }

    #[test]
    fn packaged_files_exist() -> Result<()> {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let config: serde_json::Value = serde_json::from_str(BASE)?;
        let mut paths: Vec<&str> = config["icons"]
            .as_array()
            .context("icons")?
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        paths.extend(config["macos"]["infoPlistPath"].as_str());
        paths.extend(config["licenseFile"].as_str());
        assert!(paths.len() >= 8, "{paths:?}");
        for path in paths {
            assert!(repo.join(path).is_file(), "{path} is missing");
        }
        Ok(())
    }
}
