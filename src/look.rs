//! The look that program windows are drawn with. All of its numbers are here and nowhere else.

/// What a program window is like right now, as far as its look depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State {
    pub dark: bool,
    pub active: bool,
    pub dpi: u32,
}
