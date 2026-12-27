//! How windows open, close, move and change their size, and how they go from one look to another.
use super::{Card, Maker};
use crate::controls::choice::{Menu, Named, Picture};
use crate::controls::field::finish_typing;
use crate::controls::icon_button;
use crate::controls::number::Range;
use crate::controls::row::{Control, Note, Parts, Row};
use crate::model::{Leaf, Value, look_of};
use crate::picture::{self, Icon};
use crate::state::State;
use crate::theme::theme;
use crate::words::{W, say, t};
use gpui::{App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement};
use gpui::{ParentElement as _, Render, Styled as _, Window, div};
use gpui::{prelude::FluentBuilder as _, px};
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

// Phase 8: `advanced` with curves, files and the times of each goes below this, and `Named::custom` leads to it.
pub fn cards(make: &mut Maker) -> Vec<Card> {
    let time = make.row("animation", W::Time).note(spring);
    let curve = make.row("curve", W::Pace);
    let curves = Named::new(CURVES.into()).pictured(picture_of);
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
