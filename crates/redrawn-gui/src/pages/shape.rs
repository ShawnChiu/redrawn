//! The shape of windows: corners, border and shadow.
use super::{Card, Maker, Setting};
use crate::controls::Read;
use crate::controls::choice::{Choices, Item, Menu, Named, Picture, Reading};
use crate::controls::colour::Colours;
use crate::controls::drawing::{self, Drawing, Subject};
use crate::controls::few::{Now, few};
use crate::controls::field::finish_typing;
use crate::controls::number::{self, How, Number, Range, Slide};
use crate::controls::row::{Control, Note, Parts, Row, Side};
use crate::controls::switch::Toggle;
use crate::line::Kind;
use crate::model::{Gesture, Leaf, Value};
use crate::names;
use crate::picture;
use crate::state::State;
use crate::words::{W, say, t};
use gpui::{App, AppContext as _, Context, Entity, IntoElement, ParentElement as _};
use gpui::{Render, SharedString, Styled as _, Window, div, px};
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

/// The same as they are read at a window, line by line.
const AS_SEEN: [usize; 4] = [0, 1, 3, 2];

pub fn cards(make: &mut Maker) -> Vec<Card> {
    vec![
        make.card(
            "corner",
            W::Corner,
            |make| {
                let corner = make.row("corner", W::Corner).note(own_corner);
                make.choice(corner, corners)
            },
            |make| {
                let squareness = make.row("corner", W::Squareness).second();
                let how = How {
                    read: power,
                    write: Value::Number,
                };
                let ends = Some([W::Inward, W::Squarer]);
                let own = make.row("corner", W::OwnCorner).second();
                let mut all = vec![make.slide_with(squareness, SQUARENESS, how, ends)];
                all.extend(AS_SEEN.map(|i| one_corner(make, i)));
                all.push(make.make::<Drawn>(own));
                all
            },
        ),
        make.card(
            "radius",
            W::Radius,
            |make| {
                let radius = make.row("radius", W::Radius);
                make.slide(radius, RADIUS)
            },
            |make| AS_SEEN.map(|i| one_radius(make, i)).into(),
        ),
        make.card(
            "border",
            W::Border,
            |make| {
                let border = make.row("border", W::Border);
                make.slide(border, BORDER)
            },
            |make| {
                let color = make.row("border_color", W::BorderColour);
                vec![make.make::<Colours>(color)]
            },
        ),
        make.card(
            "shadow",
            W::Shadow,
            |make| {
                let shadow = make.row("shadow", W::Shadow);
                make.make::<Toggle>(shadow)
            },
            |make| {
                let opacity = make.row("shadow_opacity", W::ShadowOpacity);
                let size = make.row("shadow_size", W::ShadowSize);
                let down = make.row("shadow_y", W::ShadowY);
                [(opacity, PART), (size, SOFTNESS), (down, DOWN)]
                    .map(|(row, range)| make.slide_disabled_when(row, range, has_no_shadow))
                    .into()
            },
        ),
    ]
}

fn has_no_shadow(state: &Entity<State>, cx: &App) -> bool {
    let shown = state.read(cx).shown(Leaf::of("shadow"));
    *shown.value() == Value::Bool(false)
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

fn own_corner(state: &Entity<State>, cx: &App) -> Option<Note> {
    let leaf = Leaf::of("corner");
    let shown = state.read(cx).shown(leaf);
    let has_number = |value: &Value| match value {
        Value::List(all) => all.iter().any(|one| power(one).is_some()),
        one => power(one).is_some(),
    };
    let is_drawn = !has_number(shown.value());
    is_drawn.then_some(Note {
        text: None,
        act: Some((W::EditCorner, leaf)),
    })
}

/// The corner that the user draws: all four at once, or one of them.
struct Drawn {
    row: Row,
    drawing: Entity<Drawing>,
    /// Whether it is for all of them or for one.
    which: Entity<Menu>,
}

impl Drawn {
    fn subject(row: &Row) -> Subject {
        let (its, state, leaf, name) = (row.clone(), row.state.clone(), row.leaf, row.name);
        Subject {
            kind: Kind::Corner,
            name: Rc::new(move |cx| t(name, cx)),
            read: Rc::new(move |cx| {
                let state = its.state.read(cx);
                let i = drawn(state, leaf).unwrap_or(0);
                drawing::Reading {
                    value: Some(of_four(state, leaf, i)),
                    disabled: its.is_locked(cx),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    // It stays with that one, also if it makes them the same for a moment.
                    state.corner = drawn(state, leaf);
                    let value = match state.corner {
                        Some(i) => with_one(state, leaf, i, value),
                        None => value,
                    };
                    state.set(leaf, value, gesture, cx)
                })
            }),
        }
    }
}

/// Which one is drawn, unless it is all of them. If they differ, it is always one.
fn drawn(state: &State, leaf: Leaf) -> Option<usize> {
    match state.shown(leaf).value() {
        Value::List(_) => Some(state.corner.unwrap_or(0)),
        _ => state.corner,
    }
}

impl Control for Drawn {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subject = Self::subject(&row);
        let drawing = cx.new(|cx| Drawing::new(&row.state, subject, &row.page, window, cx));
        let (read, state, leaf) = (row.state.clone(), row.state.clone(), row.leaf);
        let now = move |cx: &App| {
            let state = read.read(cx);
            let place = |one| AS_SEEN.iter().position(|i| *i == one).map(|at| at + 1);
            Now {
                at: drawn(state, leaf).map_or(Some(0), place),
                is_locked: state.is_locked(),
            }
        };
        let [a, b, c, d] = AS_SEEN.map(|i| SIDES[i]);
        let words = [W::AllCorners, a, b, c, d];
        let which = few(W::WhichCorner, &words, now, move |at, _, cx| {
            finish_typing(cx);
            state.update(cx, |state, cx| {
                let before = drawn(state, leaf);
                state.corner = at.checked_sub(1).map(|at| AS_SEEN[at]);
                // From now on all are as the one that was drawn.
                if let (None, Some(i), Value::List(all)) =
                    (state.corner, before, state.shown(leaf).value().clone())
                {
                    let _ = state.set(leaf, all[i].clone(), Gesture::Once, cx);
                }
                cx.notify();
            });
        });
        Self {
            row,
            drawing,
            which: cx.new(|cx| Menu::new(which, window, cx)),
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
        let parts = Parts {
            beside: Some(Side::Menu(self.which.clone().into_any_element())),
            below: Some(
                div()
                    .pt(px(4.))
                    .child(self.drawing.clone())
                    .into_any_element(),
            ),
            ..Default::default()
        };
        self.row.draw(parts, &self.which.read(cx).focus, cx)
    }
}

/// The value of one corner, clockwise from the upper left one.
fn of_four(state: &State, leaf: Leaf, i: usize) -> Value {
    all_four(state, leaf)[i].clone()
}

fn all_four(state: &State, leaf: Leaf) -> Vec<Value> {
    match state.shown(leaf).value() {
        Value::List(all) if all.len() == 4 => all.clone(),
        one => vec![one.clone(); 4],
    }
}

/// All four with another value for one of them. If that makes them the same, the file needs only one.
fn with_one(state: &State, leaf: Leaf, i: usize, value: Value) -> Value {
    let mut all = all_four(state, leaf);
    all[i] = value;
    match all.iter().all(|one| *one == all[0]) {
        true => all.swap_remove(0),
        false => Value::List(all),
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
        let value = with_one(state, leaf, i, value);
        let _ = state.set(leaf, value, gesture, cx);
    });
}

/// For screen readers, which do not see what it is below.
fn of_side(i: usize, what: W) -> Read<SharedString> {
    Rc::new(move |cx| {
        let (first, second) = (t(SIDES[i], cx), t(what, cx));
        say(W::Part, &[("first", &first), ("second", &second)], cx)
    })
}

fn one_corner(make: &mut Maker, i: usize) -> Setting {
    let row = make.row("corner", SIDES[i]).second();
    make.choice(row, |row| corner_choices(row.state.clone(), i))
}

fn one_radius(make: &mut Maker, i: usize) -> Setting {
    let row = make.row("radius", SIDES[i]).second();
    let number = radius_number(row.state.clone(), i);
    make.item(row.leaf, |window, cx| Slide::of(row, number, window, cx))
}

fn corner_choices(state: Entity<State>, i: usize) -> Choices {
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
        name: of_side(i, W::Corner),
        read: Rc::new(move |cx| {
            let state = its.read(cx);
            let now = of_four(state, leaf, i);
            Reading {
                name: names::corner(&now, cx),
                picture: picture_of(&now, state),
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
                    state.go_on(leaf, cx);
                    state.corner = Some(i);
                });
            };
            set_one(&state, leaf, i, Value::text(*name), Gesture::Once, cx);
        }),
    }
}

fn radius_number(state: Entity<State>, i: usize) -> Number {
    let leaf = Leaf::of("radius");
    let its = state.clone();
    Number {
        name: of_side(i, W::Radius),
        range: RADIUS,
        read: Rc::new(move |cx| {
            let state = its.read(cx);
            let values = match of_four(state, leaf, i) {
                Value::Number(n) => vec![n],
                _ => vec![],
            };
            number::Reading {
                values,
                disabled: state.is_locked(),
            }
        }),
        write: Rc::new(move |value, gesture, cx| {
            set_one(&state, leaf, i, Value::Number(value), gesture, cx);
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_have_a_number_unless_they_are_drawn() {
        assert_eq!(power(&Value::text("squircle")), Some(4.));
        assert_eq!(power(&Value::Number(2.6)), Some(2.6));
        assert_eq!(power(&Value::text("M0,1 L1,0")), None);
    }
}
