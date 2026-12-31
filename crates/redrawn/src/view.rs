//! What is seen of every window in the next frame, made out of plain facts. Nothing here asks Windows or DWM for anything, so
//! that a test can play a whole desktop.
use crate::capture::{Came, Seen};
use crate::close;
use crate::coming::Coming;
use crate::cover::{Blank, Cover, Covered, Jump, With};
use crate::desktop::Window;
use crate::look::Act;
use crate::motion::Motion;
use crate::overlay::size;
use crate::pictures;
use crate::play::Plays;
use crate::turn::{Id, Turns};
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, RECT};

type Place = (RECT, RECT);
/// To cover a window with something, and what is seen of that in the next frame.
pub type Order = (Id, With, Covered);

/// What has to be remembered from one frame to the next.
#[derive(Default)]
pub struct View {
    pub turns: Turns,
    pub plays: Plays,
    pub motion: Motion,
    coming: Coming,
    covers: HashMap<Id, Cover>,
}

/// Times and what the user does.
#[derive(Clone, Copy)]
pub struct Moment {
    /// In seconds, when what has changed has done so, and when the frame is seen. The first one is the same for all monitors,
    /// so that a window on several of them is in one piece. It is not after the other one.
    pub now: f64,
    pub seen: f64,
    /// The present, and when somebody looked at the desktop last. Never to be compared with the other one, see `Cover`.
    pub at: Instant,
    pub since: Instant,
    pub dragged: HWND,
}

/// What is known of a window besides what it is like on the desktop.
#[derive(Clone, Default)]
pub struct Known {
    pub id: Id,
    /// None if it is not on the stage yet.
    pub shown: Option<Shown>,
    pub newest: Option<Came>,
    pub blank: Blank,
    /// Is there no use in waiting for a picture?
    pub has_failed: bool,
    /// Whether there is a good file of the user's for each of `Act`.
    pub can: [bool; 4],
    /// There is something for these that lasts, see `pictures::Contents`.
    pub lasts: bool,
    /// The size of what came out of its shader, and what of the window rests, see `Window::fit`.
    pub output: Option<((i32, i32), (bool, bool))>,
    /// Where it was when the frame began: DWM's picture of it is not larger than that.
    pub place: Option<Place>,
}

/// A window on the stage.
#[derive(Clone)]
pub struct Shown {
    pub window: Window,
    pub is_shaded: bool,
    /// The size of what has come out of its shader, if that can be had for something else, too.
    pub lent: Option<(i32, i32)>,
    pub below: Option<Seen>,
    /// Are there old contents over it?
    pub is_covered: bool,
}

/// What has to be done besides showing the windows as they are to be seen.
#[derive(Default)]
pub struct Step {
    /// To be covered before anything else, for the new contents may come at any time.
    pub covers: Vec<Order>,
    /// Those of which pictures are to be taken although they are not on the stage yet.
    pub expected: Vec<Id>,
    /// Those that are not to be seen yet.
    pub waiting: Vec<HWND>,
    /// The next frame is another one even if nothing happens.
    pub goes_on: bool,
}

impl View {
    /// Gives each of `windows` the look that it has now on its way to another one, and takes them for what the panel wants to
    /// see. `monitor` tells which one a window is on. For the times, see `Moment`. True as long as that goes on.
    pub fn look(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: impl Fn(&Window) -> RECT,
        (now, seen): (f64, f64),
        is_the_same: impl Fn(HWND, u32) -> bool,
    ) -> bool {
        let choices = windows.iter().filter_map(|w| {
            let state = w.state.as_ref()?;
            Some((w.id(), &state.choice, state.active))
        });
        let turns = self.turns.step(choices, now, seen);
        for window in windows.iter_mut() {
            if let Some(numbers) = self.turns.numbers(window.id()) {
                window.wear(numbers.clone());
            }
        }
        self.plays.step(windows, monitor, now, is_the_same) || turns
    }

    /// Changes `windows`, top to bottom, from what they are to what is to be seen of them, and adds those that are closing.
    /// `known` has first all that are on the stage, top to bottom, and then the others. `waiting` are some that are left out
    /// already. For `there`, see `Motion::step`.
    pub fn step(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: &RECT,
        known: &[Known],
        waiting: Vec<HWND>,
        there: &[HWND],
        moment: Moment,
    ) -> Step {
        let Moment {
            now, seen, dragged, ..
        } = moment;
        let of = |id: Id| known.iter().find(|k| k.id == id);
        let mut step = Step {
            waiting: self.wait(windows, monitor, known, moment.at),
            expected: self.coming.all().collect(),
            ..Default::default()
        };
        step.waiting.extend(waiting);
        step.goes_on = !step.waiting.is_empty(); // Nobody tells when they have waited long enough.

        self.forget(known);
        let jumped = |known: &&Known| self.motion.can_cover(HWND(known.id.0 as _), now, dragged);
        for known in known.iter().filter(jumped) {
            if let Some(window) = windows.iter().find(|w| w.id() == known.id) {
                let to = (window.size, window.pretends);
                step.covers
                    .extend(cover(&mut self.covers, known, to, moment));
            }
        }

        let stack = known.iter();
        let stack = stack.filter_map(|k| Some((k.id, k.shown.as_ref()?.window.kept)));
        let stack: Vec<_> = stack.collect();
        close::add_kept(windows, &stack, |h| self.motion.kept(h, seen));
        for window in windows.iter_mut().filter(|w| w.moves) {
            let Some(known) = of(window.id()) else {
                continue;
            };
            let there = pictures::Contents {
                is_drawn: known.shown.is_some(),
                lasts: known.lasts,
                has_picture: known.newest.is_some(),
            };
            window.files = pictures::files(window, there, |act| known.can[act as usize]);
        }

        // A new one that waits opens when it is seen.
        let waits = |h| step.waiting.contains(h) && !self.motion.was_there(*h);
        let there = there.iter();
        let there = there.filter(|h| !waits(h) && !self.plays.will_open(**h));
        let there = there.map(|h| h.0 as isize).collect();
        step.goes_on |= self.motion.step(windows, there, now, seen, dragged);

        for known in known {
            if let (Some(cover), Some(shown)) = (self.covers.get_mut(&known.id), &known.shown)
                && let Some(to) = self.motion.resized(shown.window.hwnd, now, dragged)
                && !cover.hold(to, now, moment.since, shown.window.chosen())
            {
                cover.end();
            }
        }
        for window in windows.iter_mut().filter(|w| !w.kept) {
            let glides = self.motion.glides(window.hwnd, seen, dragged);
            let Some(known) = of(window.id()) else {
                continue;
            };
            if window.output != 0
                && !window.pretends
                && let Some((size, rests)) = known.output
            {
                window.fit(size, glides, rests);
            // DWM's picture has the size from before the frame began. If ours were larger than that, there would be nothing in
            // the rest of it.
            } else if let Some(place) = known.place {
                step.goes_on |= window.limit(place, glides);
            }
            // What came out of its shader last lies over DWM's picture until that is there.
            if let Some(shown) = &known.shown
                && shown.is_shaded
                && window.output == 0
            {
                let seen = Seen::of_size(shown.window.size);
                let mut cover = Cover::new(seen, window.size, now, moment.at);
                cover.fades = false;
                self.covers.insert(known.id, cover);
            }
            self.uncover(window, known, seen);
        }
        step
    }

    /// The same for what cannot wait for the next frame: windows that are smaller or have jumped by now. Those that have to
    /// be shown otherwise are returned. Both go by `known.place`, or one that changes in between would be left out.
    pub fn catch_up(&mut self, known: &[Known], moment: Moment) -> (Vec<Order>, Vec<Window>) {
        let Moment {
            now, seen, dragged, ..
        } = moment;
        let (mut covers, mut changed) = (vec![], vec![]);
        self.forget(known);
        for known in known {
            let Some(shown) = known.shown.as_ref().filter(|s| !s.is_shaded) else {
                continue;
            };
            let mut window = shown.window.clone();
            let Some(place) = known.place.filter(|_| !window.kept && !window.pretends) else {
                continue;
            };
            if self.motion.can_cover(window.hwnd, now, dragged) {
                let to = (size(&place.1), false);
                covers.extend(cover(&mut self.covers, known, to, moment));
            }
            if window.limit(place, self.motion.glides(window.hwnd, seen, dragged)) {
                self.uncover(&mut window, known, seen);
                changed.push(window);
            }
        }
        (covers, changed)
    }

    /// Leaves out new windows that a file is to draw while they open, as long as there is no picture of them for it. Those on
    /// another monitor are left to whoever draws that.
    fn wait(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: &RECT,
        known: &[Known],
        at: Instant,
    ) -> Vec<HWND> {
        let of = |window: &Window| known.iter().find(|k| k.id == window.id());
        let needs = |window: &Window| {
            let is_new = window.output == 0 && !self.motion.was_there(window.hwnd);
            let is_new = is_new && window.is_on(monitor);
            let known = of(window).filter(|k| is_new && k.shown.is_none());
            known.is_some_and(|known| known.can[Act::Open as usize])
        };
        let is_coming = |window: &Window| {
            of(window).is_some_and(|known| known.newest.is_none() && !known.has_failed)
        };
        self.coming.step(windows, at, needs, is_coming)
    }

    /// Old contents may be gone without having given way, together with their window or because they could not be drawn.
    fn forget(&mut self, known: &[Known]) {
        self.covers.retain(|id, _| {
            let shown = known.iter().find(|k| k.id == *id);
            let shown = shown.and_then(|k| k.shown.as_ref());
            shown.is_some_and(|shown| shown.is_covered && !shown.window.kept)
        });
    }

    /// Lets the old contents of a window give way, if there are any.
    fn uncover(&mut self, window: &mut Window, known: &Known, seen: f64) {
        let look = window.chosen();
        window.covered = self.covers.get_mut(&known.id).and_then(|cover| {
            let newest = known.newest.map(|came| came.seen);
            cover.step(newest, known.blank, seen, look)
        });
        if window.covered.is_none() {
            self.covers.remove(&known.id);
        }
    }
}

/// Covers a window that has got the size `to`, or only pretends to have it, if it is to be.
fn cover(
    covers: &mut HashMap<Id, Cover>,
    known: &Known,
    (to, pretends): ((i32, i32), bool),
    moment: Moment,
) -> Option<Order> {
    let shown = known.shown.as_ref().filter(|s| !s.window.kept)?;
    let jump = Jump {
        from: shown.window.size,
        to,
        same: pretends || shown.window.pretends,
        covered: covers.get(&known.id).map(|cover| cover.seen.size),
    };
    let newest = match shown.is_shaded {
        true => shown.lent,
        false => known.newest.map(|newest| newest.seen.size),
    };
    let look = shown.window.chosen();
    let with = jump.cover(newest, shown.is_shaded, shown.below.is_some(), look)?;
    if with == With::Own && !known.can[Act::Resize as usize] {
        return None;
    }
    let seen = match with {
        With::Newest | With::Own if !shown.is_shaded => known.newest?.seen,
        With::Below => shown.below?,
        _ => Seen::of_size(jump.from),
    };
    let mut cover = Cover::new(seen, to, moment.now, moment.since);
    cover.same = jump.same;
    let covered = cover.covered(false, moment.now, look);
    covers.insert(known.id, cover);
    Some((known.id, with, covered))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::close::Lay;
    use crate::look::{LOOK, State};
    use std::time::Duration;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    /// How much later than now the frame is seen that is drawn next, in milliseconds.
    const AHEAD: u64 = 16;

    /// Windows that are nothing but numbers, and a painter that only takes notes. Times are in milliseconds.
    struct Desktop {
        view: View,
        begin: Instant,
        looked: Instant,
        dragged: isize,
        /// How many seconds after another monitor this one shows a frame.
        later: f64,
        /// As they really are, top to bottom.
        windows: Vec<Window>,
        /// On another workspace, or cloaked for a while.
        away: Vec<Window>,
        /// Of all of them, and of those that are closing.
        known: Vec<Known>,
        /// What lies below the pictures of DWM.
        below: HashMap<Id, Came>,
    }

    /// These windows are there, with their contents, and have rested for long.
    fn desktop(windows: &[(isize, [i32; 4])]) -> Desktop {
        let begin = Instant::now();
        let mut desktop = Desktop {
            view: View::default(),
            begin,
            looked: begin,
            dragged: 0,
            later: 0.0,
            windows: vec![],
            away: vec![],
            known: vec![],
            below: HashMap::new(),
        };
        for (hwnd, place) in windows.iter().rev() {
            desktop.open(*hwnd, *place);
            desktop.paints(0, *hwnd);
        }
        desktop.frame(0);
        desktop.frame(900);
        desktop
    }

    impl Desktop {
        fn at(&self, ms: u64) -> Instant {
            self.begin + Duration::from_millis(ms)
        }

        /// Above all others.
        fn open(&mut self, hwnd: isize, place: [i32; 4]) {
            let window = Window {
                hwnd: HWND(hwnd as _),
                alpha: 255,
                moves: true,
                state: Some(State::of(LOOK.clone())),
                ..Default::default()
            };
            self.known.push(Known {
                id: window.id(),
                ..Default::default()
            });
            self.windows.insert(0, window);
            self.place(hwnd, place);
        }

        fn close(&mut self, hwnd: isize) {
            self.windows.retain(|w| w.hwnd.0 as isize != hwnd);
        }

        fn put_away(&mut self, hwnd: isize) {
            let at = self.windows.iter().position(|w| w.hwnd.0 as isize == hwnd);
            self.away.push(self.windows.remove(at.unwrap()));
        }

        fn bring_back(&mut self, hwnd: isize, place: [i32; 4]) {
            self.windows.append(&mut self.away);
            self.place(hwnd, place);
        }

        fn window(&mut self, hwnd: isize) -> &mut Window {
            let mut all = self.windows.iter_mut();
            all.find(|w| w.hwnd.0 as isize == hwnd).unwrap()
        }

        fn known(&mut self, hwnd: isize) -> &mut Known {
            self.known.iter_mut().find(|k| k.id.0 == hwnd).unwrap()
        }

        /// Left, top, width and height.
        fn place(&mut self, hwnd: isize, [left, top, w, h]: [i32; 4]) {
            let window = self.window(hwnd);
            window.frame = RECT {
                left,
                top,
                right: left + w,
                bottom: top + h,
            };
            (window.rect, window.size) = (window.frame, (w, h));
            let place = Some((window.rect, window.frame));
            self.known(hwnd).place = place;
        }

        /// A picture comes of a window as large as it is now, with this much in it.
        fn comes(&mut self, ms: u64, hwnd: isize, edges: usize) {
            let (at, (w, h)) = (self.at(ms), self.window(hwnd).size);
            let seen = Seen {
                size: (w, h),
                solid: RECT {
                    right: w,
                    bottom: h,
                    ..Default::default()
                },
                edges,
                last: (w - 20, h - 20),
                early: false,
            };
            let known = self.known(hwnd);
            known.newest = Some(Came { seen, at });
            known.blank.note(&seen, at);
        }

        fn paints(&mut self, ms: u64, hwnd: isize) {
            self.comes(ms, hwnd, 100);
        }

        /// There is nothing in it.
        fn empties(&mut self, ms: u64, hwnd: isize) {
            self.comes(ms, hwnd, 0);
        }

        /// What comes out of it, the number `output`, is as large as the window is now.
        fn goes_through_a_shader(&mut self, hwnd: isize, output: u32) {
            let window = self.window(hwnd);
            window.output = output;
            let size = window.size;
            self.known(hwnd).output = Some((size, (false, false)));
        }

        fn moment(&mut self, ms: u64) -> Moment {
            let at = self.at(ms);
            let now = (ms + AHEAD) as f64 / 1000.0;
            Moment {
                now,
                seen: now + self.later,
                at,
                since: std::mem::replace(&mut self.looked, at),
                dragged: HWND(self.dragged as _),
            }
        }

        /// What is seen after somebody has looked at the desktop at that time, top to bottom.
        fn frame(&mut self, ms: u64) -> String {
            let moment = self.moment(ms);
            let mut windows = self.windows.clone();
            self.view.look(
                &mut windows,
                |_| SCREEN,
                (moment.now, moment.seen),
                |_, _| true,
            );
            self.take_off(&windows);
            let there = self.windows.iter().chain(&self.away);
            let there: Vec<_> = there.map(|w| w.hwnd).collect();
            let step = self
                .view
                .step(&mut windows, &SCREEN, &self.known, vec![], &there, moment);
            self.draw(&windows, &step.covers, moment.at);
            let seen: Vec<_> = windows.iter().map(text).collect();
            seen.join(", ")
        }

        /// See `Painter::take_off`.
        fn take_off(&mut self, windows: &[Window]) {
            for known in &mut self.known {
                let is_there = |all: &[Window]| all.iter().any(|w| w.id() == known.id);
                let has_closed = self.view.plays.has_closed(HWND(known.id.0 as _));
                let is_gone = !is_there(&self.windows) && !is_there(&self.away) || has_closed;
                let is_gone = is_gone && !is_there(windows);
                if let Some(shown) = known.shown.as_mut().filter(|s| !s.window.kept && is_gone) {
                    let below = self.below.get(&known.id).copied();
                    let last = close::last(shown.is_shaded, below, known.newest.take());
                    if last.is_some() && shown.window.closes() {
                        (shown.window.kept, shown.is_covered) = (true, false);
                    } else {
                        known.shown = None;
                    }
                }
            }
        }

        /// See `Painter::draw`.
        fn draw(&mut self, windows: &[Window], covers: &[Order], at: Instant) {
            for (i, window) in windows.iter().enumerate() {
                let known = self.known.iter().position(|k| k.id == window.id());
                let known = known.unwrap();
                self.known[i..=known].rotate_right(1);
                let known = &mut self.known[i];
                let shown = known.shown.as_ref();
                let was_covered = shown.is_some_and(|s| s.is_covered);
                // See `Painter::bridge`.
                let was_shaded = shown.is_some_and(|s| s.is_shaded) && window.output == 0;
                let is_new = was_shaded || covers.iter().any(|(id, ..)| *id == known.id);
                if let Some(newest) = known.newest {
                    let below = self.below.get(&known.id).copied();
                    match close::lay(below, newest, window.size, at) {
                        Lay::Leave => None,
                        Lay::Put => self.below.insert(known.id, newest),
                        Lay::Take => self.below.remove(&known.id),
                    };
                }
                known.shown = Some(Shown {
                    window: window.clone(),
                    is_shaded: window.output != 0,
                    lent: None,
                    below: self.below.get(&known.id).map(|below| below.seen),
                    is_covered: window.covered.is_some() && (is_new || was_covered),
                });
            }
            for known in &mut self.known[windows.len()..] {
                known.shown = None;
            }
        }
    }

    /// Such as "7: 700×600 at 300,200 opacity 0.50 old 0.30".
    fn text(window: &Window) -> String {
        let RECT { left, top, .. } = window.frame;
        let (w, h) = size(&window.frame);
        let mut text = format!("{}: {w}×{h} at {left},{top}", window.hwnd.0 as isize);
        if window.kept {
            text += " closing";
        }
        if window.alpha != 255 {
            text += &format!(" opacity {:.2}", window.alpha as f32 / 255.0);
        }
        if let Some(covered) = window.covered {
            text += &format!(" old {:.2}", covered.opacity);
        }
        text
    }

    /// What is seen at each of these times is what is written there.
    fn goes(desktop: &mut Desktop, wanted: &[(u64, &str)]) {
        for (ms, wanted) in wanted {
            assert_eq!(&desktop.frame(*ms), wanted, "after {ms} ms");
        }
    }

    #[test]
    fn a_window_that_jumps_takes_its_old_contents_along() {
        let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
        desktop.place(1, [100, 100, 1200, 400]);
        goes(
            &mut desktop,
            &[
                (1016, "1: 600×400 at 100,100 old 1.00"),
                (1048, "1: 739×400 at 100,100 old 1.00"),
                (1080, "1: 931×400 at 100,100 old 1.00"),
            ],
        );
        desktop.paints(1090, 1);
        goes(
            &mut desktop,
            &[
                (1096, "1: 995×400 at 100,100 old 1.00"),
                (1160, "1: 1139×400 at 100,100 old 0.27"),
                (1230, "1: 1194×400 at 100,100 old 0.02"),
                (1280, "1: 1200×400 at 100,100"),
            ],
        );
    }

    /// A picture that is empty, and the next one, come before anybody has looked at the window in its new size.
    #[test]
    fn a_window_that_was_empty_counts_as_such_even_if_nobody_saw_it() {
        // The first time that its size changes, and again while it still is covered.
        for sizes in [&[1200][..], &[1200, 1500]] {
            let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
            let mut ms = 1016;
            for (i, w) in sizes.iter().enumerate() {
                ms += 80 * i as u64;
                desktop.place(1, [100, 100, *w, 400]);
                if i + 1 == sizes.len() {
                    desktop.empties(ms - 6, 1);
                    // There is so little in it that it could as well be the old contents.
                    desktop.comes(ms - 2, 1, 10);
                }
                let seen = desktop.frame(ms);
                assert!(seen.ends_with("old 1.00"), "{seen}");
            }
            desktop.frame(ms + 32);
            let seen = desktop.frame(ms + 48);
            assert!(seen.contains("old 0."), "{seen}");
        }
    }

    #[test]
    fn a_window_that_never_rests_is_seen_after_half_a_second() {
        for (every, is_shaded) in [(16, false), (64, false), (16, true), (64, true)] {
            let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
            let (mut gone, mut w) = (None, 600);
            if is_shaded {
                desktop.goes_through_a_shader(1, 1);
                desktop.frame(1000);
            }
            for ms in (1016..1900).step_by(16) {
                if (ms - 1016) % every == 0 {
                    w += 10;
                    desktop.place(1, [100, 100, w, 400]);
                    if is_shaded {
                        desktop.goes_through_a_shader(1, w as u32);
                    }
                }
                let is_covered = desktop.frame(ms).contains("old");
                let is_new = !is_covered && gone.is_none();
                gone = gone.or(is_new.then_some(ms - 1016));
                assert!(!is_covered || gone.is_none(), "covered again after {ms} ms");
            }
            let gone = gone.unwrap();
            assert!((500..700).contains(&gone), "after {gone} ms");
        }
    }

    #[test]
    fn a_window_opens_above_the_others_and_closes_where_it_was() {
        let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
        desktop.open(2, [300, 200, 700, 600]);
        goes(
            &mut desktop,
            &[
                (
                    1000,
                    "2: 660×566 at 320,217 opacity 0.00, 1: 600×400 at 100,100",
                ),
                (
                    1100,
                    "2: 690×592 at 305,204 opacity 0.76, 1: 600×400 at 100,100",
                ),
                (1250, "2: 700×600 at 300,200, 1: 600×400 at 100,100"),
            ],
        );
        desktop.paints(1300, 2);
        desktop.open(3, [0, 0, 500, 500]);
        desktop.frame(1500);
        desktop.close(2);
        goes(
            &mut desktop,
            &[
                (
                    2000,
                    "3: 500×500 at 0,0, 2: 700×600 at 300,200 closing, 1: 600×400 at 100,100",
                ),
                (
                    2100,
                    "3: 500×500 at 0,0, 2: 670×574 at 315,213 closing opacity 0.24, 1: 600×400 at 100,100",
                ),
                (2250, "3: 500×500 at 0,0, 1: 600×400 at 100,100"),
            ],
        );
        // There is no picture of this one that could be seen closing.
        desktop.close(3);
        assert_eq!(desktop.frame(2300), "1: 600×400 at 100,100");
    }

    #[test]
    fn a_window_that_a_file_draws_opens_with_its_first_picture() {
        for (comes, opens) in [(Some(1050), 1064), (None, 1512)] {
            let mut desktop = desktop(&[]);
            desktop.open(1, [300, 200, 700, 600]);
            desktop.known(1).can = [true; 4];
            let mut before = String::new();
            for ms in (1000..=opens).step_by(16) {
                assert_eq!(before, "", "{ms}");
                if comes.is_some_and(|comes| comes <= ms) {
                    desktop.paints(ms, 1);
                }
                before = desktop.frame(ms);
            }
            assert_ne!(before, "");
            assert_eq!(
                desktop
                    .known(1)
                    .shown
                    .as_ref()
                    .unwrap()
                    .window
                    .doing
                    .is_some(),
                comes.is_some()
            );
        }
    }

    #[test]
    fn a_window_on_another_monitor_has_no_pictures_taken_and_is_not_waited_for() {
        for (left, waits) in [(300, true), (1919, true), (1920, false), (-700, false)] {
            let mut desktop = desktop(&[]);
            desktop.open(1, [left, 200, 700, 600]);
            desktop.known(1).can = [true; 4];
            let mut windows = desktop.windows.clone();
            let (known, moment) = (desktop.known.clone(), desktop.moment(1000));
            let there = [windows[0].hwnd];
            let step = desktop
                .view
                .step(&mut windows, &SCREEN, &known, vec![], &there, moment);
            let is = (step.expected.len(), step.waiting.len(), windows.len());
            assert_eq!(is, if waits { (1, 1, 0) } else { (0, 0, 1) }, "{left}");
        }
    }

    #[test]
    fn a_window_on_two_monitors_is_in_one_piece() {
        // The second one shows each frame a little later, but goes by when that is.
        let mut both = [0.0, 0.007].map(|later| {
            let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
            desktop.later = later;
            desktop
        });
        for desktop in &mut both {
            desktop.place(1, [900, 100, 600, 400]);
            desktop.frame(1000);
            desktop.frame(1048);
            // Sent back before it has got there.
            desktop.place(1, [100, 100, 600, 400]);
            desktop.frame(1112);
        }
        both[1].later = 0.0;
        let [one, two] = both.each_mut().map(|desktop| desktop.frame(1160));
        assert_eq!(one, two);
        assert_ne!(one, "1: 600×400 at 100,100");
    }

    #[test]
    fn a_window_from_another_workspace_is_there_at_once() {
        // Also if a file draws how it opens, for it does not open.
        for is_drawn in [false, true] {
            let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
            desktop.known(1).can[Act::Open as usize] = is_drawn;
            desktop.put_away(1);
            goes(&mut desktop, &[(1000, ""), (1016, "")]);
            desktop.known(1).newest = None;
            desktop.bring_back(1, [900, 300, 600, 400]);
            let there = "1: 600×400 at 900,300";
            goes(&mut desktop, &[(2000, there), (2016, there)]);
        }
    }

    #[test]
    fn a_window_that_the_user_drags_is_followed() {
        let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
        desktop.dragged = 1;
        for (ms, x, w) in [(1000, 120, 600), (1200, 400, 700), (1216, 410, 720)] {
            desktop.place(1, [x, 100, w, 400]);
            assert_eq!(desktop.frame(ms), format!("1: {w}×400 at {x},100"));
        }
    }

    #[test]
    fn what_came_out_of_a_shader_stays_until_there_is_something_else() {
        let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
        desktop.goes_through_a_shader(1, 1);
        goes(&mut desktop, &[(1000, "1: 600×400 at 100,100")]);
        desktop.dragged = 1;
        // It has the size of what is in it, and no other one.
        desktop.place(1, [100, 100, 800, 400]);
        goes(&mut desktop, &[(1016, "1: 600×400 at 100,100")]);
        desktop.goes_through_a_shader(1, 2);
        goes(&mut desktop, &[(1032, "1: 800×400 at 100,100")]);
        desktop.window(1).output = 0;
        goes(
            &mut desktop,
            &[
                (1048, "1: 800×400 at 100,100 old 1.00"),
                (1332, "1: 800×400 at 100,100 old 1.00"),
                (1364, "1: 800×400 at 100,100"),
            ],
        );
    }

    /// DWM has cut its picture already.
    #[test]
    fn a_window_that_becomes_smaller_is_not_left_until_the_next_frame() {
        for (dragged, wanted) in [
            (0, "1: 600×400 at 100,100 old 1.00"),
            (1, "1: 300×400 at 100,100"),
        ] {
            let mut desktop = desktop(&[(1, [100, 100, 600, 400]), (2, [0, 0, 500, 500])]);
            desktop.dragged = dragged;
            desktop.frame(1000);
            desktop.place(1, [100, 100, 300, 400]);
            let moment = desktop.moment(1008);
            let (covers, changed) = desktop.view.catch_up(&desktop.known, moment);
            assert_eq!(covers.len(), (dragged == 0) as usize);
            let seen: Vec<_> = changed.iter().map(text).collect();
            assert_eq!(seen, [wanted]);
            assert_eq!(changed[0].size, (300, 400));
        }
    }

    /// The panel wants to see how it closes.
    #[test]
    fn a_window_can_be_taken_for_closed_for_a_while() {
        let mut desktop = desktop(&[(1, [100, 100, 600, 400])]);
        let (windows, hwnd) = (desktop.windows.clone(), HWND(1 as _));
        let begins = desktop
            .view
            .plays
            .begin(&windows, &SCREEN, (hwnd, Act::Close), 1.016);
        assert!(begins);
        goes(
            &mut desktop,
            &[
                (1000, "1: 600×400 at 100,100 closing"),
                (1100, "1: 574×384 at 113,108 closing opacity 0.24"),
                (1250, ""),
                (1900, ""),
                (1960, "1: 600×400 at 100,100"),
            ],
        );
    }
}
