//! What shows through windows, and how.
use super::{Card, Maker};
use crate::controls::few;
use crate::controls::number::Range;
use crate::model::Value;
use crate::words::W;

const PART: Range = Range::new(0., 1., 0.01);
const BLUR: Range = Range::new(0., 100., 1.).slides_to(60.);
const TWICE: Range = Range::new(0., 2., 0.05);

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let through = [(true, W::OnlyWallpaper), (false, W::WindowsToo)];
    let through = through.map(|(on, name)| (Value::Bool(on), name));
    vec![
        make.single(|make| {
            let opacity = make.row("opacity", W::Opacity);
            make.slide(opacity, PART)
        }),
        make.single(|make| {
            let xray = make.row("xray", W::ShowsThrough);
            make.choice(xray, |row| few::values(row, &through))
        }),
        make.card(
            "blur",
            W::Blur,
            |make| {
                let blur = make.row("blur", W::Blur);
                make.slide(blur, BLUR)
            },
            |make| {
                let saturation = make.row("blur_saturation", W::BlurSaturation);
                vec![make.slide(saturation, TWICE)]
            },
        ),
    ]
}
