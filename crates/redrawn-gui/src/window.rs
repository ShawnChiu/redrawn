//! What GPUI has no options for.
use crate::caret::{self, Caret};
use crate::model::Place;
use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use gpui::{AsyncApp, Window, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// In DIP, as long as the user has not given it another. The page for shapes, with which it opens, needs 702 × 742 in
/// English to be seen to its end, with the notice that redrawn is not running and two colours beside each other. This is
/// a little more, for text is not equally wide at every scale.
pub const SIZE: (i32, i32) = (720, 760);
/// From the edges of the screen.
const MARGIN: i32 = 24;

/// The icon in the title bar, in DIP: how large it is, and how far from the left.
pub const LOGO: f32 = 16.;
pub const LOGO_LEFT: f32 = 16.;

/// How much of its upper side has to be on a screen, in pixels, so that it can be taken hold of.
const HOLD: i32 = 100;

/// Shows a window that GPUI has created hidden, in front of the others and without a flash. Not with `Window::activate`,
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
    /// Whether it floats above normal windows.
    pub on_top: bool,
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
    let all = Rc::into_raw(Rc::new(listeners));
    let ok = unsafe { SetWindowSubclass(hwnd, Some(heard), 1, all as usize) }.as_bool();
    if !ok {
        drop(unsafe { Rc::from_raw(all) });
    }
}

unsafe extern "system" fn heard(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    listeners: usize,
) -> LRESULT {
    let ptr = listeners as *const Listeners;
    // Keep `Listeners` alive while `DefSubclassProc` may destroy the window re-entrantly.
    unsafe { Rc::increment_strong_count(ptr) };
    let guard = unsafe { Rc::from_raw(ptr) };
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_NCDESTROY {
        // There is no message after this one.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(heard), 1) };
        drop(unsafe { Rc::from_raw(ptr) });
        return result;
    }
    match message {
        // Windows then shows its menu at a click on the icon, and closes the window at two.
        WM_NCHITTEST if result.0 == HTCAPTION as isize && is_over_logo(hwnd, lparam) => {
            return LRESULT(HTSYSMENU as isize);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            if let Some(settings) = &guard.settings {
                let _ = settings.unbounded_send(());
            }
        }
        WM_EXITSIZEMOVE => {
            if let Some(place) = placed(hwnd) {
                let _ = guard.place.unbounded_send(place);
            }
        }
        WM_IME_COMPOSITION => {
            if let Some(caret) = caret::said(hwnd, lparam) {
                let _ = guard.caret.unbounded_send(caret);
            }
        }
        // Of those that say so, this one comes when it is done.
        WM_WINDOWPOSCHANGED => {
            let _ = guard.in_sight.unbounded_send(is_in_sight(hwnd));
        }
        _ => {}
    }
    result
}

/// Only how far from the left, as the title bar has nothing else there. Half of the room between the icon and the name
/// belongs to it.
fn is_over_logo(hwnd: HWND, lparam: LPARAM) -> bool {
    // Screens to the left of the first one have negative places.
    let [x, y] = [lparam.0, lparam.0 >> 16].map(|part| part as i16 as i32);
    let mut at = POINT { x, y };
    let dpi = unsafe {
        let _ = ScreenToClient(hwnd, &mut at);
        GetDpiForWindow(hwnd)
    };
    let end = (LOGO_LEFT + LOGO + 8.) * dpi as f32 / 96.;
    (0. ..end).contains(&(at.x as f32))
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

/// None while it fills the screen: the next panel begins where this one was before.
fn placed(hwnd: HWND) -> Option<Place> {
    if unsafe { IsZoomed(hwnd) }.as_bool() {
        return None;
    }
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

/// Where a panel without a place of its own begins: at the upper right, away from the edges as far as there is room.
fn corner(work: RECT, (w, h): (i32, i32), margin: i32) -> [i32; 2] {
    [
        (work.right - w - margin).max(work.left),
        (work.top + margin).min(work.bottom - h),
    ]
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

        let left = wanted.place.and_then(|it| Some((it, screen_of(it)?)));
        let first = || MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let screen = left.map_or_else(first, |(_, screen)| screen);
        let work = work_area(screen);
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let scaled = |dip: i32| (dip as f32 * dpi as f32 / 96.).round() as i32;
        let old = left.map(|(it, _)| it.size.into());
        let size: (i32, i32) = wanted.size.or(old).unwrap_or(SIZE);
        let w = scaled(size.0).min(work.right - work.left);
        let h = scaled(size.1).min(work.bottom - work.top);
        let [x, y] = match left {
            Some((it, _)) => it.at,
            None => corner(work, (w, h), scaled(MARGIN)),
        };
        let after = if wanted.on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, Some(after), x, y, w, h, flags);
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

/// Keeps the window above all normal windows, or lets it sit among them.
pub fn set_on_top(window: &Window, on: bool) {
    if let Ok(RawWindowHandle::Win32(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    {
        set_hwnd_on_top(HWND(handle.hwnd.get() as _), on);
    }
}

fn set_hwnd_on_top(hwnd: HWND, on: bool) {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let _ = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) };
}

/// As if the user had chosen that in the menu of the window. One of `SC_`.
pub fn command(window: &Window, what: u32) {
    let what = WPARAM(what as usize);
    let _ = unsafe { PostMessageW(Some(hwnd(window)), WM_SYSCOMMAND, what, LPARAM(0)) };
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
    use futures::channel::mpsc::unbounded;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::core::w;

    #[test]
    fn zero_dpi_window_does_not_panic() {
        pretend_dpi(HWND::default(), 144);
        assert_eq!(placed(HWND::default()), None);
    }

    #[test]
    fn a_new_panel_begins_on_the_screen() {
        let screen = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        // With room for the margin, and with too little or none, as on an upright screen at 150 %.
        let wide = screen(0, 0, 1920, 1040);
        assert_eq!(corner(wide, (900, 950), 30), [990, 30]);
        assert_eq!(corner(wide, (900, 1040), 30), [990, 0]);
        let upright = screen(-1080, -400, 0, 1460);
        assert_eq!(corner(upright, (1060, 1140), 36), [-1080, -364]);
        assert_eq!(corner(upright, (1080, 1140), 36), [-1080, -364]);
    }

    #[test]
    fn a_click_on_the_icon_is_for_the_menu_of_windows() {
        unsafe extern "system" fn all_is_title_bar(
            hwnd: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            match message {
                WM_NCHITTEST => LRESULT(HTCAPTION as isize),
                _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
            }
        }

        unsafe {
            let class = w!("RedrawnGuiLogoTest");
            let instance = GetModuleHandleW(None).unwrap().into();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(all_is_title_bar),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!(""),
                WS_POPUP,
                // On a screen to the left of the first one.
                -500,
                0,
                400,
                100,
                Some(HWND_MESSAGE), // Not on the desktop.
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let (settings, _) = unbounded();
            let (caret, _) = unbounded();
            let (place, _) = unbounded();
            let (in_sight, _) = unbounded();
            let listeners = Listeners {
                settings: Some(settings),
                caret,
                place,
                in_sight,
            };
            listen(hwnd, listeners);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.;
            let hit = |x: f32| {
                let mut at = POINT {
                    x: (x * scale) as i32,
                    y: 10,
                };
                let _ = ClientToScreen(hwnd, &mut at);
                let at = (at.x & 0xffff) | (at.y & 0xffff) << 16;
                SendMessageW(hwnd, WM_NCHITTEST, None, Some(LPARAM(at as isize))).0 as u32
            };
            assert_eq!([20., 39., 41., 200.].map(hit), {
                [HTSYSMENU, HTSYSMENU, HTCAPTION, HTCAPTION]
            });
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn listen_drops_listeners_when_subclass_fails() {
        let (settings_tx, mut settings_rx) = unbounded();
        let (caret_tx, _caret_rx) = unbounded();
        let (place_tx, _place_rx) = unbounded();
        let (in_sight_tx, _in_sight_rx) = unbounded();
        listen(
            HWND::default(),
            Listeners {
                settings: Some(settings_tx),
                caret: caret_tx,
                place: place_tx,
                in_sight: in_sight_tx,
            },
        );
        // Subclassing a null HWND fails, so Listeners must be dropped rather than leaked.
        assert!(matches!(settings_rx.try_recv(), Err(e) if e.is_closed()));
    }

    #[test]
    fn subclass_survives_reentrant_destroy_during_message() {
        unsafe extern "system" fn destroy_on_setting_change(
            hwnd: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if message == WM_SETTINGCHANGE {
                let _ = unsafe { DestroyWindow(hwnd) };
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }

        let (settings_tx, mut settings_rx) = unbounded();
        let (caret_tx, _caret_rx) = unbounded();
        let (place_tx, _place_rx) = unbounded();
        let (in_sight_tx, _in_sight_rx) = unbounded();

        unsafe {
            let class = w!("RedrawnGuiSubclassTest");
            let instance = GetModuleHandleW(None).unwrap().into();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(destroy_on_setting_change),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!(""),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE), // Not on the desktop.
                None,
                Some(instance),
                None,
            )
            .unwrap();
            listen(
                hwnd,
                Listeners {
                    settings: Some(settings_tx),
                    caret: caret_tx,
                    place: place_tx,
                    in_sight: in_sight_tx,
                },
            );
            // Triggers WM_SETTINGCHANGE -> DestroyWindow -> re-entrant WM_NCDESTROY -> returns to WM_SETTINGCHANGE.
            SendMessageW(hwnd, WM_SETTINGCHANGE, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        // Listeners must stay alive through the outer WM_SETTINGCHANGE handler and send once, then drop.
        assert_eq!(settings_rx.try_recv().ok(), Some(()));
        assert!(matches!(settings_rx.try_recv(), Err(e) if e.is_closed()));
    }
}
