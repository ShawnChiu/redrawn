//! The pages. Each is a list of cards with rows, so a new setting is one more line in its page.
mod colour;
mod glass;
mod motion;
mod shape;

use crate::controls::choice::{Choice, Choices, Named};
use crate::controls::file::{FileChoice, Kind as FileKind};
use crate::controls::number::{How, Range, Slide};
use crate::controls::row::{Control, Row};
use crate::controls::segments::Segments;
use crate::controls::{Reveal, fold, rows};
use crate::model::{Leaf, Page, Value};
use crate::state::State;
use crate::theme::theme;
use crate::words::{W, t};
use gpui::{AnyElement, AnyView, App, AppContext as _, Context, Div, Entity, FocusHandle};
use gpui::{InteractiveElement as _, IntoElement};
use gpui::{ParentElement as _, Render, Role, ScrollHandle, StatefulInteractiveElement as _};
use gpui::{Styled as _, Subscription, Window, div, prelude::FluentBuilder as _, px};
use gpui_base::{Scrollbar, ScrollbarAxis};
use std::rc::Rc;

/// Rows that belong together.
type Card = Vec<AnyView>;

/// The same, each with a focus around it that only tells whether the user is in there.
type Placed = Vec<(AnyView, FocusHandle)>;

/// Makes the rows of one page.
pub struct Maker<'a, 'b> {
    state: &'a Entity<State>,
    scroll: ScrollHandle,
    window: &'a mut Window,
    cx: &'a mut Context<'b, Sheet>,
    leaves: Vec<Leaf>,
}

impl Maker<'_, '_> {
    /// `leaf` is the name of the setting in the file, and `name` what the panel calls it.
    pub fn row(&mut self, leaf: &str, name: W) -> Row {
        let row = Row::new(self.state, leaf, name, &self.scroll);
        self.leaves.push(row.leaf);
        row
    }

    pub fn slide(&mut self, row: Row, range: Range) -> AnyView {
        let window = &mut *self.window;
        self.cx.new(|cx| Slide::new(row, range, window, cx)).into()
    }

    pub fn slide_disabled_when(
        &mut self,
        row: Row,
        range: Range,
        when: impl Fn(&Entity<State>, &App) -> bool + 'static,
    ) -> AnyView {
        let window = &mut *self.window;
        self.cx
            .new(|cx| Slide::disabled_when(row, range, when, window, cx))
            .into()
    }

    /// Registers a leaf owned by a composite control so undo opens Advanced for it.
    pub fn owns(&mut self, leaf: Leaf) {
        self.leaves.push(leaf);
    }

    pub fn state(&self) -> Entity<State> {
        self.state.clone()
    }

    pub fn scroll(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    pub fn view<V: Render>(
        &mut self,
        build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> AnyView {
        let window = &mut *self.window;
        self.cx.new(|cx| build(window, cx)).into()
    }

    /// For what is a number only in some way.
    pub fn slide_with(
        &mut self,
        row: Row,
        range: Range,
        how: How,
        ends: Option<[W; 2]>,
    ) -> AnyView {
        let window = &mut *self.window;
        self.cx
            .new(|cx| {
                let slide = Slide::with(row, range, how, window, cx);
                match ends {
                    Some([from, to]) => slide.between(from, to),
                    None => slide,
                }
            })
            .into()
    }

    pub fn choice(&mut self, row: Row, choices: impl FnOnce(&Row) -> Choices) -> AnyView {
        let window = &mut *self.window;
        self.cx
            .new(|cx| Choice::new(row, choices, window, cx))
            .into()
    }

    /// A choice row that also accepts HLSL files and built-in examples.
    pub fn file_choice(&mut self, row: Row, kind: FileKind, named: Named) -> AnyView {
        let window = &mut *self.window;
        self.cx
            .new(|cx| FileChoice::new(row, kind, named, window, cx))
            .into()
    }

    /// The same, with an extra control (such as ▶) right beside the menu button.
    pub fn file_choice_beside(
        &mut self,
        row: Row,
        kind: FileKind,
        named: Named,
        beside: impl Fn(&App) -> AnyElement + 'static,
    ) -> AnyView {
        let window = &mut *self.window;
        self.cx
            .new(|cx| FileChoice::new(row, kind, named, window, cx).beside(beside))
            .into()
    }

    /// For a setting with few values, each with its name.
    pub fn segments(&mut self, row: Row, choices: Vec<(Value, W)>) -> AnyView {
        self.cx.new(|cx| Segments::new(row, choices, cx)).into()
    }

    /// Any other control, by its type.
    pub fn make<C: Control>(&mut self, row: Row) -> AnyView {
        let window = &mut *self.window;
        self.cx.new(|cx| C::make(row, window, cx)).into()
    }
}

/// One page.
pub struct Sheet {
    state: Entity<State>,
    page: Page,
    /// What scrolls away with the page, as there is no room for it otherwise.
    pub above: Vec<AnyView>,
    top: FocusHandle,
    cards: Vec<Placed>,
    /// What is opened with a button of that name.
    advanced: Vec<Placed>,
    fold: FocusHandle,
    /// The settings that only are in there.
    hidden: Vec<Leaf>,
    scroll: ScrollHandle,
    reveal: Reveal,
    /// Whether something under Advanced was asked for and is about to take the focus.
    wanting: bool,
    /// What had the focus in the last frame.
    focused: Option<FocusHandle>,
    _changes: Subscription,
}

impl Sheet {
    pub fn new(
        state: &Entity<State>,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scroll = ScrollHandle::new();
        let mut make = Maker {
            state,
            scroll: scroll.clone(),
            window,
            cx,
            leaves: vec![],
        };
        let cards = match page {
            Page::Shape => shape::cards(&mut make),
            Page::Glass => glass::cards(&mut make),
            Page::Colour => colour::cards(&mut make),
            Page::Motion => motion::cards(&mut make),
            Page::Condition => vec![],
        };
        let seen = std::mem::take(&mut make.leaves);
        let advanced = match page {
            Page::Shape => shape::advanced(&mut make),
            Page::Colour => colour::advanced(&mut make),
            Page::Motion => motion::advanced(&mut make),
            _ => vec![],
        };
        let mut hidden = make.leaves;
        hidden.retain(|leaf| !seen.contains(leaf));
        // An undo may have changed one that is not seen.
        let changes = cx.observe(state, |this, state, cx| {
            let state = state.read(cx);
            let framed = state.framed().filter(|_| state.page() == this.page);
            if framed.is_some_and(|leaf| this.hidden.contains(&leaf)) && !state.advanced {
                this.state.update(cx, |state, cx| {
                    state.advanced = true;
                    cx.notify();
                });
            }
        });
        let placed = |cards: Vec<Card>| -> Vec<Placed> {
            let row = |row| (row, cx.focus_handle());
            let one = |card: Card| card.into_iter().map(row).collect();
            cards.into_iter().map(one).collect()
        };
        let (cards, advanced) = (placed(cards), placed(advanced));
        Self {
            state: state.clone(),
            page,
            above: vec![],
            top: cx.focus_handle(),
            cards,
            advanced,
            fold: cx.focus_handle(),
            hidden,
            scroll,
            reveal: Reveal::default(),
            wanting: false,
            focused: None,
            _changes: changes,
        }
    }
}

impl Sheet {
    pub fn to_top(&self) {
        self.scroll.set_offset(Default::default());
    }

    fn drawn(&self, cards: &[Placed], window: &Window, cx: &App) -> Vec<AnyElement> {
        let one = |all: &Placed| {
            let all = all
                .iter()
                .map(|(row, focus)| self.place(row.clone(), focus, window, cx));
            rows(all, cx).into_any_element()
        };
        cards.iter().map(one).collect()
    }

    /// Something that comes into sight when a key brings the focus into it.
    fn place(&self, what: impl IntoElement, focus: &FocusHandle, window: &Window, cx: &App) -> Div {
        let is_here = focus.contains_focused(window, cx);
        let all = div()
            .relative()
            .flex()
            .flex_col()
            .track_focus(focus)
            .child(what);
        all.when(is_here, |all| all.child(self.reveal.draw(&self.scroll)))
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = self.state.read(cx).wanted.is_some();
        if wanted {
            self.wanting = true;
        } else if self.wanting {
            self.wanting = false;
            self.reveal.ask();
        }
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        let is_open = self.state.read(cx).advanced;
        let advanced = (!self.advanced.is_empty()).then(|| {
            let ground = theme(cx).ground;
            let fold = fold("advanced", W::Advanced, is_open, ground, cx).on_click(cx.listener(
                |this, _, _, cx| {
                    this.state.update(cx, |state, cx| {
                        state.advanced = !state.advanced;
                        cx.notify();
                    });
                },
            ));
            let fold = fold.debug_selector(|| "advanced".into());
            self.place(fold, &self.fold, window, cx)
        });
        let above = (!self.above.is_empty()).then(|| {
            let above = div().flex().flex_col().children(self.above.iter().cloned());
            self.place(above, &self.top, window, cx).flex_none()
        });
        let page_name = match self.page {
            Page::Shape => W::Shape,
            Page::Glass => W::Glass,
            Page::Colour => W::Colour,
            Page::Motion => W::Motion,
            Page::Condition => W::Condition,
        };
        let page = div()
            .id("page")
            .role(Role::TabPanel)
            .aria_label(t(page_name, cx))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(12.))
            .pl(px(14.))
            .pr(px(12.))
            .pb(px(16.))
            .children(self.drawn(&self.cards, window, cx))
            .children(advanced)
            .when(is_open, |page| {
                page.children(self.drawn(&self.advanced, window, cx))
            });
        let all = div()
            .id("all")
            .debug_selector(|| "scroll".into())
            .size_full()
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(above)
            .child(page);
        let handle = Rc::new(self.scroll.clone());
        let around = div().relative().flex_1().min_h_0();
        Scrollbar::bind_scroll_parent(around, handle, ScrollbarAxis::Vertical)
            .child(all)
            .child(Scrollbar::vertical(&self.scroll))
    }
}
