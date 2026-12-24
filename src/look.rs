//! The look that program windows are drawn with. All of its numbers are here and nowhere else.

/// Lengths are in DIPs.
pub struct Look {
    /// How far from a corner its curve begins.
    pub radius: f32,
    /// Of the superellipse that a corner is part of. 2 is a circle; more is squarer.
    pub exponent: f32,
    /// The radii of three elliptical corners, as parts of `radius`, whose overlap is at most 0.2 %
    /// of it off that superellipse: for want of the InteropCompositor. Fitted to the exponent.
    pub ellipses: [(f32, f32); 3],
}

pub const LOOK: Look = Look {
    radius: 13.0,
    exponent: 2.618,
    ellipses: [(0.6469, 0.8984), (0.8984, 0.6469), (0.7984, 0.7984)],
};

/// What a program window is like right now, as far as its look depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State {
    pub dark: bool,
    pub active: bool,
    pub dpi: u32,
}

impl State {
    /// From DIPs to pixels.
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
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
}
