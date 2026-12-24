//! Where windows are shown: a window that jumps to another place or size is seen gliding there, and a new one opens.
use crate::desktop::Window;
use crate::fade::eased;
use crate::look::LOOK;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::{HWND, RECT};

/// A window that has rested this long, in seconds, and then changes has jumped. Any other change is one step of many,
/// which somebody else animates.
const REST: f64 = 0.05;

/// Of the left, top, right and bottom side.
type Sides = [f32; 4];

#[derive(Default)]
pub struct Motion {
    windows: HashMap<isize, Track>,
    /// All that was on the desktop in the last step. None before the first one, for what is there when the stage comes does
    /// not open.
    there: Option<HashSet<isize>>,
}

struct Track {
    thread: u32,
    /// The real one, and when it last changed.
    frame: RECT,
    changed: f64,
    /// Its real size in the last two steps.
    sizes: [(i32, i32); 2],
    /// How far the sides were seen from the real ones when the glide began.
    from: Sides,
    begin: f64,
    /// When it began to open.
    opened: f64,
}

impl Motion {
    /// Changes `windows` from what they are to what is to be seen of them at the time `now`, in seconds. `dragged` is
    /// followed directly. `there` are all windows that have a place on the desktop: one that only was cloaked, as window
    /// managers do for their own animations, does not open. True as long as one is on its way.
    pub fn step(
        &mut self,
        windows: &mut [Window],
        there: HashSet<isize>,
        now: f64,
        dragged: HWND,
    ) -> bool {
        let mut tracks = std::mem::take(&mut self.windows);
        let there_before = self.there.replace(there);
        let mut on_the_way = false;
        for window in windows.iter_mut().filter(|w| w.moves) {
            let id = window.hwnd.0 as isize;
            let known = tracks.remove(&id).filter(|t| t.thread == window.thread);
            let mut track = known.unwrap_or_else(|| {
                let opens = there_before.as_ref().is_some_and(|t| !t.contains(&id));
                let inwards = |length: i32| length as f32 * (1.0 - LOOK.opening) / 2.0;
                let (x, y) = (inwards(window.size.0), inwards(window.size.1));
                Track {
                    thread: window.thread,
                    frame: window.frame,
                    changed: now,
                    sizes: [window.size; 2],
                    from: if opens { [x, y, -x, -y] } else { [0.0; 4] },
                    begin: now,
                    opened: if opens { now } else { f64::NEG_INFINITY },
                }
            });
            let before = track.frame;
            if before != window.frame {
                if track.jumps(now, window.hwnd == dragged) {
                    // Whoever is on the way already goes on from where he is seen.
                    let (left, old, new) = (track.left(now), sides(before), sides(window.frame));
                    track.from = std::array::from_fn(|i| left[i] + (old[i] - new[i]) as f32);
                    track.begin = now;
                }
                track.frame = window.frame;
                // Once it is let go, it jumps if a window manager puts it into its place.
                let is_dragged = window.hwnd == dragged;
                track.changed = if is_dragged { f64::NEG_INFINITY } else { now };
            }
            let sizes = track.sizes;
            track.sizes = [sizes[1], window.size];
            let left = track.left(now);
            let opacity = done(track.opened, now);
            window.alpha = (window.alpha as f32 * opacity).round() as u8;
            on_the_way |= left != [0.0; 4] || opacity < 1.0;
            if left != [0.0; 4] {
                // When a window has grown, DWM's picture of it does so with the next frame, or with the one after
                // that when the computer is busy. Taken for a large one too early, it would fill only a corner.
                for (w, h) in sizes {
                    window.size = (window.size.0.min(w), window.size.1.min(h));
                }
            }
            show(window, left);
            self.windows.insert(id, track);
        }
        on_the_way
    }

    /// Is a window on its way, or would be if it changed now? If not, it is seen as it is.
    pub fn glides(&self, hwnd: HWND, now: f64, dragged: HWND) -> bool {
        let track = self.windows.get(&(hwnd.0 as isize));
        track.is_some_and(|t| t.left(now) != [0.0; 4] || t.jumps(now, hwnd == dragged))
    }
}

impl Track {
    /// Is a change now a jump?
    fn jumps(&self, now: f64, dragged: bool) -> bool {
        now - self.changed >= REST && !dragged
    }

    /// How far the sides are still away.
    fn left(&self, now: f64) -> Sides {
        let left = 1.0 - done(self.begin, now);
        self.from.map(|from| from * left)
    }
}

/// How much is done of what began then.
fn done(begin: f64, now: f64) -> f32 {
    eased((now - begin) as f32 / LOOK.motion)
}

fn sides(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

fn show(window: &mut Window, away: Sides) {
    // Opposite sides of a window that only moves are rounded alike.
    let [x, y, right, bottom] = away.map(|v| v.round() as i32);
    let Window { rect, frame, .. } = window;
    *rect = RECT {
        left: rect.left + x,
        top: rect.top + y,
        right: rect.right + x,
        bottom: rect.bottom + y,
    };
    let (left, top) = (frame.left + x, frame.top + y);
    *frame = RECT {
        left,
        top,
        right: (frame.right + right).max(left + 1),
        bottom: (frame.bottom + bottom).max(top + 1),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY: HWND = HWND(std::ptr::null_mut());

    fn at(left: i32, top: i32, w: i32, h: i32) -> Window {
        let frame = RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        Window {
            hwnd: HWND(7 as _),
            thread: 1,
            // With the borders that nobody sees.
            rect: RECT {
                left: left - 8,
                right: left + w + 8,
                bottom: top + h + 8,
                ..frame
            },
            frame,
            size: (w, h),
            alpha: 255,
            shadow: None,
            look: None,
            moves: true,
        }
    }

    /// Where a window is seen: left, top, width and height. And whether it is on its way.
    fn seen(motion: &mut Motion, window: Window, now: f64) -> ([i32; 4], bool) {
        seen_while(motion, window, now, NOBODY)
    }

    fn seen_while(motion: &mut Motion, window: Window, now: f64, by: HWND) -> ([i32; 4], bool) {
        let mut list = [window];
        let on_the_way = motion.step(&mut list, HashSet::from([7]), now, by);
        let [Window { rect, frame, .. }] = list;
        // The picture keeps its size, and its place in the frame.
        assert_eq!((frame.left - rect.left, frame.top - rect.top), (8, 0));
        assert_eq!(rect.right - rect.left, window.size.0 + 16);
        let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
        ([frame.left, frame.top, w, h], on_the_way)
    }

    #[test]
    fn a_jump_follows_the_curve() {
        let mut motion = Motion::default();
        let (old, new) = (at(100, 100, 400, 300), at(1100, 200, 800, 100));
        assert_eq!(seen(&mut motion, old, 1.0), ([100, 100, 400, 300], false));
        assert_eq!(seen(&mut motion, new, 2.0), ([100, 100, 400, 300], true));
        // Points of cubic-bezier(0.17, 0, 0.11, 1), calculated elsewhere.
        for (t, y) in [(0.1, 0.1481), (0.3, 0.6287), (0.5, 0.8497), (0.8, 0.981)] {
            let (place, on_the_way) = seen(&mut motion, new, 2.0 + 0.25 * t);
            let wanted = [
                100.0 + 1000.0 * y,
                100.0 + 100.0 * y,
                400.0 + 400.0 * y,
                300.0 - 200.0 * y,
            ];
            assert!(on_the_way);
            for (seen, wanted) in place.into_iter().zip(wanted) {
                assert!(
                    (seen as f32 - wanted).abs() < 3.0,
                    "{place:?}, not {wanted}, at {t}"
                );
            }
        }
        assert_eq!(seen(&mut motion, new, 2.25), ([1100, 200, 800, 100], false));
    }

    #[test]
    fn its_picture_grows_two_frames_later() {
        let mut motion = Motion::default();
        for (now, window, wanted) in [
            (1.0, at(0, 0, 400, 300), (400, 300)),
            (2.0, at(0, 0, 800, 100), (400, 100)),
            (2.02, at(0, 0, 800, 100), (400, 100)),
            (2.03, at(0, 0, 800, 100), (800, 100)),
            // Even if it is changed again on the way.
            (2.04, at(0, 0, 900, 300), (800, 100)),
            (2.05, at(0, 0, 900, 300), (800, 100)),
            (2.06, at(0, 0, 900, 300), (900, 300)),
        ] {
            let mut list = [window];
            assert_eq!(
                motion.step(&mut list, HashSet::from([7]), now, NOBODY),
                now > 1.0
            );
            assert_eq!(list[0].size, wanted, "at {now}");
        }
    }

    #[test]
    fn a_window_that_only_moves_keeps_its_size() {
        let mut motion = Motion::default();
        seen(&mut motion, at(101, 700, 403, 301), 1.0);
        let new = at(-350, 13, 403, 301);
        for i in 0..100 {
            let ([.., w, h], _) = seen(&mut motion, new, 2.0 + i as f64 / 400.0);
            assert_eq!((w, h), (403, 301));
        }
    }

    #[test]
    fn a_second_jump_goes_on_from_where_it_is_seen() {
        let mut motion = Motion::default();
        seen(&mut motion, at(0, 0, 400, 300), 1.0);
        seen(&mut motion, at(1000, 0, 800, 300), 2.0);
        let (before, _) = seen(&mut motion, at(1000, 0, 800, 300), 2.0999);
        let back = at(200, 500, 400, 600);
        let (after, _) = seen(&mut motion, back, 2.1);
        for (a, b) in before.into_iter().zip(after) {
            assert!((a - b).abs() <= 2, "from {before:?} to {after:?}");
        }
        assert_eq!(seen(&mut motion, back, 2.35), ([200, 500, 400, 600], false));
    }

    #[test]
    fn many_small_steps_are_followed() {
        let mut motion = Motion::default();
        seen(&mut motion, at(0, 0, 400, 300), 1.0);
        for step in 1..60 {
            let now = 2.0 + step as f64 / 60.0;
            let ([left, ..], on_the_way) = seen(&mut motion, at(step * 20, 0, 400, 300), now);
            let behind = step * 20 - left;
            // The first one alone looked like a jump.
            assert!((0..=20).contains(&behind), "{behind} behind at step {step}");
            assert_eq!(on_the_way, step <= 15, "at step {step}");
            assert!(on_the_way || behind == 0);
        }
    }

    #[test]
    fn what_the_user_drags_is_followed() {
        let mut motion = Motion::default();
        for (i, left) in [0, 500, 900].into_iter().enumerate() {
            let window = at(left, 0, 400, 300);
            let there = ([left, 0, 400, 300], false);
            assert_eq!(
                seen_while(&mut motion, window, 1.0 + i as f64, window.hwnd),
                there
            );
            assert!(!motion.glides(window.hwnd, 1.5 + i as f64, window.hwnd));
            assert!(motion.glides(window.hwnd, 1.5 + i as f64, NOBODY));
        }
        // Then it is let go, and put somewhere else at once.
        let (seen, on_the_way) = seen(&mut motion, at(0, 0, 400, 300), 3.01);
        assert_eq!((seen, on_the_way), ([900, 0, 400, 300], true));
    }

    /// Its place and opacity at a time.
    fn opening(motion: &mut Motion, window: Window, now: f64) -> ([i32; 4], u8, bool) {
        let mut list = [window];
        let on_the_way = motion.step(&mut list, HashSet::from([7]), now, NOBODY);
        let RECT {
            left,
            top,
            right,
            bottom,
        } = list[0].frame;
        (
            [left, top, right - left, bottom - top],
            list[0].alpha,
            on_the_way,
        )
    }

    #[test]
    fn a_new_window_opens() {
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, NOBODY);
        let window = Window {
            alpha: 200,
            ..at(100, 100, 1000, 500)
        };
        for (t, place, alpha) in [
            (0.0, [128, 114, 944, 472], 0),
            // The curve has 0.1481 and 0.8497 here.
            (0.1, [124, 112, 952, 476], 30),
            (0.5, [104, 102, 992, 496], 170),
            (1.0, [100, 100, 1000, 500], 200),
        ] {
            let seen = opening(&mut motion, window, 2.0 + 0.25 * t);
            assert_eq!(seen, (place, alpha, t < 1.0), "at {t}");
        }
        // Put elsewhere in the meantime, it goes there and goes on opening.
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, NOBODY);
        opening(&mut motion, window, 2.0);
        let (before, alpha, _) = opening(&mut motion, window, 2.1);
        let moved = Window {
            alpha: 200,
            ..at(700, 100, 1000, 500)
        };
        assert_eq!(opening(&mut motion, moved, 2.1), (before, alpha, true));
        assert_eq!(opening(&mut motion, moved, 2.25).1, 200);
        assert_eq!(
            opening(&mut motion, moved, 2.35),
            ([700, 100, 1000, 500], 200, false)
        );
    }

    #[test]
    fn what_was_there_does_not_open() {
        let there = ([0, 0, 400, 300], 255, false);
        let window = at(0, 0, 400, 300);
        // When the stage comes.
        let mut motion = Motion::default();
        assert_eq!(opening(&mut motion, window, 1.0), there);
        // Cloaked for a while.
        motion.step(&mut [], HashSet::from([7]), 2.0, NOBODY);
        assert_eq!(opening(&mut motion, window, 3.0), there);
        // Minimized for a while.
        motion.step(&mut [], HashSet::new(), 4.0, NOBODY);
        assert_eq!(opening(&mut motion, window, 5.0).1, 0);
    }

    #[test]
    fn only_a_window_that_was_there_glides() {
        let mut motion = Motion::default();
        seen(&mut motion, at(0, 0, 400, 300), 1.0);
        let there = ([900, 0, 400, 300], false);
        // Another one that got the same handle.
        let other = Window {
            thread: 2,
            ..at(900, 0, 400, 300)
        };
        assert_eq!(seen(&mut motion, other, 2.0), there);
        // Hidden for a while, and shown somewhere else.
        motion.step(&mut [], HashSet::from([7]), 3.0, NOBODY);
        assert_eq!(seen(&mut motion, at(900, 0, 400, 300), 4.0), there);
        // A menu or the like.
        let mut motion = Motion::default();
        for left in [0, 900] {
            let window = Window {
                moves: false,
                ..at(left, 0, 400, 300)
            };
            assert_eq!(
                seen(&mut motion, window, left as f64),
                ([left, 0, 400, 300], false)
            );
        }
    }
}
