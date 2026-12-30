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
            wallpaper: cover(w!("RedrawnWallpaper"), monitor)?,
            stage: cover(w!("Redrawn"), monitor)?,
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
        match next(show, self.stage_on, self.wallpaper_on) {
            Some(Cover::Stage) => {
                self.switch(self.stage, show)?;
                self.stage_on = show;
                self.placed &= show;
            }
            Some(Cover::Wallpaper) => {
                self.switch(self.wallpaper, show)?;
                self.wallpaper_on = show;
            }
            None => return Ok(true),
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
        unsafe { SetPropW(hwnd, w!("RedrawnShown"), Some(note)) }
    }

    /// The windows below ours in `list`, or none when ours are not where they belong.
    pub fn below<'a>(&self, list: &'a [HWND], only_pid: Option<u32>) -> Option<&'a [HWND]> {
        let ours = [self.stage, self.wallpaper];
        let matters = |h| desktop::matters(h, only_pid);
        below(list, ours, matters, desktop::is_topmost).filter(|_| self.placed)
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

#[derive(Debug, PartialEq)]
enum Cover {
    Stage,
    Wallpaper,
}

/// Which of them to switch next, if they are to be shown, or else to be hidden, and these two are on now. The stage comes
/// first and goes last: the bare wallpaper would hide every window.
fn next(show: bool, stage: bool, wallpaper: bool) -> Option<Cover> {
    match (show, stage, wallpaper) {
        (true, false, _) | (false, true, false) => Some(Cover::Stage),
        (true, true, false) | (false, _, true) => Some(Cover::Wallpaper),
        _ => None,
    }
}

/// See `Overlay::below`. Windows that nobody sees may lie anywhere; the input method puts one of its own between our two.
fn below(
    list: &[HWND],
    [stage, wallpaper]: [HWND; 2],
    matters: impl Fn(HWND) -> bool,
    is_topmost: impl Fn(HWND) -> bool,
) -> Option<&[HWND]> {
    let at = |ours| list.iter().position(|&h| h == ours);
    let (first, last) = (at(stage)?, at(wallpaper)?);
    if first > last || !is_topmost(stage) || !is_topmost(wallpaper) {
        return None;
    }
    let seen = |part: &[HWND]| -> Vec<HWND> {
        let part = part.iter().copied();
        part.filter(|&h| matters(h)).collect()
    };
    let (above, below) = (&list[..first], &list[last + 1..]);
    let is_placed = seen(&list[first + 1..last]).is_empty()
        && seen(above).into_iter().all(&is_topmost)
        && !seen(below).into_iter().any(&is_topmost);
    is_placed.then_some(below)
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
            w!("redrawn"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wallpaper_is_never_seen_without_the_stage() {
        for show in [true, false] {
            let (mut stage, mut wallpaper) = (!show, !show);
            let mut steps = 0;
            while let Some(cover) = next(show, stage, wallpaper) {
                match cover {
                    Cover::Stage => stage = show,
                    Cover::Wallpaper => wallpaper = show,
                }
                assert!(stage || !wallpaper);
                steps += 1;
            }
            assert_eq!((stage, wallpaper, steps), (show, show, 2));
        }
        // It is wanted again, or no more, before it was done.
        assert_eq!(next(false, true, false), Some(Cover::Stage));
        assert_eq!(next(true, true, false), Some(Cover::Wallpaper));
    }

    #[test]
    fn ours_lie_between_the_topmost_windows_and_the_others() {
        // A bar, our two, two windows, and one that nobody sees.
        let [bar, stage, wallpaper, a, b, hidden] = [1, 2, 3, 4, 5, 6].map(|h| HWND(h as _));
        let topmost = [bar, stage, wallpaper, hidden];
        let is_placed = |list: &[HWND], topmost: &[HWND]| {
            let ours = [stage, wallpaper];
            let below = below(list, ours, |h| h != hidden, |h| topmost.contains(&h));
            below.map(<[_]>::to_vec)
        };
        let good = |list: &[HWND]| is_placed(list, &topmost);
        assert_eq!(good(&[bar, stage, wallpaper, a, b]), Some(vec![a, b]));
        assert_eq!(good(&[stage, wallpaper]), Some(vec![]));
        for list in [
            [hidden, bar, stage, wallpaper, a],
            [bar, stage, hidden, wallpaper, a],
        ] {
            assert_eq!(good(&list), Some(vec![a]));
        }
        assert_eq!(good(&[stage, wallpaper, hidden]), Some(vec![hidden]));
        for wrong in [
            &[a, stage, wallpaper, b][..],
            &[stage, a, wallpaper, b],
            &[stage, wallpaper, bar, a],
            &[wallpaper, stage, a],
            &[stage, a],
            &[a, b],
        ] {
            assert_eq!(good(wrong), None, "{wrong:?}");
        }
        // They have lost their place among the topmost ones.
        assert_eq!(is_placed(&[stage, wallpaper, a], &[stage]), None);
        assert_eq!(is_placed(&[stage, wallpaper, a], &[wallpaper]), None);
    }
}
