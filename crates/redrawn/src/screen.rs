//! One monitor: the two windows that cover it, what draws on them, and all that has to be remembered of what is seen there.
use crate::args::Args;
use crate::desktop::{self, Monitor, Window};
use crate::draw::{Painter, Wallpaper};
use crate::events::{self, CHANGED};
use crate::overlay::Overlay;
use crate::panel::Panel;
use crate::refresh::Refresh;
use crate::settings::Settings;
use crate::trouble::Trouble;
use crate::view::{Moment, View};
use crate::{Error, Result, complain};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, RECT};

pub struct Screen {
    pub monitor: Monitor,
    // Dropped in this order.
    wallpaper: Option<Wallpaper>,
    painter: Option<Painter>,
    pub overlay: Overlay,
    pub view: View,
    trouble: Trouble,
    /// All that is there to see has been drawn since the last `show`.
    is_ready: bool,
}

/// Makes sure that each of `monitors` has one of `screens`, and no other. `of` tells which one it has. True if one that was
/// known begins at another place now.
pub fn follow<S>(
    screens: &mut Vec<S>,
    monitors: Vec<Monitor>,
    of: impl Fn(&mut S) -> &mut Monitor,
    mut make: impl FnMut(Monitor) -> Result<S>,
) -> Result<bool> {
    let mut has_moved = false;
    screens.retain_mut(|screen| monitors.iter().any(|m| m.name == of(screen).name));
    for monitor in monitors {
        let mut all = screens.iter_mut().map(&of);
        match all.find(|known| known.name == monitor.name) {
            Some(known) => {
                let [old, new] = [&known.place, &monitor.place];
                has_moved |= (old.left, old.top) != (new.left, new.top);
                *known = monitor;
            }
            None => screens.push(make(monitor)?),
        }
    }
    Ok(has_moved)
}

/// See `Moment`.
type Times = (f64, f64);

/// Those of the next frame for each of `screens`.
pub fn times<'a>(screens: impl IntoIterator<Item = &'a Screen>) -> Vec<Times> {
    let painters = screens.into_iter().map(|screen| screen.painter.as_ref());
    let seen = painters.map(|painter| painter.map_or(f64::INFINITY, Painter::next_frame));
    let seen: Vec<_> = seen.collect();
    let now = seen.iter().copied().fold(f64::INFINITY, f64::min);
    seen.into_iter().map(|seen| (now, seen)).collect()
}

/// What is on the desktop at the beginning of a frame, on whatever monitor.
pub struct Desk {
    pub progman: HWND,
    /// Top to bottom.
    pub windows: Vec<Window>,
    /// Where they were as far as anybody had heard when the frame began.
    pub before: Vec<(isize, (RECT, RECT))>,
    /// When somebody looked at it last.
    pub since: Instant,
}

impl Screen {
    pub fn new(monitor: Monitor, args: &Args) -> Result<Self> {
        Ok(Self {
            wallpaper: None,
            painter: None,
            overlay: Overlay::new(monitor.place, args.cloak)?,
            view: View::default(),
            trouble: Trouble::default(),
            is_ready: false,
            monitor,
        })
    }

    /// How many windows are drawn on it.
    pub fn count(&self) -> usize {
        self.painter.as_ref().map_or(0, Painter::count)
    }

    pub fn is_waiting(&self, now: Instant) -> bool {
        self.trouble.is_waiting(now)
    }

    /// For as long as nobody sees the stage.
    pub fn rest(&mut self) {
        if let Some(painter) = &mut self.painter {
            painter.rest();
        }
    }

    /// Has the desktop's own window gone since it was drawn?
    pub fn has_lost_wallpaper(&self) -> bool {
        let wallpaper = self.wallpaper.as_ref();
        wallpaper.is_some_and(|w| !desktop::is_there(w.progman))
    }

    /// For as long as there is no such window.
    pub fn forget_wallpaper(&mut self) -> Result<()> {
        self.wallpaper = None;
        match &mut self.painter {
            Some(painter) => painter.clear_wallpaper(),
            None => Ok(()),
        }
    }

    /// See `App::catch_up`. Somebody looked at the desktop last at the time `since`.
    pub fn catch_up(&mut self, times: Times, since: Instant) {
        let Some(painter) = &mut self.painter else {
            return;
        };
        // A minimized window has become tiny, too.
        let done = painter.take_off(|h| !desktop::is_there(h));
        let known = painter.known(&[], desktop::rect_and_frame);
        let moment = moment(times, since);
        let (covers, changed) = self.view.catch_up(&known, moment);
        let done = done.and_then(|_| painter.cover_all(covers));
        if let Err(e) = done.and_then(|_| painter.show(&changed, &self.monitor.place)) {
            self.complain(&e);
        }
    }

    /// Makes sure that there is something to draw with.
    pub fn prepare(&mut self, args: &Args, settings: &Settings) -> Result<()> {
        let painter = match &mut self.painter {
            Some(painter) => painter,
            none => {
                let refresh = Refresh::of(self.monitor.name);
                none.insert(Painter::new(self.overlay.stage, refresh, args, settings)?)
            }
        };
        painter.check_device()
    }

    /// For settings that have changed.
    pub fn renew_looks(&mut self, settings: &Settings) {
        if let Some(painter) = &mut self.painter {
            painter.renew_looks(settings);
        }
    }

    /// Those of `list` that have a place on the desktop. Not one that nobody has seen yet, because its program cloaks it
    /// until it has painted: it is new when it is seen.
    pub fn there(&self, list: &[HWND]) -> Vec<HWND> {
        let is_there = |&h: &HWND| match self.view.motion.was_there(h) {
            true => desktop::is_there(h),
            false => desktop::is_showing(h),
        };
        list.iter().copied().filter(is_there).collect()
    }

    /// Brings both windows up to date with the desktop. `there` was read before that, so that a window that came in between
    /// still counts as new the next time.
    pub fn draw(
        &mut self,
        desk: &Desk,
        there: &[HWND],
        times: Times,
        panel: Option<&mut Panel>,
    ) -> Result<()> {
        let Some(painter) = &mut self.painter else {
            return Ok(());
        };
        let monitor = &self.monitor.place;
        let progman = desk.progman;
        let mut windows = desk.windows.clone();
        if let Some(panel) = panel {
            panel.play(&mut self.view.plays, &windows, monitor, times.0);
        }
        let is_the_same = |h, thread| desktop::thread(h) == thread;
        let on = |w: &Window| desktop::monitor_of(&w.frame).unwrap_or(*monitor);
        if self.view.look(&mut windows, on, times, is_the_same) {
            CHANGED.set(); // Comes round with every frame, or nobody tells when it is over.
        }
        let has_gone = |h| !desktop::is_there(h) || self.view.plays.has_closed(h);
        let is_gone = |h| !windows.iter().any(|w| w.hwnd == h) && has_gone(h);
        painter.take_off(is_gone)?;
        let waiting = painter.choose(&mut windows, progman, monitor, &mut self.view.turns);
        let place = |h: HWND| {
            let mut before = desk.before.iter();
            let known = before.find(|(id, _)| *id == h.0 as isize);
            known.map(|(_, place)| *place)
        };
        let known = painter.known(&windows, place);
        let moment = moment(times, desk.since);
        let step = self
            .view
            .step(&mut windows, monitor, &known, waiting, there, moment);
        painter.expect(step.expected.into_iter());
        painter.cover_all(step.covers)?;
        if step.goes_on {
            CHANGED.set();
        }
        if !step.waiting.is_empty() && self.overlay.is_off() {
            return Ok(()); // Rather a little later than without them.
        }
        windows.retain(|w| w.is_on(monitor));

        let desktop = desktop::rect(progman);
        if let Some(place) = desktop {
            painter.draw_wallpaper(progman, &place, monitor)?;
        }
        let is_complete = painter.draw(&windows, monitor)?;
        if painter.covers() {
            CHANGED.set();
        }

        if self.wallpaper.as_ref().is_none_or(|w| w.progman != progman) {
            self.wallpaper = Some(Wallpaper::new(self.overlay.wallpaper, progman)?);
        }
        if let (Some(wallpaper), Some(place)) = (&mut self.wallpaper, desktop) {
            wallpaper.draw(&place, monitor)?;
        }
        self.is_ready = is_complete;
        Ok(())
    }

    /// Whatever it was, a lost graphics device or Explorer closing: it starts afresh a little later.
    pub fn fail(&mut self, e: &Error, now: Instant) {
        self.complain(e);
        self.is_ready = false;
        self.wallpaper = None;
        self.painter = None;
        self.trouble.begin(now);
    }

    /// Goes on showing or hiding both windows, once in every frame. They may be seen only if they have been drawn for it.
    pub fn show(&mut self) {
        let is_ready = std::mem::take(&mut self.is_ready);
        let done = self.overlay.step(is_ready);
        match &done {
            Ok(true) => {}
            Ok(false) => CHANGED.set(), // The rest in the next frame.
            Err(e) => self.complain(e),
        }
        if !is_ready {
            // Windows that come back with the stage are where they are, and as they are.
            self.view = View::default();
        } else if done.is_ok() {
            // Over only then, or it would be said again in every frame that this fails.
            self.trouble.end();
        }
    }

    fn complain(&mut self, e: &Error) {
        let text = format!("stepping aside: {e}");
        if self.trouble.is_new(&text) {
            complain(&text);
        }
    }
}

fn moment((now, seen): Times, since: Instant) -> Moment {
    Moment {
        now,
        seen,
        at: Instant::now(),
        since,
        dragged: events::dragged(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_has_a_screen_of_its_own() {
        let monitor = |name, left| {
            let (top, right, bottom) = (0, left + 1920, 1080);
            Monitor {
                name: [name; 32],
                place: RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
            }
        };
        // Each with the number that it got when it was made.
        let (mut screens, mut made) = (vec![], 0);
        let mut now = |monitors: &[(u16, i32)]| {
            let monitors = monitors.iter().map(|&(name, left)| monitor(name, left));
            let make = |monitor| {
                made += 1;
                Ok((monitor, made))
            };
            let has_moved = follow(&mut screens, monitors.collect(), |(m, _)| m, make).unwrap();
            let all = screens.iter().map(|(m, n)| (m.name[0], m.place.left, *n));
            (has_moved, all.collect::<Vec<_>>())
        };
        assert_eq!(now(&[(1, 0)]), (false, vec![(1, 0, 1)]));
        let both = vec![(1, 0, 1), (2, -1920, 2)];
        assert_eq!(now(&[(2, -1920), (1, 0)]), (false, both));
        // The other one becomes the primary one, and all places count from there.
        let both = vec![(1, 1920, 1), (2, 0, 2)];
        assert_eq!(now(&[(2, 0), (1, 1920)]), (true, both));
        assert_eq!(now(&[(2, 0)]), (false, vec![(2, 0, 2)]));
        assert_eq!(now(&[(3, 0)]), (false, vec![(3, 0, 3)]));
        // It is connected again.
        let both = vec![(3, 0, 3), (2, 1920, 4)];
        assert_eq!(now(&[(3, 0), (2, 1920)]), (false, both));
    }
}
