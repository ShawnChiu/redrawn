//! Shows how a window opens, closes, moves or changes its size, for the panel. Nothing is done to the window itself: it is
//! only taken to be gone, elsewhere or smaller for a while, and all the rest goes as if that were true. In the end it is
//! taken for what it is.
use crate::desktop::Window;
use crate::look::Act;
use crate::overlay::size;
use windows::Win32::Foundation::{HWND, RECT};

/// How long it stays away, in seconds, so that one can see that it does. Before it opens, less will do.
const GONE: f64 = 0.7;
const BEFORE: f64 = 0.25;
/// The same at the other place or in the other size. Until then there is also a picture that can cover it on its way back.
const AWAY: f64 = 0.55;
/// How far that place is, in DIPs, and what part of the width and height is left.
const ASIDE: [f32; 2] = [150.0, 60.0];
const LEFT: [f32; 2] = [0.72, 0.8];

#[derive(Default)]
pub struct Plays(Vec<Play>);

struct Play {
    hwnd: HWND,
    thread: u32,
    act: Act,
    end: f64,
}

impl Plays {
    /// Shows one of `windows` doing that from the time `now` on, in seconds, instead of what it was to show before. False if
    /// there is nothing to see.
    pub fn begin(&mut self, windows: &[Window], hwnd: HWND, act: Act, now: f64) -> bool {
        let Some(window) = windows.iter().find(|w| w.hwnd == hwnd) else {
            return false;
        };
        let time = window.chosen().change(act).time() as f64;
        if !window.moves || time <= 0.0 {
            return false;
        }
        let stays = match act {
            Act::Open => BEFORE,
            Act::Close => time + GONE,
            Act::Move | Act::Resize => time + AWAY,
        };
        self.0.retain(|play| play.hwnd != hwnd);
        self.0.push(Play {
            hwnd,
            thread: window.thread,
            act,
            end: now + stays,
        });
        true
    }

    /// Changes `windows` to what they are taken for. `is_the_same` tells whether a handle still belongs to that thread. True as
    /// long as that is anything else than what they are.
    pub fn step(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: &RECT,
        now: f64,
        is_the_same: impl Fn(HWND, u32) -> bool,
    ) -> bool {
        self.0
            .retain(|play| now < play.end && is_the_same(play.hwnd, play.thread));
        windows.retain_mut(|window| {
            match self.of(window.hwnd) {
                None => {}
                Some(Act::Open | Act::Close) => return false,
                Some(Act::Move) => aside(window, monitor),
                Some(Act::Resize) => smaller(window),
            }
            true
        });
        !self.0.is_empty()
    }

    /// Is it taken for one that has been closed?
    pub fn has_closed(&self, hwnd: HWND) -> bool {
        self.of(hwnd) == Some(Act::Close)
    }

    /// Is it taken for one that has not been there yet?
    pub fn will_open(&self, hwnd: HWND) -> bool {
        self.of(hwnd) == Some(Act::Open)
    }

    fn of(&self, hwnd: HWND) -> Option<Act> {
        let play = self.0.iter().find(|play| play.hwnd == hwnd);
        play.map(|play| play.act)
    }
}

/// Towards the side of the monitor that is further away.
fn aside(window: &mut Window, monitor: &RECT) {
    let scale = window.state.as_ref().map_or(1.0, |state| state.scale());
    let [x, y] = ASIDE.map(|v| (v * scale).round() as i32);
    let (left, right) = (window.frame.left, window.frame.right);
    let has_room = monitor.right - right > left - monitor.left;
    let x = if has_room { x } else { -x };
    for r in [&mut window.rect, &mut window.frame] {
        (r.left, r.right) = (r.left + x, r.right + x);
        (r.top, r.bottom) = (r.top + y, r.bottom + y);
    }
}

/// From the upper left corner on.
fn smaller(window: &mut Window) {
    let (w, h) = size(&window.frame);
    let part = |length: i32, part: f32| ((length as f32 * part) as i32).max(1);
    window.size = (part(w, LEFT[0]), part(h, LEFT[1]));
    let (x, y) = (w - window.size.0, h - window.size.1);
    for r in [&mut window.rect, &mut window.frame] {
        (r.right, r.bottom) = (r.right - x, r.bottom - y);
    }
    window.pretends = true;
}
