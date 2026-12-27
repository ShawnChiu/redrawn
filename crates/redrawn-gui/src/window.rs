//! What GPUI has no options for.
use crate::caret::{self, Caret};
use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use gpui::{AsyncApp, Window, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// In DIP.
const SIZE: (i32, i32) = (540, 720);
/// From the edges of the screen.
const MARGIN: i32 = 24;

/// Shows a window that GPUI has created hidden, on top of all others and without a flash. Not with `Window::activate`,
/// which sends a false press of Alt. All that sends messages to the window has to be outside of `update`: GPUI misses
/// a new size otherwise.
pub async fn show<V: 'static>(
    window: WindowHandle<V>,
    size: Option<(i32, i32)>,
    cloak: bool,
    cx: &mut AsyncApp,
) -> anyhow::Result<HWND> {
    let hwnd = window.update(cx, |_, window, _| hwnd(window))?;
    set_cloak(hwnd, true);
    place(hwnd, size.unwrap_or(SIZE), cloak);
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

/// Whom to tell of what only windows are told by Windows.
pub struct Listeners {
    /// That something of the user's settings has changed.
    pub settings: Option<UnboundedSender<()>>,
    /// Where the caret goes in what is being composed.
    pub caret: UnboundedSender<Caret>,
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
        WM_IME_COMPOSITION => {
            if let Some(caret) = caret::said(hwnd, lparam) {
                let _ = listeners.caret.unbounded_send(caret);
            }
        }
        _ => {}
    }
    result
}

/// Tells it what Windows does when it comes to a screen with another scale.
pub fn pretend_dpi(hwnd: HWND, dpi: u16) {
    let mut to = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut to);
        let scaled = |length: i32| length * dpi as i32 / GetDpiForWindow(hwnd) as i32;
        to.right = to.left + scaled(to.right - to.left);
        to.bottom = to.top + scaled(to.bottom - to.top);
        let both = WPARAM(dpi as usize | (dpi as usize) << 16);
        let to = LPARAM(&raw const to as isize);
        SendMessageW(hwnd, WM_DPICHANGED, Some(both), Some(to));
    }
}

fn place(hwnd: HWND, size: (i32, i32), cloak: bool) {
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

        let mut work = RECT::default();
        let to = Some((&raw mut work).cast());
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, to, Default::default());
        let scaled = |dip: i32| dip * GetDpiForWindow(hwnd) as i32 / 96;
        let (w, h) = (scaled(size.0), scaled(size.1).min(work.bottom - work.top));
        let x = work.right - w - scaled(MARGIN);
        let y = (work.top + scaled(MARGIN)).min(work.bottom - h);
        let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, flags);
        // Windows adds sides that nobody sees, by which the window is made larger or smaller.
        let (mut all, mut seen) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(hwnd, &mut all);
        let to = (&raw mut seen).cast();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, to, 16).is_ok() {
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
