//! Project automation:
//! `cargo xtask <ci|layers|bless|i18n-check|schema-hash|bindings|xcframework|package>`.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use anyhow::{Context, Result, bail};
#[cfg(unix)]
use sha2::{Digest as _, Sha256};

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

/// The ids of a Fluent file in order, repeated ones included, each with the `$variables` its
/// value uses.
fn ftl_messages(text: &str) -> Vec<(String, BTreeSet<String>)> {
    let mut out: Vec<(String, BTreeSet<String>)> = Vec::new();
    let mut in_message = false;
    for line in text.lines() {
        let body = if line.starts_with([' ', '}']) {
            line
        } else {
            let is_id = |id: &str| {
                id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '-')
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            };
            match line.split_once('=') {
                Some((id, value)) if is_id(id.trim_end()) => {
                    out.push((id.trim_end().to_owned(), BTreeSet::new()));
                    in_message = true;
                    value
                }
                _ => {
                    in_message &= line.is_empty();
                    continue;
                }
            }
        };
        if in_message && let Some((_, vars)) = out.last_mut() {
            vars.extend(ftl_variables(body));
        }
    }
    out
}

/// The `$variables` of a piece of a Fluent value: `{ $name }`, `{ $name -> …` and
/// `{ FUNCTION($name) }`. Any other `$` is text.
fn ftl_variables(text: &str) -> impl Iterator<Item = String> {
    text.match_indices('$').filter_map(|(at, _)| {
        let name: String = text[at + 1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        (text[..at].trim_end().ends_with(['{', '(']) && !name.is_empty()).then_some(name)
    })
}

type FtlFiles = BTreeMap<String, Vec<(String, BTreeSet<String>)>>;

/// The messages of every `.ftl` file in `dir`, keyed by file name.
fn ftl_files(dir: &std::path::Path) -> Result<FtlFiles> {
    let mut out = BTreeMap::new();
    for (name, path) in source_files(dir, "ftl")? {
        out.insert(name, ftl_messages(&std::fs::read_to_string(&path)?));
    }
    Ok(out)
}

fn ftl_keys(files: &FtlFiles) -> BTreeMap<String, BTreeSet<String>> {
    files
        .iter()
        .map(|(name, msgs)| (name.clone(), msgs.iter().map(|(k, _)| k.clone()).collect()))
        .collect()
}

/// The variables of every message of a locale. An id defined twice, in one file or in two, is
/// an error: Fluent keeps only the first definition.
fn ftl_unique(
    code: &str,
    files: &FtlFiles,
    errors: &mut Vec<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut seen: BTreeMap<String, (&str, BTreeSet<String>)> = BTreeMap::new();
    for (file, msgs) in files {
        for (key, vars) in msgs {
            if let Some((first, _)) = seen.get(key) {
                errors.push(format!(
                    "{code}/{file}: duplicate `{key}` (already in {first})"
                ));
            } else {
                seen.insert(key.clone(), (file, vars.clone()));
            }
        }
    }
    seen.into_iter().map(|(k, (_, vars))| (k, vars)).collect()
}

/// Messages that do not use the same variables as in English. Missing keys are left to
/// [`key_diff`].
fn placeholder_diff(
    code: &str,
    en: &BTreeMap<String, BTreeSet<String>>,
    other: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<String>,
) {
    for (key, vars) in en {
        let Some(found) = other.get(key) else {
            continue;
        };
        for v in vars.difference(found) {
            errors.push(format!("{code}: `{key}` does not use `${v}`"));
        }
        for v in found.difference(vars) {
            errors.push(format!("{code}: `{key}` uses `${v}`, which en does not"));
        }
    }
}

/// The English Fluent files that `lib` (the source of `labely-i18n`) does not embed for `code`.
fn embed_check(lib: &str, code: &str, en: &FtlFiles, errors: &mut Vec<String>) {
    for file in en.keys() {
        let include = format!("include_str!(\"../locales/{code}/{file}\")");
        let embedded = lib
            .lines()
            .any(|l| !l.trim_start().starts_with("//") && l.contains(&include));
        if !embedded {
            errors.push(format!("{I18N_LIB}: `{code}/{file}` is not embedded"));
        }
    }
}

/// The files with extension `ext` under `dir`, subdirectories included, sorted, each with its
/// `/`-separated path relative to `dir`. Hidden entries (`._x` on exFAT) are skipped.
fn source_files(dir: &std::path::Path, ext: &str) -> Result<Vec<(String, std::path::PathBuf)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if entry.file_type()?.is_dir() {
            let inner = source_files(&path, ext)?;
            out.extend(inner.into_iter().map(|(n, p)| (format!("{name}/{n}"), p)));
        } else if path.extension().is_some_and(|e| e == ext) {
            out.push((name, path));
        }
    }
    out.sort();
    Ok(out)
}

/// The crates under `crates` that depend on `labely-i18n`.
fn i18n_users(crates: &std::path::Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(crates)? {
        let entry = entry?;
        let manifest = entry.path().join("Cargo.toml");
        if manifest.is_file()
            && std::fs::read_to_string(manifest)?
                .lines()
                .any(|l| l.starts_with("labely-i18n"))
        {
            out.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    out.sort();
    Ok(out)
}

/// The keys written as a literal first argument of `t(…)` or `t_args(…)` in Rust source, with
/// their line. Keys built at run time (`format!`, a variable, a constant, a match) are not
/// literals there and are skipped.
fn rust_t_keys(text: &str) -> Vec<(usize, String)> {
    let code: String = text
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("//") {
                "\n".to_owned()
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    let mut out = Vec::new();
    for call in ["t(", "t_args("] {
        for (at, _) in code.match_indices(call) {
            let inside_name = code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            let literal = code[at + call.len()..]
                .trim_start()
                .strip_prefix('"')
                .and_then(|rest| rest.split_once('"'));
            if let Some((key, _)) = literal
                && !inside_name
            {
                out.push((code[..at].matches('\n').count() + 1, key.to_owned()));
            }
        }
    }
    out.sort();
    out
}

/// `name` attributes of every `<string>`/`<plurals>` in the Android `strings*.xml` files of
/// `dir` (a `res/values*` directory), keyed by file name. Empty when `dir` does not exist.
fn android_string_keys(dir: &std::path::Path) -> Result<BTreeMap<String, BTreeSet<String>>> {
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
    en: &BTreeMap<String, BTreeSet<String>>,
    hu: &BTreeMap<String, BTreeSet<String>>,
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
) -> Result<BTreeSet<String>> {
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

/// `L("key")` string literals (without interpolation) in the Swift files under `dir`, and the
/// `"intent_…"` keys of the App Intents' `LocalizedStringResource`s.
fn swift_l_keys(dir: &std::path::Path) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (file, path) in source_files(dir, "swift")? {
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
/// string catalogs (also a known region of the Xcode project). Fluent ids must also be unique
/// and use the English variables, and the key literals in Rust and Swift code must exist.
fn i18n_check() -> Result<()> {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = repo.join("crates/i18n/locales");
    let locales = i18n_locales(&root)?;
    let mut errors = Vec::new();
    let en_files = ftl_files(&root.join("en"))?;
    let en = ftl_keys(&en_files);
    let en_vars = ftl_unique("en", &en_files, &mut errors);
    let i18n_lib = std::fs::read_to_string(repo.join(I18N_LIB))?;
    for code in std::iter::once("en").chain(locales.iter().map(String::as_str)) {
        embed_check(&i18n_lib, code, &en_files, &mut errors);
    }
    for code in &locales {
        let files = ftl_files(&root.join(code))?;
        key_diff(code, &en, &ftl_keys(&files), &mut errors);
        let vars = ftl_unique(code, &files, &mut errors);
        placeholder_diff(code, &en_vars, &vars, &mut errors);
    }
    for user in i18n_users(&repo.join("crates"))? {
        for (file, path) in source_files(&repo.join("crates").join(&user), "rs")? {
            for (line, key) in rust_t_keys(&std::fs::read_to_string(&path)?) {
                if !en_vars.contains_key(&key) {
                    errors.push(format!(
                        "crates/{user}/{file}:{line}: key `{key}` is not in en/*.ftl"
                    ));
                }
            }
        }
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
        bail!("i18n-check failed:\n  {}", errors.join("\n  "))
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

/// `cargo metadata` of the workspace, without its dependencies.
fn metadata_command() -> Command {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args(["metadata", "--format-version", "1", "--no-deps"]);
    cmd
}

/// Runs [`metadata_command`] and parses its output.
fn read_metadata(cmd: &mut Command) -> Result<serde_json::Value> {
    let out = cmd.output().context("running cargo metadata")?;
    if !out.status.success() {
        bail!(
            "cargo metadata failed ({}):\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim_end()
        );
    }
    serde_json::from_slice(&out.stdout).context("parsing the output of cargo metadata")
}

/// The absolute target directory of a [`read_metadata`] result.
fn target_directory(meta: &serde_json::Value) -> Result<std::path::PathBuf> {
    meta["target_directory"]
        .as_str()
        .map(std::path::PathBuf::from)
        .context("cargo metadata names no target_directory")
}

/// Where cargo puts build output. Cargo itself is asked, so `CARGO_TARGET_DIR` (a relative
/// one too) and `build.target-dir` of a cargo config count.
fn target_dir() -> Result<std::path::PathBuf> {
    target_directory(&read_metadata(&mut metadata_command())?)
}

fn layers() -> Result<()> {
    let meta = read_metadata(&mut metadata_command())?;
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
/// `labely-ffi` into `out` (default `bindings/<language>` in [`target_dir`]).
fn bindings(language: &str, out: Option<String>) -> Result<()> {
    if !matches!(language, "kotlin" | "swift") {
        bail!("bindings: language must be kotlin or swift, not '{language}'");
    }
    let target_dir = target_dir()?;
    cargo(&["build", "-p", "labely-ffi", "--lib"], &[])?;
    let lib = target_dir
        .join("debug")
        .join(format!(
            "{}labely_ffi{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ))
        .display()
        .to_string();
    let out = out.unwrap_or_else(|| {
        target_dir
            .join("bindings")
            .join(language)
            .display()
            .to_string()
    });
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
    let target_dir = target_dir()?;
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

    let bindings_dir = target_dir.join("bindings/swift");
    bindings("swift", Some(bindings_dir.display().to_string()))?;
    let headers = target_dir.join("ios/headers");
    if headers.exists() {
        std::fs::remove_dir_all(&headers)?;
    }
    std::fs::create_dir_all(&headers)?;
    std::fs::copy(
        bindings_dir.join("LabelyFFIFFI.h"),
        headers.join("LabelyFFIFFI.h"),
    )?;
    std::fs::copy(
        bindings_dir.join("LabelyFFIFFI.modulemap"),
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
            target_dir
                .join(format!("{target}/{profile}/liblabely_ffi.a"))
                .display()
                .to_string(),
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
        bindings_dir.join("LabelyFFI.swift"),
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

/// A file that the AppImage build runs or packs, pinned by its SHA-256.
#[cfg(unix)]
struct AppImageTool {
    /// The name in cargo-packager's tools directory.
    file: String,
    url: String,
    sha256: &'static str,
}

/// The files that the AppImage build would otherwise download unchecked, for an architecture.
///
/// cargo-packager 0.11.8 downloads the first three when they are missing: linuxdeploy from a
/// release whose files were replaced before, its plugin from the moving `continuous` tag. The
/// appimagetool inside the plugin downloads the fourth, the runtime that starts the finished
/// AppImage, from `continuous` too, unless `LDAI_RUNTIME_FILE` names a file.
///
/// The digests are of downloads made on 2026-12-17. GitHub reports the same ones, except for
/// the plugin, whose release is older than GitHub's digests.
#[cfg(unix)]
fn appimage_tools(arch: &str) -> Option<[AppImageTool; 4]> {
    // cargo-packager's name for the architecture, its name for linuxdeploy's, and the name in
    // the linuxdeploy release.
    let (arch, linuxdeploy, linuxdeploy_asset, [apprun, deploy, plugin, runtime]) = match arch {
        "x86_64" => (
            "x86_64",
            "x86_64",
            "x86_64",
            [
                "f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f",
                "c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d",
                "992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3",
                "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
            ],
        ),
        "aarch64" => (
            "aarch64",
            "aarch64",
            "aarch64",
            [
                "072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578",
                "620095110d693282b8ebeb244a95b5e911cf8f65f76c88b4b47d16ae6346fcff",
                "83c292149274965a865dcd44c135cfca8ba28c6b7de3eb628d4b8b5f248af17c",
                "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444",
            ],
        ),
        "x86" => (
            "i686",
            "i386",
            "i386",
            [
                "a573a682b1a4a3e9b5dddbd1f5785749b7bba6013149b51ae99d0f123fe11691",
                "a2a88d142aac42db779483ca07c10dbf318b27f514691107fc88a202faae17b5",
                "cb2e4bb048f9b6138c8a6aa847a7fe1b3f294d5f64f7506268bba1ce81a96e14",
                "e72ea0b140a0a16e680713238a6f30aad278b62c4ca17919c554864124515498",
            ],
        ),
        "arm" => (
            "armhf",
            "arm",
            "armhf",
            [
                "b14d89f0762bcf09fc6af2359d936675928b8833ff52a1aeda68cb28a309f6ba",
                "e359161979fa4bee50b92ce7102fb510299caebf34f711d983fba7a8f4bb1c2e",
                "c15dc8fb0478c4656a81d664176786e1a42a70746095ca66e1ca1d59ad4b74ea",
                "e9060d37577b8a29914ec12d8740add24e19ff29012fb1fa0f60daf62db0688d",
            ],
        ),
        _ => return None,
    };
    let tool = |file: String, repo: &str, tag: &str, asset: String, sha256| AppImageTool {
        file,
        url: format!("https://github.com/{repo}/releases/download/{tag}/{asset}"),
        sha256,
    };
    Some([
        tool(
            format!("AppRun-{arch}"),
            "tauri-apps/binary-releases",
            "apprun-old",
            format!("AppRun-{arch}"),
            apprun,
        ),
        tool(
            format!("linuxdeploy-{linuxdeploy}.AppImage"),
            "linuxdeploy/linuxdeploy",
            "1-alpha-20251107-1",
            format!("linuxdeploy-{linuxdeploy_asset}.AppImage"),
            deploy,
        ),
        tool(
            "linuxdeploy-plugin-appimage.AppImage".into(),
            "linuxdeploy/linuxdeploy-plugin-appimage",
            "1-alpha-20250213-1",
            format!("linuxdeploy-plugin-appimage-{arch}.AppImage"),
            plugin,
        ),
        tool(
            format!("runtime-{arch}"),
            "AppImage/type2-runtime",
            "20251108",
            format!("runtime-{arch}"),
            runtime,
        ),
    ])
}

/// The SHA-256 of a file in lower-case hex.
#[cfg(unix)]
fn sha256_of(path: &std::path::Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Checks the SHA-256 of a downloaded file and deletes the file when it does not match.
#[cfg(unix)]
fn verify_sha256(path: &std::path::Path, expected: &str) -> Result<()> {
    let actual = sha256_of(path)?;
    if actual != expected {
        std::fs::remove_file(path)
            .with_context(|| format!("deleting {}, which has a wrong SHA-256", path.display()))?;
        bail!(
            "{} has the SHA-256 {actual}, not the pinned {expected}; the file was deleted",
            path.display()
        );
    }
    Ok(())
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

/// Puts a tool into cargo-packager's tools directory with mode 0755 and returns its path.
///
/// cargo-packager 0.11.8 uses a file that is already there without a check, and gives its own
/// downloads mode 0764. `AppRun` then arrives in the AppDir as 0744, and appimagetool refuses
/// it below 0755.
///
/// A file with another digest is fetched again: an earlier cargo-packager may have downloaded
/// it, and its script overwrites three bytes of linuxdeploy in place on every run.
#[cfg(unix)]
fn ensure_appimage_tool(
    tools_dir: &std::path::Path,
    tool: &AppImageTool,
    fetch: impl FnOnce(&str, &std::path::Path) -> Result<()>,
) -> Result<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tools_dir.join("AppImage");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join(&tool.file);
    if !path.exists() || sha256_of(&path)? != tool.sha256 {
        // A partial download must not be taken for the file.
        let partial = dir.join(format!("{}.partial", tool.file));
        fetch(&tool.url, &partial)?;
        verify_sha256(&partial, tool.sha256)?;
        std::fs::rename(&partial, &path)
            .with_context(|| format!("moving {} into place", path.display()))?;
    }
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .with_context(|| format!("setting the mode of {}", path.display()))?;
    Ok(path)
}

/// Downloads a file. The caller checks its digest.
#[cfg(unix)]
fn download(url: &str, to: &std::path::Path) -> Result<()> {
    eprintln!("$ curl -fsSL --retry 3 -o {} {url}", to.display());
    let status = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(to)
        .arg(url)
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
    let target_dir = target_dir()?;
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
        let arch = std::env::consts::ARCH;
        let [apprun, linuxdeploy, plugin, runtime] =
            appimage_tools(arch).with_context(|| format!("no AppImage tools for {arch}"))?;
        for tool in [apprun, linuxdeploy, plugin] {
            ensure_appimage_tool(&tools_dir, &tool, download)?;
        }
        // Without it appimagetool downloads the runtime itself.
        let runtime = ensure_appimage_tool(&tools_dir, &runtime, download)?;
        cmd.env("LDAI_RUNTIME_FILE", runtime);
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
        &[
            "test",
            "-p",
            "labely-render",
            "-p",
            "labely-studio",
            "-p",
            "labely-ffi",
            "--no-default-features",
        ],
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
    fn failed_metadata_reports_the_stderr_of_cargo() {
        let mut cmd = metadata_command();
        cmd.args(["--manifest-path", "no-such-dir/Cargo.toml"]);
        let err = read_metadata(&mut cmd).unwrap_err().to_string();
        assert!(err.starts_with("cargo metadata failed"), "{err}");
        assert!(err.contains("no-such-dir"), "{err}");
    }

    #[test]
    fn target_dir_follows_the_environment_and_the_config() -> Result<()> {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // Relative directories count from the current one, as for `cargo build`.
        let mut env = metadata_command();
        env.current_dir(here).env("CARGO_TARGET_DIR", "env-target");
        let dir = target_directory(&read_metadata(&mut env)?)?;
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(dir.ends_with("xtask/env-target"), "{}", dir.display());

        let mut config = metadata_command();
        config
            .current_dir(here)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_TARGET_DIR")
            .args(["--config", "build.target-dir='config-target'"]);
        let dir = target_directory(&read_metadata(&mut config)?)?;
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(dir.ends_with("config-target"), "{}", dir.display());
        Ok(())
    }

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

    fn ftl(files: &[(&str, &str)]) -> FtlFiles {
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), ftl_messages(text)))
            .collect()
    }

    #[test]
    fn ftl_messages_reads_ids_and_variables() {
        let text = "# c = { $no }\na = { $x } costs 5 $y\nb =\n    { $n ->\n        [one] 1\n\n       \
                    *[other] { NUMBER($m) }\n    }\n# d = 1\n    { $no }\n";
        let vars = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        assert_eq!(
            ftl_messages(text),
            [
                ("a".to_owned(), vars(&["x"])),
                ("b".to_owned(), vars(&["m", "n"])),
            ]
        );
    }

    #[test]
    fn duplicate_ftl_ids_are_errors() {
        let mut errors = Vec::new();
        ftl_unique(
            "hu",
            &ftl(&[("a.ftl", "x = 1\ny = 1\n"), ("b.ftl", "z = 1\n")]),
            &mut errors,
        );
        assert!(errors.is_empty(), "{errors:?}");
        ftl_unique(
            "hu",
            &ftl(&[("a.ftl", "x = 1\nx = 2\ny = 1\n"), ("b.ftl", "y = 1\n")]),
            &mut errors,
        );
        assert_eq!(
            errors,
            [
                "hu/a.ftl: duplicate `x` (already in a.ftl)",
                "hu/b.ftl: duplicate `y` (already in a.ftl)",
            ]
        );
    }

    #[test]
    fn placeholders_must_match_english() {
        let vars = |text: &str| ftl_unique("", &ftl(&[("a.ftl", text)]), &mut Vec::new());
        let en = vars("a = { $file } to { $dir }\nb = { $n } items\nc = { $n }\n");
        let mut errors = Vec::new();
        // The order and the number of uses are free.
        let good = vars("a = { $dir }: { $file }\nb = { $n ->\n   *[other] { $n } db\n }\n");
        placeholder_diff("hu", &en, &good, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        let bad = vars("a = { $file } to { $dri }\nb = items\n");
        placeholder_diff("hu", &en, &bad, &mut errors);
        assert_eq!(
            errors,
            [
                "hu: `a` does not use `$dir`",
                "hu: `a` uses `$dri`, which en does not",
                "hu: `b` does not use `$n`",
            ]
        );
    }

    #[test]
    fn every_english_file_must_be_embedded() {
        let en = ftl(&[("common.ftl", ""), ("new.ftl", "")]);
        let lib = "include_str!(\"../locales/hu/common.ftl\"),\n\
                   // include_str!(\"../locales/hu/new.ftl\"),\n\
                   include_str!(\"../locales/en/new.ftl\"),\n";
        let mut errors = Vec::new();
        embed_check(lib, "hu", &en, &mut errors);
        assert_eq!(
            errors,
            ["crates/i18n/src/lib.rs: `hu/new.ftl` is not embedded"]
        );
    }

    #[test]
    fn rust_t_keys_finds_literals_only() {
        let text = r#"
            app.i18n.t("a-one");
            // app.i18n.t("commented");
            i18n.t_args(
                "a-two",
                &[("count", Arg::Num(1.0))],
            );
            t("a-three");
            app.i18n.t(&format!("kind-{kind}"));
            app.i18n.t(key); app.i18n.t(KEY); app.i18n.t(state_key("x"));
            app.i18n.t(match m { M::A => "arm", _ => "other" });
            t(app, "history.undo"); list.insert("x"); set("y");
        "#;
        let keys = rust_t_keys(text);
        assert_eq!(
            keys,
            [
                (2, "a-one".to_owned()),
                (4, "a-two".to_owned()),
                (8, "a-three".to_owned()),
            ]
        );
    }

    /// The scanners must not pass because they look in the wrong place.
    #[test]
    fn key_scanners_reach_the_frontends() -> Result<()> {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
        assert_eq!(i18n_users(&crates)?, ["cli", "studio"]);
        let mut found = 0;
        for (_, path) in source_files(&crates.join("studio"), "rs")? {
            found += rust_t_keys(&std::fs::read_to_string(path)?).len();
        }
        assert!(found > 100, "{found}");
        Ok(())
    }

    #[test]
    fn swift_l_keys_reads_subdirectories() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("labely-xtask-swift-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Views/Home"))?;
        std::fs::write(dir.join("App.swift"), r#"L("top") L("kind_\(type)")"#)?;
        std::fs::write(dir.join("Views/Home/Home.swift"), r#"L("nested")"#)?;
        let keys = swift_l_keys(&dir);
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(
            keys?,
            [
                ("App.swift".to_owned(), "top".to_owned()),
                ("Views/Home/Home.swift".to_owned(), "nested".to_owned()),
            ]
        );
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

    /// The fixes of docs/releasing.md that a later `dist generate` would undo (#266).
    #[test]
    fn release_workflow_keeps_the_hand_fixes() {
        let release = include_str!("../../.github/workflows/release.yml");
        let (top, jobs) = release.split_once("\njobs:").unwrap_or_default();
        assert!(top.contains("\"contents\": \"read\""), "workflow token");
        assert!(!top.contains("\"write\""), "workflow token");
        // `host` and `custom-release-checksums`
        assert_eq!(jobs.matches("\"contents\": \"write\"").count(), 2);
        // A tag name reaches a shell only through `env:`.
        for line in jobs.lines().map(str::trim_start) {
            if line.contains("github.ref_name") || line.contains("outputs.tag") {
                assert!(
                    ["tag: ", "tag-flag: ", "TAG: "]
                        .iter()
                        .any(|key| line.starts_with(key)),
                    "{line}"
                );
            }
        }
    }

    /// The workflows that use signing secrets have no pull request trigger, and the ones that
    /// call them for a pull request pass no secrets on (#266).
    #[test]
    fn pull_requests_get_no_signing_secrets() {
        for signing in [
            include_str!("../../.github/workflows/release-studio.yml"),
            include_str!("../../.github/workflows/release-mobile.yml"),
        ] {
            assert!(signing.contains("secrets."));
            assert!(!signing.contains("pull_request:"));
        }
        for check in [
            include_str!("../../.github/workflows/check-studio.yml"),
            include_str!("../../.github/workflows/check-mobile.yml"),
        ] {
            assert!(check.contains("pull_request:"));
            assert!(
                !check
                    .lines()
                    .any(|l| l.trim_start().starts_with("secrets:"))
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

    /// cargo-packager downloads a tool itself when it does not find it under its own name.
    #[cfg(unix)]
    #[test]
    fn appimage_tools_have_the_names_of_cargo_packager_and_fixed_sources() -> Result<()> {
        let mut digests = BTreeSet::new();
        for (arch, packager, linuxdeploy) in [
            ("x86_64", "x86_64", "x86_64"),
            ("aarch64", "aarch64", "aarch64"),
            ("x86", "i686", "i386"),
            ("arm", "armhf", "arm"),
        ] {
            let tools = appimage_tools(arch).context(arch)?;
            assert_eq!(
                tools.each_ref().map(|tool| tool.file.clone()),
                [
                    format!("AppRun-{packager}"),
                    format!("linuxdeploy-{linuxdeploy}.AppImage"),
                    "linuxdeploy-plugin-appimage.AppImage".into(),
                    format!("runtime-{packager}"),
                ]
            );
            for tool in tools {
                assert!(tool.url.starts_with("https://github.com/"), "{}", tool.url);
                assert!(!tool.url.contains("/continuous/"), "{}", tool.url);
                assert_eq!(tool.sha256.len(), 64, "{}", tool.url);
                assert!(
                    tool.sha256
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                    "{}",
                    tool.url
                );
                assert!(digests.insert(tool.sha256), "{} repeats a digest", tool.url);
            }
        }
        assert!(appimage_tools("riscv64").is_none());
        Ok(())
    }

    /// appimagetool refuses an `AppRun` below mode 0755 (#171). Only a file with the pinned
    /// SHA-256 gets that mode (#266, #351).
    #[cfg(unix)]
    #[test]
    fn ensure_appimage_tool_leaves_a_verified_executable_file() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        // The SHA-256 of "good".
        const GOOD: &str = "770e607624d689265ca6c44884d0807d9b054d23c473c106c72be9de08b7376c";
        let tools =
            std::env::temp_dir().join(format!("labely-xtask-appimage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tools);
        let mode = |path: &std::path::Path| -> Result<u32> {
            Ok(std::fs::metadata(path)?.permissions().mode() & 0o777)
        };
        let path = tools.join("AppImage/tool-test");
        let partial = tools.join("AppImage/tool-test.partial");
        let tool = AppImageTool {
            file: "tool-test".into(),
            url: "https://example.org/tool".into(),
            sha256: GOOD,
        };

        // A failed fetch leaves no file behind.
        assert!(ensure_appimage_tool(&tools, &tool, |_, _| bail!("offline")).is_err());
        assert!(!path.exists());

        // A download with another digest is deleted and named in the error.
        let error = ensure_appimage_tool(&tools, &tool, |_, to| Ok(std::fs::write(to, "bad")?))
            .err()
            .context("a bad download was accepted")?
            .to_string();
        assert!(error.contains(GOOD) && error.contains("tool-test"));
        assert!(!path.exists() && !partial.exists());

        // Missing: fetched from its URL, under the name cargo-packager looks for.
        let fetched = ensure_appimage_tool(&tools, &tool, |url, to| {
            assert_eq!(url, "https://example.org/tool");
            Ok(std::fs::write(to, "good")?)
        })?;
        assert_eq!(fetched, path);
        assert_eq!(std::fs::read_to_string(&path)?, "good");
        assert_eq!(mode(&path)?, 0o755);
        assert!(!partial.exists());

        // Already there with cargo-packager's mode: kept, and made executable for all.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o764))?;
        ensure_appimage_tool(&tools, &tool, |_, _| bail!("must not fetch"))?;
        assert_eq!(mode(&path)?, 0o755);

        // Already there with another digest: never accepted as it is, but fetched again.
        std::fs::write(&path, "bad")?;
        assert!(ensure_appimage_tool(&tools, &tool, |_, _| bail!("offline")).is_err());
        ensure_appimage_tool(&tools, &tool, |_, to| Ok(std::fs::write(to, "good")?))?;
        assert_eq!(std::fs::read_to_string(&path)?, "good");
        assert_eq!(mode(&path)?, 0o755);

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
