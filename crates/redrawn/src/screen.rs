//! One monitor: the two windows that cover it, what draws on them, and all that has to be remembered of what is seen there.
use crate::args::Args;
use crate::desktop::{self, Window};
use crate::draw::{Painter, Wallpaper};
use crate::events::{self, CHANGED};
use crate::overlay::Overlay;
use crate::panel::Panel;
use crate::settings::Settings;
use crate::trouble::Trouble;
use crate::view::{Moment, View};
use crate::{Error, Result, complain};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, RECT};

pub struct Screen {
    // Dropped in this order.
    wallpaper: Option<Wallpaper>,
    painter: Option<Painter>,
    pub overlay: Overlay,
    pub view: View,
    trouble: Trouble,
}

/// What is on the desktop at the beginning of a frame.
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
    pub fn new(monitor: RECT, args: &Args, settings: &Settings) -> Result<Self> {
        let overlay = Overlay::new(monitor, args.cloak)?;
        Ok(Self {
            wallpaper: None,
            painter: Some(Painter::new(overlay.stage, args, settings)?),
            overlay,
            view: View::default(),
            trouble: Trouble::default(),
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
    pub fn catch_up(&mut self, monitor: &RECT, since: Instant) {
        let Some(painter) = &mut self.painter else {
            return;
        };
        // A minimized window has become tiny, too.
        let done = painter.take_off(|h| !desktop::is_there(h));
        let known = painter.known(&[], desktop::rect_and_frame);
        let moment = moment(painter, since);
        let (covers, changed) = self.view.catch_up(&known, moment);
        let done = done.and_then(|_| painter.cover_all(covers));
        if let Err(e) = done.and_then(|_| painter.show(&changed, monitor)) {
            self.complain(&e);
        }
    }

    /// Makes sure that there is something to draw with.
    pub fn prepare(&mut self, args: &Args, settings: &Settings) -> Result<()> {
        let painter = match &mut self.painter {
            Some(painter) => painter,
            none => none.insert(Painter::new(self.overlay.stage, args, settings)?),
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
    pub fn there(&self, list: &[HWND], only_pid: Option<u32>) -> Vec<HWND> {
        let is_there = |&h: &HWND| match self.view.motion.was_there(h) {
            true => desktop::is_there(h),
            false => desktop::is_showing(h, only_pid),
        };
        list.iter().copied().filter(is_there).collect()
    }

    /// Brings both windows up to date with the desktop. `there` was read before that, so that a window that came in between
    /// still counts as new the next time. False when they may not be shown.
    pub fn draw(
        &mut self,
        desk: &Desk,
        there: &[HWND],
        monitor: &RECT,
        panel: Option<&mut Panel>,
    ) -> Result<bool> {
        let Some(painter) = &mut self.painter else {
            return Ok(false);
        };
        let progman = desk.progman;
        let mut windows = desk.windows.clone();
        let now = painter.next_frame();
        if let Some(panel) = panel {
            panel.play(&mut self.view.plays, &windows, now);
        }
        let is_the_same = |h, thread| desktop::thread(h) == thread;
        if self.view.look(&mut windows, monitor, now, is_the_same) {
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
        let moment = moment(painter, desk.since);
        let step = self.view.step(&mut windows, &known, waiting, there, moment);
        painter.expect(step.expected.into_iter());
        painter.cover_all(step.covers)?;
        if step.goes_on {
            CHANGED.set();
        }
        if !step.waiting.is_empty() && self.overlay.is_off() {
            return Ok(false); // Rather a little later than without them.
        }
        windows.retain(|w| w.is_on(monitor));

        let desktop = desktop::rect(progman);
        if let Some(place) = desktop {
            painter.draw_wallpaper(progman, &place, monitor)?;
        }
        let complete = painter.draw(&windows, monitor)?;
        if painter.covers() {
            CHANGED.set();
        }

        if self.wallpaper.as_ref().is_none_or(|w| w.progman != progman) {
            self.wallpaper = Some(Wallpaper::new(self.overlay.wallpaper, progman)?);
        }
        if let (Some(wallpaper), Some(place)) = (&mut self.wallpaper, desktop) {
            wallpaper.draw(&place, monitor)?;
        }
        Ok(complete)
    }

    /// Whatever it was, a lost graphics device or Explorer closing: it starts afresh a little later.
    pub fn fail(&mut self, e: &Error, now: Instant) {
        self.complain(e);
        self.wallpaper = None;
        self.painter = None;
        self.trouble.begin(now);
    }

    /// Goes on showing or hiding both windows, once in every frame.
    pub fn show(&mut self, ready: bool) {
        match self.overlay.step(ready) {
            Ok(true) => {}
            Ok(false) => CHANGED.set(), // The rest in the next frame.
            Err(e) => self.complain(&e),
        }
        if ready {
            self.trouble.end();
        } else {
            // Windows that come back with the stage are where they are, and as they are.
            self.view = View::default();
        }
    }

    fn complain(&mut self, e: &Error) {
        let text = format!("stepping aside: {e}");
        if self.trouble.is_new(&text) {
            complain(&text);
        }
    }
}

fn moment(painter: &Painter, since: Instant) -> Moment {
    Moment {
        now: painter.next_frame(),
        at: Instant::now(),
        since,
        dragged: events::dragged(),
    }
}
