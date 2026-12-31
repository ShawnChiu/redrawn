//! A field to type in. What is typed counts after a short rest, with Enter, or when the field is left. What is wrong with
//! it is said, and until it is right the old value stays.
use super::{HEIGHT, Read, frame};
use crate::caret::Caret;
use crate::model::{Gesture, Scope};
use crate::state::State;
use crate::theme::{dip, theme};
use gpui::{
    App, AppContext as _, Context, Entity, EntityInputHandler as _, Focusable as _, Global,
};
use gpui::{Bounds, Hsla, Pixels, Styled as _, Subscription, Task, TextAlign, Window};
use gpui::{InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString};
use gpui::{WeakEntity, canvas, div, point, prelude::FluentBuilder as _, px, size};
use gpui_base::input::{
    Escape, IndentInline, InputAccessibility, InputBaseState, InputEditorStyle,
};
use gpui_base::input::{InputEvent, InputMode, InputModeKind, InputState, MoveDown, MoveUp};
use gpui_base::input::{OutdentInline, TextareaMode, TextareaState};
use std::rc::Rc;
use std::time::Duration;

/// Whoever stops typing for so long has said it.
const REST: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    /// Plain text in the UI font.
    Text,
    /// Text as in a file.
    Code,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub text: String,
    /// Instead of no text.
    pub hint: SharedString,
    /// Whether it is from somewhere else.
    pub pale: bool,
    pub disabled: bool,
}

type Write = dyn Fn(&str, Gesture, &mut App) -> Result<(), SharedString>;
type Step = dyn Fn(&str, f64) -> Option<String>;

/// What a field is about.
#[derive(Clone)]
pub struct Entry {
    /// For screen readers.
    pub name: Read<SharedString>,
    pub kind: Kind,
    pub read: Read<Reading>,
    /// Or what is wrong with it.
    pub write: Rc<Write>,
    /// What so many steps make of it, for the arrow keys.
    pub step: Option<Rc<Step>>,
}

/// Both kinds of text fields: with one line, and with more.
pub trait Lines: InputModeKind {
    fn make(window: &mut Window, cx: &mut Context<InputBaseState<Self>>) -> InputBaseState<Self>;
}

impl Lines for InputMode {
    fn make(window: &mut Window, cx: &mut Context<InputState>) -> InputState {
        InputState::new(window, cx)
    }
}

impl Lines for TextareaMode {
    fn make(window: &mut Window, cx: &mut Context<TextareaState>) -> TextareaState {
        TextareaState::new(window, cx).rows(2)
    }
}

pub struct Field<M: Lines> {
    state: Entity<State>,
    entry: Entry,
    input: Entity<InputBaseState<M>>,
    /// What stood in it before anything was typed.
    shown: String,
    /// What the value was then. A 2 while there is still "2." in the field.
    value: String,
    hint: SharedString,
    /// The scope that this was for.
    scope: Scope,
    wrong: Option<SharedString>,
    /// All that is done from one focus to the next is one step to undo.
    session: Option<Gesture>,
    resting: Option<Task<()>>,
    /// Whether a pause in the typing applies it.
    takes_pauses: bool,
    _events: Subscription,
}

impl<M: Lines> Field<M> {
    pub fn new(
        state: &Entity<State>,
        entry: Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_number = entry.kind == Kind::Number;
        let input = cx.new(|cx| {
            let mut new = M::make(window, cx);
            if is_number {
                new.set_text_align(TextAlign::Right, cx);
            }
            new
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.rest(window, cx),
            InputEvent::PressEnter { .. } => {
                this.commit(cx);
                if this.wrong.is_none() {
                    this.write_text(window, cx);
                    this.input.update(cx, |i, cx| i.select_all(window, cx));
                }
                this.state.update(cx, |state, cx| state.settle(cx));
            }
            InputEvent::Focus => this.enter(window, cx),
            InputEvent::Blur => this.leave(window, cx),
        });
        Self {
            state: state.clone(),
            entry,
            input,
            shown: String::new(),
            value: String::new(),
            hint: SharedString::default(),
            scope: state.read(cx).scope(),
            wrong: None,
            session: None,
            resting: None,
            takes_pauses: true,
            _events: events,
        }
    }

    /// Only Enter and leaving it apply what was typed, but not a pause.
    pub fn only_when_done(mut self) -> Self {
        self.takes_pauses = false;
        self
    }

    pub fn wrong(&self) -> Option<SharedString> {
        self.wrong.clone()
    }

    /// Drops any unfinished edit and shows what is set.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write_text(window, cx);
    }

    pub fn focus(&self, cx: &App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn is_typed(&self, cx: &App) -> bool {
        self.text(cx) != self.shown
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session = Some(self.state.update(cx, |state, _| state.new_drag()));
        if self.entry.kind == Kind::Number {
            self.input.update(cx, |i, cx| i.select_all(window, cx));
        }
        let this = cx.weak_entity();
        cx.set_global(Typing(Some(Rc::new(this))));
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(cx);
        // Another one may have come first.
        if Typing::now(cx).is_some_and(|typing| typing.is(cx.entity_id())) {
            cx.set_global(Typing(None));
        }
        self.session = None;
        if self.wrong.is_none() {
            self.write_text(window, cx);
        }
        self.state.update(cx, |state, cx| state.settle(cx));
    }

    fn rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_pauses {
            return;
        }
        self.resting = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                // What is still being composed is not meant yet.
                if !this.input.read(cx).is_composing() {
                    this.commit(cx);
                    // The text stays as it was typed: there may be more to come, such as after a point.
                    if this.wrong.is_none() {
                        this.value = (this.entry.read)(cx).text;
                    }
                }
                this.state.update(cx, |state, cx| state.settle(cx));
            });
        }));
    }

    /// Applies what was typed, or says what is wrong with it.
    fn commit(&mut self, cx: &mut Context<Self>) {
        self.resting = None;
        // Never for windows that it was not typed for.
        if self.scope != self.state.read(cx).scope() {
            return;
        }
        let text = self.text(cx);
        if text == self.shown {
            self.wrong = None;
        } else {
            let gesture = self.session.unwrap_or(Gesture::Once);
            self.wrong = (self.entry.write.clone())(text.trim(), gesture, cx).err();
            if self.wrong.is_none() {
                self.value = text.clone();
                self.shown = text;
            }
        }
        cx.notify();
    }

    /// Shows the value as it is.
    fn write_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = (self.entry.read)(cx).text;
        self.value = self.shown.clone();
        if self.is_typed(cx) {
            let text = self.shown.clone();
            self.input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
        (self.wrong, self.resting) = (None, None);
        cx.notify();
    }

    /// For the arrow keys, which do something else in a text.
    fn step(&mut self, steps: f64, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.entry.step.clone();
        let Some(step) = step.filter(|_| !self.input.read(cx).is_composing()) else {
            return;
        };
        cx.stop_propagation();
        if let Some(text) = step(&self.text(cx), steps) {
            self.input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.select_all(window, cx);
            });
            self.commit(cx);
            self.rest(window, cx);
        }
    }

    fn give_up(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_typed(cx) && !self.input.read(cx).is_composing() {
            cx.stop_propagation();
            self.write_text(window, cx);
        }
    }
}

impl<M: Lines> Render for Field<M> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, now) = (theme(cx), (self.entry.read)(cx));
        let scope = self.state.read(cx).scope();
        // What was typed stays only while it is about the same value.
        if scope != self.scope || now.text != self.value {
            self.scope = scope;
            self.write_text(window, cx);
        }
        let name =
            InputAccessibility::new(Some(Role::TextInput)).with_label(Some((self.entry.name)(cx)));
        let (focused, composes) = self.input.update(cx, |input, cx| {
            input.set_accessibility(name);
            let composes = input.is_composing();
            input.set_editor_style(InputEditorStyle {
                caret: if composes { HIDDEN } else { theme.text },
                ..Default::default()
            });
            input.set_disabled(now.disabled, cx);
            if self.hint != now.hint {
                input.set_placeholder(now.hint.clone(), window, cx);
            }
            (input.focus_handle(cx).is_focused(window), composes)
        });
        self.hint = now.hint;
        let is_wrong = self.wrong.is_some();
        let (line, width) = match () {
            _ if is_wrong => (theme.bad, 2.),
            _ if focused => (theme.accent, 2.),
            _ => (theme.outline, 1.),
        };
        // Otherwise it is only seen on the lower side, as everywhere in Windows.
        let border = if is_wrong || theme.contrast {
            width
        } else {
            0.
        };
        let is_strong = focused || is_wrong;
        let fill = if focused {
            theme.fill_typed
        } else {
            theme.fill
        };
        let rim = theme.card.blend(theme.rim);
        let is_code = self.entry.kind == Kind::Code;
        let input = self.input.clone();
        let caret = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if let Some(caret) = composed_caret(&input, window, cx) {
                    window.paint_quad(gpui::fill(caret, theme.text));
                }
            },
        );
        div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .min_h(dip(HEIGHT))
            .px(px(8. - border))
            .py(px(4. - border))
            .rounded(super::ROUND)
            .bg(theme.card.blend(fill))
            .border(px(border))
            .border_color(line)
            .when(border == 0., |field| {
                field.child(frame(rim, rim, (line, width)))
            })
            .when(now.disabled, |field| field.opacity(0.45))
            .when(now.pale && !is_strong, |field| field.text_color(theme.dim))
            .when(is_code, super::code)
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| this.step(1., window, cx)))
            .capture_action(
                cx.listener(|this, _: &MoveDown, window, cx| this.step(-1., window, cx)),
            )
            .capture_action(cx.listener(Self::give_up))
            // The larger field would take these as text.
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.input.clone())
                    // After the text, whose places it needs.
                    .when(composes, |text| text.child(caret.absolute().size_0())),
            )
    }
}

/// Not quite transparent, which would stand for the usual colour.
const HIDDEN: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.,
    a: f32::MIN_POSITIVE,
};

/// The caret in what an input method composes. The one of `gpui-base` stays at the end there, wherever it should be, so
/// that one is hidden and this one is drawn.
fn composed_caret<M: Lines>(
    input: &Entity<InputBaseState<M>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Bounds<Pixels>> {
    let line = input.update(cx, |input, cx| {
        let at = input.selected_text_range(true, window, cx)?.range.end;
        input.bounds_for_range(at..at, input.text_bounds()?, window, cx)
    })?;
    // Whole pixels of the screen, or it would be pale. As high as the usual one.
    let scale = window.scale_factor();
    let whole = |length: Pixels| (length * scale).round() / scale;
    let height = 0.85 * line.size.height;
    let top = line.top() + (line.size.height - height) / 2.;
    let size = size(whole(px(1.)).max(px(1. / scale)), height);
    Some(Bounds::new(point(whole(line.left()), top), size))
}

/// The field that the user is in, for what comes from outside of it.
#[derive(Default)]
struct Typing(Option<Rc<dyn Active>>);

impl Global for Typing {}

impl Typing {
    fn now(cx: &App) -> Option<Rc<dyn Active>> {
        cx.try_global::<Typing>()?.0.clone()
    }
}

trait Active {
    fn is(&self, id: gpui::EntityId) -> bool;
    fn finish(&self, cx: &mut App) -> bool;
    fn put_caret(&self, caret: Caret, window: &mut Window, cx: &mut App);
    /// As an input method does it. Without a text it only tells where the caret is.
    #[cfg(test)]
    fn compose(
        &self,
        text: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> std::ops::Range<usize>;
    /// Where the caret of a composition is drawn, and where `gpui-base` has it.
    #[cfg(test)]
    fn carets(&self, window: &mut Window, cx: &mut App) -> [Bounds<Pixels>; 2];
}

impl<M: Lines> Active for WeakEntity<Field<M>> {
    fn is(&self, id: gpui::EntityId) -> bool {
        self.entity_id() == id
    }

    fn finish(&self, cx: &mut App) -> bool {
        let is_done = self.update(cx, |this, cx| {
            if this.input.read(cx).is_composing() {
                return false;
            }
            this.commit(cx);
            this.state.update(cx, |state, cx| state.settle(cx));
            // What comes now is another step.
            this.session = Some(this.state.update(cx, |state, _| state.new_drag()));
            this.wrong.is_none()
        });
        is_done.unwrap_or(true)
    }

    fn put_caret(&self, caret: Caret, window: &mut Window, cx: &mut App) {
        let _ = self.update(cx, |this, cx| {
            this.input.update(cx, |input, cx| {
                let marked = input.marked_text_range(window, cx);
                // It may have gone on since then.
                if let Some(all) = marked.filter(|all| all.len() == caret.length) {
                    let at = all.start + caret.at;
                    input.set_selected_text_range(at..at, window, cx);
                }
            });
        });
    }

    #[cfg(test)]
    fn compose(
        &self,
        text: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> std::ops::Range<usize> {
        let input = self.upgrade().unwrap().read(cx).input.clone();
        input.update(cx, |input, cx| {
            if let Some(text) = text {
                let end = text.encode_utf16().count();
                input.replace_and_mark_text_in_range(None, text, Some(end..end), window, cx);
            }
            let selected = input.selected_text_range(false, window, cx);
            selected.unwrap().range
        })
    }

    #[cfg(test)]
    fn carets(&self, window: &mut Window, cx: &mut App) -> [Bounds<Pixels>; 2] {
        let input = self.upgrade().unwrap().read(cx).input.clone();
        let theirs = input.read(cx).prepaint_caret_geometry().unwrap();
        let ours = composed_caret(&input, window, cx).unwrap();
        [ours, theirs.cursor_bounds()]
    }
}

/// Applies what is being typed, before something else happens to the settings or to what is shown. False if it is wrong or
/// not finished, and still there.
pub fn finish_typing(cx: &mut App) -> bool {
    Typing::now(cx).is_none_or(|typing| typing.finish(cx))
}

#[cfg(test)]
pub fn compose(text: Option<&str>, window: &mut Window, cx: &mut App) -> std::ops::Range<usize> {
    let typing = Typing::now(cx).expect("somebody types");
    typing.compose(text, window, cx)
}

#[cfg(test)]
pub fn carets(window: &mut Window, cx: &mut App) -> [Bounds<Pixels>; 2] {
    let typing = Typing::now(cx).expect("somebody types");
    typing.carets(window, cx)
}

/// The caret goes there in what an input method composes.
pub fn put_caret(caret: Caret, window: &mut Window, cx: &mut App) {
    if let Some(typing) = Typing::now(cx) {
        typing.put_caret(caret, window, cx);
    }
}
