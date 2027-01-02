//! Covers the desktop with the wallpaper and draws every window on top of it. The real windows
//! stay where they are, right below, and take all input.
mod about;
mod act;
mod args;
mod blocked;
mod capture;
mod card;
mod close;
mod coming;
mod command;
mod contents;
mod corner;
mod cover;
mod cut;
mod desktop;
mod draw;
mod dress;
mod events;
mod files;
mod glass;
mod log;
mod look;
#[cfg(test)]
mod memory;
mod motion;
mod ordinal;
mod overlay;
mod panel;
mod patch;
mod pictures;
mod pipe;
mod play;
mod refresh;
mod resize;
mod screen;
mod settings;
mod shader;
mod shadow;
mod single;
mod tray;
mod tree;
mod trouble;
mod turn;
mod view;

use args::Args;
use card::Cards;
use command::{Asked, Commands};
use desktop::Dwm;
use events::{CHANGED, Ears, Signal, URGENT};
use panel::{Fronts, Panel};
use pipe::Pipe;
use screen::{Desk, Screen};
use settings::Settings;
use std::io::Write as _;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tray::Tray;
use view::View;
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
    log::say(text);
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if let Some(text) = args::answer(&words) {
        // `print!` would panic if the reader has gone already, and there is nothing to do about that.
        let _ = std::io::stdout().write_all(text.as_bytes());
        return;
    }
    let args = Args::parse(words.into_iter()).unwrap_or_else(|e| {
        // A shortcut may still have an option that is gone, and nobody sees stderr of that.
        log::refuse(&e);
        log::say(&format!("{e}\nTry redrawn --help"));
        std::process::exit(2);
    });
    if let Some(command) = args.command {
        let name = args.pipe.unwrap_or_else(redrawn_config::pipe::name);
        if let Err(e) = command::send(&name, command) {
            log::say(&e.to_string());
            std::process::exit(1);
        }
        return;
    }
    // First of all, and until the process ends: two stages over each other are never right.
    let _first = (!args.cloak).then(|| begin(&args)).flatten();
    if let Err(e) = run(args) {
        log::say(&format!("redrawn stopped: {e}"));
        std::process::exit(1);
    }
    // A run without this in the log was killed or has crashed.
    log::note("redrawn ends");
}

/// Begins the log, or ends the process if another redrawn runs already. If nobody can tell, the user still gets a stage.
fn begin(args: &Args) -> Option<single::First> {
    let first = single::claim(&redrawn_config::pipe::name());
    if let Ok(None) = first {
        log::refuse("another one runs already");
        log::say("redrawn runs already");
        std::process::exit(redrawn_config::RUNS_ALREADY);
    }
    // Before anything can fail that should be found in it.
    log::start(args);
    first.unwrap_or_else(|e| {
        log::say(&format!("cannot tell whether redrawn runs already: {e}"));
        None
    })
}

fn run(args: Args) -> Result<()> {
    let started = Instant::now();
    LazyLock::force(&refresh::START);
    if !args.cloak {
        // Before there is a stage, for this is the fastest way to get rid of it.
        take_hotkey();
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

/// Ctrl+Alt+Backspace. If another program has it, redrawn does without, for there are other ways to pause it.
fn take_hotkey() {
    let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    if unsafe { RegisterHotKey(None, 1, keys, VK_BACK.0 as u32) }.is_err() {
        log::say(
            "Ctrl+Alt+Backspace belongs to another program. \
             The icon in the notification area and `redrawn toggle` do the same.",
        );
    }
}

/// A stage that no longer follows the desktop is a frozen picture over it. The main thread may
/// be stuck, so this ends the process from outside. It counts its own ticks instead of
/// comparing times, because the clock goes on while the computer sleeps.
fn watchdog() {
    loop {
        std::thread::sleep(WATCHDOG_TICK);
        if is_stuck(&SILENT) {
            // From another thread: the main one may be stuck while it writes there itself.
            let say = || log::say("redrawn stopped: its main thread was stuck for 3 s");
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
    /// One for each monitor.
    screens: Vec<Screen>,
    fronts: Fronts,
    cards: Cards,
    /// The program for whose window redrawn steps aside, because Windows does not let it go below that. Empty if nobody knows
    /// its name.
    blocked: Option<String>,
    notices: blocked::Notices,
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
    /// None for tests that have not asked for one. Goes after all the rest, because its pipe may be all that tells others
    /// whether redrawn has ended.
    commands: Option<Commands>,
    /// Those that wait for an answer. Go after `commands`, or they would hear that they have failed when redrawn ends.
    asked: Vec<Asked>,
}

impl App {
    fn new(args: Args) -> Result<Self> {
        let settings = Settings::new(&args);
        let mut screens = vec![];
        for monitor in desktop::monitors()? {
            let mut screen = Screen::new(monitor, &args)?;
            screen.prepare(&args, &settings)?;
            screens.push(screen);
        }
        let reading = panel::reading(&settings);
        Ok(Self {
            settings,
            on: true,
            ears: Some(Ears::new()),
            dwm: Dwm::find(),
            screens,
            fronts: Fronts::default(),
            cards: Cards::default(),
            blocked: None,
            notices: blocked::Notices::default(),
            pipe: args.pipe_name().map(|name| Pipe::new(name, reading)),
            panel: None,
            tray: (!args.cloak).then(|| Tray::new(&args)).flatten(),
            last: None,
            updates: 0,
            most: 0,
            spent: Duration::ZERO,
            worst: Duration::ZERO,
            commands: args.pipe_name().map(|name| Commands::new(&name)),
            asked: vec![],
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
        self.ears = self.is_on().then(Ears::new);
        self.screens.iter_mut().for_each(Screen::rest);
    }

    fn is_due(&self) -> bool {
        let poll = self.last.is_none_or(|t| t.elapsed() >= POLL);
        let is_seen = self.screens.iter().any(|screen| !screen.overlay.is_off());
        CHANGED.is_set() || (poll && (self.looks_again() || is_seen))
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
        if self.screens.iter().any(Screen::has_lost_wallpaper) {
            self.update(); // Steps aside.
        } else {
            let times = screen::times(&self.screens);
            for (screen, times) in self.screens.iter_mut().zip(times) {
                screen.catch_up(times, since);
            }
        }
    }

    /// Looks at the desktop and shows it, or steps aside when that is not possible right now:
    /// better the real windows than a wrong picture of them.
    fn update(&mut self) {
        CHANGED.clear();
        self.hear();
        self.hear_tray();
        self.hear_commands();
        let start = Instant::now();
        let since = self.last.replace(start).unwrap_or(start);
        let mut screens = std::mem::take(&mut self.screens);
        let blocked = self.blocked.clone();
        // While the panel holds redrawn back, nobody looks, and it is as it was.
        if self.is_on() || !self.on {
            self.blocked = None;
        }
        if self.is_on() {
            if let Err(e) = self.draw(&mut screens, start, since) {
                screens.iter_mut().for_each(|screen| screen.fail(&e, start));
            }
            let spent = start.elapsed();
            self.updates += 1;
            self.spent += spent;
            self.worst = self.worst.max(spent);
        }
        if let Some(program) = self.blocked.as_ref().filter(|_| self.blocked != blocked) {
            complain(&blocked::line(program));
        }
        let program = self.blocked.as_deref();
        if self.notices.is_due(program, start)
            && let (Some(program), Some(tray)) = (program, &self.tray)
        {
            tray.notify(program);
        }
        screens.iter_mut().for_each(Screen::show);
        self.screens = screens;
        self.tell_tray();
        self.report();
        self.answer_commands();
    }

    /// Brings all of `screens` that may be shown up to date with the desktop, at which somebody looked last at the time `since`.
    /// What fails on one of them does not touch the others.
    fn draw(&mut self, screens: &mut Vec<Screen>, start: Instant, since: Instant) -> Result<()> {
        let before = events::places();
        let monitors = desktop::monitors()?;
        self.cards.fit(&monitors);
        let make = |monitor| Screen::new(monitor, &self.args);
        if screen::follow(screens, monitors, |screen| &mut screen.monitor, make)? {
            // Places may count from another point now, and windows go along with their monitor. None of them glides for that.
            screens.iter_mut().for_each(|s| s.view = View::default());
        }
        let Some(progman) = desktop::progman() else {
            return screens.iter_mut().try_for_each(Screen::forget_wallpaper);
        };
        self.settings.refresh();
        if self.settings.have_changed() {
            // Also those that step aside, for nobody tells them later.
            let screens = screens.iter_mut();
            screens.for_each(|screen| screen.renew_looks(&self.settings));
        }
        let ours = screens.iter().flat_map(|screen| screen.overlay.windows());
        let ours: Vec<HWND> = ours.collect();
        let mut list = desktop::top_level(&ours);
        self.cards.leave_out(&mut list);
        let mut shown = vec![];
        for screen in screens.iter_mut().filter(|s| !s.is_waiting(start)) {
            let monitor = &screen.monitor.place;
            if desktop::full_screen(&list, progman, monitor) {
                screen.rest();
            } else if let Err(e) = screen.overlay.fit(monitor) {
                screen.fail(&e, start);
            } else {
                shown.push(screen);
            }
        }
        if shown.is_empty() {
            return Ok(());
        }

        let mut has_changed = false;
        shown.retain_mut(|screen| {
            let monitor = &screen.monitor.place;
            let done = screen.overlay.place(&list, monitor);
            has_changed |= matches!(done, Ok(true));
            done.inspect_err(|e| screen.fail(e, start)).is_ok()
        });
        if has_changed {
            list = desktop::top_level(&ours);
            self.cards.leave_out(&mut list);
        }
        // Still out of place when others were faster; then the next look has to do it.
        let mut forbidden_by = None;
        shown.retain_mut(|screen| {
            let (overlay, monitor) = (&screen.overlay, &screen.monitor.place);
            let is_in_place = overlay.is_in_place(&list, monitor);
            if !is_in_place && overlay.forbidden_by.is_some() {
                forbidden_by = forbidden_by.or(overlay.forbidden_by);
                // That can last.
                screen.rest();
            }
            is_in_place
        });
        self.blocked = forbidden_by.map(|hwnd| desktop::program(hwnd).unwrap_or_default());
        if shown.is_empty() {
            return Ok(());
        }
        // Where the stage is in place, those are the ones below it.
        let is_below = |&h: &HWND| !desktop::is_topmost(h);
        let below: Vec<HWND> = list.iter().copied().filter(is_below).collect();
        let front = self.front(&below, progman);
        shown.retain_mut(|screen| {
            let done = screen.prepare(&self.args, &self.settings);
            done.inspect_err(|e| screen.fail(e, start)).is_ok()
        });
        let there = shown.iter().map(|screen| screen.there(&list));
        let there: Vec<_> = there.collect();
        let look = |hwnd, dark, active| self.settings.look(hwnd, dark, active);
        let mut windows = desktop::to_draw(&below, progman, front, look);
        let places = windows.iter().map(|w| (w.hwnd, (w.rect, w.frame)));
        events::set_drawn(places.chain([(progman, Default::default())]));
        // Nobody has heard of one that was new and went before that.
        windows.retain(|w| desktop::is_there(w.hwnd));
        let desk = Desk {
            progman,
            windows,
            before,
            since,
        };
        let times = screen::times(shown.iter().map(|screen| &**screen));
        for ((screen, there), times) in shown.into_iter().zip(there).zip(times) {
            if let Err(e) = screen.draw(&desk, &there, times, self.panel.as_mut()) {
                screen.fail(&e, start);
            }
        }
        self.most = self.most.max(screens.iter().map(Screen::count).sum());
        Ok(())
    }

    fn print_summary(&self) {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!(
            "windows drawn {} (most {}), failed {}, updates {}, mean {:.2} ms, worst {:.2} ms",
            self.screens.iter().map(Screen::count).sum::<usize>(),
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
