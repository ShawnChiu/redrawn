//! On or off.
use super::row::{Control, Parts, Row, Side};
use super::touch::{Touch, Touched};
use super::{dot, has_ring, marked, ringed, way};
use crate::model::{Gesture, Value};
use crate::picture::{Icon, icon};
use crate::theme::{dip, halo, theme};
use crate::words::{W, t};
use gpui::{App, Context, FocusHandle, Hsla, InteractiveElement as _, IntoElement, Render};
use gpui::{ParentElement as _, SharedString, Styled as _, Window, div};
use gpui::{RenderOnce, prelude::FluentBuilder as _, px};
use gpui_base::motion::transition;
use gpui_base::{Checkbox, Switch};

/// Whether it is on, and whether it can be used at all. `on` is what lies around it.
pub fn switch(
    name: SharedString,
    (is_on, is_off): (bool, bool),
    on: Hsla,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Switch {
    let touched = Touched::new(focus, window, cx);
    let touch = match is_off {
        true => Touch::None,
        false => touched.now(cx),
    };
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
        .relative()
        .disabled(is_off)
        .when(is_off, |all| all.opacity(0.45))
        .child(word)
        .child(Track { is_on, on, touch })
        .child(touched.feel())
}

/// The part that moves. Its dot goes as Windows moves things, and its colours change as in ToggleSwitch.
#[derive(IntoElement)]
struct Track {
    is_on: bool,
    /// What lies around it.
    on: Hsla,
    touch: Touch,
}

impl RenderOnce for Track {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (theme, is_on) = (theme(cx), self.is_on);
        let to = if is_on { 1. } else { 0. };
        // TAS_REPOSITION of Windows 11, which RepositionThemeAnimation goes by, and ControlFasterAnimationDuration.
        let (move_it, fade) = (way(367, [0.1, 0.9, 0.2, 1.]), way(83, [0., 0., 1., 1.]));
        let at = transition("moved", to, move_it, window, cx);
        let lit = transition("lit", to, fade, window, cx);
        // SwitchKnobOn and SwitchKnobOff.
        let (wide, high) = match self.touch {
            Touch::None => (12., 12.),
            Touch::Over => (14., 14.),
            Touch::Down => (17., 14.),
        };
        let grow = way(83, [0., 0., 0., 1.]);
        let wide = transition("wide", wide, grow.clone(), window, cx);
        let high = transition("high", high, grow, window, cx);
        let mixed = |off: Hsla, on: Hsla| off.blend(on.opacity(lit));
        let track = dot::Track {
            fill: mixed(self.on.blend(theme.well), theme.accent),
            line: mixed(theme.outline, theme.accent),
            dot: mixed(theme.dim, theme.on_accent),
            large: [wide, high],
            at,
        };
        div()
            .relative()
            .flex_none()
            .w(dip(40.))
            .h(dip(20.))
            .child(track.draw())
    }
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
        let is_on = *shown.value() == Value::Bool(true);
        let (name, card) = (t(self.row.name, cx), theme(cx).card);
        let is_locked = self.row.is_locked(cx);
        let (state, leaf) = (self.row.state.clone(), self.row.leaf);
        let switch = switch(name, (is_on, is_locked), card, &self.focus, window, cx)
            .debug_selector(move || format!("toggle {}", leaf.name()))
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
