//! What redrawn says: on stderr, and into a file, for nobody sees stderr of one that was started from the panel or by
//! Windows at sign-in.
use crate::about;
use crate::args::Args;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// A larger file makes way for a new one.
const LARGE: u64 = 1 << 20;

/// None until `start`, and nothing is written until then.
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// From now on all that is said is written into the file as well, and every panic. Before all that, what `about` says.
pub fn start(args: &Args) {
    let Some(file) = redrawn_config::log::file() else {
        return;
    };
    let file = FILE.get_or_init(|| file);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        panicked(file, std::thread::current().name(), panic);
        before(panic);
    }));
    note(&about::start(args));
}

/// That redrawn does not even start, because of its arguments. Into the file only, and without `start`.
pub fn refuse(why: &str) {
    if let Some(file) = redrawn_config::log::file() {
        refused(&file, why);
    }
}

fn refused(file: &Path, why: &str) {
    let version = env!("REDRAWN_VERSION");
    write(file, &format!("redrawn {version} did not start: {why}"));
}

/// Like `eprintln!`, but never panics, and into the file too.
pub fn say(text: &str) {
    // The file first: stderr can hold up for ever, as a console does while something is selected in it, and the
    // watchdog has its last words here.
    note(text);
    // The test harness keeps back only what `eprintln!` says, and there it may panic.
    if cfg!(test) {
        eprintln!("{text}");
    } else {
        // Nothing can be done if nobody can be told.
        let _ = writeln!(io::stderr(), "{text}");
    }
}

/// Into the file only.
pub fn note(text: &str) {
    if let Some(file) = FILE.get() {
        write(file, text);
    }
}

/// `panic` says what happened and where.
fn panicked(file: &Path, thread: Option<&str>, panic: &dyn Display) {
    let thread = thread.unwrap_or("without a name");
    write(file, &format!("thread {thread}: {panic}"));
}

/// Every line begins with the date and time, so that one of several lines stays together.
fn write(file: &Path, text: &str) {
    let now = unsafe { GetLocalTime() };
    let date = format!("{}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    let time = format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond);
    let lines = text.lines().map(|line| format!("{date} {time}  {line}\n"));
    // Nothing can be done about it, and redrawn goes on without.
    let _ = append(file, &lines.collect::<String>());
}

/// Opens the file each time and writes all at once, so that nothing has to be held: any thread may write, also while
/// another one is stuck in the middle of it, and so may another redrawn.
fn append(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(file).is_ok_and(|m| m.len() > LARGE) {
        // Fails while somebody holds the old one. Then this one goes on to grow.
        let _ = fs::rename(file, file.with_file_name("redrawn.old.log"));
    }
    let mut file = OpenOptions::new().append(true).create(true).open(file)?;
    file.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of the test with this name, and not there yet.
    fn folder(name: &str) -> PathBuf {
        let folder = format!("redrawn-log-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    /// Without the date and time, which every line has to begin with.
    fn lines(file: &Path) -> Vec<String> {
        let text = fs::read_to_string(file).unwrap();
        let without = |line: &str| {
            let (time, rest) = line.split_at("2000-01-01 00:00:00  ".len());
            let shape = time.replace(|c: char| c.is_ascii_digit(), "0");
            assert_eq!(shape, "0000-00-00 00:00:00  ", "{line}");
            rest.to_string()
        };
        text.lines().map(without).collect()
    }

    #[test]
    fn lines_are_added_to_those_of_earlier_starts() {
        let folder = folder("added");
        // Neither is there yet.
        let file = folder.join("redrawn").join("redrawn.log");
        write(&file, "starts");
        write(&file, "redrawn stopped: no device");
        write(&file, "starts");
        assert_eq!(
            lines(&file),
            ["starts", "redrawn stopped: no device", "starts"]
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_start_with_wrong_arguments_is_written() {
        let folder = folder("refused");
        let file = folder.join("redrawn.log");
        refused(&file, "unknown argument --plain");
        let version = env!("REDRAWN_VERSION");
        let expected = format!("redrawn {version} did not start: unknown argument --plain");
        assert_eq!(lines(&file), [expected]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn every_line_of_a_message_has_the_time() {
        let folder = folder("lines");
        let file = folder.join("redrawn.log");
        write(&file, "burn.hlsl: line 3\r\n  unexpected token\n");
        assert_eq!(lines(&file), ["burn.hlsl: line 3", "  unexpected token"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_large_file_takes_the_place_of_the_old_one() {
        let folder = folder("large");
        let (file, old) = (folder.join("redrawn.log"), folder.join("redrawn.old.log"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&old, "older").unwrap();
        let full = "a".repeat(LARGE as usize);
        fs::write(&file, &full).unwrap();
        // Not larger yet.
        append(&file, "b").unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "older");
        append(&file, "c").unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), full + "b");
        assert_eq!(fs::read_to_string(&file).unwrap(), "c");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_written_does_no_harm() {
        let folder = folder("none");
        fs::create_dir_all(&folder).unwrap();
        // A file where the folder should be.
        let taken = folder.join("redrawn");
        fs::write(&taken, "something else").unwrap();
        write(&taken.join("redrawn.log"), "lost");
        assert_eq!(fs::read_to_string(&taken).unwrap(), "something else");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_panic_is_written_with_its_place() {
        let folder = folder("panic");
        let file = folder.join("redrawn.log");
        // What the hook hands on says both.
        panicked(&file, Some("main"), &"panicked at src/draw.rs:1:2:\nboom");
        panicked(&file, None, &"panicked at src/pipe.rs:3:4:\nbang");
        let expected = [
            "thread main: panicked at src/draw.rs:1:2:",
            "boom",
            "thread without a name: panicked at src/pipe.rs:3:4:",
            "bang",
        ];
        assert_eq!(lines(&file), expected);
        fs::remove_dir_all(folder).unwrap();
    }
}
