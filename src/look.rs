//! The look that program windows are drawn with. All of the built-in numbers are here and nowhere else.

use crate::fade::eased;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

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

/// What becomes of the contents of a window while its size changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Resize {
    /// They keep their own size, and the sides of the window go over them.
    Crop,
    /// They are stretched along with the window.
    Stretch,
    /// Whatever an HLSL file makes of the old and the new ones.
    Own(PathBuf),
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
    /// How long a window takes to lose the rest or to get it back, to glide to another place or size, to open or to
    /// close, in seconds.
    pub animation: f32,
    /// Whether a window that changes its size shows its old contents until it has kept its size for a while.
    pub snapshot: bool,
    pub resize: Resize,
    /// How much of its size a window has when it begins to open.
    pub opening: f32,
    /// The two inner points of the Bezier curve that all changes follow.
    pub curve: [f32; 4],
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
    /// How much of a change is done after this many seconds.
    pub fn done(&self, after: f32) -> f32 {
        if after >= self.animation {
            return 1.0;
        }
        eased(self.curve, after / self.animation)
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
    animation: 0.25,
    snapshot: true,
    resize: Resize::Crop,
    opening: 0.944272,
    curve: [0.17, 0.0, 0.11, 1.0],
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
    pub look: &'static Look,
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

    /// Those of its border at the top and at the bottom.
    pub fn colors(&self) -> [Color; 2] {
        let look = self.look;
        let border = if self.dark { &look.dark } else { &look.light };
        if self.active {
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
}
