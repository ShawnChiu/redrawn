//! Adding a rule from an open window (chosen in the list or clicked on the desktop) or from a starter condition.
use crate::controls::segments;
use crate::controls::{Reveal, card, icon_button, link, marked};
use crate::link::Why;
use crate::model::{Form, Match, TitleOp, Window as DeskWindow};
use crate::names;
use crate::picture::{Icon, icon};
use crate::state::{Redrawn, State, View};
use crate::theme::{SMALL, dip, ring, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, AnyView, App, Axis, Context, Entity, FocusHandle, FontWeight};
use gpui::{InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render};
use gpui::{Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Task};
use gpui::{div, prelude::FluentBuilder as _, px};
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
    when_handles: [FocusHandle; 3],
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
        Self {
            state: state.clone(),
            above: vec![],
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
            when_handles: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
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

    fn open_windows<'a>(&self, state: &'a State) -> Vec<&'a DeskWindow> {
        state
            .desk()
            .windows
            .iter()
            .filter(|w| !is_own_window(w, self.our_hwnd))
            .collect()
    }

    fn heading(&self, subtitle: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let back = icon_button("add-back", Icon::Left, t(W::Back, cx), theme.ground, cx)
            .debug_selector(|| "add back".into())
            .track_focus(&self.back)
            .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(6.))
            .ml(px(-6.))
            .child(back)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .pt(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(dip(16.))
                            .line_height(dip(22.))
                            .child(t(W::AddTitle, cx)),
                    )
                    .children(subtitle.map(|text| {
                        div()
                            .max_w_full()
                            .text_size(dip(SMALL))
                            .line_height(dip(17.))
                            .text_color(theme.dim)
                            .child(text)
                    })),
            )
    }

    fn windows_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let redrawn = state.redrawn().clone();
        let lists_windows = state.lists_windows();
        let windows = self.open_windows(state);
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
                            .hover(move |style| marked(style.bg(theme.hover), theme))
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

    fn presets_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let is_locked = self.state.read(cx).is_locked();
        let presets: [(W, Match); 3] = [
            (
                W::WithoutFocus,
                Match::Form(Form {
                    focused: Some(false),
                    ..Default::default()
                }),
            ),
            (
                W::LightWindows,
                Match::Form(Form {
                    dark: Some(false),
                    ..Default::default()
                }),
            ),
            (
                W::AtNight,
                Match::Form(Form {
                    hours: Some((21, 6)),
                    ..Default::default()
                }),
            ),
        ];
        let items = presets
            .into_iter()
            .enumerate()
            .map(|(i, (word, condition))| {
                let label = t(word, cx);
                Button::new(("preset", i))
                    .debug_selector(move || format!("preset {i}"))
                    .accessibility_label(label.clone())
                    .disabled(is_locked)
                    .when(is_locked, |b| b.opacity(0.45))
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
                    .hover(move |style| marked(style.bg(theme.hover), theme))
                    .focus_visible(move |style| style.shadow(ring(theme.card, theme)))
                    .child(div().flex_1().min_w_0().text_left().child(label))
                    .child(icon(Icon::Right, theme.dim))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_rule(condition.clone(), window, cx);
                    }))
            });
        card(cx).child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .mx(px(-4.))
                .my(px(-4.))
                .children(items),
        )
    }

    fn picked_view(&self, picked: &DeskWindow, cx: &mut Context<Self>) -> [AnyElement; 4] {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let is_locked = state.is_locked();
        let windows = self.open_windows(state);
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
                    link("add-again", t(W::AddAgain, cx), cx)
                        .debug_selector(|| "add again".into())
                        .min_h(dip(28.))
                        .flex()
                        .items_center()
                        .on_click(cx.listener(|this, _, window, cx| this.another(window, cx))),
                ),
        );

        let rules_body: AnyElement = if matched.is_empty() {
            div()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(t(W::AddNoRules, cx))
                .into_any_element()
        } else {
            let links = matched
                .into_iter()
                .enumerate()
                .map(|(pos, (rule_i, name))| {
                    div().max_w_full().flex().child(
                        link(("matched-rule", pos), name, cx)
                            .debug_selector(move || format!("matched rule {pos}"))
                            .min_h(dip(28.))
                            .flex()
                            .items_center()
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
            let is_chosen = active_by == target;
            let weak = cx.weak_entity();
            Radio::new(("by", i))
                .debug_selector(move || selector.into())
                .track_focus(focus)
                .checked(is_chosen)
                .disabled(is_locked)
                .accessibility_label(text.clone())
                .set_position(i + 1, total)
                .flex()
                .items_center()
                .justify_start()
                .w_full()
                .min_h(dip(28.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(3.))
                .hover(move |style| style.bg(theme.hover))
                .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
                .map(|it| match is_chosen {
                    true => it
                        .bg(theme.accent)
                        .text_color(theme.on_accent)
                        .font_weight(FontWeight::SEMIBOLD),
                    false => it,
                })
                .child(div().flex_1().min_w_0().text_left().child(text))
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
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(5.))
            .border_1()
            .border_color(theme.outline)
            .bg(theme.ground)
            .when(is_locked, |all| all.opacity(0.45))
            .child(by_option(
                0,
                "by exe",
                Target::Exe,
                say(W::AddProgram, &[&current.exe], cx),
                &self.by_exe,
                by_total,
            ));
        if has_title {
            by_group = by_group.child(by_option(
                1,
                "by title",
                Target::Title,
                say(W::AddTitleOnly, &[&current.title], cx),
                &self.by_title,
                by_total,
            ));
        }
        let untitled_note = (!has_title).then(|| {
            div()
                .max_w_full()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(say(W::AddUntitledNote, &[&current.exe], cx))
        });

        let when_choices = [
            (When::Always, W::AddAlways, "when always"),
            (When::Focus, W::AddFocus, "when focus"),
            (When::NoFocus, W::AddNoFocus, "when no focus"),
        ];
        let when_items =
            when_choices
                .into_iter()
                .enumerate()
                .map(|(i, (choice, word, selector))| {
                    let weak = cx.weak_entity();
                    segments::segment(
                        i,
                        t(word, cx),
                        self.when == choice,
                        false,
                        &self.when_handles[i],
                        cx,
                    )
                    .debug_selector(move || selector.into())
                    .min_h(dip(28.))
                    .disabled(is_locked)
                    .set_position(i + 1, 3)
                    .on_change(move |_, _, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.when = choice;
                            cx.notify();
                        });
                    })
                });
        let when_group = segments::track("add-when", theme)
            .axis(Axis::Horizontal)
            .aria_label(t(W::AddWhen, cx))
            .when(is_locked, |all| all.opacity(0.45))
            .children(when_items);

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
            .rounded(px(4.))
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
                    .child(by_group)
                    .children(untitled_note),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().child(t(W::AddWhen, cx)))
                    .child(when_group),
            )
            .child(confirm);

        [
            self.heading(None, cx).into_any_element(),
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
        let sections: [AnyElement; 4] = match &picked {
            Some(chosen) => self.picked_view(chosen, cx),
            None => {
                let connected = matches!(self.state.read(cx).redrawn(), Redrawn::Here(_));
                let subtitle = connected.then(|| t(W::AddPick, cx));
                [
                    self.heading(subtitle, cx).into_any_element(),
                    self.windows_card(cx).into_any_element(),
                    div()
                        .pt(px(4.))
                        .px(px(2.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t(W::AddOther, cx))
                        .into_any_element(),
                    self.presets_card(cx).into_any_element(),
                ]
            }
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
            .child(page);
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
                            .text_size(dip(SMALL))
                            .line_height(dip(17.))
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

pub(crate) fn is_own_window(window: &DeskWindow, our_hwnd: Option<i64>) -> bool {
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
            details.push(say(W::WindowNth, &[&rank.to_string()], cx).into());
        }
        let details_str: SharedString = details.join(&join).into();
        let accessible = if details_str.is_empty() {
            title.clone()
        } else {
            say(W::Part, &[&title, &details_str], cx)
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
