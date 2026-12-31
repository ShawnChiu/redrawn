//! The user's settings: a TOML file that says how windows are to look.
use crate::args::Args;
use crate::complain;
use crate::desktop;
use crate::files::known;
#[cfg(test)]
use crate::look::Look;
use crate::look::Style;
use crate::shader::Use;
use redrawn_config::condition::Facts;
use redrawn_config::pipe::Mistake;
pub use redrawn_config::settings::Choice;
use redrawn_config::settings::{Looks, built_in, parse, tell};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// How often to see whether the file has changed.
const LOOK_AT_FILE: Duration = Duration::from_millis(100);
/// Whoever writes a file that is newer than this may not be done with it.
const WRITING: Duration = Duration::from_millis(50);
/// Files may be stamped with a time that is so much older than it was.
const TICK: Duration = Duration::from_millis(16);

pub struct Settings {
    file: Option<PathBuf>,
    /// When it had been changed that was read last.
    stamp: Option<SystemTime>,
    read: Option<Instant>,
    looked: Option<Instant>,
    /// When it was last seen that this had not been changed again.
    unchanged: Option<Instant>,
    /// What is wrong in it.
    mistake: Option<Mistake>,
    /// What it says, or did before there was a mistake in it.
    filed: Arc<Looks>,
    /// What windows are drawn by: that, or a preview, which came then.
    looks: Arc<Looks>,
    preview: Option<Moment>,
    /// Whether that has changed since somebody asked.
    is_new: bool,
    /// Windows that have been asked for, by handle and thread, as finding out the program takes some time.
    known: RefCell<HashMap<(isize, u32), Known>>,
    /// The looks that there have been windows for, each by which of the rules held.
    made: RefCell<HashMap<Vec<bool>, Arc<Choice>>>,
}

struct Known {
    contents: HWND,
    exe: String,
}

/// A time to compare with that of a file.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    clock: SystemTime,
    at: Instant,
}

impl Moment {
    pub fn now() -> Self {
        Self {
            clock: SystemTime::now(),
            at: Instant::now(),
        }
    }

    /// Whether a file with this stamp was saved after that. A copy brings an old one along; but if the file was still
    /// another one after that, it has to be newer.
    fn is_before(&self, stamp: SystemTime, unchanged: Option<Instant>) -> bool {
        stamp + TICK >= self.clock || unchanged.is_some_and(|t| t > self.at)
    }
}

impl Default for Moment {
    fn default() -> Self {
        Self::now()
    }
}

impl Settings {
    /// Without a file, or with one that is no good, all is as built in.
    pub fn new(args: &Args) -> Self {
        let file = args.config.clone().or_else(|| own_file(args));
        let looks = built_in(&args.given());
        let mut new = Self::with(file.filter(|_| !args.plain), looks);
        if let Some(file) = args.config.as_ref().filter(|file| !file.exists()) {
            complain(&format!("there is no {}", file.display()));
        }
        new.refresh(args);
        // Whoever has them now goes by them already.
        new.is_new = false;
        new
    }

    #[cfg(test)]
    pub fn of(text: &str) -> Self {
        let looks = parse(text, Path::new(""), &Args::default().given());
        Self::with(None, looks.unwrap())
    }

    fn with(file: Option<PathBuf>, looks: Looks) -> Self {
        let looks = Arc::new(looks);
        Self {
            file,
            stamp: None,
            read: None,
            looked: None,
            unchanged: None,
            mistake: None,
            filed: looks.clone(),
            looks,
            preview: None,
            is_new: false,
            known: RefCell::default(),
            made: RefCell::default(),
        }
    }

    /// Reads the file if it has changed. If the new one is no good, the last good one stays, and also while there is
    /// none. It takes the place of a preview that is older.
    pub fn refresh(&mut self, args: &Args) {
        let Some(file) = &self.file else {
            return;
        };
        if self.looked.is_some_and(|t| t.elapsed() < LOOK_AT_FILE) {
            return;
        }
        let now = Instant::now();
        let is_first = self.looked.replace(now).is_none();
        let Ok(stamp) = std::fs::metadata(file).and_then(|m| m.modified()) else {
            self.mistake = None;
            return;
        };
        if self.stamp == Some(stamp) {
            self.unchanged = Some(now);
            return;
        }
        if !is_first && stamp.elapsed().is_ok_and(|t| t < WRITING) {
            return;
        }
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Somebody may have it for a moment. So it does not count as read, and is tried again.
                let mistake = whole(e.to_string());
                if self.mistake.as_ref() != Some(&mistake) {
                    complain(&format!("{}: {e}", file.display()));
                    self.mistake = Some(mistake);
                }
                return;
            }
        };
        (self.stamp, self.read) = (Some(stamp), Some(now));
        match read(file, bytes, args) {
            Ok(new) => {
                self.mistake = None;
                let is_seen = |came: &Moment| !came.is_before(stamp, self.unchanged);
                self.preview = self.preview.filter(is_seen);
                self.filed = self.kept(new);
                if self.preview.is_none() {
                    self.go_by(self.filed.clone());
                }
            }
            Err((mistake, text)) => {
                complain(&text);
                self.mistake = Some(mistake);
            }
        }
    }

    /// Draws by others than those of the file, until there is a newer one.
    pub fn preview(&mut self, looks: Box<Looks>, came: Moment) {
        // The file may have been saved, and read, while these were on their way.
        let is_older = self.stamp.is_some_and(|stamp| came.is_before(stamp, None));
        if self.read > Some(came.at) && is_older {
            return;
        }
        self.preview = Some(came);
        self.go_by(self.kept(*looks));
    }

    /// Goes by the file again.
    pub fn end_preview(&mut self) {
        if self.preview.take().is_some() {
            self.go_by(self.filed.clone());
        }
    }

    /// The same as before, if there is no difference.
    fn kept(&self, new: Looks) -> Arc<Looks> {
        let known = [&self.looks, &self.filed];
        let same = known.into_iter().find(|old| ***old == new);
        same.cloned().unwrap_or_else(|| Arc::new(new))
    }

    fn go_by(&mut self, looks: Arc<Looks>) {
        if !Arc::ptr_eq(&self.looks, &looks) {
            self.looks = looks;
            self.known.take();
            self.made.take();
            self.is_new = true;
        }
    }

    /// Whether windows are to look different from when this was last asked.
    pub fn have_changed(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn mistake(&self) -> Option<&Mistake> {
        self.mistake.as_ref()
    }

    /// Where the files are that the settings name.
    pub fn folder(&self) -> PathBuf {
        let folder = self.file.as_ref().and_then(|file| file.parent());
        folder.unwrap_or(Path::new("")).into()
    }

    /// How a program window is to look, if not as DWM draws it.
    pub fn look(&self, hwnd: HWND, dark: bool, focused: bool) -> Option<Arc<Choice>> {
        let mut facts = facts(dark, focused);
        if self.looks.needs_exe {
            facts.exe = self.program(hwnd);
        }
        if self.looks.needs_title {
            facts.title = desktop::title(hwnd);
        }
        Some(self.choice(&facts)).filter(|choice| !choice.look.plain)
    }

    /// All that a rule can ask of a window.
    pub fn facts(&self, hwnd: HWND, dark: bool, focused: bool) -> Facts {
        Facts {
            exe: self.program(hwnd),
            title: desktop::title(hwnd),
            ..facts(dark, focused)
        }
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
    pub fn choice(&self, facts: &Facts) -> Arc<Choice> {
        let holding = self.looks.holding(facts);
        let mut made = self.made.borrow_mut();
        if let Some(choice) = made.get(&holding) {
            return choice.clone();
        }
        let choice = Arc::new(self.looks.choice(holding.clone()));
        made.insert(holding, choice.clone());
        choice
    }

    /// May any window show what lies behind it blurred? All that have a look do so where they are transparent themselves.
    pub fn see_through(&self) -> bool {
        self.looks.parts.iter().any(|look| !look.plain)
    }

    /// The files that windows go through, at any time or while their look changes.
    pub fn shaders(&self) -> impl Iterator<Item = (&'static Path, Use)> {
        let all = self.looks.parts.iter();
        let all = all.filter_map(|look| look.shader.as_deref());
        let changes = self.looks.changes().map(|file| (file, Use::Change));
        all.map(|file| (file, Use::Look))
            .chain(changes)
            .map(|(file, is_for)| (known(file), is_for))
    }

    /// The files that draw windows while they open, close, or go to another place.
    pub fn actors(&self) -> impl Iterator<Item = &'static Path> {
        let all = self.looks.parts.iter();
        let all = all.flat_map(|look| [&look.open, &look.close, &look.shift]);
        all.filter_map(|c| match &c.style {
            Style::Own(file) => Some(known(file)),
            _ => None,
        })
    }

    /// Those that draw windows whose size changes.
    pub fn resizers(&self) -> impl Iterator<Item = &'static Path> {
        let all = self.looks.parts.iter();
        all.filter_map(|look| match &look.resize.style {
            Style::Own(file) => Some(known(file)),
            _ => None,
        })
    }

    /// Is there one of both sorts? They also draw with what has come out of `shaders`.
    pub fn has_files(&self) -> bool {
        self.actors().chain(self.resizers()).next().is_some()
    }
}

/// The one that nobody has to name. No test may ever read it.
pub fn own_file(args: &Args) -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA").filter(|_| args.only_pid.is_none())?;
    Some(Path::new(&folder).join("redrawn").join("config.toml"))
}

/// What does not depend on whose window it is.
fn facts(dark: bool, focused: bool) -> Facts {
    Facts {
        focused,
        dark,
        hour: unsafe { GetLocalTime() }.wHour.into(),
        ..Facts::default()
    }
}

/// One of the file as a whole.
fn whole(what: String) -> Mistake {
    Mistake { at: None, what }
}

/// A mistake is told for the panel and for the console.
fn read(file: &Path, bytes: Vec<u8>, args: &Args) -> Result<Looks, (Mistake, String)> {
    let name = file.display();
    let text = String::from_utf8(bytes).map_err(|_| {
        let what = "has to be saved as UTF-8";
        (whole(what.into()), format!("{name} {what}"))
    })?;
    let folder = file.parent().unwrap_or(Path::new(""));
    parse(&text, folder, &args.given()).map_err(|wrong| {
        let mistake = Mistake::of(&text, &wrong);
        (mistake, format!("{name}, {}", tell(&text, wrong)))
    })
}

/// Of a look that comes from no file.
#[cfg(test)]
pub fn choice_of(look: Look) -> Arc<Choice> {
    let mut choice = Settings::of("").looks.choice(vec![]);
    (choice.numbers, choice.look) = (look.numbers(), look);
    Arc::new(choice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{LOOK, Numbers};
    use crate::memory::held;
    use crate::turn::Turns;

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
            settings.choice(&Facts { exe, ..facts() })
        };
        assert!(Arc::ptr_eq(&made("a.exe"), &made("b.exe")));
        assert!(Arc::ptr_eq(&made("c.exe"), &made("d.exe")));
        assert_eq!(made("a.exe").look.radius, [1.0; 4]);
        assert_eq!(made("c.exe").look.radius, LOOK.radius);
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
        assert_eq!(brings(shader), of("a.hlsl", true));
        // Colours alone need no file.
        assert_eq!(brings("[look]\nshader = 'warm'"), of("", true));
        let text = "[[rule]]\nmatch = 'dark'\nshader = 'a.hlsl'\n[[rule]]\nmatch = '!dark'\nshader = 'b.hlsl'\nopen = 'c.hlsl'";
        assert_eq!(brings(text), of("a.hlsl b.hlsl", true));
        let text =
            "[look]\ntransition = 'a.hlsl'\n[[rule]]\nmatch = 'dark'\ntransition.out = 'b.hlsl'";
        assert_eq!(brings(text), of("a.hlsl b.hlsl", true));
        // What holds for all takes the place of what is built in.
        assert_eq!(brings("[look]\nopacity = 1"), of("", true));
        let one = "[look]\nopacity = 1\n[[rule]]\nmatch = 'dark'\nopacity = 0.5";
        assert_eq!(brings(one), of("", true));
        // Windows as Windows draws them need nothing.
        let plain = "[look]\nplain = true\nshader = 'a.hlsl'\n";
        assert_eq!(brings(plain), of("", false));
        let but = format!("{plain}[[rule]]\nmatch = 'dark'\nplain = false");
        assert_eq!(brings(&but), of("a.hlsl", true));
    }

    /// A file with settings of so many corners, and what is read of it.
    struct Case {
        file: PathBuf,
        args: Args,
        settings: Settings,
    }

    impl Case {
        fn new(name: &str) -> Self {
            let name = format!("redrawn-{}-{name}.toml", std::process::id());
            let file = std::env::temp_dir().join(name);
            std::fs::write(&file, radius(1)).unwrap();
            // The clock may tick only every 16 ms, and what is saved next has to have another time.
            let before = SystemTime::now() - Duration::from_secs(1);
            let first = std::fs::File::options().write(true).open(&file);
            first.unwrap().set_modified(before).unwrap();
            let args = Args {
                config: Some(file.clone()),
                ..Args::default()
            };
            let settings = Settings::new(&args);
            Self {
                file,
                args,
                settings,
            }
        }

        fn save(&self, text: &str) {
            std::fs::write(&self.file, text).unwrap();
        }

        fn preview(&mut self, number: u32, came: Moment) {
            let folder = self.settings.folder();
            let looks = parse(&radius(number), &folder, &self.args.given());
            self.settings.preview(Box::new(looks.unwrap()), came);
        }

        /// What is seen when the file has been looked at again.
        fn seen(&mut self) -> f32 {
            std::thread::sleep(LOOK_AT_FILE + TICK);
            self.settings.refresh(&self.args);
            self.now()
        }

        fn now(&self) -> f32 {
            self.settings.choice(&facts()).look.radius[0]
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.file);
        }
    }

    fn radius(number: u32) -> String {
        format!("[look]\nradius = {number}")
    }

    #[test]
    fn whichever_is_newer_counts() {
        let mut case = Case::new("newer");
        assert_eq!((case.now(), case.settings.have_changed()), (1.0, false));
        assert_eq!(case.seen(), 1.0);
        case.preview(2, Moment::now());
        assert_eq!((case.now(), case.settings.have_changed()), (2.0, true));
        assert_eq!((case.seen(), case.settings.have_changed()), (2.0, false));
        // Saved right after a preview.
        case.preview(3, Moment::now());
        case.save(&radius(4));
        assert_eq!(case.now(), 3.0);
        assert_eq!(case.seen(), 4.0);
        // Saved before one, but only read after it.
        case.save(&radius(5));
        std::thread::sleep(2 * TICK);
        case.preview(6, Moment::now());
        assert_eq!(case.seen(), 6.0);
        case.settings.end_preview();
        assert_eq!(case.now(), 5.0);
        // Saved and read while the preview was on its way.
        let came = Moment::now();
        case.save(&radius(7));
        assert_eq!(case.seen(), 7.0);
        case.preview(8, came);
        assert_eq!(case.now(), 7.0);
        // Another file in its place, with the time that it had long ago.
        case.preview(9, Moment::now());
        assert_eq!(case.seen(), 9.0);
        case.save(&radius(10));
        let file = std::fs::File::options().write(true).open(&case.file);
        let long_ago = SystemTime::now() - Duration::from_secs(1000);
        file.unwrap().set_modified(long_ago).unwrap();
        assert_eq!(case.seen(), 10.0);
    }

    #[test]
    fn a_mistake_in_the_file_is_known_as_long_as_it_is_there() {
        let mut case = Case::new("mistake");
        assert_eq!(case.settings.mistake(), None);
        case.preview(2, Moment::now());
        case.save("[look]\nradius = 'a'");
        // What was drawn stays, and without the preview what the file said last.
        assert_eq!(case.seen(), 2.0);
        assert_eq!(case.settings.mistake().unwrap().at, Some((2, 16)));
        case.settings.end_preview();
        assert_eq!(case.now(), 1.0);
        std::fs::write(&case.file, [0xff]).unwrap();
        case.seen();
        assert_eq!(case.settings.mistake().unwrap().at, None);
        case.save(&radius(3));
        assert_eq!((case.seen(), case.settings.mistake()), (3.0, None));
    }

    /// As by a program that looks for viruses.
    #[test]
    fn a_file_that_could_not_be_read_for_a_moment_is_read_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let mut case = Case::new("held");
        case.save(&radius(2));
        let mut alone = std::fs::File::options();
        let held = alone.read(true).share_mode(0).open(&case.file).unwrap();
        assert_eq!(case.seen(), 1.0);
        assert_eq!(case.settings.mistake().unwrap().at, None);
        drop(held);
        assert_eq!((case.seen(), case.settings.mistake()), (2.0, None));
    }

    #[test]
    fn a_preview_like_what_is_there_changes_nothing() {
        let mut case = Case::new("same");
        case.preview(1, Moment::now());
        assert!(!case.settings.have_changed());
        case.preview(2, Moment::now());
        assert!(case.settings.have_changed());
        // As when the panel saves it.
        case.save(&radius(2));
        assert_eq!((case.seen(), case.settings.have_changed()), (2.0, false));
        case.settings.end_preview();
        assert_eq!((case.now(), case.settings.have_changed()), (2.0, false));
    }

    /// Every shape that a text can bring, with other numbers each time. The last line may be wrong.
    fn dragged(step: u32, last: &str) -> String {
        format!(
            "[look]\nradius = 0.{step}\ncorner = 'M0,1 C0,0.{step} 0.3,0 1,0'\ncurve = 'M0,0 L0.5,0.{step} 1,1'\n\
             shader = 'a.hlsl'\nopen = 'b.hlsl'\nresize = 'c.hlsl'\ntransition = 'd.hlsl'\n\
             [[rule]]\nmatch = 'title != \"{step}\"'\nopacity = 0.{step}\n{last}"
        )
    }

    /// A slider may be dragged for minutes, and anybody may send anything.
    #[test]
    fn nothing_is_left_of_a_preview() {
        let mut settings = Settings::of(&radius(1));
        let mut turns = Turns::default();
        let given = Args::default();
        let mut drag = |steps: std::ops::Range<u32>| {
            for step in steps {
                let text = dragged(step, "");
                let looks = parse(&text, Path::new(""), &given.given());
                settings.preview(Box::new(looks.unwrap()), Moment::now());
                for focused in [true, false] {
                    let choice = settings.choice(&Facts { focused, ..facts() });
                    turns.step([((1, 1), &choice, focused)], step.into(), step.into());
                    turns.recipe((1, 1), Numbers::colours);
                }
                let files = settings.shaders().count() + settings.actors().count();
                assert!(files + settings.resizers().count() >= 4);
                for wrong in ["no = 1", "radius = 'a'", "x = [", "[a]"] {
                    let text = dragged(step, wrong);
                    assert!(parse(&text, Path::new(""), &given.given()).is_err());
                }
            }
            settings.end_preview();
            turns = Turns::default();
            held()
        };
        // The names of the files stay, once each.
        let before = drag(1000..1010);
        assert_eq!(drag(1010..1210), before);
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
