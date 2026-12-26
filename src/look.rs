//! The look that program windows are drawn with. All of the built-in numbers are here and nowhere else.

use crate::curve::Curve;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// What a corner is cut along.
#[derive(Clone, Debug, PartialEq)]
pub enum Corner {
    /// The n of a superellipse |x|^n + |y|^n = 1. 2 is a circle, and more is squarer up to a right angle, which is
    /// infinite; 1 is a straight cut, and less goes inwards.
    Power(f32),
    /// Points of any other curve in the upper left corner, from the upright side of the window to the level one and in
    /// parts of the radius.
    Drawn(Vec<[f32; 2]>),
}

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
    /// How wide the border is. Rounded to whole pixels, and at least one, but for 0: then nothing is drawn in its place.
    pub border: f32,
    /// The border's colour for dark and for light windows.
    pub dark: Border,
    pub light: Border,
    /// Of a blurred copy of the active window's shape in black, lying below all but the picture: the standard deviation
    /// of its blur, how far down it is, and how dark. Those of other windows are about half as large and half as far down.
    pub shadow: bool,
    pub shadow_size: f32,
    pub shadow_y: f32,
    pub shadow_opacity: f32,
    /// How much colour the picture of a window that is not active keeps, from 0 to 1.
    pub inactive_saturation: f32,
    /// How it loses the rest, and gets it back.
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
    /// How opaque DWM's picture of a dark and of a light window is drawn, so that what lies behind
    /// it shows through.
    pub dark_opacity: f32,
    pub light_opacity: f32,
    /// Whether only the wallpaper shows through, as if there were no windows in between.
    pub xray: bool,
    /// The standard deviation of the blur of what lies behind.
    pub blur: f32,
    /// How strong its colours are. 1 leaves them as they are.
    pub blur_saturation: f32,
    /// An HLSL file that the picture of the window goes through.
    pub shader: Option<PathBuf>,
}

/// No number is ever NaN.
impl Eq for Look {}

/// There are only a few of them, so all may have the same hash.
impl Hash for Look {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

impl Look {
    pub fn change(&self, act: Act) -> &Change {
        match act {
            Act::Open => &self.open,
            Act::Close => &self.close,
            Act::Move => &self.shift,
            Act::Resize => &self.resize,
            Act::Focus => &self.focus,
        }
    }

    /// Whether DWM's own corners, which are parts of ellipses, make the same as these.
    pub fn is_elliptical(&self) -> bool {
        (0..4).all(|i| {
            let is_one = matches!(self.corner[i], Corner::Power(2.0 | f32::INFINITY));
            is_one || self.corner[i] == LOOK.corner[i] || self.radius[i] == 0.0
        })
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

/// Red, green, blue and opacity.
pub type Color = [u8; 4];

/// The colours at the top and at the bottom, with an even change in between.
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    pub active: [Color; 2],
    pub inactive: [Color; 2],
}

const CHANGE: Change = Change {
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

pub static LOOK: Look = Look {
    plain: false,
    radius: [13.0; 4],
    corner: [const { Corner::Power(2.618) }; 4],
    border: 1.0,
    dark: Border {
        active: [[255, 255, 255, 0x25], [255, 255, 255, 0x0e]],
        inactive: [[255, 255, 255, 0x17], [255, 255, 255, 0x05]],
    },
    light: Border {
        active: [[0, 0, 0, 0x33], [0, 0, 0, 0x1a]],
        inactive: [[0, 0, 0, 0x14], [0, 0, 0, 0x08]],
    },
    shadow: true,
    shadow_size: 11.3,
    shadow_y: 3.3,
    shadow_opacity: 0.62,
    inactive_saturation: 0.5,
    focus: CHANGE,
    open: CHANGE,
    opening: ZOOM,
    close: CHANGE,
    closing: ZOOM,
    shift: CHANGE,
    resize: CHANGE,
    stretch: false,
    snapshot: true,
    dark_opacity: 0.92,
    light_opacity: 0.95,
    xray: false,
    blur: 20.0,
    blur_saturation: 1.8,
    shader: None,
};

/// What a program window is like right now, as far as its look depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State {
    /// The one that counts now, and the one with the focus the other way round.
    pub look: &'static Look,
    pub other: &'static Look,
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

    pub fn opacity(&self) -> f32 {
        if self.dark {
            self.look.dark_opacity
        } else {
            self.look.light_opacity
        }
    }

    /// Its look with the focus, or without it.
    pub fn with_focus(&self, active: bool) -> &'static Look {
        if active == self.active {
            self.look
        } else {
            self.other
        }
    }

    /// Those that its border has with the focus, or without it, at the top and at the bottom.
    pub fn colors(&self, active: bool) -> [Color; 2] {
        let look = self.with_focus(active);
        let border = if self.dark { &look.dark } else { &look.light };
        if active {
            border.active
        } else {
            border.inactive
        }
    }

    /// In pixels. Never less than DWM's line, whose place it takes.
    pub fn border(&self) -> f32 {
        let wide = match self.look.border {
            0.0 => 0.0,
            border => (border * self.scale()).round().max(1.0),
        };
        wide.max(self.line as f32)
    }
}

/// What the outline of a window goes by, and that of its contents. Looks that differ only in something else have the same.
#[derive(Clone, Copy, Debug)]
pub struct Form(pub State);

impl Form {
    fn parts(&self) -> ([f32; 4], &[Corner; 4], f32, u32, u32) {
        let State {
            look, dpi, line, ..
        } = self.0;
        (look.radius, &look.corner, look.border, dpi, line)
    }
}

impl PartialEq for Form {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for Form {}

impl Hash for Form {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.0.dpi, self.0.line).hash(state);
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
            let state = State {
                look: &LOOK,
                other: &LOOK,
                dark: false,
                active: false,
                dpi,
                line,
            };
            assert_eq!(state.border(), wide, "{dpi} dpi, a line of {line}");
            let none = Look {
                border: 0.0,
                ..LOOK.clone()
            };
            let without = State {
                look: Box::leak(none.into()),
                ..state
            };
            assert_eq!(without.border(), line as f32);
        }
    }

    #[test]
    fn a_form_is_the_same_whatever_the_colours_are() {
        let of = |look: Look| {
            let look = Box::leak(Box::new(look));
            Form(State {
                look,
                other: &LOOK,
                dark: false,
                active: true,
                dpi: 96,
                line: 1,
            })
        };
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
    }
}
