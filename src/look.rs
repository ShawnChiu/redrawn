//! The look that program windows are drawn with. All of the built-in numbers are here and nowhere else.

use crate::fade::eased;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// Lengths are in DIPs.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// As DWM draws it, with nothing of all this.
    pub plain: bool,
    /// How far from a corner its curve begins.
    pub radius: f32,
    /// Of the superellipse that a corner is part of. 2 is a circle; more is squarer.
    pub exponent: f32,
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
    /// For other corners than the built-in ones, those of a circle have to do.
    pub fn ellipses(&self) -> [(f32, f32); 3] {
        if self.exponent == LOOK.exponent {
            ELLIPSES
        } else {
            [(1.0, 1.0), (0.0, 0.0), (0.0, 0.0)]
        }
    }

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

/// The radii of three elliptical corners, as parts of a corner's radius, whose overlap is at most 0.2 % of it off the
/// superellipse of the built-in look: for want of the InteropCompositor.
const ELLIPSES: [(f32, f32); 3] = [(0.6469, 0.8984), (0.8984, 0.6469), (0.7984, 0.7984)];

pub static LOOK: Look = Look {
    plain: false,
    radius: 13.0,
    exponent: 2.618,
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
    fn the_ellipses_overlap_in_the_superellipse() {
        // From the inner end of the corner outwards, in every direction.
        for degrees in 1..90 {
            let (sin, cos) = (degrees as f32).to_radians().sin_cos();
            let n = LOOK.exponent;
            let wanted = (sin.powf(n) + cos.powf(n)).powf(-1.0 / n);
            let is_inside = |far: f32| {
                let (x, y) = (1.0 - far * cos, 1.0 - far * sin);
                let mut all = ELLIPSES.iter();
                let into = |at: f32, radius: f32| (1.0 - at / radius).max(0.0).powi(2);
                x > 0.0
                    && y > 0.0
                    && all.all(|&(a, b)| x > a || y > b || into(x, a) + into(y, b) < 1.0)
            };
            let steps = (0..3000).map(|i| i as f32 / 2000.0);
            let found = steps.take_while(|&far| is_inside(far)).last().unwrap();
            assert!(
                (found - wanted).abs() < 0.003,
                "{degrees}: {found} instead of {wanted}"
            );
        }
    }

    #[test]
    fn a_circle_is_one_ellipse() {
        let circle = Look {
            exponent: 2.0,
            ..LOOK.clone()
        };
        assert_eq!(circle.ellipses()[0], (1.0, 1.0));
        assert_eq!(LOOK.ellipses(), ELLIPSES);
    }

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
