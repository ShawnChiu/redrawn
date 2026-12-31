//! What the settings panel can ask of redrawn. All that hangs on its connection ends with that; only whether redrawn is on
//! stays.
use crate::desktop::{self, Window};
use crate::events::CHANGED;
use crate::look::Act;
use crate::pipe::{Event, Guest, Reading};
use crate::play::Plays;
use crate::{App, Args, Settings};
use redrawn_config::pipe::{Ask, Listed, MOST_WINDOWS, Report, Said, Status};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::PostQuitMessage;

/// A panel that is connected, and what it wants for as long as it is.
pub struct Panel {
    guest: Guest,
    /// While its button is held, the desktop is as it is without redrawn.
    pub holds: bool,
    /// What it was told last.
    status: Option<Status>,
    /// It is waiting for a list of the windows.
    lists: bool,
    /// What is to be played with the next frame, and whether that has begun.
    plays: Vec<(HWND, Act, bool)>,
}

impl Panel {
    fn new(guest: Guest) -> Self {
        Self {
            guest,
            holds: false,
            status: None,
            lists: false,
            plays: vec![],
        }
    }

    /// Begins what it wants to see played, on one monitor after the other. `windows` are those that are there, on whatever
    /// monitor.
    pub fn play(&mut self, plays: &mut Plays, windows: &[Window], monitor: &RECT, now: f64) {
        for (hwnd, act, begins) in &mut self.plays {
            *begins |= plays.begin(windows, monitor, (*hwnd, *act), now);
        }
    }
}

/// The windows that had the focus last, the newest first. Only of those that are drawn, and one for each of two programs.
#[derive(Default)]
pub struct Fronts([Front; 2]);

#[derive(Clone, Copy, Default)]
pub struct Front {
    pub hwnd: HWND,
    pub thread: u32,
    pub process: u32,
}

impl Front {
    pub fn of(hwnd: HWND) -> Self {
        Self {
            hwnd,
            thread: desktop::thread(hwnd),
            process: desktop::process(hwnd),
        }
    }
}

impl Fronts {
    /// Takes note of the window with the focus.
    pub fn note(&mut self, now: Front) {
        if now.process != self.0[0].process {
            self.0[1] = self.0[0];
        }
        self.0[0] = now;
    }

    /// Which one is to look as if it had the focus: while the panel has it, the one that had it before. Otherwise nobody
    /// could see there what he is changing. A panel that is not topmost is a window like any other.
    pub fn choose(
        &self,
        now: Front,
        panel: Option<u32>,
        is_topmost: bool,
        is_there: impl Fn(&Front) -> bool,
    ) -> HWND {
        if !is_topmost || panel != Some(now.process) {
            return now.hwnd;
        }
        let before = self
            .0
            .iter()
            .find(|front| front.process != now.process && is_there(front));
        before.map_or(now.hwnd, |front| front.hwnd)
    }
}

/// What the settings of a panel are read with.
pub fn reading(args: &Args, settings: &Settings) -> Reading {
    Reading {
        folder: settings.folder(),
        said: Said::of(&args.given()),
    }
}

impl App {
    /// Does what the panel has asked for since the last frame.
    pub fn hear(&mut self) {
        let events = self.pipe.as_ref().map(|pipe| pipe.take());
        for event in events.into_iter().flatten() {
            match event {
                Event::Came(guest) => self.panel = Some(Panel::new(guest)),
                Event::Asked(ask) => self.answer(ask),
                Event::Preview {
                    number,
                    looks,
                    came,
                } if self.panel.is_some() => {
                    let read = looks.map(|looks| self.settings.preview(looks, came));
                    let mistake = read.err();
                    self.tell(Report::Previewed { number, mistake });
                }
                Event::Preview { .. } => {}
                Event::Gone => self.let_go(),
            }
        }
        if self.panel.is_some() {
            // So that it hears of a mistake there also while nothing is drawn.
            self.settings.refresh(&self.args);
        }
    }

    fn answer(&mut self, ask: Ask) {
        // It may have been let go of already.
        let Some(panel) = &mut self.panel else {
            return;
        };
        match ask {
            Ask::On(on) => self.switch(|app| app.on = on),
            Ask::Hold(on) => self.switch(|app| {
                if let Some(panel) = &mut app.panel {
                    panel.holds = on;
                }
            }),
            Ask::Quit => self.quit(),
            Ask::List => panel.lists = true,
            Ask::Play { window, act } => {
                panel.plays.push((HWND(window as _), act, false));
            }
            // It has been read, and has come as an event of its own.
            Ask::Preview { .. } => {}
        }
    }

    /// Undoes all that hangs on the panel.
    fn let_go(&mut self) {
        self.switch(|app| app.panel = None);
        self.settings.end_preview();
        let screens = self.screens.iter_mut();
        screens.for_each(|screen| screen.view.plays = Default::default());
    }

    fn tell(&mut self, report: Report) {
        let panel = self.panel.as_ref();
        if panel.is_some_and(|panel| !panel.guest.tell(report)) {
            self.let_go();
        }
    }

    /// Tells the panel what is new after a frame.
    pub fn report(&mut self) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let (plays, lists) = (
            std::mem::take(&mut panel.plays),
            std::mem::take(&mut panel.lists),
        );
        let file = self.settings.file().map(std::path::absolute);
        let file = file.and_then(Result::ok);
        let status = Status {
            on: self.on,
            file: file.map(|file| file.to_string_lossy().into()),
            mistake: self.settings.mistake().cloned(),
            said: Said::of(&self.args.given()),
            blocked: self.blocked.clone(),
        };
        let is_new = panel.status.as_ref() != Some(&status);
        panel.status = Some(status.clone());
        if is_new {
            self.tell(Report::Status(status));
        }
        for (hwnd, act, begins) in plays {
            let window = hwnd.0 as i64;
            self.tell(Report::Played {
                window,
                act,
                begins,
            });
        }
        if lists {
            let windows = self.list();
            self.tell(Report::Windows(windows));
        }
    }

    /// The window that is to look as if it had the focus, of those in `below` or any other.
    pub fn front(&mut self, below: &[HWND], progman: HWND) -> HWND {
        let front = Front::of(desktop::front(progman, self.args.only_pid));
        if front.hwnd != progman
            && front.process != std::process::id()
            && below.contains(&front.hwnd)
            && desktop::is_showing(front.hwnd, self.args.only_pid)
        {
            self.fronts.note(front);
        }
        let panel = self.panel.as_ref().map(|panel| panel.guest.process);
        let is_there = |front: &Front| desktop::is_the_same(front.hwnd, front.thread);
        let is_topmost = desktop::is_topmost(front.hwnd);
        self.fronts.choose(front, panel, is_topmost, is_there)
    }

    /// The windows of programs that are drawn, also those that are to be as Windows draws them. The same during a pause.
    fn list(&mut self) -> Vec<Listed> {
        let only_pid = self.args.only_pid;
        let (Some(progman), Ok(monitors)) = (desktop::progman(only_pid), desktop::monitors())
        else {
            return vec![];
        };
        let mut below = desktop::top_level(&[]);
        below.retain(|&hwnd| !desktop::is_topmost(hwnd));
        let front = self.front(&below, progman);
        let settings = &self.settings;
        let any = |hwnd, dark, focused| {
            let facts = settings.facts(hwnd, dark, focused);
            Some(settings.choice(&facts))
        };
        let windows = desktop::to_draw(&below, progman, only_pid, front, any);
        let is_on = |w: &Window| monitors.iter().any(|m| w.is_on(&m.place));
        let windows = windows.into_iter().filter(is_on);
        let listed = windows.filter_map(|window| {
            let state = window.state?;
            let facts = settings.facts(window.hwnd, state.dark, state.active);
            let frame = window.frame;
            Some(Listed {
                window: window.hwnd.0 as i64,
                exe: facts.exe,
                title: facts.title,
                dark: facts.dark,
                focused: facts.focused,
                place: [frame.left, frame.top, frame.right, frame.bottom],
            })
        });
        listed.take(MOST_WINDOWS).collect()
    }

    /// Is redrawn to draw?
    pub fn is_on(&self) -> bool {
        self.on && !self.panel.as_ref().is_some_and(|panel| panel.holds)
    }

    /// Changes something that this depends on.
    pub fn switch(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.is_on();
        change(self);
        if self.is_on() != before {
            self.go_or_rest();
        }
        self.tell_tray();
        CHANGED.set();
    }

    /// Lets the icon say how it stands. A hold is no pause, so it hears nothing of that.
    pub fn tell_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.show(self.on, self.blocked.is_some());
        }
    }

    /// Ends the main loop with its next round.
    pub fn quit(&mut self) {
        unsafe { PostQuitMessage(0) };
        CHANGED.set();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(window: isize, process: u32) -> Front {
        Front {
            hwnd: HWND(window as _),
            thread: process,
            process,
        }
    }

    /// Which one looks as if it had the focus when these had it one after the other, and the panel is this process.
    fn after(all: &[Front], panel: Option<u32>, gone: isize) -> isize {
        let mut fronts = Fronts::default();
        all.iter().for_each(|now| fronts.note(*now));
        let is_there = |front: &Front| front.hwnd.0 as isize != gone;
        let now = *all.last().unwrap();
        fronts.choose(now, panel, true, is_there).0 as isize
    }

    #[test]
    fn the_window_before_the_panel_looks_as_if_it_had_the_focus() {
        let [one, two, other, panel, second] =
            [(1, 10), (2, 10), (3, 11), (9, 20), (8, 20)].map(|(w, p)| front(w, p));
        assert_eq!(after(&[one, two], Some(20), 0), 2);
        assert_eq!(after(&[one, two, panel], Some(20), 0), 2);
        // Also if it had it before it was connected, and in whatever window of its own.
        assert_eq!(after(&[one, panel, second], Some(20), 0), 1);
        assert_eq!(after(&[one, other, second, panel], Some(20), 0), 3);
        // Without a panel, or without that window, it is as it is.
        assert_eq!(after(&[one, panel], None, 0), 9);
        assert_eq!(after(&[one, panel], Some(30), 0), 9);
        assert_eq!(after(&[one, two, panel], Some(20), 2), 9);
    }

    #[test]
    fn a_topmost_panel_is_not_among_those_that_are_drawn() {
        let mut fronts = Fronts::default();
        fronts.note(front(1, 10));
        let chosen = fronts.choose(front(9, 20), Some(20), true, |_| true);
        assert_eq!(chosen.0 as isize, 1);
        // Before any other had it.
        let is_there = |f: &Front| !f.hwnd.is_invalid();
        let chosen = Fronts::default().choose(front(9, 20), Some(20), true, is_there);
        assert_eq!(chosen.0 as isize, 9);
    }

    #[test]
    fn a_panel_that_is_not_topmost_has_the_focus_like_any_other_window() {
        let mut fronts = Fronts::default();
        fronts.note(front(1, 10));
        fronts.note(front(9, 20));
        let chosen = |is_topmost| fronts.choose(front(9, 20), Some(20), is_topmost, |_| true);
        assert_eq!(chosen(false).0 as isize, 9);
        // Once it is topmost again, the one before it.
        assert_eq!(chosen(true).0 as isize, 1);
    }

    #[test]
    fn an_invisible_window_does_not_hide_the_previous_focused_window() {
        let mut fronts = Fronts::default();
        let prev = front(1, 10);
        let hidden_tray = front(2, 30);
        let panel = front(9, 20);
        fronts.note(prev);
        fronts.note(hidden_tray);
        // Only `prev` is visible/present; `hidden_tray` is not.
        let chosen = fronts.choose(panel, Some(20), true, |f| f.hwnd == prev.hwnd);
        assert_eq!(chosen.0 as isize, 1);
    }
}
