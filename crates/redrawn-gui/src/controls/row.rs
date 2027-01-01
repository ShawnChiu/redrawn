//! One setting on a page: its name, where its value is from or how to take it back, and what there is to say about it.
use super::field::finish_typing;
use super::{Reveal, icon_button_in, link, tip, wrong};
use crate::model::{Gesture, Leaf, Op, Shown};
use crate::names;
use crate::picture::Icon;
use crate::state::State;
use crate::theme::{TypeRamp as _, dip, halo, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement};
use gpui::{
    MouseButton, ParentElement as _, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _,
};
use gpui::{Styled as _, Window, div, prelude::FluentBuilder as _, px};
use std::cell::Cell;
use std::rc::Rc;

/// So high is a name, in DIP: with 8 above and below it, that is a row of Windows' settings.
const LEAST: f32 = 36.;

type Notes = Rc<dyn Fn(&Entity<State>, &App) -> Option<Note>>;

/// Something to say below a control, and what can be done about it.
pub struct Note {
    pub text: Option<W>,
    /// What to press to get to where there is more to a setting.
    pub act: Option<(W, Leaf)>,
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
    /// Whether a click beside its control opens the card that it is on.
    pub is_head: bool,
    notes: Option<Notes>,
    reveal: Reveal,
    framed: Rc<Cell<u64>>,
}

/// What stands at the right of a name, by the room that it takes.
pub enum Side {
    /// As much as there is in it.
    Own(AnyElement),
    /// That of a menu, which is the same for all of them.
    Menu(AnyElement),
    /// All that the name leaves: what is more exact the wider it is, or stands beside another.
    Wide(AnyElement),
}

/// What is pressed in it is not also for the card that it lies on, which would open.
fn apart(what: impl IntoElement) -> Div {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(what)
}

/// A name with its control at the right, as on the pages of Windows' settings. Without room for both, the control goes
/// below. `selector` is for tests.
pub fn line(name: impl IntoElement, side: Side, selector: String) -> Div {
    let (wanted, side) = match side {
        Side::Own(it) => (100., div().flex_none().max_w_full().child(it)),
        Side::Menu(it) => {
            let menu = div().flex_1().flex_basis(dip(160.)).max_w(dip(220.));
            (100., menu.min_w_0().child(it))
        }
        Side::Wide(it) => {
            let wide = div().flex_1().flex_basis(dip(256.)).min_w_0();
            (132., wide.child(it))
        }
    };
    let name = div().flex_1().min_w_0().child(name);
    let name = div().flex().items_center().min_h(dip(LEAST)).child(name);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .child(name.flex_1().flex_basis(dip(wanted)).min_w_0())
        .child(side.debug_selector(|| selector))
}

/// What a control puts into its row.
#[derive(Default)]
pub struct Parts {
    pub beside: Option<Side>,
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
            is_head: false,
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

    fn apart(&self, what: AnyElement) -> AnyElement {
        match self.is_head {
            true => apart(what).into_any_element(),
            false => what,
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
        let (from, reset) = match shown.own {
            _ if self.is_second => (None, None),
            None => (Some(self.source(&shown, cx)), None),
            Some(_) => (None, Some(self.reset(&shown, focus, cx))),
        };
        let name = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(t(self.name, cx))
                    .children(from),
            )
            .children(reset.map(|reset| self.apart(reset)));
        let head = match parts.beside {
            Some(side) => {
                let what = match self.is_second {
                    true => format!("{:?} control", self.name),
                    false => format!("{} control", self.leaf.name()),
                };
                let side = match side {
                    Side::Own(it) => Side::Own(self.apart(it)),
                    Side::Menu(it) => Side::Menu(self.apart(it)),
                    Side::Wide(it) => Side::Wide(self.apart(it)),
                };
                line(name, side, what)
            }
            None => name.min_h(dip(LEAST)),
        };
        let notes = self.notes(cx);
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
            .children(
                parts
                    .below
                    .map(|below| div().pt(px(4.)).child(self.apart(below))),
            )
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
                        .caption()
                        .text_color(theme.dim)
                        .children(notes),
                )
            })
            .into_any_element()
    }

    /// Where the value is from.
    fn source(&self, shown: &Shown, cx: &App) -> AnyElement {
        let from = names::from(self.leaf, shown, self.state.read(cx).scope(), cx);
        let text = div().caption().text_color(theme(cx).dim).child(from.short);
        text.into_any_element()
    }

    /// The button that goes back to it.
    fn reset(&self, shown: &Shown, focus: &FocusHandle, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let from = names::from(self.leaf, shown, self.state.read(cx).scope(), cx);
        let name = t(self.name, cx);
        let label = say(W::Reset, &[("setting", &name), ("value", &from.long)], cx);
        let (state, leaf, focus) = (self.state.clone(), self.leaf, focus.clone());
        let (tip, on) = (tip(label.clone()), theme.card);
        let reset = icon_button_in(theme.dim, "reset", Icon::Reset, label, on, cx)
            .tooltip(tip)
            .debug_selector(move || format!("reset {}", leaf.name()))
            .disabled(self.is_locked(cx))
            .on_click(move |_, window, cx| {
                finish_typing(cx);
                focus.focus(window, cx);
                state.update(cx, |state, cx| {
                    let op = Op::Reset(state.scope(), leaf);
                    // It can always go back to what it was without it.
                    let _ = state.change(op, Gesture::Once, cx);
                });
            });
        reset.into_any_element()
    }

    fn notes(&self, cx: &App) -> Vec<AnyElement> {
        let mut all = vec![];
        let note = self.notes.as_ref().and_then(|notes| notes(&self.state, cx));
        if let Some(Note { text, act }) = note {
            let act = act.map(|(name, leaf)| {
                let state = self.state.clone();
                let link = link("act", t(name, cx), theme(cx).card, cx)
                    .debug_selector(move || format!("{name:?}"))
                    .disabled(self.is_locked(cx))
                    .on_click(move |_, _, cx| {
                        state.update(cx, |state, cx| state.go_on(leaf, cx));
                    });
                self.apart(link.into_any_element())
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
