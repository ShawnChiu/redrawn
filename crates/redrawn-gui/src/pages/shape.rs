//! The shape of windows: corners, border and shadow.
use super::{Card, Maker};
use crate::controls::choice::{Choice, Choices, Item, Menu, Picture, Reading};
use crate::controls::colour::Colours;
use crate::controls::field::{self, Entry, Field, Kind};
use crate::controls::number::{How, Range};
use crate::controls::row::{Control, Note, Parts, Row};
use crate::controls::switch::{Toggle, switch};
use crate::controls::{Read, Reveal};
use crate::model::{Gesture, Leaf, Op, Refused, Value};
use crate::names;
use crate::picture;
use crate::state::State;
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, say, t};
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement as _};
use gpui::{Render, SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px};
use gpui_base::input::{InputMode, TextareaMode};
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
    // Phase 8: drawing a corner by hand and reading one out of an SVG file go here, before the text.
    let path = make.row("corner", W::OwnCorner).second().note(|_, _| {
        Some(Note {
            text: W::OwnCornerMore,
            act: None,
        })
    });
    let four = make.row("radius", W::Four).second();
    let size = make.row("shadow_size", W::ShadowSize);
    let down = make.row("shadow_y", W::ShadowY);
    vec![
        vec![make.make::<Drawn>(path)],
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
fn picture_of(value: &Value, state: &State) -> Picture {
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
    Rc::new(move |color| picture::corner(corner.clone(), color).into_any_element())
}

fn corners(row: &Row) -> Choices {
    let (its, list) = (row.clone(), row.clone());
    let state = row.state.clone();
    let leaf = row.leaf;
    let names = || CORNERS.iter().map(|(name, _)| Value::text(*name));
    Choices {
        name: Choice::name(row),
        read: Rc::new(move |cx| {
            let shown = its.shown(cx);
            let (name, picture) = match shown.values()[..] {
                [one] => {
                    let picture = picture_of(one, its.state.read(cx));
                    (names::corner(one, cx), Some(picture))
                }
                _ => (t(W::Several, cx), None),
            };
            Reading {
                name,
                picture,
                pale: shown.own.is_none(),
                disabled: its.is_locked(cx),
            }
        }),
        items: Rc::new(move |cx| {
            let shown = list.shown(cx);
            let now = match shown.values()[..] {
                [one] => Some(one),
                _ => None,
            };
            // What has no name comes first, so that it can be kept.
            let other = now.filter(|now| !names().any(|name| name == **now));
            let named = other.cloned().into_iter().chain(names()).map(|value| Item {
                name: names::corner(&value, cx),
                picture: Some(picture_of(&value, list.state.read(cx))),
                is_chosen: now == Some(&value),
                has_line: false,
            });
            let custom = Item {
                name: t(W::Custom, cx),
                picture: None,
                is_chosen: false,
                has_line: true,
            };
            named.chain([custom]).collect()
        }),
        choose: Rc::new(move |i, _, cx| {
            state.update(cx, |state, cx| {
                let shown = state.shown(leaf);
                let other = match shown.values()[..] {
                    [one] => !names().any(|name| name == *one),
                    _ => false,
                };
                let Some(at) = i.checked_sub(other as usize) else {
                    return;
                };
                match names().nth(at) {
                    Some(name) => {
                        let _ = state.set(leaf, name, Gesture::Once, cx);
                    }
                    None => state.open_advanced(leaf, cx),
                }
            });
        }),
    }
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
        text: W::Gap,
        act: Some((
            W::HideGap,
            Rc::new(move |_| Op::Set(scope, Leaf::of("border"), Value::Number(3.))),
        )),
    })
}

fn no_number(state: &Entity<State>, cx: &App) -> Option<Note> {
    let shown = state.read(cx).shown(Leaf::of("corner"));
    let has_number = |value: &Value| match value {
        Value::List(all) => all.iter().any(|one| power(one).is_some()),
        one => power(one).is_some(),
    };
    let is_drawn = !shown.values().into_iter().any(has_number);
    is_drawn.then_some(Note {
        text: W::DrawnHasNone,
        act: None,
    })
}

/// The corner that the user has drawn, as text.
struct Drawn {
    row: Row,
    field: Entity<Field<TextareaMode>>,
    reveal: Reveal,
}

impl Control for Drawn {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (its, state, leaf, name) = (row.clone(), row.state.clone(), row.leaf, row.name);
        let entry = Entry {
            name: Rc::new(move |cx| t(name, cx)),
            kind: Kind::Code,
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let text = match shown.values()[..] {
                    [value @ Value::Text(path)] if power(value).is_none() => path.clone(),
                    _ => String::new(),
                };
                field::Reading {
                    text,
                    hint: "M0,1 C0,0.3 0.3,0 1,0".into(),
                    pale: shown.own.is_none(),
                    disabled: its.is_locked(cx),
                }
            }),
            write: Rc::new(move |text, gesture, cx| {
                let value = Value::text(text);
                // A name is right in the file, but there is a menu for it.
                let is_path = power(&value).is_none();
                let done = state.update(cx, |state, cx| {
                    is_path.then(|| state.set(leaf, value, gesture, cx))
                });
                match done {
                    Some(Ok(()) | Err(Refused::Broken)) => Ok(()),
                    _ => Err(t(W::NoCorner, cx)),
                }
            }),
            step: None,
        };
        let state = row.state.clone();
        let field = cx.new(|cx| Field::new(&state, entry, window, cx));
        Self {
            row,
            field,
            reveal: Reveal::default(),
        }
    }
}

impl Render for Drawn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.field.read(cx);
        let (focus, wrong) = (field.focus(cx), field.wrong());
        let state = self.row.state.read(cx);
        // The menu of the corners has sent the user here.
        let is_wanted = state.is_wanted(self.row.leaf);
        if is_wanted {
            self.reveal.ask();
            let (state, focus) = (self.row.state.clone(), focus.clone());
            window.defer(cx, move |window, cx| {
                state.update(cx, |state, _| state.wanted = None);
                focus.focus(window, cx);
            });
        }
        let page = &self.row.page;
        let below = div()
            .relative()
            .child(self.field.clone())
            .child(self.reveal.draw(page));
        let parts = Parts {
            below: Some(below.into_any_element()),
            wrong,
            ..Default::default()
        };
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
        let name = [W::UpperLeft, W::UpperRight, W::LowerRight, W::LowerLeft][i];
        let called = |what: W| -> Read<SharedString> {
            Rc::new(move |cx| say(W::Part, &[&t(name, cx), &t(what, cx)], cx))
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
            picture: Some(picture_of(value, state)),
            is_chosen: false,
            has_line: false,
        };
        Choices {
            name,
            read: Rc::new(move |cx| {
                let state = its.read(cx);
                let now = of_four(state, leaf, i);
                Reading {
                    name: names::corner(&now, cx),
                    picture: Some(picture_of(&now, state)),
                    pale: false,
                    disabled: state.is_locked(),
                }
            }),
            items: Rc::new(move |cx| {
                let state = list.read(cx);
                let now = of_four(state, leaf, i);
                let all = CORNERS.iter().map(|(name, _)| Value::text(*name));
                all.map(|value| Item {
                    is_chosen: value == now,
                    ..named(cx, &value, state)
                })
                .collect()
            }),
            choose: Rc::new(move |at, _, cx| {
                let value = Value::text(CORNERS[at].0);
                set_one(&state, leaf, i, value, Gesture::Once, cx);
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
        let switch = switch(name, is_on, false, card, &self.focus, window, cx)
            .disabled(is_locked)
            .when(is_locked, |all| all.opacity(0.45))
            .on_change(move |on, _, _, cx| {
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
