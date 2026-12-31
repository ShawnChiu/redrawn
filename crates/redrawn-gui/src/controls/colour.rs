//! Colours: two wells, one for the top and one for the bottom, that open to pick one.
use super::field::{self, Entry, Field, Kind};
use super::number::{Bar, Number, Range, Reading};
use super::row::{Control, Parts, Row, Side};
use super::switch::{CHECK, check};
use super::{HEIGHT, beside, has_ring, raised, ringed, sheet, wrong};
use crate::model::{Gesture, Value};
use crate::state::State;
use crate::theme::{TypeRamp as _, dip, halo, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Hsla, IntoElement};
use gpui::{Bounds, Pixels, StatefulInteractiveElement as _, canvas, rgb};
use gpui::{InteractiveElement as _, ParentElement as _, Render, Rgba, SharedString, Styled as _};
use gpui::{Subscription, WeakEntity, Window, checkerboard, div, prelude::FluentBuilder as _, px};
use gpui_base::Popover;
use gpui_base::input::InputMode;
use std::cell::Cell;
use std::rc::Rc;

/// Red, green, blue and how much of it is seen, each from 0 to 1.
type Color = [f32; 4];

/// As the file has it, with or without the last part. The sign may be missing.
fn parse(text: &str) -> Option<Color> {
    let text = text.strip_prefix('#').unwrap_or(text);
    let is_hex = text.bytes().all(|c| c.is_ascii_hexdigit());
    if !is_hex || !matches!(text.len(), 6 | 8) {
        return None;
    }
    let part = |i: usize| match text.get(i * 2..i * 2 + 2) {
        Some(two) => u8::from_str_radix(two, 16).unwrap_or(0) as f32 / 255.,
        None => 1.,
    };
    Some([0, 1, 2, 3].map(part))
}

fn written(color: Color) -> String {
    let [r, g, b, a] = color.map(|part| (part * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn seen([r, g, b, a]: Color) -> Hsla {
    Rgba { r, g, b, a }.into()
}

/// Hue, strength, brightness and opacity, each from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mixed([f32; 4]);

impl Mixed {
    fn of([r, g, b, a]: Color) -> Self {
        let most = r.max(g).max(b);
        let range = most - r.min(g).min(b);
        let hue = match () {
            _ if range == 0. => 0.,
            _ if most == r => ((g - b) / range).rem_euclid(6.),
            _ if most == g => (b - r) / range + 2.,
            _ => (r - g) / range + 4.,
        };
        let strength = if most == 0. { 0. } else { range / most };
        Self([hue / 6., strength, most, a])
    }

    fn color(self) -> Color {
        let Self([hue, strength, most, a]) = self;
        let part = |n: f32| {
            let k = (n + hue * 6.) % 6.;
            most - most * strength * k.min(4. - k).clamp(0., 1.)
        };
        [part(5.), part(3.), part(1.), a]
    }

    fn with(mut self, i: usize, part: f32) -> Self {
        self.0[i] = part;
        self
    }

    /// The colours that this one goes through along one of its parts.
    fn way(self, i: usize) -> Vec<Hsla> {
        let clear = self.with(3, 1.);
        match i {
            0 => (0..=6)
                .map(|n| seen(Self([n as f32 / 6., 1., 1., 1.]).color()))
                .collect(),
            3 => vec![seen(self.with(3, 0.).color()), seen(clear.color())],
            _ => [0., 1.].map(|end| seen(clear.with(i, end).color())).into(),
        }
    }
}

/// The two colours of a value.
fn both(value: &Value) -> [String; 2] {
    let text = |value: &Value| match value {
        Value::Text(text) => text.clone(),
        _ => String::new(),
    };
    match value {
        Value::List(all) if all.len() == 2 => [text(&all[0]), text(&all[1])],
        Value::List(_) => Default::default(),
        one => [text(one), text(one)],
    }
}

/// The row of a setting that is one colour or two.
pub struct Colours {
    row: Row,
    wells: [Entity<Well>; 2],
}

impl Control for Colours {
    fn make(row: Row, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let wells = [0, 1].map(|side| {
            cx.new(|cx| Well {
                row: row.clone(),
                side,
                focus: cx.focus_handle(),
                place: Rc::default(),
                picker: None,
            })
        });
        Self { row, wells }
    }
}

impl Render for Colours {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let well = |well: &Entity<Well>| {
            // Two beside each other as long as the code of each has room, whatever they are called.
            div().flex_auto().max_w_full().child(well.clone())
        };
        let wells = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(self.wells.iter().map(well));
        let parts = Parts {
            beside: Some(Side::Wide(wells.into_any_element())),
            ..Default::default()
        };
        self.row.draw(parts, &self.wells[0].read(cx).focus, cx)
    }
}

/// One of the two colours.
struct Well {
    row: Row,
    side: usize,
    focus: FocusHandle,
    place: Rc<Cell<Bounds<Pixels>>>,
    /// As long as it is open.
    picker: Option<Entity<Picker>>,
}

impl Well {
    fn name(&self, cx: &App) -> SharedString {
        let side = t([W::Top, W::Bottom][self.side], cx);
        say(
            W::Part,
            &[("first", &t(self.row.name, cx)), ("second", &side)],
            cx,
        )
    }

    fn open(&mut self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !is_open && self.picker.is_some() {
            field::finish_typing(cx);
            self.row.state.update(cx, |state, cx| state.settle(cx));
        }
        self.picker = is_open.then(|| {
            let (row, side) = (self.row.clone(), self.side);
            cx.new(|cx| Picker::new(row, side, window, cx))
        });
        match &self.picker {
            Some(picker) => {
                let focus = picker.read(cx).bars[0].read(cx).focus.clone();
                window.defer(cx, move |window, cx| focus.focus(window, cx));
            }
            None => self.focus.focus(window, cx),
        }
        cx.notify();
    }

    fn button(&self, cx: &Context<Self>) -> impl FnOnce(bool, &Window, &App) -> AnyElement + use<> {
        let (theme, shown) = (theme(cx), self.row.shown(cx));
        let mut all: Vec<String> = vec![];
        for value in shown.values() {
            let [top, bottom] = both(value);
            let one = if self.side == 0 { top } else { bottom };
            if !all.contains(&one) {
                all.push(one);
            }
        }
        let text = match &all[..] {
            [one] => one.clone().into(),
            _ => t(W::Several, cx),
        };
        let parts = all.iter().map(|one| {
            let color = parse(one).map_or(gpui::transparent_black(), seen);
            div().h_full().flex_1().bg(color)
        });
        let chip = div()
            .relative()
            .flex()
            .flex_none()
            .w(dip(21.))
            .h(dip(18.))
            .rounded(px(3.))
            .overflow_hidden()
            .bg(rgb(0xd8d8d8))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(checkerboard(rgb(0x8a8a8a), 4.)),
            )
            .children(parts);
        let framed = div()
            .flex_none()
            .rounded(px(3.))
            .shadow(vec![halo(theme.outline, 1.)])
            .child(chip);
        let (is_mixed, is_locked) = (shown.is_mixed(), self.row.is_locked(cx));
        let label = say(W::Says, &[("label", &self.name(cx)), ("value", &text)], cx);
        let side = t([W::Top, W::Bottom][self.side], cx);
        let (focus, place, this) = (self.focus.clone(), self.place.clone(), cx.weak_entity());
        let measure = canvas(move |it, _, _| place.set(it), |_, _, _, _| {});
        move |is_open, window, _| {
            let is_seen = has_ring(&focus, window);
            let button = raised(div().id("well"), theme.card, theme)
                .child(measure.absolute().inset_0())
                .role(gpui::Role::Button)
                .aria_label(label)
                .aria_expanded(is_open)
                .when(!is_locked, |well| {
                    well.track_focus(&focus.tab_stop(true)).on_a11y_action(
                        gpui::AccessibleAction::Click,
                        move |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                let open = this.picker.is_none();
                                this.open(open, window, cx);
                            });
                        },
                    )
                })
                .when(is_locked, |well| {
                    well.opacity(0.45)
                        .a11y_synthetic_children(|builder| builder.parent_node().set_disabled())
                })
                .flex()
                .items_center()
                .gap(px(6.))
                .min_h(dip(HEIGHT))
                .px(px(7.))
                .py(px(4.))
                .when(is_mixed, |well| well.text_color(theme.dim))
                .child(
                    div()
                        .flex_none()
                        .caption()
                        .text_color(theme.dim)
                        .child(side),
                )
                .child(framed)
                .child(
                    super::code(div().caption())
                        .flex_auto()
                        .min_w_0()
                        .truncate()
                        .child(text),
                );
            ringed(button, is_seen, theme.card, theme).into_any_element()
        }
    }
}

impl Render for Well {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let (anchor, height) = beside(self.place.get(), Picker::HIGH, window);
        let picker = self.picker.clone();
        let is_locked = self.row.is_locked(cx);
        let popover = Popover::new(("colour", self.side))
            .offset(px(4.))
            .anchor(anchor)
            .open(picker.is_some())
            .trigger_with(self.button(cx))
            .on_open_change(move |is_open, window, cx| {
                let is_open = *is_open && !is_locked;
                let _ = this.update(cx, |this, cx| this.open(is_open, window, cx));
            });
        match picker {
            Some(picker) => {
                picker.update(cx, |picker, _| picker.height = height);
                popover.content(move |_, _, _| picker)
            }
            None => popover,
        }
    }
}

/// What pops up to pick a colour.
struct Picker {
    row: Row,
    side: usize,
    /// Grey has no hue and black no strength, but the sliders stay where they are.
    mixed: Mixed,
    bars: [Entity<Bar>; 4],
    field: Entity<Field<InputMode>>,
    /// Whether both sides change together.
    is_one: bool,
    one: FocusHandle,
    /// It may not be higher.
    height: Pixels,
    _changes: Subscription,
}

const NAMES: [W; 4] = [W::Hue, W::Strength, W::Brightness, W::Opaque];

impl Picker {
    /// Between two lines, and around all of them.
    const GAP: f32 = 4.;
    const AROUND: f32 = 12.;
    /// In DIP, with the edge: the sliders and the code, then the box to tick, if the words of each fit on a line.
    const HIGH: f32 = {
        let lines = NAMES.len() as f32 + 1.;
        lines * (HEIGHT + Self::GAP) + CHECK + 2. * (Self::AROUND + 1.)
    };

    fn new(row: Row, side: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let bars = [0, 1, 2, 3].map(|i| {
            let number = Self::part(this.clone(), i);
            let state = row.state.clone();
            let its = this.clone();
            cx.new(|cx| {
                Bar::new(&state, number, window, cx).painted(move |cx| {
                    let mixed = its.read_with(cx, |this, _| this.mixed);
                    mixed.unwrap_or_default().way(i)
                })
            })
        });
        let entry = Self::code(this);
        let state = row.state.clone();
        let field = cx.new(|cx| Field::new(&state, entry, window, cx));
        let changes = cx.observe(&state, |this, _, cx| this.follow(cx));
        let mut new = Self {
            row,
            side,
            mixed: Mixed::default(),
            bars,
            field,
            is_one: false,
            one: cx.focus_handle(),
            height: Pixels::MAX,
            _changes: changes,
        };
        new.mixed = new.now(cx).map_or(Mixed::default(), Mixed::of);
        new.is_one = new.is_same(cx);
        new
    }

    /// One of the four parts of the colour.
    fn part(this: WeakEntity<Self>, i: usize) -> Number {
        let its = this.clone();
        let range = match i {
            0 => Range::new(0., 360., 1.),
            _ => Range::new(0., 1., 0.01),
        };
        let whole = range.to;
        Number {
            name: Rc::new(move |cx| t(NAMES[i], cx)),
            range,
            read: Rc::new(move |cx| {
                let part = its.read_with(cx, |this, cx| {
                    (this.mixed.0[i] as f64 * whole, this.row.is_locked(cx))
                });
                let (value, disabled) = part.unwrap_or_default();
                Reading {
                    values: vec![(value / range.step).round() * range.step],
                    is_mixed: false,
                    disabled,
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.mixed.0[i] = (value / whole) as f32;
                    this.put(written(this.mixed.color()), gesture, cx);
                });
            }),
        }
    }

    fn code(this: WeakEntity<Self>) -> Entry {
        let its = this.clone();
        Entry {
            name: Rc::new(|cx| t(W::Code, cx)),
            kind: Kind::Code,
            read: Rc::new(move |cx| {
                let now = its.read_with(cx, |this, cx| {
                    let text = this.values(cx).map(|all| all[this.side].clone());
                    field::Reading {
                        text: text.unwrap_or_default(),
                        disabled: this.row.is_locked(cx),
                        ..Default::default()
                    }
                });
                now.unwrap_or_default()
            }),
            write: Rc::new(move |text, gesture, cx| {
                let Some(color) = parse(text) else {
                    return Err(t(W::NoColour, cx));
                };
                let text = format!("#{}", text.trim_start_matches('#'));
                let _ = this.update(cx, |this, cx| {
                    this.mixed = Mixed::of(color);
                    this.put(text, gesture, cx);
                });
                Ok(())
            }),
            step: None,
        }
    }

    fn state(&self) -> &Entity<State> {
        &self.row.state
    }

    /// Both colours, those of the first window if it depends on that.
    fn values(&self, cx: &App) -> Option<[String; 2]> {
        let shown = self.row.shown(cx);
        shown.values().first().map(|value| both(value))
    }

    fn now(&self, cx: &App) -> Option<Color> {
        parse(&self.values(cx)?[self.side])
    }

    fn is_same(&self, cx: &App) -> bool {
        self.values(cx).is_none_or(|[top, bottom]| top == bottom)
    }

    fn put(&mut self, new: String, gesture: Gesture, cx: &mut Context<Self>) {
        let mut all = self.values(cx).unwrap_or_default();
        if self.is_one {
            all[1 - self.side] = new.clone();
        }
        all[self.side] = new;
        self.write(all, gesture, cx);
        cx.notify();
    }

    fn write(&self, all: [String; 2], gesture: Gesture, cx: &mut Context<Self>) {
        let value = Value::List(all.map(Value::Text).into());
        let leaf = self.row.leaf;
        self.state().clone().update(cx, |state, cx| {
            let _ = state.set(leaf, value, gesture, cx);
        });
    }

    /// Both sides are one from now on, or two.
    fn join(&mut self, cx: &mut Context<Self>) {
        self.is_one = !self.is_one;
        if self.is_one {
            let mut all = self.values(cx).unwrap_or_default();
            all[1 - self.side] = all[self.side].clone();
            self.write(all, Gesture::Once, cx);
        }
        cx.notify();
    }

    /// Something else may have changed the colour, such as an undo.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if let Some(now) = self.now(cx)
            && written(now) != written(self.mixed.color())
        {
            self.mixed = Mixed::of(now);
        }
        self.is_one &= self.is_same(cx);
        cx.notify();
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |name: W, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().w(dip(70.)).flex_none().child(t(name, cx)))
                .child(div().flex_1().min_w_0().child(control))
        };
        let bars = NAMES.into_iter().zip(&self.bars);
        let bars: Vec<_> = bars
            .enumerate()
            .map(|(i, (name, bar))| {
                let control = div()
                    .debug_selector(move || format!("colour bar {i}"))
                    .child(bar.clone())
                    .into_any_element();
                line(name, control)
            })
            .collect();
        let code = line(W::Code, self.field.clone().into_any_element());
        let wrong = self.field.read(cx).wrong().map(|text| wrong(text, cx));
        let locked = self.row.is_locked(cx);
        let this = cx.entity();
        let one = check(t(W::OneColour, cx), self.is_one, &self.one, cx)
            .disabled(locked)
            .on_change(move |_, _, _, cx| this.update(cx, Self::join));
        let width = window.viewport_size().width - px(16.);
        sheet("picker", cx)
            .debug_selector(|| "picker".into())
            .flex()
            .flex_col()
            .gap(px(Self::GAP))
            .p(px(Self::AROUND))
            .w(dip(308.))
            .max_w(width)
            .max_h(self.height)
            .overflow_y_scroll()
            .children(bars)
            .child(code)
            .children(wrong)
            .child(one)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_as_the_file_has_them() {
        assert_eq!(parse("#ff000080").map(written), Some("#ff000080".into()));
        assert_eq!(parse("00ff00").map(written), Some("#00ff00ff".into()));
        for wrong in ["", "#", "#fff", "#12345", "#gg0000", "#ff00000", "red"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn parts_make_the_colour_that_they_are_from() {
        for color in [
            "#ff8000ff",
            "#0080ff40",
            "#7f7f7f80",
            "#000000ff",
            "#ffffff00",
            "#8a2be2ff",
        ] {
            let mixed = Mixed::of(parse(color).unwrap());
            assert_eq!(written(mixed.color()), color);
        }
    }
}
