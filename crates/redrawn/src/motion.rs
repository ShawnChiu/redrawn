//! Where windows are shown: a window that jumps to another place or size is seen gliding there, a new one opens, and
//! one that goes closes.
use crate::act::Doing;
use crate::desktop::Window;
use crate::look::{Act, Far};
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

/// From where to where something is on its way, since when, and which of the animations that is.
struct Way<T> {
    act: Act,
    begin: f64,
    from: T,
    to: T,
}

struct Track {
    /// As it really is, or was last, when its place or size last changed, and when its size did.
    window: Window,
    changed: f64,
    resized: f64,
    /// Its real size in the last two steps.
    sizes: [(i32, i32); 2],
    /// How far the sides are seen from the real ones.
    sides: Way<Sides>,
    /// How much more or less that is since then, because the real ones went on.
    more: (Sides, f64),
    /// How far they were in the last step.
    last: Sides,
    /// How much of it is seen.
    opacity: Way<f32>,
    /// It has opened or gone since it was last seen as it is.
    zooms: bool,
    /// How far it is with what a file draws, and where it was when that began.
    own: Option<(Way<f32>, RECT)>,
}

impl Motion {
    /// Changes `windows` from what they are to what is to be seen of them at the time `seen`, in seconds. What has changed
    /// has done so at the time `now`, which is the same for every monitor. `dragged` is followed directly. `there` are all windows that have a place on the desktop and have been seen: one that only is
    /// cloaked for a while, as window managers do for their own animations, does not open again. True as long as one is
    /// on its way.
    pub fn step(
        &mut self,
        windows: &mut [Window],
        there: HashSet<isize>,
        now: f64,
        seen: f64,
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
                Track::new(window.clone(), opens, now)
            });
            // Whoever is on the way already goes on from where and how he is seen.
            let before = std::mem::replace(&mut track.window, window.clone());
            if window.size != before.size {
                track.resized = now;
            }
            let (away, opacity) = (track.away(now), track.opacity(now));
            let act = if window.kept { Act::Close } else { Act::Open };
            let closing = window.far(Act::Close);
            if window.kept != before.kept {
                let (is_own, is_open) = (window.has_file(act), track.is_open(now));
                // Without a file, there is no other way to go on from where one has opened it to.
                let from = opacity * if is_own { 1.0 } else { is_open.clamp(0.0, 1.0) };
                let [seen, open] = if window.kept {
                    [closing.opacity.min(from), 0.0]
                } else {
                    [1.0; 2]
                };
                track.opacity = Way {
                    act,
                    begin: now,
                    from,
                    to: seen,
                };
                track.zooms = true;
                let way = Way {
                    act,
                    begin: now,
                    from: is_open,
                    to: open,
                };
                track.own = is_own.then_some((way, window.frame));
            }
            if window.kept && !before.kept {
                let mut seen = window.clone();
                show(&mut seen, away);
                track.go(Act::Close, now, away, added(away, far(&seen, &closing)));
            } else if before.kept && !window.kept || before.frame != window.frame {
                let is_dragged = window.hwnd == dragged;
                let (old, new) = (sides(before.frame), sides(window.frame));
                let moved: Sides = std::array::from_fn(|i| (new[i] - old[i]) as f32);
                if before.kept || track.jumps(now, is_dragged) {
                    let from = added(away, moved.map(|v| -v));
                    let [left, top, right, bottom] = from;
                    let act = if before.kept {
                        Act::Open
                    } else if (right - left).abs() >= 0.5 || (bottom - top).abs() >= 0.5 {
                        Act::Resize
                    } else {
                        Act::Move
                    };
                    track.go(act, now, from, [0.0; 4]);
                    // What opens goes on with that.
                    let opens = track.own.as_ref().is_some_and(|(o, _)| o.act == Act::Open);
                    if !opens {
                        let mut seen = before;
                        show(&mut seen, away);
                        let way = Way {
                            act,
                            begin: now,
                            from: 0.0,
                            to: 1.0,
                        };
                        let is_own = act == Act::Move && window.has_file(act);
                        track.own = is_own.then_some((way, seen.frame));
                    }
                } else if !track.is_over(&track.sides, now) {
                    let away = wait(track.last, away, moved);
                    track.more = ([0.0; 4], now);
                    let alone = track.away(now).map(|v| -v);
                    track.more = (added(away, alone), now);
                }
                // Once it is let go, it jumps if a window manager puts it into its place.
                track.changed = if is_dragged { f64::NEG_INFINITY } else { now };
            }
            let sizes = track.sizes;
            track.sizes = [sizes[1], window.size];
            let (left, opacity) = (track.away(seen), track.opacity(seen));
            let goes = window.kept || !track.is_over(&track.sides, seen);
            track.last = left;
            track.zooms &= goes;
            window.zooms = track.zooms;
            window.alpha = (window.alpha as f32 * opacity).round() as u8;
            on_the_way |= goes || !track.is_over(&track.opacity, seen);
            window.doing = track.doing(seen);
            if window.doing.is_none() {
                track.own = None;
            }
            if goes {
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
        let closed = match track.window.kept {
            true => track.is_over(&track.sides, now),
            false => !track.takes_time(Act::Close),
        };
        (!closed).then_some(Window {
            kept: true,
            ..track.window.clone()
        })
    }

    /// Can the newest picture of a window cover it if it jumps now?
    pub fn can_cover(&self, hwnd: HWND, now: f64, dragged: HWND) -> bool {
        let track = self.windows.get(&(hwnd.0 as isize));
        track.is_some_and(|t| t.resizes(now, hwnd == dragged) && now - t.resized >= PAINTED)
    }

    /// The size that it got in the step at the time `now`, if there was another one before, and not from the user.
    pub fn resized(&self, hwnd: HWND, now: f64, dragged: HWND) -> Option<(i32, i32)> {
        let track = self.windows.get(&(hwnd.0 as isize))?;
        (track.resized == now && hwnd != dragged).then_some(track.window.size)
    }

    /// Is a window on its way, or would be if its size changed now? If not, it is seen as it is.
    pub fn glides(&self, hwnd: HWND, now: f64, dragged: HWND) -> bool {
        let track = self.windows.get(&(hwnd.0 as isize));
        track.is_some_and(|t| !t.is_over(&t.sides, now) || t.resizes(now, hwnd == dragged))
    }
}

impl Track {
    /// Of a window that is first seen now.
    fn new(window: Window, opens: bool, now: f64) -> Self {
        let opening = window.far(Act::Open);
        // What does not open has done so long ago.
        let begin = if opens { now } else { f64::NEG_INFINITY };
        Self {
            changed: now,
            resized: now,
            sizes: [window.size; 2],
            sides: Way {
                act: Act::Open,
                begin,
                from: far(&window, &opening),
                to: [0.0; 4],
            },
            more: ([0.0; 4], begin),
            last: [0.0; 4],
            opacity: Way {
                act: Act::Open,
                begin,
                from: opening.opacity,
                to: 1.0,
            },
            zooms: opens,
            own: (opens && window.has_file(Act::Open)).then_some((
                Way {
                    act: Act::Open,
                    begin,
                    from: 0.0,
                    to: 1.0,
                },
                window.frame,
            )),
            window,
        }
    }

    fn go(&mut self, act: Act, begin: f64, from: Sides, to: Sides) {
        self.sides = Way {
            act,
            begin,
            from,
            to,
        };
        self.more = ([0.0; 4], begin);
    }

    /// Is a change now a jump?
    fn jumps(&self, now: f64, dragged: bool) -> bool {
        now - self.changed >= REST && !dragged
    }

    /// Would its size be seen changing now?
    fn resizes(&self, now: f64, dragged: bool) -> bool {
        self.jumps(now, dragged) && self.takes_time(Act::Resize)
    }

    fn takes_time(&self, act: Act) -> bool {
        self.window.chosen().change(act).time() > 0.0
    }

    fn is_over<T>(&self, way: &Way<T>, now: f64) -> bool {
        (now - way.begin) as f32 >= self.window.chosen().change(way.act).time()
    }

    fn away(&self, now: f64) -> Sides {
        let Way {
            act,
            begin,
            from,
            to,
        } = self.sides;
        if self.is_over(&self.sides, now) {
            return to; // Exactly there.
        }
        let change = self.window.chosen().change(act);
        let done = change.done((now - begin) as f32);
        let left = |at: f64| change.left((at - begin) as f32).max(f32::MIN_POSITIVE);
        let (more, since) = self.more;
        let part = left(now) / left(since);
        std::array::from_fn(|i| from[i] * (1.0 - done) + to[i] * done + more[i] * part)
    }

    fn opacity(&self, now: f64) -> f32 {
        let Way {
            act,
            begin,
            from,
            to,
        } = self.opacity;
        let done = self.window.chosen().change(act);
        let done = done.faded((now - begin) as f32);
        from * (1.0 - done) + to * done
    }

    /// What a file is to draw now.
    fn doing(&self, now: f64) -> Option<Doing> {
        let (way, before) = self.own.as_ref().filter(|(w, _)| !self.is_over(w, now))?;
        let time = (now - way.begin) as f32;
        let done = self.window.chosen().change(way.act).done(time);
        Some(Doing {
            act: way.act,
            progress: way.from * (1.0 - done) + way.to * done,
            time,
            from: *before,
            to: self.window.frame,
        })
    }

    /// How far a file has opened it, from 0 to 1.
    fn is_open(&self, now: f64) -> f32 {
        let doing = self.doing(now).filter(|doing| doing.act != Act::Move);
        doing.map_or(1.0, |doing| doing.progress)
    }
}

fn added(a: Sides, b: Sides) -> Sides {
    std::array::from_fn(|i| a[i] + b[i])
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

/// Where the sides of a window are when it begins to open, or has closed, as seen from where they are in between.
fn far(window: &Window, far: &Far) -> Sides {
    let (w, h) = size(&window.frame);
    let [x, y] = [w, h].map(|length| length as f32 * (1.0 - far.size) / 2.0);
    let scale = window.state.as_ref().map_or(1.0, |state| state.scale());
    let [across, down] = far.away.map(|v| v * scale);
    [across + x, down + y, across - x, down - y]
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
    use crate::look::{Change, LOOK, Look, State, Style, THERE};
    use redrawn_config::curve::Curve;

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
            files: [false; 4],
            doing: None,
            covered: None,
            pretends: false,
        }
    }

    /// Where a window is seen: left, top, width and height. And whether it is on its way.
    fn seen(motion: &mut Motion, window: &Window, now: f64) -> ([i32; 4], bool) {
        seen_while(motion, window, now, NOBODY)
    }

    fn seen_while(motion: &mut Motion, window: &Window, now: f64, by: HWND) -> ([i32; 4], bool) {
        let mut list = [window.clone()];
        let on_the_way = motion.step(&mut list, HashSet::from([7]), now, now, by);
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
        assert_eq!(seen(&mut motion, &old, 1.0), ([100, 100, 400, 300], false));
        assert_eq!(seen(&mut motion, &new, 2.0), ([100, 100, 400, 300], true));
        // Points of cubic-bezier(0.17, 0, 0.11, 1), calculated elsewhere.
        for (t, y) in [(0.1, 0.1481), (0.3, 0.6287), (0.5, 0.8497), (0.8, 0.981)] {
            let (place, on_the_way) = seen(&mut motion, &new, 2.0 + 0.25 * t);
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
        assert_eq!(
            seen(&mut motion, &new, 2.25),
            ([1100, 200, 800, 100], false)
        );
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
            let mut list = [window.clone()];
            assert_eq!(
                motion.step(&mut list, HashSet::from([7]), now, now, NOBODY),
                now > 1.0
            );
            assert_eq!(list[0].size, wanted, "at {now}");
        }
    }

    #[test]
    fn a_window_that_only_moves_keeps_its_size() {
        let mut motion = Motion::default();
        seen(&mut motion, &at(101, 700, 403, 301), 1.0);
        let new = at(-350, 13, 403, 301);
        for i in 0..100 {
            let ([.., w, h], _) = seen(&mut motion, &new, 2.0 + i as f64 / 400.0);
            assert_eq!((w, h), (403, 301));
        }
    }

    #[test]
    fn a_second_jump_goes_on_from_where_it_is_seen() {
        let mut motion = Motion::default();
        seen(&mut motion, &at(0, 0, 400, 300), 1.0);
        seen(&mut motion, &at(1000, 0, 800, 300), 2.0);
        let (before, _) = seen(&mut motion, &at(1000, 0, 800, 300), 2.0999);
        let back = at(200, 500, 400, 600);
        let (after, _) = seen(&mut motion, &back, 2.1);
        for (a, b) in before.into_iter().zip(after) {
            assert!((a - b).abs() <= 2, "from {before:?} to {after:?}");
        }
        assert_eq!(
            seen(&mut motion, &back, 2.35),
            ([200, 500, 400, 600], false)
        );
    }

    #[test]
    fn a_picture_covers_a_window_that_has_had_the_time_to_paint() {
        let mut motion = Motion::default();
        let can_cover = |motion: &Motion, now| motion.can_cover(HWND(7 as _), now, NOBODY);
        // New, then larger.
        for (now, w) in [(1.0, 400), (2.0, 800)] {
            seen(&mut motion, &at(0, 0, w, 300), now);
            assert!(!can_cover(&motion, now + 0.4));
            assert!(can_cover(&motion, now + 0.6));
        }
        // Only elsewhere.
        seen(&mut motion, &at(900, 0, 800, 300), 3.0);
        assert!(!can_cover(&motion, 3.04));
        assert!(can_cover(&motion, 3.1));
    }

    #[test]
    fn many_small_steps_are_followed() {
        let mut motion = Motion::default();
        seen(&mut motion, &at(0, 0, 400, 300), 1.0);
        for step in 1..60 {
            let now = 2.0 + step as f64 / 60.0;
            let ([left, ..], on_the_way) = seen(&mut motion, &at(step * 20, 0, 400, 300), now);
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
            let (mut last, _) = seen(&mut motion, &at(first, 0, 400, 300), 1.0);
            for i in 0..=15 {
                let left = 968 + (952.0 * (1.0 - i as f32 / 12.0).max(0.0).powi(3)) as i32;
                let (now, _) = seen(&mut motion, &at(left, 0, 400, 300), 2.0 + i as f64 / 60.0);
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
            motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
            motion
        });
        for i in 0..20 {
            let now = 2.0 + i as f64 / 60.0;
            let ([x, y, w, h], alpha, _) = opening(&mut stays, &at(0, 0, 1000, 500), now);
            let moved = opening(&mut goes, &at(-70 * i, 0, 1000, 500), now);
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
                seen_while(&mut motion, &window, 1.0 + i as f64, window.hwnd),
                there
            );
            assert!(!motion.glides(window.hwnd, 1.5 + i as f64, window.hwnd));
            assert!(motion.glides(window.hwnd, 1.5 + i as f64, NOBODY));
        }
        // Then it is let go, and put somewhere else at once.
        let (seen, on_the_way) = seen(&mut motion, &at(0, 0, 400, 300), 3.01);
        assert_eq!((seen, on_the_way), ([900, 0, 400, 300], true));
    }

    /// Its place and opacity at a time.
    fn opening(motion: &mut Motion, window: &Window, now: f64) -> ([i32; 4], u8, bool) {
        let mut list = [window.clone()];
        let on_the_way = motion.step(&mut list, HashSet::from([7]), now, now, NOBODY);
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
        motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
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
            let seen = opening(&mut motion, &window, 2.0 + 0.25 * t);
            assert_eq!(seen, (place, alpha, t < 1.0), "at {t}");
        }
        // Put elsewhere in the meantime, it goes there and goes on opening.
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
        opening(&mut motion, &window, 2.0);
        let (before, alpha, _) = opening(&mut motion, &window, 2.1);
        let moved = Window {
            alpha: 200,
            ..at(700, 100, 1000, 500)
        };
        assert_eq!(opening(&mut motion, &moved, 2.1), (before, alpha, true));
        assert_eq!(opening(&mut motion, &moved, 2.25).1, 200);
        assert_eq!(
            opening(&mut motion, &moved, 2.35),
            ([700, 100, 1000, 500], 200, false)
        );
    }

    /// All of it is seen then, only smaller.
    #[test]
    fn a_window_zooms_only_while_it_opens_or_closes() {
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
        let mut zooms = |window: &Window, now: f64| {
            let mut list = [window.clone()];
            motion.step(&mut list, HashSet::from([7]), now, now, NOBODY);
            list[0].zooms
        };
        let (small, large) = (at(0, 0, 400, 300), at(0, 0, 800, 300));
        assert!(zooms(&small, 2.0) && zooms(&small, 2.2));
        assert!(!zooms(&small, 2.3) && !zooms(&large, 3.0) && !zooms(&large, 3.1));
        let gone = Window {
            kept: true,
            ..large.clone()
        };
        assert!(zooms(&gone, 4.0) && zooms(&gone, 4.1));
        // Back again, it does so until it is there.
        assert!(zooms(&large, 4.12) && !zooms(&large, 4.5));
    }

    /// One whose changes are as `look` says.
    fn with(look: Look, window: Window) -> Window {
        let state = State {
            dpi: 192,
            ..State::of(look)
        };
        Window {
            state: Some(state),
            ..window
        }
    }

    fn change(time: f32, curve: &str) -> Change {
        Change {
            style: Style::BuiltIn,
            time,
            curve: Curve::named(curve).unwrap(),
        }
    }

    #[test]
    fn each_change_has_a_time_and_a_curve_of_its_own() {
        let look = Look {
            open: change(0.8, "linear"),
            opening: Far {
                size: 1.0,
                away: [0.0, 50.0],
                opacity: 0.5,
            },
            shift: change(0.4, "linear"),
            resize: change(0.2, "ease-in"),
            close: change(0.1, "linear"),
            closing: Far {
                size: 2.0,
                away: [-10.0, 0.0],
                opacity: 0.2,
            },
            ..LOOK.clone()
        };
        let place = |left, w| with(look.clone(), at(left, 0, w, 300));
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
        // From below, and twice as far on a screen with twice as many pixels.
        for (after, top, alpha) in [(0.0, 100, 128), (0.2, 75, 159), (0.6, 25, 223)] {
            let seen = opening(&mut motion, &place(0, 400), 2.0 + after);
            assert_eq!(seen, ([0, top, 400, 300], alpha, true), "after {after}");
        }
        let there = |left, w| ([left, 0, w, 300], 255, false);
        assert_eq!(opening(&mut motion, &place(0, 400), 2.8), there(0, 400));
        for (after, left) in [(0.0, 0), (0.1, 200), (0.3, 600)] {
            let (seen, _, goes) = opening(&mut motion, &place(800, 400), 3.0 + after);
            assert_eq!((seen, goes), ([left, 0, 400, 300], true), "after {after}");
        }
        assert_eq!(opening(&mut motion, &place(800, 400), 3.4), there(800, 400));
        // In the time of the size, even if it goes elsewhere too.
        let (seen, _, goes) = opening(&mut motion, &place(0, 800), 4.0);
        assert_eq!((seen, goes), ([800, 0, 400, 300], true));
        let ([left, _, w, _], ..) = opening(&mut motion, &place(0, 800), 4.1);
        assert!((547..=549).contains(&left) && (525..=527).contains(&w));
        assert_eq!(opening(&mut motion, &place(0, 800), 4.2), there(0, 800));
        let gone = motion.kept(HWND(7 as _), 5.0).unwrap();
        opening(&mut motion, &gone, 5.0);
        let seen = opening(&mut motion, &gone, 5.05);
        assert_eq!(seen, ([-210, -75, 1200, 450], 153, true));
        assert!(motion.kept(HWND(7 as _), 5.09).is_some());
        assert_eq!(motion.kept(HWND(7 as _), 5.1), None);
    }

    #[test]
    fn what_has_no_style_is_done_at_once() {
        let none = Change {
            style: Style::None,
            ..LOOK.open.clone()
        };
        let look = Look {
            open: none.clone(),
            close: none.clone(),
            shift: none.clone(),
            ..LOOK.clone()
        };
        let place = |left, w| with(look.clone(), at(left, 0, w, 300));
        let there = |left, w| ([left, 0, w, 300], 255, false);
        let mut motion = Motion::default();
        motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
        assert_eq!(opening(&mut motion, &place(0, 400), 2.0), there(0, 400));
        assert_eq!(opening(&mut motion, &place(900, 400), 3.0), there(900, 400));
        // Only this one is left.
        assert!(motion.glides(HWND(7 as _), 4.0, NOBODY));
        let (seen, _, goes) = opening(&mut motion, &place(900, 800), 4.0);
        assert_eq!((seen, goes), ([900, 0, 400, 300], true));
        assert_eq!(motion.kept(HWND(7 as _), 5.0), None);
        let look = Look {
            resize: none,
            ..LOOK.clone()
        };
        let place = |left, w| with(look.clone(), at(left, 0, w, 300));
        let mut motion = Motion::default();
        opening(&mut motion, &place(0, 400), 1.0);
        for at in [1.5, 2.0] {
            assert!(!motion.glides(HWND(7 as _), at, NOBODY));
            assert!(!motion.can_cover(HWND(7 as _), at, NOBODY));
        }
        assert_eq!(opening(&mut motion, &place(0, 800), 2.0), there(0, 800));
        assert!(opening(&mut motion, &place(900, 800), 3.0).2);
    }

    #[test]
    fn a_window_may_go_beyond_its_place_and_come_back() {
        for (curve, most) in [("overshoot", 1.098), ("spring", 1.163)] {
            let look = Look {
                shift: change(1.0, curve),
                resize: change(1.0, curve),
                ..LOOK.clone()
            };
            let mut motion = Motion::default();
            seen(&mut motion, &with(look.clone(), at(0, 0, 400, 300)), 1.0);
            let all: Vec<_> = (0..200)
                .map(|i| {
                    let window = with(look.clone(), at(1000, 0, 800, 300));
                    let (place, goes) = seen(&mut motion, &window, 2.0 + i as f64 / 200.0);
                    // It is still on its way when it comes by.
                    assert!(goes, "{curve}: {place:?} in step {i}");
                    place
                })
                .collect();
            let far = all.iter().map(|place| place[0]).max().unwrap();
            let wide = all.iter().map(|place| place[2]).max().unwrap();
            assert!((far as f32 - 1000.0 * most).abs() < 5.0, "{curve}: {far}");
            let wanted = 400.0 + 400.0 * most;
            assert!((wide as f32 - wanted).abs() < 5.0, "{curve}: {wide}");
            let there = ([1000, 0, 800, 300], false);
            let window = with(look, at(1000, 0, 800, 300));
            assert_eq!(seen(&mut motion, &window, 3.0), there);
        }
    }

    #[test]
    fn a_window_with_any_curve_is_followed_while_somebody_else_moves_it() {
        for curve in ["smooth", "linear", "overshoot", "spring", "bounce"] {
            let look = Look {
                shift: change(0.5, curve),
                ..LOOK.clone()
            };
            let mut motion = Motion::default();
            seen(&mut motion, &with(look.clone(), at(0, 0, 400, 300)), 1.0);
            for step in 1..90 {
                let now = 2.0 + step as f64 / 60.0;
                let left = (step * 20).min(1000);
                let window = with(look.clone(), at(left, 0, 400, 300));
                let ([x, _, w, _], goes) = seen(&mut motion, &window, now);
                assert!(
                    (x - left).abs() <= 20 && w == 400,
                    "{curve}: {x}, not {left}"
                );
                assert_eq!(goes, step <= 30, "{curve}: step {step}");
            }
        }
    }

    #[test]
    fn what_was_there_does_not_open() {
        let there = ([0, 0, 400, 300], 255, false);
        let window = at(0, 0, 400, 300);
        // When the stage comes.
        let mut motion = Motion::default();
        assert_eq!(opening(&mut motion, &window, 1.0), there);
        // Cloaked for a while.
        motion.step(&mut [], HashSet::from([7]), 2.0, 2.0, NOBODY);
        assert_eq!(opening(&mut motion, &window, 3.0), there);
        // Minimized for a while.
        motion.step(&mut [], HashSet::new(), 4.0, 4.0, NOBODY);
        assert_eq!(opening(&mut motion, &window, 5.0).1, 0);
    }

    #[test]
    fn a_window_that_has_gone_closes() {
        let mut motion = Motion::default();
        let window = at(100, 100, 1000, 500);
        opening(&mut motion, &window, 1.0);
        let gone = motion.kept(window.hwnd, 2.0).unwrap();
        assert!(gone.kept);
        for (t, place, alpha) in [
            (0.0, [100, 100, 1000, 500], 255),
            // The curve has 0.1481 and 0.8497 here.
            (0.1, [104, 102, 992, 496], 217),
            (0.5, [124, 112, 952, 476], 38),
        ] {
            let now = 2.0 + 0.25 * t;
            assert_eq!(motion.kept(window.hwnd, now).as_ref(), Some(&gone));
            assert_eq!(opening(&mut motion, &gone, now), (place, alpha, true));
        }
        assert_eq!(motion.kept(window.hwnd, 2.25), None);
        // Back again, it opens from where it is seen.
        let (before, alpha, _) = opening(&mut motion, &gone, 2.08);
        let back = opening(&mut motion, &window, 2.08);
        assert_eq!(back, (before, alpha, true));
        let there = ([100, 100, 1000, 500], 255, false);
        assert_eq!(opening(&mut motion, &window, 2.33), there);
    }

    #[test]
    fn a_window_goes_on_as_open_as_it_was_whatever_draws_it() {
        for (opens, closes) in [(true, true), (true, false), (false, true), (false, false)] {
            let of = |own: bool| {
                let style = if own {
                    Style::Own("own.hlsl".into())
                } else {
                    Style::BuiltIn
                };
                let far = Far {
                    opacity: own as u8 as f32,
                    ..THERE
                };
                let change = Change {
                    style,
                    ..change(1.0, "linear")
                };
                (change, far)
            };
            let ((open, opening), (close, closing)) = (of(opens), of(closes));
            let look = Look {
                open,
                opening,
                close,
                closing,
                ..LOOK.clone()
            };
            let window = Window {
                files: [opens, closes, false, false],
                ..with(look, at(0, 0, 400, 300))
            };
            let mut motion = Motion::default();
            motion.step(&mut [], HashSet::new(), 1.0, 1.0, NOBODY);
            for (now, kept, wanted) in [
                (2.0, false, 0.0),
                (2.4, false, 0.4),
                (2.4, true, 0.4),
                (2.65, true, 0.3),
                (2.65, false, 0.3),
                (2.9, false, 0.475),
                (2.9, true, 0.475),
                (2.9, false, 0.475),
                (3.9, false, 1.0),
            ] {
                let window = if kept {
                    motion.kept(window.hwnd, now).unwrap()
                } else {
                    window.clone()
                };
                let mut list = [window];
                motion.step(&mut list, HashSet::from([7]), now, now, NOBODY);
                let drawn = list[0].doing.map_or(1.0, |doing| doing.progress);
                let seen = drawn * list[0].alpha as f32 / 255.0;
                assert!(
                    (seen - wanted).abs() < 0.01,
                    "{opens} {closes}: {seen}, not {wanted}, at {now}"
                );
            }
        }
    }

    #[test]
    fn a_window_closes_from_where_it_is_seen() {
        let mut motion = Motion::default();
        seen(&mut motion, &at(0, 0, 400, 300), 1.0);
        seen(&mut motion, &at(1000, 0, 1000, 300), 2.0);
        let gone = motion.kept(HWND(7 as _), 2.05).unwrap();
        let ([x, _, w, _], ..) = opening(&mut motion, &gone, 2.05);
        assert!((400..500).contains(&x) && (600..700).contains(&w));
        // It does not go on to its place.
        let ([x1, _, w1, _], ..) = opening(&mut motion, &gone, 2.2999);
        assert!(
            (x1 - x - (w - w1) / 2).abs() <= 1,
            "{x} and {w}, then {x1} and {w1}"
        );
        assert!((w1 as f32 / w as f32 - LOOK.closing.size).abs() < 0.003);
    }

    #[test]
    fn only_a_window_that_was_there_glides() {
        let mut motion = Motion::default();
        seen(&mut motion, &at(0, 0, 400, 300), 1.0);
        let there = ([900, 0, 400, 300], false);
        // Another one that got the same handle.
        let other = Window {
            thread: 2,
            ..at(900, 0, 400, 300)
        };
        assert_eq!(seen(&mut motion, &other, 2.0), there);
        // Hidden for a while, and shown somewhere else.
        motion.step(&mut [], HashSet::from([7]), 3.0, 3.0, NOBODY);
        assert_eq!(seen(&mut motion, &at(900, 0, 400, 300), 4.0), there);
        // A menu or the like.
        let mut motion = Motion::default();
        for left in [0, 900] {
            let window = Window {
                moves: false,
                ..at(left, 0, 400, 300)
            };
            assert_eq!(
                seen(&mut motion, &window, left as f64),
                ([left, 0, 400, 300], false)
            );
        }
    }
}
