//! The language that the panel is set to, in its panel.toml. redrawn speaks the same one in the notification area.
use std::path::Path;
use toml::de::{DeTable, DeValue};
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locale {
    pub code: &'static str,
    pub name: &'static str,
    pub matches: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayWords {
    pub settings: &'static str,
    pub pause: &'static str,
    pub resume: &'static str,
    pub quit: &'static str,
    pub running: &'static str,
    pub paused: &'static str,
    pub blocked: &'static str,
    steps_aside: &'static str,
    steps_aside_unknown: &'static str,
    pub steps_aside_more: &'static str,
}

impl TrayWords {
    pub fn tooltip(&self, on: bool, blocked: bool) -> &'static str {
        match (on, blocked) {
            (false, _) => self.paused,
            (true, true) => self.blocked,
            (true, false) => self.running,
        }
    }

    /// Says that redrawn steps aside for a window of this program, whose name is empty if nobody knows it. There is more to
    /// say in `steps_aside_more`.
    pub fn steps_aside_for(&self, program: &str) -> String {
        match program {
            "" => self.steps_aside_unknown.into(),
            _ => self.steps_aside.replace("{program}", program),
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocaleId(usize);

impl LocaleId {
    pub const EN: LocaleId = LocaleId(0);

    pub fn index(self) -> usize {
        self.0
    }

    pub fn all() -> impl ExactSizeIterator<Item = LocaleId> {
        (0..LOCALES.len()).map(LocaleId)
    }

    pub fn from_code(code: &str) -> Option<LocaleId> {
        LOCALES
            .iter()
            .position(|locale| locale.code.eq_ignore_ascii_case(code))
            .map(LocaleId)
    }

    pub fn info(self) -> &'static Locale {
        &LOCALES[self.0]
    }

    pub fn code(self) -> &'static str {
        self.info().code
    }

    pub fn name(self) -> &'static str {
        self.info().name
    }

    pub fn tray(self) -> &'static TrayWords {
        &TRAY_WORDS[self.0]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    Locale(LocaleId),
}

impl Language {
    /// As the file has it. There is nothing in it for the system's language.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::Locale(id) => Some(id.code()),
        }
    }

    /// That of the file. The system's if there is no file, or one that cannot be read or names no other.
    pub fn of_file(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        Self::of_text(&text)
    }

    /// Reads top-level `language = "..."` and maps it to a known locale, or `Language::System`.
    pub fn of_text(text: &str) -> Self {
        let table = DeTable::parse(text).ok();
        let code =
            table
                .as_ref()
                .and_then(|table| match table.get_ref().get("language")?.get_ref() {
                    DeValue::String(code) => Some(code.as_ref()),
                    _ => None,
                });
        code.and_then(LocaleId::from_code)
            .map(Language::Locale)
            .unwrap_or(Language::System)
    }

    /// Resolves to a concrete locale using a list of preferred BCP 47 language tags.
    pub fn resolve<S: AsRef<str>>(self, preferred: &[S]) -> LocaleId {
        match self {
            Language::Locale(id) => id,
            Language::System => LocaleId(resolve_in(LOCALES, preferred)),
        }
    }

    /// Resolves to a concrete locale using Windows' preferred UI languages when set to `System`.
    pub fn resolve_system(self) -> LocaleId {
        match self {
            Language::Locale(id) => id,
            Language::System => self.resolve(&windows_languages()),
        }
    }
}

/// Returns the user's preferred UI languages reported by Windows, in preference order.
pub fn windows_languages() -> Vec<String> {
    let (mut count, mut length) = (0u32, 0u32);
    let ok =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if ok.is_err() || length == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; length as usize];
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut length,
        )
    };
    if ok.is_err() {
        return Vec::new();
    }
    parse_multi_sz(&buf[..(length as usize).min(buf.len())])
}

fn parse_multi_sz(buf: &[u16]) -> Vec<String> {
    buf.split(|&c| c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn resolve_in<S: AsRef<str>>(locales: &[Locale], preferred: &[S]) -> usize {
    for raw in preferred {
        let tag = normalize_tag(raw.as_ref());
        if tag.is_empty() {
            continue;
        }
        let mut best: Option<(usize, usize)> = None;
        for (index, locale) in locales.iter().enumerate() {
            for pattern in std::iter::once(locale.code).chain(locale.matches.iter().copied()) {
                if let Some(len) = bcp47_match_len(&tag, pattern)
                    && best.is_none_or(|(_, best_len)| len > best_len)
                {
                    best = Some((index, len));
                }
            }
        }
        if let Some((index, _)) = best {
            return index;
        }
    }
    LocaleId::EN.0
}

fn normalize_tag(raw: &str) -> String {
    raw.trim().replace('_', "-").to_ascii_lowercase()
}

fn bcp47_match_len(normalized_tag: &str, pattern: &str) -> Option<usize> {
    let pat = normalize_tag(pattern);
    if pat.is_empty() {
        return None;
    }
    let matches = normalized_tag == pat
        || (normalized_tag.len() > pat.len()
            && normalized_tag.starts_with(&pat)
            && normalized_tag.as_bytes()[pat.len()] == b'-');
    matches.then_some(pat.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zh_tw() -> LocaleId {
        LocaleId::from_code("zh-TW").expect("zh-TW locale must exist")
    }

    #[test]
    fn locales_and_tray_words_sanity() {
        assert!(!LOCALES.is_empty());
        assert_eq!(LOCALES.len(), TRAY_WORDS.len());
        assert_eq!(LOCALES[0].code, "en");
        assert_eq!(LocaleId::EN.index(), 0);
        assert_eq!(LocaleId::EN.code(), "en");
        assert_eq!(LocaleId::all().len(), LOCALES.len());
        for (i, id) in LocaleId::all().enumerate() {
            assert_eq!(id.index(), i);
            let info = id.info();
            assert!(!info.code.is_empty());
            assert!(!info.name.is_empty());
            assert!(!info.matches.is_empty());
            assert_eq!(LocaleId::from_code(info.code), Some(id));
            assert_eq!(
                LocaleId::from_code(&info.code.to_ascii_uppercase()),
                Some(id)
            );
            assert_eq!(
                LocaleId::from_code(&info.code.to_ascii_lowercase()),
                Some(id)
            );

            let tray = id.tray();
            assert!(!tray.settings.is_empty());
            assert!(!tray.pause.is_empty());
            assert!(!tray.resume.is_empty());
            assert!(!tray.quit.is_empty());
            assert!(!tray.running.is_empty());
            assert!(!tray.paused.is_empty());
            assert!(!tray.blocked.is_empty());
            assert_eq!(tray.tooltip(true, false), tray.running);
            assert_eq!(tray.tooltip(true, true), tray.blocked);
            // A pause comes first.
            assert_eq!(tray.tooltip(false, false), tray.paused);
            assert_eq!(tray.tooltip(false, true), tray.paused);
            assert!(tray.steps_aside_for("a.exe").contains("a.exe"));
            assert_eq!(tray.steps_aside_for(""), tray.steps_aside_unknown);
            assert!(!tray.steps_aside_unknown.is_empty() && !tray.steps_aside_more.is_empty());
        }
        assert_eq!(LocaleId::from_code("unknown"), None);
    }

    #[test]
    fn only_what_the_panel_writes_is_taken() {
        let zh = zh_tw();
        for (text, language) in [
            ("", Language::System),
            ("language = \"en\"", Language::Locale(LocaleId::EN)),
            ("language = \"EN\"", Language::Locale(LocaleId::EN)),
            (
                "# mine\nlanguage = 'zh-TW'\nsomething = 1\n",
                Language::Locale(zh),
            ),
            ("language = \"zh-tw\"", Language::Locale(zh)),
            ("language = \"qaa-ZZ\"", Language::System),
            ("language = 1", Language::System),
            ("language = ", Language::System),
            ("[other]\nlanguage = \"en\"", Language::System),
        ] {
            assert_eq!(Language::of_text(text), language, "{text}");
        }
        assert_eq!(Language::System.code(), None);
        assert_eq!(Language::Locale(LocaleId::EN).code(), Some("en"));
        assert_eq!(Language::Locale(zh).code(), Some("zh-TW"));
        assert_eq!(
            Language::of_file(Path::new("no/such/file")),
            Language::System
        );
    }

    /// Made up, so that a new file in `locales` changes nothing here.
    const EN_AND_ZH_TW: [Locale; 2] = [
        Locale {
            code: "en",
            name: "English",
            matches: &["en"],
        },
        Locale {
            code: "zh-TW",
            name: "繁體中文",
            matches: &["zh-TW", "zh-HK", "zh-MO", "zh-Hant"],
        },
    ];

    #[test]
    fn resolve_takes_the_choice_before_the_system() {
        let zh = zh_tw();
        let none: [&str; 0] = [];
        assert_eq!(Language::System.resolve(&["zh-TW"]), zh);
        assert_eq!(Language::System.resolve(&["en"]), LocaleId::EN);
        assert_eq!(Language::System.resolve(&none), LocaleId::EN);
        for id in [LocaleId::EN, zh] {
            let chosen = Language::Locale(id);
            assert_eq!(chosen.resolve(&["en"]), id);
            assert_eq!(chosen.resolve(&["zh-TW"]), id);
            assert_eq!(chosen.resolve(&["qaa-ZZ"]), id);
            assert_eq!(chosen.resolve(&none), id);
        }
    }

    #[test]
    fn resolve_matches_preferred_bcp47_tags() {
        let resolve = |preferred: &[&str]| EN_AND_ZH_TW[resolve_in(&EN_AND_ZH_TW, preferred)].code;
        // Direct and script/region variants of Traditional Chinese.
        for tag in [
            "zh-TW",
            "zh_TW",
            "zh-HK",
            "zh-MO",
            "zh-Hant",
            "zh-Hant-TW",
            "zh-Hant-HK",
        ] {
            assert_eq!(resolve(&[tag]), "zh-TW", "{tag}");
        }

        // English, and what there is no locale for. Simplified Chinese is never shown as Traditional.
        for tag in [
            "en-US",
            "en-GB",
            "en_GB",
            "qaa",
            "qaa-ZZ",
            "",
            "zh-CN",
            "zh-Hans-SG",
            "ja-JP",
        ] {
            assert_eq!(resolve(&[tag]), "en", "{tag}");
        }
        assert_eq!(resolve(&[]), "en");

        // Falls through unmatched tags to the next preferred language.
        assert_eq!(resolve(&["qaa-ZZ", "zh-TW"]), "zh-TW");
        assert_eq!(resolve(&["qaa-Latn", "zh-Hant-HK", "en-US"]), "zh-TW");
        assert_eq!(resolve(&["zh-CN", "zh-Hant-HK", "en-US"]), "zh-TW");
        assert_eq!(resolve(&["", "  ", "zh-HK"]), "zh-TW");
        // First matching preferred tag wins over later ones.
        assert_eq!(resolve(&["en-GB", "zh-TW"]), "en");
        assert_eq!(resolve(&["zh-TW", "en-US"]), "zh-TW");
    }

    #[test]
    fn resolve_respects_bcp47_boundaries_and_longest_match() {
        // "en" must not match "eng" or "enigma", so falls back to EN only after checking later tags.
        assert_eq!(resolve_in(&EN_AND_ZH_TW, &["eng", "zh-TW"]), 1);
        assert_eq!(resolve_in(&EN_AND_ZH_TW, &["enigma", "zh-Hant"]), 1);

        // Longest matching pattern wins when multiple locales match the same tag.
        let synthetic = [
            Locale {
                code: "en",
                name: "English",
                matches: &["en"],
            },
            Locale {
                code: "zh",
                name: "Chinese",
                matches: &["zh"],
            },
            Locale {
                code: "zh-TW",
                name: "Traditional Chinese",
                matches: &["zh-TW", "zh-Hant"],
            },
        ];
        assert_eq!(resolve_in(&synthetic, &["zh-TW"]), 2);
        assert_eq!(resolve_in(&synthetic, &["zh-Hant-HK"]), 2);
        assert_eq!(resolve_in(&synthetic, &["zh-CN"]), 1);
        assert_eq!(resolve_in(&synthetic, &["eng"]), 0);
    }

    #[test]
    fn parse_multi_sz_extracts_all_strings_until_double_null() {
        let to_u16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(parse_multi_sz(&[]), Vec::<String>::new());
        assert_eq!(parse_multi_sz(&[0]), Vec::<String>::new());
        assert_eq!(parse_multi_sz(&[0, 0]), Vec::<String>::new());
        assert_eq!(
            parse_multi_sz(&to_u16("zh-TW\0en-US\0\0")),
            vec!["zh-TW", "en-US"]
        );
        assert_eq!(
            parse_multi_sz(&to_u16("ja-JP\0zh-Hant-HK\0en-GB\0\0ignored\0\0")),
            vec!["ja-JP", "zh-Hant-HK", "en-GB"]
        );
        assert_eq!(parse_multi_sz(&to_u16("en-US")), vec!["en-US"]);
    }
}
