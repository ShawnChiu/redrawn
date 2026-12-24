//! The look that program windows are drawn with. All of its numbers are here and nowhere else.

use crate::shadow::Layer;
use std::hash::{Hash, Hasher};

/// Lengths are in DIPs.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// How far from a corner its curve begins.
    pub radius: f32,
    /// Of the superellipse that a corner is part of. 2 is a circle; more is squarer.
    pub exponent: f32,
    /// The radii of three elliptical corners, as parts of `radius`, whose overlap is at most 0.2 %
    /// of it off that superellipse: for want of the InteropCompositor. Fitted to the exponent.
    pub ellipses: [(f32, f32); 3],
    /// How wide the border is. Rounded to whole pixels, and at least one.
    pub border: f32,
    /// The border's colour for dark and for light windows.
    pub dark: Border,
    pub light: Border,
    /// A blurred copy of the window's shape in black, lying below all but the picture.
    pub shadow_active: Layer,
    pub shadow_inactive: Layer,
    /// How much colour the picture of a window that is not active keeps, from 0 to 1.
    pub inactive_colour: f32,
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
    /// The standard deviation of the blur of what lies behind.
    pub blur: f32,
    /// How strong its colours are. 1 leaves them as they are.
    pub saturation: f32,
}

/// No number is ever NaN.
impl Eq for Look {}

/// There are only a few of them, so all may have the same hash.
impl Hash for Look {
    fn hash<H: Hasher>(&self, _: &mut H) {}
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
    radius: 13.0,
    exponent: 2.618,
    ellipses: [(0.6469, 0.8984), (0.8984, 0.6469), (0.7984, 0.7984)],
    border: 1.0,
    dark: Border {
        active: [[255, 255, 255, 0x25], [255, 255, 255, 0x0e]],
        inactive: [[255, 255, 255, 0x17], [255, 255, 255, 0x05]],
    },
    light: Border {
        active: [[0, 0, 0, 0x33], [0, 0, 0, 0x1a]],
        inactive: [[0, 0, 0, 0x14], [0, 0, 0, 0x08]],
    },
    shadow_active: Layer {
        opacity: 0.62,
        sigma: 11.3,
        x: 0.0,
        y: 3.3,
    },
    shadow_inactive: Layer {
        opacity: 0.62,
        sigma: 5.7,
        x: 0.0,
        y: 1.7,
    },
    inactive_colour: 0.5,
    animation: 0.25,
    opening: 0.944272,
    curve: [0.17, 0.0, 0.11, 1.0],
    dark_opacity: 0.92,
    light_opacity: 0.95,
    blur: 20.0,
    saturation: 1.8,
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
        let wide = (self.look.border * self.scale()).round().max(1.0);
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
                let mut all = LOOK.ellipses.iter();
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
        }
    }
}
