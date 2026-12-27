//! The language that the panel is set to, in its panel.toml. redrawn speaks the same one in the notification area.
use std::path::Path;
use toml::de::{DeTable, DeValue};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    English,
    TraditionalChinese,
}

impl Language {
    /// As the file has it. There is nothing in it for the system's language.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::English => Some("en"),
            Language::TraditionalChinese => Some("zh-TW"),
        }
    }

    /// That of the file. The system's if there is no file, or one that cannot be read or names no other.
    pub fn of_file(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        Self::of_text(&text)
    }

    fn of_text(text: &str) -> Self {
        let table = DeTable::parse(text).ok();
        let code =
            table
                .as_ref()
                .and_then(|table| match table.get_ref().get("language")?.get_ref() {
                    DeValue::String(code) => Some(code.as_ref()),
                    _ => None,
                });
        [Language::English, Language::TraditionalChinese]
            .into_iter()
            .find(|language| language.code() == code)
            .unwrap_or_default()
    }

    /// Whether it comes to Traditional Chinese where Windows speaks `windows`, such as "zh-TW". Otherwise it is English.
    pub fn is_chinese(self, windows: &str) -> bool {
        let traditional = ["zh-tw", "zh-hk", "zh-mo", "zh-hant"];
        let windows = windows.to_ascii_lowercase();
        match self {
            Language::System => traditional.iter().any(|one| windows.starts_with(one)),
            chosen => chosen == Language::TraditionalChinese,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_panel_writes_is_taken() {
        for (text, language) in [
            ("", Language::System),
            ("language = \"en\"", Language::English),
            (
                "# mine\nlanguage = 'zh-TW'\nsomething = 1\n",
                Language::TraditionalChinese,
            ),
            ("language = \"fr\"", Language::System),
            ("language = 1", Language::System),
            ("language = ", Language::System),
            ("[other]\nlanguage = \"en\"", Language::System),
        ] {
            assert_eq!(Language::of_text(text), language, "{text}");
        }
        assert_eq!(
            Language::of_file(Path::new("no/such/file")),
            Language::System
        );
    }

    #[test]
    fn a_chosen_language_counts_before_that_of_windows() {
        for name in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant", "zh-Hant-TW"] {
            assert!(Language::System.is_chinese(name), "{name}");
            assert!(!Language::English.is_chinese(name));
        }
        for name in ["en-US", "zh-CN", "zh-Hans-SG", "ja-JP", ""] {
            assert!(!Language::System.is_chinese(name), "{name}");
            assert!(Language::TraditionalChinese.is_chinese(name));
        }
    }
}
