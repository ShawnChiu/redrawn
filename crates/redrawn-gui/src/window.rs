//! What GPUI has no options for.
use futures::channel::oneshot;
use gpui::{AsyncApp, Window, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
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
    cloak: bool,
    cx: &mut AsyncApp,
) -> anyhow::Result<HWND> {
    let hwnd = window.update(cx, |_, window, _| hwnd(window))?;
    set_cloak(hwnd, true);
    place(hwnd, cloak);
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

fn place(hwnd: HWND, cloak: bool) {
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
        let (w, h) = (scaled(SIZE.0), scaled(SIZE.1).min(work.bottom - work.top));
        let x = work.right - w - scaled(MARGIN);
        let y = (work.top + scaled(MARGIN)).min(work.bottom - h);
        let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, flags);
    }
}

fn set_cloak(hwnd: HWND, on: bool) {
    let on = windows::core::BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const on).cast(), 4) };
}

fn hwnd(window: &Window) -> HWND {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as _),
        _ => unreachable!("this is Windows"),
    }
}
