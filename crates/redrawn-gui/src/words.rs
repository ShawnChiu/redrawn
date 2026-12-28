//! Every word that the panel says, loaded from `locales/*.toml` at build time.
use gpui::{App, Global, SharedString};
use redrawn_config::language::{Language, LocaleId};

include!(concat!(env!("OUT_DIR"), "/words.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveLocale(pub LocaleId);

impl Global for ActiveLocale {}

impl W {
    fn in_locale(self, locale: LocaleId) -> &'static str {
        TABLE[locale.index()][self as usize]
    }
}

pub fn locale(cx: &App) -> LocaleId {
    cx.global::<ActiveLocale>().0
}

pub fn set_locale(id: LocaleId, cx: &mut App) {
    cx.set_global(ActiveLocale(id));
    cx.refresh_windows();
}

/// Everything is said in it at once.
pub fn speak(language: Language, cx: &mut App) {
    set_locale(language.resolve_system(), cx);
}

pub fn t(word: W, cx: &App) -> SharedString {
    word.in_locale(locale(cx)).into()
}

/// The word with named placeholders like `{name}` replaced once from left to right.
pub fn say(word: W, with: &[(&str, &str)], cx: &App) -> SharedString {
    filled(word.in_locale(locale(cx)), with).into()
}

/// All of them with an "or" in between.
pub fn or(all: &[String], cx: &App) -> String {
    all.join(W::Or.in_locale(locale(cx)))
}

fn filled(text: &str, with: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after_open)) = rest.split_once('{') {
        out.push_str(before);
        match after_open.split_once('}') {
            Some((name, tail)) => {
                // What is put in may have braces itself, so nothing is looked for in it.
                if let Some((_, value)) = with.iter().find(|(key, _)| *key == name) {
                    out.push_str(value);
                }
                rest = tail;
            }
            None => {
                out.push('{');
                out.push_str(after_open);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract_placeholders(text: &str) -> Result<Vec<&str>, String> {
        let mut names = Vec::new();
        let mut rest = text;
        while let Some((before, after_open)) = rest.split_once('{') {
            if before.contains('}') {
                return Err(format!("unmatched '}}' in {text:?}"));
            }
            let Some((name, tail)) = after_open.split_once('}') else {
                return Err(format!("unclosed '{{' in {text:?}"));
            };
            if name.is_empty()
                || name.contains('{')
                || !name
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(format!("invalid placeholder {{{name}}} in {text:?}"));
            }
            names.push(name);
            rest = tail;
        }
        if rest.contains('}') {
            return Err(format!("unmatched '}}' in {text:?}"));
        }
        Ok(names)
    }

    #[test]
    fn locale_order_matches_redrawn_config() {
        let config_codes: Vec<&str> = LocaleId::all().map(LocaleId::code).collect();
        assert_eq!(LOCALE_CODES, config_codes.as_slice());
        assert_eq!(TABLE.len(), config_codes.len());
        assert_eq!(MISSING.len(), config_codes.len());
    }

    #[test]
    fn all_locales_are_valid() {
        let en = TABLE[LocaleId::EN.index()];
        assert_eq!(en.len(), KEYS.len());
        let en_placeholders: Vec<Vec<&str>> = en
            .iter()
            .enumerate()
            .map(|(i, text)| {
                assert!(!text.is_empty(), "en [panel].{} is empty", KEYS[i]);
                assert!(
                    text.chars().all(|c| !('\u{3000}'..'\u{a000}').contains(&c)),
                    "en [panel].{} contains CJK characters: {text:?}",
                    KEYS[i]
                );
                extract_placeholders(text)
                    .unwrap_or_else(|err| panic!("en [panel].{}: {err}", KEYS[i]))
            })
            .collect();

        for (locale_idx, &code) in LOCALE_CODES.iter().enumerate() {
            let strings = TABLE[locale_idx];
            assert_eq!(strings.len(), KEYS.len());
            for (word_idx, &text) in strings.iter().enumerate() {
                let key = KEYS[word_idx];
                assert!(!text.is_empty(), "{code} [panel].{key} is empty");
                let places = extract_placeholders(text)
                    .unwrap_or_else(|err| panic!("{code} [panel].{key}: {err}"));
                let en_places = &en_placeholders[word_idx];
                let allows_count_swap = matches!(key, "many_programs" | "now_many");
                for name in places {
                    let allowed = en_places.contains(&name)
                        || (allows_count_swap && matches!(name, "total" | "rest"));
                    assert!(
                        allowed,
                        "{code} [panel].{key} uses unexpected placeholder {{{name}}} (en has {en_places:?})"
                    );
                }
            }
        }

        let zh_tw = LocaleId::from_code("zh-TW").expect("zh-TW locale must exist");
        assert!(
            MISSING[zh_tw.index()].is_empty(),
            "zh-TW is missing [panel] keys: {:?}",
            MISSING[zh_tw.index()]
        );
        for (word_idx, &text) in TABLE[zh_tw.index()].iter().enumerate() {
            let is_chinese = text.chars().any(|c| ('\u{4e00}'..'\u{a000}').contains(&c));
            assert!(
                !is_chinese || !text.contains([':', '?', '!', ';']),
                "zh-TW [panel].{} contains half-width punctuation: {text:?}",
                KEYS[word_idx]
            );
        }
    }

    #[test]
    fn words_are_filled_in_once() {
        assert_eq!(
            filled(
                "{second} of {first}",
                &[("first", "{second}"), ("second", "a")]
            ),
            "a of {second}"
        );
        assert_eq!(filled("none", &[("a", "b")]), "none");
        assert_eq!(filled("hello {missing}!", &[("a", "b")]), "hello !");
        assert_eq!(
            filled("unclosed {brace", &[("brace", "x")]),
            "unclosed {brace"
        );
        assert_eq!(filled("trailing {", &[]), "trailing {");
        assert_eq!(filled("twice {x}-{x}", &[("x", "1")]), "twice 1-1");
    }
}
