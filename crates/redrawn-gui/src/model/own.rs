//! The settings of the panel itself, in panel.toml beside those of redrawn: so far only its language.
use super::file;
use super::text::{self, path};
use super::value::Value;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    English,
    TraditionalChinese,
}

impl Language {
    fn code(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::English => Some("en"),
            Language::TraditionalChinese => Some("zh-TW"),
        }
    }
}

/// The text of the file, if it is one that can be read.
fn read(file: &Path) -> Option<String> {
    let text = String::from_utf8(file::read(file).ok()??).ok()?;
    text.parse::<toml_edit::DocumentMut>().ok()?;
    Some(text)
}

/// The default if there is no file, or one that cannot be read.
pub fn language(file: &Path) -> Language {
    let found = read(file).and_then(|text| text::get(&text, &path(&["language"])));
    [Language::English, Language::TraditionalChinese]
        .into_iter()
        .find(|language| found == language.code().map(Value::text))
        .unwrap_or_default()
}

/// There is no file as long as nothing differs from the default.
pub fn set_language(file: &Path, language: Language) -> io::Result<()> {
    let old = read(file).unwrap_or_default();
    let at = path(&["language"]);
    let new = match language.code() {
        Some(code) => text::set(&old, &at, 0, &Value::text(code)),
        None => text::remove(&old, &at, 0),
    };
    if new.trim().is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    file::write(file, new.as_bytes())
}
