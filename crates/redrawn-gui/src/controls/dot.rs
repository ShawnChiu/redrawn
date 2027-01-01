//! Dots in the middle of something: those of a switch, a radio button and a slider.
use crate::theme::halo;
use gpui::{App, BorderStyle, Bounds, Hsla, IntoElement, Pixels, Styled as _, Window, canvas};
use gpui::{PaintQuad, point, px, quad, size};

/// How far a dot is from both ends of `room`, and how large it is. In whole pixels of the screen, and as many on one side
/// as on the other: where the edges are rounded one by one, a dot can be a pixel off.
fn middle(room: Pixels, wanted: Pixels, window: &Window) -> (Pixels, Pixels) {
    let scale = window.scale_factor();
    let [room, wanted] = [room, wanted].map(|it| f32::from(it) * scale);
    let (room, mut large) = (room.round(), wanted.round());
    if (room - large) % 2. != 0. {
        large += if wanted > large { 1. } else { -1. };
    }
    (px((room - large) / 2. / scale), px(large / scale))
}

fn dip(it: f32, window: &Window) -> Pixels {
    window.rem_size() * (it / 16.)
}

fn round(bounds: Bounds<Pixels>, fill: Hsla, width: Pixels, line: Hsla) -> PaintQuad {
    let half = bounds.size.height / 2.;
    quad(bounds, half, fill, width, line, BorderStyle::default())
}

/// What is round at its ends, has a line around it and a dot in it. It fills what it is put into.
pub struct Track {
    pub fill: Hsla,
    pub line: Hsla,
    pub dot: Hsla,
    /// How wide and how high the dot is, in DIP.
    pub large: [f32; 2],
    /// How far it is on its way from the left end to the right one.
    pub at: f32,
}

impl Track {
    pub fn draw(self) -> impl IntoElement {
        let paint = move |all, _, window: &mut Window, _: &mut App| {
            let all = window.pixel_snap_bounds(all);
            window.paint_quad(round(all, self.fill, px(1.), self.line));
            let [wide, high] = self.large;
            let (away, high) = middle(all.size.height, dip(high, window), window);
            // What is wider only than high is so to the middle.
            let scale = window.scale_factor();
            let more = (dip(wide - self.large[1], window) * scale).round() / scale;
            let wide = high + more;
            let way = all.size.width - away * 2. - wide;
            let at = all.origin + point(away + way * self.at, away);
            let dot = Bounds::new(at, size(wide, high));
            window.paint_quad(round(dot, self.dot, px(0.), self.dot));
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}

/// On the rail of a slider, which it is put into.
pub struct Knob {
    pub fill: Hsla,
    /// Around that.
    pub knob: Hsla,
    pub rim: Hsla,
    /// How large it is, and how large what is in it, in DIP.
    pub large: f32,
    pub dot: f32,
    /// How far along the rail its middle is.
    pub at: f32,
}

impl Knob {
    pub fn draw(self) -> impl IntoElement {
        let paint = move |rail, _, window: &mut Window, _: &mut App| {
            let rail: Bounds<Pixels> = window.pixel_snap_bounds(rail);
            let (away, large) = middle(rail.size.height, dip(self.large, window), window);
            let at = point(rail.size.width * self.at - large / 2., away);
            let all = Bounds::new(rail.origin + at, size(large, large));
            window.paint_drop_shadows(all, (large / 2.).into(), &[halo(self.rim, 1.)]);
            window.paint_quad(round(all, self.knob, px(0.), self.knob));
            let (away, large) = middle(all.size.height, dip(self.dot, window), window);
            let dot = Bounds::new(all.origin + point(away, away), size(large, large));
            window.paint_quad(round(dot, self.fill, px(0.), self.fill));
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}
