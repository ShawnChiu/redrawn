//! Covers the desktop with the wallpaper and draws every window on top of it. The real windows
//! stay where they are, right below, and take all input.
mod act;
mod args;
mod capture;
mod close;
mod coming;
mod contents;
mod corner;
mod cover;
mod desktop;
mod draw;
mod dress;
mod events;
mod files;
mod glass;
mod look;
#[cfg(test)]
mod memory;
mod motion;
mod ordinal;
mod overlay;
mod panel;
mod pictures;
mod pipe;
mod play;
mod resize;
mod screen;
mod settings;
mod shader;
mod shadow;
mod tray;
mod tree;
mod trouble;
mod turn;
mod view;

use args::Args;
use desktop::Dwm;
use events::{CHANGED, Ears, Signal, URGENT};
use panel::{Fronts, Panel};
use pipe::Pipe;
use screen::{Desk, Screen};
use settings::Settings;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tray::Tray;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Catches what has no event, such as a changed opacity.
const POLL: Duration = Duration::from_millis(250);
/// The watchdog has to hear from the main loop, also when there is nothing to do.
const IDLE: Duration = Duration::from_secs(1);
const WATCHDOG_TICK: Duration = Duration::from_millis(500);
const WATCHDOG_TICKS: u32 = 6;

/// Watchdog ticks since the main loop last came round.
static SILENT: AtomicU32 = AtomicU32::new(0);
static FAILURES: AtomicU32 = AtomicU32::new(0);

/// Reports something that failed but does not end the program.
fn complain(text: &str) {
    FAILURES.fetch_add(1, Relaxed);
    eprintln!("{text}");
}

fn main() {
    let args = Args::parse(std::env::args().skip(1)).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    if let Err(e) = run(args) {
        eprintln!("redrawn stopped: {e}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<()> {
    let started = Instant::now();
    if !args.cloak {
        // First of all: without it nobody could get rid of the stage.
        take_hotkey()?;
    }
    unsafe { DisableProcessWindowsGhosting() };
    let mut app = App::new(args)?;
    std::thread::spawn(watchdog);
    loop {
        SILENT.store(0, Relaxed);
        let mut wait = if app.is_due() {
            Duration::ZERO
        } else {
            app.pause()
        };
        if let Some(limit) = app.args.seconds {
            let Some(left) = limit
                .checked_sub(started.elapsed())
                .filter(|t| !t.is_zero())
            else {
                break;
            };
            wait = wait.min(left + Duration::from_millis(1));
        }
        unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[URGENT.event(), CHANGED.event()]),
                wait.as_millis() as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if !app.take_messages() {
            break;
        }
        if app.dwm.as_mut().is_some_and(|dwm| dwm.restarted()) {
            return Err(Error::new(E_ABORT, "Windows has restarted its compositor"));
        }
        app.catch_up();
        if app.is_due() {
            // DWM shows a moved window one frame later than it applies our commit. Only when both
            // reading and committing happen at the start of a frame do they stay together. It
            // also keeps us from working more than once a frame.
            let start = Instant::now();
            while !wait_for_frame(&URGENT) {
                app.catch_up();
                if start.elapsed() > POLL {
                    break; // One urgent thing after the other, but the rest may not wait for ever.
                }
            }
            if !app.take_messages() {
                break;
            }
            app.update();
        }
    }
    app.print_summary();
    Ok(())
}

/// True at the start of a frame, or after 100 ms without one. False as soon as there is something urgent.
fn wait_for_frame(urgent: &Signal) -> bool {
    let woken = unsafe { DCompositionWaitForCompositorClock(Some(&[urgent.event()]), 100) };
    // Fails at once while the display is off. Then nobody sees when we draw, only how often.
    if woken > WAIT_OBJECT_0.0 + 1 && woken != WAIT_TIMEOUT.0 {
        std::thread::sleep(Duration::from_millis(16));
    }
    woken != WAIT_OBJECT_0.0
}

/// Ctrl+Alt+Backspace. Fails when another program or another stage has it.
fn take_hotkey() -> Result<()> {
    let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    unsafe { RegisterHotKey(None, 1, keys, VK_BACK.0 as u32) }
        .inspect_err(|_| eprintln!("Ctrl+Alt+Backspace is taken: perhaps redrawn runs already"))
}

/// A stage that no longer follows the desktop is a frozen picture over it. The main thread may
/// be stuck, so this ends the process from outside. It counts its own ticks instead of
/// comparing times, because the clock goes on while the computer sleeps.
fn watchdog() {
    loop {
        std::thread::sleep(WATCHDOG_TICK);
        if is_stuck(&SILENT) {
            // From another thread: the main one may be stuck while it writes there itself.
            let say = || eprintln!("redrawn stopped: its main thread was stuck for 3 s");
            let _ = std::thread::Builder::new().spawn(say);
            std::thread::sleep(Duration::from_millis(100));
            unsafe {
                let _ = TerminateProcess(GetCurrentProcess(), 3);
            }
        }
    }
}

/// Has nobody set `silent` back for too many ticks? This is one more.
fn is_stuck(silent: &AtomicU32) -> bool {
    silent.fetch_add(1, Relaxed) >= WATCHDOG_TICKS
}

struct App {
    args: Args,
    settings: Settings,
    on: bool,
    ears: Option<Ears>,
    dwm: Option<Dwm>,
    screen: Screen,
    fronts: Fronts,
    /// None for tests that have not asked for one.
    pipe: Option<Pipe>,
    panel: Option<Panel>,
    /// The icon in the notification area. None for tests, or if there can be none.
    tray: Option<Tray>,
    /// When it last looked at the desktop.
    last: Option<Instant>,
    updates: u32,
    most: usize,
    spent: Duration,
    worst: Duration,
}

impl App {
    fn new(args: Args) -> Result<Self> {
        let monitor = desktop::monitor()?;
        let settings = Settings::new(&args);
        let screen = Screen::new(monitor, &args, &settings)?;
        let reading = panel::reading(&args, &settings);
        Ok(Self {
            settings,
            on: true,
            ears: Some(Ears::new(args.only_pid)),
            dwm: Dwm::find(),
            screen,
            fronts: Fronts::default(),
            pipe: args.pipe_name().map(|name| Pipe::new(name, reading)),
            panel: None,
            tray: (!args.is_test()).then(|| Tray::new(&args)).flatten(),
            last: None,
            updates: 0,
            most: 0,
            spent: Duration::ZERO,
            worst: Duration::ZERO,
            args,
        })
    }

    /// False when the program was asked to end.
    fn take_messages(&mut self) -> bool {
        let mut message = MSG::default();
        let mut go_on = true;
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            match message.message {
                WM_HOTKEY => self.toggle(),
                WM_QUIT => go_on = false,
                _ => {
                    unsafe { DispatchMessageW(&message) };
                }
            }
        }
        go_on
    }

    fn toggle(&mut self) {
        self.switch(|app| app.on = !app.on);
    }

    /// After a change of `is_on`.
    fn go_or_rest(&mut self) {
        self.ears = self.is_on().then(|| Ears::new(self.args.only_pid));
        self.screen.rest();
    }

    fn is_due(&self) -> bool {
        let poll = self.last.is_none_or(|t| t.elapsed() >= POLL);
        CHANGED.is_set() || (poll && (self.looks_again() || !self.screen.overlay.is_off()))
    }

    /// Whether anything can change without anybody telling. The panel wants to know of the file also during a pause.
    fn looks_again(&self) -> bool {
        self.is_on() || self.panel.is_some()
    }

    fn pause(&self) -> Duration {
        let since = self.last.map_or(POLL, |t| t.elapsed());
        if self.looks_again() {
            POLL.saturating_sub(since) + Duration::from_millis(1)
        } else {
            IDLE
        }
    }

    /// Does what cannot wait for the next frame. DWM already shows something else in the place of the
    /// picture of a window that is gone, a grey card if it was hidden, and has cut the picture of one
    /// that has become smaller. Nothing else is touched, or it would be ahead of DWM.
    fn catch_up(&mut self) {
        if !URGENT.clear() {
            return;
        }
        let since = self.last.unwrap_or_else(Instant::now);
        if self.screen.has_lost_wallpaper() {
            self.update(); // Steps aside.
        } else if let Ok(monitor) = desktop::monitor() {
            self.screen.catch_up(&monitor, since);
        }
    }

    /// Looks at the desktop and shows it, or steps aside when that is not possible right now:
    /// better the real windows than a wrong picture of them.
    fn update(&mut self) {
        CHANGED.clear();
        self.hear();
        self.hear_tray();
        let start = Instant::now();
        let since = self.last.replace(start).unwrap_or(start);
        let mut ready = false;
        if self.is_on() && !self.screen.is_waiting(start) {
            match self.draw(since) {
                Ok(complete) => ready = complete,
                Err(e) => self.screen.fail(&e, start),
            }
            let spent = start.elapsed();
            self.updates += 1;
            self.spent += spent;
            self.worst = self.worst.max(spent);
        }
        self.screen.show(ready);
        self.report();
    }

    /// Brings the screen up to date with the desktop, at which it looked last at the time `since`. False when it may not be
    /// shown.
    fn draw(&mut self, since: Instant) -> Result<bool> {
        let before = events::places();
        let only_pid = self.args.only_pid;
        let Some(progman) = desktop::progman(only_pid) else {
            self.screen.forget_wallpaper()?;
            return Ok(false);
        };
        let monitor = desktop::monitor()?;
        let overlay = &mut self.screen.overlay;
        let ours = [overlay.stage, overlay.wallpaper];
        let mut list = desktop::top_level(&ours);
        if desktop::full_screen(&list, progman, &monitor, only_pid) {
            self.screen.rest();
            return Ok(false);
        }

        overlay.fit(monitor)?;
        if overlay.below(&list, only_pid).is_none() {
            overlay.place(&list, only_pid)?;
            list = desktop::top_level(&ours);
        }
        // Still out of place when others were faster; then the next look has to do it.
        let Some(below) = overlay.below(&list, only_pid) else {
            return Ok(false);
        };
        let front = self.front(below, progman);
        self.screen.prepare(&self.args, &self.settings)?;
        self.settings.refresh(&self.args);
        if self.settings.have_changed() {
            self.screen.renew_looks(&self.settings);
        }
        let there = self.screen.there(&list, only_pid);
        let look = |hwnd, dark, active| self.settings.look(hwnd, dark, active);
        let mut windows = desktop::to_draw(below, progman, only_pid, front, look);
        let places = windows.iter().map(|w| (w.hwnd, (w.rect, w.frame)));
        events::set_drawn(places.chain([(progman, Default::default())]));
        // Nobody has heard of one that was new and went before that.
        windows.retain(|w| desktop::is_there(w.hwnd));
        if self.args.no_motion {
            windows.iter_mut().for_each(|w| w.moves = false);
        }
        let desk = Desk {
            progman,
            windows,
            before,
            since,
        };
        let complete = self
            .screen
            .draw(&desk, &there, &monitor, self.panel.as_mut())?;
        self.most = self.most.max(self.screen.count());
        Ok(complete)
    }

    fn print_summary(&self) {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!(
            "windows drawn {} (most {}), failed {}, updates {}, mean {:.2} ms, worst {:.2} ms",
            self.screen.count(),
            self.most,
            FAILURES.load(Relaxed),
            self.updates,
            ms(self.spent) / self.updates.max(1) as f64,
            ms(self.worst),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stuck_program_is_ended() {
        let silent = AtomicU32::new(0);
        // It comes round at least that often, also when there is nothing to do.
        let idle = (IDLE.as_millis() / WATCHDOG_TICK.as_millis()) as u32 + 1;
        for _ in 0..100 {
            assert!((0..idle).all(|_| !is_stuck(&silent)));
            silent.store(0, Relaxed);
        }
        let ticks = (1..).find(|_| is_stuck(&silent)).unwrap();
        assert_eq!(ticks * WATCHDOG_TICK, Duration::from_millis(3500));
    }
}
