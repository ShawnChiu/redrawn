//! The settings of the panel itself, in panel.toml beside those of redrawn.
use super::file;
use super::text::{self, path};
use super::value::Value;
pub use redrawn_config::language::{Language, LocaleId};
use std::io;
use std::path::Path;

/// None if there is no file. Err if it cannot be read or understood.
fn read(file: &Path) -> io::Result<Option<(bool, String)>> {
    let Some(bytes) = file::read(file)? else {
        return Ok(None);
    };
    let (bom, rest) = file::split_bom(&bytes);
    let text =
        std::str::from_utf8(rest).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.parse::<toml_edit::DocumentMut>()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some((bom, text.to_string())))
}

/// The default if there is no file, or one that cannot be read. redrawn reads it with the same.
pub fn language(file: &Path) -> Language {
    Language::of_file(file)
}

/// There is no file as long as nothing differs from the default.
pub fn set_language(file: &Path, language: Language) -> io::Result<()> {
    write(file, "language", language.code().map(Value::text))
}

/// True if there is no file, or nothing else is said there.
pub fn on_top(file: &Path) -> bool {
    let Some((_, text)) = read(file).ok().flatten() else {
        return true;
    };
    match text::get(&text, &path(&["on_top"])) {
        Some(Value::Bool(on)) => on,
        _ => true,
    }
}

/// There is no file as long as nothing differs from the default.
pub fn set_on_top(file: &Path, on: bool) -> io::Result<()> {
    write(file, "on_top", (!on).then_some(Value::Bool(false)))
}

/// Where the window of the panel is, and how large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The upper left corner, in pixels of all screens.
    pub at: [i32; 2],
    /// Width and height in DIP, so that it is as large on a screen with another scale.
    pub size: [i32; 2],
}

/// None if nobody has moved it yet.
pub fn place(file: &Path) -> Option<Place> {
    let (_, text) = read(file).ok()??;
    let Some(Value::List(all)) = text::get(&text, &path(&["window"])) else {
        return None;
    };
    match all[..] {
        [
            Value::Number(x),
            Value::Number(y),
            Value::Number(w),
            Value::Number(h),
        ] => Some(Place {
            at: [x as i32, y as i32],
            size: [w as i32, h as i32],
        }),
        _ => None,
    }
}

pub fn set_place(file: &Path, place: Place) -> io::Result<()> {
    let Place {
        at: [x, y],
        size: [w, h],
    } = place;
    let all = [x, y, w, h].map(|n| Value::Number(n.into()));
    write(file, "window", Some(Value::List(all.into())))
}

fn write(file: &Path, name: &str, value: Option<Value>) -> io::Result<()> {
    let (bom, old) = read(file)?.unwrap_or((false, String::new()));
    let at = path(&[name]);
    let new = match value {
        Some(value) => text::set(&old, &at, 0, &value),
        None => text::remove(&old, &at, 0),
    };
    if new == old {
        return Ok(());
    }
    if new.trim().is_empty() {
        if file::is_link(file) {
            return file::write(file, &file::with_bom(bom, &new));
        }
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    file::write(file, &file::with_bom(bom, &new))
}
