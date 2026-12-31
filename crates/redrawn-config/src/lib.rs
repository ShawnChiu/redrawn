//! What the settings say about how windows are to look: how they are read, what is built in, and which rule wins. Both
//! redrawn and its panel go by this, and `pipe` is how they talk to each other. Nothing here draws or knows a window.
pub mod condition;
pub mod curve;
pub mod language;
pub mod log;
pub mod look;
pub mod mixture;
pub mod path;
pub mod pipe;
pub mod settings;

/// What redrawn ends with when another one runs already. The panel takes that for no failure. 1 is any failure, 2 are
/// wrong arguments, and 3 is the watchdog.
pub const RUNS_ALREADY: i32 = 4;
