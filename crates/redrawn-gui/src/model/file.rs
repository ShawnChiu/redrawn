//! A file of settings on the disk. It is never half written: a new one is written beside it and takes its name.
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// None if there is no file.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Where to write: some keep their settings elsewhere and leave a link here, which has to stay one.
fn target(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    // As many as Windows follows.
    for _ in 0..63 {
        match fs::symlink_metadata(&path) {
            Ok(found) if found.is_symlink() => {
                let to = fs::read_link(&path)?;
                // A relative one starts where the link is.
                path = path.parent().unwrap_or(Path::new("")).join(to);
            }
            _ => return Ok(path),
        }
    }
    Err(io::Error::other("the links go in a circle"))
}

/// The old file is kept if anything fails. Its folder is made if it is not there.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let path = target(path)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".redrawn-new");
    let new = path.with_file_name(name);
    let written = fs::File::create(&new).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let done = written.and_then(|()| {
        let mut done = fs::rename(&new, &path);
        // Someone who reads it just now, such as a virus scanner, is in the way for a moment.
        for _ in 0..4 {
            if done.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            done = fs::rename(&new, &path);
        }
        done
    });
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}
