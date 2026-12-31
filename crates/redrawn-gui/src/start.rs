//! Starting redrawn from the panel, and starting it with Windows. The latter is one value among those that Windows runs
//! when the user signs in; nothing else in the registry is written.

use std::io;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::{HSTRING, Result};

/// Looks whether redrawn has ended, and with what. Never waits. Nothing holds on to redrawn once this is dropped.
pub type Ended = Box<dyn FnMut() -> Option<ExitStatus>>;

/// What became of a start.
pub enum Start {
    Started(Ended),
    /// There is no redrawn.exe beside the panel.
    Missing,
    Failed(io::Error),
}

/// Starts redrawn.exe from the folder of the panel, without a console window. It goes on when the panel ends. If one
/// runs already, the new one ends by itself. `config` is the settings file that it is to read instead of the user's
/// own.
pub fn start(config: Option<&Path>) -> Start {
    match program() {
        Ok(program) => launch(&program, config),
        Err(e) => Start::Failed(e),
    }
}

/// The redrawn.exe that belongs to this panel, whether it is there or not.
fn program() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("redrawn.exe"))
}

fn launch(program: &Path, config: Option<&Path>) -> Start {
    if !program.is_file() {
        return Start::Missing;
    }
    match command(program, config).spawn() {
        // If Windows does not say, it counts as running.
        Ok(mut child) => Start::Started(Box::new(move || child.try_wait().ok().flatten())),
        Err(e) => Start::Failed(e),
    }
}

fn command(program: &Path, config: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    if let Some(file) = config {
        // It is not to depend on where either of them runs.
        let file = std::path::absolute(file).unwrap_or_else(|_| file.into());
        command.arg("--config").arg(file);
    }
    // A console of its own that nobody sees, and nothing of the panel's to hold on to.
    command.creation_flags(CREATE_NO_WINDOW.0);
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// What the registry says of starting with Windows. All false without it, which is how it is until the user asks.
#[derive(Debug, Default, PartialEq)]
pub struct Startup {
    /// There is a value for redrawn.
    pub on: bool,
    /// It runs something else than our redrawn.exe, as after the folder was moved. Switching it on again mends that.
    pub elsewhere: bool,
    /// Windows' own settings of startup apps have switched it off, and only they can switch it on again.
    pub off_in_windows: bool,
}

/// Where it stands, below HKEY_CURRENT_USER. Tests have keys of their own.
struct Keys {
    run: String,
    /// Where Windows notes what the user has switched off.
    approved: String,
}

/// The name of the value.
const NAME: &str = "redrawn";

impl Keys {
    fn of_windows() -> Self {
        let current = r"Software\Microsoft\Windows\CurrentVersion";
        Self {
            run: format!(r"{current}\Run"),
            approved: format!(r"{current}\Explorer\StartupApproved\Run"),
        }
    }
}

pub fn startup() -> io::Result<Startup> {
    Ok(read(&Keys::of_windows(), &command_of(&program()?)))
}

pub fn set_startup(on: bool) -> io::Result<()> {
    let program = program()?;
    let command = on.then(|| command_of(&program));
    Ok(write(&Keys::of_windows(), command.as_deref())?)
}

/// What Windows is to run. The quotes are for folders with spaces.
fn command_of(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

fn read(keys: &Keys, command: &str) -> Startup {
    let Some(set) = value(&keys.run, RRF_RT_REG_SZ) else {
        return Startup::default();
    };
    let words: Vec<u16> = set
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    let set = String::from_utf16_lossy(&words);
    // Windows does not tell capitals in paths apart.
    let is_ours = set.trim_end_matches('\0').to_lowercase() == command.to_lowercase();
    // Windows does not document this: an odd first byte has been what "disabled" looks like.
    let noted = value(&keys.approved, RRF_RT_REG_BINARY);
    Startup {
        on: true,
        elsewhere: !is_ours,
        off_in_windows: noted.is_some_and(|noted| noted.first().is_some_and(|byte| byte & 1 == 1)),
    }
}

/// None takes the value away.
fn write(keys: &Keys, command: Option<&str>) -> Result<()> {
    let (key, name) = (HSTRING::from(&keys.run), HSTRING::from(NAME));
    let Some(command) = command else {
        let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) };
        return match gone {
            ERROR_FILE_NOT_FOUND => Ok(()),
            other => other.ok(),
        };
    };
    let words: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let set = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            REG_SZ.0,
            Some(words.as_ptr().cast()),
            size_of_val(&words[..]) as u32,
        )
    };
    set.ok()
}

/// The bytes of the value, if there is one of that kind.
fn value(key: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(NAME));
    let get = |to: Option<*mut u8>, size: &mut u32| unsafe {
        let to = to.map(|to| to.cast());
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, kind, None, to, Some(size)).ok()
    };
    let mut size = 0;
    get(None, &mut size).ok()?;
    let mut data = vec![0; size as usize];
    get(Some(data.as_mut_ptr()), &mut size).ok()?;
    data.truncate(size as usize);
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use redrawn_config::RUNS_ALREADY;
    use std::ffi::OsStr;
    use std::time::{Duration, Instant};

    #[test]
    fn only_a_program_that_is_there_is_started_and_its_end_is_seen() {
        // With spaces, as paths often have them.
        let name = format!("redrawn start test {}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        assert!(matches!(
            launch(&folder.join("redrawn.exe"), None),
            Start::Missing
        ));
        assert!(matches!(launch(&folder, None), Start::Missing));
        // A program of our own, which only leaves a mark beside itself and ends as redrawn may.
        let program = folder.join("leave a mark.cmd");
        std::fs::write(
            &program,
            "@echo off\r\necho done> \"%~dp0mark\"\r\nexit 4\r\n",
        )
        .unwrap();
        let Start::Started(mut ended) = launch(&program, None) else {
            panic!("it was not started");
        };
        let end = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = ended() {
                break status;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(RUNS_ALREADY));
        assert!(folder.join("mark").exists(), "it never ran");
        // Someone may still be looking at the new file, such as a virus scanner.
        while std::fs::remove_dir_all(&folder).is_err() {
            assert!(Instant::now() < end, "it cannot be removed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn redrawn_hears_of_the_settings_that_the_panel_was_told_of() {
        let program = Path::new(r"C:\Program Files\redrawn\redrawn.exe");
        let plain = command(program, None);
        assert_eq!(plain.get_program(), program.as_os_str());
        assert_eq!(plain.get_args().count(), 0);
        let told = command(program, Some(Path::new(r"C:\My Settings\a.toml")));
        let args: Vec<_> = told.get_args().collect();
        assert_eq!(args, ["--config", r"C:\My Settings\a.toml"].map(OsStr::new));
        // A relative file is one of where the panel runs.
        let told = command(program, Some(Path::new("a.toml")));
        let file = std::env::current_dir().unwrap().join("a.toml");
        let args: Vec<_> = told.get_args().collect();
        assert_eq!(args, [OsStr::new("--config"), file.as_os_str()]);
    }

    #[test]
    fn what_windows_runs_is_quoted() {
        let program = Path::new(r"C:\Program Files\redrawn\redrawn.exe");
        assert_eq!(
            command_of(program),
            r#""C:\Program Files\redrawn\redrawn.exe""#
        );
    }

    /// Below a key that nobody else has, which goes with it.
    struct Own(String);

    impl Own {
        fn set(&self, key: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
            let (key, name) = (HSTRING::from(key), HSTRING::from(NAME));
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    &name,
                    kind.0,
                    Some(data.as_ptr().cast()),
                    data.len() as u32,
                )
            }
            .ok()
            .unwrap();
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
        }
    }

    #[test]
    fn starting_with_windows_is_one_value() {
        let own = Own(format!(r"Software\redrawn-test-{}", std::process::id()));
        let keys = Keys {
            run: format!(r"{}\Run", own.0),
            approved: format!(r"{}\Approved", own.0),
        };
        let command = command_of(Path::new(r"C:\A Folder\redrawn.exe"));
        let now = || read(&keys, &command);
        let on = Startup {
            on: true,
            ..Default::default()
        };
        assert_eq!(now(), Startup::default());
        // Also when there is nothing to take away.
        write(&keys, None).unwrap();
        write(&keys, Some(&command)).unwrap();
        assert_eq!(now(), on);
        assert_eq!(read(&keys, &command.to_uppercase()), on);
        write(&keys, Some(&command_of(Path::new(r"D:\old\redrawn.exe")))).unwrap();
        assert_eq!(
            now(),
            Startup {
                elsewhere: true,
                ..on
            }
        );
        write(&keys, Some(&command)).unwrap();
        for (first, off_in_windows) in [(2, false), (3, true), (6, false), (7, true)] {
            own.set(
                &keys.approved,
                REG_BINARY,
                &[first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            );
            assert_eq!(
                now(),
                Startup {
                    off_in_windows,
                    ..on
                }
            );
        }
        write(&keys, None).unwrap();
        assert_eq!(now(), Startup::default());
    }
}
