//! The pages. Each is a list of cards with rows, so a new setting is one more line in its page.
mod colour;
mod glass;
mod motion;
mod shape;

use crate::controls::arrival::Arrival;
use crate::controls::choice::{Choice, Choices, Named};
use crate::controls::expander::{Expander, Sliding};
use crate::controls::file::{FileChoice, Kind as FileKind};
use crate::controls::number::{How, Range, Slide};
use crate::controls::row::{Control, Row};
use crate::controls::{AFTER, ARROW, BEFORE, INSIDE, ROUND, Reveal};
use crate::controls::{at_end, empty_card, marked, tip};
use crate::model::{Leaf, Page};
use crate::picture::{Icon, icon};
use crate::state::State;
use crate::theme::{Theme, dip, ring, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, AnyView, App, AppContext as _, Context, Div, Entity, FocusHandle};
use gpui::{InteractiveElement as _, IntoElement};
use gpui::{ParentElement as _, Render, Role, ScrollHandle, StatefulInteractiveElement as _};
use gpui::{SharedString, Styled as _, Subscription, Transformation, Window, div, percentage};
use gpui::{prelude::FluentBuilder as _, px};
use gpui_base::{Button, Scrollbar, ScrollbarAxis};
use std::rc::Rc;

/// All cards that open, by the names that they have in `State::unfolded`.
pub const CARDS: [&str; 12] = [
    "corner",
    "radius",
    "border",
    "shadow",
    "blur",
    "tint",
    "pace",
    "open",
    "close",
    "move",
    "resize",
    "transition",
];

/// One setting on a page.
pub struct Setting {
    leaf: Leaf,
    view: AnyView,
}

type When = fn(&Entity<State>, &App) -> bool;

/// A setting, and those that go with it, which are there when the card is open.
pub struct Card {
    head: Setting,
    more: Option<More>,
}

impl Card {
    /// Leaves out the expander and its settings while `when` holds.
    pub fn without_more_when(mut self, when: When) -> Self {
        if let Some(more) = &mut self.more {
            more.hidden_when = Some(when);
        }
        self
    }
}

struct More {
    /// Of `CARDS`.
    id: &'static str,
    /// That of the first setting.
    name: W,
    items: Vec<Setting>,
    leaves: Vec<Leaf>,
    hidden_when: Option<When>,
}

/// Makes the rows of one page.
pub struct Maker<'a, 'b> {
    state: &'a Entity<State>,
    scroll: ScrollHandle,
    window: &'a mut Window,
    cx: &'a mut Context<'b, Sheet>,
    leaves: Vec<Leaf>,
    is_head: bool,
}

impl<'b> Maker<'_, 'b> {
    /// A card with nothing but this.
    pub fn single(&mut self, head: impl FnOnce(&mut Self) -> Setting) -> Card {
        let head = head(self);
        Card { head, more: None }
    }

    /// One that opens, with one of `CARDS`.
    pub fn card(
        &mut self,
        id: &'static str,
        name: W,
        head: impl FnOnce(&mut Self) -> Setting,
        items: impl FnOnce(&mut Self) -> Vec<Setting>,
    ) -> Card {
        debug_assert!(CARDS.contains(&id), "{id} is not in the list");
        self.is_head = true;
        let head = head(self);
        self.is_head = false;
        self.leaves.clear();
        let items = items(self);
        let leaves = std::mem::take(&mut self.leaves);
        let more = Some(More {
            id,
            name,
            items,
            leaves,
            hidden_when: None,
        });
        Card { head, more }
    }

    /// `leaf` is the name of the setting in the file, and `name` what the panel calls it.
    pub fn row(&mut self, leaf: &str, name: W) -> Row {
        let mut row = Row::new(self.state, leaf, name, &self.scroll);
        row.is_head = self.is_head;
        self.leaves.push(row.leaf);
        row
    }

    /// For a control that is about more settings than the one of its row, so that an undo of them opens its card.
    pub fn owns(&mut self, leaf: Leaf) {
        self.leaves.push(leaf);
    }

    pub fn state(&self) -> Entity<State> {
        self.state.clone()
    }

    pub fn scroll(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    pub fn item<V: Render>(
        &mut self,
        leaf: Leaf,
        build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Setting {
        let window = &mut *self.window;
        let view = self.cx.new(|cx| build(window, cx)).into();
        Setting { leaf, view }
    }

    pub fn slide(&mut self, row: Row, range: Range) -> Setting {
        self.item(row.leaf, |window, cx| Slide::new(row, range, window, cx))
    }

    pub fn slide_disabled_when(
        &mut self,
        row: Row,
        range: Range,
        when: impl Fn(&Entity<State>, &App) -> bool + 'static,
    ) -> Setting {
        self.item(row.leaf, |window, cx| {
            Slide::disabled_when(row, range, when, window, cx)
        })
    }

    /// For what is a number only in some way.
    pub fn slide_with(
        &mut self,
        row: Row,
        range: Range,
        how: How,
        ends: Option<[W; 2]>,
    ) -> Setting {
        self.item(row.leaf, |window, cx| {
            let slide = Slide::with(row, range, how, window, cx);
            match ends {
                Some([from, to]) => slide.between(from, to),
                None => slide,
            }
        })
    }

    pub fn choice(&mut self, row: Row, choices: impl FnOnce(&Row) -> Choices) -> Setting {
        self.item(row.leaf, |window, cx| Choice::new(row, choices, window, cx))
    }

    /// A choice row that also accepts HLSL files and built-in examples.
    pub fn file_choice(&mut self, row: Row, kind: FileKind, named: Named) -> Setting {
        self.item(row.leaf, |window, cx| {
            FileChoice::new(row, kind, named, window, cx)
        })
    }

    /// The same, with an extra control (such as ▶) right beside the menu button.
    pub fn file_choice_beside(
        &mut self,
        row: Row,
        kind: FileKind,
        named: Named,
        beside: impl Fn(&App) -> AnyElement + 'static,
    ) -> Setting {
        self.item(row.leaf, |window, cx| {
            FileChoice::new(row, kind, named, window, cx).beside(beside)
        })
    }

    /// For a setting with few values, each with its name.
    /// Any other control, by its type.
    pub fn make<C: Control>(&mut self, row: Row) -> Setting {
        self.item(row.leaf, |window, cx| C::make(row, window, cx))
    }
}

/// An item with a focus around it that only tells whether the user is in there.
struct Placed {
    item: Setting,
    focus: FocusHandle,
}

struct Block {
    head: Placed,
    more: Option<Folded>,
}

/// What there is to see when a card is open.
struct Folded {
    id: &'static str,
    name: W,
    items: Vec<Placed>,
    /// The settings in there.
    leaves: Vec<Leaf>,
    /// Those of them that are to be seen nowhere else on the page.
    hidden: Vec<Leaf>,
    hidden_when: Option<When>,
    expander: Expander,
}

impl Folded {
    fn is_hidden(&self, state: &Entity<State>, cx: &App) -> bool {
        self.hidden_when.is_some_and(|when| when(state, cx))
    }

    fn label(&self, cx: &App) -> SharedString {
        say(W::MoreOf, &[("setting", &t(self.name, cx))], cx)
    }
}

/// One page.
pub struct Sheet {
    state: Entity<State>,
    pub page: Page,
    /// What scrolls away with the page, as there is no room for it otherwise.
    pub above: Vec<AnyView>,
    pub arrival: Arrival,
    top: FocusHandle,
    cards: Vec<Block>,
    scroll: ScrollHandle,
    reveal: Reveal,
    /// Whether something in a card was asked for and is about to take the focus.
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
            is_head: false,
        };
        let cards = match page {
            Page::Shape => shape::cards(&mut make),
            Page::Effects => {
                let mut cards = glass::cards(&mut make);
                cards.extend(colour::cards(&mut make));
                cards
            }
            Page::Motion => motion::cards(&mut make),
            Page::Condition => vec![],
        };
        let seen: Vec<Leaf> = cards.iter().map(|card| card.head.leaf).collect();
        let placed = |item| Placed {
            item,
            focus: cx.focus_handle(),
        };
        let folded = |more: More| {
            let hidden = more.leaves.iter().filter(|leaf| !seen.contains(leaf));
            Folded {
                id: more.id,
                name: more.name,
                hidden: hidden.copied().collect(),
                leaves: more.leaves,
                hidden_when: more.hidden_when,
                items: more.items.into_iter().map(placed).collect(),
                expander: Expander::default(),
            }
        };
        let cards = cards.into_iter().map(|card| Block {
            head: placed(card.head),
            more: card.more.map(folded),
        });
        let cards = cards.collect();
        let changes = cx.observe(state, |this, _, cx| this.open_for_user(cx));
        Self {
            state: state.clone(),
            page,
            above: vec![],
            arrival: Arrival::default(),
            top: cx.focus_handle(),
            cards,
            scroll,
            reveal: Reveal::default(),
            wanting: false,
            focused: None,
            _changes: changes,
        }
    }

    pub fn to_top(&self) {
        self.scroll.set_offset(Default::default());
    }

    /// Opens the card with what an undo has just changed, or what the user wants to go on with, and closes those whose
    /// settings no longer apply.
    fn open_for_user(&mut self, cx: &mut Context<Self>) {
        let mut to_close = vec![];
        for more in self.cards.iter_mut().filter_map(|card| card.more.as_mut()) {
            if more.is_hidden(&self.state, cx) {
                more.expander = Expander::default();
                if self.state.read(cx).unfolded.contains(more.id) {
                    to_close.push(more.id);
                }
            }
        }
        if !to_close.is_empty() {
            self.state.update(cx, |state, cx| {
                for id in to_close {
                    state.unfolded.remove(id);
                }
                cx.notify();
            });
        }
        let state = self.state.read(cx);
        if state.page() != self.page {
            return;
        }
        let framed = state.framed();
        // There is one editor for all curves.
        let wanted = state
            .wanted
            .map(|leaf| match leaf.name().ends_with(".curve") {
                true => Leaf::of("curve"),
                false => leaf,
            });
        let hidden: Vec<bool> = self
            .cards
            .iter()
            .map(|card| {
                card.more
                    .as_ref()
                    .is_some_and(|more| more.is_hidden(&self.state, cx))
            })
            .collect();
        let all = self
            .cards
            .iter_mut()
            .zip(hidden)
            .filter_map(|(card, is_hidden)| (!is_hidden).then_some(card.more.as_mut()).flatten());
        let closed = all.filter(|more| !state.unfolded.contains(more.id));
        let asked = closed.filter(|more| {
            framed.is_some_and(|leaf| more.hidden.contains(&leaf))
                || wanted.is_some_and(|leaf| more.leaves.contains(&leaf))
        });
        let asked = asked.map(|more| {
            more.expander.moves = false;
            more.id
        });
        let asked: Vec<_> = asked.collect();
        if !asked.is_empty() {
            self.state.update(cx, |state, cx| {
                state.unfolded.extend(asked);
                cx.notify();
            });
        }
    }

    fn turn(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.cards[i]
            .more
            .as_ref()
            .is_none_or(|more| more.is_hidden(&self.state, cx))
        {
            return;
        }
        let Some(more) = &mut self.cards[i].more else {
            return;
        };
        more.expander.moves = true;
        let id = more.id;
        self.state.update(cx, |state, cx| {
            if !state.unfolded.remove(id) {
                state.unfolded.insert(id);
            }
            cx.notify();
        });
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

    fn draw_card(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // From the edge of a card, with that, as in SettingsCard: with a name of two lines it is 68 high.
        let inside = px(INSIDE - 1.);
        let (card, theme) = (&self.cards[i], theme(cx));
        let head = div().flex_1().min_w_0().py(inside).pl(inside);
        let head = head.child(card.head.item.view.clone());
        let Some(more) = card
            .more
            .as_ref()
            .filter(|more| !more.is_hidden(&self.state, cx))
        else {
            let head = self.place(head.pr(inside), &card.head.focus, window, cx);
            return card_of(&card.head, theme).child(head);
        };
        let is_open = self.state.read(cx).unfolded.contains(more.id);
        let opened = more.expander.sample(is_open, window, cx);
        let is_seen = is_open || opened.height > 0.;
        let head = div()
            .relative()
            .flex()
            .items_center()
            .child(self.opener(i, more, is_open, is_seen, cx))
            .child(head)
            .child(arrow(more, opened.arrow, cx));
        let head = self.place(head, &card.head.focus, window, cx);
        let items = is_seen.then(|| {
            let items = more.items.iter().map(|one| {
                let leaf = one.item.leaf.name();
                let item = self.place(one.item.view.clone(), &one.focus, window, cx);
                div()
                    .border_t_1()
                    .border_color(theme.edge)
                    // SettingsExpanderItemStyle.
                    .min_h(px(52.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .py(px(8.))
                    .pl(inside)
                    // So they end below the control of the first one.
                    .pr(px(ARROW + AFTER + BEFORE - 1.))
                    .child(item.debug_selector(move || format!("row {leaf}")))
            });
            let id = more.id;
            let items = div()
                .debug_selector(move || format!("body {id}"))
                .flex()
                .flex_col()
                .children(items);
            Sliding::new(SharedString::from(id), opened.height, items)
        });
        card_of(&card.head, theme).child(head).children(items)
    }

    /// What is pressed to open a card. It lies below all else in its upper part.
    fn opener(
        &self,
        i: usize,
        more: &Folded,
        is_open: bool,
        is_seen: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let theme = theme(cx);
        let on = |fill| theme.ground.blend(fill);
        let (hover, down) = (on(theme.fill_hover), on(theme.fill_down));
        let round = ROUND - px(1.);
        let id = more.id;
        Button::new(("more", i))
            .debug_selector(move || format!("head {id}"))
            .absolute()
            .inset_0()
            .rounded_t(round)
            .when(!is_seen, |all| all.rounded_b(round))
            .aria_expanded(is_open)
            .accessibility_label(more.label(cx))
            .hover(move |style| marked(style.bg(hover), theme))
            .active(move |style| style.bg(down))
            .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(i, cx)))
    }
}

fn card_of(head: &Placed, theme: Theme) -> Div {
    let leaf = head.item.leaf.name();
    empty_card(theme).debug_selector(move || format!("card {leaf}"))
}

fn arrow(more: &Folded, turned: f32, cx: &App) -> impl IntoElement + use<> {
    let (id, half) = (more.id, percentage(turned / 2.));
    let picture = icon(Icon::Down, theme(cx).text).size(dip(16.));
    at_end()
        .id("arrow")
        .debug_selector(move || format!("fold {id}"))
        .tooltip(tip(more.label(cx)))
        .child(picture.with_transformation(Transformation::rotate(half)))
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
        let above = (!self.above.is_empty()).then(|| {
            let above = div().flex().flex_col().children(self.above.iter().cloned());
            self.place(above, &self.top, window, cx).flex_none()
        });
        let cards: Vec<_> = (0..self.cards.len())
            .map(|i| self.draw_card(i, window, cx))
            .collect();
        let page_name = match self.page {
            Page::Shape => W::Shape,
            Page::Effects => W::Effects,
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
            .gap(px(crate::controls::CARDS))
            .pt(px(12.))
            .pl(px(14.))
            .pr(px(12.))
            .pb(px(16.))
            .children(cards);
        let all = div()
            .id("all")
            .debug_selector(|| "scroll".into())
            .size_full()
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(above)
            .child(self.arrival.draw(page, Some(&self.reveal)));
        let handle = Rc::new(self.scroll.clone());
        let around = div().relative().flex_1().min_h_0();
        Scrollbar::bind_scroll_parent(around, handle, ScrollbarAxis::Vertical)
            .child(all)
            .child(Scrollbar::vertical(&self.scroll))
    }
}
