//! The user's settings: a TOML file that says how windows are to look.
use crate::args::Args;
use crate::complain;
use crate::condition::{Condition, Facts};
use crate::curve::Curve;
use crate::desktop;
use crate::look::{
    self, CHANGE, Change, Color, Corner, Far, LOOK, Look, Numbers, RULES, SETTINGS, Setting, Style,
};
use crate::mixture::Mixture;
use crate::path;
use crate::shader::Use;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use toml::Spanned;
use toml::de::{DeTable, DeValue};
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

/// What the settings make of a window, as long as the same rules hold for it.
#[derive(Debug)]
pub struct Choice {
    looks: &'static Looks,
    holding: Vec<bool>,
    pub look: Look,
    pub numbers: Numbers,
}

struct Known {
    contents: HWND,
    exe: String,
}

#[derive(Debug, PartialEq)]
struct Looks {
    /// What every look begins with.
    start: Look,
    /// Each counts more than those before it.
    rules: Vec<Rule>,
    /// Whether there are any that may ask for the program, and one that asks for the title.
    needs_exe: bool,
    needs_title: bool,
    /// Whatever is set in the look of any window is so in one of these. None if all windows are plain.
    parts: Vec<Look>,
}

#[derive(Debug)]
struct Rule {
    /// None for what holds for every window.
    when: Option<Condition>,
    /// Settings as they are in a file. That they are right was seen when they were read.
    what: DeTable<'static>,
    /// Where the files are that they name.
    folder: PathBuf,
    /// What an argument names as a shader, whose name may end in any way.
    shader: Option<PathBuf>,
    /// What `what` says about how windows go from one look to another. Each counts more than those before it.
    said: Vec<Said>,
}

/// One thing that is said about that.
#[derive(Clone, Debug)]
struct Said {
    /// None for all settings.
    setting: Option<&'static str>,
    /// Whether for a rule that begins, or else for one that ends. None for both.
    begins: Option<bool>,
    /// By `animation` or `curve`, which are for all animations. They take no time from a spring, and bring nothing back
    /// that is not to go slowly.
    by_all: bool,
    what: How,
}

#[derive(Clone, Debug)]
enum How {
    Style(Style),
    Time(f32),
    Curve(Curve),
}

type Key<'a> = Spanned<Cow<'a, str>>;
type Value<'a> = Spanned<DeValue<'a>>;
/// What is wrong in a file, and at which byte.
type Wrong = (usize, String);

impl Settings {
    /// Without a file, or with one that is no good, all is as built in.
    pub fn new(args: &Args) -> Self {
        let file = args.config.clone().or_else(|| own_file(args));
        let mut new = Self {
            file: file.filter(|_| !args.plain),
            stamp: None,
            looked: None,
            looks: Box::leak(Box::new(built_in(args))),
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
            looks: Box::leak(Box::new(parse(text, Path::new(""), &args).unwrap())),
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
        let look = self.looks.look(&holding);
        let choice = Box::leak(Box::new(Choice {
            looks: self.looks,
            holding: holding.clone(),
            numbers: look.numbers(),
            look,
        }));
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
        let all = all.flat_map(|look| look.shaders()).flatten();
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

impl Choice {
    /// Of a look that comes from no file.
    #[cfg(test)]
    pub fn of(look: Look) -> &'static Self {
        Box::leak(Box::new(Self {
            looks: Settings::of("").looks,
            holding: vec![],
            numbers: look.numbers(),
            look,
        }))
    }

    /// Whether a window goes slowly from this one to another. Not after another file has been read, nor to or from what
    /// DWM draws.
    pub fn leads_to(&self, other: &Self) -> bool {
        std::ptr::eq(self.looks, other.looks) && self.look.plain == other.look.plain
    }

    /// How a setting goes from here to there, whose value is another one there.
    pub fn change(&self, to: &Self, setting: &str) -> Change {
        self.looks.change(&self.holding, &to.holding, setting)
    }

    /// Whether the value of a setting is another one there.
    pub fn differs(&self, to: &Self, setting: &Setting) -> bool {
        let has_other_file = setting.name == "shader" && self.look.shader != to.look.shader;
        has_other_file || !(setting.is_same)(&self.numbers, &to.numbers)
    }

    /// The file that draws how a window goes from here to there, and how it does: as the first setting that changes with
    /// one.
    pub fn own(&self, to: &Self) -> Option<(&'static Path, Change)> {
        let mut all = SETTINGS.iter().filter(|s| self.differs(to, s));
        all.find_map(|setting| {
            let change = self.change(to, setting.name);
            let mut files = self.looks.changes();
            let file = files.find(|file| change.style == Style::Own(file.into()))?;
            (change.time() > 0.0).then_some((file, change))
        })
    }

    /// The one that the picture of a window goes through.
    pub fn file(&'static self) -> Option<&'static Path> {
        self.look.shader.as_deref()
    }
}

/// There is only one for each.
impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Looks {
    /// The first ones of `rules` are built in, so many.
    fn new(args: &Args, rules: Vec<Rule>, built_in: usize) -> Self {
        let mut all = args.shaders.iter().rev();
        let shader = all.find(|(program, _)| program.is_none());
        let start = Look {
            plain: args.plain,
            xray: args.xray,
            shader: shader.map(|(_, file)| file.clone()),
            ..LOOK.clone()
        };
        let mut parts = vec![start.clone()];
        for rule in &rules {
            if rule.when.is_some() {
                let mut look = parts[0].clone();
                rule.set(&mut look);
                parts.push(look);
            } else {
                // Nothing is left of what it says otherwise.
                parts.iter_mut().for_each(|look| rule.set(look));
            }
        }
        if parts.iter().all(|look| look.plain) {
            parts.clear();
        }
        let whens = || rules.iter().filter_map(|rule| rule.when.as_ref());
        Self {
            needs_exe: whens().count() > built_in,
            needs_title: whens().any(Condition::needs_title),
            start,
            rules,
            parts,
        }
    }

    /// Whether each of the rules is for such a window.
    fn holding(&self, facts: &Facts) -> Vec<bool> {
        let holds = |rule: &Rule| rule.when.as_ref().is_none_or(|when| when.holds(facts));
        self.rules.iter().map(holds).collect()
    }

    fn look(&self, holding: &[bool]) -> Look {
        let mut look = self.start.clone();
        for (rule, _) in self.rules.iter().zip(holding).filter(|(_, holds)| **holds) {
            rule.set(&mut look);
        }
        look
    }

    /// The files that draw how windows go from one look to another.
    fn changes(&'static self) -> impl Iterator<Item = &'static Path> {
        let all = self.rules.iter().flat_map(|rule| &rule.said);
        all.filter_map(|said| match &said.what {
            How::Style(Style::Own(file)) => Some(file.as_path()),
            _ => None,
        })
    }

    /// How a setting changes when other rules hold than before.
    fn change(&self, before: &[bool], now: &[bool], setting: &str) -> Change {
        // The rule that its value comes from.
        let from = |holding: &[bool]| {
            let mut all = self.rules.iter().zip(holding);
            all.rposition(|(rule, holds)| *holds && rule.what.contains_key(setting))
        };
        let new = from(now).filter(|&i| !before[i]);
        let begins = new.is_some();
        // If that held before, it is one after it that has ended.
        let cause = new.or(from(before));
        let all =
            self.rules.iter().enumerate().filter(|(i, rule)| {
                Some(*i) == cause || (before[*i] || now[*i]) && rule.is_general()
            });
        changed(all.flat_map(|(i, rule)| {
            // One that holds all the time goes by the one that brings the change.
            let begins = if before[i] == now[i] { begins } else { now[i] };
            rule.said(setting, begins)
        }))
    }
}

/// How a setting changes after all that is said about it.
fn changed<'a>(all: impl Iterator<Item = &'a Said>) -> Change {
    let mut change = CHANGE;
    let mut at_once = false;
    for said in all {
        match &said.what {
            How::Style(Style::None) => at_once = true,
            How::Style(style) => (change.style, at_once) = (style.clone(), false),
            How::Time(time) => {
                change.time = *time;
                if !said.by_all {
                    change.curve.time = None;
                    // Whoever says how long something takes wants to see it.
                    at_once &= *time == 0.0;
                }
            }
            How::Curve(curve) => {
                change.curve = curve.clone();
                at_once &= said.by_all;
            }
        }
    }
    if at_once {
        change.style = Style::None;
    }
    change
}

impl Rule {
    /// Tries all of `what`, for nobody can be told later that it is wrong.
    fn new(when: Option<Condition>, what: DeTable<'static>, folder: &Path) -> Result<Self, Wrong> {
        let set = set_all(&mut LOOK.clone(), folder, in_order(&what));
        let (_, said) = both(set, transitions(&what, folder))?;
        Ok(Self {
            when,
            what,
            folder: folder.into(),
            shader: None,
            said,
        })
    }

    /// From one [[rule]].
    fn read(entry: &Value<'static>, folder: &Path) -> Result<Self, Wrong> {
        let wrong = |what: &str| (entry.span().start, what.to_string());
        let table = entry.get_ref().as_table();
        let mut what = table
            .ok_or_else(|| wrong("this has to begin with [[rule]]"))?
            .clone();
        let when = what.remove("match").ok_or_else(|| {
            wrong(
                r#"below [[rule]] there has to be a match, such as match = { exe = "notepad.exe" }"#,
            )
        })?;
        let (when, rule) = both(Condition::read(&when), Self::new(None, what, folder))?;
        Ok(Self {
            when: Some(when),
            ..rule
        })
    }

    /// For the shader of one program that an argument names.
    fn of_program(program: &str, file: &Path) -> Result<Self, Wrong> {
        let table = |key: &'static str, value: &str| {
            let value = DeValue::String(value.to_string().into());
            let entry = (Spanned::new(0..0, key.into()), Spanned::new(0..0, value));
            DeTable::from_iter([entry])
        };
        let program = DeValue::Table(table("exe", program));
        let when = Condition::read(&Spanned::new(0..0, program))?;
        Ok(Self {
            shader: Some(file.into()),
            ..Self::new(Some(when), table("shader", ""), Path::new(""))?
        })
    }

    /// What it says about how a setting changes, when it begins or when it ends.
    fn said<'a>(&'a self, setting: &'a str, begins: bool) -> impl Iterator<Item = &'a Said> {
        self.said.iter().filter(move |said| {
            said.setting.is_none_or(|s| s == setting) && said.begins.is_none_or(|b| b == begins)
        })
    }

    /// Whether its `transition` is for whatever changes in the windows that it is for, and not only for what it changes
    /// itself. That is so if it changes nothing: it has no setting for that, or always holds for a window.
    fn is_general(&self) -> bool {
        let changes = |name: &str| self.what.contains_key(name);
        let is_there = self.when.as_ref().is_none_or(|when| !when.can_change());
        is_there || !drawn().any(changes) && !changes("plain")
    }

    fn set(&self, look: &mut Look) {
        let _ = set_all(look, &self.folder, in_order(&self.what)); // See `new`.
        if self.shader.is_some() {
            look.shader = self.shader.clone();
        }
    }
}

/// Another place in the file is no difference, nor is what stands beside it.
impl PartialEq for Rule {
    fn eq(&self, other: &Self) -> bool {
        (&self.when, &self.folder, &self.shader) == (&other.when, &other.folder, &other.shader)
            && are_same(&self.what, &other.what)
    }
}

fn are_same(a: &DeTable, b: &DeTable) -> bool {
    let has_it = |(key, value): (&Key, &Value)| {
        let other = b.get(key.get_ref().as_ref());
        other.is_some_and(|other| is_same(value, other))
    };
    a.len() == b.len() && a.iter().all(has_it)
}

fn is_same(a: &Value, b: &Value) -> bool {
    match (a.get_ref(), b.get_ref()) {
        (DeValue::Table(a), DeValue::Table(b)) => are_same(a, b),
        (DeValue::Array(a), DeValue::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| is_same(a, b))
        }
        (DeValue::Integer(a), DeValue::Integer(b)) => {
            (a.as_str(), a.radix()) == (b.as_str(), b.radix())
        }
        (DeValue::Float(a), DeValue::Float(b)) => a.as_str() == b.as_str(),
        (DeValue::Boolean(a), DeValue::Boolean(b)) => a == b,
        (DeValue::String(a), DeValue::String(b)) => a == b,
        _ => false,
    }
}

/// The one that nobody has to name. No test may ever read it.
fn own_file(args: &Args) -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA").filter(|_| args.only_pid.is_none())?;
    Some(Path::new(&folder).join("desktop-stage").join("config.toml"))
}

/// Without a file.
fn built_in(args: &Args) -> Looks {
    parse("", Path::new(""), args).expect("nothing that could be wrong")
}

fn read(file: &Path, args: &Args) -> Result<Looks, String> {
    let name = file.display();
    let text = std::fs::read(file).map_err(|e| format!("{name}: {e}"))?;
    let text = String::from_utf8(text);
    let text = text.map_err(|_| format!("{name} has to be saved as UTF-8"))?;
    let folder = file.parent().unwrap_or(Path::new(""));
    parse(&text, folder, args).map_err(|wrong| format!("{name}, {}", tell(&text, wrong)))
}

fn tell(text: &str, (at, what): Wrong) -> String {
    let number = text.bytes().take(at).filter(|b| *b == b'\n').count();
    let line = text.lines().nth(number).unwrap_or_default();
    format!("line {}: {what}\n    {}", number + 1, line.trim())
}

/// Files are looked for from `folder` on.
fn parse(text: &str, folder: &Path, args: &Args) -> Result<Looks, Wrong> {
    // Some kilobytes for each time that the user saves it.
    let (look, own) = read_rules(Box::leak(text.into()), folder)?;
    let (_, mut rules) = read_rules(RULES, Path::new(""))?;
    let built_in = rules.len();
    rules.extend(look);
    for (program, file) in &args.shaders {
        if let Some(program) = program {
            rules.push(Rule::of_program(program, file)?);
        }
    }
    rules.extend(own);
    Ok(Looks::new(args, rules, built_in))
}

/// [look], if there is one, and every [[rule]].
fn read_rules(text: &'static str, folder: &Path) -> Result<(Option<Rule>, Vec<Rule>), Wrong> {
    let file = DeTable::parse(text).map_err(|e| {
        let at = e.span().map_or(0, |span| span.start);
        let what = match e.message() {
            what if what.contains("escape") || what.contains("unicode") => {
                r"write / instead of \ in the name of a file"
            }
            what => what,
        };
        (at, what.to_string())
    })?;
    let (mut look, mut entries) = (None, [].iter());
    for (key, value) in in_order(file.get_ref()) {
        let what = match (key.get_ref().as_ref(), value.get_ref()) {
            ("look", DeValue::Table(table)) => {
                look = Some(Rule::new(None, table.clone(), folder)?);
                continue;
            }
            ("rule", DeValue::Array(array)) => {
                entries = array.iter();
                continue;
            }
            ("look", _) => "this has to begin with [look]".into(),
            ("rule", _) => "this has to begin with [[rule]]".into(),
            ("app", _) => {
                r#"[[app]] is now [[rule]], and its exe is in match = { exe = "notepad.exe" }"#
                    .into()
            }
            (name, DeValue::Table(_) | DeValue::Array(_)) => format!("there is no [{name}]"),
            (name, _) => format!("{name} has to be somewhere below [look]"),
        };
        return Err((key.span().start, what));
    }
    let rules = entries.map(|entry| Rule::read(entry, folder));
    Ok((look, rules.collect::<Result<_, _>>()?))
}

type Entry<'t, 'a> = (&'t Key<'a>, &'t Value<'a>);

/// As they are in the file.
fn in_order<'t, 'a>(table: &'t DeTable<'a>) -> Vec<Entry<'t, 'a>> {
    let mut all: Vec<_> = table.iter().collect();
    all.sort_by_key(|(key, _)| key.span().start);
    all
}

/// Those that `first` names come before all others, wherever they are. Of several mistakes, the first one in the file is told.
fn each(
    mut entries: Vec<Entry>,
    first: &[&str],
    mut set: impl FnMut(&Key, &Value) -> Result<(), Wrong>,
) -> Result<(), Wrong> {
    let place = |key: &Key| first.iter().position(|name| *name == key.get_ref());
    entries.sort_by_key(|(key, _)| place(key).unwrap_or(first.len()));
    let mut wrong: Vec<Wrong> = vec![];
    for (key, value) in entries {
        wrong.extend(set(key, value).err());
    }
    wrong.into_iter().min().map_or(Ok(()), Err)
}

/// Or the first mistake of both.
fn both<A, B>(a: Result<A, Wrong>, b: Result<B, Wrong>) -> Result<(A, B), Wrong> {
    match (a, b) {
        (Ok(a), Ok(b)) => Ok((a, b)),
        (Err(a), Err(b)) => Err(a.min(b)),
        (Err(wrong), _) | (_, Err(wrong)) => Err(wrong),
    }
}

fn set_all(look: &mut Look, folder: &Path, entries: Vec<Entry>) -> Result<(), Wrong> {
    // These are for all animations, and any of them can differ from that.
    each(entries, &["animation", "curve"], |key, value| {
        set(look, folder, key, value)
    })
}

/// The limits are far beyond what looks good. They keep one number from bringing everything to a stop.
fn set(look: &mut Look, folder: &Path, key: &Key, value: &Value) -> Result<(), Wrong> {
    let name = key.get_ref().as_ref();
    let done = match name {
        "plain" => switch(value).map(|v| look.plain = v),
        "radius" => four(value, |v| number(v, 0.0, 100.0)).map(|v| look.radius = v),
        "corner" => four(value, corner).map(|v| look.corner = v),
        "border" => number(value, 0.0, 20.0).map(|v| look.border = v),
        "border_color" => colors(value).map(|v| look.border_color = v),
        "shadow" => switch(value).map(|v| look.shadow = v),
        "shadow_size" => number(value, 0.0, 50.0).map(|v| look.shadow_size = v),
        "shadow_y" => number(value, 0.0, 50.0).map(|v| look.shadow_y = v),
        "shadow_opacity" => number(value, 0.0, 1.0).map(|v| look.shadow_opacity = v),
        "opacity" => number(value, 0.0, 1.0).map(|v| look.opacity = v),
        "xray" => switch(value).map(|v| look.xray = v),
        "blur" => number(value, 0.0, 100.0).map(|v| look.blur = v),
        "blur_saturation" => number(value, 0.0, 2.0).map(|v| look.blur_saturation = v),
        "saturation" => number(value, 0.0, 1.0).map(|v| look.saturation = v),
        "animation" => number(value, 0.0, 10.0).map(|v| {
            for change in look.changes() {
                change.time = v;
            }
        }),
        "curve" => curve(value).map(|v| {
            for change in look.changes() {
                change.curve = v.clone();
            }
        }),
        "open" | "close" | "move" | "resize" | "focus" => {
            return animation(look, folder, name, value);
        }
        "transition" => return Ok(()), // `transitions` reads it.
        "shader" => shader(value).map(|(file, mixture)| {
            look.shader = file.map(|file| folder.join(file));
            look.mixture = mixture;
        }),
        "border_active" | "border_inactive" | "inactive_saturation" => {
            let (new, focused) = match name {
                "border_active" => ("border_color", true),
                "border_inactive" => ("border_color", false),
                _ => ("saturation", false),
            };
            let rule = format!("[[rule]] with match = {{ focused = {focused} }}");
            let what = format!("{name} is now {new}, below a {rule}");
            return Err((key.span().start, what));
        }
        "match" => return Err((key.span().start, "match has to be below [[rule]]".into())),
        "exe" => {
            let what = r#"exe has to be in the match of a [[rule]], such as match = { exe = "notepad.exe" }"#;
            return Err((key.span().start, what.into()));
        }
        _ => return Err((key.span().start, format!("there is no setting {name}"))),
    };
    done.map_err(|wanted| (value.span().start, format!("{name} has to be {wanted}")))
}

pub fn number(value: &Value, from: f32, to: f32) -> Result<f32, String> {
    let number = match value.get_ref() {
        DeValue::Integer(v) => i64::from_str_radix(v.as_str(), v.radix())
            .ok()
            .map(|v| v as f32),
        DeValue::Float(v) => v.as_str().parse().ok(),
        _ => None,
    };
    // Neither is anything that is no number.
    let number = number.filter(|v| (from..=to).contains(v));
    number.ok_or_else(|| format!("a number from {from} to {to}"))
}

/// One for all corners, or one for each.
fn four<T: Clone>(
    value: &Value,
    of: impl Fn(&Value) -> Result<T, String>,
) -> Result<[T; 4], String> {
    let all = match value.get_ref().as_array() {
        Some(all) => all.iter().map(&of).collect::<Result<Vec<_>, _>>(),
        None => of(value).map(|v| vec![v; 4]),
    };
    let wrong = "one for all corners, or four: upper left, upper right, lower right and lower left";
    all.map_err(|wanted| format!("{wanted}, or four of these"))?
        .try_into()
        .map_err(|_| wrong.to_string())
}

/// One of the names that web pages have for them, the n of any superellipse, or a curve of the user's own.
fn corner(value: &Value) -> Result<Corner, String> {
    let found = match value.get_ref().as_str() {
        Some("round") => Some(2.0),
        Some("squircle") => Some(4.0),
        Some("square") => Some(f32::INFINITY),
        Some("bevel") => Some(1.0),
        Some("scoop") => Some(0.5),
        Some("notch") => Some(0.0),
        Some(path) if path.trim_start().starts_with(['M', 'm']) => {
            return Ok(Corner::Drawn(path::corner(path)?.leak()));
        }
        _ => number(value, 0.0, 20.0).ok(),
    };
    let wanted = r#""round", "squircle", "square", "bevel", "scoop", "notch", a number from 0 to 20 or a path"#;
    found.map(Corner::Power).ok_or(wanted.into())
}

/// What one of the animations looks like, and with a table also how long it takes, and more.
fn animation(look: &mut Look, folder: &Path, name: &str, value: &Value) -> Result<(), Wrong> {
    let wrong = |value: &Value, what: String| (value.span().start, what);
    let DeValue::Table(table) = value.get_ref() else {
        let done = style(look, folder, name, value);
        return done.map_err(|wanted| {
            let more = r#"or more in {}, such as { time = 0.4 }"#;
            wrong(value, format!("{name} has to be {wanted}, {more}"))
        });
    };
    // The numbers are changes of what a style begins with, and a time is one of a curve for all.
    let first = ["style", "curve"];
    each(in_order(table), &first, |key, value| {
        let part = key.get_ref().as_ref();
        let far = match name {
            "open" => Some(&mut look.opening),
            "close" => Some(&mut look.closing),
            _ => None,
        };
        let done = match (part, far) {
            ("style", _) => style(look, folder, name, value),
            ("curve", _) => curve(value).map(|v| look.named(name).curve = v),
            ("time", _) => time(table, value).map(|v| {
                let change = look.named(name);
                (change.time, change.curve.time) = (v, None);
            }),
            ("size", Some(far)) => number(value, 0.0, 10.0).map(|v| far.size = v),
            ("x", Some(far)) => number(value, -10_000.0, 10_000.0).map(|v| far.away[0] = v),
            ("y", Some(far)) => number(value, -10_000.0, 10_000.0).map(|v| far.away[1] = v),
            ("opacity", Some(far)) => number(value, 0.0, 1.0).map(|v| far.opacity = v),
            ("snapshot", _) if name == "resize" => switch(value).map(|v| look.snapshot = v),
            _ => return Err((key.span().start, format!("there is no {part} for {name}"))),
        };
        done.map_err(|wanted| wrong(value, format!("{name}.{part} has to be {wanted}")))
    })
}

/// What stands behind `time` in the table of an animation.
fn time(table: &DeTable, value: &Value) -> Result<f32, String> {
    let has_spring = table.get("curve").is_some_and(|v| v.get_ref().is_table());
    if has_spring {
        return Err("left out, for a spring takes the time that it needs".into());
    }
    number(value, 0.0, 10.0)
}

/// Everything that can go slowly from one look to another.
fn drawn() -> impl Iterator<Item = &'static str> {
    SETTINGS.iter().map(|s| s.name)
}

/// All that `table` says about how windows go from one look to another, what is more general first.
fn transitions(table: &DeTable, folder: &Path) -> Result<Vec<Said>, Wrong> {
    let mut all = vec![];
    each(in_order(table), &["animation", "curve"], |key, value| {
        let what = match key.get_ref().as_ref() {
            // If they are wrong, `set` says so.
            "animation" => number(value, 0.0, 10.0).ok().map(How::Time),
            "curve" => curve(value).ok().map(How::Curve),
            "transition" => return transition(&mut all, folder, "transition", (None, None), value),
            _ => None,
        };
        all.extend(what.map(|what| Said {
            setting: None,
            begins: None,
            by_all: true,
            what,
        }));
        Ok(())
    })?;
    Ok(all)
}

/// The same of `transition`, or of one of the tables in it: that for one setting, or that for rules that begin or end.
fn transition(
    all: &mut Vec<Said>,
    folder: &Path,
    name: &str,
    (setting, begins): (Option<&'static str>, Option<bool>),
    value: &Value,
) -> Result<(), Wrong> {
    let said = |what| Said {
        setting,
        begins,
        by_all: false,
        what,
    };
    let wrong = |value: &Value, what: String| (value.span().start, what);
    let style = |value: &Value| match value.get_ref().as_str() {
        Some("none") => Some(Style::None),
        Some("fade") => Some(Style::BuiltIn),
        Some(file) if is_file(file) => Some(Style::Own(folder.join(file))),
        _ => None,
    };
    let DeValue::Table(table) = value.get_ref() else {
        let time = number(value, 0.0, 10.0).ok().map(How::Time);
        let (what, wanted) = match setting {
            Some(_) => {
                let none = style(value).filter(|style| *style == Style::None);
                let wanted = r#"a number from 0 to 10, "none""#;
                (time.or(none.map(How::Style)), wanted)
            }
            None => (
                time.or(style(value).map(How::Style)),
                r#""fade", "none", a file, such as "transition.hlsl", a number from 0 to 10"#,
            ),
        };
        let what = what.ok_or_else(|| {
            let more = r#"or more in {}, such as { time = 0.4 }"#;
            wrong(value, format!("{name} has to be {wanted}, {more}"))
        })?;
        all.push(said(what));
        return Ok(());
    };
    // A time is one of a curve for all, "none" wins over both, and what is only for some counts more than all of these.
    let mut first = vec!["curve", "time", "style"];
    first.extend(drawn().chain(["in", "out"]));
    each(in_order(table), &first, |key, value| {
        let part = key.get_ref().as_ref();
        let of = match part {
            _ if setting.is_some() => None,
            "in" | "out" if begins.is_none() => Some((None, Some(part == "in"))),
            _ => drawn().find(|s| *s == part).map(|s| (Some(s), begins)),
        };
        let name_of_part = format!("{name}.{part}");
        if let Some(of) = of {
            return transition(all, folder, &name_of_part, of, value);
        }
        let what = match part {
            "style" if setting.is_none() => {
                let wanted = r#""fade", "none" or a file, such as "transition.hlsl""#;
                style(value).map(How::Style).ok_or(wanted.into())
            }
            "curve" => curve(value).map(How::Curve),
            "time" => time(table, value).map(How::Time),
            _ => return Err((key.span().start, format!("there is no {part} for {name}"))),
        };
        let what =
            what.map_err(|wanted| wrong(value, format!("{name_of_part} has to be {wanted}")))?;
        all.push(said(what));
        Ok(())
    })
}

/// By its name, which ends as those of such files do.
fn is_file(name: &str) -> bool {
    name.to_lowercase().ends_with(".hlsl")
}

/// One of the names for this animation, or a file of the user's own, whose name ends as those of such files do.
fn style(look: &mut Look, folder: &Path, name: &str, value: &Value) -> Result<(), String> {
    const FARS: [(&str, Far); 3] = [
        ("zoom", look::ZOOM),
        ("fade", look::FADE),
        ("slide", look::SLIDE),
    ];
    let text = value.get_ref().as_str().unwrap_or_default();
    let is_file = is_file(text);
    let far = FARS.iter().find(|(style, _)| *style == text);
    let far = far.map(|(_, far)| (Style::BuiltIn, *far));
    let far = far.or(is_file.then(|| (Style::Own(folder.join(text)), look::THERE)));
    let style = match (name, text) {
        (_, "none") => Style::None,
        ("move", "glide") | ("focus", "fade") => Style::BuiltIn,
        ("resize", "crop" | "stretch") => {
            look.stretch = text == "stretch";
            Style::BuiltIn
        }
        ("open" | "close", _) if let Some((style, far)) = far => {
            match name {
                "open" => look.opening = far,
                _ => look.closing = far,
            }
            style
        }
        ("move" | "resize" | "focus", file) if is_file => {
            look.stretch &= name != "resize";
            Style::Own(folder.join(file))
        }
        _ => {
            return Err(match name {
                "open" | "close" => {
                    r#""zoom", "fade", "slide", "none" or a file, such as "open.hlsl""#
                }
                "move" => r#""glide", "none" or a file, such as "move.hlsl""#,
                "resize" => r#""crop", "stretch", "none" or a file, such as "resize.hlsl""#,
                _ => r#""fade", "none" or a file, such as "focus.hlsl""#,
            }
            .into());
        }
    };
    look.named(name).style = style;
    Ok(())
}

fn switch(value: &Value) -> Result<bool, String> {
    let on = value.get_ref().as_bool();
    on.ok_or("true or false".into())
}

/// A file, or how the colours are mixed: by a name or by numbers. Whichever it is, there is nothing of the other. With
/// "", there is nothing of both where all others have one.
fn shader(value: &Value) -> Result<(Option<String>, Mixture), String> {
    match value.get_ref() {
        DeValue::Array(_) => return Ok((None, Mixture::read(value)?)),
        DeValue::String(name) if name.is_empty() => return Ok((None, Mixture::SAME)),
        DeValue::String(name) if is_file(name) => {
            return Ok((Some(name.to_string()), Mixture::SAME));
        }
        DeValue::String(name) if let Some(mixture) = Mixture::named(name) => {
            return Ok((None, mixture));
        }
        _ => {}
    }
    let names = Mixture::NAMES.map(|name| format!("{name:?}")).join(", ");
    let others =
        r#"numbers, such as [1.0, 0.92, 0.8], a file, such as "mine.hlsl", or "" for none"#;
    Err(format!("{names}, {others}"))
}

/// A name, the numbers that cubic-bezier() has on web pages, a spring, or a curve that the user has drawn.
fn curve(value: &Value) -> Result<Curve, String> {
    let found = match value.get_ref() {
        DeValue::String(path) if path.trim_start().starts_with(['M', 'm']) => {
            return Ok(Curve::drawn(path)?);
        }
        DeValue::String(name) => Curve::named(name),
        DeValue::Array(all) => {
            // Time never goes back.
            let limit = |i: usize| {
                if i.is_multiple_of(2) {
                    (0.0, 1.0)
                } else {
                    (-10.0, 10.0)
                }
            };
            let all = all.iter().enumerate();
            let all = all.map(|(i, v)| number(v, limit(i).0, limit(i).1).ok());
            let all: Option<Vec<f32>> = all.collect();
            let all = all.and_then(|all| all.try_into().ok());
            all.map(Curve::bezier)
        }
        DeValue::Table(table) => {
            let has = |name: &str, from: f32, to: f32| {
                table.get(name).map(|value| number(value, from, to).ok())
            };
            let stiffness = has("stiffness", 1.0, 100_000.0).flatten();
            let damping = has("damping", 0.1, 10.0).unwrap_or(Some(1.0));
            let count = 1 + table.contains_key("damping") as usize;
            stiffness
                .zip(damping)
                .filter(|_| table.len() == count)
                .map(|(stiffness, damping)| Curve::spring(damping, stiffness))
        }
        _ => None,
    };
    let wanted = r#""smooth", "linear", "ease", "ease-in", "ease-out", "ease-in-out", "overshoot", "bounce", "spring", four numbers, such as [0.17, 0.0, 0.11, 1.0], a spring, such as { stiffness = 800, damping = 1 }, or a path"#;
    found.ok_or(wanted.into())
}

fn colors(value: &Value) -> Result<[Color; 2], String> {
    let all: Option<Vec<Color>> = match value.get_ref().as_array() {
        Some(all) => all.iter().map(color).collect(),
        None => color(value).map(|color| vec![color; 2]),
    };
    let all = all.and_then(|all| all.try_into().ok());
    all.ok_or(r##"a colour, such as "#ffffff25", or two, for the top and the bottom"##.into())
}

/// Like #ff8000, or with an opacity #ff800080.
fn color(value: &Value) -> Option<Color> {
    let digits = value.get_ref().as_str()?.strip_prefix('#')?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        8 => Some(number.to_be_bytes()),
        6 => Some((number << 8 | 0xff).to_be_bytes()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Looks, Wrong> {
        super::parse(text, Path::new("c:/of"), &Args::default())
    }

    /// Every setting there is.
    const ALL: &str = r##"
        [look]
        plain = true
        radius = 20
        corner = 2
        border = 2.5
        border_color = ["#010203", "#04050607"]
        shadow = false
        shadow_size = 1
        shadow_y = 2
        shadow_opacity = 0.3
        opacity = 1
        xray = true
        blur = 0
        blur_saturation = 1.5
        saturation = 0.25
        animation = 0
        curve = [0, 0.25, 0.5, 1]
        open = "fade"
        close = { size = 0.5, x = -20, y = 1, opacity = 0.25, time = 0.5 }
        move = "none"
        resize = { style = "stretch", snapshot = false }
        focus = { curve = "linear" }
        transition = "none"
        shader = "some/a.hlsl"
    "##;

    /// That of a window for which no rule is built in.
    fn facts() -> Facts {
        Facts {
            focused: true,
            dark: true,
            ..Facts::default()
        }
    }

    fn look(looks: &Looks, facts: &Facts) -> Look {
        looks.look(&looks.holding(facts))
    }

    /// Of a program that there are no rules for.
    fn for_all(text: &str) -> Look {
        look(&parse(text).unwrap(), &facts())
    }

    fn of_program(looks: &Looks, exe: &str) -> Look {
        let exe = exe.into();
        look(looks, &Facts { exe, ..facts() })
    }

    #[test]
    fn a_file_changes_what_it_names() {
        assert_eq!(for_all(""), LOOK);
        assert_eq!(for_all("\u{feff}# Nothing.\r\n[look]\r\n"), LOOK);
        let change = look::Change {
            style: Style::BuiltIn,
            time: 0.0,
            curve: Curve::bezier([0.0, 0.25, 0.5, 1.0]),
        };
        let wanted = Look {
            plain: true,
            radius: [20.0; 4],
            corner: [Corner::Power(2.0); 4],
            border: 2.5,
            border_color: [[1, 2, 3, 255], [4, 5, 6, 7]],
            shadow: false,
            shadow_size: 1.0,
            shadow_y: 2.0,
            shadow_opacity: 0.3,
            opacity: 1.0,
            xray: true,
            blur: 0.0,
            blur_saturation: 1.5,
            saturation: 0.25,
            focus: look::Change {
                curve: Curve::named("linear").unwrap(),
                ..change.clone()
            },
            open: change.clone(),
            opening: look::FADE,
            close: look::Change {
                time: 0.5,
                ..change.clone()
            },
            closing: Far {
                size: 0.5,
                away: [-20.0, 1.0],
                opacity: 0.25,
            },
            shift: look::Change {
                style: Style::None,
                ..change.clone()
            },
            resize: change,
            stretch: true,
            snapshot: false,
            shader: Some("c:/of/some/a.hlsl".into()),
            mixture: Mixture::SAME,
        };
        assert_eq!(for_all(ALL), wanted);
        let one = for_all("[look]\nborder_color = '#01020304'");
        assert_eq!(one.border_color, [[1, 2, 3, 4]; 2]);
    }

    /// Dark or not, with the focus or not.
    const CASES: [(bool, bool); 4] = [(true, true), (true, false), (false, true), (false, false)];

    /// The looks of windows of a program that there are no rules for, at noon.
    fn of_all_cases(looks: &Looks) -> [Look; 4] {
        CASES.map(|(dark, focused)| {
            let facts = Facts {
                dark,
                focused,
                hour: 12,
                ..Facts::default()
            };
            look(looks, &facts)
        })
    }

    #[test]
    fn without_a_file_windows_look_as_their_frame_and_the_focus_say() {
        let looks = built_in(&Args::default());
        // The program need not be known for that.
        assert!(!looks.needs_exe && !looks.needs_title);
        let all = of_all_cases(&looks);
        assert_eq!(all[0], LOOK);
        let (white, black) = (|a| [255, 255, 255, a], |a| [0, 0, 0, a]);
        for (look, (border_color, opacity, saturation, shadow_size, shadow_y)) in all.iter().zip([
            ([white(0x25), white(0x0e)], 0.92, 1.0, 11.3, 3.3),
            ([white(0x17), white(0x05)], 0.92, 0.5, 5.7, 1.7),
            ([black(0x33), black(0x1a)], 0.95, 1.0, 11.3, 3.3),
            ([black(0x14), black(0x08)], 0.95, 0.5, 5.7, 1.7),
        ]) {
            let wanted = Look {
                border_color,
                opacity,
                saturation,
                shadow_size,
                shadow_y,
                ..LOOK.clone()
            };
            assert_eq!(*look, wanted);
        }
    }

    #[test]
    fn a_file_counts_more_than_what_is_built_in() {
        let text = "[look]\nopacity = 0.5\nborder_color = '#ff0000'\nshadow_size = 9\n\
                    [[rule]]\nmatch.focused = false\nshadow_size = 3";
        let all = of_all_cases(&parse(text).unwrap());
        assert!(all.iter().all(|look| look.opacity == 0.5));
        assert!(
            all.iter()
                .all(|look| look.border_color == [[255, 0, 0, 255]; 2])
        );
        assert_eq!(all.each_ref().map(|l| l.shadow_size), [9.0, 3.0, 9.0, 3.0]);
        // What it does not name is as before.
        assert_eq!(all.map(|look| look.saturation), [1.0, 0.5, 1.0, 0.5]);
    }

    #[test]
    fn a_corner_has_a_name_or_a_number() {
        for (text, wanted) in [
            ("'round'", 2.0),
            ("'squircle'", 4.0),
            ("'square'", f32::INFINITY),
            ("'bevel'", 1.0),
            ("'scoop'", 0.5),
            ("'notch'", 0.0),
            ("0", 0.0),
            ("2.618", 2.618),
            ("20", 20.0),
        ] {
            let look = for_all(&format!("[look]\ncorner = {text}"));
            assert_eq!(look.corner, [wanted; 4].map(Corner::Power));
        }
        let look = for_all("[look]\ncorner = ['round', 0.5, 'square', 3]\nradius = [1, 2.5, 0, 4]");
        let wanted = [2.0, 0.5, f32::INFINITY, 3.0].map(Corner::Power);
        assert_eq!(look.corner, wanted);
        assert_eq!(look.radius, [1.0, 2.5, 0.0, 4.0]);
        let look = for_all("[look]\ncorner = ['M0,2 L1,1 2,0', 1, 1, ' m 0 4 h 4 v -4']");
        let [line, _, _, notch] = look.corner;
        assert_eq!(line, Corner::Drawn(&[[0.0, 1.0], [0.5, 0.5], [1.0, 0.0]]));
        assert_eq!(notch, Corner::Drawn(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]));
    }

    #[test]
    fn a_shader_has_a_name_or_numbers_or_is_a_file() {
        let of = |text: &str| {
            let look = for_all(&format!("[look]\nshader = {text}"));
            (look.shader, look.mixture)
        };
        for name in Mixture::NAMES {
            let mixture = Mixture::named(name).unwrap();
            assert_eq!(of(&format!("'{name}'")), (None, mixture));
        }
        let mixture = Mixture([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.92, 0.0, 0.0],
            [0.0, 0.0, 0.8, 0.0],
        ]);
        assert_eq!(of("[1, 0.92, 0.8]"), (None, mixture));
        let rows = "[[1, 0, 0], [0, 0.92, 0, 0], [0, 0, 0.8]]";
        assert_eq!(of(rows), (None, mixture));
        assert_eq!(of("''"), (None, Mixture::SAME));
        // As for the animations, a file is what ends like one.
        for file in ["warm.hlsl", "own/Mine.HLSL"] {
            let wanted = Some(Path::new("c:/of").join(file));
            assert_eq!(of(&format!("'{file}'")), (wanted, Mixture::SAME));
        }
    }

    #[test]
    fn a_file_and_colours_take_the_place_of_each_other() {
        let of = |first: &str, second: &str| {
            let look = for_all(&format!(
                "[look]\nshader = {first}\n[[rule]]\nmatch.focused = true\nshader = {second}"
            ));
            (look.shader, look.mixture)
        };
        let warm = Mixture::named("warm").unwrap();
        let file: PathBuf = "c:/of/a.hlsl".into();
        assert_eq!(of("'a.hlsl'", "'warm'"), (None, warm));
        assert_eq!(of("'warm'", "'a.hlsl'"), (Some(file), Mixture::SAME));
        for first in ["'warm'", "'a.hlsl'"] {
            assert_eq!(of(first, "''"), (None, Mixture::SAME));
        }
    }

    #[test]
    fn an_animation_has_a_name_or_a_file() {
        let own = |file: &str| Style::Own(file.into());
        for (text, wanted, stretch) in [
            ("crop", Style::BuiltIn, false),
            ("stretch", Style::BuiltIn, true),
            ("none", Style::None, false),
            ("own/Mine.HLSL", own("c:/of/own/Mine.HLSL"), false),
            ("d:/mine.hlsl", own("d:/mine.hlsl"), false),
        ] {
            for text in [format!("'{text}'"), format!("{{ style = '{text}' }}")] {
                let look = for_all(&format!("[look]\nresize = {text}"));
                assert_eq!((look.resize.style, look.stretch), (wanted.clone(), stretch));
            }
        }
        for (name, far) in [
            ("zoom", look::ZOOM),
            ("fade", look::FADE),
            ("slide", look::SLIDE),
        ] {
            let look = for_all(&format!("[look]\nopen = '{name}'\nclose = '{name}'"));
            assert_eq!((look.opening, look.closing), (far, far));
            assert_eq!((&look.open, &look.close), (&LOOK.open, &LOOK.close));
        }
        // A file does all of it, but for what is said beside it.
        let look = for_all(
            "[look]\nopen = 'a.hlsl'\nclose = { y = 9, style = 'b.hlsl' }\nmove.style = 'c.hlsl'",
        );
        assert_eq!(look.open.style, own("c:/of/a.hlsl"));
        assert_eq!(look.close.style, own("c:/of/b.hlsl"));
        assert_eq!(look.shift.style, own("c:/of/c.hlsl"));
        let lower = Far {
            away: [0.0, 9.0],
            ..look::THERE
        };
        assert_eq!((look.opening, look.closing), (look::THERE, lower));
        let look = for_all("[look]\nshader = 'a.hlsl'\nfocus = 'b.hlsl'");
        let files = ["c:/of/a.hlsl", "c:/of/b.hlsl"].map(|f| Some(Path::new(f)));
        assert_eq!(look.shaders(), files);
        for name in ["open", "close", "move", "resize", "focus"] {
            let mut look = for_all(&format!("[look]\n{name} = 'none'"));
            assert_eq!(look.named(name).time(), 0.0);
            let still = look.changes().map(|change| change.time() == 0.0);
            assert_eq!(still.into_iter().filter(|still| *still).count(), 1);
        }
    }

    #[test]
    fn an_animation_differs_from_all_in_what_it_names() {
        let look = for_all(
            r#"
            [look]
            close = { y = 20, style = "fade" }
            open = { time = 0.7 }
            move = { curve = "linear" }
            curve = "bounce"
            animation = 0.5
            focus.time = 0
            [look.resize]
            curve = { stiffness = 800 }
        "#,
        );
        let of = |name: &str| Curve::named(name).unwrap();
        let bounce = |time: f32| look::Change {
            time,
            curve: of("bounce"),
            ..LOOK.open.clone()
        };
        assert_eq!((&look.open, look.opening), (&bounce(0.7), look::ZOOM));
        let away = [0.0, 20.0];
        assert_eq!(look.close, bounce(0.5));
        assert_eq!(look.closing, Far { away, ..look::FADE });
        assert_eq!((look.shift.time(), look.shift.curve), (0.5, of("linear")));
        assert_eq!((look.focus.time(), look.focus.curve), (0.0, of("bounce")));
        // It takes as long as it needs.
        assert!((look.resize.time() - 0.389).abs() < 0.01);
        assert_eq!(look.resize.curve, Curve::spring(1.0, 800.0));
        // Unless one of them is to take another time, or there are to be none.
        let look = for_all(
            r#"
            [look]
            curve = { stiffness = 100, damping = 0.5 }
            open = { time = 0.3 }
        "#,
        );
        assert_eq!(look.open.time(), 0.3);
        assert!(look.close.time() > 0.9);
        let look = for_all("[look]\nanimation = 0\ncurve = { stiffness = 100 }");
        assert!(!look.moves() && look.focus.time() == 0.0);
        // What a program says for all of its own counts more than what is said for one of all.
        let text = r#"
            [look]
            open = { time = 1, curve = "linear", style = "none" }
            [[rule]]
            match = { exe = "a.exe" }
            open.style = "zoom"
            animation = 2
        "#;
        let app = of_program(&parse(text).unwrap(), "a.exe");
        assert_eq!((app.open.time(), app.shift.time()), (2.0, 2.0));
        assert_eq!(app.open.curve, of("linear"));
    }

    const LOSES: [Facts; 2] = [FOCUSED, UNFOCUSED];
    const GETS: [Facts; 2] = [UNFOCUSED, FOCUSED];
    const FOCUSED: Facts = Facts {
        exe: String::new(),
        title: String::new(),
        focused: true,
        dark: true,
        hour: 12,
    };
    const UNFOCUSED: Facts = Facts {
        exe: String::new(),
        title: String::new(),
        focused: false,
        dark: true,
        hour: 12,
    };

    /// A rule that changes these when a window has lost the focus.
    const RULE: &str = "\n[[rule]]\nmatch.focused = false\nradius = 1\nopacity = 0.1\nblur = 1\nborder = 5\nshadow = false\nshadow_y = 9";

    /// How a setting changes when a window goes from the first of these to the second.
    fn change(text: &str, [before, now]: &[Facts; 2], setting: &str) -> Change {
        let looks = parse(text).unwrap_or_else(|(_, what)| panic!("{text}: {what}"));
        looks.change(&looks.holding(before), &looks.holding(now), setting)
    }

    fn times<const N: usize>(text: &str, facts: &[Facts; 2], settings: [&str; N]) -> [f32; N] {
        settings.map(|setting| change(text, facts, setting).time())
    }

    #[test]
    fn a_transition_can_be_written_in_many_ways() {
        let linear = Curve::named("linear").unwrap();
        let of = |text: &str, setting: &str, begins: bool| {
            let facts = if begins { &LOSES } else { &GETS };
            change(&format!("[look]\n{text}{RULE}"), facts, setting)
        };
        assert_eq!(of("", "blur", true), CHANGE);
        for (text, time, curve) in [
            ("transition = 'fade'", 0.25, &CHANGE.curve),
            ("transition = 'none'", 0.0, &CHANGE.curve),
            ("transition.style = 'none'", 0.0, &CHANGE.curve),
            ("transition = 2", 2.0, &CHANGE.curve),
            ("transition.time = 2", 2.0, &CHANGE.curve),
            ("transition = { time = 2, curve = 'linear' }", 2.0, &linear),
            ("animation = 3\ncurve = 'linear'", 3.0, &linear),
            ("transition.time = 2\nanimation = 3", 2.0, &CHANGE.curve),
            ("transition.shadow = 2", 2.0, &CHANGE.curve),
            ("transition.shadow.time = 2", 2.0, &CHANGE.curve),
            ("transition.shadow.curve = 'linear'", 0.25, &linear),
            ("transition.shadow = 'none'", 0.0, &CHANGE.curve),
            ("transition.in = 2\ntransition.out = 2", 2.0, &CHANGE.curve),
        ] {
            for begins in [true, false] {
                let found = of(text, "shadow", begins);
                assert_eq!((found.time(), &found.curve), (time, curve), "{text}");
                // What is said for one is for no other.
                let other = of(text, "shadow_y", begins);
                let wanted = if text.contains("shadow") { 0.25 } else { time };
                assert_eq!(other.time(), wanted, "{text}");
            }
        }
        let own = of("transition = 'own/a.HLSL'", "blur", true);
        assert_eq!(own.style, Style::Own("c:/of/own/a.HLSL".into()));
        assert_eq!(own.time(), 0.25);
        // All that can be drawn can have its own.
        for setting in drawn() {
            let text = format!("[look]\ntransition = {{ time = 3, {setting} = 1 }}");
            for other in drawn() {
                let wanted = if other == setting { 1.0 } else { 3.0 };
                assert_eq!(times(&text, &LOSES, [other]), [wanted], "{setting}");
            }
        }
        assert!(drawn().any(|name| name == "shader") && drawn().count() == 14);
    }

    #[test]
    fn what_is_more_general_counts_first_wherever_it_stands() {
        let text = "[look.transition]
            out = { radius = 7, time = 6 }
            in = { time = 5, opacity = 4 }
            blur = 3
            opacity.time = 2
            style = 'fade'
            time = 1"
            .to_string()
            + RULE;
        let all = ["radius", "opacity", "blur", "border"];
        // What in and out say for everything is over what stands beside them for one of all.
        assert_eq!(times(&text, &LOSES, all), [5.0, 4.0, 5.0, 5.0]);
        assert_eq!(times(&text, &GETS, all), [7.0, 6.0, 6.0, 6.0]);
        let text = format!("[look.transition]\nout.blur = 3\nblur = 2\ntime = 1{RULE}");
        assert_eq!(times(&text, &LOSES, ["blur", "border"]), [2.0, 1.0]);
        assert_eq!(times(&text, &GETS, ["blur", "border"]), [3.0, 1.0]);
        // Only this one, although nothing else is to be seen changing. A later time is for all of them again.
        let text =
            "[look.transition]\nblur = { curve = 'linear' }\nopacity = 'none'\nstyle = 'none'";
        assert_eq!(times(text, &LOSES, ["blur", "border"]), [0.25, 0.0]);
        let later = format!("{text}\n[[rule]]\nmatch = {{}}\ntransition = 5");
        let all = ["blur", "opacity", "border"];
        assert_eq!(times(&later, &LOSES, all), [5.0; 3]);
        // A spring takes as long as it needs, until somebody names a time for this.
        let spring = Curve::spring(1.0, 800.0).time.unwrap();
        let text = "[look]\ncurve = { stiffness = 800 }\nanimation = 2\ntransition.out.time = 1\n\
                    transition.blur.curve = { stiffness = 200 }";
        let text = format!("{text}{RULE}");
        assert_eq!(times(&text, &LOSES, ["border"]), [spring]);
        assert_eq!(times(&text, &GETS, ["border", "blur"]), [1.0; 2]);
        let [soft] = times(&text, &LOSES, ["blur"]);
        assert!((soft / spring - 2.0).abs() < 0.01);
    }

    #[test]
    fn a_change_goes_by_the_rule_that_begins_or_ends() {
        let text = "
            [look]
            opacity = 1
            transition.radius = 0
            transition.out.blur = 0.75
            [[rule]]
            match.focused = false
            radius = 1
            opacity = 0.5
            blur = 1
            transition = { time = 5, out.time = 6, in.opacity = 7 }
        ";
        // What the rule says for all wins over what [look] says for one of them.
        let all = ["radius", "opacity", "blur"];
        assert_eq!(times(text, &LOSES, all), [5.0, 7.0, 5.0]);
        assert_eq!(times(text, &GETS, all), [6.0; 3]);
        // The border changes by a rule that is built in and says nothing about it, so [look] does.
        assert_eq!(times(text, &LOSES, ["border_color"]), [0.25]);
        let text = "[look]\ntransition.radius = 0\n[[rule]]\nmatch = 'title == \"a\"'\nradius = 3\ntransition.time = 5";
        let title = Facts {
            title: "a".into(),
            ..FOCUSED
        };
        assert_eq!(times(text, &[FOCUSED, title], ["radius"]), [5.0]);
    }

    #[test]
    fn of_several_rules_that_one_counts_which_the_value_comes_from() {
        let text = "
            [[rule]]
            match = { focused = false }
            opacity = 0.5
            blur = 1
            transition.time = 1
            [[rule]]
            match = 'title == \"a\"'
            opacity = 0.6
            transition.time = 2
            [[rule]]
            match = 'hour >= 21'
            shader = 'warm.hlsl'
            transition.time = 5
        ";
        let of = |title: &str, focused, hour| Facts {
            title: title.into(),
            focused,
            hour,
            ..FOCUSED
        };
        let time = |before: &Facts, now: &Facts, setting| {
            let [time] = times(text, &[before.clone(), now.clone()], [setting]);
            time
        };
        // Both at once: the later one wins, but only for what it names.
        let (none, both) = (of("", true, 1), of("a", false, 1));
        assert_eq!(time(&none, &both, "opacity"), 2.0);
        assert_eq!(time(&none, &both, "blur"), 1.0);
        assert_eq!(time(&both, &none, "opacity"), 2.0);
        assert_eq!(time(&both, &none, "blur"), 1.0);
        // The later one ends, and what the first one says is seen again, or the other way round.
        let first = of("", false, 1);
        assert_eq!(time(&both, &first, "opacity"), 2.0);
        assert_eq!(time(&first, &both, "opacity"), 2.0);
        // One begins while the other ends: the new value comes from the one that begins.
        let second = of("a", true, 1);
        assert_eq!(time(&first, &second, "opacity"), 2.0);
        assert_eq!(time(&second, &first, "opacity"), 1.0);
        // In the night, going to another window is as fast as ever, and only the evening itself is slow.
        let (night, other) = (of("", true, 22), of("", false, 22));
        assert_eq!(time(&night, &other, "opacity"), 1.0);
        assert_eq!(time(&night, &other, "border_color"), 0.25);
        assert_eq!(time(&none, &night, "shader"), 5.0);
        assert_eq!(time(&night, &none, "shader"), 5.0);
    }

    #[test]
    fn a_rule_that_changes_nothing_itself_is_for_all_changes_while_it_holds() {
        let rule = "[[rule]]\nmatch.focused = false\nopacity = 0.5\n";
        let of = |exe: &str, focused| Facts {
            exe: exe.into(),
            focused,
            ..FOCUSED
        };
        let [loses, gets] = [[true, false], [false, true]];
        // For one program: in all of its windows, also if it has a look of its own.
        for more in ["", "opacity = 0.9\n", "match.dark = true\n"] {
            let match_ = "match.exe = 'a.exe'";
            let text = format!("[[rule]]\n{match_}\n{more}transition = 0\n{rule}");
            let [a, b] = ["a.exe", "b.exe"].map(|exe| {
                let facts = loses.map(|focused| of(exe, focused));
                times(&text, &facts, ["opacity", "border_color"])
            });
            assert_eq!((a, b), ([0.0; 2], [0.25; 2]), "{more}");
        }
        // Of this one and the one that brings the change, the later one wins, also when that has ended.
        for (text, wanted) in [
            (
                format!("{rule}transition = 0.3\n[[rule]]\nmatch.exe = 'a.exe'\ntransition = 0"),
                [0.0, 0.0],
            ),
            (
                format!("[[rule]]\nmatch.exe = 'a.exe'\ntransition = 0\n{rule}transition = 0.3"),
                [0.3, 0.0],
            ),
        ] {
            for facts in [loses, gets] {
                let facts = facts.map(|focused| of("a.exe", focused));
                let all = ["opacity", "border_color"];
                assert_eq!(times(&text, &facts, all), wanted, "{text}");
            }
        }
        // One with nothing but that counts from when it begins until it ends. How it opens is no change either.
        for more in ["", "open = 'fade'\n"] {
            let text = format!("{rule}[[rule]]\nmatch.focused = false\n{more}transition = 2");
            let of = |facts: [bool; 2]| {
                let facts = facts.map(|focused| of("", focused));
                times(&text, &facts, ["opacity", "border_color"])
            };
            assert_eq!((of(loses), of(gets)), ([2.0; 2], [2.0; 2]));
        }
        // Its `in` and `out` are when it does so itself, although the change comes from another one that does the opposite.
        // If it does neither, they go by that.
        for (match_, wanted) in [
            ("match.focused = true", [[4.0; 2], [3.0; 2]]),
            ("match.focused = false", [[3.0; 2], [4.0; 2]]),
            ("match = {}", [[3.0; 2], [4.0; 2]]),
            ("match = 'hour == 12'", [[3.0; 2], [4.0; 2]]),
        ] {
            let text = format!("{rule}[[rule]]\n{match_}\ntransition = {{ in = 3, out = 4 }}");
            let found = [loses, gets].map(|facts| {
                let facts = facts.map(|focused| of("", focused));
                times(&text, &facts, ["opacity", "border_color"])
            });
            assert_eq!(found, wanted, "{match_}");
        }
        // With any other it is only for what it brings.
        let text = format!("{rule}[[rule]]\nmatch.focused = false\nblur = 1\ntransition = 2");
        let facts = loses.map(|focused| of("", focused));
        let all = ["blur", "opacity", "border_color"];
        assert_eq!(times(&text, &facts, all), [2.0, 0.25, 0.25]);
        // Of several, the last one.
        let text = "[[rule]]\nmatch = {}\ntransition = 1\n[[rule]]\nmatch = 'true'\ntransition = 3";
        assert_eq!(times(text, &facts, ["saturation"]), [3.0]);
    }

    #[test]
    fn a_file_draws_a_change_as_the_first_setting_that_has_one() {
        let own = |text: &str| {
            let settings = Settings::of(&format!("{text}{RULE}\nshader = 'look.hlsl'"));
            let [from, to] = [true, false].map(|focused| {
                settings.choice(&Facts {
                    focused,
                    dark: true,
                    ..facts()
                })
            });
            assert!(from.own(from).is_none());
            let (file, change) = from.own(to)?;
            Some((file.to_str().unwrap(), change.time()))
        };
        for (text, wanted) in [
            ("", None),
            ("[look]\ntransition = 'a.hlsl'", Some(0.25)),
            (
                "[look]\ntransition = { style = 'a.hlsl', time = 2 }",
                Some(2.0),
            ),
            // The first one that differs is the radius, and then the border.
            (
                "[look]\ntransition = { style = 'a.hlsl', radius = 1, border = 3 }",
                Some(1.0),
            ),
            (
                "[look]\ntransition = { style = 'a.hlsl', radius = 0, border = 3 }",
                Some(3.0),
            ),
            (
                "[look]\ntransition = { style = 'a.hlsl', corner = 9 }",
                Some(0.25),
            ),
            ("[look]\ntransition = { style = 'a.hlsl', time = 0 }", None),
            ("[look]\ntransition.in = 'a.hlsl'", Some(0.25)),
            ("[look]\ntransition.out = 'a.hlsl'", None),
        ] {
            let wanted = wanted.map(|time| ("a.hlsl", time));
            assert_eq!(own(text), wanted, "{text}");
        }
        let only = "[[rule]]\nmatch.focused = false\nopacity = 0.4\ntransition = 'a.hlsl'";
        assert_eq!(
            own(only),
            None,
            "all that it changes comes from a later one"
        );
    }

    #[test]
    fn a_later_time_or_curve_brings_back_what_was_switched_off() {
        let time = |before: &str, rule: &str| {
            let text =
                format!("[look]\n{before}\n[[rule]]\nmatch.focused = false\nblur = 1\n{rule}");
            let [time] = times(&text, &LOSES, ["blur"]);
            time
        };
        for none in [
            "transition",
            "transition.style",
            "transition.blur",
            "transition.in",
        ] {
            let none = format!("{none} = 'none'");
            for (rule, wanted) in [
                ("", 0.0),
                ("transition = 0.3", 0.3),
                ("transition.time = 0.3", 0.3),
                ("transition.blur = 0.3", 0.3),
                ("transition.in = 0.3", 0.3),
                ("transition.curve = 'linear'", 0.25),
                ("transition.blur.curve = 'linear'", 0.25),
                ("transition = 'fade'", 0.25),
                // That is not for this one, and that takes no time either.
                ("transition.opacity = 0.3", 0.0),
                ("transition.out = 0.3", 0.0),
                ("transition = 0", 0.0),
                // These are not about transitions alone.
                ("animation = 0.3", 0.0),
                ("curve = 'linear'", 0.0),
                ("curve = { stiffness = 800 }", 0.0),
                // Wherever it stands in one and the same table.
                ("transition = { style = 'none', time = 0.3 }", 0.0),
                (
                    "transition = { curve = 'linear', time = 0.3, style = 'none' }",
                    0.0,
                ),
                ("transition.in = { style = 'none', time = 0.3 }", 0.0),
                // But a single setting has its own.
                ("transition = { blur = 0.3, style = 'none' }", 0.3),
            ] {
                assert_eq!(time(&none, rule), wanted, "{none}, then {rule}");
            }
            // The other way round.
            assert_eq!(time("transition = 0.3", &none), 0.0, "{none}");
        }
        assert_eq!(
            time("transition = 'none'\nanimation = 0.3\ncurve = 'linear'", ""),
            0.0
        );
        // A file comes back as well.
        let text = "[look]\ntransition = 'a.hlsl'\n[[rule]]\nmatch = {}\ntransition = 'none'\n\
                    [[rule]]\nmatch = {}\ntransition = 1";
        assert_eq!(
            change(text, &LOSES, "blur").style,
            Style::Own("c:/of/a.hlsl".into())
        );
    }

    #[test]
    fn a_curve_has_a_name_or_numbers_or_is_drawn() {
        let of = |text: &str| for_all(&format!("[look]\ncurve = {text}")).shift.curve;
        for name in ["smooth", "linear", "ease", "overshoot", "spring"] {
            assert_eq!(Some(of(&format!("'{name}'"))), Curve::named(name));
        }
        let beyond = [0.0, -0.5, 1.0, 1.5];
        assert_eq!(of("[0, -0.5, 1, 1.5]"), Curve::bezier(beyond));
        let line = Curve::drawn("M0,1 L1,0").unwrap();
        assert_eq!(of("'M0,1 L1,0'"), line);
        let spring = Curve::spring(0.6, 300.0);
        assert_eq!(of("{ damping = 0.6, stiffness = 300 }"), spring);
    }

    /// It has every setting with its built-in value. Those that are not the same for all windows are commented out, and so
    /// are all rules.
    #[test]
    fn the_example_says_what_is_built_in() {
        let text = include_str!("../config.example.toml");
        let built_in = built_in(&Args::default());
        assert_eq!(of_all_cases(&parse(text).unwrap()), of_all_cases(&built_in));
        let is_name = |text: &str| {
            let mut all = text.bytes();
            all.all(|b| b.is_ascii_lowercase() || b"_.".contains(&b))
        };
        let is_setting = |line: &str| {
            let name = line.split_once(" = ").map(|(name, _)| name);
            line.starts_with("[[") || name.is_some_and(is_name)
        };
        let all = text.lines().map(|line| match line.strip_prefix("# ") {
            Some(rest) if is_setting(rest) => rest,
            _ => line,
        });
        let all = all.collect::<Vec<_>>().join("\n");
        let looks = parse(&all).unwrap();
        let (known, own) = looks.rules.split_at(built_in.rules.len());
        assert_eq!(known, built_in.rules);
        let mut all_windows = LOOK.clone();
        own[0].set(&mut all_windows);
        assert!(own[0].when.is_none() && all_windows == LOOK);
        assert!(!own[0].said.is_empty());
        for (name, begins) in drawn().flat_map(|name| [(name, true), (name, false)]) {
            assert_eq!(changed(own[0].said(name, begins)), CHANGE, "{name}");
        }
        // The built-in ones are the last ones, after some that are only examples.
        let (examples, last) = own[1..].split_at(own.len() - 1 - known.len());
        assert!(examples.len() > 2);
        for (rule, known) in last.iter().zip(known) {
            assert!(rule.when == known.when && are_same(&rule.what, &known.what));
        }
        let settings = |text: &str| {
            let file = DeTable::parse(text).unwrap();
            let look = file.get_ref()["look"].get_ref().as_table().unwrap().keys();
            let names: Vec<_> = look.map(|key| key.get_ref().to_string()).collect();
            names
        };
        assert_eq!(settings(&all), settings(ALL));
        // Those in between, each of which is another way to say it.
        let more = text.lines().filter_map(|line| line.strip_prefix("#   "));
        let more: Vec<_> = more.filter(|line| line.contains(" = ")).collect();
        for line in &more {
            let below = if line.starts_with("match") {
                "[[rule]]"
            } else {
                "[look]"
            };
            parse(&format!("{below}\n{line}")).expect(line);
        }
        assert!(more.len() > 8);
    }

    #[test]
    fn the_file_wins_over_the_arguments() {
        let shaders = vec![(None, "1".into()), (Some("a.exe".into()), "2".into())];
        let args = Args {
            shaders,
            xray: true,
            ..Args::default()
        };
        let text =
            "[look]\nradius = 1\nshader = 'd:/3.hlsl'\n[[rule]]\nmatch.exe = 'b.exe'\nshader = ''";
        for (text, wanted) in [("", ["1", "2"]), (text, ["d:/3.hlsl", "2"])] {
            let looks = super::parse(text, Path::new("c:/of"), &args).unwrap();
            let (all, own) = (look(&looks, &facts()), of_program(&looks, "a.exe"));
            let shaders = [&all, &own].map(|l| l.shader.clone().unwrap());
            assert_eq!(shaders, wanted.map(PathBuf::from));
            assert_eq!((own.radius, own.xray), (all.radius, true));
            let b = of_program(&looks, "b.exe");
            assert_eq!(b.shader, all.shader.filter(|_| text.is_empty()));
        }
        // For everything that a program has to load.
        let text = "[[rule]]\nmatch.exe = 'a.exe'\nshader = 'd:/3.hlsl'";
        let looks = super::parse(text, Path::new(""), &args).unwrap();
        let a = of_program(&looks, "a.exe");
        assert_eq!(a.shader, Some("d:/3.hlsl".into()));
        // A name takes the place of what an argument says, too.
        let text = "[[rule]]\nmatch.exe = 'a.exe'\nshader = 'dim'";
        let looks = super::parse(text, Path::new(""), &args).unwrap();
        let a = of_program(&looks, "a.exe");
        assert_eq!((a.shader, Some(a.mixture)), (None, Mixture::named("dim")));
    }

    #[test]
    fn later_rules_win() {
        let text = r#"
            [[rule]]
            match = { exe = "One.EXE" }
            radius = 5
            blur = 1
            [[rule]]
            match = 'exe == "two.exe" || focused && title.contains("a")'
            border = 3
            [look]
            radius = 20
            opacity = 0.5
            [[rule]]
            match = { exe = ["one.exe", "three.exe"], hour = 7 }
            radius = 6
        "#;
        let looks = parse(text).unwrap();
        assert!(looks.needs_exe && looks.needs_title);
        let all = for_all(text);
        assert_eq!(all.radius, [20.0; 4]);
        let one = Look {
            radius: [5.0; 4],
            blur: 1.0,
            ..all.clone()
        };
        assert_eq!(of_program(&looks, "one.exe"), one);
        let titled = Facts {
            title: "bar".into(),
            hour: 7,
            exe: "one.exe".into(),
            ..facts()
        };
        let every = Look {
            radius: [6.0; 4],
            border: 3.0,
            ..one
        };
        assert_eq!(look(&looks, &titled), every);
        let two = Look {
            border: 3.0,
            ..all.clone()
        };
        assert_eq!(of_program(&looks, "two.exe"), two);
        assert_eq!(
            for_all("rule = [{ match = {}, radius = 20 }]").radius,
            [20.0; 4]
        );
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

    /// Or all that windows wear would be made again.
    #[test]
    fn a_file_that_says_the_same_is_no_change() {
        let text = "[look]\nradius = 1\nopen = { x = 1, y = 0x2 }\n[[rule]]\nmatch = { dark = true }\ncorner = [1, 1.0, 'round', 1]";
        let other = "rule = [{ corner = [1, 1.0, \"round\", 1], match.dark = true }]\n# So.\n[look]\nopen = { y = 0x2, x = 1 }\nradius = 1";
        assert_eq!(parse(text), parse(other));
        for (a, b) in [
            ("radius = 1", "radius = 2"),
            ("x = 1", "x = 2"),
            ("dark", "focused"),
            ("'round'", "'notch'"),
            ("radius = 1\n", ""),
            // As it is without that, but it would not be if another rule had set it.
            ("corner", "blur = 20\ncorner"),
        ] {
            assert_ne!(parse(text), parse(&text.replace(a, b)), "{b}");
        }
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
        let text = "[[rule]]\nmatch = 'dark'\nshader = 'a.hlsl'\n[[rule]]\nmatch = '!dark'\nfocus = 'b.hlsl'\nopen = 'c.hlsl'";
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
        assert!(own.ends_with("desktop-stage/config.toml"));
    }

    /// The line of the mistake, and what is said about it.
    fn wrong(text: &str) -> String {
        let error = tell(text, parse(text).unwrap_err());
        let said = error.strip_prefix("line ").expect(&error);
        // Then comes that line.
        said.split_once("\n    ").expect(said).0.to_string()
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        const CURVE: &str = "2: curve has to be \"smooth\", \"linear\", \"ease\", \"ease-in\", \"ease-out\", \
             \"ease-in-out\", \"overshoot\", \"bounce\", \"spring\", four numbers, such as [0.17, 0.0, 0.11, 1.0], \
             a spring, such as { stiffness = 800, damping = 1 }, or a path";
        const SHADER: &str = "2: shader has to be \"warm\", \"dim\", \"invert\", \"gray\", numbers, such as \
             [1.0, 0.92, 0.8], a file, such as \"mine.hlsl\", or \"\" for none";
        const ROWS: &str = "2: shader has to be three numbers, or three rows of three or four numbers, each from \
             -10 to 10";
        for (text, wanted) in [
            ("[look]\nradios = 3", "2: there is no setting radios"),
            (
                "[look]\nborder = 1\nradius = \"13\"",
                "3: radius has to be a number from 0 to 100, or four of these",
            ),
            (
                "[look]\nradius = [1, 2, -1, 3]",
                "2: radius has to be a number from 0 to 100, or four of these",
            ),
            (
                "[look]\nradius = [1, 2]",
                "2: radius has to be one for all corners, or four: upper left, upper right, lower right and lower left",
            ),
            (
                "[look]\ncorner = 'Round'",
                "2: corner has to be \"round\", \"squircle\", \"square\", \"bevel\", \"scoop\", \"notch\", a number \
                 from 0 to 20 or a path, or four of these",
            ),
            (
                "[look]\ncorner = 21",
                "2: corner has to be \"round\", \"squircle\", \"square\", \"bevel\", \"scoop\", \"notch\", a number \
                 from 0 to 20 or a path, or four of these",
            ),
            (
                "[look]\ncorner = [1, 1, 1, 'M0,1 C0,0.3 0.3,0']",
                "2: corner has to be a path such as \"M0,1 C0,0.3 0.3,0 1,0\", or four of these",
            ),
            ("[look]\nexponent = 2", "2: there is no setting exponent"),
            (
                "[look]\nopacity = 92",
                "2: opacity has to be a number from 0 to 1",
            ),
            (
                "[look]\nopacity = nan",
                "2: opacity has to be a number from 0 to 1",
            ),
            ("[look]\nshadow = 1", "2: shadow has to be true or false"),
            ("[look]\ncurve = [0, 0, 1]", CURVE),
            ("[look]\ncurve = [0, 0, 1.1, 1]", CURVE),
            ("[look]\ncurve = 'eas'", CURVE),
            ("[look]\ncurve = { damping = 1 }", CURVE),
            ("[look]\ncurve = { stiffness = 0 }", CURVE),
            ("[look]\ncurve = { stiffness = 9, damping = 'a' }", CURVE),
            ("[look]\ncurve = { stiffness = 9, mass = 1 }", CURVE),
            (
                "[look]\ncurve = 'M0,0 L-1,1 1,1'",
                "2: curve has to be a path from the lower left to the upper right that never goes back to the left",
            ),
            (
                "[look]\nborder_color = [\"#ffffff\"]",
                "2: border_color has to be a colour, such as \"#ffffff25\", or two, for the top and the bottom",
            ),
            (
                "[look]\nborder_color = \"red\"",
                "2: border_color has to be a colour, such as \"#ffffff25\", or two, for the top and the bottom",
            ),
            (
                "[look]\nborder_active = [\"#ffffff\", \"#ffffff\"]",
                "2: border_active is now border_color, below a [[rule]] with match = { focused = true }",
            ),
            (
                "[look]\nborder_inactive = [\"#ffffff\", \"#ffffff\"]",
                "2: border_inactive is now border_color, below a [[rule]] with match = { focused = false }",
            ),
            (
                "[look]\ninactive_saturation = 1",
                "2: inactive_saturation is now saturation, below a [[rule]] with match = { focused = false }",
            ),
            (
                "# My settings\nradius = 3",
                "2: radius has to be somewhere below [look]",
            ),
            ("[looks]\nradius = 3", "1: there is no [looks]"),
            (
                "[look]\nexe = \"a.exe\"",
                "2: exe has to be in the match of a [[rule]], such as match = { exe = \"notepad.exe\" }",
            ),
            (
                "[look]\nmatch = 'dark'",
                "2: match has to be below [[rule]]",
            ),
            (
                "[[app]]\nexe = \"a.exe\"",
                "1: [[app]] is now [[rule]], and its exe is in match = { exe = \"notepad.exe\" }",
            ),
            (
                "[rule]\nmatch = 'dark'",
                "1: this has to begin with [[rule]]",
            ),
            ("rule = [1]", "1: this has to begin with [[rule]]"),
            ("[[look]]\nradius = 1", "1: this has to begin with [look]"),
            (
                "[[rule]]\nradius = 1",
                "1: below [[rule]] there has to be a match, such as match = { exe = \"notepad.exe\" }",
            ),
            (
                "[[rule]]\nradius = 1\nmatch = 'drak'\nblurr = 1",
                "3: there is no drak to ask for, only exe, title, focused, dark and hour",
            ),
            (
                "[[rule]]\nblurr = 1\nmatch = 'drak'",
                "2: there is no setting blurr",
            ),
            (
                "[[rule]]\nmatch = {}\n[[rule]]\nmatch = { exe = \"a.exe\" }\nblurr = 1",
                "5: there is no setting blurr",
            ),
            ("[look]\nshader = true", SHADER),
            // Neither a name nor a file.
            ("[look]\nshader = 'Warm'", SHADER),
            ("[look]\nshader = 'mine.fx'", SHADER),
            ("[look]\nshader = 0.5", SHADER),
            ("[look]\nshader = [1, 1]", ROWS),
            ("[look]\nshader = [1, 1, 11]", ROWS),
            ("[look]\nshader = [[1, 0, 0], [0, 1, 0], [0, 0]]", ROWS),
            (
                "[look]\nresize = 'Crop'",
                "2: resize has to be \"crop\", \"stretch\", \"none\" or a file, such as \"resize.hlsl\", or more \
                 in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\nresize.style = true",
                "2: resize.style has to be \"crop\", \"stretch\", \"none\" or a file, such as \"resize.hlsl\"",
            ),
            (
                "[look]\nopen = 'glide'",
                "2: open has to be \"zoom\", \"fade\", \"slide\", \"none\" or a file, such as \"open.hlsl\", or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\nmove = 1",
                "2: move has to be \"glide\", \"none\" or a file, such as \"move.hlsl\", or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\nfocus = { style = 'zoom' }",
                "2: focus.style has to be \"fade\", \"none\" or a file, such as \"focus.hlsl\"",
            ),
            (
                "[look]\nmove = { size = 1 }",
                "2: there is no size for move",
            ),
            (
                "[look]\nopen.snapshot = true",
                "2: there is no snapshot for open",
            ),
            (
                "[look]\n[look.open]\ntimes = 1",
                "3: there is no times for open",
            ),
            (
                "[look]\nopen.time = 11",
                "2: open.time has to be a number from 0 to 10",
            ),
            (
                "[look]\nclose = { opacity = 2 }",
                "2: close.opacity has to be a number from 0 to 1",
            ),
            (
                "[look]\nopen = { time = 1, curve = { stiffness = 9 } }",
                "2: open.time has to be left out, for a spring takes the time that it needs",
            ),
            (
                "[look]\ntransition = 'zoom'",
                "2: transition has to be \"fade\", \"none\", a file, such as \"transition.hlsl\", a number from 0 to \
                 10, or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\ntransition = 11",
                "2: transition has to be \"fade\", \"none\", a file, such as \"transition.hlsl\", a number from 0 to \
                 10, or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\ntransition.style = 0.5",
                "2: transition.style has to be \"fade\", \"none\" or a file, such as \"transition.hlsl\"",
            ),
            (
                "[look]\ntransition.time = -1",
                "2: transition.time has to be a number from 0 to 10",
            ),
            (
                "[look]\ntransition.opacity = 'fade'",
                "2: transition.opacity has to be a number from 0 to 10, \"none\", or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\ntransition.opacity.time = true",
                "2: transition.opacity.time has to be a number from 0 to 10",
            ),
            (
                "[look]\ntransition.opacity.style = 'none'",
                "2: there is no style for transition.opacity",
            ),
            (
                "[look]\ntransition.opacity.in = 1",
                "2: there is no in for transition.opacity",
            ),
            (
                "[look]\ntransition.size = 1",
                "2: there is no size for transition",
            ),
            (
                "[look]\ntransition.plain = 1",
                "2: there is no plain for transition",
            ),
            (
                "[look]\ntransition.in.out = 1",
                "2: there is no out for transition.in",
            ),
            (
                "[look]\ntransition.out = false",
                "2: transition.out has to be \"fade\", \"none\", a file, such as \"transition.hlsl\", a number from 0 \
                 to 10, or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\ntransition.in.blur = [1]",
                "2: transition.in.blur has to be a number from 0 to 10, \"none\", or more in {}, such as { time = 0.4 }",
            ),
            (
                "[look]\ntransition.blur = { time = 1, curve = { stiffness = 9 } }",
                "2: transition.blur.time has to be left out, for a spring takes the time that it needs",
            ),
            // The first of all, wherever each is read.
            (
                "[look]\ntransition.time = 11\nradius = -1",
                "2: transition.time has to be a number from 0 to 10",
            ),
            (
                "[look]\nradius = -1\ntransition.time = 11",
                "2: radius has to be a number from 0 to 100, or four of these",
            ),
            (
                "[look]\n[look.transition]\nin.time = -1\ntime = -1",
                "3: transition.in.time has to be a number from 0 to 10",
            ),
            (
                "[look]\nanimation = -1",
                "2: animation has to be a number from 0 to 10",
            ),
            (
                "[[rule]]\nmatch = 'dark'\ntransition.times = 1",
                "3: there is no times for transition",
            ),
            // The first one, even if another one is read before it.
            (
                "[look]\nradius = -1\nanimation = -1",
                "2: radius has to be a number from 0 to 100, or four of these",
            ),
            (
                "[look]\n[look.open]\ntime = -1\nstyle = 1",
                "3: open.time has to be a number from 0 to 10",
            ),
            (
                r#"shader = "c:\shaders\warm.hlsl""#,
                r"1: write / instead of \ in the name of a file",
            ),
            (
                r#"shader = "c:\users\me\warm.hlsl""#,
                r"1: write / instead of \ in the name of a file",
            ),
            // The first of several.
            (
                "[look]\nshadow_size = -1\nborder = -1",
                "2: shadow_size has to be a number from 0 to 50",
            ),
        ] {
            assert_eq!(wrong(text), wanted, "{text}");
        }
        // The parser's own words.
        for (text, line) in [
            ("[look]\nradius = 13px", "2: "),
            ("[look]\nopacity = 0,92", "2: "),
            ("[look]\nopacity = .92", "2: "),
            ("[look]\nradius 13", "2: "),
            ("[look\nradius = 13", "1: "),
            ("[look]\nradius = 1\nradius = 2", "3: "),
            ("[look]\nshadow = False", "2: "),
        ] {
            let said = wrong(text);
            println!("{text:?}\n  line {said}");
            assert!(said.starts_with(line), "{said}");
        }
    }
}
