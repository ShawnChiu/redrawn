//! A number: a slider with a field beside it.
use super::field::{Entry, Field, Kind};
use super::row::{Parts, Row, Side};
use super::touch::{Touch, Touched};
use super::{Read, dot, has_ring, ringed, way};
use crate::model::{Gesture, Refused, Shown, Value};
use crate::names;
use crate::state::State;
use crate::theme::{TypeRamp as _, dip, halo, theme};
use crate::words::{W, or, say, t};
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, Hsla, InteractiveElement as _};
use gpui::{IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString, Styled};
use gpui::{RenderOnce, prelude::FluentBuilder as _, px, relative, rgb};
use gpui::{Subscription, Window, checkerboard, div, linear_color_stop, linear_gradient};
use gpui_base::input::InputMode;
use gpui_base::motion::transition;
use gpui_base::slider::{SliderEvent, SliderState};
use gpui_base::{Slider, SliderIndicator, SliderTrack, ValueMapping};
use std::rc::Rc;

type Write = dyn Fn(f64, Gesture, &mut App);
type Disabled = Rc<dyn Fn(&Entity<State>, &App) -> bool>;

#[derive(Clone, Copy, Debug)]
pub struct Range {
    /// What the file may say.
    pub min: f64,
    pub max: f64,
    /// Where the slider begins and ends.
    pub from: f64,
    pub to: f64,
    pub step: f64,
    /// Whether the slider moves along a logarithmic scale.
    pub log: bool,
}

impl Range {
    /// With a slider for all of it.
    pub const fn new(min: f64, max: f64, step: f64) -> Self {
        let (from, to) = (min, max);
        Self {
            min,
            max,
            from,
            to,
            step,
            log: false,
        }
    }

    /// With a slider that begins later.
    pub const fn slides_from(self, from: f64) -> Self {
        Self { from, ..self }
    }

    /// With a slider that ends earlier.
    pub const fn slides_to(self, to: f64) -> Self {
        Self { to, ..self }
    }

    /// With a slider whose halves multiply the value by the same factor.
    pub const fn logarithmic(self) -> Self {
        Self { log: true, ..self }
    }

    fn part(&self, value: f64) -> f32 {
        let part = match self.log {
            true => (value.clamp(self.from, self.to) / self.from).ln() / (self.to / self.from).ln(),
            false => (value - self.from) / (self.to - self.from),
        };
        part.clamp(0., 1.) as f32
    }

    /// So many steps from there.
    fn stepped(&self, value: f64, steps: f64) -> f64 {
        // What has no end goes on from that of the slider.
        let value = value.min(if value.is_finite() { self.max } else { self.to });
        let to = ((value + steps * self.step) / self.step).round() * self.step;
        to.clamp(self.min, self.max)
    }
}

/// What a slider and a field show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// More than one if the corners differ.
    pub values: Vec<f64>,
    pub disabled: bool,
}

/// One that can be read and changed, wherever it stands in the settings.
#[derive(Clone)]
pub struct Number {
    /// For screen readers.
    pub name: Read<SharedString>,
    pub range: Range,
    pub read: Read<Reading>,
    pub write: Rc<Write>,
}

/// The track with its dots.
pub struct Bar {
    state: Entity<State>,
    number: Number,
    slider: Entity<SliderState>,
    pub focus: FocusHandle,
    drag: Option<Gesture>,
    /// The colours along it, if it is for a part of a colour.
    way: Option<Read<Vec<Hsla>>>,
    _events: [Subscription; 2],
}

/// Half of a dot, which is how far the rail ends before the slider does.
const HALF: f32 = 9.;

impl Bar {
    pub fn new(
        state: &Entity<State>,
        number: Number,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Range {
            from,
            to,
            step,
            log,
            ..
        } = number.range;
        let slider = cx.new(|_| {
            let new = SliderState::new().min(from as f32).max(to as f32);
            let new = new.step(step as f32);
            if log {
                new.mapping(ValueMapping::Logarithmic)
            } else {
                new
            }
        });
        let events = cx.subscribe_in(&slider, window, |this, _, event, _, cx| match event {
            SliderEvent::Change(value) => {
                let new = |cx: &mut Context<Self>| this.state.update(cx, |s, _| s.new_drag());
                let drag = this.drag.unwrap_or_else(|| new(cx));
                this.drag = Some(drag);
                let value = Value::number(value.end());
                if let Value::Number(value) = value {
                    this.write(value, drag, cx);
                }
            }
            SliderEvent::Release(_) => {
                this.drag = None;
                this.state.update(cx, |state, cx| state.settle(cx));
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.drag.take().is_some() {
                this.state.update(cx, |state, cx| state.settle(cx));
            }
        });
        Self {
            state: state.clone(),
            number,
            slider,
            focus: cx.focus_handle().tab_stop(true),
            drag: None,
            way: None,
            _events: [events, activation],
        }
    }

    pub fn painted(self, way: impl Fn(&App) -> Vec<Hsla> + 'static) -> Self {
        Self {
            way: Some(Rc::new(way)),
            ..self
        }
    }

    fn write(&self, value: f64, gesture: Gesture, cx: &mut Context<Self>) {
        (self.number.write.clone())(value, gesture, cx);
        cx.notify();
    }

    /// Before the slider sees it, which would stop at its ends and save every time.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (key, range) = (&event.keystroke, self.number.range);
        let now = (self.number.read)(cx);
        let Some(&value) = now.values.first().filter(|_| !now.disabled) else {
            return;
        };
        let to = match key.key.as_str() {
            _ if key.modifiers.modified() => return,
            "right" | "up" => range.stepped(value, 1.),
            "left" | "down" => range.stepped(value, -1.),
            "pageup" => range.stepped(value, 10.),
            "pagedown" => range.stepped(value, -10.),
            "home" => range.from,
            "end" => range.to,
            _ => return,
        };
        cx.stop_propagation();
        let gesture = self.state.read(cx).key(cx);
        self.write(to, gesture, cx);
    }

    fn rail(&self, now: &Reading, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let painted = self.way.as_ref().map(|way| way(cx));
        let height = if painted.is_some() { 12. } else { 4. };
        let range = self.number.range;
        let mut parts: Vec<_> = now.values.iter().map(|v| range.part(*v)).collect();
        parts.dedup();
        let is_filled = painted.is_none() && parts.len() == 1;
        let filled = is_filled.then(|| relative(parts[0]));
        let is_painted = painted.is_some();
        let (is_held, is_off) = (self.drag.is_some(), now.disabled);
        SliderIndicator::new(&self.slider)
            .absolute()
            .left(dip(HALF))
            .right(dip(HALF))
            .top(relative(0.5))
            .h(px(height))
            .mt(px(-height / 2.))
            .rounded_full()
            .bg(theme.outline)
            .children(filled.map(|width| {
                let fill = div().h_full().w(width).rounded_full();
                fill.bg(theme.accent)
            }))
            .children(painted.map(|colors| colors_along(&colors, theme.outline)))
            .children(parts.into_iter().enumerate().map(move |(i, at)| {
                let fill = if is_painted { theme.text } else { theme.accent };
                let knob = Knob {
                    fill,
                    at,
                    is_held,
                    is_off,
                };
                div().id(("knob", i)).absolute().inset_0().child(knob)
            }))
    }
}

/// The knob of a slider, as SliderThumbStyle.
#[derive(IntoElement)]
struct Knob {
    fill: Hsla,
    at: f32,
    is_held: bool,
    is_off: bool,
}

impl RenderOnce for Knob {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let touched = Touched::new("knob", window, cx);
        // What SliderInnerThumb is scaled by, which is 12 wide, and in how many ms.
        let (by, ms) = match touched.now(cx) {
            _ if self.is_off => (1.167, 167),
            _ if self.is_held => (0.71, 250),
            Touch::None => (0.86, 167),
            Touch::Over => (1.167, 250),
            Touch::Down => (0.71, 250),
        };
        let dot = transition("dot", 12. * by, way(ms, [0., 0., 0., 1.]), window, cx);
        let knob = dot::Knob {
            fill: self.fill,
            knob: theme.knob,
            rim: theme.card.blend(theme.rim),
            large: 2. * HALF,
            dot,
            at: self.at,
        };
        let place = div()
            .absolute()
            .left(relative(self.at))
            .top(relative(0.5))
            .size(dip(2. * HALF))
            .ml(dip(-HALF))
            .mt(dip(-HALF));
        div()
            .size_full()
            .child(knob.draw())
            .child(place.child(touched.feel()))
    }
}

/// Colours beside each other that go over into the next one, on squares that show how much is seen through them.
fn colors_along(colors: &[Hsla], outline: Hsla) -> impl IntoElement + use<> {
    let count = colors.len() - 1;
    let pairs: Vec<_> = colors.windows(2).map(|pair| [pair[0], pair[1]]).collect();
    let round = px(6.);
    div()
        .absolute()
        .inset_0()
        .flex()
        .rounded(round)
        .bg(rgb(0xffffff))
        .shadow(vec![halo(outline, 1.)])
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(round)
                .bg(checkerboard(rgb(0x999999), 4.)),
        )
        .children(pairs.into_iter().enumerate().map(move |(i, [a, b])| {
            let (a, b) = (linear_color_stop(a, 0.), linear_color_stop(b, 1.));
            div()
                .h_full()
                .flex_1()
                .bg(linear_gradient(90., a, b))
                .when(i == 0, |part| part.rounded_l(round))
                .when(i + 1 == count, |part| part.rounded_r(round))
        }))
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, now) = (theme(cx), (self.number.read)(cx));
        let value = now
            .values
            .first()
            .copied()
            .unwrap_or(self.number.range.from);
        // Without an end, it is at that of the slider.
        let value = value.min(self.number.range.max) as f32;
        self.slider.update(cx, |slider, cx| {
            if slider.value().end() != value {
                slider.set_value(value, window, cx);
            }
        });
        self.focus = self.focus.clone().tab_stop(!now.disabled);
        let track = SliderTrack::new(&self.slider)
            .disabled(now.disabled)
            .relative()
            .h(dip(super::HEIGHT))
            .child(self.rail(&now, cx));
        let slider = Slider::new(&self.slider)
            .track_focus(&self.focus)
            .disabled(now.disabled)
            .accessibility_label((self.number.name)(cx))
            .w_full()
            .rounded(px(4.))
            .child(track);
        div()
            .w_full()
            .rounded(px(4.))
            .when(now.disabled, |all| all.opacity(0.45))
            .capture_key_down(cx.listener(Self::key))
            .child(match has_ring(&self.focus, window) {
                true => ringed(slider.bg(theme.card), true, theme.card, theme),
                false => slider,
            })
    }
}

/// What a field for a number shows and takes.
pub fn entry(number: &Number) -> Entry {
    let Number { range, .. } = *number;
    let (read, write) = (number.read.clone(), number.write.clone());
    let shown = number.read.clone();
    Entry {
        name: number.name.clone(),
        kind: Kind::Number,
        read: Rc::new(move |cx| {
            let now = shown(cx);
            let (text, hint) = match now.values[..] {
                [one] => (names::number(one), "".into()),
                [] => (String::new(), "".into()),
                _ => (String::new(), t(W::Several, cx)),
            };
            super::field::Reading {
                text,
                hint,
                disabled: now.disabled,
            }
        }),
        write: Rc::new(move |text, gesture, cx| {
            let number = parse(text).filter(|n| (range.min..=range.max).contains(n));
            let Some(number) = number else {
                let all = read(cx).values.into_iter().map(names::number);
                let now = or(&all.collect::<Vec<_>>(), cx);
                let ends = [range.min, range.max].map(names::number);
                return Err(say(
                    W::NotInRange,
                    &[("min", &ends[0]), ("max", &ends[1]), ("current", &now)],
                    cx,
                ));
            };
            write(number, gesture, cx);
            Ok(())
        }),
        step: Some(Rc::new(move |text, steps| {
            Some(names::number(range.stepped(parse(text)?, steps)))
        })),
    }
}

fn parse(text: &str) -> Option<f64> {
    let number = text.trim().replace(',', ".").parse::<f64>().ok();
    number.filter(|n| n.is_finite())
}

/// How a setting is read as a number, and what is written for one.
#[derive(Clone, Copy)]
pub struct How {
    pub read: fn(&Value) -> Option<f64>,
    pub write: fn(f64) -> Value,
}

/// The row of a setting that is a number.
pub struct Slide {
    row: Row,
    number: Number,
    bar: Entity<Bar>,
    field: Entity<Field<InputMode>>,
    ends: Option<[W; 2]>,
}

const NUMBER_HOW: How = How {
    read: |value| match value {
        Value::Number(n) => Some(*n),
        _ => None,
    },
    write: Value::Number,
};

impl Slide {
    pub fn new(row: Row, range: Range, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with(row, range, NUMBER_HOW, window, cx)
    }

    /// A number row that is disabled while `when` holds (for example, a time beside a spring table).
    pub fn disabled_when(
        row: Row,
        range: Range,
        when: impl Fn(&Entity<State>, &App) -> bool + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(row, range, NUMBER_HOW, Some(Rc::new(when)), window, cx)
    }

    pub fn with(
        row: Row,
        range: Range,
        how: How,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(row, range, how, None, window, cx)
    }

    fn build(
        row: Row,
        range: Range,
        how: How,
        disabled: Option<Disabled>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (its, state, leaf, name) = (row.clone(), row.state.clone(), row.leaf, row.name);
        let number = Number {
            name: Rc::new(move |cx| t(name, cx)),
            range,
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                if disabled.as_ref().is_some_and(|when| when(&its.state, cx)) {
                    return Reading {
                        values: vec![],
                        disabled: true,
                    };
                }
                reading(&shown, how, its.is_locked(cx))
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let done = state.set(leaf, (how.write)(value), gesture, cx);
                    debug_assert!(
                        matches!(done, Ok(()) | Err(Refused::Broken)),
                        "a number in its range is refused: {done:?}"
                    );
                });
            }),
        };
        Self::of(row, number, window, cx)
    }

    /// Of a number that is not all there is to its setting.
    pub fn of(row: Row, number: Number, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let bar = cx.new(|cx| Bar::new(&row.state, number.clone(), window, cx));
        let field = cx.new(|cx| Field::new(&row.state, entry(&number), window, cx));
        Self {
            row,
            number,
            bar,
            field,
            ends: None,
        }
    }

    /// With words below both ends of the slider.
    pub fn between(self, from: W, to: W) -> Self {
        Self {
            ends: Some([from, to]),
            ..self
        }
    }
}

fn reading(shown: &Shown, how: How, is_locked: bool) -> Reading {
    // One for each corner.
    let all = match shown.value() {
        Value::List(all) => &all[..],
        one => std::slice::from_ref(one),
    };
    let mut values: Vec<_> = all.iter().filter_map(how.read).collect();
    values.sort_by(f64::total_cmp);
    values.dedup();
    Reading {
        disabled: is_locked || values.is_empty(),
        values,
    }
}

impl Render for Slide {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let is_gone = (self.number.read)(cx).values.is_empty();
        let ends = self.ends.map(|[from, to]| {
            div()
                .flex()
                .justify_between()
                .px(px(2.))
                .caption()
                .text_color(theme.dim)
                .when(is_gone, |ends| ends.opacity(0.45))
                .child(t(from, cx))
                .child(t(to, cx))
        });
        let slider = div()
            .flex_1()
            .min_w_0()
            .child(self.bar.clone())
            .children(ends);
        let control = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(slider)
            .child(div().w(dip(64.)).flex_none().child(self.field.clone()));
        let parts = Parts {
            beside: Some(Side::Wide(control.into_any_element())),
            wrong: self.field.read(cx).wrong(),
            ..Default::default()
        };
        self.row.draw(parts, &self.bar.read(cx).focus, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logarithmic_range_places_values_along_a_log_scale() {
        let range = Range::new(1., 100_000., 10.)
            .slides_from(50.)
            .slides_to(3000.)
            .logarithmic();
        assert_eq!(range.part(50.), 0.);
        assert_eq!(range.part(10.), 0.);
        assert_eq!(range.part(3000.), 1.);
        assert_eq!(range.part(50_000.), 1.);
        // The geometric middle lies halfway along the slider.
        let middle = (50.0_f64 * 3000.).sqrt();
        assert!((range.part(middle) - 0.5).abs() < 1e-5);
        assert!(range.part(800.) > 0.65 && range.part(800.) < 0.70);
        // Keys still step beyond the slider up to the limits of the file.
        assert_eq!(range.stepped(50., -1.), 40.);
        assert_eq!(range.stepped(3000., 1.), 3010.);
        assert_eq!(range.stepped(1., -1.), 1.);
        assert_eq!(range.stepped(100_000., 1.), 100_000.);
    }
}
