//! What is on the desktop right now. Only reads, never changes anything.
use std::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// A window as it has to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub hwnd: HWND,
    /// Tells a new window from a closed one whose handle it got.
    pub thread: u32,
    /// The whole window in screen pixels, with its invisible borders. DWM's picture starts here.
    pub rect: RECT,
    /// The part of it that looks like the window.
    pub frame: RECT,
    pub alpha: u8,
}

/// The primary monitor.
pub fn monitor() -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(primary, &mut info).ok()?;
    }
    Ok(info.rcMonitor)
}

/// The desktop's own window, which shows the wallpaper. Gone while Explorer restarts.
pub fn progman() -> Option<HWND> {
    let found = unsafe { FindWindowW(w!("Progman"), None) }.ok()?;
    unsafe { IsWindowVisible(found) }.as_bool().then_some(found)
}

/// All top-level windows, top to bottom, except that the hidden IME windows come last.
pub fn top_level() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut list = Vec::with_capacity(512);
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

pub fn ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32)
}

fn process(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

pub fn is_topmost(hwnd: HWND) -> bool {
    ex_style(hwnd).contains(WS_EX_TOPMOST)
}

pub fn rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(rect)
}

fn dwm_attribute<T: Default>(hwnd: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    let size = size_of::<T>() as u32;
    unsafe { DwmGetWindowAttribute(hwnd, which, &raw mut value as *mut c_void, size) }.ok()?;
    Some(value)
}

/// The windows to draw, top to bottom, from those in `below`.
pub fn to_draw(below: &[HWND], progman: HWND, monitor: RECT, only_pid: Option<u32>) -> Vec<Window> {
    let mut list = vec![];
    for &hwnd in below {
        if hwnd == progman {
            // "Show desktop" raises it, and it covers whatever is below it.
            if only_pid.is_none() {
                break;
            }
            continue;
        }
        list.extend(visible(hwnd, monitor, only_pid));
    }
    list
}

fn visible(hwnd: HWND, monitor: RECT, only_pid: Option<u32>) -> Option<Window> {
    if !unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } {
        return None;
    }
    if only_pid.is_some_and(|only| only != process(hwnd)) {
        return None;
    }
    let cloaked: u32 = dwm_attribute(hwnd, DWMWA_CLOAKED)?;
    if cloaked != 0 && !(only_pid.is_some() && cloaked == DWM_CLOAKED_APP) {
        return None;
    }
    let frame: RECT = dwm_attribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS)?;
    if !overlap(&frame, &monitor) {
        return None;
    }
    let alpha = constant_alpha(hwnd);
    if alpha == 0 {
        return None;
    }
    Some(Window {
        hwnd,
        thread: unsafe { GetWindowThreadProcessId(hwnd, None) },
        rect: rect(hwnd)?,
        frame,
        alpha,
    })
}

fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left.max(b.left) < a.right.min(b.right) && a.top.max(b.top) < a.bottom.min(b.bottom)
}

fn constant_alpha(hwnd: HWND) -> u8 {
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    if ex_style(hwnd).contains(WS_EX_LAYERED) {
        // Fails for windows with per-pixel alpha, which the picture keeps.
        let _ =
            unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)) };
    }
    if flags.contains(LWA_ALPHA) {
        alpha
    } else {
        255
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn touching_is_not_overlapping() {
        let at = |left, right| RECT {
            left,
            right,
            ..MONITOR
        };
        assert!(overlap(&at(1919, 2000), &MONITOR));
        assert!(!overlap(&at(1920, 2000), &MONITOR));
        assert!(!overlap(&at(5, 5), &MONITOR));
    }
}
