//! The user's settings: a TOML file that says how windows are to look.
use crate::args::Args;
use crate::complain;
use crate::desktop;
use crate::look::{Look, Style};
use crate::shader::Use;
use redrawn_config::condition::Facts;
pub use redrawn_config::settings::Choice;
use redrawn_config::settings::{Looks, built_in, parse, tell};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// How often to see whether the file has changed.
const LOOK_AT_FILE: Duration = Duration::from_millis(100);
/// Whoever writes a file that is newer than this may not be done with it.
const WRITING: Duration = Duration::from_millis(50);

pub struct Settings {
    file: Option<PathBuf>,
    /// When it had been changed that was read last.
    stamp: Option<SystemTime>,
    looked: Option<Instant>,
    looks: &'static Looks,
    /// Windows that have been asked for, by handle and thread, as finding out the program takes some time.
    known: RefCell<HashMap<(isize, u32), Known>>,
    /// The looks that there have been windows for, each by which of the rules held.
    made: RefCell<HashMap<Vec<bool>, &'static Choice>>,
}

struct Known {
    contents: HWND,
    exe: String,
}

impl Settings {
    /// Without a file, or with one that is no good, all is as built in.
    pub fn new(args: &Args) -> Self {
        let file = args.config.clone().or_else(|| own_file(args));
        let mut new = Self {
            file: file.filter(|_| !args.plain),
            stamp: None,
            looked: None,
            looks: Box::leak(Box::new(built_in(&args.given()))),
            known: RefCell::default(),
            made: RefCell::default(),
        };
        if let Some(file) = args.config.as_ref().filter(|file| !file.exists()) {
            complain(&format!("there is no {}", file.display()));
        }
        new.refresh(args);
        new
    }

    #[cfg(test)]
    pub fn of(text: &str) -> Self {
        let args = Args::default();
        Self {
            file: None,
            stamp: None,
            looked: None,
            looks: Box::leak(Box::new(parse(text, Path::new(""), &args.given()).unwrap())),
            known: RefCell::default(),
            made: RefCell::default(),
        }
    }

    /// Reads the file if it has changed. If the new one is no good, the last good one stays, and also while there is
    /// none. True when windows are to look different.
    pub fn refresh(&mut self, args: &Args) -> bool {
        let Some(file) = &self.file else {
            return false;
        };
        if self.looked.is_some_and(|t| t.elapsed() < LOOK_AT_FILE) {
            return false;
        }
        let is_first = self.looked.replace(Instant::now()).is_none();
        let stamp = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        let is_new = |t: SystemTime| t.elapsed().is_ok_and(|t| t < WRITING);
        if stamp.is_none() || stamp == self.stamp || !is_first && stamp.is_some_and(is_new) {
            return false;
        }
        self.stamp = stamp;
        match read(file, args) {
            Ok(new) if new == *self.looks => false,
            Ok(new) => {
                // A few hundred bytes for each time that the user saves something else.
                self.looks = Box::leak(Box::new(new));
                self.known.take();
                self.made.take();
                true
            }
            Err(e) => {
                complain(&e);
                false
            }
        }
    }

    /// How a program window is to look, if not as DWM draws it.
    pub fn look(&self, hwnd: HWND, dark: bool, focused: bool) -> Option<&'static Choice> {
        let looks = self.looks;
        let mut facts = Facts {
            focused,
            dark,
            hour: unsafe { GetLocalTime() }.wHour.into(),
            ..Facts::default()
        };
        if looks.needs_exe {
            facts.exe = self.program(hwnd);
        }
        if looks.needs_title {
            facts.title = desktop::title(hwnd);
        }
        Some(self.choice(&facts)).filter(|choice| !choice.look.plain)
    }

    /// The file name of the program that a window is of, in small letters.
    fn program(&self, hwnd: HWND) -> String {
        let mut known = self.known.borrow_mut();
        if known.len() > 1000 {
            known.clear(); // Most of them are long gone.
        }
        let id = (hwnd.0 as isize, desktop::thread(hwnd));
        let contents = desktop::contents(hwnd);
        // An app that sleeps takes its window out of the frame.
        let is_same = |k: &&Known| k.contents == contents || contents == hwnd;
        if let Some(known) = known.get(&id).filter(is_same) {
            return known.exe.clone();
        }
        let exe = desktop::program(contents).unwrap_or_default();
        let new = Known {
            contents,
            exe: exe.clone(),
        };
        known.insert(id, new);
        exe
    }

    /// The same one for all windows that the same rules hold for.
    pub fn choice(&self, facts: &Facts) -> &'static Choice {
        let holding = self.looks.holding(facts);
        let mut made = self.made.borrow_mut();
        if let Some(choice) = made.get(&holding) {
            return choice;
        }
        let choice = Box::leak(Box::new(self.looks.choice(holding.clone())));
        made.insert(holding, choice);
        choice
    }

    /// Does any window let through what lies behind it?
    pub fn see_through(&self) -> bool {
        let mut all = self.looks.parts.iter();
        all.any(|look| look.opacity < 1.0)
    }

    /// The files that windows go through, at any time or while their look changes.
    pub fn shaders(&self) -> impl Iterator<Item = (&'static Path, Use)> {
        let all = self.looks.parts.iter();
        let all = all.filter_map(|look| look.shader.as_deref());
        let changes = self.looks.changes().map(|file| (file, Use::Change));
        all.map(|file| (file, Use::Look)).chain(changes)
    }

    /// The files that draw windows while they open, close, or go to another place.
    pub fn actors(&self) -> impl Iterator<Item = &'static Path> {
        let of = |look: &'static Look| [&look.open, &look.close, &look.shift];
        let all = self.looks.parts.iter().flat_map(of);
        all.filter_map(|c| match &c.style {
            Style::Own(file) => Some(file.as_path()),
            _ => None,
        })
    }

    /// Those that draw windows whose size changes.
    pub fn resizers(&self) -> impl Iterator<Item = &'static Path> {
        let all = self.looks.parts.iter();
        all.filter_map(|look| match &look.resize.style {
            Style::Own(file) => Some(file.as_path()),
            _ => None,
        })
    }

    /// Is there one of both sorts? They also draw with what has come out of `shaders`.
    pub fn has_files(&self) -> bool {
        self.actors().chain(self.resizers()).next().is_some()
    }
}

/// The one that nobody has to name. No test may ever read it.
fn own_file(args: &Args) -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA").filter(|_| args.only_pid.is_none())?;
    Some(Path::new(&folder).join("redrawn").join("config.toml"))
}

fn read(file: &Path, args: &Args) -> Result<Looks, String> {
    let name = file.display();
    let text = std::fs::read(file).map_err(|e| format!("{name}: {e}"))?;
    let text = String::from_utf8(text);
    let text = text.map_err(|_| format!("{name} has to be saved as UTF-8"))?;
    let folder = file.parent().unwrap_or(Path::new(""));
    parse(&text, folder, &args.given()).map_err(|wrong| format!("{name}, {}", tell(&text, wrong)))
}

/// Of a look that comes from no file.
#[cfg(test)]
pub fn choice_of(look: Look) -> &'static Choice {
    let mut choice = Settings::of("").looks.choice(vec![]);
    (choice.numbers, choice.look) = (look.numbers(), look);
    Box::leak(Box::new(choice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LOOK;

    /// That of a window for which no rule is built in.
    fn facts() -> Facts {
        Facts {
            focused: true,
            dark: true,
            ..Facts::default()
        }
    }

    #[test]
    fn windows_with_the_same_rules_share_one_look() {
        let settings = Settings::of("[[rule]]\nmatch.exe = ['a.exe', 'b.exe']\nradius = 1");
        let made = |exe: &str| {
            let exe = exe.into();
            &settings.choice(&Facts { exe, ..facts() }).look
        };
        assert!(std::ptr::eq(made("a.exe"), made("b.exe")));
        assert!(std::ptr::eq(made("c.exe"), made("d.exe")));
        assert_eq!(made("a.exe").radius, [1.0; 4]);
        assert_eq!(made("c.exe").radius, LOOK.radius);
    }

    #[test]
    fn knows_all_that_any_rule_can_bring() {
        let brings = |text: &str| {
            let settings = Settings::of(text);
            let names = |all: Vec<&'static Path>| {
                let all = all.into_iter().map(|file| file.to_str().unwrap());
                let mut all: Vec<_> = all.collect();
                all.sort_unstable();
                all.dedup();
                all.join(" ")
            };
            let of = |wanted: Use| {
                let all = settings.shaders().filter(|(_, is_for)| *is_for == wanted);
                names(all.map(|(file, _)| file).collect())
            };
            let shaders = [of(Use::Look), of(Use::Change)].join("");
            let actors = names(settings.actors().collect());
            let resizers = names(settings.resizers().collect());
            assert_eq!(settings.has_files(), !(actors + &resizers).is_empty());
            (shaders, settings.see_through())
        };
        let of = |shaders: &str, through| (shaders.to_string(), through);
        assert_eq!(brings(""), of("", true));
        // Those that say so for all windows.
        let shader = "[look]\nopacity = 1\nshader = 'a.hlsl'";
        assert_eq!(brings(shader), of("a.hlsl", false));
        // Colours alone need no file.
        assert_eq!(brings("[look]\nshader = 'warm'"), of("", true));
        let text = "[[rule]]\nmatch = 'dark'\nshader = 'a.hlsl'\n[[rule]]\nmatch = '!dark'\nshader = 'b.hlsl'\nopen = 'c.hlsl'";
        assert_eq!(brings(text), of("a.hlsl b.hlsl", true));
        let text =
            "[look]\ntransition = 'a.hlsl'\n[[rule]]\nmatch = 'dark'\ntransition.out = 'b.hlsl'";
        assert_eq!(brings(text), of("a.hlsl b.hlsl", true));
        // What holds for all takes the place of what is built in.
        assert_eq!(brings("[look]\nopacity = 1"), of("", false));
        let one = "[look]\nopacity = 1\n[[rule]]\nmatch = 'dark'\nopacity = 0.5";
        assert_eq!(brings(one), of("", true));
        // Windows as Windows draws them need nothing.
        let plain = "[look]\nplain = true\nshader = 'a.hlsl'\n";
        assert_eq!(brings(plain), of("", false));
        let but = format!("{plain}[[rule]]\nmatch = 'dark'\nplain = false");
        assert_eq!(brings(&but), of("a.hlsl", true));
    }

    #[test]
    fn a_test_never_reads_the_users_own_file() {
        let args = Args {
            only_pid: Some(1),
            ..Args::default()
        };
        assert_eq!(own_file(&args), None);
        let own = own_file(&Args::default()).unwrap();
        assert!(own.ends_with("redrawn/config.toml"));
    }
}
