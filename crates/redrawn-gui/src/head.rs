//! What is above a page: whose settings these are, what can be done with all of them, and the tabs.
use crate::controls::arrival::Arrival;
use crate::controls::choice::{Choices, Item, Menu, Reading};
use crate::controls::field::finish_typing;
use crate::controls::{button, code, has_ring, way};
use crate::list;
use crate::model::{Page, Scope};
use crate::names;
use crate::notices::{Bar, Kind};
use crate::picture::Icon;
use crate::state::State;
use crate::theme::{TypeRamp as _, ring, theme};
use crate::words::{W, say, t};
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, Role, SharedString};
use gpui::{InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render};
use gpui::{StatefulInteractiveElement as _, Styled as _, Window, div};
use gpui::{prelude::FluentBuilder as _, px};
use gpui_base::motion::transition;
use std::rc::Rc;

pub const PAGES: [(Page, W); 5] = [
    (Page::Shape, W::Shape),
    (Page::Glass, W::Glass),
    (Page::Colour, W::Colour),
    (Page::Motion, W::Motion),
    (Page::Condition, W::Condition),
];

/// Those of what is chosen. All windows have no condition, and nothing could give them one, so it is not even disabled
/// there. As it is the last one, the others stay where they are.
fn pages(scope: Scope) -> &'static [(Page, W)] {
    match scope {
        Scope::All => &PAGES[..4],
        Scope::Rule(_) => &PAGES,
    }
}

pub struct Head {
    state: Entity<State>,
    tabs: FocusHandle,
    more: Entity<Menu>,
    /// Whether the list, which hides then, says the name.
    pub is_narrow: bool,
    pub arrival: Arrival,
}

impl Head {
    pub fn new(state: &Entity<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let more = more(state);
        Self {
            state: state.clone(),
            tabs: cx.focus_handle().tab_stop(true),
            more: cx.new(|cx| Menu::new(more, window, cx).behind(Icon::More)),
            is_narrow: false,
            arrival: Arrival::default(),
        }
    }

    fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.state.update(cx, |state, cx| state.turn_to(page, cx));
    }

    /// The name of the scope, unless the list says it, and which windows it is for now.
    fn name(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let scope = state.scope();
        let (name, is_text) = list::name(scope, state, cx);
        let windows = match scope {
            Scope::All => None,
            Scope::Rule(i) => state.windows_of(i).map(|all| match all[..] {
                [] => t(W::NoWindow, cx),
                [one] => say(W::NowFor, &[("window", &one.title)], cx),
                [first, ..] => names::many(W::NowMany, &first.title, all.len(), cx),
            }),
        };
        let title = div()
            .line_clamp(3)
            .text_ellipsis()
            .map(|title| match is_text {
                true => code(title),
                false => title.subtitle(),
            })
            .child(name);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(!self.is_narrow, |head| head.min_h(px(46.)).child(title))
            .children(windows.map(|windows| {
                div()
                    .caption()
                    .text_color(theme.dim)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(windows)
            }))
    }

    fn tab_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let (page, pages) = (state.page(), pages(state.scope()));
        let at = pages.iter().position(|(p, _)| *p == page).unwrap_or(0);
        let to = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "right" => (at + 1) % pages.len(),
            "left" => (at + pages.len() - 1) % pages.len(),
            "home" => 0,
            "end" => pages.len() - 1,
            _ => return,
        };
        cx.stop_propagation();
        self.turn_to(pages[to].0, cx);
    }

    /// As SelectorBar, with the sizes, colours and motion of its items.
    fn tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let (now, pages) = (state.page(), pages(state.scope()));
        let is_ringed = has_ring(&self.tabs, window);
        // The line grows below what is chosen, in ComboBoxItemScaleAnimationDuration.
        let lengths = pages.iter().map(|(page, _)| {
            let to = if *page == now { 16. } else { 4. };
            let id = SharedString::from(format!("line {page:?}"));
            transition(id, to, way(167, [0., 0., 0., 1.]), window, cx)
        });
        let lengths: Vec<_> = lengths.collect();
        let tabs = pages.iter().zip(lengths).enumerate();
        let tabs = tabs.map(|(i, (&(page, name), length))| {
            let is_chosen = page == now;
            let line = div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .debug_selector(|| "line".into())
                        .w(px(length))
                        .h(px(3.))
                        .rounded(px(2.))
                        .bg(theme.accent),
                );
            div()
                .id(i)
                .debug_selector(|| format!("tab {i}"))
                .role(Role::Tab)
                .aria_label(t(name, cx))
                .aria_selected(is_chosen)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(pages.len())
                .relative()
                .px(px(12.))
                .pt(px(10.))
                .pb(px(7.))
                .rounded(px(4.))
                .map(|tab| match theme.contrast {
                    true => {
                        tab.hover(move |style| style.bg(theme.accent).text_color(theme.on_accent))
                    }
                    false => tab
                        .hover(move |style| style.text_color(theme.dim))
                        .active(move |style| style.text_color(theme.faint)),
                })
                .when(is_chosen, |tab| {
                    let tab = tab.aria_active_descendant().child(line);
                    tab.when(is_ringed, |tab| {
                        tab.bg(theme.ground).shadow(ring(theme.ground, theme))
                    })
                })
                .child(t(name, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.turn_to(page, cx)))
        });
        div()
            .id("tabs")
            .role(Role::TabList)
            .aria_label(t(W::Pages, cx))
            .track_focus(&self.tabs)
            .on_key_down(cx.listener(Self::tab_key))
            .flex()
            .flex_wrap()
            .py(px(4.))
            .children(tabs)
    }

    /// That nothing on the page counts, and how to change that.
    fn plain(&self, cx: &App) -> impl IntoElement + use<> {
        let state = self.state.clone();
        let on = Kind::Info.fill(theme(cx));
        let redraw = button("redraw", t(W::RedrawAgain, cx), on, cx)
            .debug_selector(|| "redraw".into())
            .disabled(state.read(cx).is_locked())
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.set_plain(false, cx)));
        let bar = Bar::new(Kind::Info, t(W::PlainOn, cx)).act(redraw);
        div().mt(px(10.)).child(bar.draw(cx))
    }
}

/// What can be done with a scope as a whole.
pub fn more(state: &Entity<State>) -> Choices {
    let [read, list, its] = [(); 3].map(|_| state.clone());
    Choices {
        name: Rc::new(|cx| t(W::More, cx)),
        read: Rc::new(move |cx| Reading {
            name: SharedString::default(),
            picture: None,
            disabled: read.read(cx).is_locked(),
        }),
        items: Rc::new(move |cx| {
            let state = list.read(cx);
            let plain = match state.is_plain() {
                true => W::RedrawAgain,
                false => W::LeaveAsIs,
            };
            let mut items = vec![Item {
                name: t(plain, cx),
                picture: None,
                is_chosen: false,
                has_line: false,
                disabled: false,
            }];
            if let Scope::Rule(i) = state.scope() {
                let count = state.model().rule_count();
                items.extend([
                    Item {
                        name: t(W::Duplicate, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: true,
                        disabled: false,
                    },
                    Item {
                        // What is on top comes last in the file.
                        name: t(W::MoveUp, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: false,
                        disabled: i + 1 >= count,
                    },
                    Item {
                        name: t(W::MoveDown, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: false,
                        disabled: i == 0,
                    },
                    Item {
                        name: t(W::DeleteRule, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: true,
                        disabled: false,
                    },
                ]);
            }
            items
        }),
        choose: Rc::new(move |pick, _, cx| {
            finish_typing(cx);
            its.update(cx, |state, cx| match (pick, state.scope()) {
                (0, _) => state.set_plain(!state.is_plain(), cx),
                (1, Scope::Rule(i)) => state.copy_rule(i, cx),
                (2, Scope::Rule(i)) => state.move_rule(i, i + 1, cx),
                (3, Scope::Rule(i)) if i > 0 => state.move_rule(i, i - 1, cx),
                (4, Scope::Rule(i)) => state.remove_rule(i, cx),
                _ => {}
            });
        }),
    }
}

impl Render for Head {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let who = div()
            .flex()
            .items_start()
            .when(self.is_narrow, |who| who.items_center())
            .gap(px(6.))
            .child(self.name(cx))
            .child(self.more.clone());
        let plain = self.state.read(cx).is_plain().then(|| self.plain(cx));
        let head = div()
            .debug_selector(|| "head".into())
            .flex()
            .flex_col()
            .flex_none()
            // Room for the focus ring of the More button.
            .pt(px(4.))
            .pl(px(14.))
            .pr(px(12.))
            .child(who)
            .child(self.tabs(window, cx))
            .children(plain);
        self.arrival.draw(head, None)
    }
}
