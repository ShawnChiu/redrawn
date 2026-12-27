//! One setting on a page: its name, where its value is from or how to take it back, and what there is to say about it.
use super::{Read, Reveal, icon_button, link, wrong};
use crate::model::{Gesture, Leaf, Op, Scope, Shown};
use crate::names;
use crate::picture::Icon;
use crate::state::State;
use crate::theme::{SMALL, dip, halo, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement};
use gpui::{ParentElement as _, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _};
use gpui::{Styled as _, Window, div, prelude::FluentBuilder as _, px};
use std::cell::Cell;
use std::rc::Rc;

type Notes = Rc<dyn Fn(&Entity<State>, &App) -> Option<Note>>;

/// Something to say below a control, and what can be done about it.
pub struct Note {
    pub text: Option<W>,
    /// What to press, and what this does.
    pub act: Option<(W, Then)>,
}

pub enum Then {
    Change(Read<Op>),
    /// Goes to where there is more to this setting.
    Open(Leaf),
}

#[derive(Clone)]
pub struct Row {
    pub state: Entity<State>,
    pub leaf: Leaf,
    pub name: W,
    /// The page that it is on.
    pub page: ScrollHandle,
    /// Whether another row is about the same setting and says where it is from.
    pub is_second: bool,
    notes: Option<Notes>,
    reveal: Reveal,
    framed: Rc<Cell<u64>>,
}

/// What a control puts into its row.
#[derive(Default)]
pub struct Parts {
    /// At the end of the line with the name.
    pub beside: Option<AnyElement>,
    pub below: Option<AnyElement>,
    pub wrong: Option<SharedString>,
}

impl Row {
    pub fn new(state: &Entity<State>, leaf: &str, name: W, page: &ScrollHandle) -> Self {
        Self {
            state: state.clone(),
            leaf: Leaf::of(leaf),
            name,
            page: page.clone(),
            is_second: false,
            notes: None,
            reveal: Reveal::default(),
            framed: Rc::default(),
        }
    }

    pub fn second(self) -> Self {
        Self {
            is_second: true,
            ..self
        }
    }

    pub fn note(self, notes: impl Fn(&Entity<State>, &App) -> Option<Note> + 'static) -> Self {
        Self {
            notes: Some(Rc::new(notes)),
            ..self
        }
    }

    pub fn shown(&self, cx: &App) -> Shown {
        self.state.read(cx).shown(self.leaf)
    }

    pub fn is_locked(&self, cx: &App) -> bool {
        self.state.read(cx).is_locked()
    }

    /// `focus` is that of the control, which gets it back from the button that resets.
    pub fn draw(&self, parts: Parts, focus: &FocusHandle, cx: &App) -> AnyElement {
        let (theme, shown) = (theme(cx), self.shown(cx));
        let state = self.state.read(cx);
        let frame = (!self.is_second)
            .then(|| state.framed_seq(self.leaf))
            .flatten();
        if let Some(seq) = frame
            && self.framed.replace(seq) != seq
        {
            self.reveal.ask();
        }
        let is_framed = frame.is_some();
        let id = SharedString::from(format!("{:?} {}", self.name, self.leaf.name()));
        let has_beside = parts.beside.is_some();
        let source = self.source(&shown, focus, cx);
        let has_source = source.is_some();
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(8.))
            .gap_y(px(4.))
            .min_h(dip(28.))
            .child(div().flex_none().max_w_full().child(t(self.name, cx)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .when(has_beside && has_source, |all| {
                        all.min_w(dip(if shown.own.is_some() { 28. } else { 48. }))
                    })
                    .justify_end()
                    .children(source),
            )
            .children(parts.beside);
        let notes = self.notes(&shown, cx);
        div()
            .id(id)
            .debug_selector(|| format!("{:?}", self.name))
            .role(Role::Group)
            .aria_label(t(self.name, cx))
            .relative()
            .flex()
            .flex_col()
            .rounded(px(4.))
            .when(is_framed, |row| {
                let (outer, inner) = (halo(theme.accent, 7.), halo(theme.card, 5.));
                row.shadow(vec![outer, inner])
                    .child(self.reveal.draw(&self.page))
            })
            .child(head)
            .children(parts.below)
            .children(parts.wrong.map(|text| {
                let leaf = self.leaf.name();
                div()
                    .debug_selector(move || format!("{leaf} wrong"))
                    .child(wrong(text, cx))
            }))
            .when(!notes.is_empty(), |row| {
                row.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .pt(px(4.))
                        .text_size(dip(SMALL))
                        .line_height(dip(17.))
                        .text_color(theme.dim)
                        .children(notes),
                )
            })
            .into_any_element()
    }

    /// The source, or the button that goes back to it.
    fn source(&self, shown: &Shown, focus: &FocusHandle, cx: &App) -> Option<AnyElement> {
        if self.is_second {
            return None;
        }
        let theme = theme(cx);
        let from = names::from(self.leaf, shown, self.state.read(cx), cx);
        if shown.own.is_none() {
            let text = div()
                .min_w_0()
                .text_size(dip(SMALL))
                .line_height(dip(16.))
                .text_color(theme.dim)
                .text_right()
                .children(from.map(|from| from.short));
            return Some(text.into_any_element());
        }
        let name = t(self.name, cx);
        let label = match from {
            Some(from) => say(W::Reset, &[&name, &from.long], cx),
            None => say(W::ResetOnly, &[&name], cx),
        };
        let (state, leaf, focus) = (self.state.clone(), self.leaf, focus.clone());
        let reset = icon_button("reset", Icon::Reset, label, theme.card, cx)
            .debug_selector(move || format!("reset {}", leaf.name()))
            .mr(px(-4.))
            .disabled(self.is_locked(cx))
            .on_click(move |_, window, cx| {
                focus.focus(window, cx);
                state.update(cx, |state, cx| {
                    let op = Op::Reset(state.scope(), leaf);
                    // It can always go back to what it was without it.
                    let _ = state.change(op, Gesture::Once, cx);
                });
            });
        Some(reset.into_any_element())
    }

    fn notes(&self, shown: &Shown, cx: &App) -> Vec<AnyElement> {
        let mut all = vec![];
        let state = self.state.read(cx);
        let say_it = |text: SharedString| div().child(text).into_any_element();
        if !self.is_second {
            if shown.own.is_none() && shown.inherited.len() > 1 {
                all.push(say_it(t(W::WillBeOne, cx)));
            }
            // For all windows, only the rules can tell. For a rule, that takes the windows.
            let is_known = state.scope() == Scope::All || state.lists_windows();
            match shown.later[..] {
                _ if !is_known => {}
                [] => {}
                [one] => {
                    let name = names::called(one, state, cx);
                    all.push(say_it(say(W::LaterOne, &[&name], cx)));
                }
                ref many => {
                    let many = many.len().to_string();
                    all.push(say_it(say(W::LaterMany, &[&many], cx)));
                }
            }
        }
        let note = self.notes.as_ref().and_then(|notes| notes(&self.state, cx));
        if let Some(Note { text, act }) = note {
            let act = act.map(|(name, then)| {
                let state = self.state.clone();
                link("act", t(name, cx), cx)
                    .debug_selector(move || format!("{name:?}"))
                    .disabled(self.is_locked(cx))
                    .on_click(move |_, _, cx| match &then {
                        Then::Change(op) => {
                            let op = op(cx);
                            state.update(cx, |state, cx| {
                                let _ = state.change(op, Gesture::Once, cx);
                            });
                        }
                        Then::Open(leaf) => {
                            state.update(cx, |state, cx| state.open_advanced(*leaf, cx));
                        }
                    })
            });
            let line = div()
                .flex()
                .flex_wrap()
                .gap_x(px(6.))
                .when(act.is_some(), |line| line.text_color(theme(cx).text))
                // Without a limit it does not break into lines there.
                .children(text.map(|text| div().max_w_full().child(t(text, cx))))
                .children(act);
            all.push(line.into_any_element());
        }
        all
    }
}

/// So that a control can be put on a page.
pub trait Control: gpui::Render + Sized {
    fn make(row: Row, window: &mut Window, cx: &mut gpui::Context<Self>) -> Self;
}
