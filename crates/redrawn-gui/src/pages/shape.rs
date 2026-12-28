//! The shape of windows: corners, border and shadow.
use super::{Card, Maker};
use crate::controls::Read;
use crate::controls::choice::{Choices, Item, Menu, Named, Picture, Reading};
use crate::controls::colour::Colours;
use crate::controls::drawing::{self, Drawing, Subject};
use crate::controls::field::{Entry, Field, finish_typing};
use crate::controls::number::{How, Range};
use crate::controls::row::{Control, Note, Parts, Row, Then};
use crate::controls::segments::{segment, track};
use crate::controls::switch::{Toggle, switch};
use crate::line::Kind;
use crate::model::{Gesture, Leaf, Op, Value};
use crate::names;
use crate::picture;
use crate::state::State;
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, say, t};
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement as _};
use gpui::{
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::input::InputMode;
use redrawn_config::look::Corner;
use std::rc::Rc;

const RADIUS: Range = Range::new(0., 100., 1.).slides_to(48.);
const SQUARENESS: Range = Range::new(0., 20., 0.1).slides_to(8.);
const BORDER: Range = Range::new(0., 20., 1.).slides_to(10.);
const PART: Range = Range::new(0., 1., 0.01);
const SOFTNESS: Range = Range::new(0., 50., 0.5);
const DOWN: Range = Range::new(0., 50., 0.5).slides_to(30.);

/// The names that the file has for corners, and their number.
const CORNERS: [(&str, f64); 6] = [
    ("round", 2.),
    ("squircle", 4.),
    ("square", f64::INFINITY),
    ("bevel", 1.),
    ("scoop", 0.5),
    ("notch", 0.),
];

/// The four corners, in the order that the file has them in.
const SIDES: [W; 4] = [W::UpperLeft, W::UpperRight, W::LowerRight, W::LowerLeft];

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let corner = make.row("corner", W::Corner).note(gap);
    let squareness = make.row("corner", W::Squareness).second().note(no_number);
    let radius = make.row("radius", W::Radius);
    let border = make.row("border", W::Border);
    let color = make.row("border_color", W::BorderColour);
    let shadow = make.row("shadow", W::Shadow);
    let opacity = make.row("shadow_opacity", W::ShadowOpacity);
    let how = How {
        read: power,
        write: Value::Number,
    };
    let ends = Some([W::Inward, W::Squarer]);
    vec![
        vec![
            make.choice(corner, corners),
            make.slide_with(squareness, SQUARENESS, how, ends),
            make.slide(radius, RADIUS),
        ],
        vec![make.slide(border, BORDER), make.make::<Colours>(color)],
        vec![make.make::<Toggle>(shadow), make.slide(opacity, PART)],
    ]
}

pub fn advanced(make: &mut Maker) -> Vec<Card> {
    let own = make.row("corner", W::OwnCorner).second();
    let four = make.row("radius", W::Four).second();
    let size = make.row("shadow_size", W::ShadowSize);
    let down = make.row("shadow_y", W::ShadowY);
    vec![
        vec![make.make::<Drawn>(own)],
        vec![make.make::<Four>(four)],
        vec![make.slide(size, SOFTNESS), make.slide(down, DOWN)],
    ]
}

/// The number of a corner. None if it is drawn.
fn power(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => Some(*n),
        Value::Text(name) => CORNERS.iter().find(|(n, _)| n == name).map(|(_, n)| *n),
        _ => None,
    }
}

/// The small picture of a corner. Only the settings as a whole know what is drawn.
fn picture_of(value: &Value, state: &State) -> Option<Picture> {
    let corner = match value {
        // The upper left one is seen in the picture.
        Value::List(all) if !all.is_empty() => return picture_of(&all[0], state),
        value => match power(value) {
            Some(n) => Corner::Power(n as f32),
            None => {
                let (look, _) = state.model().picture(state.scope(), state.desk());
                look.corner[0].clone()
            }
        },
    };
    Some(Rc::new(move |color| {
        picture::corner(corner.clone(), color, 20.).into_any_element()
    }))
}

fn corners(row: &Row) -> Choices {
    let names = CORNERS.iter().map(|(name, _)| *name).collect();
    Named::new(names).pictured(picture_of).custom().of(row)
}

/// How far a corner stays away from that of the frame, along the diagonal.
fn away(radius: f64, power: f64) -> f64 {
    radius * (1. - 0.5_f64.powf(1. / power))
}

/// Whether a corner is sharper than that of Windows, which has a radius of 8, and no border hides what is seen there.
fn has_gap(radius: [f32; 4], corner: [Corner; 4], border: f32) -> bool {
    let windows = away(8., 2.) - 0.01;
    let is_sharp = |(radius, corner): (f32, Corner)| match corner {
        Corner::Power(n) => away(radius.into(), n.into()) < windows,
        _ => false,
    };
    border < 3. && radius.into_iter().zip(corner).any(is_sharp)
}

fn gap(state: &Entity<State>, cx: &App) -> Option<Note> {
    let state = state.read(cx);
    let (look, _) = state.model().picture(state.scope(), state.desk());
    let is_seen = !look.plain && has_gap(look.radius, look.corner, look.border);
    let scope = state.scope();
    is_seen.then(|| Note {
        text: Some(W::Gap),
        act: Some((
            W::HideGap,
            Then::Change(Rc::new(move |_| {
                Op::Set(scope, Leaf::of("border"), Value::Number(3.))
            })),
        )),
    })
}

fn no_number(state: &Entity<State>, cx: &App) -> Option<Note> {
    let leaf = Leaf::of("corner");
    let shown = state.read(cx).shown(leaf);
    let has_number = |value: &Value| match value {
        Value::List(all) => all.iter().any(|one| power(one).is_some()),
        one => power(one).is_some(),
    };
    let is_drawn = !shown.values().into_iter().any(has_number);
    is_drawn.then_some(Note {
        text: None,
        act: Some((W::EditCorner, Then::Open(leaf))),
    })
}

/// The corner that the user draws. If the four are different, one of them.
struct Drawn {
    row: Row,
    drawing: Entity<Drawing>,
    /// The name of the four to choose from.
    corners: Vec<FocusHandle>,
}

impl Drawn {
    fn subject(row: &Row) -> Subject {
        let (its, state, leaf, name) = (row.clone(), row.state.clone(), row.leaf, row.name);
        Subject {
            kind: Kind::Corner,
            name: Rc::new(move |cx| t(name, cx)),
            read: Rc::new(move |cx| {
                let state = its.state.read(cx);
                let value = match its.shown(cx).values()[0] {
                    Value::List(all) => all.get(state.corner).or(all.first()).cloned(),
                    one => Some(one.clone()),
                };
                drawing::Reading {
                    value,
                    disabled: its.is_locked(cx),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let mut all = all_four(state, leaf);
                    let is_one = !is_list(state, leaf);
                    all[state.corner] = value.clone();
                    let value = if is_one { value } else { Value::List(all) };
                    state.set(leaf, value, gesture, cx)
                })
            }),
        }
    }

    /// Which one is drawn, if the four are not the same.
    fn which(&self, cx: &App) -> impl IntoElement + use<> {
        let (theme, state) = (theme(cx), self.row.state.clone());
        let chosen = state.read(cx).corner;
        let one = |i: usize| {
            let state = state.clone();
            segment(i, t(SIDES[i], cx), i == chosen, false, &self.corners[i], cx)
                .set_position(i + 1, 4)
                .on_change(move |_, _, _, cx| {
                    state.update(cx, |state, cx| {
                        state.corner = i;
                        cx.notify();
                    });
                })
        };
        let name = t(W::WhichCorner, cx);
        let all = track("which", theme)
            .aria_label(name.clone())
            .children((0..4).map(one));
        let all = div().flex().flex_col().gap(px(4.)).child(name).child(all);
        all.pb(px(8.))
    }
}

fn is_list(state: &State, leaf: Leaf) -> bool {
    matches!(state.shown(leaf).values()[0], Value::List(_))
}

impl Control for Drawn {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subject = Self::subject(&row);
        let drawing = cx.new(|cx| Drawing::new(&row.state, subject, &row.page, window, cx));
        Self {
            row,
            drawing,
            corners: (0..4).map(|_| cx.focus_handle()).collect(),
        }
    }
}

impl Render for Drawn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.row.state.read(cx);
        // A menu of the corners has sent the user here.
        if state.is_wanted(self.row.leaf) {
            let (state, drawing) = (self.row.state.clone(), self.drawing.clone());
            window.defer(cx, move |window, cx| {
                state.update(cx, |state, _| state.wanted = None);
                drawing.update(cx, |drawing, cx| drawing.enter(window, cx));
            });
        }
        let is_list = is_list(self.row.state.read(cx), self.row.leaf);
        let below = div()
            .children(is_list.then(|| self.which(cx)))
            .child(self.drawing.clone());
        let parts = Parts {
            below: Some(below.into_any_element()),
            ..Default::default()
        };
        let focus = self.corners[0].clone();
        self.row.draw(parts, &focus, cx)
    }
}

/// Each corner on its own.
struct Four {
    row: Row,
    focus: FocusHandle,
    cells: Vec<Cell>,
}

struct Cell {
    name: W,
    menu: Entity<Menu>,
    field: Entity<Field<InputMode>>,
}

/// The value of one corner, clockwise from the upper left one.
fn of_four(state: &State, leaf: Leaf, i: usize) -> Value {
    all_four(state, leaf)[i].clone()
}

fn all_four(state: &State, leaf: Leaf) -> Vec<Value> {
    match state.shown(leaf).values()[0] {
        Value::List(all) if all.len() == 4 => all.clone(),
        one => vec![one.clone(); 4],
    }
}

fn set_one(
    state: &Entity<State>,
    leaf: Leaf,
    i: usize,
    value: Value,
    gesture: Gesture,
    cx: &mut App,
) {
    state.update(cx, |state, cx| {
        let mut all = all_four(state, leaf);
        all[i] = value;
        let _ = state.set(leaf, Value::List(all), gesture, cx);
    });
}

impl Four {
    fn is_on(&self, cx: &App) -> bool {
        let state = self.row.state.read(cx);
        ["radius", "corner"].iter().any(|leaf| {
            let shown = state.shown(Leaf::of(leaf));
            matches!(shown.own, Some(Value::List(_)))
        })
    }

    fn cell(state: &Entity<State>, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Cell {
        let name = SIDES[i];
        let called = |what: W| -> Read<SharedString> {
            Rc::new(move |cx| {
                say(
                    W::Part,
                    &[("first", &t(name, cx)), ("second", &t(what, cx))],
                    cx,
                )
            })
        };
        let menu = Self::menu(state.clone(), i, called(W::Corner));
        let entry = Self::entry(state.clone(), i, called(W::Radius));
        Cell {
            name,
            menu: cx.new(|cx| Menu::new(menu, window, cx)),
            field: cx.new(|cx| Field::new(state, entry, window, cx)),
        }
    }

    fn menu(state: Entity<State>, i: usize, name: Read<SharedString>) -> Choices {
        let leaf = Leaf::of("corner");
        let (its, list) = (state.clone(), state.clone());
        let named = |cx: &App, value: &Value, state: &State| Item {
            name: names::corner(value, cx),
            picture: picture_of(value, state),
            is_chosen: false,
            has_line: false,
            disabled: false,
        };
        Choices {
            name,
            read: Rc::new(move |cx| {
                let state = its.read(cx);
                let now = of_four(state, leaf, i);
                Reading {
                    name: names::corner(&now, cx),
                    picture: picture_of(&now, state),
                    pale: false,
                    disabled: state.is_locked(),
                }
            }),
            items: Rc::new(move |cx| {
                let state = list.read(cx);
                let now = of_four(state, leaf, i);
                let all = CORNERS.iter().map(|(name, _)| Value::text(*name));
                let all = all.map(|value| Item {
                    is_chosen: value == now,
                    ..named(cx, &value, state)
                });
                let custom = Item {
                    name: t(W::Custom, cx),
                    picture: None,
                    is_chosen: false,
                    has_line: true,
                    disabled: false,
                };
                all.chain([custom]).collect()
            }),
            choose: Rc::new(move |at, _, cx| {
                let Some((name, _)) = CORNERS.get(at) else {
                    return state.update(cx, |state, cx| {
                        state.corner = i;
                        state.open_advanced(leaf, cx);
                    });
                };
                set_one(&state, leaf, i, Value::text(*name), Gesture::Once, cx);
            }),
        }
    }

    fn entry(state: Entity<State>, i: usize, name: Read<SharedString>) -> Entry {
        use crate::controls::number::{Number, Reading, entry};
        let leaf = Leaf::of("radius");
        let its = state.clone();
        entry(&Number {
            name,
            range: RADIUS,
            read: Rc::new(move |cx| {
                let state = its.read(cx);
                let value = match of_four(state, leaf, i) {
                    Value::Number(n) => vec![n],
                    _ => vec![],
                };
                Reading {
                    values: value,
                    pale: false,
                    disabled: state.is_locked(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                set_one(&state, leaf, i, Value::Number(value), gesture, cx);
            }),
        })
    }

    fn draw_cell(&self, i: usize, cx: &App) -> impl IntoElement + use<> {
        let cell = &self.cells[i];
        let wrong = cell.field.read(cx).wrong();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme(cx).dim)
                    .child(t(cell.name, cx)),
            )
            .child(cell.menu.clone())
            .child(cell.field.clone())
            .children(wrong.map(|text| crate::controls::wrong(text, cx)))
    }
}

impl Control for Four {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = row.state.clone();
        Self {
            row,
            focus: cx.focus_handle(),
            cells: (0..4).map(|i| Self::cell(&state, i, window, cx)).collect(),
        }
    }
}

impl Render for Four {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_on = self.is_on(cx);
        let state = self.row.state.clone();
        let is_locked = self.row.is_locked(cx);
        let (name, card) = (t(self.row.name, cx), theme(cx).card);
        let fields: Vec<_> = self.cells.iter().map(|cell| cell.field.clone()).collect();
        let switch = switch(name, is_on, false, card, &self.focus, window, cx)
            .disabled(is_locked)
            .when(is_locked, |all| all.opacity(0.45))
            .on_change(move |on, _, window, cx| {
                finish_typing(cx);
                if !on {
                    for field in &fields {
                        field.update(cx, |field, cx| field.reset(window, cx));
                    }
                }
                state.update(cx, |state, cx| {
                    let op = state.model().four(state.scope(), on, state.desk());
                    let _ = state.change(op, Gesture::Once, cx);
                });
            });
        let cells = is_on.then(|| {
            // As they are at a window: the left ones on the left.
            let line = |pair: [usize; 2]| {
                let cells = pair.map(|i| self.draw_cell(i, cx));
                div().flex().gap(px(10.)).children(cells)
            };
            let all = [[0, 1], [3, 2]].map(line);
            let below = div().flex().flex_col().gap(px(10.)).mt(px(8.));
            below.children(all).into_any_element()
        });
        let parts = Parts {
            beside: Some(switch.into_any_element()),
            below: cells,
            ..Default::default()
        };
        self.row.draw(parts, &self.focus, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sharper_corner_than_that_of_windows_leaves_a_gap() {
        let gap = |radius, n, border| has_gap([radius; 4], [n; 4].map(Corner::Power), border);
        assert!(!gap(8., 2., 1.));
        assert!(!gap(13., 2.618, 1.));
        assert!(gap(5., 2., 1.));
        assert!(gap(20., f32::INFINITY, 1.));
        assert!(!gap(20., f32::INFINITY, 3.));
        assert!(!gap(20., 0., 1.));
        let mut one = [2.; 4].map(Corner::Power);
        one[2] = Corner::Power(f32::INFINITY);
        assert!(has_gap([12.; 4], one, 0.));
    }

    #[test]
    fn corners_have_a_number_unless_they_are_drawn() {
        assert_eq!(power(&Value::text("squircle")), Some(4.));
        assert_eq!(power(&Value::Number(2.6)), Some(2.6));
        assert_eq!(power(&Value::text("M0,1 L1,0")), None);
    }
}
