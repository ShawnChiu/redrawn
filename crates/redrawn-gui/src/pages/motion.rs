//! How windows open, close, move and change their size, and how they go from one look to another.
use super::{Card, Maker};
use crate::controls::choice::{Menu, Named, Picture};
use crate::controls::drawing::{self, Drawing, Subject};
use crate::controls::field::{Field, finish_typing};
use crate::controls::number::{Bar, Number, Range, Reading, entry};
use crate::controls::row::{Control, Note, Parts, Row};
use crate::controls::segments::{segment, track};
use crate::controls::{icon_button, wrong};
use crate::line::{Kind, Line};
use crate::model::{Gesture, Leaf, Op, Scope, Shown, Value, look_of};
use crate::picture::{self, Icon};
use crate::state::State;
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, say, t};
use gpui::{
    App, AppContext as _, Axis, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
};
use gpui::{
    ParentElement as _, PathBuilder, Render, Role, StatefulInteractiveElement as _, Styled as _,
    Window, canvas, div,
};
use gpui::{point, prelude::FluentBuilder as _, px, relative};
use gpui_base::input::InputMode;
use redrawn_config::curve::Curve;
use redrawn_config::look::Act;
use std::rc::Rc;

const CURVES: [&str; 9] = [
    "smooth",
    "linear",
    "ease",
    "ease-in",
    "ease-out",
    "ease-in-out",
    "overshoot",
    "bounce",
    "spring",
];

const PLAYABLE: [Act; 4] = [Act::Open, Act::Move, Act::Resize, Act::Close];

const STIFFNESS: Range = Range::new(1., 100_000., 10.)
    .slides_from(50.)
    .slides_to(3000.)
    .logarithmic();
const DAMPING: Range = Range::new(0.1, 10., 0.05).slides_to(2.);

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let time = make.row("animation", W::Time).note(spring);
    let curve = make.row("curve", W::Pace);
    let curves = Named::new(CURVES.into()).pictured(picture_of).custom();
    let acts = [
        ("open.style", W::Open),
        ("close.style", W::CloseIt),
        ("move.style", W::Move),
        ("resize.style", W::Resize),
    ];
    let acts = acts.map(|(leaf, name)| {
        let row = make.row(leaf, name).note(unplayed(act_of(leaf)));
        make.make::<Player>(row)
    });
    let transition = make.row("transition.style", W::Transition).note(|_, _| {
        Some(Note {
            text: W::TransitionMore,
            act: None,
        })
    });
    let ways = Named::new(vec!["fade", "none"]);
    vec![
        vec![
            make.slide(time, Range::new(0., 10., 0.01).slides_to(1.)),
            make.choice(curve, |row| curves.of(row)),
        ],
        acts.into(),
        vec![make.choice(transition, |row| ways.of(row))],
    ]
}

pub fn advanced(make: &mut Maker) -> Vec<Card> {
    let own = make.row("curve", W::OwnCurve).second().note(unplayed_curve);
    vec![vec![make.make::<CurveEditor>(own)]]
}

fn picture_of(value: &Value, _: &State) -> Option<Picture> {
    let curve = look_of(Leaf::of("curve"), value)?.open.curve;
    Some(Rc::new(move |color| {
        picture::curve(curve.clone(), color, 20.).into_any_element()
    }))
}

/// The time does nothing then.
fn spring(state: &Entity<State>, cx: &App) -> Option<Note> {
    let shown = state.read(cx).shown(Leaf::of("curve"));
    let is_spring = matches!(shown.values()[..], [Value::Table(_)]);
    is_spring.then_some(Note {
        text: W::SpringTime,
        act: None,
    })
}

fn act_of(leaf: &str) -> Act {
    match leaf {
        "open.style" => Act::Open,
        "close.style" => Act::Close,
        "move.style" => Act::Move,
        _ => Act::Resize,
    }
}

fn act_word(act: Act) -> W {
    match act {
        Act::Open => W::Open,
        Act::Close => W::CloseIt,
        Act::Move => W::Move,
        Act::Resize => W::Resize,
    }
}

fn act_curve_leaf(act: Act) -> Leaf {
    Leaf::of(match act {
        Act::Open => "open.curve",
        Act::Close => "close.curve",
        Act::Move => "move.curve",
        Act::Resize => "resize.curve",
    })
}

fn styles(act: Act) -> Vec<&'static str> {
    match act {
        Act::Open | Act::Close => vec!["zoom", "fade", "slide", "none"],
        Act::Move => vec!["glide", "none"],
        Act::Resize => vec!["crop", "stretch", "none"],
    }
}

fn unplayed(act: Act) -> impl Fn(&Entity<State>, &App) -> Option<Note> {
    move |state, cx| {
        let is_so = state.read(cx).unplayed() == Some(act);
        is_so.then_some(Note {
            text: W::NotPlayed,
            act: None,
        })
    }
}

/// The animation to play from the curve editor: prefers one that uses `curve` itself, then any playable one.
fn play_act(state: &State) -> Act {
    let uses_curve =
        |act: &Act| state.to_play(*act).is_ok() && state.shown(act_curve_leaf(*act)).own.is_none();
    PLAYABLE
        .into_iter()
        .find(uses_curve)
        .or_else(|| PLAYABLE.into_iter().find(|act| state.to_play(*act).is_ok()))
        .unwrap_or(Act::Open)
}

fn unplayed_curve(state: &Entity<State>, cx: &App) -> Option<Note> {
    let state = state.read(cx);
    let is_so = state.unplayed() == Some(play_act(state));
    is_so.then_some(Note {
        text: W::NotPlayed,
        act: None,
    })
}

/// How a window does something, with a button that shows it on one.
struct Player {
    row: Row,
    act: Act,
    menu: Entity<Menu>,
}

impl Control for Player {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let act = act_of(row.leaf.name());
        let choices = Named::new(styles(act)).of(&row);
        let menu = cx.new(|cx| Menu::new(choices, window, cx));
        Self { row, act, menu }
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, act, theme) = (self.row.state.clone(), self.act, theme(cx));
        let why = state.read(cx).to_play(act).err();
        let label = match why {
            Some(why) => t(why, cx),
            None => say(W::Play, &[&t(self.row.name, cx)], cx),
        };
        let play = icon_button("play", Icon::Play, label, theme.card, cx)
            .debug_selector(move || format!("play {act:?}"))
            .border_1()
            .border_color(theme.outline)
            .disabled(why.is_some())
            .when(why.is_some(), |button| button.opacity(0.45))
            .on_click(move |_, _, cx| {
                // What is still being typed counts as well.
                finish_typing(cx);
                state.update(cx, |state, cx| state.play(act, cx));
            });
        let below = div()
            .flex()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().child(self.menu.clone()))
            .child(play);
        let parts = Parts {
            below: Some(below.into_any_element()),
            ..Default::default()
        };
        self.row.draw(parts, &self.menu.read(cx).focus, cx)
    }
}

/// What the current value of `curve` is for the editor.
enum Current {
    /// Can be drawn and dragged as points.
    Line(Value),
    /// A spring table with stiffness and optional damping.
    Spring(Value),
    /// A valid curve that cannot be dragged as points (e.g. `"spring"` or a path with too many curves).
    Undrawable(Value),
    /// Different windows have different curves.
    Mixed,
}

/// Remembered when switching between own curve and spring within one visit.
#[derive(Clone)]
enum Saved {
    Own(Value),
    Inherited,
}

fn default_spring() -> Value {
    Value::table([
        ("stiffness", Value::Number(800.)),
        ("damping", Value::Number(0.7)),
    ])
}

fn default_curve() -> Value {
    Line::read(Kind::Motion, &Value::text("smooth"))
        .expect("smooth is a curve of redrawn")
        .value()
}

fn spring_numbers(value: &Value) -> Option<(f64, f64)> {
    let Value::Table(_) = value else {
        return None;
    };
    let number = |key: &str| match value.get(key) {
        Some(Value::Number(n)) => Some(*n),
        _ => None,
    };
    let stiffness = number("stiffness")?;
    // redrawn defaults damping to 1 when left out.
    let damping = number("damping").unwrap_or(1.);
    Some((stiffness, damping))
}

fn with_spring_part(now: &Value, key: &str, value: f64) -> Value {
    let (stiffness, damping) = spring_numbers(now).unwrap_or((800., 0.7));
    let has_damping = now.get("damping").is_some();
    match key {
        "stiffness" if !has_damping => Value::table([("stiffness", Value::Number(value))]),
        "stiffness" => Value::table([
            ("stiffness", Value::Number(value)),
            ("damping", Value::Number(damping)),
        ]),
        _ => Value::table([
            ("stiffness", Value::Number(stiffness)),
            ("damping", Value::Number(value)),
        ]),
    }
}

fn classify(shown: &Shown) -> Current {
    let values = shown.values();
    let [one] = values[..] else {
        return Current::Mixed;
    };
    if spring_numbers(one).is_some() {
        Current::Spring(one.clone())
    } else if Line::read(Kind::Motion, one).is_some() {
        Current::Line(one.clone())
    } else {
        Current::Undrawable(one.clone())
    }
}

struct SpringSpec {
    key: &'static str,
    name: W,
    range: Range,
    hint: Option<W>,
    selectors: [&'static str; 3],
}

const STIFFNESS_SPEC: SpringSpec = SpringSpec {
    key: "stiffness",
    name: W::Stiffness,
    range: STIFFNESS,
    hint: None,
    selectors: ["Stiffness", "stiffness bar", "stiffness field"],
};

const DAMPING_SPEC: SpringSpec = SpringSpec {
    key: "damping",
    name: W::Damping,
    range: DAMPING,
    hint: Some(W::DampingHint),
    selectors: ["Damping", "damping bar", "damping field"],
};

/// One slider+field pair inside the spring editor.
struct SpringPart {
    name: W,
    bar: Entity<Bar>,
    field: Entity<Field<InputMode>>,
    hint: Option<W>,
    row_selector: &'static str,
    bar_selector: &'static str,
    field_selector: &'static str,
}

impl SpringPart {
    fn new(
        row: &Row,
        spec: SpringSpec,
        window: &mut Window,
        cx: &mut Context<CurveEditor>,
    ) -> Self {
        let SpringSpec {
            key,
            name,
            range,
            hint,
            selectors: [row_selector, bar_selector, field_selector],
        } = spec;
        let (its, state, leaf) = (row.clone(), row.state.clone(), row.leaf);
        let number = Number {
            name: Rc::new(move |cx| t(name, cx)),
            range,
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let values = match classify(&shown) {
                    Current::Spring(v) => match spring_numbers(&v) {
                        Some((stiffness, damping)) => {
                            vec![if key == "stiffness" {
                                stiffness
                            } else {
                                damping
                            }]
                        }
                        None => vec![],
                    },
                    _ => vec![],
                };
                Reading {
                    disabled: its.is_locked(cx) || values.is_empty(),
                    values,
                    pale: shown.own.is_none(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let shown = state.shown(leaf);
                    let now = match classify(&shown) {
                        Current::Spring(v) => v,
                        _ => default_spring(),
                    };
                    let next = with_spring_part(&now, key, value);
                    let _ = state.set(leaf, next, gesture, cx);
                });
            }),
        };
        let bar = cx.new(|cx| Bar::new(&row.state, number.clone(), window, cx));
        let field = cx.new(|cx| Field::new(&row.state, entry(&number), window, cx));
        Self {
            name,
            bar,
            field,
            hint,
            row_selector,
            bar_selector,
            field_selector,
        }
    }

    fn draw(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let wrong_text = self.field.read(cx).wrong();
        let (row_sel, bar_sel, field_sel) =
            (self.row_selector, self.bar_selector, self.field_selector);
        let control = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(
                div()
                    .debug_selector(move || bar_sel.into())
                    .flex_1()
                    .min_w_0()
                    .child(self.bar.clone()),
            )
            .child(
                div()
                    .debug_selector(move || field_sel.into())
                    .w(dip(72.))
                    .flex_none()
                    .child(self.field.clone()),
            );
        div()
            .id(row_sel)
            .debug_selector(move || row_sel.into())
            .role(Role::Group)
            .aria_label(t(self.name, cx))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(t(self.name, cx)),
            )
            .child(control)
            .children(wrong_text.map(|text| wrong(text, cx)))
            .children(self.hint.map(|hint| {
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(t(hint, cx))
            }))
    }
}

/// A read-only picture of a curve (for springs and curves that cannot be dragged).
fn curve_plot(
    curve: Curve,
    is_disabled: bool,
    selector: &'static str,
    cx: &App,
) -> impl IntoElement + use<> {
    const INSET: f32 = 0.1;
    const SAMPLES: usize = 128;
    let theme = theme(cx);
    let points: Vec<[f32; 2]> = (0..=SAMPLES)
        .map(|i| {
            let t = i as f32 / SAMPLES as f32;
            [t, curve.at(t)]
        })
        .collect();
    let [low, high] = points
        .iter()
        .fold([-0.45_f32, 1.45_f32], |[low, high], &[_, y]| {
            [low.min(y), high.max(y)]
        });
    let part = move |[x, y]: [f32; 2]| {
        let yn = (y - high) / (low - high);
        [
            INSET + x * (1. - 2. * INSET),
            INSET + yn * (1. - 2. * INSET),
        ]
    };
    let lines = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |p: [f32; 2]| {
                let [x, y] = part(p);
                bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
            };
            for y in [0., 1.] {
                let mut guide = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(4.)]);
                guide.move_to(at([0., y]));
                guide.line_to(at([1., y]));
                picture::paint(guide, theme.outline, window);
            }
            let mut path = PathBuilder::stroke(px(2.5));
            for (i, &p) in points.iter().enumerate() {
                match i {
                    0 => path.move_to(at(p)),
                    _ => path.line_to(at(p)),
                }
            }
            picture::paint(path, theme.accent, window);
        },
    )
    .absolute()
    .inset_0();
    let ends = [[0., 0.], [1., 1.]].map(|p| {
        let [x, y] = part(p);
        div()
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .size(dip(6.))
            .ml(dip(-3.))
            .mt(dip(-3.))
            .rounded_full()
            .bg(theme.accent)
    });
    div()
        .id(selector)
        .debug_selector(move || selector.into())
        .role(Role::Image)
        .aria_label(t(W::OwnCurve, cx))
        .relative()
        .w_full()
        .max_w(dip(320.))
        .mx_auto()
        .aspect_ratio(2.)
        .rounded(px(4.))
        .bg(theme.ground)
        .border_1()
        .border_color(theme.line)
        .when(is_disabled, |plot| plot.opacity(0.45))
        .child(lines)
        .children(ends)
}

/// The curve editor on the page Motion: own curve (points/handles) or spring, with ▶ right beside it.
struct CurveEditor {
    row: Row,
    drawing: Entity<Drawing>,
    modes: [FocusHandle; 2],
    stiffness: SpringPart,
    damping: SpringPart,
    /// Remembered for switching between own curve and spring within one visit to a scope.
    scope: Scope,
    saved_curve: Option<Saved>,
    saved_spring: Option<Saved>,
}

impl CurveEditor {
    fn subject(row: &Row) -> Subject {
        let (its, state, leaf, name) = (row.clone(), row.state.clone(), row.leaf, row.name);
        Subject {
            kind: Kind::Motion,
            name: Rc::new(move |cx| t(name, cx)),
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let value = match classify(&shown) {
                    Current::Line(value) => Some(value),
                    _ => None,
                };
                drawing::Reading {
                    value,
                    disabled: its.is_locked(cx),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| state.set(leaf, value, gesture, cx))
            }),
        }
    }

    fn sync_scope(&mut self, cx: &App) {
        let scope = self.row.state.read(cx).scope();
        if scope != self.scope {
            self.scope = scope;
            self.saved_curve = None;
            self.saved_spring = None;
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_scope(cx);
        match classify(&self.row.shown(cx)) {
            Current::Line(_) => self
                .drawing
                .update(cx, |drawing, cx| drawing.enter(window, cx)),
            Current::Spring(_) => self.stiffness.bar.read(cx).focus.clone().focus(window, cx),
            Current::Undrawable(_) | Current::Mixed => self.modes[0].focus(window, cx),
        }
    }

    fn switch(&mut self, to_spring: bool, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.sync_scope(cx);
        if self.row.is_locked(cx) {
            return;
        }
        let shown = self.row.shown(cx);
        let current = classify(&shown);
        let save_now = || match &shown.own {
            Some(value) => Saved::Own(value.clone()),
            None => Saved::Inherited,
        };
        let (saved, fallback) = if to_spring {
            if matches!(current, Current::Spring(_)) {
                return;
            }
            if !matches!(current, Current::Mixed) {
                self.saved_curve = Some(save_now());
            }
            (self.saved_spring.clone(), default_spring())
        } else {
            if matches!(current, Current::Line(_)) {
                return;
            }
            if matches!(current, Current::Spring(_)) {
                self.saved_spring = Some(save_now());
                (self.saved_curve.clone(), default_curve())
            } else {
                // Explicitly chose to draw a curve instead of an undrawable or mixed one.
                (None, default_curve())
            }
        };
        self.stiffness
            .field
            .update(cx, |field, cx| field.reset(window, cx));
        self.damping
            .field
            .update(cx, |field, cx| field.reset(window, cx));
        let (state, leaf) = (self.row.state.clone(), self.row.leaf);
        state.update(cx, |state, cx| {
            let scope = state.scope();
            let op = match saved {
                Some(Saved::Inherited) => Op::Reset(scope, leaf),
                Some(Saved::Own(value)) => Op::Set(scope, leaf, value),
                None => Op::Set(scope, leaf, fallback),
            };
            let _ = state.change(op, Gesture::Once, cx);
        });
        cx.notify();
    }

    fn mode_bar(
        &self,
        chosen: Option<usize>,
        pale: bool,
        is_locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let this = cx.entity();
        let names = [W::OwnCurveChoice, W::Spring];
        let items = names.into_iter().enumerate().map(|(i, name)| {
            let its = this.clone();
            let is_chosen = chosen == Some(i);
            segment(i, t(name, cx), is_chosen, pale, &self.modes[i], cx)
                .debug_selector(move || format!("mode {i}"))
                .disabled(is_locked)
                .set_position(i + 1, 2)
                .on_change(move |_, _, window, cx| {
                    its.update(cx, |this, cx| this.switch(i == 1, window, cx));
                })
        });
        track("curve-mode", theme)
            .axis(Axis::Horizontal)
            .aria_label(t(W::OwnCurve, cx))
            .when(is_locked, |all| all.opacity(0.45))
            .children(items)
    }

    fn play_button(&self, cx: &App) -> impl IntoElement + use<> {
        let (state, theme) = (self.row.state.clone(), theme(cx));
        let act = play_act(state.read(cx));
        let why = state.read(cx).to_play(act).err();
        let label = match why {
            Some(why) => t(why, cx),
            None => say(W::Play, &[&t(act_word(act), cx)], cx),
        };
        icon_button("play-curve", Icon::Play, label, theme.card, cx)
            .debug_selector(|| "play curve".into())
            .border_1()
            .border_color(theme.outline)
            .disabled(why.is_some())
            .when(why.is_some(), |button| button.opacity(0.45))
            .on_click(move |_, _, cx| {
                finish_typing(cx);
                state.update(cx, |state, cx| state.play(act, cx));
            })
    }

    fn spring_body(&self, value: &Value, is_locked: bool, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let curve = look_of(self.row.leaf, value).map(|look| look.open.curve);
        let time = curve.as_ref().and_then(|curve| curve.time);
        let plot = curve.map(|curve| curve_plot(curve, is_locked, "spring plot", cx));
        let duration = time.map(|seconds| {
            let text = say(W::SpringTakes, &[&format!("{seconds:.2}")], cx);
            div()
                .debug_selector(|| "spring time".into())
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(plot)
            .child(self.stiffness.draw(cx))
            .child(self.damping.draw(cx))
            .children(duration)
    }

    fn undrawable_body(
        &self,
        value: Option<&Value>,
        is_locked: bool,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let plot = value
            .and_then(|value| look_of(self.row.leaf, value))
            .map(|look| curve_plot(look.open.curve, is_locked, "curve plot", cx));
        let word = match value {
            Some(_) => W::CurveNotDrawn,
            None => W::CurveMixed,
        };
        let note = div()
            .id("not-drawn")
            .debug_selector(|| "not drawn".into())
            .role(Role::Status)
            .text_size(dip(SMALL))
            .line_height(dip(17.))
            .text_color(theme.dim)
            .child(t(word, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(plot)
            .child(note)
    }
}

impl Control for CurveEditor {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subject = Self::subject(&row);
        let drawing = cx.new(|cx| Drawing::new(&row.state, subject, &row.page, window, cx));
        let stiffness = SpringPart::new(&row, STIFFNESS_SPEC, window, cx);
        let damping = SpringPart::new(&row, DAMPING_SPEC, window, cx);
        let scope = row.state.read(cx).scope();
        Self {
            row,
            drawing,
            modes: [cx.focus_handle(), cx.focus_handle()],
            stiffness,
            damping,
            scope,
            saved_curve: None,
            saved_spring: None,
        }
    }
}

impl Render for CurveEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_scope(cx);
        let state = self.row.state.read(cx);
        if state.is_wanted(self.row.leaf) {
            let (state, this) = (self.row.state.clone(), cx.entity());
            window.defer(cx, move |window, cx| {
                state.update(cx, |state, _| state.wanted = None);
                this.update(cx, |this, cx| this.enter(window, cx));
            });
        }
        let shown = self.row.shown(cx);
        let pale = shown.own.is_none();
        let is_locked = self.row.is_locked(cx);
        let current = classify(&shown);
        let chosen = match &current {
            Current::Line(_) => Some(0),
            Current::Spring(_) => Some(1),
            Current::Undrawable(_) | Current::Mixed => None,
        };
        let body = match &current {
            Current::Line(_) => self.drawing.clone().into_any_element(),
            Current::Spring(value) => self.spring_body(value, is_locked, cx).into_any_element(),
            Current::Undrawable(value) => self
                .undrawable_body(Some(value), is_locked, cx)
                .into_any_element(),
            Current::Mixed => self.undrawable_body(None, is_locked, cx).into_any_element(),
        };
        let below = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(self.mode_bar(chosen, pale, is_locked, cx))
            .child(body);
        let parts = Parts {
            beside: Some(self.play_button(cx).into_any_element()),
            below: Some(below.into_any_element()),
            ..Default::default()
        };
        self.row.draw(parts, &self.modes[0], cx)
    }
}
