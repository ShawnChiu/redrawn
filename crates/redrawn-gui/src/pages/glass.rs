//! What shows through windows, and how.
use super::{Card, Maker};
use crate::controls::number::Range;
use crate::controls::row::Note;
use crate::model::{Leaf, Value};
use crate::state::State;
use crate::words::W;
use gpui::{App, Entity};

const PART: Range = Range::new(0., 1., 0.01);
const BLUR: Range = Range::new(0., 100., 1.).slides_to(60.);
const TWICE: Range = Range::new(0., 2., 0.05);

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let opacity = make.row("opacity", W::Opacity).note(solid);
    let blur = make.row("blur", W::Blur);
    let saturation = make.row("blur_saturation", W::BlurSaturation);
    let xray = make.row("xray", W::ShowsThrough).note(cost);
    let through = [(true, W::OnlyWallpaper), (false, W::WindowsToo)];
    let through = through.map(|(on, name)| (Value::Bool(on), name));
    vec![
        vec![make.slide(opacity, PART)],
        vec![make.slide(blur, BLUR), make.slide(saturation, TWICE)],
        vec![make.segments(xray, through.into())],
    ]
}

fn solid(state: &Entity<State>, cx: &App) -> Option<Note> {
    let shown = state.read(cx).shown(Leaf::of("opacity"));
    let is_solid = shown.values() == [&Value::Number(1.)];
    is_solid.then_some(Note {
        text: Some(W::Solid),
        act: None,
    })
}

fn cost(state: &Entity<State>, cx: &App) -> Option<Note> {
    let shown = state.read(cx).shown(Leaf::of("xray"));
    let has_more = shown.values().contains(&&Value::Bool(false));
    has_more.then_some(Note {
        text: Some(W::Cost),
        act: None,
    })
}
