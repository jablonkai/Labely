//! Labely localisation (ADR-0009, ADR-0012): Fluent bundles for the studio and the CLI.
//!
//! Messages live in `locales/<lang>/*.ftl` and are embedded at build time. Lookups fall back
//! to English, then to the key itself, so a missing string never panics. Command error
//! messages stay English for agents; frontends show [`I18n::error_title`] next to them.

use std::collections::BTreeSet;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    En,
    De,
    Es,
    Fr,
    Hu,
    It,
    Nl,
    Pl,
    PtBr,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 10] = [
        Lang::En,
        Lang::De,
        Lang::Es,
        Lang::Fr,
        Lang::Hu,
        Lang::It,
        Lang::Nl,
        Lang::Pl,
        Lang::PtBr,
        Lang::Ru,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
            Lang::Es => "es",
            Lang::Fr => "fr",
            Lang::Hu => "hu",
            Lang::It => "it",
            Lang::Nl => "nl",
            Lang::Pl => "pl",
            Lang::PtBr => "pt-BR",
            Lang::Ru => "ru",
        }
    }

    /// Native name, for a language picker.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
            Lang::Es => "Español",
            Lang::Fr => "Français",
            Lang::Hu => "Magyar",
            Lang::It => "Italiano",
            Lang::Nl => "Nederlands",
            Lang::Pl => "Polski",
            Lang::PtBr => "Português (Brasil)",
            Lang::Ru => "Русский",
        }
    }

    /// Parse `hu`, `hu_HU.UTF-8`, `en-GB`, `pt_BR`, …; unknown languages give `None`. Any
    /// Portuguese maps to `pt-BR`, the only Portuguese locale.
    pub fn parse(s: &str) -> Option<Lang> {
        let lang = s
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match lang.as_str() {
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            "es" => Some(Lang::Es),
            "fr" => Some(Lang::Fr),
            "hu" => Some(Lang::Hu),
            "it" => Some(Lang::It),
            "nl" => Some(Lang::Nl),
            "pl" => Some(Lang::Pl),
            "pt" => Some(Lang::PtBr),
            "ru" => Some(Lang::Ru),
            _ => None,
        }
    }

    /// The language to follow when the user picked none: `LABELY_LANG`, then the effective
    /// POSIX locale (the first non-empty of `LC_ALL`, `LC_MESSAGES` and `LANG`), then the
    /// languages the operating system prefers (a desktop launch on macOS or Windows sets none
    /// of the variables); default English. A `C` or `POSIX` locale is English, as scripts
    /// set it to get untranslated output.
    pub fn detect() -> Lang {
        let var = |name: &str| std::env::var(name).ok();
        Lang::choose(
            var("LABELY_LANG").as_deref(),
            [var("LC_ALL"), var("LC_MESSAGES"), var("LANG")]
                .iter()
                .map(Option::as_deref),
            sys_locale::get_locales(),
        )
    }

    /// [`Lang::detect`] on given values: `labely` is `LABELY_LANG`, `posix` the POSIX
    /// variables in order of precedence, and `os` the operating system's preferred languages.
    /// The OS list counts only when no POSIX variable is set, or when the effective one names
    /// a language Labely does not ship.
    fn choose<'a>(
        labely: Option<&str>,
        posix: impl IntoIterator<Item = Option<&'a str>>,
        os: impl IntoIterator<Item = String>,
    ) -> Lang {
        if let Some(lang) = labely.and_then(Lang::parse) {
            return lang;
        }
        let effective = posix.into_iter().flatten().find(|v| !v.is_empty());
        if let Some(value) = effective {
            if is_c_locale(value) {
                return Lang::En;
            }
            if let Some(lang) = Lang::parse(value) {
                return lang;
            }
        }
        os.into_iter()
            .find_map(|l| Lang::parse(&l))
            .unwrap_or_default()
    }

    /// Every shipped language code, joined by `|`, for a command-line help text.
    pub fn codes() -> String {
        Lang::ALL.map(Lang::code).join("|")
    }

    fn sources(self) -> &'static [&'static str] {
        match self {
            Lang::En => &[
                include_str!("../locales/en/studio.ftl"),
                include_str!("../locales/en/common.ftl"),
            ],
            Lang::De => &[
                include_str!("../locales/de/studio.ftl"),
                include_str!("../locales/de/common.ftl"),
            ],
            Lang::Es => &[
                include_str!("../locales/es/studio.ftl"),
                include_str!("../locales/es/common.ftl"),
            ],
            Lang::Fr => &[
                include_str!("../locales/fr/studio.ftl"),
                include_str!("../locales/fr/common.ftl"),
            ],
            Lang::Hu => &[
                include_str!("../locales/hu/studio.ftl"),
                include_str!("../locales/hu/common.ftl"),
            ],
            Lang::It => &[
                include_str!("../locales/it/studio.ftl"),
                include_str!("../locales/it/common.ftl"),
            ],
            Lang::Nl => &[
                include_str!("../locales/nl/studio.ftl"),
                include_str!("../locales/nl/common.ftl"),
            ],
            Lang::Pl => &[
                include_str!("../locales/pl/studio.ftl"),
                include_str!("../locales/pl/common.ftl"),
            ],
            Lang::PtBr => &[
                include_str!("../locales/pt-BR/studio.ftl"),
                include_str!("../locales/pt-BR/common.ftl"),
            ],
            Lang::Ru => &[
                include_str!("../locales/ru/studio.ftl"),
                include_str!("../locales/ru/common.ftl"),
            ],
        }
    }
}

type Bundle = FluentBundle<FluentResource>;

fn bundle(lang: Lang) -> Bundle {
    // A broken or repeated entry must not stop the app; the tests fail on these errors.
    build(lang, lang.sources()).0
}

/// The bundle of `sources`, with the syntax errors and duplicate ids found. Valid entries and
/// the first definition of an id are kept.
fn build(lang: Lang, sources: &[&str]) -> (Bundle, Vec<String>) {
    let id: LanguageIdentifier = lang.code().parse().unwrap_or_default();
    let mut b = Bundle::new_concurrent(vec![id]);
    b.set_use_isolating(false);
    let mut errors = Vec::new();
    for src in sources {
        let res = FluentResource::try_new((*src).to_owned()).unwrap_or_else(|(r, errs)| {
            errors.extend(errs.iter().map(ToString::to_string));
            r
        });
        if let Err(errs) = b.add_resource(res) {
            errors.extend(errs.iter().map(ToString::to_string));
        }
    }
    (b, errors)
}

/// Message lookup for one language with English fallback.
pub struct I18n {
    lang: Lang,
    main: Bundle,
    fallback: Option<Bundle>,
}

impl std::fmt::Debug for I18n {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("I18n").field("lang", &self.lang).finish()
    }
}

impl Default for I18n {
    fn default() -> Self {
        Self::new(Lang::En)
    }
}

impl I18n {
    pub fn new(lang: Lang) -> Self {
        Self {
            lang,
            main: bundle(lang),
            fallback: (lang != Lang::En).then(|| bundle(Lang::En)),
        }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// The message `key`, or the key itself when missing.
    pub fn t(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// The message `key` with `{ $name }` arguments.
    pub fn t_args(&self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            let v: FluentValue<'_> = match v {
                Arg::Str(s) => (*s).into(),
                Arg::Num(n) => (*n).into(),
            };
            fa.set(*k, v);
        }
        self.format(key, Some(&fa))
    }

    /// Localised title for a command error code (`bad_params`, `not_found`, …).
    pub fn error_title(&self, code: &str) -> String {
        let key = format!("error-{}", code.replace('_', "-"));
        if self.has(&key) {
            self.t(&key)
        } else {
            self.t("error-internal")
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.main.has_message(key) || self.fallback.as_ref().is_some_and(|b| b.has_message(key))
    }

    fn format(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        for b in std::iter::once(&self.main).chain(self.fallback.as_ref()) {
            if let Some(pattern) = b.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                return b.format_pattern(pattern, args, &mut errors).into_owned();
            }
        }
        key.to_owned()
    }
}

/// Whether a POSIX locale value is the untranslated `C` or `POSIX` locale, with or without a
/// codeset or modifier (`C.UTF-8`).
fn is_c_locale(value: &str) -> bool {
    let name = value.split(['.', '@']).next().unwrap_or("");
    name == "C" || name == "POSIX"
}

/// A Fluent argument value.
#[derive(Debug, Clone, Copy)]
pub enum Arg<'a> {
    Str(&'a str),
    Num(f64),
}

/// Message ids defined for `lang` (for the EN/HU parity check).
pub fn keys(lang: Lang) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for src in lang.sources() {
        for line in src.lines() {
            let Some((id, _)) = line.split_once('=') else {
                continue;
            };
            let id = id.trim_end();
            let starts_ok = id.chars().next().is_some_and(|c| c.is_ascii_lowercase());
            if starts_ok
                && !line.starts_with(char::is_whitespace)
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                out.insert(id.to_owned());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_has_the_english_keys() {
        let en = keys(Lang::En);
        assert!(en.len() > 20);
        for lang in Lang::ALL {
            let other = keys(lang);
            let missing: Vec<_> = en.difference(&other).collect();
            let extra: Vec<_> = other.difference(&en).collect();
            assert!(
                missing.is_empty(),
                "missing in {}: {missing:?}",
                lang.code()
            );
            assert!(extra.is_empty(), "only in {}: {extra:?}", lang.code());
        }
    }

    #[test]
    fn files_parse_cleanly() {
        for lang in Lang::ALL {
            let (_, errors) = build(lang, lang.sources());
            assert!(errors.is_empty(), "{}: {errors:?}", lang.code());
            let b = I18n::new(lang);
            for k in keys(lang) {
                assert_ne!(b.t(&k), k, "{}: `{k}` has no value", lang.code());
            }
        }
    }

    #[test]
    fn build_reports_duplicate_ids_and_syntax_errors() {
        let errors = |sources: &[&str]| build(Lang::En, sources).1;
        assert!(errors(&["a = 1\n", "b = 2\n"]).is_empty());
        // Within one file, and across the files of a locale.
        assert_eq!(errors(&["a = 1\na = 2\n"]).len(), 1);
        assert_eq!(errors(&["a = 1\n", "a = 2\n"]).len(), 1);
        assert_eq!(errors(&["a = { $x\n"]).len(), 1);
    }

    #[test]
    fn lookup_and_fallback() {
        let hu = I18n::new(Lang::Hu);
        assert_eq!(hu.t("menu-file"), "Fájl");
        assert_eq!(hu.t("no-such-key"), "no-such-key");
        assert_eq!(
            hu.t_args("status-elements", &[("count", Arg::Num(3.0))]),
            "3 elem"
        );
        let en = I18n::new(Lang::En);
        assert_eq!(
            en.t_args("status-elements", &[("count", Arg::Num(1.0))]),
            "1 element"
        );
        assert_eq!(en.error_title("not_found"), "Not found");
        assert_eq!(Lang::parse("hu_HU.UTF-8"), Some(Lang::Hu));
        assert_eq!(Lang::parse("de_DE"), Some(Lang::De));
        assert_eq!(Lang::parse("pt_BR.UTF-8"), Some(Lang::PtBr));
        assert_eq!(Lang::parse("ja_JP"), None);
    }

    /// The OS preferred languages alone: no variable is set.
    fn first(locales: &[&str]) -> Lang {
        choose(None, [None, None, None], locales)
    }

    fn choose(labely: Option<&str>, posix: [Option<&str>; 3], os: &[&str]) -> Lang {
        Lang::choose(labely, posix, os.iter().map(|l| (*l).to_owned()))
    }

    #[test]
    fn os_locales_map_to_shipped_languages() {
        // BCP 47 tags as macOS and Windows report them, and POSIX names.
        assert_eq!(first(&["hu-HU"]), Lang::Hu);
        assert_eq!(first(&["de-AT"]), Lang::De);
        assert_eq!(first(&["es-419"]), Lang::Es);
        assert_eq!(first(&["fr-CA"]), Lang::Fr);
        assert_eq!(first(&["it-IT"]), Lang::It);
        assert_eq!(first(&["nl-BE"]), Lang::Nl);
        assert_eq!(first(&["pl-PL"]), Lang::Pl);
        assert_eq!(first(&["ru-RU"]), Lang::Ru);
        assert_eq!(first(&["en-GB"]), Lang::En);
        assert_eq!(first(&["EN_us.UTF-8"]), Lang::En);
        // Any Portuguese is pt-BR, the only Portuguese shipped.
        assert_eq!(first(&["pt-PT"]), Lang::PtBr);
        assert_eq!(first(&["pt"]), Lang::PtBr);
        assert_eq!(first(&["pt-BR"]), Lang::PtBr);
        // Script subtags and POSIX modifiers do not matter.
        assert_eq!(first(&["ru-Cyrl-RU"]), Lang::Ru);
        assert_eq!(first(&["de_DE@euro"]), Lang::De);
        // A longer language code that starts like a shipped one is not that language.
        assert_eq!(first(&["fil-PH"]), Lang::En);
        assert_eq!(first(&["hup"]), Lang::En);
        // Unknown languages are skipped, so the next preference is used.
        assert_eq!(first(&["ja-JP", "hu-HU", "en-US"]), Lang::Hu);
        assert_eq!(first(&["en-US", "hu-HU"]), Lang::En);
        // Nothing shipped, or nothing at all: English.
        assert_eq!(first(&["ja-JP", "zh-Hans-CN"]), Lang::En);
        assert_eq!(first(&[]), Lang::En);
    }

    #[test]
    fn variables_win_over_the_os_languages() {
        let os = &["hu-HU", "en-US"];
        // No variable, or only empty ones: the OS languages.
        assert_eq!(choose(None, [None, None, None], os), Lang::Hu);
        assert_eq!(choose(Some(""), [Some(""), None, Some("")], os), Lang::Hu);
        // A shipped language in the effective POSIX variable wins.
        assert_eq!(
            choose(None, [None, None, Some("pl_PL.UTF-8")], os),
            Lang::Pl
        );
        assert_eq!(
            choose(None, [Some("de_DE"), Some("fr_FR"), Some("it_IT")], os),
            Lang::De
        );
        assert_eq!(
            choose(None, [Some(""), Some("fr_FR"), Some("it_IT")], os),
            Lang::Fr
        );
        // `LABELY_LANG` beats the POSIX variables, even a `C` locale.
        assert_eq!(
            choose(Some("nl"), [Some("C"), None, Some("de_DE")], os),
            Lang::Nl
        );
        // An unknown `LABELY_LANG` is ignored.
        assert_eq!(
            choose(Some("xx"), [None, None, Some("de_DE")], os),
            Lang::De
        );
    }

    #[test]
    fn c_and_posix_locales_stay_english() {
        let os = &["hu-HU"];
        for c in ["C", "POSIX", "C.UTF-8", "C.utf8", "POSIX.UTF-8"] {
            assert_eq!(
                choose(None, [None, None, Some(c)], os),
                Lang::En,
                "LANG={c}"
            );
            assert_eq!(
                choose(None, [Some(c), None, Some("hu_HU.UTF-8")], os),
                Lang::En,
                "LC_ALL={c}"
            );
        }
        // Only the effective variable counts: `LANG=C` behind a set `LC_ALL` does not.
        assert_eq!(choose(None, [Some("fr_FR"), None, Some("C")], os), Lang::Fr);
        // Not the C locale: Catalan is a language Labely does not ship.
        assert_eq!(
            choose(None, [None, None, Some("ca_ES.UTF-8")], os),
            Lang::Hu
        );
    }

    #[test]
    fn an_unshipped_posix_language_falls_back_to_the_os_languages() {
        assert_eq!(
            choose(None, [None, None, Some("ja_JP.UTF-8")], &["ja-JP", "hu-HU"]),
            Lang::Hu
        );
        // The effective variable hides the ones behind it, as in POSIX.
        assert_eq!(
            choose(None, [Some("ja_JP"), None, Some("de_DE")], &["ja-JP"]),
            Lang::En
        );
    }

    #[test]
    fn codes_lists_every_language() {
        assert_eq!(Lang::codes(), "en|de|es|fr|hu|it|nl|pl|pt-BR|ru");
        for code in Lang::codes().split('|') {
            assert_eq!(Lang::parse(code).map(Lang::code), Some(code));
        }
    }
}
