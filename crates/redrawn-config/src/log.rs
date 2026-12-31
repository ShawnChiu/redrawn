//! Where redrawn writes what it says, so that others can find it.
use std::path::PathBuf;

/// Where that is, for people to read. Explorer's address bar takes it as it is, and the user's name is not in it.
pub const PLACE: &str = r"%LOCALAPPDATA%\redrawn\redrawn.log";

/// The file at `PLACE`. None without the variable.
pub fn file() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(folder.join("redrawn").join("redrawn.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_told_where_the_file_is() {
        let Ok(folder) = std::env::var("LOCALAPPDATA") else {
            return;
        };
        let told = PLACE.replace("%LOCALAPPDATA%", &folder);
        assert_eq!(file(), Some(PathBuf::from(told)));
    }
}
