//! The windows that can be adjusted: all, and those of each rule. In a narrow panel it is behind a button.
use crate::controls::field::finish_typing;
use crate::controls::{Reveal, code, has_ring, marked, sheet};
use crate::model::{Name, Scope};
use crate::picture::{self, Icon, icon};
use crate::state::State;
use crate::theme::{SMALL, dip, ring, theme};
use crate::words::{W, say, t};
use crate::{names, words};
use gpui::{App, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement as _};
use gpui::{IntoElement, KeyDownEvent, ParentElement as _, Render, Role, ScrollHandle};
use gpui::{SharedString, StatefulInteractiveElement as _, Styled as _, Window, div};
use gpui::{prelude::FluentBuilder as _, px};
use gpui_base::Button;

pub struct List {
    state: Entity<State>,
    pub focus: FocusHandle,
    button: FocusHandle,
    scroll: ScrollHandle,
    reveal: Reveal,
    /// What was brought into sight last.
    seen: Scope,
    /// Whether it hides behind its button, and if so, whether that has opened it.
    pub is_narrow: bool,
    pub is_open: bool,
}

impl List {
    pub fn new(state: &Entity<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        cx.on_blur(&focus, window, |this, _, cx| {
            this.is_open = false;
            cx.notify();
        })
        .detach();
        Self {
            state: state.clone(),
            focus,
            button: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            reveal: Reveal::default(),
            seen: Scope::All,
            is_narrow: false,
            is_open: false,
        }
    }

    fn open(&mut self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = is_open;
        self.reveal.ask();
        let to = if is_open { &self.focus } else { &self.button };
        to.focus(window, cx);
        cx.notify();
    }

    fn select(&mut self, scope: Scope, cx: &mut Context<Self>) {
        // What is still being typed is for the windows that it was typed for.
        finish_typing(cx);
        self.state.update(cx, |state, cx| state.select(scope, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let (last, at) = match state.scope() {
            Scope::All => (state.model().rule_count(), 0),
            Scope::Rule(i) => (state.model().rule_count(), i + 1),
        };
        let to = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" | "escape" if self.is_open => {
                cx.stop_propagation();
                return self.open(false, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        self.select(to.checked_sub(1).map_or(Scope::All, Scope::Rule), cx);
    }

    /// The picture, the name and how many windows it is for.
    fn line(&self, scope: Scope, cx: &App) -> Div {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let (look, from) = state.model().picture(scope, state.desk());
        let is_dark = from.is_none_or(|i| state.desk().windows[i].dark);
        let (name, is_text) = name(scope, state, cx);
        let count = match scope {
            Scope::All => None,
            Scope::Rule(i) => state.windows_of(i).map(|all| match all.len() {
                0 => t(W::NoWindow, cx),
                1 => t(W::OneWindow, cx),
                n => say(W::Windows, &[&n.to_string()], cx),
            }),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .child(picture::window(look, is_dark))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .line_height(dip(18.))
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .when(is_text, |name| code(name).text_size(dip(13.)))
                            .child(name),
                    )
                    .children(count.map(|count| {
                        div()
                            .text_size(dip(SMALL))
                            .line_height(dip(16.))
                            .text_color(theme.dim)
                            .child(count)
                    })),
            )
    }

    fn item(
        &self,
        place: usize,
        scope: Scope,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let is_chosen = self.state.read(cx).scope() == scope;
        let (name, _) = name(scope, self.state.read(cx), cx);
        let bar = div()
            .absolute()
            .left_0()
            .top(px(14.))
            .bottom(px(14.))
            .w(px(3.))
            .rounded(px(2.))
            .bg(theme.accent);
        div()
            .id(place)
            .debug_selector(|| format!("scope {place}"))
            .role(Role::ListBoxOption)
            .aria_label(name)
            .aria_selected(is_chosen)
            .aria_position_in_set(place + 1)
            .aria_size_of_set(self.state.read(cx).model().rule_count() + 1)
            .relative()
            .flex_none()
            .px(px(8.))
            .py(px(6.))
            .min_h(px(48.))
            .flex()
            .items_center()
            .mb(px(2.))
            .rounded(px(4.))
            .hover(move |style| marked(style.bg(theme.hover), theme))
            .when(is_chosen, |item| {
                let item = marked(item.bg(theme.chosen), theme);
                let item = item.aria_active_descendant().child(bar);
                item.child(self.reveal.draw(&self.scroll))
                    .when(has_ring(&self.focus, window), |item| {
                        item.shadow(ring(theme.ground, theme)[..1].to_vec())
                    })
            })
            .child(self.line(scope, cx).flex_1())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select(scope, cx);
                if this.is_narrow {
                    this.open(false, window, cx);
                }
            }))
    }

    fn all(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let count = self.state.read(cx).model().rule_count();
        let order = (count > 1).then(|| {
            div()
                .text_size(dip(SMALL))
                .text_color(theme.dim)
                .child(t(W::LowerWin, cx))
        });
        let head = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .items_baseline()
            .gap_x(px(8.))
            .px(px(8.))
            .pt(px(14.))
            .pb(px(6.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(W::Rules, cx)),
            )
            .children(order);
        let none = (count == 0).then(|| {
            div()
                .flex_none()
                .px(px(8.))
                .text_color(theme.dim)
                .child(t(W::NoRules, cx))
        });
        div()
            .id("list")
            .role(Role::ListBox)
            .aria_label(t(W::Scopes, cx))
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            // Room for the frame of the focus.
            .p(px(4.))
            .child(self.item(0, Scope::All, window, cx))
            .child(head)
            .children(none)
            .children((0..count).map(|i| self.item(i + 1, Scope::Rule(i), window, cx)))
    }

    /// What stands for the list in a narrow panel.
    fn button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let scope = self.state.read(cx).scope();
        let (name, _) = name(scope, self.state.read(cx), cx);
        Button::new("scope")
            .debug_selector(|| "scope".into())
            .track_focus(&self.button)
            .accessibility_label(say(W::Says, &[&t(W::Scopes, cx), &name], cx))
            .aria_expanded(self.is_open)
            .w_full()
            .justify_between()
            .gap(px(8.))
            .min_h(px(48.))
            .pl(px(8.))
            .pr(px(10.))
            .py(px(6.))
            .rounded(px(4.))
            .border_1()
            .border_color(theme.outline)
            .bg(theme.card)
            .line_height(dip(20.))
            .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
            .on_click(cx.listener(|this, _, window, cx| this.open(!this.is_open, window, cx)))
            .child(self.line(scope, cx).flex_1())
            .child(icon(Icon::Down, theme.text))
    }
}

/// And whether it is a text as in the file.
pub fn name(scope: Scope, state: &State, cx: &App) -> (SharedString, bool) {
    let Scope::Rule(i) = scope else {
        return (words::t(W::All, cx), false);
    };
    match state.model().rules().get(i) {
        Some(rule) => {
            let is_text = matches!(rule.name, Name::Text(_));
            (names::rule(&rule.name, cx), is_text)
        }
        None => Default::default(),
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Also when an undo has changed it.
        let scope = self.state.read(cx).scope();
        if scope != self.seen {
            self.seen = scope;
            self.reveal.ask();
        }
        if !self.is_narrow {
            return div()
                .flex_none()
                .w(px(184.))
                .h_full()
                .pl(px(4.))
                .pb(px(8.))
                .child(self.all(window, cx));
        }
        let list = self.is_open.then(|| {
            let place = sheet("rules", cx)
                .occlude()
                .absolute()
                .top_full()
                .left_0()
                .right_0()
                .mt(px(4.))
                .max_h(window.viewport_size().height * 0.6)
                .child(self.all(window, cx));
            gpui::deferred(place).with_priority(1)
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .mx(px(12.))
            .mb(px(8.))
            .child(self.button(cx))
            .children(list)
    }
}
