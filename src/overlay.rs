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
    stage_on: bool,
    wallpaper_on: bool,
    placed: bool,
    /// Stay cloaked and only note what would have been done.
    pretend: bool,
    steps: isize,
}

impl Overlay {
    /// Both start cloaked, so nothing is on the screen yet.
    pub fn new(monitor: RECT, pretend: bool) -> Result<Self> {
        Ok(Self {
            wallpaper: cover(w!("DesktopStageWallpaper"), monitor)?,
            stage: cover(w!("DesktopStage"), monitor)?,
            stage_on: false,
            wallpaper_on: false,
            placed: false,
            pretend,
            steps: 0,
        })
    }

    pub fn is_off(&self) -> bool {
        !self.stage_on && !self.wallpaper_on
    }

    /// Goes one step towards showing or hiding both, one frame at a time instead of waiting for
    /// DWM. True when there is nothing left to do.
    pub fn step(&mut self, show: bool) -> Result<bool> {
        // The stage comes first and goes last: the bare wallpaper would hide every window.
        if show && !self.stage_on {
            self.switch(self.stage, true)?;
            self.stage_on = true;
        } else if show && !self.wallpaper_on {
            self.switch(self.wallpaper, true)?;
            self.wallpaper_on = true;
        } else if !show && self.wallpaper_on {
            self.switch(self.wallpaper, false)?;
            self.wallpaper_on = false;
        } else if !show && self.stage_on {
            self.switch(self.stage, false)?;
            self.stage_on = false;
            self.placed = false;
        } else {
            return Ok(true);
        }
        Ok(false)
    }

    fn switch(&mut self, hwnd: HWND, on: bool) -> Result<()> {
        if !self.pretend {
            return cloak(hwnd, !on);
        }
        // For tests: the number of the step, doubled, plus one when on.
        self.steps += 1;
        let note = HANDLE((self.steps * 2 + on as isize) as _);
        unsafe { SetPropW(hwnd, w!("DesktopStageShown"), Some(note)) }
    }

    /// The windows below ours in `list`, or none when ours are not where they belong. Windows
    /// that nobody sees may lie anywhere; the input method puts one of its own between our two.
    pub fn below<'a>(&self, list: &'a [HWND], only_pid: Option<u32>) -> Option<&'a [HWND]> {
        let stage = list.iter().position(|&h| h == self.stage)?;
        let wallpaper = list.iter().position(|&h| h == self.wallpaper)?;
        let (above, below) = (&list[..stage], &list[wallpaper + 1..]);
        let matters = |h: &&HWND| desktop::matters(**h, only_pid);
        let placed = self.placed
            && stage < wallpaper
            && desktop::is_topmost(self.stage)
            && desktop::is_topmost(self.wallpaper)
            && !list[stage + 1..wallpaper].iter().any(|h| matters(&h))
            && above
                .iter()
                .filter(matters)
                .all(|&h| desktop::is_topmost(h))
            && !below
                .iter()
                .filter(matters)
                .any(|&h| desktop::is_topmost(h));
        placed.then_some(below)
    }

    /// Puts both directly below the lowest topmost window. Bars, menus and tooltips then lie
    /// above us, and new windows open below us.
    pub fn place(&mut self, list: &[HWND], only_pid: Option<u32>) -> Result<()> {
        let mut lowest = None;
        let mut above_all_normal = true;
        for &hwnd in list {
            if desktop::process(hwnd) == std::process::id() {
                continue; // Ours, and those the input method adds to them.
            }
            if !desktop::is_topmost(hwnd) {
                above_all_normal = false;
            } else if above_all_normal || desktop::matters(hwnd, only_pid) {
                lowest = Some(hwnd);
            }
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let mut after = lowest.unwrap_or(HWND_TOPMOST);
        for hwnd in [self.stage, self.wallpaper] {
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
        while let Ok(false) = self.step(false) {}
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
