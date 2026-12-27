//! Editing the condition (`match`) of a rule, with a form or as an expression.
use crate::add::{describe_window_list, is_own_window, window_line};
use crate::controls::choice::{Choices, Item, Menu, Reading as ChoiceReading};
use crate::controls::field::{Entry, Field, Kind, Reading as FieldReading, finish_typing};
use crate::controls::{Reveal, button, card, icon_button, link, segments, wrong};
use crate::model::{Form, Gesture, Match, Mistake, Refused, Scope, TitleOp};
use crate::picture::Icon;
use crate::state::{State, View};
use crate::theme::{SMALL, dip, ring, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, AnyView, App, AppContext as _, Axis, Context, Entity, FocusHandle};
use gpui::{FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _};
use gpui::{
    Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
};
use gpui::{WeakEntity, Window, div, prelude::FluentBuilder as _, px};
use gpui_base::input::{InputMode, TextareaMode};
use gpui_base::{Scrollbar, ScrollbarAxis};
use std::rc::Rc;

type LeaveAction = Box<dyn Fn(bool, &mut Window, &mut App)>;

const TITLE_OPS: [(Option<TitleOp>, W); 5] = [
    (None, W::CondAny),
    (Some(TitleOp::Is), W::CondIs),
    (Some(TitleOp::Contains), W::CondContains),
    (Some(TitleOp::Starts), W::CondStarts),
    (Some(TitleOp::Ends), W::CondEnds),
];

pub struct Condition {
    state: Entity<State>,
    /// What scrolls away with the page when the panel is narrow and tight.
    pub above: Vec<AnyView>,
    /// Whether the expression is shown. That stays so while it is changed, also into one that the form can say.
    as_text: bool,
    /// Whether this visit started from the More menu, so Back/Esc returns focus there.
    from_more: bool,
    was_active: bool,
    seen_scope: Scope,
    hour_wrong: Option<SharedString>,
    exe_field: Entity<Field<InputMode>>,
    exe_menu: Entity<Menu>,
    title_op: Entity<Menu>,
    title_field: Entity<Field<InputMode>>,
    hour_from: Entity<Menu>,
    hour_to: Entity<Menu>,
    expr_field: Entity<Field<TextareaMode>>,
    scroll: ScrollHandle,
    reveal: Reveal,
    focused: Option<FocusHandle>,
    heading_focus: FocusHandle,
    form_rows: [FocusHandle; 5],
    text_rows: [FocusHandle; 2],
    matching_focus: FocusHandle,
    as_text_focus: FocusHandle,
    back: FocusHandle,
    focus_handles: [FocusHandle; 3],
    shade_handles: [FocusHandle; 3],
    time_handles: [FocusHandle; 2],
    on_leave: LeaveAction,
}

impl Condition {
    pub fn new(
        state: &Entity<State>,
        on_leave: impl Fn(bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        // Half a name, such as "zen.e", would be taken for a program.
        let exe_field =
            cx.new(|cx| Field::new(state, exe_entry(state), window, cx).only_when_done());
        let exe_menu =
            cx.new(|cx| Menu::new(open_program_choices(state), window, cx).behind(Icon::Down));
        let title_op = cx.new(|cx| Menu::new(title_op_choices(state), window, cx));
        let title_field = cx.new(|cx| Field::new(state, title_entry(state), window, cx));
        let hour_from =
            cx.new(|cx| Menu::new(hour_choices(state, weak.clone(), false), window, cx));
        let hour_to = cx.new(|cx| Menu::new(hour_choices(state, weak.clone(), true), window, cx));
        let expr_field = cx.new(|cx| Field::new(state, expr_entry(state), window, cx));

        cx.observe(&exe_field, |_, _, cx| cx.notify()).detach();
        cx.observe(&title_field, |_, _, cx| cx.notify()).detach();
        cx.observe(&expr_field, |_, _, cx| cx.notify()).detach();
        cx.observe(state, |this, state, cx| {
            let view = state.read(cx).view();
            let scope = state.read(cx).scope();
            if view != View::Condition {
                if this.was_active {
                    this.was_active = false;
                    this.as_text = false;
                    this.hour_wrong = None;
                    cx.notify();
                }
            } else {
                if !this.was_active || scope != this.seen_scope {
                    this.was_active = true;
                    this.seen_scope = scope;
                    this.as_text = false;
                    this.hour_wrong = None;
                }
                this.as_text |= this.current_form(cx).is_none();
                cx.notify();
            }
        })
        .detach();

        Self {
            state: state.clone(),
            above: vec![],
            as_text: false,
            from_more: false,
            was_active: false,
            seen_scope: state.read(cx).scope(),
            hour_wrong: None,
            exe_field,
            exe_menu,
            title_op,
            title_field,
            hour_from,
            hour_to,
            expr_field,
            scroll: ScrollHandle::new(),
            reveal: Reveal::default(),
            focused: None,
            heading_focus: cx.focus_handle(),
            form_rows: [(); 5].map(|_| cx.focus_handle()),
            text_rows: [(); 2].map(|_| cx.focus_handle()),
            matching_focus: cx.focus_handle(),
            as_text_focus: cx.focus_handle(),
            back: cx.focus_handle(),
            focus_handles: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            shade_handles: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            time_handles: [cx.focus_handle(), cx.focus_handle()],
            on_leave: Box::new(on_leave),
        }
    }

    pub fn enter(&mut self, from_more: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state.read(cx).scope(), Scope::Rule(_)) {
            return;
        }
        self.from_more = from_more;
        self.as_text = false;
        self.was_active = true;
        self.seen_scope = self.state.read(cx).scope();
        self.hour_wrong = None;
        self.scroll.set_offset(Default::default());
        self.reset_fields(window, cx);
        self.state
            .update(cx, |state, cx| state.go(View::Condition, cx));
        self.back.focus(window, cx);
        cx.notify();
    }

    /// For a new rule, which has no condition yet.
    pub fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enter(false, window, cx);
        self.exe_field.read(cx).focus(cx).focus(window, cx);
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.as_text = false;
        self.was_active = false;
        self.hour_wrong = None;
        self.reset_fields(window, cx);
        self.state.update(cx, |state, cx| state.go(View::Pages, cx));
        (self.on_leave)(self.from_more, window, cx);
        cx.notify();
    }

    fn reset_fields(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.exe_field.update(cx, |f, cx| f.reset(window, cx));
        self.title_field.update(cx, |f, cx| f.reset(window, cx));
        self.expr_field.update(cx, |f, cx| f.reset(window, cx));
    }

    fn current_rule(&self, cx: &App) -> Option<usize> {
        match self.state.read(cx).scope() {
            Scope::Rule(i) if i < self.state.read(cx).model().rule_count() => Some(i),
            _ => None,
        }
    }

    fn current_form(&self, cx: &App) -> Option<Form> {
        let i = self.current_rule(cx)?;
        self.state.read(cx).model().rules().get(i)?.form.clone()
    }

    fn set_form(&mut self, form: Form, cx: &mut Context<Self>) {
        finish_typing(cx);
        let Some(i) = self.current_rule(cx) else {
            return;
        };
        self.state.update(cx, |state, cx| {
            let _ = state.set_condition(i, Match::Form(form), Gesture::Once, cx);
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.leave(window, cx);
        }
    }

    fn heading(&self, show_form: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let back = icon_button("cond-back", Icon::Left, t(W::Back, cx), theme.ground, cx)
            .debug_selector(|| "condition back".into())
            .track_focus(&self.back)
            .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        let is_empty = self.current_form(cx) == Some(Form::default());
        let subtitle = show_form.then(|| match is_empty {
            true => t(W::CondEvery, cx),
            false => t(W::CondSub, cx),
        });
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
                            .child(t(W::CondTitle, cx)),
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

    fn place(
        &self,
        what: impl IntoElement,
        focus: &FocusHandle,
        window: &Window,
        cx: &App,
    ) -> gpui::Div {
        let is_here = focus.contains_focused(window, cx);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .track_focus(focus)
            .child(what)
            .when(is_here, |all| all.child(self.reveal.draw(&self.scroll)))
    }

    fn form_card(&self, form: &Form, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let is_locked = self.state.read(cx).is_locked();
        let has_open_exes = !open_programs(self.state.read(cx)).is_empty();

        // 1. Program chips + input + open programs menu.
        let chips: AnyElement = if form.exe.is_empty() {
            div()
                .text_color(theme.dim)
                .child(t(W::CondAnyProgram, cx))
                .into_any_element()
        } else {
            let tokens = form.exe.iter().enumerate().map(|(idx, exe)| {
                let name = exe.clone();
                let remove_label = say(W::CondRemoveProgram, &[exe], cx);
                let remove = icon_button(
                    ("remove-exe", idx),
                    Icon::Close,
                    remove_label,
                    theme.ground,
                    cx,
                )
                .debug_selector(move || format!("remove exe {idx}"))
                .disabled(is_locked)
                .when(is_locked, |b| b.opacity(0.45))
                .on_click(cx.listener(move |this, _, window, cx| {
                    finish_typing(cx);
                    if let Some(mut f) = this.current_form(cx)
                        && idx < f.exe.len()
                    {
                        f.exe.remove(idx);
                        this.set_form(f, cx);
                        this.exe_field.read(cx).focus(cx).focus(window, cx);
                    }
                }));
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .max_w_full()
                    .pl(px(8.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(theme.outline)
                    .bg(theme.ground)
                    .child(div().min_w_0().child(name))
                    .child(remove)
            });
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(tokens)
                .into_any_element()
        };
        let exe_wrong = self.exe_field.read(cx).wrong().map(|err| {
            div()
                .id("exe-wrong")
                .debug_selector(|| "exe wrong".into())
                .child(wrong(err, cx))
        });
        let exe_row = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().child(t(W::CondProgram, cx)))
            .child(chips)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "exe field".into())
                            .flex_1()
                            .min_w_0()
                            .child(self.exe_field.clone()),
                    )
                    .when(has_open_exes, |row| {
                        row.child(
                            div()
                                .debug_selector(|| "exe open".into())
                                .flex_none()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(theme.outline)
                                .bg(theme.ground)
                                .child(self.exe_menu.clone()),
                        )
                    }),
            )
            .children(exe_wrong);

        // 2. Title operator + title text.
        let has_title = form.title.is_some();
        let title_row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().child(t(W::CondTitleRow, cx)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "title op".into())
                            .flex_1()
                            .min_w(dip(110.))
                            .child(self.title_op.clone()),
                    )
                    .when(has_title, |row| {
                        row.child(
                            div()
                                .debug_selector(|| "title field".into())
                                .flex_1()
                                .min_w(dip(110.))
                                .child(self.title_field.clone()),
                        )
                    }),
            );

        // 3. Focus (Any / With / Without).
        let focus_choices = [
            (None, W::CondAny, "focus any"),
            (Some(true), W::CondWith, "focus with"),
            (Some(false), W::CondWithout, "focus without"),
        ];
        let focus_pale = form.focused.is_none();
        let focus_items = focus_choices
            .into_iter()
            .enumerate()
            .map(|(i, (val, word, sel))| {
                let weak = cx.weak_entity();
                segments::segment(
                    i,
                    t(word, cx),
                    form.focused == val,
                    focus_pale,
                    &self.focus_handles[i],
                    cx,
                )
                .debug_selector(move || sel.into())
                .min_h(dip(28.))
                .disabled(is_locked)
                .set_position(i + 1, 3)
                .on_change(move |_, _, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(mut f) = this.current_form(cx)
                            && f.focused != val
                        {
                            f.focused = val;
                            this.set_form(f, cx);
                        }
                    });
                })
            });
        let focus_row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().child(t(W::CondFocus, cx)))
            .child(
                segments::track("cond-focus", theme)
                    .axis(Axis::Horizontal)
                    .aria_label(t(W::CondFocus, cx))
                    .when(is_locked, |all| all.opacity(0.45))
                    .children(focus_items),
            );

        // 4. Window colour (Any / Dark / Light).
        let shade_choices = [
            (None, W::CondAny, "shade any"),
            (Some(true), W::Dark, "shade dark"),
            (Some(false), W::Light, "shade light"),
        ];
        let shade_pale = form.dark.is_none();
        let shade_items = shade_choices
            .into_iter()
            .enumerate()
            .map(|(i, (val, word, sel))| {
                let weak = cx.weak_entity();
                segments::segment(
                    i,
                    t(word, cx),
                    form.dark == val,
                    shade_pale,
                    &self.shade_handles[i],
                    cx,
                )
                .debug_selector(move || sel.into())
                .min_h(dip(28.))
                .disabled(is_locked)
                .set_position(i + 1, 3)
                .on_change(move |_, _, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(mut f) = this.current_form(cx)
                            && f.dark != val
                        {
                            f.dark = val;
                            this.set_form(f, cx);
                        }
                    });
                })
            });
        let shade_row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().child(t(W::CondShade, cx)))
            .child(
                segments::track("cond-shade", theme)
                    .axis(Axis::Horizontal)
                    .aria_label(t(W::CondShade, cx))
                    .when(is_locked, |all| all.opacity(0.45))
                    .children(shade_items),
            );

        // 5. Time of day (Any time / Only between + From/To hours).
        let has_hours = form.hours.is_some();
        let time_choices = [
            (false, W::CondAnyTime, "time any"),
            (true, W::CondBetween, "time between"),
        ];
        let time_items = time_choices
            .into_iter()
            .enumerate()
            .map(|(i, (on, word, sel))| {
                let weak = cx.weak_entity();
                segments::segment(
                    i,
                    t(word, cx),
                    has_hours == on,
                    !has_hours,
                    &self.time_handles[i],
                    cx,
                )
                .debug_selector(move || sel.into())
                .min_h(dip(28.))
                .disabled(is_locked)
                .set_position(i + 1, 2)
                .on_change(move |_, _, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.hour_wrong = None;
                        if let Some(mut f) = this.current_form(cx)
                            && f.hours.is_some() != on
                        {
                            f.hours = on.then_some((21, 6));
                            this.set_form(f, cx);
                        }
                    });
                })
            });
        let hours_row = has_hours.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(dip(110.))
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_none().child(t(W::CondFrom, cx)))
                        .child(
                            div()
                                .debug_selector(|| "hour from".into())
                                .flex_1()
                                .min_w_0()
                                .child(self.hour_from.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(dip(110.))
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_none().child(t(W::CondTo, cx)))
                        .child(
                            div()
                                .debug_selector(|| "hour to".into())
                                .flex_1()
                                .min_w_0()
                                .child(self.hour_to.clone()),
                        ),
                )
        });
        let hour_wrong = self.hour_wrong.clone().map(|err| {
            div()
                .id("hour-wrong")
                .debug_selector(|| "hour wrong".into())
                .child(wrong(err, cx))
        });
        let time_row = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().child(t(W::CondTime, cx)))
            .child(
                segments::track("cond-time", theme)
                    .axis(Axis::Horizontal)
                    .aria_label(t(W::CondTime, cx))
                    .when(is_locked, |all| all.opacity(0.45))
                    .children(time_items),
            )
            .children(hours_row)
            .children(hour_wrong);

        card(cx)
            .child(self.place(exe_row, &self.form_rows[0], window, cx))
            .child(self.place(title_row, &self.form_rows[1], window, cx))
            .child(self.place(focus_row, &self.form_rows[2], window, cx))
            .child(self.place(shade_row, &self.form_rows[3], window, cx))
            .child(self.place(time_row, &self.form_rows[4], window, cx))
    }

    fn text_card(&self, is_odd: bool, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let odd_note = is_odd.then(|| {
            div()
                .debug_selector(|| "cond odd".into())
                .max_w_full()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(t(W::CondOdd, cx))
        });
        let expr_wrong = self.expr_field.read(cx).wrong().map(|err| {
            div()
                .id("expr-wrong")
                .debug_selector(|| "expr wrong".into())
                .child(wrong(err, cx))
        });
        let to_form = (!is_odd).then(|| {
            button("cond-as-form", t(W::CondAsForm, cx), theme.card, cx)
                .debug_selector(|| "cond as form".into())
                .self_start()
                .max_w_full()
                .on_click(cx.listener(|this, _, window, cx| {
                    if !finish_typing(cx) {
                        return;
                    }
                    if this.current_form(cx).is_some() {
                        this.as_text = false;
                        this.hour_wrong = None;
                        this.reset_fields(window, cx);
                        this.back.focus(window, cx);
                        cx.notify();
                    }
                }))
        });
        let expr_row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().child(t(W::CondExpr, cx)))
            .child(
                div()
                    .debug_selector(|| "expr field".into())
                    .child(self.expr_field.clone()),
            )
            .children(expr_wrong);
        card(cx)
            .children(odd_note)
            .child(self.place(expr_row, &self.text_rows[0], window, cx))
            .child(
                div()
                    .max_w_full()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(say(W::CondExprHelp, &["!"], cx)),
            )
            .children(to_form.map(|btn| self.place(btn, &self.text_rows[1], window, cx)))
    }

    /// The windows this rule matches right now. Omitted when redrawn does not list windows, so nothing already in the
    /// notice above is repeated here.
    fn matching_card(&self, rule: usize, cx: &App) -> Option<AnyElement> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let all = state.windows_of(rule)?;
        let count_text = match all.len() {
            0 => t(W::NoWindow, cx),
            1 => t(W::OneWindow, cx),
            n => say(W::Windows, &[&n.to_string()], cx),
        };
        let body: AnyElement = if all.is_empty() {
            div()
                .max_w_full()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(t(W::CondNone, cx))
                .into_any_element()
        } else {
            let labels = describe_window_list(&all, cx);
            let lines = all
                .iter()
                .zip(labels.iter())
                .map(|(w, label)| window_line(w.dark, label, cx).min_h(dip(28.)));
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(lines)
                .into_any_element()
        };
        Some(
            card(cx)
                .debug_selector(|| "cond matching".into())
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .justify_between()
                        .gap_x(px(8.))
                        .child(div().child(t(W::CondNow, cx)))
                        .child(
                            div()
                                .debug_selector(|| "cond count".into())
                                .text_size(dip(SMALL))
                                .line_height(dip(17.))
                                .text_color(theme.dim)
                                .child(count_text),
                        ),
                )
                .child(body)
                .into_any_element(),
        )
    }

    #[cfg(test)]
    pub fn expr_wrong(&self, cx: &App) -> Option<SharedString> {
        self.expr_field.read(cx).wrong()
    }

    #[cfg(test)]
    pub fn exe_wrong(&self, cx: &App) -> Option<SharedString> {
        self.exe_field.read(cx).wrong()
    }

    #[cfg(test)]
    pub fn hour_wrong(&self) -> Option<SharedString> {
        self.hour_wrong.clone()
    }

    #[cfg(test)]
    pub fn is_text_mode(&self, cx: &App) -> bool {
        self.as_text || self.current_form(cx).is_none()
    }
}

impl Render for Condition {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        let Some(rule) = self.current_rule(cx) else {
            return div().into_any_element();
        };
        let form = self.current_form(cx);
        let is_odd = form.is_none();
        let show_text = self.as_text || is_odd;
        let theme = theme(cx);

        let main_card: AnyElement = match (&form, show_text) {
            (Some(form), false) => self.form_card(form, window, cx).into_any_element(),
            _ => self.text_card(is_odd, window, cx).into_any_element(),
        };
        let matching = self.matching_card(rule, cx);
        let as_text_btn = (!show_text).then(|| {
            link("cond-as-text", t(W::CondAsText, cx), cx)
                .debug_selector(|| "cond as text".into())
                .self_start()
                .min_h(dip(28.))
                .px(px(2.))
                .flex()
                .items_center()
                .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
                .on_click(cx.listener(|this, _, window, cx| {
                    finish_typing(cx);
                    this.as_text = true;
                    this.hour_wrong = None;
                    this.expr_field.update(cx, |f, cx| f.reset(window, cx));
                    this.expr_field.read(cx).focus(cx).focus(window, cx);
                    cx.notify();
                }))
                .into_any_element()
        });

        let heading = self.place(
            self.heading(!show_text, cx),
            &self.heading_focus,
            window,
            cx,
        );
        let matching = matching.map(|card| self.place(card, &self.matching_focus, window, cx));
        let as_text_btn = as_text_btn.map(|btn| self.place(btn, &self.as_text_focus, window, cx));
        let above = (!self.above.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .children(self.above.iter().cloned())
        });
        let page = div()
            .id("cond-page")
            .debug_selector(|| "condition page".into())
            .role(Role::Region)
            .aria_label(t(W::CondTitle, cx))
            .on_key_down(cx.listener(Self::key))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(4.))
            .pl(px(14.))
            .pr(px(12.))
            .pb(px(16.))
            .child(heading)
            .child(main_card)
            .children(matching)
            .children(as_text_btn);
        let all = div()
            .id("cond-scroll")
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
            .into_any_element()
    }
}

fn is_valid_program(name: &str) -> bool {
    if name.contains(['\\', '/']) {
        return false;
    }
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty() && !ext.is_empty()
}

fn mistake_text(mistake: Mistake, cx: &App) -> SharedString {
    let says = mistake.says();
    if says.is_empty() {
        t(W::CondInvalid, cx)
    } else {
        says.to_string().into()
    }
}

fn current_form_of(state: &State) -> Option<(usize, Form)> {
    let Scope::Rule(i) = state.scope() else {
        return None;
    };
    let form = state.model().rules().get(i)?.form.clone()?;
    Some((i, form))
}

/// Distinct open program names not already listed in the rule's form.
fn open_programs(state: &State) -> Vec<String> {
    let existing = current_form_of(state)
        .map(|(_, f)| f.exe)
        .unwrap_or_default();
    let mut out: Vec<String> = vec![];
    for w in &state.desk().windows {
        if w.exe.is_empty() || is_own_window(w, None) {
            continue;
        }
        if existing.iter().any(|e| e.eq_ignore_ascii_case(&w.exe))
            || out.iter().any(|e| e.eq_ignore_ascii_case(&w.exe))
        {
            continue;
        }
        out.push(w.exe.clone());
    }
    out
}

fn exe_entry(state: &Entity<State>) -> Entry {
    let (read, write) = (state.clone(), state.clone());
    Entry {
        name: Rc::new(|cx| t(W::CondAddProgram, cx)),
        kind: Kind::Text,
        read: Rc::new(move |cx| FieldReading {
            text: String::new(),
            hint: t(W::CondAddProgram, cx),
            pale: false,
            disabled: read.read(cx).is_locked(),
        }),
        write: Rc::new(move |text, _, cx| {
            if text.is_empty() {
                return Ok(());
            }
            if !is_valid_program(text) {
                return Err(t(W::WrongExe, cx));
            }
            let res = write.update(cx, |state, cx| {
                let Some((i, mut form)) = current_form_of(state) else {
                    return Ok(());
                };
                if form.exe.iter().any(|e| e.eq_ignore_ascii_case(text)) {
                    return Ok(());
                }
                form.exe.push(text.to_string());
                state.set_condition(i, Match::Form(form), Gesture::Once, cx)
            });
            match res {
                Ok(()) => Ok(()),
                Err(Refused::Wrong(mistake)) => Err(mistake_text(mistake, cx)),
                Err(_) => Ok(()),
            }
        }),
        step: None,
    }
}

fn open_program_choices(state: &Entity<State>) -> Choices {
    let [read, items, choose] = [(); 3].map(|_| state.clone());
    Choices {
        name: Rc::new(|cx| t(W::CondOpenPrograms, cx)),
        read: Rc::new(move |cx| ChoiceReading {
            name: SharedString::default(),
            picture: None,
            pale: false,
            disabled: read.read(cx).is_locked(),
        }),
        items: Rc::new(move |cx| {
            open_programs(items.read(cx))
                .into_iter()
                .map(|exe| Item {
                    name: exe.into(),
                    picture: None,
                    is_chosen: false,
                    has_line: false,
                    disabled: false,
                })
                .collect()
        }),
        choose: Rc::new(move |pick, _, cx| {
            finish_typing(cx);
            choose.update(cx, |state, cx| {
                let list = open_programs(state);
                let Some(exe) = list.into_iter().nth(pick) else {
                    return;
                };
                let Some((i, mut form)) = current_form_of(state) else {
                    return;
                };
                form.exe.push(exe);
                let _ = state.set_condition(i, Match::Form(form), Gesture::Once, cx);
            });
        }),
    }
}

fn title_op_choices(state: &Entity<State>) -> Choices {
    let [read, items, choose] = [(); 3].map(|_| state.clone());
    Choices {
        name: Rc::new(|cx| t(W::CondTitleRow, cx)),
        read: Rc::new(move |cx| {
            let state = read.read(cx);
            let op = current_form_of(state).and_then(|(_, f)| f.title.map(|(op, _)| op));
            let word = TITLE_OPS
                .iter()
                .find(|(kind, _)| *kind == op)
                .map_or(W::CondAny, |(_, word)| *word);
            ChoiceReading {
                name: t(word, cx),
                picture: None,
                pale: op.is_none(),
                disabled: state.is_locked(),
            }
        }),
        items: Rc::new(move |cx| {
            let op = current_form_of(items.read(cx)).and_then(|(_, f)| f.title.map(|(op, _)| op));
            TITLE_OPS
                .into_iter()
                .map(|(kind, word)| Item {
                    name: t(word, cx),
                    picture: None,
                    is_chosen: kind == op,
                    has_line: false,
                    disabled: false,
                })
                .collect()
        }),
        choose: Rc::new(move |pick, _, cx| {
            finish_typing(cx);
            let Some((kind, _)) = TITLE_OPS.get(pick).copied() else {
                return;
            };
            choose.update(cx, |state, cx| {
                let Some((i, mut form)) = current_form_of(state) else {
                    return;
                };
                let text = form.title.take().map(|(_, s)| s).unwrap_or_default();
                form.title = kind.map(|op| (op, text));
                let _ = state.set_condition(i, Match::Form(form), Gesture::Once, cx);
            });
        }),
    }
}

fn title_entry(state: &Entity<State>) -> Entry {
    let (read, write) = (state.clone(), state.clone());
    Entry {
        name: Rc::new(|cx| t(W::CondTitleText, cx)),
        kind: Kind::Text,
        read: Rc::new(move |cx| {
            let state = read.read(cx);
            let text = current_form_of(state)
                .and_then(|(_, f)| f.title.map(|(_, s)| s))
                .unwrap_or_default();
            FieldReading {
                text,
                hint: t(W::CondTitleText, cx),
                pale: false,
                disabled: state.is_locked(),
            }
        }),
        write: Rc::new(move |text, gesture, cx| {
            let res = write.update(cx, |state, cx| {
                let Some((i, mut form)) = current_form_of(state) else {
                    return Ok(());
                };
                let Some((op, _)) = form.title else {
                    return Ok(());
                };
                form.title = Some((op, text.to_string()));
                state.set_condition(i, Match::Form(form), gesture, cx)
            });
            match res {
                Ok(()) => Ok(()),
                Err(Refused::Wrong(mistake)) => Err(mistake_text(mistake, cx)),
                Err(_) => Ok(()),
            }
        }),
        step: None,
    }
}

fn hour_choices(state: &Entity<State>, condition: WeakEntity<Condition>, is_end: bool) -> Choices {
    let [read, items, choose] = [(); 3].map(|_| state.clone());
    let label = if is_end { W::CondTo } else { W::CondFrom };
    Choices {
        name: Rc::new(move |cx| t(label, cx)),
        read: Rc::new(move |cx| {
            let state = read.read(cx);
            let hour = current_form_of(state)
                .and_then(|(_, f)| f.hours)
                .map_or(0, |(from, to)| if is_end { to } else { from });
            ChoiceReading {
                name: say(W::CondHour, &[&hour.to_string()], cx),
                picture: None,
                pale: false,
                disabled: state.is_locked(),
            }
        }),
        items: Rc::new(move |cx| {
            let current = current_form_of(items.read(cx))
                .and_then(|(_, f)| f.hours)
                .map(|(from, to)| if is_end { to } else { from });
            (0..24u8)
                .map(|h| Item {
                    name: say(W::CondHour, &[&h.to_string()], cx),
                    picture: None,
                    is_chosen: current == Some(h),
                    has_line: false,
                    disabled: false,
                })
                .collect()
        }),
        choose: Rc::new(move |pick, _, cx| {
            finish_typing(cx);
            let chosen = pick as u8;
            let same = choose.read_with(cx, |state, _| {
                let (_, form) = current_form_of(state)?;
                let (from, to) = form.hours?;
                let other = if is_end { from } else { to };
                Some(chosen == other)
            });
            if same == Some(true) {
                let _ = condition.update(cx, |this, cx| {
                    this.hour_wrong = Some(t(W::WrongHours, cx));
                    cx.notify();
                });
                return;
            }
            let _ = condition.update(cx, |this, cx| {
                this.hour_wrong = None;
                cx.notify();
            });
            choose.update(cx, |state, cx| {
                let Some((i, mut form)) = current_form_of(state) else {
                    return;
                };
                let Some((from, to)) = form.hours else {
                    return;
                };
                form.hours = Some(if is_end { (from, chosen) } else { (chosen, to) });
                let _ = state.set_condition(i, Match::Form(form), Gesture::Once, cx);
            });
        }),
    }
}

fn expr_entry(state: &Entity<State>) -> Entry {
    let (read, write) = (state.clone(), state.clone());
    Entry {
        name: Rc::new(|cx| t(W::CondExpr, cx)),
        kind: Kind::Code,
        read: Rc::new(move |cx| {
            let state = read.read(cx);
            let text = match state.scope() {
                Scope::Rule(i) => state.model().expression(i),
                Scope::All => String::new(),
            };
            FieldReading {
                text,
                hint: SharedString::default(),
                pale: false,
                disabled: state.is_locked(),
            }
        }),
        write: Rc::new(move |text, gesture, cx| {
            let res = write.update(cx, |state, cx| {
                let Scope::Rule(i) = state.scope() else {
                    return Ok(());
                };
                state.set_condition(i, Match::Expression(text.to_string()), gesture, cx)
            });
            match res {
                Ok(()) => Ok(()),
                Err(Refused::Wrong(mistake)) => Err(mistake_text(mistake, cx)),
                Err(_) => Ok(()),
            }
        }),
        step: None,
    }
}
