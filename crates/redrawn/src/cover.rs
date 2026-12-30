//! When the old contents that lie over a window with a new size give way to what its program paints for that. Knows nothing of
//! how they are drawn.
use crate::capture::Seen;
use crate::files::larger;
use crate::look::Look;
use std::time::Instant;

/// How long the old contents of a window stay as they are after its size has changed, in seconds. Somebody who animates that
/// has changed it again by then, and most programs have begun to paint.
const HOLD: f64 = 0.024;
/// How long they fade at least, as a part of the animation. Usually they are gone together with that.
const FADE: f64 = 0.4;
/// For which part of it they wait for the program to paint new ones if one cannot tell when it has.
const PATIENCE: f64 = 0.4;
/// How long they stay at most, in seconds, or a window that changes its size all the time would never be seen.
const LONGEST: f64 = 0.5;
/// How long after a new one of DWM's pictures was put on the stage it can be relied on, in seconds. When the computer is busy,
/// there is nothing to see of it for a quarter of a second at worst.
const LATE: f32 = 0.3;

/// The last picture of a window with too little in it to tell anything: its size, and when it came. The next one may come
/// before anybody has looked at it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Blank(Option<((i32, i32), Instant)>);

impl Blank {
    /// Takes note of a picture that has come.
    pub fn note(&mut self, seen: &Seen, at: Instant) {
        if !seen.can_tell() {
            self.0 = Some((seen.size, at));
        }
    }

    /// Has there been one of this size since then?
    fn has_come(&self, size: (i32, i32), since: Instant) -> bool {
        self.0.is_some_and(|(of, at)| of == size && at >= since)
    }
}

/// What a window is covered with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum With {
    /// Its newest contents. Only of them can a file of the user's make something.
    Newest,
    /// The same, if there is such a file. Without it, there is nothing to see.
    Own,
    /// What its shader has drawn last. It is still on the stage.
    Shown,
    /// The picture that lies below DWM's.
    Below,
}

/// A window has another size than when it was drawn last.
#[derive(Clone, Copy)]
pub struct Jump {
    pub from: (i32, i32),
    pub to: (i32, i32),
    /// Its contents stay the same, because it only pretends to change, or did.
    pub same: bool,
    /// The size of the old contents that it is covered with already.
    pub covered: Option<(i32, i32)>,
}

impl Jump {
    /// None if it is not to be covered. `newest` is the size of its newest contents, if there are any.
    pub fn cover(
        &self,
        newest: Option<(i32, i32)>,
        is_shaded: bool,
        has_below: bool,
        look: &Look,
    ) -> Option<With> {
        if self.to == self.from || self.covered == Some(self.from) || !look.snapshot {
            None
        // What came after the jump has the new size, even if there are still the old contents in it.
        } else if self.same {
            newest.map(|_| With::Own)
        } else if newest == Some(self.from) {
            Some(With::Newest)
        } else if is_shaded {
            Some(With::Shown)
        } else {
            has_below.then_some(With::Below)
        }
    }
}

/// What is seen of the old contents of a window in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Covered {
    pub seen: Seen,
    /// The size that the window has got since.
    pub to: (i32, i32),
    pub opacity: f32,
    /// The new ones are there, or nobody waits for them any longer.
    pub is_painted: bool,
}

impl Covered {
    /// How much of the frame there are contents for, with the new ones that there will be.
    pub fn reach(&self) -> (i32, i32) {
        larger(self.seen.size, self.to)
    }
}

/// Of one window. Frames are counted in seconds, and are those that are drawn next: a picture that comes before one of them may
/// still be too late for it. So the time at which a picture came is of another sort, and never compared with them.
pub struct Cover {
    /// What the old contents are.
    pub seen: Seen,
    begin: f64,
    /// When the window got another size since then.
    resized: f64,
    /// How much of them was seen when they were last held.
    most: f32,
    /// When there were new contents for that.
    painted: Option<f64>,
    /// The size that it has got, and when it still had another one. What came later may be of that size already.
    to: (i32, i32),
    since: Instant,
    /// Has there been nothing in the window at that size?
    emptied: bool,
    /// Are they the same, because the window only pretends to change? Then there is no waiting for new ones.
    pub same: bool,
    /// Was that never more than a nudge? Then it takes less time.
    nudged: bool,
    /// If not, it goes all at once after `LATE`.
    pub fades: bool,
}

impl Cover {
    /// Of a window that has got the size `to`, and still had another one at the time `since`.
    pub fn new(seen: Seen, to: (i32, i32), now: f64, since: Instant) -> Self {
        Self {
            seen,
            begin: now,
            resized: now,
            most: 1.0,
            painted: None,
            to,
            since,
            emptied: false,
            same: false,
            nudged: is_nudge(seen.size, to),
            fades: true,
        }
    }

    /// Leaves what is still seen of them as it is, for the window has got yet another size since then. False if they have been
    /// there for too long.
    pub fn hold(&mut self, to: (i32, i32), now: f64, since: Instant, look: &Look) -> bool {
        if now >= self.begin + LONGEST {
            return false;
        }
        self.most = self.opacity(now, look);
        // A window that becomes smaller has been covered before, when it did.
        if self.to != to {
            (self.since, self.emptied) = (since, false);
        }
        (self.resized, self.painted, self.to) = (now, None, to);
        self.nudged &= is_nudge(self.seen.size, to);
        true
    }

    /// Nothing more is to be seen of them.
    pub fn end(&mut self) {
        self.most = 0.0;
    }

    /// What is seen of them now that the newest picture of the window is like that. None once that is nothing.
    pub fn step(
        &mut self,
        newest: Option<Seen>,
        blank: Blank,
        now: f64,
        look: &Look,
    ) -> Option<Covered> {
        let is_painted = self.look(newest, blank, now, look);
        Some(self.covered(is_painted, now, look)).filter(|covered| covered.opacity > 0.0)
    }

    pub fn covered(&self, is_painted: bool, now: f64, look: &Look) -> Covered {
        Covered {
            seen: self.seen,
            to: self.to,
            opacity: self.opacity(now, look),
            is_painted,
        }
    }

    /// Takes note of what the newest picture of the window is like. True once nobody waits for new contents any longer.
    fn look(&mut self, newest: Option<Seen>, blank: Blank, now: f64, look: &Look) -> bool {
        let newest = newest.filter(|new| new.size == self.to);
        let is_blank = newest.is_some_and(|new| !new.can_tell());
        let was_blank = is_blank || blank.has_come(self.to, self.since);
        self.emptied |= self.seen.can_tell() && was_blank;
        let is_new = newest.is_some_and(|new| new.is_painted_since(&self.seen, self.emptied));
        self.wait(is_new || self.same, now, look);
        now >= self.end_of_wait(look)
    }

    /// How much is seen of them.
    fn opacity(&self, now: f64, look: &Look) -> f32 {
        if !self.fades {
            let time = (now - self.begin) as f32;
            return if time < LATE { 1.0 } else { 0.0 };
        }
        let (begin, time) = (self.end_of_wait(look), self.time(look));
        let end = (self.resized + time).max(begin + FADE * time);
        let part = (now - begin) / (end - begin);
        self.most * (1.0 - look.resize.curve.faded(part as f32))
    }

    /// When they begin to fade.
    fn end_of_wait(&self, look: &Look) -> f64 {
        self.painted.unwrap_or(self.latest(look))
    }

    /// When nobody waits for new ones any longer: the window has got there.
    fn latest(&self, look: &Look) -> f64 {
        let part = if self.seen.can_tell() { 1.0 } else { PATIENCE };
        (self.resized + part * self.time(look)).min(self.begin + LONGEST)
    }

    /// Takes note of whether there are new ones. If the window is empty again after that, what is left of these waits.
    fn wait(&mut self, is_painted: bool, now: f64, look: &Look) {
        let waits = now >= self.resized + HOLD && now < self.latest(look);
        if waits && is_painted != self.painted.is_some() {
            self.most = self.opacity(now, look);
            self.painted = is_painted.then_some(now);
        }
    }

    /// How long all of that takes.
    fn time(&self, look: &Look) -> f64 {
        look.resize.time() as f64 * if self.nudged { 0.4 } else { 1.0 }
    }
}

/// Some window managers make a window a pixel smaller and larger again to have it painted. That may leave it empty for a
/// moment, but it should not be seen to stand still.
fn is_nudge((w, h): (i32, i32), (new_w, new_h): (i32, i32)) -> bool {
    (new_w - w).abs().max((new_h - h).abs()) <= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LOOK;
    use std::time::Duration;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn a_window_is_covered_with_contents_from_before_it_jumped() {
        let jump = Jump {
            from: SMALL,
            to: LARGE,
            same: false,
            covered: None,
        };
        let cover = |jump: Jump, newest| {
            [false, true].map(|is_shaded| jump.cover(newest, is_shaded, true, &LOOK))
        };
        let [newest, shown, below] = [With::Newest, With::Shown, With::Below].map(Some);
        assert_eq!(cover(jump, Some(SMALL)), [newest, newest]);
        // One of the new size came after the jump, so there may be nothing in it.
        assert_eq!(cover(jump, Some(LARGE)), [below, shown]);
        assert_eq!(cover(jump, None), [below, shown]);
        assert_eq!(jump.cover(Some(LARGE), false, false, &LOOK), None);
        // The next jump comes while it is still covered, or after another one was drawn.
        for (covered, wanted) in [(SMALL, None), (LARGER, newest)] {
            let covered = Some(covered);
            let jump = Jump { covered, ..jump };
            assert_eq!(jump.cover(Some(SMALL), false, true, &LOOK), wanted);
        }
        let stays = Jump { to: SMALL, ..jump };
        assert_eq!(cover(stays, Some(SMALL)), [None, None]);
        let look = Look {
            snapshot: false,
            ..LOOK.clone()
        };
        assert_eq!(jump.cover(Some(SMALL), false, true, &look), None);
    }

    #[test]
    fn a_window_that_only_pretends_to_jump_is_covered_with_what_is_in_it_now() {
        let jump = Jump {
            from: SMALL,
            to: LARGE,
            same: true,
            covered: None,
        };
        for size in [SMALL, LARGE] {
            assert_eq!(jump.cover(Some(size), false, true, &LOOK), Some(With::Own));
        }
        for is_shaded in [false, true] {
            assert_eq!(jump.cover(None, is_shaded, true, &LOOK), None);
        }
    }

    const SMALL: (i32, i32) = (600, 400);
    const LARGE: (i32, i32) = (1200, 400);
    const LARGER: (i32, i32) = (1500, 400);
    /// So many edges are in the old contents, in new ones that anybody would take for new, and in new ones that are only known
    /// for that if there was nothing in between.
    const MANY: usize = 100;
    const FEW: usize = 10;
    /// How much later than now the frame is that is drawn next.
    const AHEAD: f64 = 0.016;

    fn seen((w, h): (i32, i32), edges: usize) -> Seen {
        Seen {
            size: (w, h),
            solid: RECT {
                right: w,
                bottom: h,
                ..Default::default()
            },
            edges,
            last: (w - 20, h - 20),
            early: false,
        }
    }

    /// A window that has got another size at the time 0. All times are in seconds since then.
    struct Test {
        cover: Cover,
        begin: Instant,
        newest: Option<Seen>,
        blank: Blank,
    }

    impl Test {
        fn new(from: Seen, to: (i32, i32)) -> Self {
            let begin = Instant::now();
            Self {
                cover: Cover::new(from, to, AHEAD, begin),
                begin,
                newest: None,
                blank: Blank::default(),
            }
        }

        fn at(&self, time: f64) -> Instant {
            self.begin + Duration::from_secs_f64(time)
        }

        /// There is a new picture.
        fn comes(&mut self, time: f64, size: (i32, i32), edges: usize) {
            let new = seen(size, edges);
            self.blank.note(&new, self.at(time));
            self.newest = Some(new);
        }

        /// Its size has changed again since the time `since`.
        fn hold(&mut self, time: f64, since: f64, to: (i32, i32)) -> bool {
            let since = self.at(since);
            self.cover.hold(to, time + AHEAD, since, &LOOK)
        }

        /// How much is seen of the old contents.
        fn looks(&mut self, time: f64) -> f32 {
            let now = time + AHEAD;
            self.cover.look(self.newest, self.blank, now, &LOOK);
            self.cover.opacity(now, &LOOK)
        }

        /// The frames in which all of them are seen, and those in which any of them are, from this time on. In seconds.
        fn goes(&mut self, from: f64) -> (f64, f64) {
            let frames = (0..200).map(|i| from + i as f64 / 100.0);
            let all: Vec<_> = frames.map(|time| (time, self.looks(time))).collect();
            assert!(all.is_sorted_by(|a, b| a.1 >= b.1), "{all:?}");
            let last = |least: f32| all.iter().rfind(|(_, much)| *much >= least);
            [last(1.0), last(f32::MIN_POSITIVE)]
                .map(|found| found.map_or(from, |(time, _)| *time))
                .into()
        }
    }

    #[track_caller]
    fn is_about((all, any): (f64, f64), wanted: (f64, f64)) {
        let is_near = |a: f64, b: f64| (a - b).abs() < 0.02;
        assert!(
            is_near(all, wanted.0) && is_near(any, wanted.1),
            "{all:.2} and {any:.2}, not {wanted:?}"
        );
    }

    #[test]
    fn old_contents_wait_for_new_ones() {
        let old = seen(SMALL, MANY);
        assert!(LOOK.resize.time() == 0.25);
        // Gone when the window has got there.
        let mut test = Test::new(old, LARGE);
        test.comes(0.04, LARGE, MANY);
        is_about(test.goes(0.0), (0.03, 0.25));
        // Until then if nothing comes, whether there is no picture at all or none for that size.
        is_about(Test::new(old, LARGE).goes(0.0), (0.25, 0.35));
        let mut test = Test::new(old, LARGE);
        test.comes(0.04, SMALL, MANY);
        is_about(test.goes(0.0), (0.25, 0.35));
        let mut test = Test::new(old, LARGE);
        test.comes(0.04, LARGE, 0);
        is_about(test.goes(0.0), (0.25, 0.35));
        // Not as long if nobody could tell, and not at all if there will be none.
        is_about(Test::new(seen(SMALL, 2), LARGE).goes(0.0), (0.1, 0.25));
        let mut test = Test::new(old, LARGE);
        test.cover.same = true;
        is_about(test.goes(0.0), (0.02, 0.25));
    }

    #[test]
    fn new_contents_that_go_again_are_waited_for() {
        let mut test = Test::new(seen(SMALL, MANY), LARGE);
        test.comes(0.03, LARGE, MANY);
        assert!(test.looks(0.03) == 1.0);
        let part = test.looks(0.1);
        assert!(part > 0.0 && part < 1.0, "{part}");
        test.comes(0.1, LARGE, 0);
        for time in [0.1, 0.15, 0.2] {
            assert_eq!(test.looks(time), part, "at {time}");
        }
    }

    /// There can be another picture before the stage has looked at the one with nothing in it.
    #[test]
    fn nobody_has_to_see_that_a_window_was_empty() {
        for (is_empty, wanted) in [(true, (0.04, 0.25)), (false, (0.25, 0.35))] {
            let mut test = Test::new(seen(SMALL, MANY), LARGE);
            test.looks(0.01);
            if is_empty {
                test.comes(0.03, LARGE, 0);
            }
            test.comes(0.035, LARGE, FEW);
            is_about(test.goes(0.04), wanted);
        }
        // One of another size says nothing.
        let mut test = Test::new(seen(SMALL, MANY), LARGE);
        test.comes(0.03, SMALL, 0);
        test.comes(0.035, LARGE, FEW);
        is_about(test.goes(0.04), (0.25, 0.35));
    }

    /// A window that becomes smaller is covered at once, and the stage hears of its new size once more with the next frame.
    #[test]
    fn a_window_that_was_empty_stays_so_when_its_size_is_told_twice() {
        let mut test = Test::new(seen(LARGE, MANY), SMALL);
        test.comes(0.004, SMALL, 0);
        test.comes(0.008, SMALL, FEW);
        assert!(test.hold(0.01, 0.01, SMALL));
        is_about(test.goes(0.01), (0.03, 0.26));
        // Also if somebody has seen it.
        let mut test = Test::new(seen(LARGE, MANY), SMALL);
        test.comes(0.004, SMALL, 0);
        test.looks(0.005);
        test.comes(0.008, SMALL, FEW);
        assert!(test.hold(0.01, 0.01, SMALL));
        is_about(test.goes(0.01), (0.03, 0.26));
    }

    /// The window can have got its size, been empty and been painted all since the stage looked at the desktop last.
    #[test]
    fn a_window_that_was_empty_before_anybody_knew_its_size_counts_as_such() {
        for (is_empty_at, wanted) in [(0.104, (0.13, 0.36)), (0.09, (0.36, 0.46))] {
            let mut test = Test::new(seen(SMALL, MANY), LARGE);
            test.looks(0.1);
            test.comes(is_empty_at, LARGER, 0);
            test.comes(0.108, LARGER, FEW);
            assert!(test.hold(0.11, 0.1, LARGER));
            is_about(test.goes(0.11), wanted);
        }
    }

    #[test]
    fn a_window_that_never_rests_is_seen_after_half_a_second() {
        let mut test = Test::new(seen(SMALL, MANY), LARGE);
        // Not in the frames in which it begins and ends.
        for i in (1..100).filter(|i| ![50, 74].contains(i)) {
            let time = i as f64 / 100.0;
            let size = (LARGE.0 + i % 7, LARGE.1);
            assert_eq!(test.hold(time, time, size), time < 0.5, "at {time}");
            let much = test.looks(time);
            assert_eq!(much == 1.0, time < 0.5, "{much} at {time}");
            assert_eq!(much > 0.0, time < 0.74, "{much} at {time}");
        }
    }

    #[test]
    fn a_nudge_takes_less_time() {
        let old = seen(SMALL, MANY);
        let nudged = (SMALL.0 - 1, SMALL.1);
        let begin = || {
            let mut test = Test::new(old, nudged);
            test.comes(0.02, nudged, MANY);
            test
        };
        is_about(begin().goes(0.0), (0.02, 0.1));
        let mut test = begin();
        assert!(test.hold(0.04, 0.04, SMALL));
        test.comes(0.05, SMALL, MANY);
        is_about(test.goes(0.04), (0.06, 0.14));
        // It was the beginning of more.
        let mut test = begin();
        assert!(test.hold(0.04, 0.04, LARGE));
        test.comes(0.05, LARGE, MANY);
        is_about(test.goes(0.04), (0.06, 0.29));
    }
}
