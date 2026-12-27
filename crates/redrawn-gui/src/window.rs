//! What GPUI has no options for.
use crate::caret::{self, Caret};
use crate::model::Place;
use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use gpui::{AsyncApp, Window, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// In DIP.
const SIZE: (i32, i32) = (540, 720);
/// From the edges of the screen.
const MARGIN: i32 = 24;

/// How much of its upper side has to be on a screen, in pixels, so that it can be taken hold of.
const HOLD: i32 = 100;

/// Shows a window that GPUI has created hidden, on top of all others and without a flash. Not with `Window::activate`,
/// which sends a false press of Alt. All that sends messages to the window has to be outside of `update`: GPUI misses
/// a new size otherwise.
pub async fn show<V: 'static>(
    window: WindowHandle<V>,
    wanted: Wanted,
    cloak: bool,
    cx: &mut AsyncApp,
) -> anyhow::Result<HWND> {
    let hwnd = window.update(cx, |_, window, _| hwnd(window))?;
    set_cloak(hwnd, true);
    place(hwnd, wanted, cloak);
    if cloak {
        return Ok(hwnd);
    }
    // The first of these comes before the picture, the second after it.
    for _ in 0..2 {
        let (tell, drawn) = oneshot::channel();
        window.update(cx, |_, window, _| {
            window.on_next_frame(|_, _| _ = tell.send(()));
            window.refresh();
        })?;
        drawn.await?;
    }
    set_cloak(hwnd, false);
    let _ = unsafe { SetForegroundWindow(hwnd) };
    Ok(hwnd)
}

/// Where it is to be, as far as anything is known.
pub struct Wanted {
    /// Where the user left it.
    pub place: Option<Place>,
    /// In DIP, instead of what it was.
    pub size: Option<(i32, i32)>,
}

/// Whom to tell of what only windows are told by Windows.
pub struct Listeners {
    /// That something of the user's settings has changed.
    pub settings: Option<UnboundedSender<()>>,
    /// Where the caret goes in what is being composed.
    pub caret: UnboundedSender<Caret>,
    /// Where the user has moved the window to.
    pub place: UnboundedSender<Place>,
    /// Whether the window is in sight (visible and not minimized).
    pub in_sight: UnboundedSender<bool>,
}

/// GPUI still gets every message, and before the listeners.
pub fn listen(hwnd: HWND, listeners: Listeners) {
    let all = Box::into_raw(Box::new(listeners));
    let _ = unsafe { SetWindowSubclass(hwnd, Some(heard), 1, all as usize) };
}

unsafe extern "system" fn heard(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    listeners: usize,
) -> LRESULT {
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    let listeners = listeners as *mut Listeners;
    if message == WM_NCDESTROY {
        // There is no message after this one.
        drop(unsafe { Box::from_raw(listeners) });
        return result;
    }
    let listeners = unsafe { &*listeners };
    match message {
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            if let Some(settings) = &listeners.settings {
                let _ = settings.unbounded_send(());
            }
        }
        WM_EXITSIZEMOVE => {
            if let Some(place) = placed(hwnd) {
                let _ = listeners.place.unbounded_send(place);
            }
        }
        WM_IME_COMPOSITION => {
            if let Some(caret) = caret::said(hwnd, lparam) {
                let _ = listeners.caret.unbounded_send(caret);
            }
        }
        // Of those that say so, this one comes when it is done.
        WM_WINDOWPOSCHANGED => {
            let _ = listeners.in_sight.unbounded_send(is_in_sight(hwnd));
        }
        _ => {}
    }
    result
}

pub fn is_in_sight(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

/// Tells it what Windows does when it comes to a screen with another scale.
pub fn pretend_dpi(hwnd: HWND, dpi: u16) {
    let mut to = RECT::default();
    unsafe {
        let now = GetDpiForWindow(hwnd);
        if now == 0 {
            return;
        }
        let _ = GetWindowRect(hwnd, &mut to);
        let scaled = |length: i32| length * dpi as i32 / now as i32;
        to.right = to.left + scaled(to.right - to.left);
        to.bottom = to.top + scaled(to.bottom - to.top);
        let both = WPARAM(dpi as usize | (dpi as usize) << 16);
        let to = LPARAM(&raw const to as isize);
        SendMessageW(hwnd, WM_DPICHANGED, Some(both), Some(to));
    }
}

/// Without the sides that nobody sees, by which the window is made larger or smaller.
fn seen(hwnd: HWND) -> Option<RECT> {
    let mut seen = RECT::default();
    let to = (&raw mut seen).cast();
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, to, 16) }.ok()?;
    Some(seen)
}

fn placed(hwnd: HWND) -> Option<Place> {
    let seen = seen(hwnd)?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return None;
    }
    let dpi = dpi as f32;
    let size = [seen.right - seen.left, seen.bottom - seen.top];
    Some(Place {
        at: [seen.left, seen.top],
        size: size.map(|length| (length as f32 * 96. / dpi).round() as i32),
    })
}

/// The screen that a place is on, if there is one and enough of the window can be seen there.
fn screen_of(place: Place) -> Option<HMONITOR> {
    let [x, y] = place.at;
    let hold = RECT {
        left: x + HOLD,
        top: y,
        right: x + HOLD + 1,
        bottom: y + 1,
    };
    let screen = unsafe { MonitorFromRect(&hold, MONITOR_DEFAULTTONULL) };
    (!screen.is_invalid()).then_some(screen)
}

fn work_area(screen: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GetMonitorInfoW(screen, &mut info) };
    info.rcWork
}

fn place(hwnd: HWND, wanted: Wanted, cloak: bool) {
    let more = if cloak {
        // Tool windows are left alone by tiling window managers.
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    } else {
        WS_EX_APPWINDOW
    };
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | more.0 as isize);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) & !(WS_MAXIMIZEBOX.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);

        let left = wanted.place.and_then(|it| Some((it, screen_of(it)?)));
        let first = || MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let screen = left.map_or_else(first, |(_, screen)| screen);
        let work = work_area(screen);
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let scaled = |dip: i32| (dip as f32 * dpi as f32 / 96.).round() as i32;
        let old = left.map(|(it, _)| it.size.into());
        let size: (i32, i32) = wanted.size.or(old).unwrap_or(SIZE);
        let (w, h) = (scaled(size.0), scaled(size.1).min(work.bottom - work.top));
        let [x, y] = match left {
            Some((it, _)) => it.at,
            None => [
                work.right - w - scaled(MARGIN),
                (work.top + scaled(MARGIN)).min(work.bottom - h),
            ],
        };
        let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, flags);
        let mut all = RECT::default();
        let _ = GetWindowRect(hwnd, &mut all);
        if let Some(seen) = seen(hwnd) {
            let (x, y) = (x + all.left - seen.left, y + all.top - seen.top);
            let w = w + (all.right - all.left) - (seen.right - seen.left);
            let h = h + (all.bottom - all.top) - (seen.bottom - seen.top);
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
}

/// As if the user had closed it.
pub fn close(window: &Window) {
    let _ = unsafe { PostMessageW(Some(hwnd(window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

fn set_cloak(hwnd: HWND, on: bool) {
    let on = windows::core::BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const on).cast(), 4) };
}

pub fn hwnd(window: &Window) -> HWND {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as _),
        _ => unreachable!("this is Windows"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_dpi_window_does_not_panic() {
        pretend_dpi(HWND::default(), 144);
        assert_eq!(placed(HWND::default()), None);
    }
}
