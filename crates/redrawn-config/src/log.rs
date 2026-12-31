//! Where redrawn writes what it says, so that others can find it.
use std::path::PathBuf;

/// `%LOCALAPPDATA%\redrawn\redrawn.log`. None without the variable.
pub fn file() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(folder.join("redrawn").join("redrawn.log"))
}
