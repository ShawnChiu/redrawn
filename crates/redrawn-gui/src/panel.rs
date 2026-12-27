//! The panel as a whole: its title bar, the list, the tabs with their pages, and the buttons at the bottom.
use crate::controls::field::finish_typing;
use crate::controls::switch::switch;
use crate::controls::{button, code, has_ring, icon_button};
use crate::link::Why;
use crate::list::{self, List};
use crate::model::{self, Page, Scope};
use crate::pages::Sheet;
use crate::picture::{Icon, icon};
use crate::state::{Redrawn, State, Trouble};
use crate::theme::{SMALL, Theme, dip, ring, theme, ui_font};
use crate::words::{Tongue, W, say, t};
use crate::{names, window};
use gpui::{AnyElement, App, AppContext as _, Context, Entity, FocusHandle, FontWeight};
use gpui::{InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, MouseButton};
use gpui::{ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _};
use gpui::{
    Styled as _, Window, WindowControlArea, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_base::input::{Redo, Undo};
use gpui_base::{Button, StyledExt as _};

const PAGES: [(Page, W); 4] = [
    (Page::Shape, W::Shape),
    (Page::Glass, W::Glass),
    (Page::Colour, W::Colour),
    (Page::Motion, W::Motion),
];
/// A panel that is not so wide has no room for the list.
const NARROW: f32 = 480.;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-z", Undo, None),
        KeyBinding::new("ctrl-y", Redo, None),
        KeyBinding::new("ctrl-shift-z", Redo, None),
    ]);
}

pub struct Panel {
    state: Entity<State>,
    list: Entity<List>,
    sheets: Vec<Entity<Sheet>>,
    /// Has the focus when nothing else has, so that keys are still heard.
    focus: FocusHandle,
    tabs: FocusHandle,
    power: FocusHandle,
    peek: FocusHandle,
    is_peeking: bool,
}

impl Panel {
    pub fn new(state: Entity<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| List::new(&state, window, cx));
        let sheets = PAGES.map(|(page, _)| cx.new(|cx| Sheet::new(&state, page, window, cx)));
        let (focus, peek) = (cx.focus_handle(), cx.focus_handle());
        list.read(cx).focus.clone().focus(window, cx);
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Tongue>(|_, cx| cx.notify()).detach();
        cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx))
            .detach();
        // A key that comes up elsewhere is not heard.
        cx.on_blur(&peek, window, |this, _, cx| this.hold(false, cx))
            .detach();
        cx.observe_window_activation(window, |this, _, cx| this.hold(false, cx))
            .detach();
        let its = state.clone();
        window.on_window_should_close(cx, move |_, cx| {
            finish_typing(cx);
            its.update(cx, |state, cx| state.save(cx));
            true
        });
        Self {
            state,
            list,
            sheets: sheets.into(),
            focus,
            tabs: cx.focus_handle().tab_stop(true),
            power: cx.focus_handle(),
            peek,
            is_peeking: false,
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.travel(State::undo, cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.travel(State::redo, cx);
    }

    fn travel(&mut self, go: fn(&mut State, &mut Context<State>), cx: &mut Context<Self>) {
        // What is not a value yet is undone in its field.
        if finish_typing(cx) {
            cx.stop_propagation();
            self.state.update(cx, go);
        }
    }

    fn hold(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.is_peeking != on {
            self.is_peeking = on;
            self.state.read(cx).peek(on);
            cx.notify();
        }
    }

    fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.state.update(cx, |state, cx| state.turn_to(page, cx));
    }

    fn status(&self, cx: &App) -> Option<bool> {
        match self.state.read(cx).redrawn() {
            Redrawn::Here(status) => Some(status.on),
            _ => None,
        }
    }

    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let status = self.status(cx);
        let state = self.state.clone();
        let is_on = status == Some(true);
        let name = t(W::Power, cx);
        let power = switch(name, is_on, false, theme.ground, &self.power, window, cx)
            .disabled(status.is_none())
            .when(status.is_none(), |all| all.opacity(0.45))
            .mr(px(10.))
            .on_change(move |on, _, _, cx| state.read(cx).power(on));
        let close = Button::new("close")
            .window_control_area(WindowControlArea::Close)
            .accessibility_label(t(W::Close, cx))
            .w(px(46.))
            .h_full()
            .hover(|style| style.bg(gpui::rgb(0xc42b1c)))
            .focus_visible(move |style| style.border_2().border_color(theme.focus))
            // Only by a key. The mouse is Windows' own business there.
            .on_click(|_, window, _| window::close(window))
            .child(icon(Icon::Close, theme.text));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(dip(40.))
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .pl(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(W::Redrawn, cx)),
            )
            .child(power)
            .child(close)
    }

    /// What is to be known about the panel as a whole.
    fn state_of_all(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.state.read(cx);
        let mut all = vec![];
        if let Some(mistake) = state.model().broken() {
            let line = mistake.line.to_string();
            let (title, why) = match &mistake.why {
                model::Why::Unreadable(why) => (t(W::FileUnreadable, cx), why.clone().into()),
                model::Why::NotUtf8 => (say(W::FileWrong, &[&line], cx), t(W::NotUtf8, cx)),
                model::Why::Says(why) => (say(W::FileWrong, &[&line], cx), why.clone().into()),
            };
            let text = (!mistake.text.is_empty()).then(|| {
                let text = code(div()).text_size(dip(13.));
                text.child(mistake.text.clone())
            });
            all.push(notice(true, title, cx, |notice| {
                let notice = notice.children(text).child(why);
                notice.child(t(W::FileWrongMore, cx))
            }));
        }
        match state.trouble() {
            Some(Trouble::NotSaved) => all.push(notice(true, t(W::NotSaved, cx), cx, |n| n)),
            Some(Trouble::Lost) => all.push(notice(true, t(W::Lost, cx), cx, |n| n)),
            None => {}
        }
        match state.redrawn() {
            Redrawn::Unknown => {}
            Redrawn::Here(status) if status.on => {}
            Redrawn::Here(_) => all.push(notice(false, t(W::Paused, cx), cx, |n| n)),
            Redrawn::Gone(why) => {
                let title = match why {
                    Why::NotRunning => W::Stopped,
                    Why::OtherVersion => W::OtherVersion,
                    Why::Unreachable => W::Unreachable,
                };
                let more = t(W::StoppedMore, cx);
                all.push(notice(false, t(title, cx), cx, |notice| {
                    notice.child(div().font_normal().child(more))
                }));
            }
        }
        all
    }

    /// The name of the scope, and which windows it is for now.
    fn head(&self, is_narrow: bool, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let scope = state.scope();
        let (name, is_text) = list::name(scope, state, cx);
        let windows = match scope {
            Scope::All => Some(t(W::AllMore, cx)),
            Scope::Rule(i) => state.windows_of(i).map(|all| match all[..] {
                [] => t(W::NoWindow, cx),
                [one] => say(W::NowFor, &[&one.title], cx),
                [first, ..] => names::many(W::NowMany, &first.title, all.len(), cx),
            }),
        };
        let title = div()
            .line_clamp(3)
            .text_ellipsis()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(dip(16.))
            .line_height(dip(22.))
            .when(is_text, |title| {
                code(title).font_normal().text_size(dip(13.))
            })
            .child(name);
        div()
            .flex()
            .flex_col()
            .when(!is_narrow, |head| head.min_h(px(46.)).child(title))
            .children(windows.map(|windows| {
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(windows)
            }))
    }

    fn tab_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let page = self.state.read(cx).page();
        let at = PAGES.iter().position(|(p, _)| *p == page).unwrap_or(0);
        let to = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "right" => (at + 1) % PAGES.len(),
            "left" => (at + PAGES.len() - 1) % PAGES.len(),
            "home" => 0,
            "end" => PAGES.len() - 1,
            _ => return,
        };
        cx.stop_propagation();
        self.turn_to(PAGES[to].0, cx);
    }

    fn tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let now = self.state.read(cx).page();
        let is_ringed = has_ring(&self.tabs, window);
        let tabs = PAGES.into_iter().enumerate().map(|(i, (page, name))| {
            let is_chosen = page == now;
            let line = div()
                .absolute()
                .left(px(10.))
                .right(px(10.))
                .bottom(px(-1.))
                .h(px(3.))
                .rounded(px(2.))
                .bg(theme.accent);
            div()
                .id(i)
                .debug_selector(|| format!("tab {i}"))
                .role(Role::Tab)
                .aria_label(t(name, cx))
                .aria_selected(is_chosen)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(PAGES.len())
                .relative()
                .min_h(dip(34.))
                .px(px(12.))
                .pt(px(5.))
                .pb(px(7.))
                .rounded(px(4.))
                .text_color(theme.dim)
                .hover(move |style| style.text_color(theme.text))
                .when(is_chosen, |tab| {
                    let tab = tab.aria_active_descendant().text_color(theme.text);
                    let tab = tab.font_weight(FontWeight::SEMIBOLD).child(line);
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
            .track_focus(&self.tabs)
            .on_key_down(cx.listener(Self::tab_key))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .mt(px(6.))
            .border_b_1()
            .border_color(theme.line)
            .children(tabs)
    }

    fn step_button(&self, is_undo: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.state.read(cx).model();
        let (picture, name, with) = match is_undo {
            true => (Icon::Undo, W::Undo, W::UndoWhat),
            false => (Icon::Redo, W::Redo, W::RedoWhat),
        };
        let next = if is_undo {
            model.undoes()
        } else {
            model.redoes()
        };
        let what = next.and_then(|at| names::what(at.what));
        let label = match what {
            Some(what) => say(with, &[&t(what, cx)], cx),
            None => t(name, cx),
        };
        let id = if is_undo { "undo" } else { "redo" };
        icon_button(id, picture, label, theme(cx).ground, cx)
            .debug_selector(move || id.into())
            .disabled(next.is_none())
            .when(next.is_none(), |button| button.opacity(0.4))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.travel(if is_undo { State::undo } else { State::redo }, cx);
            }))
    }

    fn peek_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let is_there = self.status(cx).is_some();
        let hold = |on: bool| {
            cx.listener(move |this: &mut Self, _: &gpui::MouseUpEvent, _, cx| this.hold(on, cx))
        };
        let (up, up_outside) = (hold(false), hold(false));
        button("peek", t(W::Peek, cx), theme.ground, cx)
            .debug_selector(|| "peek".into())
            // With large text it takes two lines.
            .flex_initial()
            .min_w_0()
            .track_focus(&self.peek)
            .disabled(!is_there)
            .when(!is_there, |button| button.opacity(0.4))
            .when(self.is_peeking, |button| {
                button.bg(theme.accent).text_color(theme.on_accent)
            })
            .when(is_there, |button| {
                button
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.hold(true, cx)),
                    )
                    .on_mouse_up(MouseButton::Left, up)
                    .on_mouse_up_out(MouseButton::Left, up_outside)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                            this.hold(true, cx);
                        }
                    }))
                    .on_key_up(cx.listener(|this, _, _, cx| this.hold(false, cx)))
            })
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .min_h(px(44.))
            .pl(px(8.))
            .pr(px(12.))
            .py(px(6.))
            .border_t_1()
            .border_color(theme(cx).line)
            .child(self.step_button(true, cx))
            .child(self.step_button(false, cx))
            .child(div().flex_1())
            .child(self.peek_button(cx))
    }
}

/// `more` puts in what there is to say below the title.
fn notice(
    is_bad: bool,
    title: SharedString,
    cx: &App,
    more: impl FnOnce(gpui::Div) -> gpui::Div,
) -> AnyElement {
    let theme = theme(cx);
    let color = if is_bad { theme.bad } else { theme.text };
    let body = div().flex().flex_col().flex_1().min_w_0();
    div()
        .id(title.clone())
        .role(if is_bad { Role::Alert } else { Role::Status })
        .aria_label(title.clone())
        .flex()
        .flex_none()
        .gap(px(10.))
        .mx(px(12.))
        .mb(px(8.))
        .p(px(12.))
        .rounded(px(6.))
        .border_1()
        .border_color(if is_bad { theme.bad } else { theme.line })
        .bg(theme.card)
        .child(icon(Icon::Alert, color))
        .child(more(
            body.child(div().font_weight(FontWeight::SEMIBOLD).child(title)),
        ))
        .into_any_element()
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        window.set_rem_size(px(16. * theme.text_scale));
        let room = NARROW * (0.5 + 0.5 * theme.text_scale);
        let is_narrow = window.viewport_size().width < px(room);
        self.list.update(cx, |list, _| list.is_narrow = is_narrow);
        let page = self.state.read(cx).page();
        let sheet = PAGES.iter().position(|(p, _)| *p == page).unwrap_or(0);
        let side = px(if is_narrow { 12. } else { 14. });
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .pl(side)
                    .pr(px(12.))
                    .child(self.head(is_narrow, cx))
                    .child(self.tabs(window, cx)),
            )
            .child(self.sheets[sheet].clone());
        let body = div()
            .flex()
            .when(is_narrow, |body| body.flex_col())
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.list.clone())
            .child(main);
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .font(ui_font())
            .text_size(dip(14.))
            .line_height(dip(20.))
            .bg(theme.ground)
            .text_color(theme.text)
            .capture_action(cx.listener(Self::undo))
            .capture_action(cx.listener(Self::redo))
            .child(self.title_bar(window, cx))
            // Never so much that nothing else has room.
            .child(
                div()
                    .id("notices")
                    .flex_none()
                    .max_h(relative(0.3))
                    .overflow_y_scroll()
                    .children(self.state_of_all(cx)),
            )
            .child(body)
            .child(self.footer(cx))
    }
}
