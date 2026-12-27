//! A few choices beside each other.
use super::row::{Parts, Row};
use crate::model::{Gesture, Value};
use crate::theme::{dip, ring, theme};
use crate::words::{W, t};
use gpui::{Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, Render};
use gpui::{ParentElement as _, Styled as _, Window, prelude::FluentBuilder as _, px};
use gpui_base::{Radio, RadioGroup};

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
            Radio::new(i)
                .track_focus(&self.focus[i])
                .checked(is_chosen)
                .disabled(is_locked)
                .set_position(i + 1, self.choices.len())
                .accessibility_label(t(*name, cx))
                .flex()
                .flex_auto()
                .items_center()
                .justify_center()
                .min_h(dip(22.))
                .px(px(8.))
                .rounded(px(3.))
                .hover(move |style| style.bg(theme.hover))
                .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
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
                .on_change(move |_, _, _, cx| {
                    let value = value.clone();
                    state.update(cx, |state, cx| {
                        let _ = state.set(leaf, value, Gesture::Once, cx);
                    });
                })
                .child(t(*name, cx))
        });
        let group = RadioGroup::new("choices")
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(5.))
            .border_1()
            .border_color(theme.outline)
            .bg(theme.ground)
            .when(is_locked, |all| all.opacity(0.45))
            .children(all);
        let focus = &self.focus[chosen.unwrap_or(0)];
        let parts = Parts {
            below: Some(group.into_any_element()),
            ..Default::default()
        };
        self.row.draw(parts, focus, cx)
    }
}
