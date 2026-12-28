//! What shows through windows, and how.
use super::{Card, Maker};
use crate::controls::number::Range;
use crate::model::Value;
use crate::words::W;

const PART: Range = Range::new(0., 1., 0.01);
const BLUR: Range = Range::new(0., 100., 1.).slides_to(60.);
const TWICE: Range = Range::new(0., 2., 0.05);

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let opacity = make.row("opacity", W::Opacity);
    let blur = make.row("blur", W::Blur);
    let saturation = make.row("blur_saturation", W::BlurSaturation);
    let xray = make.row("xray", W::ShowsThrough);
    let through = [(true, W::OnlyWallpaper), (false, W::WindowsToo)];
    let through = through.map(|(on, name)| (Value::Bool(on), name));
    vec![
        vec![make.slide(opacity, PART)],
        vec![make.slide(blur, BLUR), make.slide(saturation, TWICE)],
        vec![make.segments(xray, through.into())],
    ]
}
