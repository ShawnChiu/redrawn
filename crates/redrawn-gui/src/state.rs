//! What the panel knows and where in it the user is. Whatever changes a setting goes through here.
use crate::link::{News, Why};
use crate::model::{
    At, Desk, Gesture, KEYS, Leaf, Match, Model, Op, Page, Refused, SaveError, Scope, Shown, Value,
    What, Window,
};
use crate::names;
use crate::start::{self, Ended, Start, Startup};
use crate::words::{W, say, t};
use futures::channel::oneshot;
use gpui::{App, Context, PathPromptOptions, SharedString, Task};
use redrawn_config::RUNS_ALREADY;
use redrawn_config::look::Act;
use redrawn_config::pipe::{Ask, Listed, Report, Status};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// How often the file and the windows are looked at.
const LOOK: Duration = Duration::from_millis(500);
/// While minimized or hidden, look at the file rarely.
const LOOK_HIDDEN: Duration = Duration::from_secs(2);
/// A row that an undo has changed is framed for so long.
const FLASH: Duration = Duration::from_millis(1200);
/// Whoever reads the file just now, such as a virus scanner, is out of the way again after a few of these.
const SOON: Duration = Duration::from_millis(20);
/// So often is it tried without a word.
const TRIES: u32 = 5;
/// Whoever starts redrawn hears of it long before that, or never.
const PATIENCE: Duration = Duration::from_secs(10);
/// Until then, this is how often it is looked whether redrawn has ended.
const LOOK_STARTING: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq)]
pub enum Redrawn {
    /// Nobody knows yet.
    Unknown,
    Gone(Why),
    Here(Status),
}

/// What the panel does beyond itself and the settings file.
pub struct Reach {
    /// How redrawn is asked for something. What it says comes through `State::hear`.
    pub ask: Box<dyn Fn(Ask)>,
    /// Starts redrawn, and tells it of `config`.
    pub start: fn(Option<&Path>) -> Start,
    /// The settings file that the panel was told of, if it was.
    pub config: Option<PathBuf>,
    /// Where redrawn writes what goes wrong, if that is known.
    pub log: Option<PathBuf>,
    /// Whether redrawn starts with Windows, and how to change that.
    pub startup: fn() -> io::Result<Startup>,
    pub set_startup: fn(bool) -> io::Result<()>,
    /// Whether it may ask for files, open them, and see what was copied.
    pub outside: bool,
}

impl Reach {
    pub fn new(ask: impl Fn(Ask) + 'static) -> Self {
        Self {
            ask: Box::new(ask),
            start: start::start,
            config: None,
            log: None,
            startup: start::startup,
            set_startup: start::set_startup,
            outside: true,
        }
    }

    /// For tests, which must neither start the user's redrawn nor change how Windows starts, nor be in the way.
    pub fn only_asks(ask: impl Fn(Ask) + 'static) -> Self {
        Self {
            start: |_| Start::Missing,
            startup: || Ok(Startup::default()),
            set_startup: |_| Ok(()),
            outside: false,
            ..Self::new(ask)
        }
    }

    /// Asks the user to choose one file, unless the panel stays inside itself.
    pub fn pick_file(
        &self,
        cx: &App,
    ) -> Option<oneshot::Receiver<anyhow::Result<Option<Vec<PathBuf>>>>> {
        self.outside.then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        })
    }

    /// The log, once there is one: it comes with the first start of redrawn.
    pub fn written_log(&self) -> Option<&Path> {
        self.log.as_deref().filter(|file| file.is_file())
    }

    /// Opens a file in the user's editor, unless the panel stays inside itself.
    pub fn open_file(&self, path: &Path, cx: &App) {
        if self.outside {
            cx.open_with_system(path);
        }
    }

    pub fn open_log(&self, cx: &App) {
        if let Some(file) = self.written_log() {
            self.open_file(file, cx);
        }
    }
}

/// Why redrawn has not started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unstarted {
    /// It is not where the panel is.
    Missing,
    /// What Windows says.
    Failed(String),
    /// It was started, but nobody has heard of it since.
    Silent,
    /// It was started, and ended before anybody had heard of it.
    Ended,
}

/// What there is beside the list, or instead of all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Pages,
    /// Adding a new rule from a window or a starter condition.
    Add,
    /// Editing the condition of the chosen rule.
    Condition,
    /// The settings of the panel itself.
    Settings,
}

/// What went wrong with the file, other than a mistake in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NotSaved,
    /// Changes of ours are gone, because the file was changed by someone else.
    Lost,
}

/// The chosen rule and its condition before the model reads the file again.
struct Chosen {
    scope: Scope,
    condition: Option<Value>,
    view_condition: Option<(usize, String)>,
}

pub struct State {
    model: Model,
    pub reach: Reach,
    redrawn: Redrawn,
    /// As long as redrawn is awaited, which was started a moment ago.
    starting: Option<Task<()>>,
    unstarted: Option<Unstarted>,
    /// Without the windows as long as redrawn has not listed them.
    desk: Desk,
    lists_windows: bool,
    scope: Scope,
    page: Page,
    view: View,
    /// Whether what is under Advanced is open.
    pub advanced: bool,
    flashes: u64,
    flash: Option<(u64, Leaf)>,
    /// The setting that the user is to go on with under Advanced.
    pub wanted: Option<Leaf>,
    /// The corner that is drawn by hand, if the four are not the same.
    pub corner: usize,
    /// The curve that the curve editor on Motion is about (`curve` or `<act>.curve`).
    pub curve: Leaf,
    trouble: Option<Trouble>,
    /// Whether the file writes rules as `rule = [...]`, so reordering, copying and deleting are refused.
    rule_form_refused: bool,
    /// redrawn's settings file, normalized, if it is not ours. Kept, because telling it takes a look at the disk.
    other_file: Option<String>,
    /// The one of these that the user does not want to hear about any more in this visit.
    other_file_dismissed: Option<String>,
    /// Spoken to screen readers after an action. Each gets a fresh id so repeating the same words still speaks.
    announcements: u64,
    announcement: Option<(u64, SharedString)>,
    /// The animation that redrawn could not show when it was asked to.
    unplayed: Option<Act>,
    start: Instant,
    gestures: u64,
    previews: u32,
    /// Whether pending changes should be written as soon as the file allows (false mid-drag or mid-typing).
    wants_save: bool,
    /// How often saving has failed since it last worked.
    failures: u32,
    /// Whether redrawn may currently hold an unsaved preview from us.
    previewing: bool,
    /// Whether the panel window is visible and not minimized.
    in_sight: bool,
    saving: Option<Task<()>>,
    fading: Option<Task<()>>,
    _looking: Task<()>,
}

impl State {
    pub fn new(model: Model, reach: Reach, cx: &mut Context<Self>) -> Self {
        let mut state = Self {
            model,
            reach,
            redrawn: Redrawn::Unknown,
            starting: None,
            unstarted: None,
            desk: Desk {
                hour: hour(),
                ..Default::default()
            },
            lists_windows: false,
            scope: Scope::All,
            page: Page::Shape,
            view: View::Pages,
            advanced: false,
            flashes: 0,
            flash: None,
            wanted: None,
            corner: 0,
            curve: Leaf::of("curve"),
            trouble: None,
            rule_form_refused: false,
            other_file: None,
            other_file_dismissed: None,
            announcements: 0,
            announcement: None,
            unplayed: None,
            start: cx.background_executor().now(),
            gestures: 0,
            previews: 0,
            wants_save: false,
            failures: 0,
            previewing: false,
            in_sight: true,
            saving: None,
            fading: None,
            _looking: Task::ready(()),
        };
        state.start_looking(cx);
        state
    }

    fn start_looking(&mut self, cx: &mut Context<Self>) {
        let every = if self.in_sight { LOOK } else { LOOK_HIDDEN };
        self._looking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
                if this.update(cx, |this, cx| this.look(cx)).is_err() {
                    break;
                }
            }
        });
    }

    /// Tells whether the panel window is in sight (not minimized or hidden).
    pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
        if self.in_sight == in_sight {
            return;
        }
        self.in_sight = in_sight;
        self.start_looking(cx);
        if in_sight {
            self.look(cx);
        }
    }

    /// Every page but the panel's own settings shows something that goes by the windows.
    fn needs_windows(&self) -> bool {
        self.view != View::Settings
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn redrawn(&self) -> &Redrawn {
        &self.redrawn
    }

    pub fn is_starting(&self) -> bool {
        self.starting.is_some()
    }

    pub fn unstarted(&self) -> Option<&Unstarted> {
        self.unstarted.as_ref()
    }

    /// Whether redrawn is not there, so that the panel can start it.
    pub fn can_start(&self) -> bool {
        self.redrawn == Redrawn::Gone(Why::NotRunning) && !self.is_starting()
    }

    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.unstarted = match (self.reach.start)(self.reach.config.as_deref()) {
            Start::Started(ended) => {
                self.starting = Some(Self::wait_for_redrawn(ended, cx));
                None
            }
            Start::Missing => Some(Unstarted::Missing),
            Start::Failed(e) => Some(Unstarted::Failed(e.to_string())),
        };
        cx.notify();
    }

    /// Gives up when there is no more hope. Whoever hears of redrawn before that drops this.
    fn wait_for_redrawn(ended: Ended, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let begin = cx.background_executor().now();
            let mut ended = Some(ended);
            let why = loop {
                cx.background_executor().timer(LOOK_STARTING).await;
                match ended.as_mut().and_then(|ended| ended()) {
                    // Someone else has started one at the same time, and that will be heard of just as well.
                    Some(status) if status.code() == Some(RUNS_ALREADY) => ended = None,
                    Some(_) => break Unstarted::Ended,
                    None => {}
                }
                if cx.background_executor().now() - begin >= PATIENCE {
                    break Unstarted::Silent;
                }
            };
            let _ = this.update(cx, |this, cx| {
                (this.starting, this.unstarted) = (None, Some(why));
                cx.notify();
            });
        })
    }

    pub fn trouble(&self) -> Option<Trouble> {
        self.trouble
    }

    pub fn rule_form_refused(&self) -> bool {
        self.rule_form_refused
    }

    /// `(redrawn's file, panel's file)` when redrawn runs with another settings file than ours, unless dismissed.
    pub fn other_file(&self) -> Option<(&str, &Path)> {
        let Redrawn::Here(status) = &self.redrawn else {
            return None;
        };
        if self.other_file.is_none() || self.other_file == self.other_file_dismissed {
            return None;
        }
        Some((status.file.as_deref()?, self.model.path()))
    }

    /// Hides the other-file notice for this visit.
    pub fn dismiss_other_file(&mut self, cx: &mut Context<Self>) {
        if self.other_file_dismissed != self.other_file {
            self.other_file_dismissed = self.other_file.clone();
            cx.notify();
        }
    }

    pub fn announcement(&self) -> Option<(u64, &SharedString)> {
        self.announcement.as_ref().map(|(seq, text)| (*seq, text))
    }

    fn announce(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.announcements += 1;
        self.announcement = Some((self.announcements, text));
        cx.notify();
    }

    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    /// None as long as nobody knows which windows there are.
    pub fn windows_of(&self, rule: usize) -> Option<Vec<&Window>> {
        let all = self.model.matching(rule, &self.desk);
        self.lists_windows
            .then(|| all.into_iter().map(|i| &self.desk.windows[i]).collect())
    }

    pub fn lists_windows(&self) -> bool {
        self.lists_windows
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn go(&mut self, view: View, cx: &mut Context<Self>) {
        if view == View::Condition
            && !matches!(self.scope, Scope::Rule(i) if i < self.model.rule_count())
        {
            return;
        }
        if view == self.view {
            return;
        }
        let was_needed = self.needs_windows();
        self.view = view;
        if !was_needed && self.needs_windows() {
            self.ask_list();
        }
        cx.notify();
    }

    pub fn is_wanted(&self, leaf: Leaf) -> bool {
        self.wanted == Some(leaf)
    }

    /// Goes on with a setting where there is more to it.
    pub fn open_advanced(&mut self, leaf: Leaf, cx: &mut Context<Self>) {
        if leaf.name().rsplit('.').next() == Some("curve") {
            self.curve = leaf;
        }
        (self.advanced, self.wanted) = (true, Some(leaf));
        cx.notify();
    }

    pub fn framed_seq(&self, leaf: Leaf) -> Option<u64> {
        self.flash
            .filter(|(_, framed)| *framed == leaf)
            .map(|(seq, _)| seq)
    }

    /// The setting that an undo has just changed.
    pub fn framed(&self) -> Option<Leaf> {
        self.flash.map(|(_, leaf)| leaf)
    }

    pub fn shown(&self, leaf: Leaf) -> Shown {
        self.model.shown(self.scope, leaf, &self.desk)
    }

    /// Nothing can be changed while the file has a mistake.
    pub fn is_locked(&self) -> bool {
        self.model.broken().is_some()
    }

    pub fn select(&mut self, scope: Scope, cx: &mut Context<Self>) {
        let scope = match scope {
            Scope::Rule(i) if i >= self.model.rule_count() => Scope::All,
            other => other,
        };
        if scope != self.scope || self.view != View::Pages {
            (self.scope, self.view, self.flash, self.unplayed) = (scope, View::Pages, None, None);
            cx.notify();
        }
    }

    pub fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        if page != self.page {
            (self.page, self.flash, self.unplayed) = (page, None, None);
            cx.notify();
        }
    }

    /// For changes that belong together until `settle`, as those of one drag.
    pub fn new_drag(&mut self) -> Gesture {
        self.gestures += 1;
        Gesture::Drag(self.gestures)
    }

    pub fn key(&self, cx: &App) -> Gesture {
        Gesture::Keys(cx.background_executor().now() - self.start)
    }

    /// Is seen at once. It is saved at once as well, but for a drag that is with `settle`, and for keys when they rest.
    pub fn change(
        &mut self,
        op: Op,
        gesture: Gesture,
        cx: &mut Context<Self>,
    ) -> Result<(), Refused> {
        self.change_on(op, self.page, gesture, cx)?;
        Ok(())
    }

    /// Returns whether this change was lost to an outside edit of the file.
    fn change_on(
        &mut self,
        op: Op,
        page: Page,
        gesture: Gesture,
        cx: &mut Context<Self>,
    ) -> Result<bool, Refused> {
        let before = self.chosen();
        let Some(scope) = self.model.apply_from(op, self.scope, page, gesture)? else {
            return Ok(false);
        };
        (self.scope, self.flash, self.unplayed) = (scope, None, None);
        if self.trouble == Some(Trouble::Lost) {
            self.trouble = None;
        }
        let mut lost = false;
        match gesture {
            Gesture::Once => {
                let after_cond = self.condition_snapshot();
                let outside = self.save_from(before, after_cond, true, cx);
                if !outside.changed {
                    self.preview();
                } else if !self.is_locked() && self.model.replayed().is_none() {
                    lost = true;
                }
            }
            Gesture::Keys(_) => {
                self.wants_save = false;
                self.preview();
                self.save_later(KEYS, cx);
            }
            // Not in the middle of it.
            Gesture::Drag(_) => {
                self.wants_save = false;
                self.saving = None;
                self.preview();
            }
        }
        cx.notify();
        Ok(lost)
    }

    /// Changes the condition of a rule, keeping that rule chosen and remembering the condition page for undo.
    pub fn set_condition(
        &mut self,
        rule: usize,
        condition: Match,
        gesture: Gesture,
        cx: &mut Context<Self>,
    ) -> Result<(), Refused> {
        self.change_on(Op::Condition(rule, condition), Page::Condition, gesture, cx)?;
        Ok(())
    }

    /// The same for one setting of the scope that is shown.
    pub fn set(
        &mut self,
        leaf: Leaf,
        value: Value,
        gesture: Gesture,
        cx: &mut Context<Self>,
    ) -> Result<(), Refused> {
        self.change(Op::Set(self.scope, leaf, value), gesture, cx)
    }

    fn rule_name(&self, rule: usize, cx: &App) -> SharedString {
        self.model
            .rules()
            .get(rule)
            .map(|info| names::rule(&info.name, cx))
            .unwrap_or_default()
    }

    fn change_rule(&mut self, op: Op, cx: &mut Context<Self>) -> bool {
        match self.change_on(op, self.page, Gesture::Once, cx) {
            Ok(lost) => {
                self.rule_form_refused = false;
                !lost && !self.is_locked()
            }
            Err(Refused::Form) => {
                self.rule_form_refused = true;
                self.announce(t(W::RulesAreArray, cx), cx);
                cx.notify();
                false
            }
            Err(_) => false,
        }
    }

    pub fn add_rule(&mut self, condition: Match, cx: &mut Context<Self>) -> bool {
        if self.is_locked() {
            return false;
        }
        if self.change_rule(Op::Add(condition), cx) {
            self.view = View::Pages;
            if let Scope::Rule(i) = self.scope {
                let name = self.rule_name(i, cx);
                self.announce(say(W::RuleAdded, &[("name", &name)], cx), cx);
            }
            return true;
        }
        false
    }

    pub fn ask_list(&self) {
        if matches!(self.redrawn, Redrawn::Here(_)) && self.in_sight {
            (self.reach.ask)(Ask::List);
        }
    }

    pub fn move_rule(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let count = self.model.rule_count();
        if self.is_locked() || from == to || from >= count || to >= count {
            return;
        }
        let name = self.rule_name(from, cx);
        if self.change_rule(Op::Move(from, to), cx) {
            let count = self.model.rule_count();
            if to >= count {
                return;
            }
            // Also if both are the same and nothing has changed in the file, such as with a new copy.
            self.scope = Scope::Rule(to);
            // As it is in the list, where the last one of the file is on top.
            let said = say(
                W::RuleMoved,
                &[
                    ("name", &name),
                    ("position", &(count - to).to_string()),
                    ("total", &count.to_string()),
                ],
                cx,
            );
            self.announce(said, cx);
        }
    }

    pub fn copy_rule(&mut self, rule: usize, cx: &mut Context<Self>) {
        if self.is_locked() || rule >= self.model.rule_count() {
            return;
        }
        let name = self.rule_name(rule, cx);
        if self.change_rule(Op::Copy(rule), cx) {
            self.announce(say(W::RuleCopied, &[("name", &name)], cx), cx);
        }
    }

    pub fn remove_rule(&mut self, rule: usize, cx: &mut Context<Self>) {
        if self.is_locked() || rule >= self.model.rule_count() {
            return;
        }
        let name = self.rule_name(rule, cx);
        if self.change_rule(Op::Remove(rule), cx) {
            if self.view == View::Condition {
                self.view = View::Pages;
            }
            self.announce(say(W::RuleDeleted, &[("name", &name)], cx), cx);
        }
    }

    /// A drag has ended.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
    }

    fn save_later(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                this.save(cx);
            });
        }));
    }

    /// When there is no later.
    pub fn save_at_last(&mut self, cx: &mut Context<Self>) {
        for _ in 0..TRIES {
            self.save(cx);
            if !self.model.has_pending() {
                break;
            }
            std::thread::sleep(SOON);
        }
    }

    /// Snapshot of the rule that `View::Condition` is currently editing, if any.
    fn condition_snapshot(&self) -> Option<(usize, String)> {
        if self.view != View::Condition {
            return None;
        }
        let Scope::Rule(i) = self.scope else {
            return None;
        };
        Some((self.model.rule_count(), self.model.expression(i)))
    }

    fn chosen(&self) -> Chosen {
        let condition = match self.scope {
            Scope::Rule(i) => self.model.rule_match(i),
            Scope::All => None,
        };
        Chosen {
            scope: self.scope,
            condition,
            view_condition: self.condition_snapshot(),
        }
    }

    fn follow(&self, chosen: &Chosen) -> Scope {
        match (chosen.scope, &chosen.condition) {
            (Scope::Rule(old), Some(target)) => self
                .model
                .find_rule(old, target)
                .map_or(Scope::All, Scope::Rule),
            _ => Scope::All,
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> crate::model::Outside {
        let chosen = self.chosen();
        self.save_from(chosen, None, false, cx)
    }

    fn save_from(
        &mut self,
        chosen: Chosen,
        after_cond: Option<(usize, String)>,
        use_replayed: bool,
        cx: &mut Context<Self>,
    ) -> crate::model::Outside {
        self.saving = None;
        if !self.model.has_pending() {
            self.wants_save = false;
            return Default::default();
        }
        self.wants_save = true;
        let old_trouble = self.trouble;
        let (outside, done) = self.model.save();
        if outside.changed {
            self.changed_outside(outside, chosen, after_cond, true, use_replayed);
        }
        let trouble = match done {
            Ok(()) => {
                (self.wants_save, self.failures) = (false, 0);
                if !outside.changed {
                    self.previewing = false;
                }
                if outside.lost > 0 {
                    Some(Trouble::Lost)
                } else if self.trouble == Some(Trouble::NotSaved) {
                    None
                } else {
                    self.trouble
                }
            }
            // What is wrong with it is said by itself.
            Err(SaveError::Broken) => None,
            Err(SaveError::Io) => {
                self.failures = (self.failures + 1).min(TRIES);
                if self.failures < TRIES {
                    self.save_later(SOON, cx);
                    self.trouble
                } else {
                    // From now on `look` tries again.
                    Some(Trouble::NotSaved)
                }
            }
        };
        if !self.model.has_pending() {
            self.wants_save = false;
        }
        self.trouble = trouble;
        if outside.changed || self.trouble != old_trouble {
            cx.notify();
        }
        outside
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let before = self.chosen();
        let at = self.model.undo();
        self.go_to(at, before, cx);
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        let before = self.chosen();
        let at = self.model.redo();
        self.go_to(at, before, cx);
    }

    /// To where something was changed, or nobody would see what an undo has done.
    fn go_to(&mut self, at: Option<At>, before: Chosen, cx: &mut Context<Self>) {
        let Some(At { scope, page, what }) = at else {
            return;
        };
        let outside = self.save_from(before, None, false, cx);
        if outside.changed {
            cx.notify();
            return;
        }
        self.scope = scope;
        if page == Page::Condition && matches!(scope, Scope::Rule(i) if i < self.model.rule_count())
        {
            self.view = View::Condition;
        } else {
            (self.page, self.view) = (page, View::Pages);
        }
        self.unplayed = None;
        self.preview();
        self.flash = match what {
            What::Setting(leaf) => {
                self.flashes += 1;
                Some((self.flashes, leaf))
            }
            _ => None,
        };
        self.fading = self.flash.map(|_| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FLASH).await;
                let _ = this.update(cx, |this, cx| {
                    this.flash = None;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    fn preview(&mut self) {
        if self.is_locked() {
            return;
        }
        self.previews = self.previews.wrapping_add(1);
        self.previewing = self.model.has_pending();
        (self.reach.ask)(Ask::Preview {
            number: self.previews,
            text: self.model.text().to_string(),
        });
    }

    /// Whether redrawn is to draw.
    pub fn power(&self, on: bool) {
        (self.reach.ask)(Ask::On(on));
    }

    /// Whether windows are to be seen as they are, for as long as a button is held.
    pub fn peek(&self, on: bool) {
        (self.reach.ask)(Ask::Hold(on));
    }

    /// Whether the windows of the scope are left as Windows draws them.
    pub fn is_plain(&self) -> bool {
        let shown = self.shown(Leaf::of("plain"));
        shown.values().iter().all(|v| **v == Value::Bool(true))
    }

    pub fn set_plain(&mut self, on: bool, cx: &mut Context<Self>) {
        let leaf = Leaf::of("plain");
        let inherited = &self.shown(leaf).inherited;
        // As little as that takes.
        let op = match inherited.iter().all(|(v, _)| *v == Value::Bool(on)) {
            true => Op::Reset(self.scope, leaf),
            false => Op::Set(self.scope, leaf, Value::Bool(on)),
        };
        let _ = self.change(op, Gesture::Once, cx);
    }

    /// The window to show an animation on: of those that the scope is for, the front one that has it. Or why there is none.
    pub fn to_play(&self, act: Act) -> Result<&Window, W> {
        match &self.redrawn {
            Redrawn::Here(status) if status.on => {}
            Redrawn::Here(_) => return Err(W::Paused),
            _ => return Err(W::Stopped),
        }
        let all = match self.scope {
            Scope::All => self.desk.windows.iter().collect(),
            Scope::Rule(i) => self.windows_of(i).unwrap_or_default(),
        };
        if all.is_empty() {
            return Err(W::NoPlay);
        }
        let has_it = |window: &&Window| {
            let look = self.model.look(window, self.desk.hour);
            !look.plain && look.change(act).time() > 0.
        };
        all.into_iter().find(has_it).ok_or(W::NoSuchAnimation)
    }

    /// By the settings as they are now, which redrawn has been told of with every change.
    pub fn play(&mut self, act: Act, cx: &mut Context<Self>) {
        self.unplayed = None;
        if let Ok(window) = self.to_play(act) {
            let window = window.id;
            (self.reach.ask)(Ask::Play { window, act });
        }
        cx.notify();
    }

    pub fn unplayed(&self) -> Option<Act> {
        self.unplayed
    }

    pub fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Here => {
                // redrawn reads the file by itself unless we hold unsaved changes.
                if self.model.has_pending() && !self.is_locked() {
                    self.preview();
                }
                if self.in_sight && self.needs_windows() {
                    (self.reach.ask)(Ask::List);
                }
                return;
            }
            News::Gone(why) => {
                let changed = self.redrawn != Redrawn::Gone(why)
                    || self.lists_windows
                    || !self.desk.windows.is_empty()
                    || (why != Why::NotRunning
                        && (self.starting.is_some() || self.unstarted.is_some()));
                self.previewing = false;
                self.redrawn = Redrawn::Gone(why);
                if why != Why::NotRunning {
                    (self.starting, self.unstarted) = (None, None);
                }
                self.lists_windows = false;
                self.desk.windows.clear();
                if !changed {
                    return;
                }
            }
            News::Report(Report::Status(status)) => {
                let same = matches!(&self.redrawn, Redrawn::Here(old) if *old == status)
                    && self.starting.is_none()
                    && self.unstarted.is_none();
                if same {
                    return;
                }
                if !matches!(&self.redrawn, Redrawn::Here(old) if old.file == status.file) {
                    let file = status.file.as_deref().filter(|file| !file.is_empty());
                    let ours = normalized_path(self.model.path());
                    self.other_file = file
                        .map(|file| normalized_path(Path::new(file)))
                        .filter(|file| *file != ours);
                }
                self.redrawn = Redrawn::Here(status);
                (self.starting, self.unstarted) = (None, None);
            }
            News::Report(Report::Windows(all)) => {
                let all: Vec<_> = all.into_iter().map(window).collect();
                if self.lists_windows && all == self.desk.windows {
                    return;
                }
                self.lists_windows = true;
                self.desk.windows = all;
            }
            News::Report(Report::Played { act, begins, .. }) => {
                let unplayed = (!begins).then_some(act);
                if self.unplayed == unplayed {
                    return;
                }
                self.unplayed = unplayed;
            }
            News::Report(Report::Previewed { .. }) => return,
        }
        cx.notify();
    }

    /// At the file, the windows and the clock.
    fn look(&mut self, cx: &mut Context<Self>) {
        if self.in_sight && self.needs_windows() {
            self.ask_list();
        }
        let chosen = self.chosen();
        let outside = self.model.check();
        if outside.changed {
            self.changed_outside(outside, chosen, None, false, false);
        }
        if self.wants_save && self.model.has_pending() && !self.is_locked() && self.saving.is_none()
        {
            self.save(cx);
        }
        let hour = hour();
        if outside.changed || hour != self.desk.hour {
            self.desk.hour = hour;
            cx.notify();
        }
    }

    /// The file is another one now, and there may be fewer or different rules in it.
    fn changed_outside(
        &mut self,
        outside: crate::model::Outside,
        chosen: Chosen,
        after_cond: Option<(usize, String)>,
        force_preview: bool,
        use_replayed: bool,
    ) {
        let count = self.model.rule_count();
        let replayed = if use_replayed {
            self.model.replayed()
        } else {
            None
        };
        if !self.is_locked() {
            self.scope = replayed.unwrap_or_else(|| self.follow(&chosen));
        }
        if self.view == View::Condition {
            let old_cond = if replayed.is_some() {
                after_cond
            } else {
                chosen.view_condition
            };
            let still_same = match (self.scope, old_cond) {
                (Scope::Rule(i), Some((old_count, old_expr))) => {
                    i < count && count == old_count && self.model.expression(i) == old_expr
                }
                _ => false,
            };
            if !still_same {
                self.view = View::Pages;
            }
        }
        self.flash = None;
        self.rule_form_refused = false;
        if self.is_locked() {
            self.trouble = None;
        } else if outside.lost > 0 {
            self.trouble = Some(Trouble::Lost);
        } else if self.trouble == Some(Trouble::Lost) {
            self.trouble = None;
        }
        if !self.model.has_pending() {
            self.wants_save = false;
        }
        if !self.is_locked() && (force_preview || self.model.has_pending() || self.previewing) {
            self.preview();
        }
    }
}

/// The same for all ways to name a file on Windows, regardless of case, slashes, relative segments or `\\?\`.
pub(crate) fn normalized_path(path: &Path) -> String {
    let resolved = canonical_or_absolute(path);
    let raw = resolved.to_string_lossy().replace('/', "\\");
    let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    };
    let (prefix, rest) = if let Some(tail) = stripped.strip_prefix(r"\\") {
        (r"\\", tail)
    } else {
        ("", stripped.as_str())
    };
    let mut parts: Vec<&str> = vec![];
    for seg in rest.split('\\') {
        match seg {
            "" | "." => {}
            ".." => {
                // Keep the drive letter (e.g. `C:`) at index 0.
                if parts.len() > 1 || (parts.len() == 1 && !parts[0].ends_with(':')) {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    let joined = format!("{prefix}{}", parts.join("\\"));
    joined.to_lowercase()
}

fn canonical_or_absolute(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && !parent.as_os_str().is_empty()
        && let Ok(real_parent) = std::fs::canonicalize(parent)
    {
        return real_parent.join(name);
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Shortens a long file path in the middle with `…`, keeping its start and its distinguishing tail.
pub(crate) fn shorten_middle(path: &str, max_chars: usize) -> String {
    let clean = path.replace('/', "\\");
    let clean = clean
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| clean.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or(clean);
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return clean;
    }
    let keep = max_chars - 1;
    let head = keep * 2 / 5;
    let tail = keep - head;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}…{end}")
}

fn window(listed: Listed) -> Window {
    Window {
        id: listed.window,
        exe: listed.exe,
        title: listed.title,
        dark: listed.dark,
        focused: listed.focused,
        place: listed.place,
    }
}

fn hour() -> u32 {
    unsafe { GetLocalTime() }.wHour.into()
}
