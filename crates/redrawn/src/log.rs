//! What redrawn says of its troubles.
use std::io::{self, Write as _};

/// Like `eprintln!`, but never panics.
pub fn say(text: &str) {
    // The test harness keeps back only what `eprintln!` says, and there it may panic.
    if cfg!(test) {
        eprintln!("{text}");
    } else {
        // Nothing can be done if nobody can be told.
        let _ = writeln!(io::stderr(), "{text}");
    }
}
