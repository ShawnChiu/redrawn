//! Covers the desktop with the wallpaper and draws every window on top of it. The real windows
//! stay where they are, right below, and take all input.
mod args;
mod desktop;
mod draw;
mod overlay;

use args::Args;
use draw::{Painter, Wallpaper};
use overlay::Overlay;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Catches what has no event, such as a changed opacity.
const POLL: Duration = Duration::from_millis(250);
/// The watchdog has to hear from the main loop, also when there is nothing to do.
const IDLE: Duration = Duration::from_secs(1);
const WATCHDOG_TICK: Duration = Duration::from_millis(500);
const WATCHDOG_TICKS: u32 = 6;

/// Set by the event hooks: the desktop is not as it was last drawn.
static CHANGED: AtomicBool = AtomicBool::new(true);
/// Watchdog ticks since the main loop last came round.
static SILENT: AtomicU32 = AtomicU32::new(0);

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
    let mut last = None;
    loop {
        SILENT.store(0, Relaxed);
        let mut wait = if app.on { POLL } else { IDLE };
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
        let mut message = MSG::default();
        let mut quit = false;
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            match message.message {
                WM_HOTKEY => app.toggle()?,
                WM_QUIT => quit = true,
                _ => {
                    unsafe { DispatchMessageW(&message) };
                }
            }
        }
        if quit {
            break;
        }
        let due = last.is_none_or(|t: Instant| t.elapsed() >= POLL);
        if app.on && (CHANGED.swap(false, Relaxed) || due) {
            app.update()?;
            last = Some(Instant::now());
        }
    }
    app.print_summary();
    Ok(())
}

/// Ctrl+Alt+F12. Fails when another program or another stage has it.
fn take_hotkey() -> Result<()> {
    let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    unsafe { RegisterHotKey(None, 1, keys, VK_F12.0 as u32) }
        .inspect_err(|_| eprintln!("Ctrl+Alt+F12 is taken, perhaps by another desktop-stage"))
}

/// A stage that no longer follows the desktop is a frozen picture over it. The main thread may
/// be stuck, so this ends the process from outside. It counts its own ticks instead of
/// comparing times, because the clock goes on while the computer sleeps.
fn watchdog() {
    loop {
        std::thread::sleep(WATCHDOG_TICK);
        if SILENT.fetch_add(1, Relaxed) >= WATCHDOG_TICKS {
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
    // Dropped in this order.
    wallpaper: Option<Wallpaper>,
    painter: Painter,
    overlay: Overlay,
    updates: u32,
    most: usize,
    spent: Duration,
    worst: Duration,
}

impl App {
    fn new(args: Args) -> Result<Self> {
        let overlay = Overlay::new(desktop::monitor()?)?;
        let painter = Painter::new(overlay.stage, args.mark, args.no_147, args.no_interop)?;
        Ok(Self {
            args,
            on: true,
            hooks: hook_events(),
            wallpaper: None,
            painter,
            overlay,
            updates: 0,
            most: 0,
            spent: Duration::ZERO,
            worst: Duration::ZERO,
        })
    }

    fn toggle(&mut self) -> Result<()> {
        self.on = !self.on;
        if self.on {
            self.hooks = hook_events();
            CHANGED.store(true, Relaxed);
        } else {
            unhook(&mut self.hooks);
            self.overlay.hide()?;
        }
        Ok(())
    }

    /// Brings both windows up to date with the desktop, and shows or hides them.
    fn update(&mut self) -> Result<()> {
        let start = Instant::now();
        self.painter.check_device()?;
        let monitor = desktop::monitor()?;
        let Some(progman) = desktop::progman() else {
            self.wallpaper = None;
            return self.overlay.hide();
        };
        if !self.args.cloak && desktop::full_screen(progman, monitor) {
            return self.overlay.hide();
        }

        self.overlay.fit(monitor)?;
        let mut list = desktop::top_level();
        if self.overlay.below(&list).is_none() {
            self.overlay.place(&list)?;
            list = desktop::top_level();
        }
        // Still out of place when others were faster; then the next look has to do it.
        if let Some(below) = self.overlay.below(&list) {
            let windows = desktop::to_draw(below, progman, monitor, self.args.only_pid);
            self.painter.draw(&windows, &monitor)?;
        }
        if self.wallpaper.as_ref().is_none_or(|w| w.progman != progman) {
            self.wallpaper = Some(Wallpaper::new(self.overlay.wallpaper, progman)?);
        }
        if let (Some(wallpaper), Some(place)) = (&mut self.wallpaper, desktop::rect(progman)) {
            wallpaper.draw(&place, &monitor)?;
        }
        if !self.args.cloak {
            self.overlay.show()?;
        }

        let spent = start.elapsed();
        self.updates += 1;
        self.spent += spent;
        self.worst = self.worst.max(spent);
        self.most = self.most.max(self.painter.count());
        Ok(())
    }

    fn print_summary(&self) {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!(
            "windows drawn {} (most {}), failed {}, updates {}, mean {:.2} ms, worst {:.2} ms",
            self.painter.count(),
            self.most,
            self.painter.failures,
            self.updates,
            ms(self.spent) / self.updates.max(1) as f64,
            ms(self.worst),
        );
    }
}

/// The events that can change what has to be drawn.
fn hook_events() -> Vec<HWINEVENTHOOK> {
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    ranges
        .map(|(from, to)| unsafe { SetWinEventHook(from, to, None, Some(on_event), 0, 0, flags) })
        .to_vec()
}

fn unhook(hooks: &mut Vec<HWINEVENTHOOK>) {
    for hook in hooks.drain(..) {
        let _ = unsafe { UnhookWinEvent(hook) };
    }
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
    // Most events are about the cursor or about controls inside a window.
    let desktop = unsafe { GetDesktopWindow() };
    let relevant = if event == EVENT_OBJECT_REORDER {
        hwnd == desktop
    } else {
        let parent = unsafe { GetAncestor(hwnd, GA_PARENT) };
        // A window that is gone has no parent any more.
        object == OBJID_WINDOW.0 && child == 0 && (parent == desktop || parent.is_invalid())
    };
    if relevant {
        CHANGED.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hotkey_can_be_taken_only_once() {
        // The first one may fail too, when a stage is running right now.
        let _first = take_hotkey();
        std::thread::spawn(|| assert!(take_hotkey().is_err()))
            .join()
            .unwrap();
        let _ = unsafe { UnregisterHotKey(None, 1) };
    }
}
