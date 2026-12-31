//! The panel as a whole: its title bar, the list, the tabs with their pages, and the buttons at the bottom.
use crate::add::Add;
use crate::condition::Condition;
use crate::controls::field::finish_typing;
use crate::controls::switch::switch;
use crate::controls::{button, held_button, icon_button, marked, silent_icon_button, tip_below};
use crate::head::{Head, PAGES};
use crate::list::List;
use crate::model::{Form, Match, Page};
use crate::notices::Notices;
use crate::pages::Sheet;
use crate::picture::{Icon, icon};
use crate::settings::Settings;
use crate::state::{Redrawn, State, View};
use crate::theme::{Theme, TypeRamp as _, dip, theme, ui_font};
use crate::words::{ActiveLocale, W, say, t};
use crate::{names, window};
use gpui::{AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement};
use gpui::{InteractiveElement as _, KeyBinding, KeyDownEvent, MouseButton, ParentElement as _};
use gpui::{Render, Role, StatefulInteractiveElement as _, Styled as _, Window, WindowControlArea};
use gpui::{div, prelude::FluentBuilder as _, px};
use gpui_base::Button;
use gpui_base::input::{Redo, Undo};

/// A panel that is not so wide has no room for the list.
const NARROW: f32 = 480.;
/// One that is not so high has little for what does not scroll.
const LOW: f32 = 500.;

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
    head: Entity<Head>,
    notices: Entity<Notices>,
    add: Entity<Add>,
    condition: Entity<Condition>,
    settings: Entity<Settings>,
    sheets: Vec<Entity<Sheet>>,
    /// Has the focus when nothing else has, so that keys are still heard.
    focus: FocusHandle,
    power: FocusHandle,
    gear: FocusHandle,
    peek: FocusHandle,
    is_peeking: bool,
    /// The page that was shown last.
    seen: Page,
}

impl Panel {
    pub fn new(state: Entity<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let on_add = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |panel, cx| panel.add_rule(window, cx));
        };
        let weak = cx.weak_entity();
        let on_pick = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |panel, cx| panel.start_adding(window, cx));
        };
        let list = cx.new(|cx| List::new(&state, on_add, on_pick, window, cx));
        let sheets = PAGES.map(|(page, _)| cx.new(|cx| Sheet::new(&state, page, window, cx)));
        let (focus, peek, gear) = (cx.focus_handle(), cx.focus_handle(), cx.focus_handle());
        let weak_cond = cx.weak_entity();
        let on_condition = move |from_more: bool, window: &mut Window, cx: &mut App| {
            let _ = weak_cond.update(cx, |panel, cx| panel.edit_condition(from_more, window, cx));
        };
        let head = cx.new(|cx| Head::new(&state, on_condition, window, cx));
        let settings = cx.new(|cx| Settings::new(&state, &gear, window, cx));
        let leave_list = list.clone();
        let added_list = list.clone();
        let add = cx.new(|cx| {
            Add::new(
                &state,
                move |window, cx| leave_list.read(cx).pick_focus_handle().focus(window, cx),
                move |window, cx| added_list.read(cx).scope_focus_handle().focus(window, cx),
                window,
                cx,
            )
        });
        let leave_head = head.clone();
        let condition = cx.new(|cx| {
            Condition::new(
                &state,
                move |from_more, window, cx| {
                    let handle = match from_more {
                        true => leave_head.read(cx).more_focus_handle(cx),
                        false => leave_head.read(cx).edit_condition_focus_handle(),
                    };
                    handle.focus(window, cx);
                },
                window,
                cx,
            )
        });
        list.read(cx).focus.clone().focus(window, cx);
        cx.observe(&state, |this, _, cx| {
            if this.status(cx).is_none() {
                this.is_peeking = false;
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        cx.observe_global::<ActiveLocale>(|_, cx| cx.notify())
            .detach();
        cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx))
            .detach();
        // A key that comes up elsewhere is not heard.
        cx.on_blur(&peek, window, |this, _, cx| this.hold(false, cx))
            .detach();
        cx.observe_window_activation(window, |this, _, cx| this.hold(false, cx))
            .detach();
        let (its, saves) = (state.clone(), state.clone());
        window.on_window_should_close(cx, move |_, cx| {
            finish_typing(cx);
            saves.update(cx, |state, cx| state.save_at_last(cx));
            true
        });
        Self {
            state,
            list,
            head,
            notices: cx.new(|_| Notices::new(&its)),
            add,
            condition,
            settings,
            sheets: sheets.into(),
            focus,
            power: cx.focus_handle(),
            gear,
            peek,
            is_peeking: false,
            seen: Page::Shape,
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

    /// It is there at once, as all that is done here, and the user says next what it is for.
    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        let every = Match::Form(Form::default());
        if self.state.update(cx, |state, cx| state.add_rule(every, cx)) {
            self.condition
                .update(cx, |condition, cx| condition.begin(window, cx));
        }
    }

    fn start_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.add.update(cx, |add, cx| add.enter(window, cx));
    }

    fn edit_condition(&mut self, from_more: bool, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.condition
            .update(cx, |condition, cx| condition.enter(from_more, window, cx));
    }

    #[cfg(test)]
    pub fn condition(&self) -> Entity<Condition> {
        self.condition.clone()
    }

    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        let is_open = self.state.read(cx).view() == View::Settings;
        self.settings.update(cx, |settings, cx| match is_open {
            true => settings.leave(window, cx),
            false => settings.enter(window, cx),
        });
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
        // It is on its way as soon as the user has asked for it.
        let is_on = status == Some(true) || state.read(cx).is_starting();
        let is_off = status.is_none() && !state.read(cx).can_start();
        let name = t(W::Power, cx);
        let power = switch(name, is_on, false, theme.ground, &self.power, window, cx)
            .debug_selector(|| "power".into())
            .disabled(is_off)
            .when(is_off, |all| all.opacity(0.45))
            .mr(px(10.))
            .on_change(move |on, _, _, cx| match status {
                Some(_) => state.read(cx).power(on),
                None => state.update(cx, |state, cx| state.start(cx)),
            });
        let is_open = self.state.read(cx).view() == View::Settings;
        let gear = silent_icon_button("gear", Icon::Gear, t(W::Settings, cx), theme.ground, cx)
            .debug_selector(|| "gear".into())
            // Below the 40 DIP title bar so it does not cover the word beside the switch.
            .tooltip(tip_below(t(W::Settings, cx), 42.))
            .track_focus(&self.gear)
            .aria_expanded(is_open)
            .when(is_open, |gear| {
                marked(gear.bg(theme.ground.blend(theme.hover)), theme)
            })
            .mr(px(10.))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_settings(window, cx)));
        let close = Button::new("close")
            .window_control_area(WindowControlArea::Close)
            .accessibility_label(t(W::Close, cx))
            .flex_none()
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
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .pl(px(16.))
                    .caption()
                    .child(div().min_w_0().truncate().child(t(W::Redrawn, cx))),
            )
            .child(gear)
            .child(power)
            .child(close)
    }

    /// The list and the page. In a low panel, what is above a page scrolls away with it.
    fn body(
        &mut self,
        is_narrow: bool,
        is_low: bool,
        scrolls_all: bool,
        notices: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = self.state.read(cx).view();
        let main = match view {
            View::Add => {
                let above: Vec<AnyView> = match scrolls_all {
                    true => vec![self.notices.clone().into(), self.list.clone().into()],
                    false => vec![],
                };
                self.add.update(cx, |add, _| add.above = above);
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.add.clone())
            }
            View::Condition => {
                let above: Vec<AnyView> = match scrolls_all {
                    true => vec![self.notices.clone().into(), self.list.clone().into()],
                    false => vec![],
                };
                self.condition
                    .update(cx, |condition, _| condition.above = above);
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.condition.clone())
            }
            View::Pages | View::Settings => {
                let page = self.state.read(cx).page();
                let sheet = PAGES.iter().position(|(p, _)| *p == page).unwrap_or(0);
                let sheet = self.sheets[sheet].clone();
                let above: Vec<AnyView> = match (scrolls_all, is_low) {
                    (true, _) => vec![
                        self.notices.clone().into(),
                        self.list.clone().into(),
                        self.head.clone().into(),
                    ],
                    (false, true) => vec![self.head.clone().into()],
                    (false, false) => vec![],
                };
                let is_new = std::mem::replace(&mut self.seen, page) != page;
                sheet.update(cx, |sheet, _| {
                    // The tab that was pressed stays where it is.
                    if is_new && (is_low || scrolls_all) {
                        sheet.to_top();
                    }
                    sheet.above = above;
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .when(!is_low && !scrolls_all, |main| {
                        main.child(self.head.clone())
                    })
                    .child(sheet)
            }
        };
        div()
            .flex()
            .when(is_narrow, |body| body.flex_col())
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(!scrolls_all, |body| body.child(self.list.clone()))
            .child(match notices {
                Some(notices) => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(notices)
                    .child(main),
                None => main,
            })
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
        let what = next.and_then(|at| names::what(at.what, cx));
        let label = match what {
            Some(what) => say(with, &[("action", &what)], cx),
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
        let button = if self.is_peeking { held_button } else { button };
        button("peek", t(W::Peek, cx), theme.ground, cx)
            .debug_selector(|| "peek".into())
            // With large text it takes two lines.
            .flex_initial()
            .min_w_0()
            .track_focus(&self.peek)
            .disabled(!is_there)
            .when(!is_there, |button| button.opacity(0.4))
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

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        window.set_rem_size(px(16. * theme.text_scale));
        let size = window.viewport_size();
        let is_narrow = size.width < px(NARROW * (0.5 + 0.5 * theme.text_scale));
        let is_low = size.height < px(LOW * theme.text_scale);
        self.list.update(cx, |list, _| list.is_narrow = is_narrow);
        self.head.update(cx, |head, _| head.is_narrow = is_narrow);
        // Never so much that nothing else has room.
        let notices = div()
            .id("notices")
            .flex_none()
            .max_h(size.height * 0.3)
            .overflow_y_scroll()
            .child(self.notices.clone())
            .into_any_element();
        let is_settings = self.state.read(cx).view() == View::Settings;
        // In a narrow panel with large text or little height, notices and the list scroll with the page rather than shrinking.
        let scrolls_all = is_narrow && (is_low || theme.text_scale > 1.);
        // Otherwise they are above the page, but not above the list beside it.
        let (above, beside) = match (scrolls_all, is_settings || is_narrow) {
            (true, _) => (None, None),
            (false, true) => (Some(notices), None),
            (false, false) => (None, Some(notices)),
        };
        self.settings.update(cx, |settings, _| {
            settings.notices = scrolls_all.then(|| self.notices.clone());
        });
        let live = self.state.read(cx).announcement().map(|(seq, text)| {
            div()
                .id(("live", seq))
                .absolute()
                .size_0()
                .overflow_hidden()
                .role(Role::Status)
                .aria_label(text.clone())
                .a11y_synthetic_children(|builder| {
                    builder
                        .parent_node()
                        .set_live(gpui::accesskit::Live::Polite);
                })
        });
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
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape"
                    && !event.keystroke.modifiers.modified()
                    && this.list.read(cx).is_dragging()
                {
                    this.list.update(cx, |list, cx| list.cancel_drag(cx));
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    match this.state.read(cx).view() {
                        View::Add => {
                            this.add.update(cx, |add, cx| add.leave(window, cx));
                            cx.stop_propagation();
                        }
                        View::Condition => {
                            this.condition
                                .update(cx, |condition, cx| condition.leave(window, cx));
                            cx.stop_propagation();
                        }
                        View::Settings => {
                            this.settings
                                .update(cx, |settings, cx| settings.leave(window, cx));
                            cx.stop_propagation();
                        }
                        View::Pages => {}
                    }
                }
            }))
            .child(self.title_bar(window, cx))
            .children(above)
            .child(match is_settings {
                true => self.settings.clone().into_any_element(),
                false => self
                    .body(is_narrow, is_low, scrolls_all, beside, cx)
                    .into_any_element(),
            })
            .child(self.footer(cx))
            .children(live)
    }
}
