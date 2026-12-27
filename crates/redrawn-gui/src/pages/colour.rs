//! What becomes of the colours of windows.
use super::{Card, Maker};
use crate::controls::choice::{Named, Picture};
use crate::controls::file::Kind as FileKind;
use crate::controls::number::Range;
use crate::model::{Leaf, Value, look_of};
use crate::picture;
use crate::state::State;
use crate::words::W;
use gpui::IntoElement as _;
use std::rc::Rc;

const TINTS: [&str; 5] = ["", "warm", "dim", "invert", "gray"];

// Phase 8: `advanced` with amounts and a mixture goes below this, and `Named::custom` leads to it.
pub fn cards(make: &mut Maker) -> Vec<Card> {
    let saturation = make.row("saturation", W::Saturation);
    let tint = make.row("shader", W::Tint);
    let tints = Named::new(TINTS.into()).pictured(picture_of);
    vec![vec![
        make.slide(saturation, Range::new(0., 1., 0.01)),
        make.file_choice(tint, FileKind::Tint, tints),
    ]]
}

/// None for a file, whose colours only the graphics card knows.
fn picture_of(value: &Value, _: &State) -> Option<Picture> {
    let look = look_of(Leaf::of("shader"), value)?;
    let colours = look.shader.is_none().then_some(look.mixture)?;
    Some(Rc::new(move |_| picture::tint(colours).into_any_element()))
}
