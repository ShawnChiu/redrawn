//! The two windows that cover the desktop: the wallpaper, and the stage directly above it.
use crate::desktop;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub struct Overlay {
    pub stage: HWND,
    pub wallpaper: HWND,
    shown: bool,
    placed: bool,
}

impl Overlay {
    /// Both start cloaked, so nothing is on the screen yet.
    pub fn new(monitor: RECT) -> Result<Self> {
        Ok(Self {
            wallpaper: cover(w!("DesktopStageWallpaper"), monitor)?,
            stage: cover(w!("DesktopStage"), monitor)?,
            shown: false,
            placed: false,
        })
    }

    /// The stage has to be there first: the bare wallpaper would hide every window.
    pub fn show(&mut self) -> Result<()> {
        if !self.shown {
            self.shown = true;
            cloak(self.stage, false)?;
            unsafe { DwmFlush()? };
            cloak(self.wallpaper, false)?;
        }
        Ok(())
    }

    pub fn hide(&mut self) -> Result<()> {
        if self.shown {
            cloak(self.wallpaper, true)?;
            unsafe { DwmFlush()? };
            cloak(self.stage, true)?;
            self.shown = false;
            self.placed = false;
        }
        Ok(())
    }

    /// The windows below ours in `list`, or none when ours are not where they belong.
    pub fn below<'a>(&self, list: &'a [HWND]) -> Option<&'a [HWND]> {
        let at = list.iter().position(|&h| h == self.stage)?;
        let (above, rest) = list.split_at(at);
        let placed = self.placed
            && rest.get(1) == Some(&self.wallpaper)
            && desktop::is_topmost(self.stage)
            && desktop::is_topmost(self.wallpaper)
            && above.iter().all(|&h| desktop::is_topmost(h));
        placed.then(|| &rest[2..])
    }

    /// Puts both directly below the lowest topmost window. Bars, menus and tooltips then lie
    /// above us, and new windows open below us.
    pub fn place(&mut self, list: &[HWND]) -> Result<()> {
        let ours = [self.stage, self.wallpaper];
        let lowest = list
            .iter()
            .filter(|h| !ours.contains(h))
            .take_while(|&&h| desktop::is_topmost(h))
            .last();
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let mut after = lowest.copied().unwrap_or(HWND_TOPMOST);
        for hwnd in ours {
            unsafe {
                if !desktop::is_topmost(hwnd) {
                    SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)?;
                }
                // The neighbour may have closed by now; the next look repairs that.
                let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags);
            }
            after = hwnd;
        }
        self.placed = true;
        Ok(())
    }

    /// A streaming client may change the display size at any time.
    pub fn fit(&self, monitor: RECT) -> Result<()> {
        for hwnd in [self.stage, self.wallpaper] {
            if desktop::rect(hwnd) != Some(monitor) {
                let (w, h) = size(&monitor);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                unsafe { SetWindowPos(hwnd, None, monitor.left, monitor.top, w, h, flags)? };
            }
        }
        Ok(())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let _ = self.hide();
        for hwnd in [self.wallpaper, self.stage] {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
    }
}

pub fn size(r: &RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

fn cloak(hwnd: HWND, on: bool) -> Result<()> {
    let on = BOOL::from(on);
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &raw const on as _, 4) }
}

fn cover(class: PCWSTR, at: RECT) -> Result<HWND> {
    unsafe {
        let module = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            lpszClassName: class,
            ..Default::default()
        });
        let ex = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TOPMOST
            | WS_EX_NOREDIRECTIONBITMAP;
        let (w, h) = size(&at);
        let hwnd = CreateWindowExW(
            ex,
            class,
            w!("desktop-stage"),
            WS_POPUP,
            at.left,
            at.top,
            w,
            h,
            None,
            None,
            Some(module),
            None,
        )?;
        cloak(hwnd, true)?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        // Keeps the shell from taking us for a full-screen program.
        SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as _)))?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(hwnd)
    }
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
}
