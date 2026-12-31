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
    /// there is nothing to see of it on this monitor. It may still get there from another one.
    pub fn begin(
        &mut self,
        windows: &[Window],
        monitor: &RECT,
        (hwnd, act): (HWND, Act),
        now: f64,
    ) -> bool {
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
        window.is_on(monitor)
    }

    /// Changes `windows` to what they are taken for. `monitor` tells which one a window is on, and `is_the_same`
    /// whether a handle still belongs to that thread. True as long as that is anything else than what they are.
    pub fn step(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: impl Fn(&Window) -> RECT,
        now: f64,
        is_the_same: impl Fn(HWND, u32) -> bool,
    ) -> bool {
        self.0
            .retain(|play| now < play.end && is_the_same(play.hwnd, play.thread));
        windows.retain_mut(|window| {
            match self.of(window.hwnd) {
                None => {}
                Some(Act::Open | Act::Close) => return false,
                Some(Act::Move) => {
                    let on = monitor(window);
                    aside(window, &on);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{LOOK, State};

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    /// To the right of it.
    const OTHER: RECT = RECT {
        left: 1920,
        right: 3840,
        ..SCREEN
    };
    const ONE: HWND = HWND(1 as _);

    fn window(hwnd: HWND, x: i32) -> Window {
        let frame = RECT {
            left: x,
            top: 200,
            right: x + 700,
            bottom: 800,
        };
        Window {
            hwnd,
            thread: 5,
            rect: RECT {
                left: x - 8,
                right: x + 708,
                bottom: 808,
                ..frame
            },
            frame,
            size: size(&frame),
            state: Some(State::of(LOOK.clone())),
            moves: true,
            ..Default::default()
        }
    }

    /// What it is taken for at that time after it has begun.
    fn after(plays: &mut Plays, window: &Window, now: f64) -> (Option<Window>, bool) {
        let mut windows = vec![window.clone()];
        let screen = if window.frame.left < OTHER.left {
            SCREEN
        } else {
            OTHER
        };
        let goes_on = plays.step(&mut windows, |_| screen, now, |_, _| true);
        (windows.pop(), goes_on)
    }

    fn edges(r: &RECT) -> [i32; 4] {
        [r.left, r.top, r.right, r.bottom]
    }

    #[test]
    fn a_window_is_taken_for_elsewhere_for_a_while() {
        // To the side where there is more room.
        for (x, aside) in [
            (300, 150),
            (609, 150),
            (611, -150),
            (2000, 150),
            (3100, -150),
        ] {
            let (mut plays, window) = (Plays::default(), window(ONE, x));
            let begins = [SCREEN, OTHER]
                .map(|on| plays.begin(std::slice::from_ref(&window), &on, (ONE, Act::Move), 1.0));
            assert_eq!(begins, [x < OTHER.left, x >= OTHER.left]); // Said of the monitor that it is on.
            let (seen, goes_on) = after(&mut plays, &window, 1.1);
            let seen = seen.unwrap();
            assert!(goes_on && !seen.pretends && seen.size == window.size);
            let by = [aside, 60, aside, 60];
            for (is, was) in [(seen.frame, window.frame), (seen.rect, window.rect)] {
                let (is, was) = (edges(&is), edges(&was));
                assert_eq!(is, std::array::from_fn(|i| was[i] + by[i]), "{x}");
            }
            let end = 1.0 + LOOK.shift.time() as f64 + AWAY;
            assert!(after(&mut plays, &window, end - 0.01).1);
            assert!(after(&mut plays, &window, end) == (Some(window), false));
        }
    }

    #[test]
    fn each_window_is_moved_aside_on_the_monitor_that_it_is_on() {
        let beside = RECT {
            left: -1920,
            right: 0,
            ..SCREEN
        };
        let monitor = |w: &Window| if w.frame.left < 0 { beside } else { SCREEN };
        // One at the right edge of the left monitor, and one at the left edge of the right one.
        let both = [window(ONE, -710), window(HWND(2 as _), 10)];
        let mut plays = Plays::default();
        for window in &both {
            assert!(plays.begin(&both, &monitor(window), (window.hwnd, Act::Move), 1.0));
        }
        let mut windows = both.to_vec();
        plays.step(&mut windows, monitor, 1.1, |_, _| true);
        let by = [0, 1].map(|i| windows[i].frame.left - both[i].frame.left);
        assert_eq!(by, [-150, 150]);
    }

    #[test]
    fn a_window_is_taken_for_smaller_for_a_while() {
        let (mut plays, window) = (Plays::default(), window(ONE, 300));
        assert!(plays.begin(
            std::slice::from_ref(&window),
            &SCREEN,
            (ONE, Act::Resize),
            1.0
        ));
        let (seen, goes_on) = after(&mut plays, &window, 1.1);
        let seen = seen.unwrap();
        // Its picture still has the other size.
        assert!(goes_on && seen.pretends && seen.size == (504, 480));
        assert_eq!(edges(&seen.frame), [300, 200, 804, 680]);
        assert_eq!(edges(&seen.rect), [292, 200, 812, 688]);
        let end = 1.0 + LOOK.resize.time() as f64 + AWAY;
        assert!(after(&mut plays, &window, end) == (Some(window), false));
    }

    #[test]
    fn a_window_is_taken_for_gone_for_a_while() {
        for (act, stays) in [
            (Act::Open, BEFORE),
            (Act::Close, LOOK.close.time() as f64 + GONE),
        ] {
            let (mut plays, window) = (Plays::default(), window(ONE, 300));
            assert!(plays.begin(std::slice::from_ref(&window), &SCREEN, (ONE, act), 1.0));
            let is = [plays.will_open(ONE), plays.has_closed(ONE)];
            assert_eq!(is, [act == Act::Open, act == Act::Close]);
            assert!(after(&mut plays, &window, 1.0 + stays - 0.01) == (None, true));
            assert!(after(&mut plays, &window, 1.0 + stays) == (Some(window), false));
            assert!(!plays.will_open(ONE) && !plays.has_closed(ONE));
        }
    }

    #[test]
    fn only_what_can_be_seen_is_played() {
        let mut plays = Plays::default();
        let begins = |plays: &mut Plays, window: Window, hwnd| {
            [Act::Open, Act::Close, Act::Move, Act::Resize]
                .map(|act| plays.begin(std::slice::from_ref(&window), &SCREEN, (hwnd, act), 1.0))
        };
        assert_eq!(begins(&mut plays, window(ONE, 0), HWND(2 as _)), [false; 4]);
        let mut still = window(ONE, 0);
        still.moves = false;
        assert_eq!(begins(&mut plays, still, ONE), [false; 4]);
        let mut look = LOOK.clone();
        look.shift.style = crate::look::Style::None;
        let mut none = window(ONE, 0);
        none.state = Some(State::of(look));
        assert!(plays.0.is_empty());
        assert_eq!(begins(&mut plays, none, ONE), [true, true, false, true]);
        assert_eq!(plays.0.len(), 1, "one after the other");
    }

    #[test]
    fn nothing_is_played_with_another_window() {
        let (mut plays, one, two) = (Plays::default(), window(ONE, 300), window(HWND(2 as _), 0));
        let both = [one, two];
        assert!(plays.begin(&both, &SCREEN, (ONE, Act::Close), 1.0));
        let mut windows = both.to_vec();
        assert!(plays.step(
            &mut windows,
            |_| SCREEN,
            1.1,
            |h, thread| (h, thread) == (ONE, 5)
        ));
        assert!(windows == both[1..]);
        // It is gone, and another one has its handle.
        let mut windows = both.to_vec();
        assert!(!plays.step(&mut windows, |_| SCREEN, 1.2, |_, _| false));
        assert!(windows == both);
    }
}
