//! The look that program windows are drawn with. All of the built-in numbers are here and nowhere else.

use crate::curve::Curve;
use crate::mixture::Mixture;
use crate::settings::Choice;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// What a corner is cut along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    /// The n of a superellipse |x|^n + |y|^n = 1. 2 is a circle, and more is squarer up to a right angle, which is
    /// infinite; 1 is a straight cut, and less goes inwards.
    Power(f32),
    /// Points of any other curve in the upper left corner, from the upright side of the window to the level one and in
    /// parts of the radius. They are kept for good, as looks are.
    Drawn(&'static [[f32; 2]]),
    /// On the way from one to another when any of them is drawn: how much there is of which line.
    Between([(Line, f32); LINES]),
}

/// What a corner on the way is mixed from. Both are as in `Corner`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Line {
    Power(f32),
    Drawn(&'static [[f32; 2]]),
}

/// It takes one more for each time that a corner turns to another new shape before it has arrived at the last one.
const LINES: usize = 4;
/// In the place of a line that is not needed.
const NONE: (Line, f32) = (Line::Power(0.0), 0.0);

/// How it is shown that a window changes in one way.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub style: Style,
    /// How long that takes, in seconds, if the curve does not say so.
    pub time: f32,
    pub curve: Curve,
}

/// The ways in which a window can change that it is seen going through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Open,
    Close,
    /// To another place, in the size that it has.
    Move,
    Resize,
    /// Gets the focus, or loses it.
    Focus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Style {
    /// Not at all: it is as it will be at once.
    None,
    BuiltIn,
    /// An HLSL file draws it.
    Own(PathBuf),
}

impl Change {
    /// In seconds. 0 if there is nothing to be seen on the way.
    pub fn time(&self) -> f32 {
        if self.style == Style::None || self.time == 0.0 {
            return 0.0;
        }
        self.curve.time.unwrap_or(self.time)
    }

    /// How much of it is done after so many seconds.
    pub fn done(&self, after: f32) -> f32 {
        self.curve.at(self.part(after))
    }

    /// The same for how much can be seen of something.
    pub fn faded(&self, after: f32) -> f32 {
        self.curve.faded(self.part(after))
    }

    /// How much is left after that of what may only become less.
    pub fn left(&self, after: f32) -> f32 {
        self.curve.left(self.part(after))
    }

    fn part(&self, after: f32) -> f32 {
        let time = self.time();
        if after < time { after / time } else { 1.0 }
    }
}

/// What a window is like when it begins to open, or has closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Far {
    /// As a part of its size.
    pub size: f32,
    /// How far from its place it is, to the right and down.
    pub away: [f32; 2],
    pub opacity: f32,
}

/// Lengths are in DIPs.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// As DWM draws it, with nothing of all this.
    pub plain: bool,
    /// How far from each corner its curve begins, clockwise from the upper left one, and what curve that is.
    pub radius: [f32; 4],
    pub corner: [Corner; 4],
    /// How wide the border is. Rounded to whole pixels, and at least one, but for 0: then nothing is drawn in its place. See
    /// also `State::border_color`.
    pub border: f32,
    /// Its colours at the top and at the bottom, with an even change in between.
    pub border_color: [Color; 2],
    /// Of a blurred copy of the window's shape in black, lying below all but the picture: the standard deviation of its
    /// blur, how far down it is, and how dark.
    pub shadow: bool,
    pub shadow_size: f32,
    pub shadow_y: f32,
    pub shadow_opacity: f32,
    /// How much colour the picture of the window keeps, from 0 to 1.
    pub saturation: f32,
    /// How that changes with the focus, and the border and the shadow with it.
    pub focus: Change,
    pub open: Change,
    pub opening: Far,
    pub close: Change,
    pub closing: Far,
    /// To another place, and to another size, wherever that is.
    pub shift: Change,
    pub resize: Change,
    /// Whether its contents are stretched along with a window whose size changes. If not, they keep their own size, and
    /// the sides of the window go over them.
    pub stretch: bool,
    /// Whether the old ones are seen until there are new ones.
    pub snapshot: bool,
    /// How opaque DWM's picture of the window is drawn, so that what lies behind it shows through.
    pub opacity: f32,
    /// Whether only the wallpaper shows through, as if there were no windows in between.
    pub xray: bool,
    /// The standard deviation of the blur of what lies behind.
    pub blur: f32,
    /// How strong its colours are. 1 leaves them as they are.
    pub blur_saturation: f32,
    /// An HLSL file that the picture of the window goes through.
    pub shader: Option<PathBuf>,
    /// What becomes of its colours without one. Only one of both changes anything.
    pub mixture: Mixture,
}

/// No number is ever NaN.
impl Eq for Look {}

/// There are only a few of them, so all may have the same hash.
impl Hash for Look {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

impl Look {
    pub fn numbers(&self) -> Numbers {
        let much = |is_there: bool| is_there as u8 as f32;
        let color = |color: Color| {
            let opacity = color[3] as f32 / 255.0;
            let [r, g, b, _] = color.map(|v| v as f32 / 255.0 * opacity);
            [r, g, b, opacity]
        };
        Numbers {
            radius: self.radius,
            corner: self.corner,
            border: self.border,
            border_color: self.border_color.map(color),
            shadow: much(self.shadow),
            shadow_size: self.shadow_size,
            shadow_y: self.shadow_y,
            shadow_opacity: self.shadow_opacity,
            opacity: self.opacity,
            xray: much(self.xray),
            blur: self.blur,
            blur_saturation: self.blur_saturation,
            saturation: self.saturation,
            shader: self.mixture,
        }
    }

    pub fn change(&self, act: Act) -> &Change {
        match act {
            Act::Open => &self.open,
            Act::Close => &self.close,
            Act::Move => &self.shift,
            Act::Resize => &self.resize,
            Act::Focus => &self.focus,
        }
    }

    /// All of them, for what is to be the same for each.
    pub fn changes(&mut self) -> [&mut Change; 5] {
        [
            &mut self.open,
            &mut self.close,
            &mut self.shift,
            &mut self.resize,
            &mut self.focus,
        ]
    }

    /// The files that what the program paints goes through: at any time, and unless the window is active.
    pub fn shaders(&self) -> [Option<&Path>; 2] {
        let focus = match &self.focus.style {
            Style::Own(file) => Some(file.as_path()),
            _ => None,
        };
        [self.shader.as_deref(), focus]
    }

    /// By its name in the settings.
    pub fn named(&mut self, name: &str) -> &mut Change {
        match name {
            "open" => &mut self.open,
            "close" => &mut self.close,
            "move" => &mut self.shift,
            "resize" => &mut self.resize,
            _ => &mut self.focus,
        }
    }

    /// Whether a window is seen anywhere else than where it is, or when it is not there.
    pub fn moves(&self) -> bool {
        let all = [Act::Open, Act::Close, Act::Move, Act::Resize];
        all.iter().any(|act| self.change(*act).time() > 0.0)
    }

    /// Whether the last picture of a window is needed when it goes, changes its size, or is drawn by a file.
    pub fn needs_pictures(&self) -> bool {
        let takes_time = |act| self.change(act).time() > 0.0;
        let is_own = matches!(self.shift.style, Style::Own(_));
        takes_time(Act::Close)
            || takes_time(Act::Resize) && self.snapshot
            || takes_time(Act::Move) && is_own
    }
}

/// All that is drawn of a look, as numbers, so that there is something in between any two of it. Lengths are in DIPs,
/// and whatever is not explained here is as in `Look`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub radius: [f32; 4],
    pub corner: [Corner; 4],
    pub border: f32,
    pub border_color: Colors,
    /// How much there is of the shadow, from 0 to 1.
    pub shadow: f32,
    pub shadow_size: f32,
    pub shadow_y: f32,
    pub shadow_opacity: f32,
    pub opacity: f32,
    /// How much of what shows through is only the wallpaper, from 0 to 1.
    pub xray: f32,
    pub blur: f32,
    pub blur_saturation: f32,
    pub saturation: f32,
    /// The mixture of the look. What a file does has no numbers.
    pub shader: Mixture,
}

impl Numbers {
    /// All that becomes of the colours of the window: that of `shader`, and then that of `saturation`.
    pub fn colours(&self) -> Mixture {
        self.shader.then(Mixture::saturation(self.saturation))
    }
}

/// One of the `Numbers`.
pub struct Setting {
    /// In a file.
    pub name: &'static str,
    /// Whether it goes there in steps.
    pub in_steps: bool,
    pub is_same: fn(&Numbers, &Numbers) -> bool,
    /// Sets the first one to what is between the others, so much of the way from the second to the third.
    pub go: fn(&mut Numbers, &Numbers, &Numbers, f32),
}

/// For what is in pictures that take long to make and are kept: only few of them are needed on the way.
const IN_STEPS: bool = true;
const EVENLY: bool = false;

macro_rules! setting {
    ($name:ident, $in_steps:expr) => {
        Setting {
            name: stringify!($name),
            in_steps: $in_steps,
            is_same: |a, b| a.$name == b.$name,
            go: |now, from, to, part| now.$name = from.$name.between(to.$name, part),
        }
    };
}

/// Everything that can be on its way from one look to another. How each kind of value goes is in `Between`.
pub const SETTINGS: &[Setting] = &[
    setting!(radius, IN_STEPS),
    setting!(corner, IN_STEPS),
    setting!(border, IN_STEPS),
    setting!(border_color, IN_STEPS),
    setting!(shadow, IN_STEPS),
    setting!(shadow_size, IN_STEPS),
    setting!(shadow_y, IN_STEPS),
    setting!(shadow_opacity, IN_STEPS),
    setting!(opacity, EVENLY),
    setting!(xray, EVENLY),
    setting!(blur, EVENLY),
    setting!(blur_saturation, EVENLY),
    setting!(saturation, EVENLY),
    setting!(shader, EVENLY),
];

/// What has something in between any two of it. From either side that is exactly the same, so that both can use one
/// picture.
trait Between: Copy + PartialEq {
    /// So much of the way to another one, from 0 to 1.
    fn between(self, to: Self, part: f32) -> Self;
}

impl Between for f32 {
    fn between(self, to: Self, part: f32) -> Self {
        self * (1.0 - part) + to * part
    }
}

impl<T: Between, const N: usize> Between for [T; N] {
    fn between(self, to: Self, part: f32) -> Self {
        std::array::from_fn(|i| match self[i] == to[i] {
            true => to[i],
            false => self[i].between(to[i], part),
        })
    }
}

impl Between for Mixture {
    fn between(self, to: Self, part: f32) -> Self {
        Mixture(self.0.between(to.0, part))
    }
}

impl Between for Corner {
    fn between(self, to: Self, part: f32) -> Self {
        match (self, to) {
            _ if part <= 0.0 => self,
            _ if part >= 1.0 => to,
            (Corner::Power(a), Corner::Power(b)) => {
                Corner::Power(exponent(diagonal(a).between(diagonal(b), part)))
            }
            _ => mixed(self.lines(1.0 - part).chain(to.lines(part))),
        }
    }
}

impl Corner {
    /// What it is mixed from, and how much there is of each if there is `all` of it.
    fn lines(self, all: f32) -> impl Iterator<Item = (Line, f32)> {
        let mut lines = [NONE; LINES];
        match self {
            Corner::Power(exponent) => lines[0] = (Line::Power(exponent), 1.0),
            Corner::Drawn(points) => lines[0] = (Line::Drawn(points), 1.0),
            Corner::Between(mixed) => lines = mixed,
        }
        let lines = lines.into_iter().filter(|(_, part)| *part > 0.0);
        lines.map(move |(line, part)| (line, part * all))
    }
}

/// Where a superellipse crosses the diagonal of its corner, from 0 at the innermost point to 1 at the outermost one.
fn diagonal(exponent: f32) -> f32 {
    if exponent < 1.0 {
        1.0 - 0.5f32.powf(exponent) // The mirror image, see `corner::curve`.
    } else {
        0.5f32.powf(1.0 / exponent)
    }
}

/// The one that crosses it there.
fn exponent(diagonal: f32) -> f32 {
    if diagonal < 0.5 {
        (1.0 / (1.0 - diagonal)).log2()
    } else {
        1.0 / (1.0 / diagonal).log2()
    }
}

/// Each line only once, and in an order that does not depend on which one was there first.
fn mixed(lines: impl Iterator<Item = (Line, f32)>) -> Corner {
    let mut all: Vec<(Line, f32)> = vec![];
    for (line, part) in lines {
        match all.iter_mut().find(|(other, _)| *other == line) {
            Some((_, all)) => *all += part,
            None => all.push((line, part)),
        }
    }
    while all.len() > LINES {
        // The one of which the least is seen makes room for the others.
        let least = (0..all.len()).min_by(|&a, &b| all[a].1.total_cmp(&all[b].1));
        let (_, part) = all.remove(least.expect("there are some"));
        all.iter_mut().for_each(|(_, all)| *all /= 1.0 - part);
    }
    all.sort_by(|a, b| a.partial_cmp(b).expect("no number is NaN"));
    all.resize(LINES, NONE);
    Corner::Between(std::array::from_fn(|i| all[i]))
}

/// Red, green, blue and opacity.
pub type Color = [u8; 4];
/// Those of a border at the top and at the bottom. Red, green and blue are already times the opacity, which comes last, and
/// all go from 0 to 1.
pub type Colors = [[f32; 4]; 2];

/// As long as nobody says otherwise.
pub const CHANGE: Change = Change {
    style: Style::BuiltIn,
    time: 0.25,
    curve: Curve::bezier([0.17, 0.0, 0.11, 1.0]),
};

/// Those with a name: `ZOOM` becomes smaller, `FADE` is only seen less, and `SLIDE` comes from below.
pub const ZOOM: Far = Far {
    size: 0.944272,
    away: [0.0; 2],
    opacity: 0.0,
};
pub const FADE: Far = Far { size: 1.0, ..ZOOM };
pub const SLIDE: Far = Far {
    away: [0.0, 60.0],
    ..FADE
};
/// For a file of the user's, which does all of it by itself.
pub const THERE: Far = Far {
    opacity: 1.0,
    ..FADE
};

/// Of a dark window that has the focus.
pub static LOOK: Look = Look {
    plain: false,
    radius: [13.0; 4],
    corner: [Corner::Power(2.618); 4],
    border: 1.0,
    border_color: [[255, 255, 255, 0x25], [255, 255, 255, 0x0e]],
    shadow: true,
    shadow_size: 11.3,
    shadow_y: 3.3,
    shadow_opacity: 0.62,
    saturation: 1.0,
    focus: CHANGE,
    open: CHANGE,
    opening: ZOOM,
    close: CHANGE,
    closing: ZOOM,
    shift: CHANGE,
    resize: CHANGE,
    stretch: false,
    snapshot: true,
    opacity: 0.92,
    xray: false,
    blur: 20.0,
    blur_saturation: 1.8,
    shader: None,
    mixture: Mixture::SAME,
};

/// In what the others differ from it, as in a file of settings.
pub const RULES: &str = r##"
[[rule]]
match = { focused = false }
saturation = 0.5
border_color = ["#ffffff17", "#ffffff05"]
shadow_size = 5.7
shadow_y = 1.7

[[rule]]
match = { dark = false }
opacity = 0.95
border_color = ["#00000033", "#0000001a"]

[[rule]]
match = { dark = false, focused = false }
border_color = ["#00000014", "#00000008"]
"##;

/// What a program window is like right now, as far as its look depends on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub look: &'static Look,
    /// What the settings make of it, even if not all of that is seen yet.
    pub choice: &'static Choice,
    /// What is seen of it now.
    pub numbers: Numbers,
    pub dark: bool,
    pub active: bool,
    pub dpi: u32,
    /// How many pixels just inside the frame DWM takes for a line of its own.
    pub line: u32,
}

impl State {
    /// From DIPs to pixels.
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn form(&self) -> Form {
        Form {
            radius: self.numbers.radius.map(|radius| radius * self.scale()),
            corner: self.numbers.corner,
            border: self.border(),
        }
    }

    /// In pixels. Never less than DWM's line, whose place it takes.
    pub fn border(&self) -> f32 {
        let wide = match self.numbers.border {
            0.0 => 0.0,
            border => (border * self.scale()).round().max(1.0),
        };
        wide.max(self.line as f32)
    }

    /// Of that. As it cannot be thinner than a pixel, it is that much less opaque instead, or it would come and go at once.
    pub fn border_color(&self) -> Colors {
        let much = (self.numbers.border * self.scale()).min(1.0);
        self.numbers
            .border_color
            .map(|color| color.map(|v| v * much))
    }
}

#[cfg(test)]
impl State {
    /// Of a window that is neither dark nor active, at 100 %.
    pub fn of(look: Look) -> Self {
        let choice = Choice::of(look);
        Self {
            look: &choice.look,
            choice,
            numbers: choice.numbers,
            dark: false,
            active: false,
            dpi: 96,
            line: 1,
        }
    }
}

/// All that the outline of a window goes by, and that of its contents. In pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    pub radius: [f32; 4],
    pub corner: [Corner; 4],
    pub border: f32,
}

/// No number is ever NaN.
impl Eq for Form {}

impl Hash for Form {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.largest() as u32, self.border as u32).hash(state);
    }
}

impl Form {
    /// Of its radii.
    pub fn largest(&self) -> f32 {
        self.radius.into_iter().fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_is_whole_pixels_and_covers_dwms_line() {
        for (dpi, line, wide) in [
            (96, 0, 1.0),
            (96, 1, 1.0),
            (96, 3, 3.0),
            (120, 1, 1.0),
            (192, 1, 2.0),
            (192, 4, 4.0),
        ] {
            let state = |look: &Look| State {
                dpi,
                line,
                ..State::of(look.clone())
            };
            let found = state(&LOOK).border();
            assert_eq!(found, wide, "{dpi} dpi, a line of {line}");
            let none = Look {
                border: 0.0,
                ..LOOK.clone()
            };
            assert_eq!(state(&none).border(), line as f32);
        }
    }

    #[test]
    fn a_border_thinner_than_a_pixel_is_less_opaque() {
        let mut state = State::of(LOOK.clone());
        let opaque = [[0.2, 0.4, 0.6, 0.8], [1.0; 4]];
        state.numbers.border_color = opaque;
        for (border, part) in [(0.0, 0.0), (0.25, 0.25), (1.0, 1.0), (3.0, 1.0)] {
            state.numbers.border = border;
            let wanted = opaque.map(|color| color.map(|v| v * part));
            assert_eq!(state.border_color(), wanted, "{border}");
            assert_eq!(state.border(), border.max(1.0));
        }
        // By then it is wide enough.
        (state.dpi, state.numbers.border) = (192, 0.5);
        assert_eq!(state.border_color(), opaque);
    }

    const SQUARE: Corner = Corner::Power(f32::INFINITY);
    const NOTCH: Corner = Corner::Power(0.0);
    const BEVEL: Corner = Corner::Drawn(&[[0.0, 1.0], [1.0, 0.0]]);
    const DENT: Corner = Corner::Drawn(&[[0.0, 1.0], [0.4, 0.4], [1.0, 0.0]]);

    /// In which nothing is as in the built-in one.
    fn other() -> Numbers {
        let look = Look {
            radius: [0.0, 5.0, 13.5, 100.0],
            corner: [SQUARE, NOTCH, BEVEL, Corner::Power(0.7)],
            border: 7.0,
            border_color: [[255, 0, 9, 0x80], [0, 0, 0, 0]],
            shadow: false,
            shadow_size: 0.0,
            shadow_y: 50.0,
            shadow_opacity: 0.1,
            opacity: 0.3,
            xray: true,
            blur: 100.0,
            blur_saturation: 0.0,
            saturation: 0.5,
            mixture: Mixture::named("invert").unwrap(),
            ..LOOK.clone()
        };
        look.numbers()
    }

    /// All settings so much of the way from one to the other.
    fn between(from: &Numbers, to: &Numbers, part: f32) -> Numbers {
        let mut now = *from;
        for setting in SETTINGS {
            (setting.go)(&mut now, from, to, part);
        }
        now
    }

    #[test]
    fn every_setting_goes_from_its_beginning_to_its_end() {
        let (from, to) = (LOOK.numbers(), other());
        assert_eq!(between(&from, &to, 0.0), from);
        assert_eq!(between(&from, &to, 1.0), to);
        let middle = between(&from, &to, 0.5);
        for setting in SETTINGS {
            let name = setting.name;
            assert!(!(setting.is_same)(&from, &to), "{name}");
            assert!(!(setting.is_same)(&middle, &from), "{name}");
            assert!(!(setting.is_same)(&middle, &to), "{name}");
            // It changes itself and nothing else.
            let mut now = from;
            (setting.go)(&mut now, &from, &to, 1.0);
            for other in SETTINGS {
                assert_eq!((other.is_same)(&now, &from), other.name != name, "{name}");
            }
        }
        assert_eq!(middle.radius, [6.5, 9.0, 13.25, 56.5]);
        assert_eq!((middle.shadow, middle.xray, middle.border), (0.5, 0.5, 4.0));
        assert_eq!((middle.blur, middle.saturation), (60.0, 0.75));
        // Halfway to the negative, all is the same grey.
        assert_eq!(middle.shader.of([0.1, 0.7, 1.0]), [0.5; 3]);
    }

    #[test]
    fn both_directions_give_the_same_numbers() {
        let (a, b) = (LOOK.numbers(), other());
        for steps in 1..=64 {
            for step in 0..=steps {
                let part = step as f32 / 64.0;
                assert_eq!(between(&a, &b, part), between(&b, &a, 1.0 - part));
            }
        }
    }

    #[test]
    fn colours_count_as_much_as_they_are_seen() {
        let of = |color| {
            let look = Look {
                border_color: [color; 2],
                ..LOOK.clone()
            };
            look.numbers()
        };
        // Red fades away, whatever colour nothing has.
        let half = between(&of([255, 0, 0, 255]), &of([0, 255, 0, 0]), 0.5);
        assert_eq!(half.border_color, [[0.5, 0.0, 0.0, 0.5]; 2]);
        // A little blue makes less of a difference than much of it.
        let half = between(&of([255, 0, 0, 255]), &of([0, 0, 255, 51]), 0.5);
        let [r, _, b, opacity] = half.border_color[0];
        assert!((r / b - 5.0).abs() < 1e-4 && (opacity - 0.6).abs() < 1e-6);
    }

    #[test]
    fn colours_are_mixed_first_and_lose_their_strength_then() {
        let of = |mixture, saturation| {
            let look = Look {
                mixture,
                saturation,
                ..LOOK.clone()
            };
            look.numbers().colours()
        };
        // Which is no change at all when neither is one.
        assert_eq!(of(Mixture::SAME, 1.0), Mixture::SAME);
        let warm = Mixture::named("warm").unwrap();
        assert_eq!(of(warm, 1.0), warm);
        assert_eq!(of(Mixture::SAME, 0.0), Mixture::named("gray").unwrap());
        // White is grey in the end, and not warm.
        let [r, g, b] = of(warm, 0.0).of([1.0; 3]);
        assert!((r - g).abs() < 1e-6 && (g - b).abs() < 1e-6 && r < 0.9);
    }

    #[test]
    fn superellipses_go_evenly_along_the_diagonal() {
        let half = |a, b| match Corner::Power(a).between(Corner::Power(b), 0.5) {
            Corner::Power(exponent) => exponent,
            other => panic!("{other:?}"),
        };
        // From a notch to a right angle through a straight cut, and from a circle on, which is at 0.7071.
        assert_eq!(half(0.0, f32::INFINITY), 1.0);
        assert!((half(2.0, f32::INFINITY) - 4.3774).abs() < 1e-3);
        assert!((half(0.5, 2.0) - 1.0).abs() < 1e-5);
        assert!((half(1.0, 2.0) - 1.3728).abs() < 1e-3);
        for n in [0.0, 0.3, 0.5, 1.0, 2.0, 2.618, 20.0, f32::INFINITY] {
            let found = exponent(diagonal(n));
            assert!(found == n || (found / n - 1.0).abs() < 1e-4, "{n}: {found}");
        }
        // However little is left.
        let Corner::Power(near) = SQUARE.between(Corner::Power(20.0), 1e-9) else {
            panic!();
        };
        assert!(near > 1e5, "{near}");
    }

    #[test]
    fn a_drawn_corner_can_turn_to_any_other_on_its_way() {
        let round = Corner::Power(2.0);
        let of = |corner| match corner {
            Corner::Between(lines) => lines.map(|(_, part)| part),
            other => panic!("{other:?}"),
        };
        let first = round.between(BEVEL, 0.25);
        assert_eq!(of(first), [0.75, 0.25, 0.0, 0.0]);
        // Back again there are only the same two, and the end is what it was.
        let back = first.between(round, 0.5);
        assert_eq!(of(back), [0.875, 0.125, 0.0, 0.0]);
        assert_eq!(back, round.between(BEVEL, 0.125));
        assert_eq!(back.between(round, 1.0), round);
        let third = first.between(DENT, 0.5);
        assert_eq!(of(third), [0.375, 0.5, 0.125, 0.0]);
        assert_eq!(third, DENT.between(first, 0.5));
        // Whoever goes on like that sees only the most of them.
        let many = third.between(SQUARE, 0.5).between(NOTCH, 0.5);
        let all = of(many);
        assert!(all.iter().all(|part| *part > 0.0), "{all:?}");
        assert!((all.iter().sum::<f32>() - 1.0).abs() < 1e-6, "{all:?}");
    }

    #[test]
    fn a_form_is_the_same_whatever_the_colours_are() {
        let of = |look| State::of(look).form();
        let pale = Look {
            blur: 1.0,
            shadow_opacity: 0.1,
            ..LOOK.clone()
        };
        assert_eq!(of(pale), of(LOOK.clone()));
        let wide = Look {
            border: 2.0,
            ..LOOK.clone()
        };
        let square = Look {
            radius: [13.0, 13.0, 0.0, 13.0],
            ..LOOK.clone()
        };
        assert!(of(wide) != of(LOOK.clone()) && of(square) != of(LOOK.clone()));
        // Only pixels count.
        let double = Look {
            radius: [26.0; 4],
            border: 2.0,
            ..LOOK.clone()
        };
        let large = State {
            dpi: 192,
            ..State::of(LOOK.clone())
        };
        assert_eq!(large.form(), of(double));
    }
}
