//! What a program window is like right now, and the outline that it gets.
use crate::settings::Choice;
#[cfg(test)]
use crate::settings::choice_of;
pub use redrawn_config::look::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// What a program window is like right now, as far as its look depends on it.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// What the settings make of it, even if not all of that is seen yet.
    pub choice: Arc<Choice>,
    /// What is seen of it now.
    pub numbers: Numbers,
    pub dark: bool,
    pub active: bool,
    pub dpi: u32,
    /// How many pixels just inside the frame DWM takes for a line of its own.
    pub line: u32,
    /// How far from each corner DWM begins to cut the window round, in DIPs. 0 if it does not.
    pub round: f32,
}

impl State {
    /// From DIPs to pixels.
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn form(&self) -> Form {
        Form {
            radius: self.numbers.radius.map(|radius| radius * self.scale()),
            corner: self.numbers.corner.clone(),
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
        let choice = choice_of(look);
        Self {
            numbers: choice.numbers.clone(),
            choice,
            dark: false,
            active: false,
            dpi: 96,
            line: 1,
            round: 8.0,
        }
    }
}

/// All that the outline of a window goes by, and that of its contents. In pixels.
#[derive(Clone, Debug, PartialEq)]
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
            radius: LOOK.radius.map(|radius| radius * 2.0),
            border: LOOK.border * 2.0,
            ..LOOK.clone()
        };
        let large = State {
            dpi: 192,
            ..State::of(LOOK.clone())
        };
        assert_eq!(large.form(), of(double));
    }
}
