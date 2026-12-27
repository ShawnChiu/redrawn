//! How windows open, close, move and change their size, and how they go from one look to another.
use super::{Card, Maker};
use crate::controls::choice::{
    Choice, Choices, Item, Menu, Named, Picture, Reading as ChoiceReading,
};
use crate::controls::drawing::{self, Drawing, Subject};
use crate::controls::field::{self, Entry, Field, Kind as FieldKind, finish_typing};
use crate::controls::file::Kind as FileKind;
use crate::controls::number::{Bar, Number, Range, Reading, entry};
use crate::controls::row::{Control, Note, Parts, Row, Then};
use crate::controls::segments::{segment, track};
use crate::controls::switch::Toggle;
use crate::controls::{Reveal, fold, icon_button, link, wrong};
use crate::line::{Kind, Line};
use crate::model::{Gesture, Leaf, Op, Page, Scope, Shown, Value, look_of};
use crate::names;
use crate::picture::{self, Icon};
use crate::state::State;
use crate::theme::{SMALL, dip, halo, theme};
use crate::words::{W, say, t};
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Axis, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement,
};
use gpui::{
    ParentElement as _, PathBuilder, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, canvas, div,
};
use gpui::{point, prelude::FluentBuilder as _, px, relative};
use gpui_base::input::InputMode;
use redrawn_config::curve::Curve;
use redrawn_config::look::{Act, SETTINGS};
use std::cell::Cell;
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

const TIME: Range = Range::new(0., 10., 0.01).slides_to(1.);
const SIZE: Range = Range::new(0., 10., 0.01).slides_to(2.);
const AWAY: Range = Range::new(-10_000., 10_000., 5.)
    .slides_from(-200.)
    .slides_to(200.);
const PART: Range = Range::new(0., 1., 0.01);
const STIFFNESS: Range = Range::new(1., 100_000., 10.)
    .slides_from(50.)
    .slides_to(3000.)
    .logarithmic();
const DAMPING: Range = Range::new(0.1, 10., 0.05).slides_to(2.);

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let time = make.row("animation", W::Time).note(spring);
    let curve = make.row("curve", W::Pace).note(own_curve);
    let curves = Named::new(CURVES.into()).pictured(picture_of).custom();
    let acts = [
        ("open.style", W::Open, FileKind::Open),
        ("close.style", W::CloseIt, FileKind::Close),
        ("move.style", W::Move, FileKind::Move),
        ("resize.style", W::Resize, FileKind::Resize),
    ];
    let acts = acts.map(|(leaf, name, kind)| {
        let act = act_of(leaf);
        let row = make.row(leaf, name).note(unplayed(act));
        let play = play_button(row.state.clone(), act, name);
        make.file_choice_beside(row, kind, Named::new(styles(act)), play)
    });
    let transition = make.row("transition.style", W::Transition).note(|_, _| {
        Some(Note {
            text: Some(W::TransitionMore),
            act: None,
        })
    });
    let ways = Named::new(vec!["fade", "none"]);
    vec![
        vec![
            make.slide(time, TIME),
            make.choice(curve, |row| curves.of(row)),
        ],
        acts.into(),
        vec![make.file_choice(transition, FileKind::Transition, ways)],
    ]
}

pub fn advanced(make: &mut Maker) -> Vec<Card> {
    let own = make.row("curve", W::OwnCurve).second().note(unplayed_curve);
    let open = action_fold(make, "open", W::Open, |make| {
        vec![
            time_row(make, "open.time", W::Time),
            pace_row(make, "open.curve"),
            slide_row(make, "open.size", W::SizeStart, SIZE),
            slide_row(make, "open.x", W::OffsetX, AWAY),
            slide_row(make, "open.y", W::OffsetY, AWAY),
            slide_row(make, "open.opacity", W::OpacityStart, PART),
        ]
    });
    let close = action_fold(make, "close", W::CloseIt, |make| {
        vec![
            time_row(make, "close.time", W::Time),
            pace_row(make, "close.curve"),
            slide_row(make, "close.size", W::SizeEnd, SIZE),
            slide_row(make, "close.x", W::OffsetX, AWAY),
            slide_row(make, "close.y", W::OffsetY, AWAY),
            slide_row(make, "close.opacity", W::OpacityEnd, PART),
        ]
    });
    let moving = action_fold(make, "move", W::Move, |make| {
        vec![
            time_row(make, "move.time", W::Time),
            pace_row(make, "move.curve"),
        ]
    });
    let resize = action_fold(make, "resize", W::Resize, |make| {
        let snapshot = make.row("resize.snapshot", W::Snapshot).note(|_, _| {
            Some(Note {
                text: Some(W::SnapshotHint),
                act: None,
            })
        });
        let leaf = snapshot.leaf;
        vec![
            time_row(make, "resize.time", W::Time),
            pace_row(make, "resize.curve"),
            (leaf, make.make::<Toggle>(snapshot)),
        ]
    });
    let transition = action_fold(make, "transition", W::Transition, |make| {
        let single_leaves: Vec<Leaf> = SETTINGS
            .iter()
            .map(|s| Leaf::of(&format!("transition.{}", s.name)))
            .collect();
        for &leaf in &single_leaves {
            make.owns(leaf);
        }
        let state = make.state();
        let scroll = make.scroll();
        let single = make.view(|window, cx| SingleTimes::new(state, scroll, window, cx));
        vec![
            time_row(make, "transition.time", W::Time),
            pace_row(make, "transition.curve"),
            time_row(make, "transition.in.time", W::TransitionIn),
            time_row(make, "transition.out.time", W::TransitionOut),
            (Leaf::of("transition.radius"), single),
        ]
    });
    vec![
        vec![make.make::<CurveEditor>(own)],
        vec![open, close, moving, resize, transition],
    ]
}

fn time_row(make: &mut Maker, leaf: &str, name: W) -> (Leaf, AnyView) {
    let key = Leaf::of(leaf);
    let row = make.row(leaf, name).note(move |state, cx| {
        let state = state.read(cx);
        state
            .model()
            .has_spring_beside(state.scope(), key)
            .then_some(Note {
                text: Some(W::SpringTime),
                act: None,
            })
    });
    let view = make.slide_disabled_when(row, TIME, move |state, cx| {
        let state = state.read(cx);
        state.model().has_spring_beside(state.scope(), key)
    });
    (key, view)
}

fn pace_row(make: &mut Maker, leaf: &str) -> (Leaf, AnyView) {
    let row = make.row(leaf, W::Pace);
    let key = row.leaf;
    (key, make.choice(row, act_curves))
}

fn slide_row(make: &mut Maker, leaf: &str, name: W, range: Range) -> (Leaf, AnyView) {
    let row = make.row(leaf, name);
    let key = row.leaf;
    (key, make.slide(row, range))
}

fn action_fold(
    make: &mut Maker,
    id: &'static str,
    name: W,
    build: impl FnOnce(&mut Maker) -> Vec<(Leaf, AnyView)>,
) -> AnyView {
    let rows = build(make);
    let mut leaves: Vec<Leaf> = rows.iter().map(|(leaf, _)| *leaf).collect();
    if id == "transition" {
        for setting in SETTINGS {
            let leaf = Leaf::of(&format!("transition.{}", setting.name));
            if !leaves.contains(&leaf) {
                leaves.push(leaf);
            }
        }
    }
    let state = make.state();
    let scroll = make.scroll();
    make.view(|_, cx| ActionFold::new(state, id, name, leaves, rows, scroll, cx))
}

fn picture_of(value: &Value, _: &State) -> Option<Picture> {
    let curve = look_of(Leaf::of("curve"), value)?.open.curve;
    Some(Rc::new(move |color| {
        picture::curve(curve.clone(), color, 20.).into_any_element()
    }))
}

fn own_curve(state: &Entity<State>, cx: &App) -> Option<Note> {
    let leaf = Leaf::of("curve");
    let shown = state.read(cx).shown(leaf);
    let is_own = match shown.values()[..] {
        [Value::Text(name)] => !CURVES.contains(&name.as_str()),
        [_] => true,
        _ => false,
    };
    is_own.then_some(Note {
        text: None,
        act: Some((W::EditCurve, Then::Open(leaf))),
    })
}

/// The time does nothing then.
fn spring(state: &Entity<State>, cx: &App) -> Option<Note> {
    let shown = state.read(cx).shown(Leaf::of("curve"));
    let is_spring = matches!(shown.values()[..], [Value::Table(_)]);
    is_spring.then_some(Note {
        text: Some(W::SpringTime),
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
            text: Some(W::NotPlayed),
            act: None,
        })
    }
}

/// The animation to play from the curve editor: for a single action's curve, that action; for `curve`, one that uses it.
fn curve_play_act(state: &State) -> Option<Act> {
    match state.curve.name() {
        "open.curve" => Some(Act::Open),
        "close.curve" => Some(Act::Close),
        "move.curve" => Some(Act::Move),
        "resize.curve" => Some(Act::Resize),
        "transition.curve" => None,
        _ => {
            let uses_curve = |act: &Act| {
                state.to_play(*act).is_ok() && state.shown(act_curve_leaf(*act)).own.is_none()
            };
            Some(
                PLAYABLE
                    .into_iter()
                    .find(uses_curve)
                    .or_else(|| PLAYABLE.into_iter().find(|act| state.to_play(*act).is_ok()))
                    .unwrap_or(Act::Open),
            )
        }
    }
}

fn is_curve_leaf(leaf: Leaf) -> bool {
    leaf.name().rsplit('.').next() == Some("curve")
}

fn curve_target_word(leaf: Leaf) -> Option<W> {
    Some(match leaf.name() {
        "open.curve" => W::Open,
        "close.curve" => W::CloseIt,
        "move.curve" => W::Move,
        "resize.curve" => W::Resize,
        "transition.curve" => W::Transition,
        _ => return None,
    })
}

fn unplayed_curve(state: &Entity<State>, cx: &App) -> Option<Note> {
    let state = state.read(cx);
    let act = curve_play_act(state)?;
    let is_so = state.unplayed() == Some(act);
    is_so.then_some(Note {
        text: Some(W::NotPlayed),
        act: None,
    })
}

/// The ▶ button beside an animation's menu, which plays it on a window.
fn play_button(
    state: Entity<State>,
    act: Act,
    name: W,
) -> impl Fn(&App) -> gpui::AnyElement + 'static {
    move |cx| {
        let (state, theme) = (state.clone(), theme(cx));
        let why = state.read(cx).to_play(act).err();
        let label = match why {
            Some(why) => t(why, cx),
            None => say(W::Play, &[&t(name, cx)], cx),
        };
        icon_button("play", Icon::Play, label, theme.card, cx)
            .debug_selector(move || format!("play {act:?}"))
            .border_1()
            .border_color(theme.outline)
            .disabled(why.is_some())
            .when(why.is_some(), |button| button.opacity(0.45))
            .on_click(move |_, _, cx| {
                // What is still being typed counts as well.
                finish_typing(cx);
                state.update(cx, |state, cx| state.play(act, cx));
            })
            .into_any_element()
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
        let (its, state) = (row.clone(), row.state.clone());
        let number = Number {
            name: Rc::new(move |cx| t(name, cx)),
            range,
            read: Rc::new(move |cx| {
                let state = its.state.read(cx);
                let shown = state.shown(state.curve);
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
                    disabled: state.is_locked() || values.is_empty(),
                    values,
                    pale: shown.own.is_none(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let leaf = state.curve;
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
    /// Remembered for switching between own curve and spring within one visit to a scope and target.
    scope: Scope,
    target: Leaf,
    saved_curve: Option<Saved>,
    saved_spring: Option<Saved>,
}

impl CurveEditor {
    fn subject(row: &Row) -> Subject {
        let (its, state, name) = (row.clone(), row.state.clone(), row.name);
        Subject {
            kind: Kind::Motion,
            name: Rc::new(move |cx| t(name, cx)),
            read: Rc::new(move |cx| {
                let state = its.state.read(cx);
                let shown = state.shown(state.curve);
                let value = match classify(&shown) {
                    Current::Line(value) => Some(value),
                    _ => None,
                };
                drawing::Reading {
                    value,
                    disabled: state.is_locked(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let leaf = state.curve;
                    state.set(leaf, value, gesture, cx)
                })
            }),
        }
    }

    fn shown(&self, cx: &App) -> Shown {
        let state = self.row.state.read(cx);
        state.shown(state.curve)
    }

    fn sync_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (scope, target) = {
            let state = self.row.state.read(cx);
            (state.scope(), state.curve)
        };
        if scope != self.scope || target != self.target {
            self.scope = scope;
            self.target = target;
            self.saved_curve = None;
            self.saved_spring = None;
            self.stiffness
                .field
                .update(cx, |field, cx| field.reset(window, cx));
            self.damping
                .field
                .update(cx, |field, cx| field.reset(window, cx));
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_target(window, cx);
        match classify(&self.shown(cx)) {
            Current::Line(_) => self
                .drawing
                .update(cx, |drawing, cx| drawing.enter(window, cx)),
            Current::Spring(_) => self.stiffness.bar.read(cx).focus.clone().focus(window, cx),
            Current::Undrawable(_) | Current::Mixed => self.modes[0].focus(window, cx),
        }
    }

    fn switch(&mut self, to_spring: bool, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.sync_target(window, cx);
        if self.row.is_locked(cx) {
            return;
        }
        let shown = self.shown(cx);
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
        let state = self.row.state.clone();
        state.update(cx, |state, cx| {
            let (scope, leaf) = (state.scope(), state.curve);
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

    fn play_button(&self, cx: &App) -> Option<AnyElement> {
        let (state, theme) = (self.row.state.clone(), theme(cx));
        let act = curve_play_act(state.read(cx))?;
        let why = state.read(cx).to_play(act).err();
        let label = match why {
            Some(why) => t(why, cx),
            None => say(W::Play, &[&t(act_word(act), cx)], cx),
        };
        let button = icon_button("play-curve", Icon::Play, label, theme.card, cx)
            .debug_selector(|| "play curve".into())
            .border_1()
            .border_color(theme.outline)
            .disabled(why.is_some())
            .when(why.is_some(), |button| button.opacity(0.45))
            .on_click(move |_, _, cx| {
                finish_typing(cx);
                state.update(cx, |state, cx| state.play(act, cx));
            });
        Some(button.into_any_element())
    }

    fn target_strip(&self, cx: &App) -> Option<AnyElement> {
        let word = curve_target_word(self.target)?;
        let state = self.row.state.clone();
        let label = say(W::CurveFor, &[&t(word, cx)], cx);
        let back = link("curve-back", t(W::AllAnimations, cx), cx)
            .debug_selector(|| "curve back".into())
            .on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.curve = Leaf::of("curve");
                    cx.notify();
                });
            });
        Some(
            div()
                .debug_selector(|| "curve target".into())
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x(px(8.))
                .gap_y(px(4.))
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme(cx).dim)
                .child(label)
                .child(back)
                .into_any_element(),
        )
    }

    fn spring_body(&self, value: &Value, is_locked: bool, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let curve = look_of(Leaf::of("curve"), value).map(|look| look.open.curve);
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
            .and_then(|value| look_of(Leaf::of("curve"), value))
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
        let (scope, target) = {
            let state = row.state.read(cx);
            (state.scope(), state.curve)
        };
        Self {
            row,
            drawing,
            modes: [cx.focus_handle(), cx.focus_handle()],
            stiffness,
            damping,
            scope,
            target,
            saved_curve: None,
            saved_spring: None,
        }
    }
}

impl Render for CurveEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_target(window, cx);
        let is_wanted = self.row.state.read(cx).wanted.is_some_and(is_curve_leaf);
        if is_wanted {
            let (state, this) = (self.row.state.clone(), cx.entity());
            window.defer(cx, move |window, cx| {
                state.update(cx, |state, _| state.wanted = None);
                this.update(cx, |this, cx| this.enter(window, cx));
            });
        }
        let shown = self.shown(cx);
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
            .children(self.target_strip(cx))
            .child(self.mode_bar(chosen, pale, is_locked, cx))
            .child(body);
        let parts = Parts {
            beside: self.play_button(cx),
            below: Some(below.into_any_element()),
            ..Default::default()
        };
        self.row.draw(parts, &self.modes[0], cx)
    }
}

/// The value of a setting, or None if it varies by window.
fn only(shown: &Shown) -> Option<&Value> {
    match shown.values()[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// Named curves for a single action, with a custom own value first if any.
fn act_curve_values(own: Option<&Value>) -> Vec<Value> {
    let names = CURVES.into_iter().map(Value::text);
    let other = own.filter(|own| !names.clone().any(|name| name == **own));
    other.cloned().into_iter().chain(names).collect()
}

/// Pace menu for one action: "Same as all animations" removes the key; "Custom…" opens the curve editor for that action.
fn act_curves(row: &Row) -> Choices {
    let (its, list) = (row.clone(), row.clone());
    let (state, leaf) = (row.state.clone(), row.leaf);
    Choices {
        name: Choice::name(row),
        read: Rc::new(move |cx| {
            let shown = its.shown(cx);
            let now = only(&shown);
            ChoiceReading {
                name: now.map_or(t(W::Several, cx), |now| names::value(leaf, now, cx).into()),
                picture: now.and_then(|now| picture_of(now, its.state.read(cx))),
                pale: shown.own.is_none(),
                disabled: its.is_locked(cx),
            }
        }),
        items: Rc::new(move |cx| {
            let state = list.state.read(cx);
            let shown = list.shown(cx);
            let follows = Item {
                name: t(W::Follows, cx),
                picture: None,
                is_chosen: shown.own.is_none(),
                has_line: false,
                disabled: false,
            };
            let values = act_curve_values(shown.own.as_ref());
            let named = values.into_iter().enumerate().map(|(i, value)| Item {
                name: names::value(leaf, &value, cx).into(),
                picture: picture_of(&value, state),
                is_chosen: shown.own.as_ref() == Some(&value),
                has_line: i == 0,
                disabled: false,
            });
            let custom = Item {
                name: t(W::Custom, cx),
                picture: None,
                is_chosen: false,
                has_line: true,
                disabled: false,
            };
            std::iter::once(follows)
                .chain(named)
                .chain(std::iter::once(custom))
                .collect()
        }),
        choose: Rc::new(move |i, _, cx| {
            enum Pick {
                Nothing,
                Reset,
                Set(Value),
                Custom,
            }
            let pick = {
                let state = state.read(cx);
                let shown = state.shown(leaf);
                let values = act_curve_values(shown.own.as_ref());
                if i == 0 {
                    match shown.own.is_some() {
                        true => Pick::Reset,
                        false => Pick::Nothing,
                    }
                } else if let Some(value) = values.get(i - 1) {
                    match shown.own.as_ref() == Some(value) {
                        true => Pick::Nothing,
                        false => Pick::Set(value.clone()),
                    }
                } else if i == values.len() + 1 {
                    Pick::Custom
                } else {
                    Pick::Nothing
                }
            };
            match pick {
                Pick::Nothing => {}
                Pick::Reset => {
                    state.update(cx, |state, cx| {
                        let op = Op::Reset(state.scope(), leaf);
                        let _ = state.change(op, Gesture::Once, cx);
                    });
                }
                Pick::Set(value) => {
                    state.update(cx, |state, cx| {
                        let _ = state.set(leaf, value, Gesture::Once, cx);
                    });
                }
                Pick::Custom => {
                    state.update(cx, |state, cx| state.open_advanced(leaf, cx));
                }
            }
        }),
    }
}

/// One action's advanced rows folded together, closed by default and opened automatically on undo.
struct ActionFold {
    id: &'static str,
    name: W,
    leaves: Vec<Leaf>,
    rows: Vec<(Leaf, AnyView, FocusHandle)>,
    open: bool,
    scroll: ScrollHandle,
    reveal: Reveal,
    focused: Option<FocusHandle>,
    _changes: Subscription,
}

impl ActionFold {
    fn new(
        state: Entity<State>,
        id: &'static str,
        name: W,
        leaves: Vec<Leaf>,
        rows: Vec<(Leaf, AnyView)>,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let changes = cx.observe(&state, |this, state, cx| {
            let state = state.read(cx);
            let framed = state.framed().filter(|_| state.page() == Page::Motion);
            if framed.is_some_and(|leaf| this.leaves.contains(&leaf)) && !this.open {
                this.open = true;
                cx.notify();
            }
        });
        let rows = rows
            .into_iter()
            .map(|(leaf, view)| (leaf, view, cx.focus_handle()))
            .collect();
        Self {
            id,
            name,
            leaves,
            rows,
            open: false,
            scroll,
            reveal: Reveal::default(),
            focused: None,
            _changes: changes,
        }
    }
}

impl Render for ActionFold {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        let theme = theme(cx);
        let id = self.id;
        let header = fold(
            SharedString::from(format!("fold-{id}")),
            self.name,
            self.open,
            theme.card,
            cx,
        )
        .debug_selector(move || format!("fold {id}"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.open = !this.open;
            cx.notify();
        }));
        let body = self.open.then(|| {
            let children = self.rows.iter().map(|(leaf, view, focus)| {
                let leaf_name = leaf.name();
                let is_here = focus.contains_focused(window, cx);
                div()
                    .debug_selector(move || format!("row {leaf_name}"))
                    .relative()
                    .flex()
                    .flex_col()
                    .track_focus(focus)
                    .child(view.clone())
                    .when(is_here, |row| row.child(self.reveal.draw(&self.scroll)))
            });
            div()
                .debug_selector(move || format!("body {id}"))
                .flex()
                .flex_col()
                .gap(px(12.))
                .mt(px(4.))
                .pl(px(10.))
                .border_l_2()
                .border_color(theme.line)
                .children(children)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(header)
            .children(body)
    }
}

fn setting_word(name: &str) -> W {
    match name {
        "radius" => W::Radius,
        "corner" => W::Corner,
        "border" => W::Border,
        "border_color" => W::BorderColour,
        "shadow" => W::Shadow,
        "shadow_size" => W::ShadowSize,
        "shadow_y" => W::ShadowY,
        "shadow_opacity" => W::ShadowOpacity,
        "opacity" => W::Opacity,
        "xray" => W::ShowsThrough,
        "blur" => W::Blur,
        "blur_saturation" => W::BlurSaturation,
        "saturation" => W::Saturation,
        "shader" => W::Tint,
        other => unreachable!("unknown setting {other}"),
    }
}

fn single_inherited(shown: &Shown) -> Option<f64> {
    match shown.inherited.first().map(|(v, _)| v) {
        Some(Value::Number(n)) => Some(*n),
        Some(Value::Text(s)) if s == "none" => Some(0.),
        _ => None,
    }
}

struct SingleItem {
    setting: &'static str,
    leaf: Leaf,
    name: W,
    field: Entity<Field<InputMode>>,
    reveal: Reveal,
    framed: Cell<u64>,
}

/// Per-setting times inside `transition` (`transition.<setting>`). 0 writes `"none"` when not a table.
struct SingleTimes {
    state: Entity<State>,
    scroll: ScrollHandle,
    items: Vec<SingleItem>,
    add: Entity<Menu>,
}

impl SingleTimes {
    fn new(
        state: Entity<State>,
        scroll: ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let items: Vec<SingleItem> = SETTINGS
            .iter()
            .map(|setting| {
                let leaf = Leaf::of(&format!("transition.{}", setting.name));
                let name = setting_word(setting.name);
                let field = Self::field(&state, leaf, name, window, cx);
                SingleItem {
                    setting: setting.name,
                    leaf,
                    name,
                    field,
                    reveal: Reveal::default(),
                    framed: Cell::default(),
                }
            })
            .collect();
        let add = Self::add_menu(&state, &items, window, cx);
        Self {
            state,
            scroll,
            items,
            add,
        }
    }

    fn field(
        state: &Entity<State>,
        leaf: Leaf,
        name: W,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Field<InputMode>> {
        let read_state = state.clone();
        let read: crate::controls::Read<field::Reading> = Rc::new(move |cx| {
            let state = read_state.read(cx);
            let scope = state.scope();
            let shown = state.shown(leaf);
            if state.model().has_spring_beside(scope, leaf) {
                return field::Reading {
                    text: String::new(),
                    hint: SharedString::default(),
                    pale: true,
                    disabled: true,
                };
            }
            let (value, pale) = match &shown.own {
                Some(Value::Number(n)) => (Some(*n), false),
                Some(Value::Text(s)) if s == "none" => (Some(0.), false),
                Some(Value::Table(_)) => match shown.own.as_ref().and_then(|v| v.get("time")) {
                    Some(Value::Number(n)) => (Some(*n), false),
                    _ => (single_inherited(&shown), true),
                },
                _ => (None, true),
            };
            field::Reading {
                text: value.map(names::number).unwrap_or_default(),
                hint: SharedString::default(),
                pale,
                disabled: state.is_locked(),
            }
        });
        let read_now = read.clone();
        let write_state = state.clone();
        let entry = Entry {
            name: Rc::new(move |cx| say(W::SingleTime, &[&t(name, cx)], cx)),
            kind: FieldKind::Number,
            read,
            write: Rc::new(move |text, gesture, cx| {
                let parsed = text
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite() && (0.0..=10.0).contains(n));
                let Some(number) = parsed else {
                    let now = (read_now)(cx).text;
                    return Err(say(W::NotInRange, &["0", "10", &now], cx));
                };
                write_state.update(cx, |state, cx| {
                    let _ = state.set(leaf, Value::Number(number), gesture, cx);
                });
                Ok(())
            }),
            step: Some(Rc::new(|text, steps| {
                let n = text.trim().replace(',', ".").parse::<f64>().ok()?;
                if !n.is_finite() {
                    return None;
                }
                let next = (((n + steps * 0.05) / 0.05).round() * 0.05).clamp(0., 10.);
                Some(names::number(next))
            })),
        };
        cx.new(|cx| Field::new(state, entry, window, cx))
    }

    fn add_menu(
        state: &Entity<State>,
        items: &[SingleItem],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Menu> {
        type SingleTarget = (Leaf, W, Entity<Field<InputMode>>);
        let targets: Rc<Vec<SingleTarget>> = Rc::new(
            items
                .iter()
                .map(|item| (item.leaf, item.name, item.field.clone()))
                .collect(),
        );
        let (read_state, list_state, pick_state) = (state.clone(), state.clone(), state.clone());
        let (list_targets, pick_targets) = (targets.clone(), targets);
        let choices = Choices {
            name: Rc::new(|cx| t(W::AddSingle, cx)),
            read: Rc::new(move |cx| ChoiceReading {
                name: t(W::AddSingle, cx),
                picture: None,
                pale: false,
                disabled: read_state.read(cx).is_locked(),
            }),
            items: Rc::new(move |cx| {
                let state = list_state.read(cx);
                list_targets
                    .iter()
                    .filter(|(leaf, _, _)| state.shown(*leaf).own.is_none())
                    .map(|(_, name, _)| Item {
                        name: t(*name, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: false,
                        disabled: false,
                    })
                    .collect()
            }),
            choose: Rc::new(move |i, window, cx| {
                let picked = {
                    let state = pick_state.read(cx);
                    pick_targets
                        .iter()
                        .filter(|(leaf, _, _)| state.shown(*leaf).own.is_none())
                        .nth(i)
                        .map(|(leaf, _, field)| (*leaf, field.clone()))
                };
                if let Some((leaf, field)) = picked {
                    pick_state.update(cx, |state, cx| {
                        let _ = state.set(leaf, Value::Number(0.25), Gesture::Once, cx);
                    });
                    // The focus selects all of it, so the text has to be there before.
                    field.update(cx, |field, cx| field.reset(window, cx));
                    field.read(cx).focus(cx).focus(window, cx);
                }
            }),
        };
        cx.new(|cx| Menu::new(choices, window, cx))
    }

    fn draw_item(&self, item: &SingleItem, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let is_locked = state.is_locked();
        let frame = state.framed_seq(item.leaf);
        if let Some(seq) = frame
            && item.framed.replace(seq) != seq
        {
            item.reveal.ask();
        }
        let is_framed = frame.is_some();
        let is_spring = state.model().has_spring_beside(state.scope(), item.leaf);
        let setting = item.setting;
        let leaf = item.leaf;
        let name = t(item.name, cx);
        let remove_state = self.state.clone();
        let add_focus = self.add.read(cx).focus.clone();
        let remove = icon_button(
            SharedString::from(format!("remove-{setting}")),
            Icon::Close,
            say(W::RemoveSingle, &[&name], cx),
            theme.card,
            cx,
        )
        .debug_selector(move || format!("single {setting} remove"))
        .disabled(is_locked)
        .when(is_locked, |button| button.opacity(0.45))
        .on_click(move |_, window, cx| {
            add_focus.focus(window, cx);
            remove_state.update(cx, |state, cx| {
                let op = Op::Reset(state.scope(), leaf);
                let _ = state.change(op, Gesture::Once, cx);
            });
        });
        let wrong_text = item.field.read(cx).wrong();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .flex_none()
            .child(
                div()
                    .debug_selector(move || format!("single {setting} field"))
                    .w(dip(56.))
                    .flex_none()
                    .child(item.field.clone()),
            )
            .child(remove);
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(8.))
            .gap_y(px(4.))
            .child(div().flex_1().min_w(dip(90.)).child(name.clone()))
            .child(controls);
        div()
            .id(SharedString::from(format!("single-{setting}")))
            .debug_selector(move || format!("single {setting}"))
            .role(Role::Group)
            .aria_label(name)
            .relative()
            .flex()
            .flex_col()
            .rounded(px(4.))
            .when(is_framed, |row| {
                let (outer, inner) = (halo(theme.accent, 7.), halo(theme.card, 5.));
                row.shadow(vec![outer, inner])
                    .child(item.reveal.draw(&self.scroll))
            })
            .child(line)
            .children(wrong_text.map(|text| wrong(text, cx)))
            .when(is_spring, |row| {
                row.child(
                    div()
                        .pt(px(4.))
                        .text_size(dip(SMALL))
                        .line_height(dip(17.))
                        .text_color(theme.dim)
                        .child(t(W::SpringTime, cx)),
                )
            })
    }
}

impl Render for SingleTimes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let active: Vec<&SingleItem> = self
            .items
            .iter()
            .filter(|item| state.shown(item.leaf).own.is_some())
            .collect();
        let has_more = active.len() < self.items.len();
        let has_any = !active.is_empty();
        let rows: Vec<_> = active.into_iter().map(|i| self.draw_item(i, cx)).collect();
        div()
            .id("single-times")
            .debug_selector(|| "single times".into())
            .role(Role::Group)
            .aria_label(t(W::SingleTimes, cx))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .min_h(dip(28.))
                    .flex()
                    .items_center()
                    .child(t(W::SingleTimes, cx)),
            )
            .children(rows)
            .when(has_any, |all| {
                all.child(
                    div()
                        .text_size(dip(SMALL))
                        .line_height(dip(17.))
                        .text_color(theme.dim)
                        .child(t(W::SingleHint, cx)),
                )
            })
            .when(has_more, |all| {
                all.child(
                    div()
                        .debug_selector(|| "single add".into())
                        .child(self.add.clone()),
                )
            })
    }
}
