//! A few choices beside each other.
use super::row::{Parts, Row, Side};
use crate::model::{Gesture, Value};
use crate::theme::{Theme, dip, ring, theme};
use crate::words::{W, t};
use gpui::{
    App, Axis, Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, Render,
    SharedString,
};
use gpui::{
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Radio, RadioGroup};

/// One choice. With `pale`, the value is from somewhere else.
pub fn segment(
    i: usize,
    name: SharedString,
    is_chosen: bool,
    pale: bool,
    focus: &FocusHandle,
    cx: &App,
) -> Radio {
    let theme = theme(cx);
    Radio::new(i)
        .track_focus(focus)
        .checked(is_chosen)
        .accessibility_label(name.clone())
        .flex()
        .flex_auto()
        .items_center()
        .justify_center()
        .min_h(dip(26.))
        .px(px(8.))
        .rounded(px(3.))
        // On the grey of this, the text of the chosen one could not be read.
        .when(!is_chosen || pale, |it| {
            it.hover(move |style| style.bg(theme.card.blend(theme.hover)))
        })
        .focus_visible(move |style| style.shadow(ring(theme.card, theme)))
        .map(|it| match (is_chosen, pale) {
            (true, false) => it
                .bg(theme.accent)
                .text_color(theme.on_accent)
                .font_weight(FontWeight::SEMIBOLD),
            (true, true) => it
                .border_2()
                .border_color(theme.outline)
                .text_color(theme.text),
            (false, _) => it.when(pale, |it| it.text_color(theme.dim)),
        })
        .child(name)
}

/// What they lie in.
pub fn track(id: &'static str, theme: Theme) -> RadioGroup {
    RadioGroup::new(id)
        .axis(Axis::Horizontal)
        .flex()
        .flex_wrap()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(theme.card.blend(theme.rim))
        .bg(theme.card.blend(theme.well))
}

/// The row of a setting with few values.
pub struct Segments {
    row: Row,
    choices: Vec<(Value, W)>,
    focus: Vec<FocusHandle>,
}

impl Segments {
    pub fn new(row: Row, choices: Vec<(Value, W)>, cx: &mut Context<Self>) -> Self {
        let focus = choices.iter().map(|_| cx.focus_handle()).collect();
        Self {
            row,
            choices,
            focus,
        }
    }
}

impl Render for Segments {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, shown) = (theme(cx), self.row.shown(cx));
        let pale = shown.own.is_none();
        let chosen = match shown.values()[..] {
            [one] => self.choices.iter().position(|(value, _)| value == one),
            _ => None,
        };
        let is_locked = self.row.is_locked(cx);
        let all = self.choices.iter().enumerate().map(|(i, (value, name))| {
            let is_chosen = chosen == Some(i);
            let (state, leaf) = (self.row.state.clone(), self.row.leaf);
            let value = value.clone();
            segment(i, t(*name, cx), is_chosen, pale, &self.focus[i], cx)
                .disabled(is_locked)
                .set_position(i + 1, self.choices.len())
                .on_change(move |_, _, _, cx| {
                    let value = value.clone();
                    state.update(cx, |state, cx| {
                        let _ = state.set(leaf, value, Gesture::Once, cx);
                    });
                })
        });
        let group = track("choices", theme)
            .aria_label(t(self.row.name, cx))
            .when(is_locked, |all| all.opacity(0.45))
            .children(all);
        let focus = &self.focus[chosen.unwrap_or(0)];
        let parts = Parts {
            beside: Some(Side::Own(group.into_any_element())),
            ..Default::default()
        };
        self.row.draw(parts, focus, cx)
    }
}
