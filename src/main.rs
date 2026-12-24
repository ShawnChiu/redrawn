//! Covers the desktop with the wallpaper and draws every window on top of it. The real windows
//! stay where they are, right below, and take all input.
mod args;
mod desktop;
mod draw;
mod dress;
mod fade;
mod glass;
mod look;
mod overlay;
mod shadow;
#[cfg(test)]
mod tests;
mod tree;

use args::Args;
use desktop::Dwm;
use draw::{Painter, Wallpaper};
use overlay::Overlay;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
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

/// Set by the event hooks: the desktop is not as it was last drawn.
static CHANGED: AtomicBool = AtomicBool::new(true);
/// Set by the same events, when a window that we draw was hidden or closed.
static GONE: AtomicBool = AtomicBool::new(false);
/// Watchdog ticks since the main loop last came round.
static SILENT: AtomicU32 = AtomicU32::new(0);
static FAILURES: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The windows on the stage, for the event hooks.
    static DRAWN: RefCell<Vec<HWND>> = const { RefCell::new(vec![]) };
}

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
        eprintln!("desktop-stage stopped: {e}");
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
                None,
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
        if app.is_due() {
            // DWM shows a moved window one frame later than it applies our commit. Only when both
            // reading and committing happen at the start of a frame do they stay together. It
            // also keeps us from working more than once a frame.
            // But a window that is gone has to go at once: DWM already shows something else in the
            // place of its picture, a grey card if it was hidden.
            if !GONE.load(Relaxed) {
                wait_for_frame();
                if !app.take_messages() {
                    break;
                }
            }
            app.update();
        }
    }
    app.print_summary();
    Ok(())
}

/// Returns at the start of a frame, or after 100 ms without one.
fn wait_for_frame() {
    let woken = unsafe { DCompositionWaitForCompositorClock(None, 100) };
    // Fails at once while the display is off. Then nobody sees when we draw, only how often.
    if woken != WAIT_OBJECT_0.0 && woken != WAIT_TIMEOUT.0 {
        std::thread::sleep(Duration::from_millis(16));
    }
}

/// Ctrl+Alt+Backspace. Fails when another program or another stage has it.
fn take_hotkey() -> Result<()> {
    let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    unsafe { RegisterHotKey(None, 1, keys, VK_BACK.0 as u32) }
        .inspect_err(|_| eprintln!("Ctrl+Alt+Backspace is taken, perhaps by another desktop-stage"))
}

/// A stage that no longer follows the desktop is a frozen picture over it. The main thread may
/// be stuck, so this ends the process from outside. It counts its own ticks instead of
/// comparing times, because the clock goes on while the computer sleeps.
fn watchdog() {
    loop {
        std::thread::sleep(WATCHDOG_TICK);
        if SILENT.fetch_add(1, Relaxed) >= WATCHDOG_TICKS {
            // From another thread: the main one may be stuck while it writes there itself.
            let say = || eprintln!("desktop-stage stopped: its main thread was stuck for 3 s");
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
    on: bool,
    hooks: Vec<HWINEVENTHOOK>,
    dwm: Option<Dwm>,
    // Dropped in this order.
    wallpaper: Option<Wallpaper>,
    painter: Option<Painter>,
    overlay: Overlay,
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
        let painter = new_painter(&overlay, &args)?;
        Ok(Self {
            on: true,
            hooks: hook(&EVENTS, args.only_pid),
            dwm: Dwm::find(),
            wallpaper: None,
            painter: Some(painter),
            overlay,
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
        self.on = !self.on;
        if self.on {
            self.hooks = hook(&EVENTS, self.args.only_pid);
        } else {
            for hook in self.hooks.drain(..) {
                let _ = unsafe { UnhookWinEvent(hook) };
            }
        }
        CHANGED.store(true, Relaxed);
    }

    fn is_due(&self) -> bool {
        let poll = self.last.is_none_or(|t| t.elapsed() >= POLL);
        CHANGED.load(Relaxed) || (poll && (self.on || !self.overlay.is_off()))
    }

    fn pause(&self) -> Duration {
        let since = self.last.map_or(POLL, |t| t.elapsed());
        if self.on {
            POLL.saturating_sub(since) + Duration::from_millis(1)
        } else {
            IDLE
        }
    }

    /// Looks at the desktop and shows it, or steps aside when that is not possible right now:
    /// better the real windows than a wrong picture of them.
    fn update(&mut self) {
        CHANGED.store(false, Relaxed);
        GONE.store(false, Relaxed);
        let start = Instant::now();
        self.last = Some(start);
        let waiting = self.retry.is_some_and(|t| t > start);
        let mut ready = false;
        if self.on && !waiting {
            match self.draw() {
                Ok(complete) => ready = complete,
                Err(e) => {
                    self.report(e);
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
            Ok(false) => CHANGED.store(true, Relaxed), // The rest in the next frame.
            Err(e) => self.report(e),
        }
        if ready {
            self.trouble.clear();
        }
    }

    /// The same trouble only once, until it is over.
    fn report(&mut self, e: Error) {
        let text = format!("stepping aside: {e}");
        if text != self.trouble {
            complain(&text);
            self.trouble = text;
        }
    }

    /// Brings both windows up to date with the desktop. False when they may not be shown.
    fn draw(&mut self) -> Result<bool> {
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
        let windows = desktop::to_draw(below, progman, monitor, only_pid, self.args.plain);
        DRAWN.set(windows.iter().map(|w| w.hwnd).chain([progman]).collect());

        let painter = match &mut self.painter {
            Some(painter) => painter,
            none => none.insert(new_painter(&self.overlay, &self.args)?),
        };
        painter.check_device()?;
        let desktop = desktop::rect(progman);
        if let Some(place) = desktop {
            painter.draw_wallpaper(progman, &place, &monitor)?;
        }
        let complete = painter.draw(&windows, &monitor)?;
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

fn new_painter(overlay: &Overlay, args: &Args) -> Result<Painter> {
    let glass = !args.plain && !args.no_glass;
    Painter::new(
        overlay.stage,
        args.mark,
        args.no_147,
        args.no_interop,
        glass,
    )
}

/// The events that can change what has to be drawn. Minimizing and restoring are moves too.
const EVENTS: [(u32, u32); 4] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];

fn hook(ranges: &[(u32, u32)], only_pid: Option<u32>) -> Vec<HWINEVENTHOOK> {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let pid = only_pid.unwrap_or(0);
    let mut hooks = vec![];
    for &(from, to) in ranges {
        let hook = unsafe { SetWinEventHook(from, to, None, Some(on_event), pid, 0, flags) };
        if !hook.is_invalid() {
            hooks.push(hook);
        }
    }
    if hooks.len() < ranges.len() {
        complain("some events cannot be heard, so the stage follows only four times a second");
    }
    hooks
}

extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let desktop = unsafe { GetDesktopWindow() };
    let drawn = DRAWN.with_borrow(|d| d.contains(&hwnd));
    let relevant = if event == EVENT_OBJECT_REORDER {
        hwnd == desktop
    } else {
        // Most events are about the cursor, about controls inside a window, or about hidden
        // windows, which programs close all the time. Those cannot change the picture.
        let visible = || unsafe { IsWindowVisible(hwnd).as_bool() };
        let top_level = || unsafe { GetAncestor(hwnd, GA_PARENT) } == desktop;
        object == OBJID_WINDOW.0 && child == 0 && (drawn || (visible() && top_level()))
    };
    if relevant {
        let gone = drawn && matches!(event, EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY);
        GONE.fetch_or(gone, Relaxed);
        CHANGED.store(true, Relaxed);
    }
}
