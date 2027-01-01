//! Adding a rule from an open window (chosen in the list or clicked on the desktop).
use crate::controls::arrival::Arrival;
use crate::controls::choice::Menu;
use crate::controls::few::{Now, few};
use crate::controls::row::{Side, line};
use crate::controls::touch::{Touch, Touched};
use crate::controls::{Reveal, button, card, dot, icon_button, link, marked, way};
use crate::link::Why;
use crate::model::{Form, Match, TitleOp, Window as DeskWindow};
use crate::names;
use crate::picture::{Icon, icon};
use crate::state::{Came, Redrawn, State, View};
use crate::theme::{TypeRamp as _, dip, ring, theme};
use crate::words::{W, say, t};
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Axis, Context, Entity, FocusHandle, FontWeight,
};
use gpui::{InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render};
use gpui::{RenderOnce, Window, div, prelude::FluentBuilder as _, px};
use gpui::{Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Task};
use gpui_base::motion::transition;
use gpui_base::{Button, Radio, RadioGroup, Scrollbar, ScrollbarAxis};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::rc::Rc;
use std::time::Duration;

type Action = Box<dyn Fn(&mut gpui::Window, &mut App)>;

/// How often redrawn is asked for the open windows after the panel stops being active.
const WATCH_STEP: Duration = Duration::from_millis(150);
/// Longest time to wait for the desktop's new focus to arrive after the panel becomes inactive.
const WATCH_LIMIT: Duration = Duration::from_millis(1000);

#[cfg(test)]
thread_local! {
    /// What Windows would say has the focus.
    pub static FRONT: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// The window that has the focus by what Windows says.
fn front() -> Option<i64> {
    #[cfg(test)]
    return FRONT.get();
    #[cfg(not(test))]
    Some(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as i64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Exe,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Always,
    Focus,
    NoFocus,
}

const WHEN: [(When, W); 3] = [
    (When::Always, W::AddAlways),
    (When::Focus, W::AddFocus),
    (When::NoFocus, W::AddNoFocus),
];

/// How an open window is shown so that several windows of one program and untitled windows can be told apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowLabel {
    pub title: SharedString,
    pub untitled: bool,
    pub details: SharedString,
    pub accessible: SharedString,
}

pub struct Add {
    state: Entity<State>,
    /// What scrolls away with the page when the panel is narrow and tight.
    pub above: Vec<AnyView>,
    pub arrival: Arrival,
    picked: Option<DeskWindow>,
    by: Target,
    when: When,
    /// The window that already had focus before this page waited, so it is not taken unless it has it again.
    prior_focused: Option<i64>,
    /// Runs for at most one second after the panel stops being active while waiting for a window.
    watching: Option<Task<()>>,
    /// The panel's own HWND if on a real window, so it is never taken as a desktop window.
    our_hwnd: Option<i64>,
    scroll: ScrollHandle,
    reveal: Reveal,
    focused: Option<FocusHandle>,
    sections: [FocusHandle; 4],
    back: FocusHandle,
    by_exe: FocusHandle,
    by_title: FocusHandle,
    when_menu: Entity<Menu>,
    confirm: FocusHandle,
    on_leave: Action,
    on_added: Action,
}

impl Add {
    pub fn new(
        state: &Entity<State>,
        on_leave: impl Fn(&mut gpui::Window, &mut App) + 'static,
        on_added: impl Fn(&mut gpui::Window, &mut App) + 'static,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let our_hwnd = window_hwnd(window);
        cx.observe_window_activation(window, |this, window, cx| {
            this.on_activation(window, cx);
        })
        .detach();
        cx.observe(state, |this, _, cx| {
            this.on_state_change(cx);
        })
        .detach();
        let (read, this) = (state.clone(), cx.weak_entity());
        let its = this.clone();
        let now = move |cx: &App| {
            let when = its.read_with(cx, |this, _| this.when).ok();
            Now {
                at: when.and_then(|when| WHEN.iter().position(|(one, _)| *one == when)),
                is_locked: read.read(cx).is_locked(),
            }
        };
        let words = WHEN.map(|(_, word)| word);
        let when = few(W::AddWhen, &words, now, move |i, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.when = WHEN[i].0;
                cx.notify();
            });
        });
        Self {
            state: state.clone(),
            above: vec![],
            arrival: Arrival::default(),
            picked: None,
            by: Target::Exe,
            when: When::Always,
            prior_focused: None,
            watching: None,
            our_hwnd,
            scroll: ScrollHandle::new(),
            reveal: Reveal::default(),
            focused: None,
            sections: [
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
            ],
            back: cx.focus_handle(),
            by_exe: cx.focus_handle(),
            by_title: cx.focus_handle(),
            when_menu: cx.new(|cx| Menu::new(when, window, cx)),
            confirm: cx.focus_handle(),
            on_leave: Box::new(on_leave),
            on_added: Box::new(on_added),
        }
    }

    pub fn enter(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.picked = None;
        self.by = Target::Exe;
        self.when = When::Always;
        self.watching = None;
        self.scroll.set_offset(Default::default());
        {
            let state = self.state.read(cx);
            self.prior_focused = self.external_focused(state);
            state.ask_list();
        }
        self.state.update(cx, |state, cx| state.go(View::Add, cx));
        self.back.focus(window, cx);
        cx.notify();
    }

    pub fn leave(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.picked = None;
        self.watching = None;
        self.state.update(cx, |state, cx| state.go(View::Pages, cx));
        (self.on_leave)(window, cx);
        cx.notify();
    }

    fn pick(&mut self, chosen: DeskWindow, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.picked = Some(chosen);
        self.by = Target::Exe;
        self.when = When::Always;
        self.watching = None;
        self.scroll.set_offset(Default::default());
        self.by_exe.focus(window, cx);
        self.state
            .update(cx, |state, _| state.come(Came::FromBelow));
        cx.notify();
    }

    fn another(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.picked = None;
        self.by = Target::Exe;
        self.when = When::Always;
        self.watching = None;
        self.scroll.set_offset(Default::default());
        {
            let state = self.state.read(cx);
            self.prior_focused = self.external_focused(state);
            state.ask_list();
        }
        self.state.update(cx, |state, _| state.come(Came::Back));
        self.back.focus(window, cx);
        cx.notify();
    }

    fn add_rule(&mut self, condition: Match, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let added = self
            .state
            .update(cx, |state, cx| state.add_rule(condition, cx));
        if added {
            self.picked = None;
            self.watching = None;
            (self.on_added)(window, cx);
        } else {
            // Bring any notice (such as rule = [...]) into sight in narrow/large layouts.
            self.scroll.set_offset(Default::default());
        }
        cx.notify();
    }

    fn external_focused(&self, state: &State) -> Option<i64> {
        state
            .desk()
            .windows
            .iter()
            .find(|w| w.focused && !is_own_window(w, self.our_hwnd))
            .map(|w| w.id)
    }

    fn on_activation(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            self.watching = None;
            self.prior_focused = self.external_focused(self.state.read(cx));
            return;
        }
        let state = self.state.read(cx);
        if state.view() != View::Add || self.picked.is_some() {
            return;
        }
        self.prior_focused = self.external_focused(state);
        if !matches!(state.redrawn(), Redrawn::Here(_)) {
            return;
        }
        state.ask_list();
        self.watching = Some(cx.spawn(async move |this, cx| {
            let mut elapsed = Duration::ZERO;
            while elapsed < WATCH_LIMIT {
                let step = WATCH_STEP.min(WATCH_LIMIT - elapsed);
                cx.background_executor().timer(step).await;
                elapsed += step;
                if elapsed < WATCH_LIMIT {
                    let keep = this
                        .update(cx, |this, cx| {
                            if this.watching.is_none() || this.picked.is_some() {
                                return false;
                            }
                            let state = this.state.read(cx);
                            if state.view() != View::Add
                                || !matches!(state.redrawn(), Redrawn::Here(_))
                            {
                                this.watching = None;
                                return false;
                            }
                            state.ask_list();
                            // If what redrawn tells is the same as before, nobody else says so.
                            this.on_state_change(cx);
                            this.picked.is_none()
                        })
                        .unwrap_or(false);
                    if !keep {
                        return;
                    }
                }
            }
            let _ = this.update(cx, |this, _| {
                this.watching = None;
            });
        }));
    }

    fn on_state_change(&mut self, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        if state.view() != View::Add || self.picked.is_some() {
            self.watching = None;
            return;
        }
        if self.watching.is_none() {
            self.prior_focused = self.external_focused(state);
            return;
        }
        let focused = state.desk().windows.iter().find(|w| w.focused);
        match focused {
            None => {
                // Focus moved to something outside redrawn's list (such as the desktop or taskbar).
                self.prior_focused = None;
            }
            Some(w) if is_own_window(w, self.our_hwnd) => {
                // Clicking a window of the panel or of redrawn itself is nothing.
            }
            Some(w) if Some(w.id) == self.prior_focused && front() != Some(w.id) => {
                // redrawn has not noticed yet. But it may also have been clicked again.
            }
            Some(w) => {
                self.picked = Some(w.clone());
                self.by = Target::Exe;
                self.when = When::Always;
                self.watching = None;
                self.scroll.set_offset(Default::default());
                cx.notify();
            }
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.leave(window, cx);
        }
    }

    fn heading(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let back = icon_button("add-back", Icon::Left, t(W::Back, cx), theme.ground, cx)
            .debug_selector(|| "add back".into())
            .track_focus(&self.back)
            .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .ml(px(-6.))
            .child(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .subtitle()
                    .child(t(W::AddTitle, cx)),
            )
    }

    fn windows_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let redrawn = state.redrawn().clone();
        let lists_windows = state.lists_windows();
        let windows: Vec<_> = state.desk().windows.iter().collect();
        let labels = describe_window_list(&windows, cx);

        let body: AnyElement = match redrawn {
            Redrawn::Here(_) if lists_windows && !windows.is_empty() => {
                let items = windows
                    .into_iter()
                    .zip(labels)
                    .enumerate()
                    .map(|(i, (win, label))| {
                        let chosen = win.clone();
                        Button::new(("pick-win", i))
                            .debug_selector(move || format!("pick window {i}"))
                            .accessibility_label(label.accessible.clone())
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .w_full()
                            .min_h(dip(36.))
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(4.))
                            .line_height(dip(20.))
                            .hover(move |style| {
                                marked(style.bg(theme.card.blend(theme.hover)), theme)
                            })
                            .focus_visible(move |style| style.shadow(ring(theme.card, theme)))
                            .child(window_line(win.dark, &label, cx).flex_1())
                            .child(icon(Icon::Right, theme.dim))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(chosen.clone(), window, cx);
                            }))
                    });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .mx(px(-4.))
                    .my(px(-4.))
                    .children(items)
                    .into_any_element()
            }
            Redrawn::Here(_) => div()
                .text_color(theme.dim)
                .child(t(W::AddNoWindows, cx))
                .into_any_element(),
            // The notice above says so already, with the button that starts it.
            Redrawn::Gone(Why::NotRunning) => div()
                .text_color(theme.dim)
                .child(t(W::AddNoRedrawn, cx))
                .into_any_element(),
            Redrawn::Unknown | Redrawn::Gone(_) => div()
                .text_color(theme.dim)
                .child(t(W::AddNoList, cx))
                .into_any_element(),
        };
        card(cx).child(body)
    }

    fn picked_view(
        &self,
        picked: &DeskWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let touched = [&self.by_exe, &self.by_title].map(|focus| Touched::new(focus, window, cx));
        let theme = theme(cx);
        let state = self.state.read(cx);
        let is_locked = state.is_locked();
        let windows: Vec<_> = state.desk().windows.iter().collect();
        // Use the live entry if the window is still open so its rules and title stay current.
        let live_pos = windows.iter().position(|w| w.id == picked.id);
        let current = live_pos.map_or(picked, |pos| windows[pos]).clone();
        let label = match live_pos {
            Some(pos) => describe_window_list(&windows, cx).swap_remove(pos),
            None => describe_window_list(&[&current], cx).swap_remove(0),
        };
        let matched: Vec<(usize, SharedString)> = {
            let rules = state.model().rules();
            state
                .model()
                .rules_for(&current, state.desk().hour)
                .into_iter()
                // As in the list: what wins is on top.
                .rev()
                .filter_map(|i| Some((i, names::rule(&rules.get(i)?.name, cx))))
                .collect()
        };

        let chosen_card = card(cx).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(window_line(current.dark, &label, cx).max_w_full())
                .child(
                    button("add-again", t(W::AddAgain, cx), theme.card, cx)
                        .debug_selector(|| "add again".into())
                        .on_click(cx.listener(|this, _, window, cx| this.another(window, cx))),
                ),
        );

        let rules_body: AnyElement = if matched.is_empty() {
            div()
                .caption()
                .text_color(theme.dim)
                .child(t(W::AddNoRules, cx))
                .into_any_element()
        } else {
            let links = matched
                .into_iter()
                .enumerate()
                .map(|(pos, (rule_i, name))| {
                    div().max_w_full().flex().child(
                        link(("matched-rule", pos), name, theme.card, cx)
                            .debug_selector(move || format!("matched rule {pos}"))
                            .max_w_full()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.picked = None;
                                this.watching = None;
                                this.state.update(cx, |state, cx| {
                                    state.select(crate::model::Scope::Rule(rule_i), cx);
                                });
                                (this.on_added)(window, cx);
                            })),
                    )
                });
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(links)
                .into_any_element()
        };
        let rules_card = card(cx)
            .gap(px(6.))
            .child(div().child(t(W::AddRules, cx)))
            .child(rules_body);

        let has_title = !current.title.trim().is_empty();
        let active_by = if has_title { self.by } else { Target::Exe };
        let by_option = |i: usize,
                         selector: &'static str,
                         target: Target,
                         text: SharedString,
                         focus: &FocusHandle,
                         total: usize| {
            let (is_chosen, is_off) = (active_by == target, is_locked);
            let touched = touched[i].clone();
            let touch = touched.now(cx);
            let weak = cx.weak_entity();
            Radio::new(("by", i))
                .debug_selector(move || selector.into())
                .track_focus(focus)
                .checked(is_chosen)
                .disabled(is_locked)
                .accessibility_label(text.clone())
                .set_position(i + 1, total)
                .flex()
                .items_start()
                .justify_start()
                .max_w_full()
                .min_h(dip(32.))
                .gap(px(8.))
                .rounded(px(4.))
                .focus_visible(move |style| style.shadow(ring(theme.card, theme)))
                .hover(move |style| marked(style, theme))
                .relative()
                .child(div().flex_none().mt(dip(6.)).child(Ball {
                    is_chosen,
                    is_off,
                    touch,
                }))
                .child(div().flex_1().min_w_0().py(dip(6.)).text_left().child(text))
                .child(touched.feel())
                .on_change(move |_, _, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.by = target;
                        cx.notify();
                    });
                })
        };
        let by_total = if has_title { 2 } else { 1 };
        let mut by_group = RadioGroup::new("add-by")
            .axis(Axis::Vertical)
            .aria_label(t(W::AddFor, cx))
            .flex()
            .flex_col()
            .items_start()
            // RadioButtonsRowSpacing.
            .gap(px(8.))
            .when(is_locked, |all| all.opacity(0.45))
            .child(by_option(
                0,
                "by exe",
                Target::Exe,
                say(W::AddProgram, &[("program", &current.exe)], cx),
                &self.by_exe,
                by_total,
            ));
        if has_title {
            by_group = by_group.child(by_option(
                1,
                "by title",
                Target::Title,
                say(W::AddTitleOnly, &[("title", &current.title)], cx),
                &self.by_title,
                by_total,
            ));
        }

        let form = Form {
            exe: if current.exe.is_empty() {
                vec![]
            } else {
                vec![current.exe.clone()]
            },
            title: (active_by == Target::Title && has_title)
                .then(|| (TitleOp::Is, current.title.clone())),
            focused: match self.when {
                When::Always => None,
                When::Focus => Some(true),
                When::NoFocus => Some(false),
            },
            dark: None,
            hours: None,
        };
        let confirm_label = t(W::AddThis, cx);
        let confirm = Button::new("add-confirm")
            .debug_selector(|| "add confirm".into())
            .track_focus(&self.confirm)
            .accessibility_label(confirm_label.clone())
            .disabled(is_locked)
            .when(is_locked, |b| b.opacity(0.45))
            .self_start()
            .max_w_full()
            .min_h(dip(32.))
            .px(px(16.))
            .py(px(4.))
            .rounded(crate::controls::ROUND)
            .bg(theme.accent)
            .text_color(theme.on_accent)
            .font_weight(FontWeight::SEMIBOLD)
            .focus_visible(move |style| style.shadow(ring(theme.card, theme)))
            .child(div().min_w_0().child(confirm_label))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.add_rule(Match::Form(form.clone()), window, cx);
            }));

        let make_card = card(cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().child(t(W::AddFor, cx)))
                    .child(by_group),
            )
            .child(line(
                t(W::AddWhen, cx),
                Side::Menu(self.when_menu.clone().into_any_element()),
                "when control".into(),
            ))
            .child(confirm);

        vec![
            self.heading(cx).into_any_element(),
            chosen_card.into_any_element(),
            rules_card.into_any_element(),
            make_card.into_any_element(),
        ]
    }
}

impl Render for Add {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        let picked = self.picked.clone();
        let sections = match &picked {
            Some(chosen) => self.picked_view(chosen, window, cx),
            None => vec![
                self.heading(cx).into_any_element(),
                self.windows_card(cx).into_any_element(),
            ],
        };
        let body = sections.into_iter().enumerate().map(|(i, section)| {
            let focus = &self.sections[i];
            let is_here = focus.contains_focused(window, cx);
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .track_focus(focus)
                .child(section)
                .when(is_here, |all| all.child(self.reveal.draw(&self.scroll)))
        });
        let above = (!self.above.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .children(self.above.iter().cloned())
        });
        let page = div()
            .id("add-page")
            .debug_selector(|| "add page".into())
            .role(Role::Region)
            .aria_label(t(W::AddTitle, cx))
            .on_key_down(cx.listener(Self::key))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(4.))
            .pl(px(14.))
            .pr(px(12.))
            .pb(px(16.))
            .children(body);
        let all = div()
            .id("add-scroll")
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

pub(crate) fn window_line(dark: bool, label: &WindowLabel, cx: &App) -> gpui::Div {
    let theme = theme(cx);
    let dot = div()
        .flex_none()
        .size(px(10.))
        .rounded(px(3.))
        .border_1()
        .border_color(theme.outline)
        .bg(if dark {
            gpui::rgb(0x2d2a3a)
        } else {
            gpui::rgb(0xf4f2ec)
        });
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(dot)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .min_w_0()
                        .text_left()
                        .when(label.untitled, |d| d.text_color(theme.dim))
                        .child(label.title.clone()),
                )
                .when(!label.details.is_empty(), |col| {
                    col.child(
                        div()
                            .min_w_0()
                            .text_left()
                            .caption()
                            .text_color(theme.dim)
                            .child(label.details.clone()),
                    )
                }),
        )
}

fn window_hwnd(window: &gpui::Window) -> Option<i64> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as i64),
        _ => None,
    }
}

/// To click on it is to use it, not to choose it.
fn is_own_window(window: &DeskWindow, our_hwnd: Option<i64>) -> bool {
    our_hwnd == Some(window.id)
        || window.exe.eq_ignore_ascii_case("redrawn-gui.exe")
        || window.exe.eq_ignore_ascii_case("redrawn.exe")
}

fn rect_size(place: [i32; 4]) -> Option<(i32, i32)> {
    let (w, h) = (place[2] - place[0], place[3] - place[1]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Builds human-readable labels for open windows, adding focus, light/dark, size, position or an index
/// when several windows of one program share the same title or have no title.
pub(crate) fn describe_window_list(windows: &[&DeskWindow], cx: &App) -> Vec<WindowLabel> {
    let join = t(W::Join, cx);
    let key_of = |w: &DeskWindow| (w.exe.to_lowercase(), w.title.trim().to_string());
    let keys: Vec<_> = windows.iter().map(|w| key_of(w)).collect();

    // First pass: base details (exe + whatever distinguishes peers with the same program and title).
    let mut base: Vec<(SharedString, bool, Vec<String>)> = Vec::with_capacity(windows.len());
    for (i, w) in windows.iter().enumerate() {
        let untitled = w.title.trim().is_empty();
        let title: SharedString = if untitled {
            t(W::Untitled, cx)
        } else {
            w.title.clone().into()
        };
        let peers: Vec<&DeskWindow> = windows
            .iter()
            .enumerate()
            .filter(|(j, _)| keys[*j] == keys[i])
            .map(|(_, peer)| *peer)
            .collect();
        let mut details = vec![];
        if !w.exe.is_empty() {
            details.push(w.exe.clone());
        }
        if peers.len() > 1 {
            let focus_differs = peers.iter().any(|p| p.focused) && peers.iter().any(|p| !p.focused);
            if focus_differs && w.focused {
                details.push(t(W::WithFocus, cx).into());
            }
            let shade_differs = peers.iter().any(|p| p.dark) && peers.iter().any(|p| !p.dark);
            if shade_differs {
                details.push(t(if w.dark { W::Dark } else { W::Light }, cx).into());
            }
            let my_size = rect_size(w.place);
            let sizes_differ = peers.iter().any(|p| rect_size(p.place) != my_size);
            if let Some((width, height)) = my_size
                && (sizes_differ || untitled)
            {
                details.push(format!("{width}×{height}"));
            }
            let same_so_far = peers.iter().filter(|p| {
                (!focus_differs || p.focused == w.focused)
                    && (!shade_differs || p.dark == w.dark)
                    && rect_size(p.place) == my_size
            });
            let pos_differs = same_so_far
                .clone()
                .any(|p| (p.place[0], p.place[1]) != (w.place[0], w.place[1]));
            if pos_differs {
                details.push(format!("({}, {})", w.place[0], w.place[1]));
            }
        } else if untitled && let Some((width, height)) = rect_size(w.place) {
            details.push(format!("{width}×{height}"));
        }
        base.push((title, untitled, details));
    }

    // Second pass: if any peers still look identical, number them in front-to-back order.
    let joined: Vec<String> = base.iter().map(|(_, _, d)| d.join(&join)).collect();
    let mut out = Vec::with_capacity(windows.len());
    for (i, (title, untitled, mut details)) in base.into_iter().enumerate() {
        let same_count = (0..windows.len())
            .filter(|&j| keys[j] == keys[i] && joined[j] == joined[i])
            .count();
        if same_count > 1 {
            let rank = (0..=i)
                .filter(|&j| keys[j] == keys[i] && joined[j] == joined[i])
                .count();
            details.push(say(W::WindowNth, &[("index", &rank.to_string())], cx).into());
        }
        let details_str: SharedString = details.join(&join).into();
        let accessible = if details_str.is_empty() {
            title.clone()
        } else {
            say(W::Part, &[("first", &title), ("second", &details_str)], cx)
        };
        out.push(WindowLabel {
            title,
            untitled,
            details: details_str,
            accessible,
        });
    }
    out
}

/// What is seen of a RadioButton beside its words.
#[derive(IntoElement)]
struct Ball {
    is_chosen: bool,
    is_off: bool,
    touch: Touch,
}

impl RenderOnce for Ball {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let touch = self.touch;
        let (line, fill, dot) = match self.is_chosen {
            true => (theme.accent, theme.accent, theme.on_accent),
            false => {
                let fill = theme.card.blend(theme.well);
                let is_seen = touch == Touch::Down && !self.is_off;
                let dot = if is_seen { theme.on_accent } else { fill };
                (theme.outline, fill, dot)
            }
        };
        // CheckGlyph, and PressedCheckGlyph for what is not chosen yet.
        let (large, ms) = match touch {
            _ if self.is_off => (14., 167),
            Touch::Down if !self.is_chosen => (10., 167),
            _ if !self.is_chosen => (4., 0),
            Touch::None => (12., 0),
            Touch::Over => (14., 250),
            Touch::Down => (10., 250),
        };
        let grow = way(ms, [0., 0., 0., 1.]);
        let large = transition("dot", large, grow, window, cx);
        let ball = dot::Track {
            fill,
            line,
            dot,
            large: [large, large],
            at: 0.,
        };
        div()
            .relative()
            .flex_none()
            .size(dip(20.))
            .child(ball.draw())
    }
}
