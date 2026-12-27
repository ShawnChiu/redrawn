//! What happens in the panel, for tests that a person does by hand.
use gpui::{App, Global};
use std::fs::File;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

struct Log(File, Instant);

impl Global for Log {}

pub fn start(path: &Path, cx: &mut App) {
    if let Ok(file) = File::create(path) {
        cx.set_global(Log(file, Instant::now()));
    }
}

/// Does nothing without a log.
pub fn note(what: impl FnOnce() -> String, cx: &mut App) {
    if cx.has_global::<Log>() {
        let Log(file, start) = cx.global_mut();
        let _ = writeln!(file, "{:9.3} {}", start.elapsed().as_secs_f32(), what());
    }
}
