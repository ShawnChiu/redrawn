//! On or off.
use super::row::{Control, Parts, Row, Side};
use super::{has_ring, marked, ringed};
use crate::model::{Gesture, Value};
use crate::picture::{Icon, icon};
use crate::theme::{Theme, dip, halo, theme};
use crate::words::{W, t};
use gpui::{App, Context, FocusHandle, Hsla, InteractiveElement as _, IntoElement, Render};
use gpui::{ParentElement as _, SharedString, Styled as _, Window, div};
use gpui::{prelude::FluentBuilder as _, px, relative};
use gpui_base::{Checkbox, Switch, SwitchThumb, SwitchTrack};

/// `on` is what lies around it. With `is_mixed`, it depends on the window, and `is_on` is only that of some.
pub fn switch(
    name: SharedString,
    is_on: bool,
    is_mixed: bool,
    on: Hsla,
    focus: &FocusHandle,
    window: &Window,
    cx: &App,
) -> Switch {
    let theme = theme(cx);
    let word = t(if is_on { W::On } else { W::Off }, cx);
    Switch::new("switch")
        .track_focus(focus)
        .checked(is_on)
        .accessibility_label(name)
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(dip(28.))
        .px(px(2.))
        .map(|all| ringed(all.rounded(px(4.)), has_ring(focus, window), on, theme))
        .when(is_mixed, |all| all.text_color(theme.dim))
        .child(word)
        .child(track(is_on, is_mixed, on, theme))
}

fn track(is_on: bool, is_mixed: bool, on: Hsla, theme: Theme) -> impl IntoElement {
    let (ground, line, dot) = match (is_on, is_mixed) {
        (true, false) => (theme.accent, theme.accent, theme.on_accent),
        (true, true) => (gpui::transparent_black(), theme.outline, theme.outline),
        (false, _) => (on.blend(theme.well), theme.outline, theme.dim),
    };
    SwitchTrack::new("track")
        .checked(is_on)
        .relative()
        .flex_none()
        .w(dip(40.))
        .h(dip(20.))
        .rounded_full()
        .bg(ground)
        .map(|track| match is_on && is_mixed {
            true => track.border_2(),
            false => track.border_1(),
        })
        .border_color(line)
        .child(
            SwitchThumb::new(is_on)
                .absolute()
                .top(relative(0.5))
                .mt(dip(-6.))
                .map(|thumb| match is_on {
                    true => thumb.right(dip(3.)),
                    false => thumb.left(dip(3.)),
                })
                .size(dip(12.))
                .rounded_full()
                .bg(dot),
        )
}

/// How high it is, in DIP, with its name on one line.
pub const CHECK: f32 = 28.;

/// A box to tick, for what goes with something else.
pub fn check(name: SharedString, is_on: bool, focus: &FocusHandle, cx: &App) -> Checkbox {
    let theme = theme(cx);
    let square = div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(dip(18.))
        .rounded(px(3.))
        .border_1()
        .border_color(if is_on { theme.accent } else { theme.outline })
        .bg(if is_on {
            theme.accent
        } else {
            theme.card.blend(theme.well)
        })
        .when(is_on, |square| {
            square.child(icon(Icon::Check, theme.on_accent).size(dip(14.)))
        });
    Checkbox::new("check")
        .track_focus(focus)
        .checked(is_on)
        .accessibility_label(name.clone())
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(dip(CHECK))
        .rounded(px(4.))
        .focus_visible(move |style| style.shadow(vec![halo(theme.focus, 4.), halo(theme.card, 2.)]))
        .hover(move |style| marked(style, theme))
        .child(square)
        .child(div().flex_1().min_w_0().child(name))
}

/// The row of a setting that is on or off.
pub struct Toggle {
    row: Row,
    focus: FocusHandle,
}

impl Control for Toggle {
    fn make(row: Row, _: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            row,
            focus: cx.focus_handle(),
        }
    }
}

impl Render for Toggle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.row.shown(cx);
        let is_on = *shown.values()[0] == Value::Bool(true);
        let (name, card) = (t(self.row.name, cx), theme(cx).card);
        let is_locked = self.row.is_locked(cx);
        let (state, leaf) = (self.row.state.clone(), self.row.leaf);
        let switch = switch(name, is_on, shown.is_mixed(), card, &self.focus, window, cx)
            .debug_selector(move || format!("toggle {}", leaf.name()))
            .disabled(is_locked)
            .when(is_locked, |all| all.opacity(0.45))
            .on_change(move |on, _, _, cx| {
                state.update(cx, |state, cx| {
                    let _ = state.set(leaf, Value::Bool(on), Gesture::Once, cx);
                });
            });
        let parts = Parts {
            beside: Some(Side::Own(switch.into_any_element())),
            ..Default::default()
        };
        self.row.draw(parts, &self.focus, cx)
    }
}
