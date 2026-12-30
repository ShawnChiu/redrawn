//! Hears what happens to windows, on a thread of its own: the main one is deaf while it waits for a frame.
use crate::overlay::size;
use crate::{complain, desktop};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The desktop is not as it was last drawn.
pub static CHANGED: Signal = Signal::new(true);
/// A window that we draw was hidden or closed, or has another size.
pub static URGENT: Signal = Signal::new(false);
/// The windows on the stage and the desktop's own, and where each was last: the whole window and its frame.
static DRAWN: Mutex<Vec<(isize, (RECT, RECT))>> = Mutex::new(vec![]);

/// The window that the user is moving or resizing.
static DRAGGED: AtomicIsize = AtomicIsize::new(0);

pub fn set_drawn(windows: impl Iterator<Item = (HWND, (RECT, RECT))>) {
    *DRAWN.lock().unwrap() = windows.map(|(h, place)| (h.0 as isize, place)).collect();
}

/// Where they are, as far as heard or read.
pub fn places() -> Vec<(isize, (RECT, RECT))> {
    DRAWN.lock().unwrap().clone()
}

pub fn dragged() -> HWND {
    HWND(DRAGGED.load(SeqCst) as _)
}

/// Can be waited for.
pub struct Signal {
    on: AtomicBool,
    event: OnceLock<usize>,
}

impl Signal {
    pub const fn new(on: bool) -> Self {
        Self {
            on: AtomicBool::new(on),
            event: OnceLock::new(),
        }
    }

    pub fn set(&self) {
        if !self.on.swap(true, SeqCst) {
            let _ = unsafe { SetEvent(self.event()) };
        }
    }

    /// True when it was set.
    pub fn clear(&self) -> bool {
        self.on.swap(false, SeqCst)
    }

    pub fn is_set(&self) -> bool {
        self.on.load(SeqCst)
    }

    /// Ends one wait each time the signal is set. May be left over from a signal that was cleared.
    pub fn event(&self) -> HANDLE {
        let new = || unsafe { CreateEventW(None, false, false, None) }.expect("an event");
        HANDLE(*self.event.get_or_init(|| new().0 as usize) as _)
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        if let Some(event) = self.event.get() {
            let _ = unsafe { CloseHandle(HANDLE(*event as _)) };
        }
    }
}

/// Sets both signals as long as it lives.
pub struct Ears {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Ears {
    pub fn new(only_pid: Option<u32>) -> Self {
        let (ready, id) = channel();
        let thread = std::thread::spawn(move || {
            let mut message = MSG::default();
            unsafe {
                // Nothing can be posted to a thread before it has asked for messages.
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                hook(&EVENTS, only_pid);
                let _ = ready.send(GetCurrentThreadId());
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            // The hooks end with their thread.
        });
        Self {
            id: id.recv().unwrap_or(0),
            thread: Some(thread),
        }
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.thread.take().map(JoinHandle::join);
        // From now on nobody hears where they go.
        DRAWN.lock().unwrap().clear();
    }
}

/// The events that can change what has to be drawn. Minimizing and restoring are moves too.
pub const EVENTS: [(u32, u32); 5] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
    (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];

/// Returns how many of them can be heard.
pub fn hook(ranges: &[(u32, u32)], only_pid: Option<u32>) -> usize {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let pid = only_pid.unwrap_or(0);
    let hook = |&&(from, to): &&(u32, u32)| {
        let hook = unsafe { SetWinEventHook(from, to, None, Some(on_event), pid, 0, flags) };
        !hook.is_invalid()
    };
    let heard = ranges.iter().filter(hook).count();
    if heard < ranges.len() {
        complain("some events cannot be heard, so the stage follows only four times a second");
    }
    heard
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
    match event {
        EVENT_SYSTEM_MOVESIZESTART => DRAGGED.store(hwnd.0 as isize, SeqCst),
        EVENT_SYSTEM_MOVESIZEEND => DRAGGED.store(0, SeqCst),
        _ => {}
    }
    let desktop = unsafe { GetDesktopWindow() };
    let mut all = DRAWN.lock().unwrap();
    let known = all.iter_mut().find(|(id, _)| *id == hwnd.0 as isize);
    let drawn = known.is_some();
    let mut resized = false;
    if let Some((_, place)) = known
        && event == EVENT_OBJECT_LOCATIONCHANGE
        && object == OBJID_WINDOW.0
        && let Some(now) = desktop::rect_and_frame(hwnd)
    {
        resized = size(&place.1) != size(&now.1);
        *place = now;
    }
    drop(all);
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
        CHANGED.set();
        if resized || (drawn && matches!(event, EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY)) {
            URGENT.set();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_to_everything_that_changes_the_picture() {
        // The visual tests cannot bring about all of these.
        for event in [
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_HIDE,
            EVENT_OBJECT_REORDER,
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
        ] {
            let heard = EVENTS.iter().any(|(a, b)| (*a..=*b).contains(&event));
            assert!(heard, "{event:#x}");
        }
    }
}
