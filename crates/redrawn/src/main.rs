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
mod overlay;
mod panel;
mod pictures;
mod pipe;
mod play;
mod resize;
mod settings;
mod shader;
mod shadow;
#[cfg(all(test, feature = "visual"))]
mod tests;
mod tray;
mod tree;
mod turn;

use args::Args;
use coming::Coming;
use desktop::{Dwm, Window};
use draw::{Painter, Wallpaper};
use events::{CHANGED, Ears, Signal, URGENT};
use motion::Motion;
use overlay::Overlay;
use panel::{Fronts, Panel};
use pipe::Pipe;
use play::Plays;
use settings::Settings;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tray::Tray;
use turn::Turns;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Catches what has no event, such as a changed opacity.
const POLL: Duration = Duration::from_millis(250);
/// How long to step aside after something failed.
const RETRY: Duration = Duration::from_secs(1);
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
        if SILENT.fetch_add(1, Relaxed) >= WATCHDOG_TICKS {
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

struct App {
    args: Args,
    settings: Settings,
    on: bool,
    ears: Option<Ears>,
    dwm: Option<Dwm>,
    // Dropped in this order.
    wallpaper: Option<Wallpaper>,
    painter: Option<Painter>,
    overlay: Overlay,
    turns: Turns,
    motion: Motion,
    fronts: Fronts,
    /// None for tests that have not asked for one.
    pipe: Option<Pipe>,
    panel: Option<Panel>,
    plays: Plays,
    coming: Coming,
    /// The icon in the notification area. None for tests, or if there can be none.
    tray: Option<Tray>,
    /// When it last looked at the desktop, and until when it stays away after a failure.
    last: Option<Instant>,
    retry: Option<Instant>,
    trouble: String,
    updates: u32,
    most: usize,
    spent: Duration,
    worst: Duration,
}

impl App {
    fn new(args: Args) -> Result<Self> {
        let overlay = Overlay::new(desktop::monitor()?, args.cloak)?;
        let settings = Settings::new(&args);
        let painter = Painter::new(overlay.stage, &args, &settings)?;
        let reading = panel::reading(&args, &settings);
        Ok(Self {
            settings,
            on: true,
            ears: Some(Ears::new(args.only_pid)),
            dwm: Dwm::find(),
            wallpaper: None,
            painter: Some(painter),
            overlay,
            turns: Turns::default(),
            motion: Motion::default(),
            fronts: Fronts::default(),
            pipe: args.pipe_name().map(|name| Pipe::new(name, reading)),
            panel: None,
            plays: Plays::default(),
            coming: Coming::default(),
            tray: (!args.is_test()).then(|| Tray::new(&args)).flatten(),
            last: None,
            retry: None,
            trouble: String::new(),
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
        self.rest();
    }

    fn rest(&mut self) {
        self.coming = Coming::default();
        if let Some(painter) = &mut self.painter {
            painter.rest();
        }
    }

    fn is_due(&self) -> bool {
        let poll = self.last.is_none_or(|t| t.elapsed() >= POLL);
        CHANGED.is_set() || (poll && (self.looks_again() || !self.overlay.is_off()))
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
        // A minimized window has become tiny, too.
        let is_gone = |h| !desktop::is_there(h);
        let since = self.last.unwrap_or_else(Instant::now);
        if self.wallpaper.as_ref().is_some_and(|w| is_gone(w.progman)) {
            self.update(); // Steps aside.
        } else if let (Some(painter), Ok(monitor)) = (&mut self.painter, desktop::monitor()) {
            let (now, dragged) = (painter.next_frame(), events::dragged());
            let glides = |h| self.motion.glides(h, now, dragged);
            let can_cover = |h| self.motion.can_cover(h, now, dragged);
            let done = painter.take_off(is_gone);
            if let Err(e) = done.and_then(|_| painter.shrink(&monitor, since, glides, can_cover)) {
                self.complain(e);
            }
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
        let waiting = self.retry.is_some_and(|t| t > start);
        let mut ready = false;
        if self.is_on() && !waiting {
            match self.draw(since) {
                Ok(complete) => ready = complete,
                Err(e) => {
                    self.complain(e);
                    // Whatever it was, a lost graphics device or Explorer closing: start afresh.
                    self.wallpaper = None;
                    self.painter = None;
                    self.retry = Some(start + RETRY);
                }
            }
            let spent = start.elapsed();
            self.updates += 1;
            self.spent += spent;
            self.worst = self.worst.max(spent);
        }
        match self.overlay.step(ready) {
            Ok(true) => {}
            Ok(false) => CHANGED.set(), // The rest in the next frame.
            Err(e) => self.complain(e),
        }
        if ready {
            self.trouble.clear();
        } else {
            // Windows that come back with the stage are where they are, and as they are.
            (self.motion, self.turns, self.plays, self.coming) = Default::default();
        }
        self.report();
    }

    /// The same trouble only once, until it is over.
    fn complain(&mut self, e: Error) {
        let text = format!("stepping aside: {e}");
        if text != self.trouble {
            complain(&text);
            self.trouble = text;
        }
    }

    /// Brings both windows up to date with the desktop, at which it looked last at the time `since`. False when they may not
    /// be shown.
    fn draw(&mut self, since: Instant) -> Result<bool> {
        let before = events::places();
        let only_pid = self.args.only_pid;
        let Some(progman) = desktop::progman(only_pid) else {
            self.wallpaper = None;
            if let Some(painter) = &mut self.painter {
                painter.clear_wallpaper()?;
            }
            return Ok(false);
        };
        let monitor = desktop::monitor()?;
        let ours = [self.overlay.stage, self.overlay.wallpaper];
        let mut list = desktop::top_level(&ours);
        if desktop::full_screen(&list, progman, &monitor, only_pid) {
            self.rest();
            return Ok(false);
        }

        self.overlay.fit(monitor)?;
        if self.overlay.below(&list, only_pid).is_none() {
            self.overlay.place(&list, only_pid)?;
            list = desktop::top_level(&ours);
        }
        // Still out of place when others were faster; then the next look has to do it.
        let Some(below) = self.overlay.below(&list, only_pid) else {
            return Ok(false);
        };
        let front = self.front(below, progman);
        let painter = match &mut self.painter {
            Some(painter) => painter,
            none => none.insert(Painter::new(
                self.overlay.stage,
                &self.args,
                &self.settings,
            )?),
        };
        painter.check_device()?;
        self.settings.refresh(&self.args);
        if self.settings.have_changed() {
            painter.renew_looks(&self.settings);
        }
        // Before they are looked at: one that comes in between still counts as new the next time. So does one that nobody
        // has seen yet, because its program cloaks it until it has painted.
        let is_there = |&h: &HWND| match self.motion.was_there(h) {
            true => desktop::is_there(h),
            false => desktop::is_showing(h, only_pid),
        };
        let there: Vec<HWND> = list.iter().copied().filter(is_there).collect();
        let look = |hwnd, dark, active| self.settings.look(hwnd, dark, active);
        let mut windows = desktop::to_draw(below, progman, only_pid, front, look);
        let choices = windows.iter();
        let choices = choices.filter_map(|w| {
            let state = w.state.as_ref()?;
            Some((w.id(), &state.choice, state.active))
        });
        if self.turns.step(choices, painter.next_frame()) {
            CHANGED.set(); // Comes round with every frame.
        }
        for window in &mut windows {
            if let Some(numbers) = self.turns.numbers(window.id()) {
                window.wear(numbers.clone());
            }
        }
        let places = windows.iter().map(|w| (w.hwnd, (w.rect, w.frame)));
        events::set_drawn(places.chain([(progman, Default::default())]));
        // Nobody has heard of one that was new and went before that.
        windows.retain(|w| desktop::is_there(w.hwnd));
        if let Some(panel) = &mut self.panel
            && !self.args.no_motion
        {
            panel.play(&mut self.plays, &windows, painter.next_frame());
        }
        if self
            .plays
            .step(&mut windows, &monitor, painter.next_frame())
        {
            CHANGED.set(); // Nobody tells when it is over.
        }
        let has_gone = |h| !desktop::is_there(h) || self.plays.has_closed(h);
        let is_gone = |h| !windows.iter().any(|w| w.hwnd == h) && has_gone(h);
        painter.take_off(is_gone)?;
        let mut waiting = painter.choose(&mut windows, progman, &monitor, &mut self.turns);
        let needs = |w: &Window| {
            !self.args.no_motion && !self.motion.was_there(w.hwnd) && painter.opens_with_file(w)
        };
        let is_coming = |w: &Window| painter.is_coming(w);
        let coming = &mut self.coming;
        waiting.extend(coming.step(&mut windows, Instant::now(), needs, is_coming));
        painter.expect(self.coming.all());
        if !waiting.is_empty() {
            CHANGED.set(); // Nobody tells when they have waited long enough.
        }
        if !waiting.is_empty() && self.overlay.is_off() {
            return Ok(false); // Rather a little later than without them.
        }
        let (now, dragged) = (painter.next_frame(), events::dragged());
        if self.args.no_motion {
            self.motion = Motion::default();
        } else {
            painter.cover_all(&windows, since, |h| self.motion.can_cover(h, now, dragged))?;
            close::add_kept(&mut windows, &painter.stack(), |h| self.motion.kept(h, now));
            painter.find_files(&mut windows);
            // A new one that waits opens when it is seen.
            let waits = |h| waiting.contains(&h) && !self.motion.was_there(h);
            let there = there.into_iter();
            let there = there.filter(|&h| !waits(h) && !self.plays.will_open(h));
            let there = there.map(|h| h.0 as isize).collect();
            if self.motion.step(&mut windows, there, now, dragged) {
                CHANGED.set(); // Comes round with every frame.
            }
            painter.hold((now, since), |h| self.motion.resized(h, now, dragged));
        }
        for window in windows.iter_mut().filter(|w| !w.kept) {
            let glides = self.motion.glides(window.hwnd, now, dragged);
            if window.output != 0
                && !window.pretends
                && let Some(output) = painter.shaders.output(window)
            {
                window.fit(output.size, glides, painter.shaders.rests(window));
                continue;
            }
            // DWM's picture has the size from before the frame began. If ours were larger than that,
            // there would be nothing in the rest of it.
            let known = before.iter().find(|(id, _)| *id == window.hwnd.0 as isize);
            if known.is_some_and(|(_, place)| window.limit(*place, glides)) {
                CHANGED.set(); // The rest in the next frame.
            }
        }
        windows.retain(|w| w.is_on(&monitor));

        let desktop = desktop::rect(progman);
        if let Some(place) = desktop {
            painter.draw_wallpaper(progman, &place, &monitor)?;
        }
        let complete = painter.draw(&windows, &monitor)?;
        if painter.covers() {
            CHANGED.set();
        }
        self.most = self.most.max(painter.count());

        if self.wallpaper.as_ref().is_none_or(|w| w.progman != progman) {
            self.wallpaper = Some(Wallpaper::new(self.overlay.wallpaper, progman)?);
        }
        if let (Some(wallpaper), Some(place)) = (&mut self.wallpaper, desktop) {
            wallpaper.draw(&place, &monitor)?;
        }
        Ok(complete)
    }

    fn print_summary(&self) {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!(
            "windows drawn {} (most {}), failed {}, updates {}, mean {:.2} ms, worst {:.2} ms",
            self.painter.as_ref().map_or(0, Painter::count),
            self.most,
            FAILURES.load(Relaxed),
            self.updates,
            ms(self.spent) / self.updates.max(1) as f64,
            ms(self.worst),
        );
    }
}
