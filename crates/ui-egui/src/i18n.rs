//! Display-time localization, following the sibling Nodalia apps' TSV convention.
//! English strings remain lookup keys; command IDs, drawing data and automation stay unchanged.
//! Add a catalog, a `LANGUAGES` row and a preference variant to introduce another language.
//! The interface speaks the Nodalia suite's 29 languages (plus Greek, which Forja had before the
//! suite agreed on them) and English, the source language.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preference {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "el")]
    Greek,
    #[serde(rename = "uk")]
    Ukrainian,
    #[serde(rename = "pl")]
    Polish,
    #[serde(rename = "pt-BR")]
    BrazilianPortuguese,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "cs")]
    Czech,
    #[serde(rename = "ru")]
    Russian,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "zh")]
    Chinese,
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "ko")]
    Korean,
    #[serde(rename = "sv")]
    Swedish,
    #[serde(rename = "ar")]
    Arabic,
    #[serde(rename = "hu")]
    Hungarian,
    #[serde(rename = "tr")]
    Turkish,
    #[serde(rename = "ka")]
    Georgian,
    #[serde(rename = "bs")]
    Bosnian,
    #[serde(rename = "vi")]
    Vietnamese,
    #[serde(rename = "bg")]
    Bulgarian,
    #[serde(rename = "da")]
    Danish,
    #[serde(rename = "fi")]
    Finnish,
    #[serde(rename = "he")]
    Hebrew,
    #[serde(rename = "id")]
    Indonesian,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "nb")]
    NorwegianBokmal,
    #[serde(rename = "nl")]
    Dutch,
    #[serde(rename = "ro")]
    Romanian,
    #[serde(rename = "sr")]
    Serbian,
    #[serde(rename = "zh-TW")]
    TraditionalChinese,
}
impl Preference {
    pub const ALL: [Self; 32] = [
        Self::Auto,
        Self::English,
        Self::Greek,
        Self::Ukrainian,
        Self::Polish,
        Self::BrazilianPortuguese,
        Self::German,
        Self::Spanish,
        Self::Czech,
        Self::Russian,
        Self::French,
        Self::Chinese,
        Self::Italian,
        Self::Korean,
        Self::Swedish,
        Self::Arabic,
        Self::Hungarian,
        Self::Turkish,
        Self::Georgian,
        Self::Bosnian,
        Self::Vietnamese,
        Self::Bulgarian,
        Self::Danish,
        Self::Finnish,
        Self::Hebrew,
        Self::Indonesian,
        Self::Japanese,
        Self::NorwegianBokmal,
        Self::Dutch,
        Self::Romanian,
        Self::Serbian,
        Self::TraditionalChinese,
    ];

    /// Every preference in the order the Interface Language dialog lists them: Auto, then English
    /// (the source language), then the rest by the language's own name with accents folded, so
    /// Čeština sits under C and Magyar under M. Names in other scripts follow the Latin ones in
    /// code point order: Greek, Cyrillic, Hebrew, Arabic, then the CJK languages. The order follows the
    /// registry's native name even where the dialog shows an English label instead (Korean
    /// without a Hangul face), so the list does not reorder when a font appears.
    pub fn for_picker() -> Vec<Self> {
        let mut rest: Vec<Self> = Self::ALL.into_iter().filter(|p| !matches!(p, Self::Auto | Self::English)).collect();
        rest.sort_by_cached_key(|p| name_sort_key(p.native_name()));
        [Self::Auto, Self::English].into_iter().chain(rest).collect()
    }

    /// The language's own name from the registry, whatever the dialog currently shows for it.
    fn native_name(self) -> &'static str {
        LANGUAGES.iter().find(|l| l.code.eq_ignore_ascii_case(self.code())).map_or_else(|| self.name(), |l| l.name)
    }

    /// The codes a preference can be given as, for messages ("auto, en or uk").
    pub fn codes() -> String {
        let codes: Vec<&str> = Self::ALL.iter().map(|p| p.code()).collect();
        match codes.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => codes.join(""),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English => "en",
            Self::Greek => "el",
            Self::Ukrainian => "uk",
            Self::Polish => "pl",
            Self::BrazilianPortuguese => "pt-BR",
            Self::German => "de",
            Self::Spanish => "es",
            Self::Czech => "cs",
            Self::Russian => "ru",
            Self::French => "fr",
            Self::Chinese => "zh",
            Self::Italian => "it",
            Self::Korean => "ko",
            Self::Swedish => "sv",
            Self::Arabic => "ar",
            Self::Hungarian => "hu",
            Self::Turkish => "tr",
            Self::Georgian => "ka",
            Self::Bosnian => "bs",
            Self::Vietnamese => "vi",
            Self::Bulgarian => "bg",
            Self::Danish => "da",
            Self::Finnish => "fi",
            Self::Hebrew => "he",
            Self::Indonesian => "id",
            Self::Japanese => "ja",
            Self::NorwegianBokmal => "nb",
            Self::Dutch => "nl",
            Self::Romanian => "ro",
            Self::Serbian => "sr",
            Self::TraditionalChinese => "zh-TW",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => t("Auto (system language)"),
            Self::English => "English",
            Self::Greek => "Ελληνικά",
            Self::Ukrainian => "Українська",
            Self::Polish => "Polski",
            Self::BrazilianPortuguese => "Português (Brasil)",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::Czech => "Čeština",
            Self::Russian => "Русский",
            Self::French => "Français",
            Self::Chinese => "简体中文",
            Self::Italian => "Italiano",
            Self::Korean => {
                if crate::theme::shows_hangul(CURRENT.with(Cell::get)) {
                    "한국어"
                } else {
                    "Korean"
                }
            }
            Self::Swedish => "Svenska",
            Self::Arabic => "العربية",
            Self::Hungarian => "Magyar",
            Self::Turkish => "Türkçe",
            // Georgian letters come from the nodalia-fonts Georgian face; a build without it shows
            // the English name (as Korean does) and keeps the interface in English.
            Self::Georgian => {
                if crate::theme::can_show("ka") {
                    "ქართული"
                } else {
                    "Georgian"
                }
            }
            Self::Bosnian => "Bosanski",
            // Its letters need a font egui doesn't bundle ([`crate::theme::vietnamese_font`]).
            Self::Vietnamese => {
                if crate::theme::shows_vietnamese(CURRENT.with(Cell::get)) {
                    "Tiếng Việt"
                } else {
                    "Vietnamese"
                }
            }
            Self::Bulgarian => "Български",
            Self::Danish => "Dansk",
            Self::Finnish => "Suomi",
            // Hebrew letters come from the nodalia-fonts Hebrew face (loaded in every language), or in
            // the Hebrew interface from an installed font; otherwise the English name shows.
            Self::Hebrew => {
                if crate::theme::shows_hebrew(CURRENT.with(Cell::get)) {
                    "עברית"
                } else {
                    "Hebrew"
                }
            }
            Self::Indonesian => "Bahasa Indonesia",
            // Kana and kanji come from the CJK fonts `install_fonts` loads in every language.
            Self::Japanese => {
                if crate::theme::can_show("ja") {
                    "日本語"
                } else {
                    "Japanese"
                }
            }
            Self::NorwegianBokmal => "Norsk bokmål",
            Self::Dutch => "Nederlands",
            Self::Romanian => "Română",
            Self::Serbian => "Српски",
            Self::TraditionalChinese => "繁體中文",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.code() == code)
    }

    /// An invalid or obsolete saved choice follows the system language.
    pub fn restore(saved: Option<&str>) -> Self {
        saved.and_then(Self::parse).unwrap_or_default()
    }

    pub fn resolve(self, locales: &[String]) -> &'static str {
        match self {
            Self::Auto => locales.iter().find_map(|s| locale_language(s)).unwrap_or("en"),
            chosen => chosen.code(),
        }
    }
}

pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub source: &'static str,
    /// Index of the `@plural` form for an integer count.
    pub plural: fn(u64) -> usize,
    /// Number of `|`-separated forms every `@plural` row must carry.
    pub plural_forms: usize,
    catalog: OnceLock<Catalog<'static>>,
}

pub static LANGUAGES: [Language; 31] = [
    Language { code: "en", name: "English", source: "", plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    Language { code: "pl", name: "Polski", source: include_str!("i18n/pl.tsv"), plural: plural_pl, plural_forms: 3, catalog: OnceLock::new() },
    // Greek: one for exactly 1; other for zero and all other integer counts.
    Language {
        code: "el", name: "Ελληνικά", source: include_str!("i18n/el.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new()
    },
    Language {
        code: "uk", name: "Українська", source: include_str!("i18n/uk.tsv"), plural: plural_uk, plural_forms: 3, catalog: OnceLock::new()
    },
    Language {
        code: "pt-BR",
        name: "Português (Brasil)",
        source: include_str!("i18n/pt_br.tsv"),
        plural: plural_pt,
        plural_forms: 2,
        catalog: OnceLock::new(),
    },
    // German plurals follow the English rule: one (1), other.
    Language { code: "de", name: "Deutsch", source: include_str!("i18n/de.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Spanish integer plurals follow the English rule too.
    Language { code: "es", name: "Español", source: include_str!("i18n/es.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    Language { code: "cs", name: "Čeština", source: include_str!("i18n/cs.tsv"), plural: plural_cs, plural_forms: 3, catalog: OnceLock::new() },
    // Russian integer plurals follow the Ukrainian rule: one (1, 21), few (2–4), many.
    Language {
        code: "ru", name: "Русский", source: include_str!("i18n/ru.tsv"), plural: plural_uk, plural_forms: 3, catalog: OnceLock::new()
    },
    // French integer plurals (CLDR `fr`): one (0, 1), other, the Portuguese rule.
    Language { code: "fr", name: "Français", source: include_str!("i18n/fr.tsv"), plural: plural_pt, plural_forms: 2, catalog: OnceLock::new() },
    // Chinese has no grammatical plural: both `@plural` forms read the same. Its glyphs come from
    // an installed CJK font (`theme::cjk_font`); without one the interface stays English.
    Language { code: "zh", name: "简体中文", source: include_str!("i18n/zh.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Italian integer plurals (CLDR `it`) follow the English rule: one (1), other.
    Language { code: "it", name: "Italiano", source: include_str!("i18n/it.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Korean has one integer plural form and needs a Hangul-capable interface font.
    Language { code: "ko", name: "한국어", source: include_str!("i18n/ko.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new() },
    // Swedish plurals follow the English rule: one (1), other.
    Language { code: "sv", name: "Svenska", source: include_str!("i18n/sv.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // العربية (Arabic) is right-to-left; an installed Arabic font (`theme::arabic_font`)
    // covers its glyphs, and the shell keeps egui's left-to-right run order. Six plural
    // forms: zero, one, two, few, many, other.
    Language {
        code: "ar", name: "العربية", source: include_str!("i18n/ar.tsv"), plural: plural_arabic, plural_forms: 6, catalog: OnceLock::new()
    },
    // Hungarian uses the singular after a numeral, so one form covers every count (the Korean rule).
    Language { code: "hu", name: "Magyar", source: include_str!("i18n/hu.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new() },
    // Turkish keeps a noun singular after a number ("3 commit"), so like Korean it has one form.
    Language { code: "tr", name: "Türkçe", source: include_str!("i18n/tr.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new() },
    // Georgian keeps a noun singular after a numeral ("5 კომიტი"), so one form, the Korean rule.
    // Its letters come from the nodalia-fonts `Geor` face (`theme::can_show`).
    Language {
        code: "ka", name: "ქართული", source: include_str!("i18n/ka.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new()
    },
    // Bosnian (Latin script, Ijekavian): one (1, 21), few (2–4, 22–24, not 12–14), other — the
    // Ukrainian rule for integer counts.
    Language { code: "bs", name: "Bosanski", source: include_str!("i18n/bs.tsv"), plural: plural_uk, plural_forms: 3, catalog: OnceLock::new() },
    // Vietnamese doesn't inflect a noun for number ("3 commit"), so like Korean it has one form.
    Language {
        code: "vi", name: "Tiếng Việt", source: include_str!("i18n/vi.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new()
    },
    // Bulgarian integer plurals (CLDR `bg`): one (1), other.
    Language {
        code: "bg", name: "Български", source: include_str!("i18n/bg.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new()
    },
    // Danish integer plurals (CLDR `da`): one (1), other.
    Language { code: "da", name: "Dansk", source: include_str!("i18n/da.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Finnish integer plurals (CLDR `fi`): one (1), other.
    Language { code: "fi", name: "Suomi", source: include_str!("i18n/fi.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // עברית (Hebrew) is right-to-left, laid out by egui's bidi pass (catalogs are in logical order).
    // Integer plurals (CLDR `he`): one (1), two (2), other. Its letters come from the nodalia-fonts
    // Hebrew face or an installed font (`theme::hebrew_font`).
    Language { code: "he", name: "עברית", source: include_str!("i18n/he.tsv"), plural: plural_he, plural_forms: 3, catalog: OnceLock::new() },
    // Indonesian doesn't inflect a noun for number, so one form.
    Language {
        code: "id",
        name: "Bahasa Indonesia",
        source: include_str!("i18n/id.tsv"),
        plural: plural_ko,
        plural_forms: 1,
        catalog: OnceLock::new(),
    },
    // Japanese has one plural form; its glyphs come from a CJK font (`theme::can_show`).
    Language { code: "ja", name: "日本語", source: include_str!("i18n/ja.tsv"), plural: plural_ko, plural_forms: 1, catalog: OnceLock::new() },
    // Norwegian Bokmål (`nb`; `no` and `nn` locales select it): one (1), other.
    Language { code: "nb", name: "Norsk bokmål", source: include_str!("i18n/nb.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Dutch integer plurals (CLDR `nl`): one (1), other.
    Language { code: "nl", name: "Nederlands", source: include_str!("i18n/nl.tsv"), plural: plural_en, plural_forms: 2, catalog: OnceLock::new() },
    // Romanian integer plurals (CLDR `ro`): one (1), few (0, 2–19, 102–119…), other.
    Language { code: "ro", name: "Română", source: include_str!("i18n/ro.tsv"), plural: plural_ro, plural_forms: 3, catalog: OnceLock::new() },
    // Serbian in Cyrillic: one (1, 21), few (2–4, 22–24, not 12–14), other, the Ukrainian rule for integers.
    Language { code: "sr", name: "Српски", source: include_str!("i18n/sr.tsv"), plural: plural_uk, plural_forms: 3, catalog: OnceLock::new() },
    // Traditional Chinese: no grammatical plural. Glyphs come from a CJK font with Traditional forms
    // (`theme::traditional_font`).
    Language {
        code: "zh-TW",
        name: "繁體中文",
        source: include_str!("i18n/zh_tw.tsv"),
        plural: plural_ko,
        plural_forms: 1,
        catalog: OnceLock::new(),
    },
];

/// BCP 47 and POSIX locale tags, including `uk-UA`, `uk_UA.UTF-8` and `pt_BR.UTF-8`.
/// A catalog is chosen by the tag's primary language, so any `pt-*` tag selects `pt-BR`. Older and
/// wider codes map to the catalog that serves them: `no` and `nn` to Norwegian Bokmål (`nb`), `iw`
/// to Hebrew (`he`), `in` to Indonesian (`id`), and every Serbian tag to the Cyrillic catalog
/// (`sr`). Chinese is Traditional (`zh-TW`) for `zh-TW`, `zh-HK`, `zh-MO` and `zh-Hant…`, and
/// Simplified (`zh`) otherwise.
pub fn locale_language(tag: &str) -> Option<&'static str> {
    let tag = tag.trim();
    let mut parts = tag.split(['-', '_', '.', '@']);
    let primary = parts.next()?;
    if primary.eq_ignore_ascii_case("zh") {
        // The subtag after `zh` (a script or a region), if any; `.UTF-8` and `@x` end the tag.
        let sub = if tag.get(primary.len()..).is_some_and(|rest| rest.starts_with(['-', '_'])) { parts.next().unwrap_or_default() } else { "" };
        let traditional = ["tw", "hk", "mo", "hant"].iter().any(|s| sub.eq_ignore_ascii_case(s));
        return Some(if traditional { "zh-TW" } else { "zh" });
    }
    let primary = match primary.to_ascii_lowercase().as_str() {
        "no" | "nn" => "nb",
        "iw" => "he",
        "in" => "id",
        _ => primary,
    };
    LANGUAGES.iter().find(|l| l.code.split('-').next().is_some_and(|p| p.eq_ignore_ascii_case(primary))).map(|l| l.code)
}

thread_local! {
    // Scoped to a single app's render. Headless calls and parallel tests default to English.
    static CURRENT: Cell<&'static str> = const { Cell::new("en") };
}

pub fn with_language<R>(language: &'static str, draw: impl FnOnce() -> R) -> R {
    struct Restore(&'static str);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(language));
    draw()
}

type Catalog<'a> = HashMap<(&'a str, &'a str), &'a str>;

/// Malformed rows are ignored at runtime and diagnosed by the catalog tests.
fn parse(source: &str) -> (Catalog<'_>, Vec<String>) {
    let mut entries = HashMap::new();
    let mut errors = Vec::new();
    for (i, line) in source.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let columns: Vec<_> = line.split('\t').collect();
        match columns.as_slice() {
            [context, key, value] if !key.is_empty() && !value.is_empty() => {
                if entries.insert((*context, *key), *value).is_some() {
                    errors.push(format!("line {}: duplicate key {key}", i + 1));
                }
            }
            _ => errors.push(format!("line {}: expected context, source, translation", i + 1)),
        }
    }
    (entries, errors)
}

fn catalog(language: &str) -> Option<&'static Catalog<'static>> {
    LANGUAGES.iter().find(|l| l.code == language && !l.source.is_empty()).map(|l| l.catalog.get_or_init(|| parse(l.source).0))
}

pub fn tr<'a>(language: &str, source: &'a str) -> &'a str {
    catalog(language).and_then(|c| c.get(&("", source))).copied().unwrap_or(source)
}

/// A name the drawing owns, shown translated when it is one of the keywords every drawing starts
/// with (`Standard`, `ByLayer`, `ByBlock`, `Model`); any other name is the user's and stays as typed.
pub fn keyword(name: &str) -> &str {
    if matches!(name, "Standard" | "ByLayer" | "ByBlock" | "Model") { t(name) } else { name }
}

pub fn t(source: &str) -> &str {
    CURRENT.with(|l| tr(l.get(), source))
}

/// A line of the command history. Its numbers are values, so the catalogs hold the sentence with
/// `{}` in each one's place (`{} found, {} total`), and they return in the same order. What an
/// answer is about (`P1: flow 0.02`) is kept as it is.
pub fn log_line(line: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let exact = t(line);
    if exact != line {
        return Cow::Borrowed(exact);
    }
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    let (mut source, mut numbers, mut rest, mut inside_word) = (String::with_capacity(line.len()), Vec::new(), line, false);
    while let Some(c) = rest.chars().next() {
        let sign = usize::from(c == '-');
        let whole = rest.get(sign..).map_or(0, digits);
        if whole > 0 && !inside_word {
            let mut end = sign + whole;
            if let Some(decimals) = rest.get(end..).and_then(|r| r.strip_prefix('.')).map(digits).filter(|n| *n > 0) {
                end += 1 + decimals;
            }
            let (number, after) = rest.split_at(end);
            numbers.push(number);
            source.push_str("{}");
            rest = after;
            continue;
        }
        source.push(c);
        inside_word = c.is_alphanumeric();
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    let text = t(&source);
    if text != source && text.matches("{}").count() == numbers.len() {
        let mut out = String::with_capacity(line.len());
        let mut numbers = numbers.into_iter();
        for (i, part) in text.split("{}").enumerate() {
            if i > 0 {
                out.push_str(numbers.next().unwrap_or_default());
            }
            out.push_str(part);
        }
        return Cow::Owned(out);
    }
    match line.split_once(": ") {
        Some((about, said)) => match log_line(said) {
            same if same == said => Cow::Borrowed(line),
            said => Cow::Owned(format!("{about}: {said}")),
        },
        None => Cow::Borrowed(line),
    }
}

/// Menu headings can differ from command or object labels (e.g. Czech Kótování / Kóta).
/// Catalogs without a `menu` entry retain their ordinary translation.
pub fn tr_menu<'a>(language: &str, source: &'a str) -> &'a str {
    catalog(language).and_then(|c| c.get(&("menu", source))).copied().unwrap_or_else(|| tr(language, source))
}

pub fn menu(source: &str) -> &str {
    CURRENT.with(|l| tr_menu(l.get(), source))
}

/// Named placeholders allow translations to reorder values. Inserted values are never looked up
/// or substituted again, so a user's name containing `{n}` is preserved verbatim.
pub fn format(source: &str, values: &[(&str, String)]) -> String {
    let text = t(source);
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('{') {
        result.push_str(before);
        let Some((key, after)) = tail.split_once('}') else {
            result.push('{');
            rest = tail;
            break;
        };
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            result.push_str(value);
        } else {
            result.push('{');
            result.push_str(key);
            result.push('}');
        }
        rest = after;
    }
    result.push_str(rest);
    result
}

/// Polish plurals: one (1), few (2–4, 22–24), many (0, 5–21, 25–31).
pub fn plural_pl(n: u64) -> usize {
    if n == 1 {
        0
    } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
        1
    } else {
        2
    }
}

/// Ukrainian integer plurals: one (1, 21), few (2–4, 22–24), many (0, 5–20, 25…).
pub fn plural_uk(n: u64) -> usize {
    match (n % 10, n % 100) {
        (1, 11) | (2..=4, 12..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
}

/// Portuguese integer plurals (CLDR `pt`): one (0, 1), other (2 and up).
pub fn plural_pt(n: u64) -> usize {
    usize::from(n > 1)
}

/// Korean uses the same count form for every integer.
fn plural_ko(_n: u64) -> usize {
    0
}

/// Arabic integer plurals (CLDR `ar`): zero (0), one (1), two (2), few (3–10, 103–110),
/// many (11–99), the rule the Nodalia apps share.
pub fn plural_arabic(n: u64) -> usize {
    match (n, n % 100) {
        (0, _) => 0,
        (1, _) => 1,
        (2, _) => 2,
        (_, 3..=10) => 3,
        (_, 11..=99) => 4,
        _ => 5,
    }
}

/// Hebrew integer plurals (CLDR `he`): one (1), two (2), other.
pub fn plural_he(n: u64) -> usize {
    match n {
        1 => 0,
        2 => 1,
        _ => 2,
    }
}

/// Romanian integer plurals (CLDR `ro`): one (1), few (0 and 2–19, also 102–119…), other.
pub fn plural_ro(n: u64) -> usize {
    match n {
        1 => 0,
        0 => 1,
        _ if (2..=19).contains(&(n % 100)) => 1,
        _ => 2,
    }
}

fn plural_en(n: u64) -> usize {
    usize::from(n != 1)
}

/// Czech integer plurals: one (1), few (2–4), other (0 and 5 or more).
pub fn plural_cs(n: u64) -> usize {
    match n {
        1 => 0,
        2..=4 => 1,
        _ => 2,
    }
}

pub fn count(n: u64, one: &str, other: &str) -> String {
    let language = CURRENT.get();
    let source = catalog(language).and_then(|c| c.get(&("@plural", one))).copied();
    let plural = LANGUAGES.iter().find(|l| l.code == language).map_or(plural_en as fn(u64) -> usize, |l| l.plural);
    let form = source.and_then(|s| s.split('|').nth(plural(n))).unwrap_or(if n == 1 { one } else { other });
    format(form, &[("n", n.to_string())])
}

#[macro_export]
macro_rules! tl {
    ($source:literal) => {
        $crate::i18n::t($source)
    };
}

#[macro_export]
macro_rules! tf {
    ($source:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::format($source, &[$((stringify!($name), ($value).to_string())),*])
    };
}

#[cfg(test)]
mod tests;

/// `name` lowercased with the Latin accents that occur in language names folded away, so a
/// byte-wise sort reads alphabetically. Other scripts are left as they are.
fn name_sort_key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ě' | 'ę' | 'ế' | 'ệ' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ő' => 'o',
            'ś' | 'š' => 's',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod picker_order_tests {
    use super::*;

    #[test]
    fn history_lines_keep_their_numbers_and_names() {
        let was = CURRENT.with(Cell::get);
        CURRENT.with(|l| l.set("es"));
        assert_eq!(log_line("Elevation -100.300, slope 2.24 %."), "Cota -100.300, pendiente 2.24 %.");
        assert_eq!(log_line("Station 0+030.00, offset 5.000."), "P.K. 0+030.00, desplazamiento 5.000.");
        assert_eq!(log_line("P1: flow 0.0194, 35 % of its capacity, velocity 1.20"), "P1: caudal 0.0194, 35 % de su capacidad, velocidad 1.20");
        assert_eq!(log_line("Too many points."), "Demasiados puntos.");
        for same in ["", "Command: LINE", "A name nobody wrote: 3 {} ñ5", "12", ": "] {
            assert_eq!(log_line(same), same);
        }
        CURRENT.with(|l| l.set("en"));
        assert_eq!(log_line("Elevation 1, slope 2 %."), "Elevation 1, slope 2 %.");
        CURRENT.with(|l| l.set(was));
    }

    #[test]
    fn picker_lists_auto_and_english_first_then_names_alphabetically() {
        let order = Preference::for_picker();
        assert_eq!(&order[..2], &[Preference::Auto, Preference::English]);
        assert_eq!(order.len(), Preference::ALL.len());
        let keys: Vec<String> = order[2..].iter().map(|p| name_sort_key(p.native_name())).collect();
        assert!(keys.windows(2).all(|w| w[0] <= w[1]), "{keys:?}");
        let pos = |p: Preference| order.iter().position(|q| *q == p).unwrap_or(usize::MAX);
        assert!(pos(Preference::Czech) < pos(Preference::German), "Čeština sorts under C");
        assert!(pos(Preference::Italian) < pos(Preference::Hungarian), "Magyar sorts under M");
        assert!(pos(Preference::Turkish) < pos(Preference::Greek), "Latin names come before Greek");
        assert!(pos(Preference::Bosnian) < pos(Preference::Czech), "Bosanski sorts under B");
        assert!(pos(Preference::Swedish) < pos(Preference::Vietnamese), "Tiếng Việt sorts under T");
        assert!(pos(Preference::Vietnamese) < pos(Preference::Turkish), "Tiếng comes before Türkçe");
        assert_eq!(name_sort_key("Türkçe"), "turkce");
    }
}
