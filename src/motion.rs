//! Where windows are shown: a window that jumps to another place or size is seen gliding there, a new one opens, and
//! one that goes closes.
use crate::desktop::Window;
use crate::look::Look;
use crate::overlay::size;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::{HWND, RECT};

/// A window that has rested this long, in seconds, and then changes has jumped. Any other change is one step of many,
/// which somebody else animates.
const REST: f64 = 0.05;
/// How long a window has to keep its size, in seconds, until its newest picture surely shows what it has painted since:
/// there is a new one only every 0.25 s, and some programs show nothing for a while.
const PAINTED: f64 = 0.5;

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
    /// As it really is, or was last, when its place or size last changed, and when its size did.
    window: Window,
    changed: f64,
    resized: f64,
    /// Its real size in the last two steps.
    sizes: [(i32, i32); 2],
    /// How far the sides are seen from the real ones, at the beginning and at the end.
    from: Sides,
    to: Sides,
    begin: f64,
    /// How far they were in the last step.
    last: Sides,
    /// How much of it is seen, likewise.
    opacity: [f32; 2],
    fade: f64,
    /// It has opened or gone since it was last seen as it is.
    zooms: bool,
}

impl Motion {
    /// Changes `windows` from what they are to what is to be seen of them at the time `now`, in seconds. `dragged` is
    /// followed directly. `there` are all windows that have a place on the desktop and have been seen: one that only is
    /// cloaked for a while, as window managers do for their own animations, does not open again. True as long as one is
    /// on its way.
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
            let known = tracks
                .remove(&id)
                .filter(|t| t.window.thread == window.thread);
            let mut track = known.unwrap_or_else(|| {
                let opens = there_before.as_ref().is_some_and(|t| !t.contains(&id));
                Track {
                    window: *window,
                    changed: now,
                    resized: now,
                    sizes: [window.size; 2],
                    from: if opens {
                        inwards(window.frame, window.numbers())
                    } else {
                        [0.0; 4]
                    },
                    to: [0.0; 4],
                    begin: now,
                    last: [0.0; 4],
                    opacity: [if opens { 0.0 } else { 1.0 }, 1.0],
                    fade: now,
                    zooms: opens,
                }
            });
            // Whoever is on the way already goes on from where and how he is seen.
            let before = std::mem::replace(&mut track.window, *window);
            if window.size != before.size {
                track.resized = now;
            }
            let (away, opacity) = (track.away(now), track.opacity(now));
            if window.kept != before.kept {
                track.opacity = [opacity, if window.kept { 0.0 } else { 1.0 }];
                track.fade = now;
                track.zooms = true;
            }
            if window.kept && !before.kept {
                let mut seen = *window;
                show(&mut seen, away);
                let inwards = inwards(seen.frame, seen.numbers());
                track.from = away;
                track.to = std::array::from_fn(|i| away[i] + inwards[i]);
                track.begin = now;
            } else if before.kept && !window.kept || before.frame != window.frame {
                let is_dragged = window.hwnd == dragged;
                let (old, new) = (sides(before.frame), sides(window.frame));
                let moved: Sides = std::array::from_fn(|i| (new[i] - old[i]) as f32);
                let to_go = 1.0 - track.done(track.begin, now);
                if before.kept || track.jumps(now, is_dragged) {
                    track.from = std::array::from_fn(|i| away[i] - moved[i]);
                    track.to = [0.0; 4];
                    track.begin = now;
                } else if to_go > 0.0 {
                    track.from = wait(track.last, away, moved).map(|v| v / to_go);
                }
                // Once it is let go, it jumps if a window manager puts it into its place.
                track.changed = if is_dragged { f64::NEG_INFINITY } else { now };
            }
            let sizes = track.sizes;
            track.sizes = [sizes[1], window.size];
            let (left, opacity) = (track.away(now), track.opacity(now));
            track.last = left;
            track.zooms &= window.kept || left != [0.0; 4];
            window.zooms = track.zooms;
            window.alpha = (window.alpha as f32 * opacity).round() as u8;
            on_the_way |= window.kept || left != [0.0; 4] || opacity < 1.0;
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

    /// Was it on the desktop in the last step, or before the first one?
    pub fn was_there(&self, hwnd: HWND) -> bool {
        let there = self.there.as_ref();
        there.is_none_or(|t| t.contains(&(hwnd.0 as isize)))
    }

    /// What is to be drawn of a window that has gone, until it has closed.
    pub fn kept(&self, hwnd: HWND, now: f64) -> Option<Window> {
        let track = self.windows.get(&(hwnd.0 as isize))?;
        let closed = track.window.kept && track.done(track.begin, now) >= 1.0;
        (!closed).then_some(Window {
            kept: true,
            ..track.window
        })
    }

    /// Can the newest picture of a window cover it if it jumps now?
    pub fn can_cover(&self, hwnd: HWND, now: f64, dragged: HWND) -> bool {
        let track = self.windows.get(&(hwnd.0 as isize));
        track.is_some_and(|t| t.jumps(now, hwnd == dragged) && now - t.resized >= PAINTED)
    }

    /// The size that it got in the step at the time `now`, if there was another one before, and not from the user.
    pub fn resized(&self, hwnd: HWND, now: f64, dragged: HWND) -> Option<(i32, i32)> {
        let track = self.windows.get(&(hwnd.0 as isize))?;
        (track.resized == now && hwnd != dragged).then_some(track.window.size)
    }

    /// Is a window on its way, or would be if it changed now? If not, it is seen as it is.
    pub fn glides(&self, hwnd: HWND, now: f64, dragged: HWND) -> bool {
        let track = self.windows.get(&(hwnd.0 as isize));
        track.is_some_and(|t| t.away(now) != [0.0; 4] || t.jumps(now, hwnd == dragged))
    }
}

impl Track {
    /// Is a change now a jump?
    fn jumps(&self, now: f64, dragged: bool) -> bool {
        now - self.changed >= REST && !dragged
    }

    fn away(&self, now: f64) -> Sides {
        let done = self.done(self.begin, now);
        // Exactly there at the end.
        std::array::from_fn(|i| self.from[i] * (1.0 - done) + self.to[i] * done)
    }

    fn opacity(&self, now: f64) -> f32 {
        let ([from, to], done) = (self.opacity, self.done(self.fade, now));
        from * (1.0 - done) + to * done
    }

    /// How much is done of what began then.
    fn done(&self, begin: f64, now: f64) -> f32 {
        self.window.numbers().done((now - begin) as f32)
    }
}

/// How far the sides are seen from the real ones after those have moved. They were seen `last` far away, and the glide alone
/// would have brought that down to `away`. A window that comes nearer to where it is seen is waited for there: if it was
/// seen going along, it would get to where it has never been.
fn wait(last: Sides, away: Sides, moved: Sides) -> Sides {
    // The middle and the length for themselves, or a window that only moves would change its size.
    let parts = |[left, top, right, bottom]: Sides| {
        [left + right, top + bottom, right - left, bottom - top].map(|v| v / 2.0)
    };
    let (last, away, moved) = (parts(last), parts(away), parts(moved));
    let [x, y, w, h] = std::array::from_fn(|i| {
        if last[i] * moved[i] <= 0.0 {
            return away[i];
        }
        let still = last[i].abs() - moved[i].abs();
        still.clamp(0.0, away[i].abs()).copysign(last[i])
    });
    [x - w, y - h, x + w, y + h]
}

/// How far the sides of a window go in when it closes.
fn inwards(frame: RECT, look: &Look) -> Sides {
    let (w, h) = size(&frame);
    let [x, y] = [w, h].map(|length| length as f32 * (1.0 - look.opening) / 2.0);
    [x, y, -x, -y]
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
    use crate::look::LOOK;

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
            state: None,
            output: 0,
            kept: false,
            zooms: false,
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
    fn a_picture_covers_a_window_that_has_had_the_time_to_paint() {
        let mut motion = Motion::default();
        let can_cover = |motion: &Motion, now| motion.can_cover(HWND(7 as _), now, NOBODY);
        // New, then larger.
        for (now, w) in [(1.0, 400), (2.0, 800)] {
            seen(&mut motion, at(0, 0, w, 300), now);
            assert!(!can_cover(&motion, now + 0.4));
            assert!(can_cover(&motion, now + 0.6));
        }
        // Only elsewhere.
        seen(&mut motion, at(900, 0, 800, 300), 3.0);
        assert!(!can_cover(&motion, 3.04));
        assert!(can_cover(&motion, 3.1));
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
    fn a_window_that_comes_back_is_waited_for() {
        // A window manager puts it where its own animation begins, and brings it from there to where it was, or elsewhere.
        for first in [968, 100] {
            let mut motion = Motion::default();
            let (mut last, _) = seen(&mut motion, at(first, 0, 400, 300), 1.0);
            for i in 0..=15 {
                let left = 968 + (952.0 * (1.0 - i as f32 / 12.0).max(0.0).powi(3)) as i32;
                let (now, _) = seen(&mut motion, at(left, 0, 400, 300), 2.0 + i as f64 / 60.0);
                let between = last[0].min(left)..=last[0].max(left);
                assert!(
                    between.contains(&now[0]),
                    "{now:?} after {last:?}, at {left}"
                );
                assert_eq!(now[2], 400);
                assert!(first != 968 || now[0] == 968, "{now:?} at {left}");
                last = now;
            }
            assert_eq!(last, [968, 0, 400, 300]);
        }
    }

    #[test]
    fn a_window_opens_alike_while_it_is_moved() {
        let [mut stays, mut goes] = [0; 2].map(|_| {
            let mut motion = Motion::default();
            motion.step(&mut [], HashSet::new(), 1.0, NOBODY);
            motion
        });
        for i in 0..20 {
            let now = 2.0 + i as f64 / 60.0;
            let ([x, y, w, h], alpha, _) = opening(&mut stays, at(0, 0, 1000, 500), now);
            let moved = opening(&mut goes, at(-70 * i, 0, 1000, 500), now);
            assert_eq!((moved.0, moved.1), ([x - 70 * i, y, w, h], alpha));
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

    /// All of it is seen then, only smaller.
    #[test]
    fn a_window_zooms_only_while_it_opens_or_closes() {
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, NOBODY);
        let mut zooms = |window: Window, now: f64| {
            let mut list = [window];
            motion.step(&mut list, HashSet::from([7]), now, NOBODY);
            list[0].zooms
        };
        let (small, large) = (at(0, 0, 400, 300), at(0, 0, 800, 300));
        assert!(zooms(small, 2.0) && zooms(small, 2.2));
        assert!(!zooms(small, 2.3) && !zooms(large, 3.0) && !zooms(large, 3.1));
        let gone = Window {
            kept: true,
            ..large
        };
        assert!(zooms(gone, 4.0) && zooms(gone, 4.1));
        // Back again, it does so until it is there.
        assert!(zooms(large, 4.12) && !zooms(large, 4.5));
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
    fn a_window_that_has_gone_closes() {
        let mut motion = Motion::default();
        let window = at(100, 100, 1000, 500);
        opening(&mut motion, window, 1.0);
        let gone = motion.kept(window.hwnd, 2.0).unwrap();
        assert!(gone.kept);
        for (t, place, alpha) in [
            (0.0, [100, 100, 1000, 500], 255),
            // The curve has 0.1481 and 0.8497 here.
            (0.1, [104, 102, 992, 496], 217),
            (0.5, [124, 112, 952, 476], 38),
        ] {
            let now = 2.0 + 0.25 * t;
            assert_eq!(motion.kept(window.hwnd, now), Some(gone));
            assert_eq!(opening(&mut motion, gone, now), (place, alpha, true));
        }
        assert_eq!(motion.kept(window.hwnd, 2.25), None);
        // Back again, it opens from where it is seen.
        let (before, alpha, _) = opening(&mut motion, gone, 2.08);
        let back = opening(&mut motion, window, 2.08);
        assert_eq!(back, (before, alpha, true));
        let there = ([100, 100, 1000, 500], 255, false);
        assert_eq!(opening(&mut motion, window, 2.33), there);
    }

    #[test]
    fn a_window_closes_from_where_it_is_seen() {
        let mut motion = Motion::default();
        seen(&mut motion, at(0, 0, 400, 300), 1.0);
        seen(&mut motion, at(1000, 0, 1000, 300), 2.0);
        let gone = motion.kept(HWND(7 as _), 2.05).unwrap();
        let ([x, _, w, _], ..) = opening(&mut motion, gone, 2.05);
        assert!((400..500).contains(&x) && (600..700).contains(&w));
        // It does not go on to its place.
        let ([x1, _, w1, _], ..) = opening(&mut motion, gone, 2.2999);
        assert!(
            (x1 - x - (w - w1) / 2).abs() <= 1,
            "{x} and {w}, then {x1} and {w1}"
        );
        assert!((w1 as f32 / w as f32 - LOOK.opening).abs() < 0.003);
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
