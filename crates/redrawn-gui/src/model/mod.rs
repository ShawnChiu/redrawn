//! The logic of the panel: what the settings are, where each value comes from, and how they are changed, undone and
//! saved. Nothing here knows a window of the panel or a word for people.

mod blocks;
mod condition;
mod file;
mod history;
mod own;
mod source;
mod text;
mod value;

pub use condition::{Form, Match, Name, NamePart, TitleOp};
pub use history::{At, Gesture, KEYS, Page, Scope, What};
pub use own::{
    Language, LocaleId, Place, language, on_top, place, set_language, set_on_top, set_place,
};
pub use source::Source;
pub use value::{Leaf, Value};

use history::History;
use redrawn_config::condition::Facts;
use redrawn_config::look::Look;
use redrawn_config::pipe::Said;
use redrawn_config::settings::{Given, Looks, Rule, built_in, parse};
use source::{Places, facts};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use value::Kind;

/// A window that is open, as redrawn lists them.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// By which redrawn knows it.
    pub id: i64,
    pub exe: String,
    pub title: String,
    pub dark: bool,
    pub focused: bool,
    /// Left, top, right and bottom in pixels, as redrawn reports them.
    pub place: [i32; 4],
}

/// What there is on the desktop now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub windows: Vec<Window>,
    /// Of the day.
    pub hour: u32,
}

/// One setting as one scope has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// What this scope says itself.
    pub own: Option<Value>,
    /// What it would be without that, and whose. More than one if it depends on the window; numbers from small to large.
    pub inherited: Vec<(Value, Source)>,
    /// The rules after this one that set it as well for some of the same windows.
    pub later: Vec<usize>,
}

impl Shown {
    /// What the control shows.
    pub fn values(&self) -> Vec<&Value> {
        match &self.own {
            Some(own) => vec![own],
            None => self.inherited.iter().map(|(v, _)| v).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuleInfo {
    pub name: Name,
    /// None if a form cannot say all of the condition.
    pub form: Option<Form>,
}

/// One change. All of it is one step.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Set(Scope, Leaf, Value),
    /// Takes away what the scope says itself.
    Reset(Scope, Leaf),
    Several(Vec<Op>),
    /// A new rule with nothing but its condition, after all others.
    Add(Match),
    Copy(usize),
    Remove(usize),
    /// From one place among the rules to another.
    Move(usize, usize),
    /// Another condition for a rule.
    Condition(usize, Match),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    NotUtf8,
    /// The message of the system.
    Unreadable(String),
    /// The message of redrawn.
    Says(String),
}

/// What is wrong with the file, or would be.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// From 1; 0 if it is about no line.
    pub line: usize,
    /// That of the line.
    pub text: String,
    pub why: Why,
}

impl Mistake {
    /// What redrawn says of it, if it was redrawn that read it.
    pub fn says(&self) -> &str {
        match &self.why {
            Why::Says(what) => what,
            _ => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The file has a mistake, and nothing can be changed until it is gone.
    Broken,
    /// redrawn would not take it.
    Wrong(Mistake),
    /// The rules are written in a way in which they cannot be added, moved or removed.
    Form,
    NoRule,
}

#[derive(Debug)]
pub enum SaveError {
    Broken,
    Io,
}

/// What came of looking at the file again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Outside {
    /// Whether someone else had changed it, so that it was read again. Then there is nothing left to undo.
    pub changed: bool,
    /// How many changes of ours that were not saved yet could not be put on top.
    pub lost: usize,
}

struct Pending {
    /// None for an undo or redo, which is for the text that was there.
    op: Option<Op>,
    /// The condition of the rule that the change is about, to find it again.
    target: Option<Value>,
}

const OTHER: &str = "other.exe";

fn scope_path(scope: Scope) -> text::Path {
    match scope {
        Scope::All => text::path(&["look"]),
        Scope::Rule(i) => vec!["rule".into(), i.to_string()],
    }
}

fn leaf_path(scope: Scope, leaf: Leaf) -> text::Path {
    let mut path = scope_path(scope);
    path.extend(leaf.parts().into_iter().map(str::to_string));
    path
}

fn match_path(rule: usize) -> text::Path {
    let mut path = scope_path(Scope::Rule(rule));
    path.push("match".into());
    path
}

fn match_of(text: &str, rule: usize) -> Option<Value> {
    text::get(text, &match_path(rule))
}

/// What a setting makes of a window for which nothing else is said, for a picture of it.
pub fn look_of(leaf: Leaf, value: &Value) -> Option<Look> {
    let text = set_leaf("", Scope::All, leaf, value);
    let looks = parse(&text, Path::new(""), &Given::default()).ok()?;
    // Those that are built in are for some windows only.
    let holding: Vec<_> = looks.rules.iter().map(|r| r.when.is_none()).collect();
    Some(looks.look(&holding))
}

fn read_text(text: &str, folder: &Path, said: &Said) -> Result<Looks, Mistake> {
    parse(text, folder, &said.given()).map_err(|(at, what)| {
        let line = text.bytes().take(at).filter(|b| *b == b'\n').count();
        Mistake {
            line: line + 1,
            text: text.lines().nth(line).unwrap_or_default().to_string(),
            why: Why::Says(what),
        }
    })
}

/// One reading of the settings, with what is asked of it over and over.
struct Read {
    looks: Looks,
    /// See `source::effects`.
    effects: OnceCell<Vec<[Look; 2]>>,
    /// The conditions of the rules of the file, as they are written.
    matches: OnceCell<Vec<Value>>,
    /// The looks of small pictures, by the rules that hold for them.
    pictures: RefCell<HashMap<Vec<bool>, Look>>,
}

impl Read {
    fn new(looks: Looks) -> Self {
        Self {
            looks,
            effects: OnceCell::new(),
            matches: OnceCell::new(),
            pictures: RefCell::default(),
        }
    }

    fn effects(&self) -> &[[Look; 2]] {
        self.effects.get_or_init(|| source::effects(&self.looks))
    }
}

pub struct Model {
    path: PathBuf,
    folder: PathBuf,
    /// What redrawn was started with.
    said: Said,
    /// The bytes of the file as last read or written. None if there was none.
    disk: Option<Vec<u8>>,
    /// The settings as they are now, without a byte order mark. The last good ones if the file has a mistake.
    text: String,
    bom: bool,
    read: Read,
    broken: Option<Mistake>,
    history: History,
    /// What is changed and not saved.
    pending: Vec<Pending>,
    /// Where the last replayed pending change ended up on the most recent load, if it was not lost.
    replayed: Option<Scope>,
    built_in: usize,
    /// The settings without one value of a scope, for what would be there instead.
    without: RefCell<HashMap<(Scope, Leaf), Rc<Read>>>,
}

impl Model {
    /// With the file at `path`, which does not have to be there. Files that it names are looked for beside it.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path: PathBuf = path.into();
        let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let built_in = built_in(&Given::default());
        let mut model = Self {
            path,
            folder,
            said: Said::default(),
            disk: None,
            text: String::new(),
            bom: false,
            built_in: built_in.rules.len(),
            read: Read::new(built_in),
            broken: None,
            history: History::default(),
            pending: vec![],
            replayed: None,
            without: RefCell::default(),
        };
        match file::read(&model.path) {
            Ok(bytes) => {
                model.load(bytes);
            }
            Err(e) => model.broken = Some(unreadable(&e)),
        }
        model
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The folder of `config.toml`, relative to which redrawn looks for files.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn broken(&self) -> Option<&Mistake> {
        self.broken.as_ref()
    }

    /// All of the settings as they are now, as for a preview.
    pub fn text(&self) -> &str {
        &self.text
    }

    fn places(&self) -> Places {
        self.places_in(&self.read.looks)
    }

    fn places_in(&self, looks: &Looks) -> Places {
        let of_programs = self.said.shaders.iter().filter(|(p, _)| p.is_some());
        Places::new(looks, self.built_in, of_programs.count())
    }

    fn parsed(&self, text: &str) -> Result<Looks, Mistake> {
        read_text(text, &self.folder, &self.said)
    }

    /// Takes in what redrawn was started with, which counts where the file says nothing else.
    pub fn start_with(&mut self, said: Said) {
        if said == self.said {
            return;
        }
        if let Ok(looks) = read_text(&self.text, &self.folder, &said) {
            self.said = said;
            self.take(self.text.clone(), looks);
        }
    }

    pub fn rule_count(&self) -> usize {
        self.read
            .looks
            .rules
            .len()
            .saturating_sub(self.places().first_rule())
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn rule(&self, i: usize) -> Option<&Rule> {
        self.read.looks.rules.get(self.places().first_rule() + i)
    }

    /// What stands behind `match` of a rule.
    fn written_match(&self, i: usize) -> Option<&Value> {
        let all = self.read.matches.get_or_init(|| {
            let paths = (0..self.rule_count()).map(match_path);
            let found = text::get_all(&self.text, paths);
            found.into_iter().map(Option::unwrap_or_default).collect()
        });
        all.get(i)
    }

    /// What stands behind `match` of a rule, to find it again after an outside change.
    pub fn rule_match(&self, rule: usize) -> Option<Value> {
        self.written_match(rule).cloned()
    }

    /// Finds a rule again by its condition: the only one with it, or `old` if several have it.
    pub fn find_rule(&self, old: usize, target: &Value) -> Option<usize> {
        let same: Vec<usize> = (0..self.rule_count())
            .filter(|&i| self.written_match(i) == Some(target))
            .collect();
        match same[..] {
            [one] => Some(one),
            _ => same.contains(&old).then_some(old),
        }
    }

    /// Where the last replayed pending change ended up on the most recent load, or None if it was lost.
    pub fn replayed(&self) -> Option<Scope> {
        self.replayed
    }

    fn form_of(&self, i: usize) -> Option<Form> {
        let condition = self.rule(i)?.when.as_ref()?;
        condition::form(condition, self.written_match(i)?)
    }

    /// The condition of a rule as an expression.
    pub fn expression(&self, rule: usize) -> String {
        self.written_match(rule)
            .map_or(String::new(), condition::expression)
    }

    pub fn rules(&self) -> Vec<RuleInfo> {
        (0..self.rule_count())
            .map(|i| {
                let form = self.form_of(i);
                let name = form
                    .as_ref()
                    .map_or_else(|| Name::Text(self.expression(i)), Form::name);
                RuleInfo { name, form }
            })
            .collect()
    }

    fn window_facts(window: &Window, focused: bool, hour: u32) -> Facts {
        facts(&window.exe, &window.title, window.dark, focused, hour)
    }

    /// The rules of the file that are for this window.
    pub fn rules_for(&self, window: &Window, hour: u32) -> Vec<usize> {
        let holding = self
            .read
            .looks
            .holding(&Self::window_facts(window, window.focused, hour));
        let first = self.places().first_rule();
        (0..self.rule_count())
            .filter(|i| holding[first + i])
            .collect()
    }

    /// The open windows that a rule is for now.
    pub fn matching(&self, rule: usize, desk: &Desk) -> Vec<usize> {
        let windows = desk.windows.iter().enumerate();
        windows
            .filter(|(_, w)| self.rules_for(w, desk.hour).contains(&rule))
            .map(|(i, _)| i)
            .collect()
    }

    /// Windows that a scope is for: those that are open, with and without the focus, and some that could be.
    fn kinds(&self, scope: Scope, desk: &Desk) -> Vec<Facts> {
        // Dark or not, with the focus or not.
        const CASES: [(bool, bool); 4] =
            [(true, true), (false, true), (true, false), (false, false)];
        let any = |exe: &str, title: &str, hour: u32| {
            CASES.map(|(dark, focused)| facts(exe, title, dark, focused, hour))
        };
        let Scope::Rule(i) = scope else {
            return any(OTHER, "", desk.hour).into();
        };
        let Some(condition) = self.rule(i).and_then(|rule| rule.when.as_ref()) else {
            return vec![];
        };
        let at = self.places().first_rule() + i;
        let form = self.form_of(i);
        let (exes, mut titles) = condition::asked_for(condition);
        if titles.is_empty() || form.is_none() {
            titles.push(String::new());
        }
        let open = |exe: &str| desk.windows.iter().any(|w| w.exe.to_lowercase() == exe);
        let mut names: Vec<String> = exes.iter().filter(|e| !open(e)).cloned().collect();
        // A form says which programs there are. An expression may be for all others.
        if exes.is_empty() || form.is_none() {
            names.push(OTHER.into());
        }
        // This hour, or else the first one at which the rule holds at all.
        for hour in std::iter::once(desk.hour).chain(0..24) {
            let windows = desk
                .windows
                .iter()
                .flat_map(|w| [true, false].map(|focused| Self::window_facts(w, focused, hour)));
            let others = names
                .iter()
                .flat_map(|exe| titles.iter().flat_map(move |title| any(exe, title, hour)));
            let found: Vec<_> = windows
                .chain(others)
                .filter(|f| self.read.looks.holding(f)[at])
                .collect();
            if !found.is_empty() {
                return found;
            }
        }
        vec![]
    }

    /// The same, or any window if there is none that the rule could be for.
    fn some_kinds(&self, scope: Scope, desk: &Desk) -> Vec<Facts> {
        let found = self.kinds(scope, desk);
        match found.is_empty() {
            true => self.kinds(Scope::All, desk),
            false => found,
        }
    }

    /// The rules of a scope and all before it, as many as that is of the rules of `looks`.
    fn upto(places: Places, scope: Scope) -> usize {
        match scope {
            Scope::All => places.first_rule(),
            Scope::Rule(i) => places.first_rule() + i + 1,
        }
    }

    /// The rule that a scope is, if the file has it.
    fn own_rule(places: Places, scope: Scope) -> Option<usize> {
        match scope {
            Scope::All => places.has_look.then_some(places.built_in),
            Scope::Rule(i) => Some(places.first_rule() + i),
        }
    }

    pub fn shown(&self, scope: Scope, leaf: Leaf, desk: &Desk) -> Shown {
        let places = self.places();
        let own_rule = Self::own_rule(places, scope);
        let rule = own_rule.and_then(|i| self.read.looks.rules.get(i));
        let own = rule.and_then(|rule| source::written(&rule.what, &leaf.parts()));
        // Where more than one setting of a rule can set the same, the file is read once more without this one.
        // Else the rule says nothing about it without that one.
        let reduced = rule
            .filter(|rule| own.is_some() && source::reaches(rule, leaf))
            .and_then(|_| self.reduced(scope, leaf));
        let (read, places, skip) = match &reduced {
            Some(read) => (&**read, self.places_in(&read.looks), None),
            None => (&self.read, places, own_rule.filter(|_| own.is_some())),
        };
        let looks = &read.looks;
        let upto = Self::upto(places, scope);
        let mut inherited: Vec<(Value, Source)> = vec![];
        for facts in self.some_kinds(scope, desk) {
            let holding = looks.holding(&facts);
            let found = match leaf.kind() {
                Kind::Top(_) | Kind::Act(..) => {
                    let effects = read.effects();
                    source::of_holding(looks, places, effects, &holding, upto, skip, leaf)
                }
                Kind::Fade(..) | Kind::Single(_) => {
                    let mine = match scope {
                        Scope::All => None,
                        Scope::Rule(_) => Self::own_rule(places, scope),
                    };
                    source::of_transition(looks, places, &holding, upto, skip, mine, leaf)
                }
            };
            if !inherited.iter().any(|(value, _)| *value == found.0) {
                inherited.push(found);
            }
        }
        if inherited.iter().all(|(v, _)| matches!(v, Value::Number(_))) {
            inherited.sort_by(|(a, _), (b, _)| match (a, b) {
                (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
                _ => std::cmp::Ordering::Equal,
            });
        }
        let later = self.later(scope, leaf, desk);
        Shown {
            own,
            inherited,
            later,
        }
    }

    fn reduced(&self, scope: Scope, leaf: Leaf) -> Option<Rc<Read>> {
        if let Some(found) = self.without.borrow().get(&(scope, leaf)) {
            return Some(found.clone());
        }
        let path = leaf_path(scope, leaf);
        let text = text::remove(&self.text, &path, scope_path(scope).len());
        let read = Rc::new(Read::new(self.parsed(&text).ok()?));
        self.without
            .borrow_mut()
            .insert((scope, leaf), read.clone());
        Some(read)
    }

    fn later(&self, scope: Scope, leaf: Leaf, desk: &Desk) -> Vec<usize> {
        let places = self.places();
        let first = places.first_rule();
        let effects = self.read.effects();
        let from = match scope {
            Scope::All => 0,
            Scope::Rule(i) => i + 1,
        };
        let mine = self.kinds(scope, desk);
        (from..self.rule_count())
            .filter(|&i| {
                let at = first + i;
                source::sets(&self.read.looks.rules[at], &effects[at], leaf)
            })
            .filter(|&i| match scope {
                Scope::All => true,
                Scope::Rule(own) => {
                    let theirs = self.kinds(Scope::Rule(i), desk);
                    mine.iter().chain(&theirs).any(|facts| {
                        let holding = self.read.looks.holding(facts);
                        holding[first + own] && holding[first + i]
                    })
                }
            })
            .collect()
    }

    /// What a window looks like now.
    pub fn look(&self, window: &Window, hour: u32) -> Look {
        let facts = Self::window_facts(window, window.focused, hour);
        self.read.looks.look(&self.read.looks.holding(&facts))
    }

    /// Whether a spring table stands in the same table as this time, so redrawn refuses a time beside it.
    pub fn has_spring_beside(&self, scope: Scope, leaf: Leaf) -> bool {
        let mut path = leaf_path(scope, leaf);
        match leaf.kind() {
            Kind::Act(_, "time") | Kind::Fade("time", _) => {
                path.pop();
                path.push("curve".into());
            }
            Kind::Single(_) => path.push("curve".into()),
            _ => return false,
        }
        matches!(text::get(&self.text, &path), Some(Value::Table(_)))
    }

    /// What a scope itself makes of a window, for a small picture of it, and the open window that it is taken from: one
    /// that other rules leave alone if there is any. Rules after it do not count.
    pub fn picture(&self, scope: Scope, desk: &Desk) -> (Look, Option<usize>) {
        let places = self.places();
        let first = places.first_rule();
        let others = |facts: &Facts| {
            let holding = self.read.looks.holding(facts);
            let rules = (0..self.rule_count()).filter(|i| scope != Scope::Rule(*i));
            rules.filter(|i| holding[first + i]).count()
        };
        let window = match scope {
            Scope::All => None,
            Scope::Rule(i) => self.matching(i, desk).into_iter().min_by_key(|&w| {
                let window = &desk.windows[w];
                others(&Self::window_facts(window, window.focused, desk.hour))
            }),
        };
        let facts = match window {
            Some(w) => {
                let window = &desk.windows[w];
                Self::window_facts(window, window.focused, desk.hour)
            }
            None => self
                .some_kinds(scope, desk)
                .into_iter()
                .min_by_key(others)
                .expect("there is always some window"),
        };
        let mut holding = self.read.looks.holding(&facts);
        let upto = Self::upto(places, scope).min(holding.len());
        holding[upto..].fill(false);
        let mut pictures = self.read.pictures.borrow_mut();
        let look = pictures
            .entry(holding)
            .or_insert_with_key(|holding| self.read.looks.look(holding));
        (look.clone(), window)
    }

    /// The change that sets each corner by itself, or all as one again with the values of the upper left one.
    pub fn four(&self, scope: Scope, on: bool, desk: &Desk) -> Op {
        let all = ["radius", "corner"].map(|name| {
            let leaf = Leaf::of(name);
            let shown = self.shown(scope, leaf, desk);
            let now = shown.values()[0].clone();
            let value = match (on, now) {
                (true, Value::List(all)) => Value::List(all),
                (true, one) => Value::List(vec![one; 4]),
                (false, Value::List(all)) if !all.is_empty() => all[0].clone(),
                (false, one) => one,
            };
            Op::Set(scope, leaf, value)
        });
        Op::Several(all.into())
    }

    fn check_scope(text: &str, scope: Scope) -> Result<(), Refused> {
        match scope {
            Scope::Rule(i) if match_of(text, i).is_none() => Err(Refused::NoRule),
            _ => Ok(()),
        }
    }

    /// The text after a change.
    fn run(&self, old: &str, op: &Op) -> Result<String, Refused> {
        let form = |_| Refused::Form;
        Ok(match op {
            Op::Set(scope, leaf, value) => {
                Self::check_scope(old, *scope)?;
                set_leaf(old, *scope, *leaf, value)
            }
            Op::Reset(scope, leaf) => {
                Self::check_scope(old, *scope)?;
                text::remove(old, &leaf_path(*scope, *leaf), scope_path(*scope).len())
            }
            Op::Several(all) => {
                let mut text = old.to_string();
                for op in all {
                    text = self.run(&text, op)?;
                }
                text
            }
            Op::Add(condition) => {
                let line = format!("match = {}", match_value(condition).toml());
                blocks::add(old, &[line]).map_err(form)?
            }
            Op::Copy(rule) => {
                Self::check_scope(old, Scope::Rule(*rule))?;
                blocks::copy(old, *rule).map_err(form)?
            }
            Op::Remove(rule) => {
                Self::check_scope(old, Scope::Rule(*rule))?;
                blocks::remove(old, *rule).map_err(form)?
            }
            Op::Move(from, to) => {
                Self::check_scope(old, Scope::Rule(*from))?;
                Self::check_scope(old, Scope::Rule(*to))?;
                match from == to {
                    true => old.to_string(),
                    false => blocks::reorder(old, *from, *to).map_err(form)?,
                }
            }
            Op::Condition(rule, condition) => {
                Self::check_scope(old, Scope::Rule(*rule))?;
                // A form or a text that was not changed is not written again.
                let unchanged = match condition {
                    Match::Form(form) => self.form_of(*rule).as_ref() == Some(form),
                    Match::Expression(text) => self.expression(*rule) == *text,
                };
                match unchanged {
                    true => old.to_string(),
                    false => text::set(old, &match_path(*rule), 2, &match_value(condition)),
                }
            }
        })
    }

    /// Changes the settings, but not yet the file. Gives the scope to be in after it, or None if nothing changed.
    #[cfg(test)]
    pub fn apply(
        &mut self,
        op: Op,
        page: Page,
        gesture: Gesture,
    ) -> Result<Option<Scope>, Refused> {
        self.apply_from(op, Scope::All, page, gesture)
    }

    /// Like `apply`, remembering where the user was so undoing `Op::Add` goes back there.
    pub fn apply_from(
        &mut self,
        op: Op,
        from: Scope,
        page: Page,
        gesture: Gesture,
    ) -> Result<Option<Scope>, Refused> {
        if self.broken.is_some() {
            return Err(Refused::Broken);
        }
        let new = self.run(&self.text, &op)?;
        if new == self.text {
            return Ok(None);
        }
        let looks = self.parsed(&new).map_err(Refused::Wrong)?;
        let count = self.rule_count();
        let target = target_of(&self.text, &op);
        let (before, after, what) = whereabouts(&op, from, count);
        let at = At {
            scope: before,
            page,
            what,
        };
        self.history.push(&self.text, &new, at, after, gesture);
        self.take(new, looks);
        // Of the many values of a drag, only the last one is needed.
        let replaces = |last: &Pending| match (&last.op, &op) {
            (Some(Op::Set(s, l, v)), Op::Set(scope, leaf, value)) => {
                (s, l) == (scope, leaf)
                    && !matches!(v, Value::Table(_))
                    && !matches!(value, Value::Table(_))
            }
            _ => false,
        };
        if self.pending.last().is_some_and(replaces) {
            self.pending.pop();
        }
        self.pending.push(Pending {
            op: Some(op),
            target,
        });
        self.replayed = None;
        Ok(Some(after))
    }

    fn take(&mut self, text: String, looks: Looks) {
        self.text = text;
        self.read = Read::new(looks);
        self.without.get_mut().clear();
    }

    /// Where the next step back would change something. None if there is none.
    pub fn undoes(&self) -> Option<At> {
        self.history.undoes().filter(|_| self.broken.is_none())
    }

    pub fn redoes(&self) -> Option<At> {
        self.history.redoes().filter(|_| self.broken.is_none())
    }

    /// Goes one step back, and says where that changed something.
    pub fn undo(&mut self) -> Option<At> {
        self.travel(History::undo)
    }

    pub fn redo(&mut self) -> Option<At> {
        self.travel(History::redo)
    }

    fn travel(&mut self, go: fn(&mut History, &str) -> Option<(String, At)>) -> Option<At> {
        if self.broken.is_some() {
            return None;
        }
        let (text, at) = go(&mut self.history, &self.text)?;
        // It was good when it was there.
        let looks = self.parsed(&text).ok()?;
        self.take(text, looks);
        self.pending.push(Pending {
            op: None,
            target: None,
        });
        self.replayed = None;
        Some(at)
    }

    fn bytes(&self) -> Vec<u8> {
        file::with_bom(self.bom, &self.text)
    }

    /// Reads the file again if it is not as it was left. The caller asks now and then.
    pub fn check(&mut self) -> Outside {
        match file::read(&self.path) {
            Ok(bytes) if bytes != self.disk || self.is_unreadable() => Outside {
                changed: true,
                lost: self.load(bytes),
            },
            // It may be in use for a moment. The next time will do.
            _ => Outside::default(),
        }
    }

    fn is_unreadable(&self) -> bool {
        matches!(&self.broken, Some(m) if matches!(m.why, Why::Unreadable(_)))
    }

    /// Takes what is in the file, with what is not saved yet on top. How much of that could not be.
    fn load(&mut self, disk: Option<Vec<u8>>) -> usize {
        self.disk = disk;
        self.history.clear();
        self.replayed = None;
        let bytes = self.disk.as_deref().unwrap_or_default();
        let (bom, bytes) = file::split_bom(bytes);
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) => {
                let good = &bytes[..e.valid_up_to()];
                self.broken = Some(Mistake {
                    line: good.iter().filter(|b| **b == b'\n').count() + 1,
                    text: String::new(),
                    why: Why::NotUtf8,
                });
                return 0;
            }
        };
        let looks = match self.parsed(text) {
            Ok(looks) => looks,
            // What is not saved waits until the file is good again.
            Err(mistake) => {
                self.broken = Some(mistake);
                return 0;
            }
        };
        self.broken = None;
        self.bom = bom;
        self.take(text.to_string(), looks);
        self.put_on_top()
    }

    fn put_on_top(&mut self) -> usize {
        let pending = std::mem::take(&mut self.pending);
        // After an undo, what stands before it is not wanted as it was.
        if pending.iter().any(|p| p.op.is_none()) {
            return pending.len();
        }
        let mut lost = 0;
        let mut last = None;
        for Pending { op, target } in pending {
            let op = op.and_then(|op| found_again(&self.text, op, target.as_ref()));
            let done = op.and_then(|op| {
                let count = self.rule_count();
                let text = self.run(&self.text, &op).ok()?;
                let looks = self.parsed(&text).ok()?;
                let (_, after, _) = whereabouts(&op, Scope::All, count);
                self.take(text, looks);
                Some((op, after))
            });
            match done {
                Some((op, after)) => {
                    last = Some(after);
                    self.pending.push(Pending {
                        op: Some(op),
                        target,
                    });
                }
                None => {
                    last = None;
                    lost += 1;
                }
            }
        }
        self.replayed = last;
        lost
    }

    /// Writes the settings to the file, if they differ from it. If someone else has changed the file, that is read
    /// first, and only what can be put on top of it is written. What happened outside is always reported.
    pub fn save(&mut self) -> (Outside, Result<(), SaveError>) {
        let now = match file::read(&self.path) {
            Ok(now) => now,
            Err(_) => return (Outside::default(), Err(SaveError::Io)),
        };
        let mut outside = Outside::default();
        if now != self.disk || self.is_unreadable() {
            outside = Outside {
                changed: true,
                lost: self.load(now),
            };
        }
        if self.broken.is_some() {
            return (outside, Err(SaveError::Broken));
        }
        let bytes = self.bytes();
        let same = match &self.disk {
            Some(disk) => *disk == bytes,
            None => self.text.is_empty(),
        };
        if !same {
            if file::write(&self.path, &bytes).is_err() {
                return (outside, Err(SaveError::Io));
            }
            self.disk = Some(bytes);
        }
        self.pending.clear();
        (outside, Ok(()))
    }
}

fn unreadable(e: &io::Error) -> Mistake {
    Mistake {
        line: 0,
        text: String::new(),
        why: Why::Unreadable(e.to_string()),
    }
}

fn match_value(condition: &Match) -> Value {
    match condition {
        Match::Form(form) => form.write(),
        Match::Expression(text) => Value::text(text),
    }
}

fn set_leaf(old: &str, scope: Scope, leaf: Leaf, value: &Value) -> String {
    let mut value = value.clone().cleaned();
    let scope_len = scope_path(scope).len();
    let mut path = leaf_path(scope, leaf);
    // One colour says both.
    if leaf.name() == "border_color"
        && let Value::List(both) = &value
        && let [top, bottom] = &both[..]
        && top == bottom
    {
        value = top.clone();
    }
    if let Kind::Single(_) = leaf.kind()
        && let Value::Number(time) = value
    {
        // With a table of its own, only the time in it is another one.
        if matches!(text::get(old, &path), Some(Value::Table(_))) {
            path.push("time".into());
        } else if time == 0.0 {
            value = Value::text("none");
        }
    }
    let mut new = text::set(old, &path, scope_len, &value);
    // A spring takes the time that it needs, so there can be none beside it.
    let parts = leaf.parts();
    if parts.len() > 1 && parts.last() == Some(&"curve") && matches!(value, Value::Table(_)) {
        path.pop();
        path.push("time".into());
        new = text::remove(&new, &path, scope_len);
    }
    new
}

/// The scope before and after a change, and what it is about. `count` is how many rules there were before.
fn whereabouts(op: &Op, from: Scope, count: usize) -> (Scope, Scope, What) {
    let rule = Scope::Rule;
    match op {
        Op::Set(scope, leaf, _) | Op::Reset(scope, leaf) => (*scope, *scope, What::Setting(*leaf)),
        Op::Several(all) => all
            .first()
            .map_or((Scope::All, Scope::All, What::Condition), |first| {
                whereabouts(first, from, count)
            }),
        Op::Add(_) => (from, rule(count), What::Added),
        Op::Copy(i) => (rule(*i), rule(i + 1), What::Copied),
        Op::Remove(i) => {
            let next = match count {
                0 | 1 => Scope::All,
                // The one below it in the list, where the last one of the file is on top.
                _ => rule(i.saturating_sub(1)),
            };
            (rule(*i), next, What::Removed)
        }
        Op::Move(from, to) => (rule(*from), rule(*to), What::Moved),
        Op::Condition(i, _) => (rule(*i), rule(*i), What::Condition),
    }
}

/// The rule that a change is about.
fn rule_of(op: &Op) -> Option<usize> {
    match op {
        Op::Set(Scope::Rule(i), ..) | Op::Reset(Scope::Rule(i), _) => Some(*i),
        Op::Copy(i) | Op::Remove(i) | Op::Move(i, _) | Op::Condition(i, _) => Some(*i),
        Op::Several(all) => all.first().and_then(rule_of),
        _ => None,
    }
}

fn target_of(text: &str, op: &Op) -> Option<Value> {
    match_of(text, rule_of(op)?)
}

/// The change, about the same rule in a text that others have changed. None if that rule cannot be told.
fn found_again(text: &str, op: Op, target: Option<&Value>) -> Option<Op> {
    let Some(old) = rule_of(&op) else {
        return Some(op);
    };
    let same: Vec<usize> = (0..)
        .map_while(|i| match_of(text, i).map(|m| (i, m)))
        .filter(|(_, m)| Some(m) == target)
        .map(|(i, _)| i)
        .collect();
    let new = match same[..] {
        [one] => one,
        _ => *same.iter().find(|i| **i == old)?,
    };
    Some(about(op, new))
}

fn about(op: Op, rule: usize) -> Op {
    let scope = Scope::Rule(rule);
    match op {
        Op::Set(Scope::Rule(_), leaf, value) => Op::Set(scope, leaf, value),
        Op::Reset(Scope::Rule(_), leaf) => Op::Reset(scope, leaf),
        Op::Copy(_) => Op::Copy(rule),
        Op::Remove(_) => Op::Remove(rule),
        Op::Move(_, to) => Op::Move(rule, to),
        Op::Condition(_, condition) => Op::Condition(rule, condition),
        Op::Several(all) => Op::Several(all.into_iter().map(|op| about(op, rule)).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests;
