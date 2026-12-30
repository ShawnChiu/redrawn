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
    /// The size that it has got, and since when.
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
    /// Of a window that has got the size `to`.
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

    /// How much of the frame there are contents for, with the new ones that there will be.
    pub fn reach(&self) -> (i32, i32) {
        larger(self.seen.size, self.to)
    }

    /// Leaves what is still seen of them as it is, for the window has got yet another size. False if they have been there for
    /// too long.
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

    /// Takes note of what the newest picture of the window is like. True once nobody waits for new contents any longer.
    pub fn look(&mut self, newest: Option<Seen>, blank: Blank, now: f64, look: &Look) -> bool {
        let newest = newest.filter(|new| new.size == self.to);
        let is_blank = newest.is_some_and(|new| !new.can_tell());
        let was_blank = is_blank || blank.has_come(self.to, self.since);
        self.emptied |= self.seen.can_tell() && was_blank;
        let is_new = newest.is_some_and(|new| new.is_painted_since(&self.seen, self.emptied));
        self.wait(is_new || self.same, now, look);
        now >= self.end_of_wait(look)
    }

    /// How much is seen of them.
    pub fn opacity(&self, now: f64, look: &Look) -> f32 {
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
