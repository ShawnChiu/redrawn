//! The two windows that cover a monitor: the wallpaper, and the stage directly above it.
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
    /// The window that both have to be below, but that Windows does not let them, since the last `place`.
    pub forbidden_by: Option<HWND>,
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
            forbidden_by: None,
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

    /// Top to bottom.
    pub fn windows(&self) -> [HWND; 2] {
        [self.stage, self.wallpaper]
    }

    /// A streaming client may change the display size at any time.
    pub fn fit(&self, monitor: &RECT) -> Result<()> {
        for hwnd in self.windows() {
            if desktop::rect(hwnd) != Some(*monitor) {
                let (w, h) = size(monitor);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                unsafe { SetWindowPos(hwnd, None, monitor.left, monitor.top, w, h, flags)? };
            }
        }
        Ok(())
    }

    /// Puts both directly below the lowest topmost window that Windows lets them, unless they are where they belong already.
    /// Bars, menus and tooltips then lie above us, and new windows open below us. `list` has all windows from top to bottom.
    /// True if it has to be read again.
    pub fn place(&mut self, list: &[HWND], monitor: &RECT, only_pid: Option<u32>) -> Result<bool> {
        self.forbidden_by = None;
        if self.is_in_place(list, monitor, only_pid) {
            return Ok(false);
        }
        let matters = |h| desktop::matters(h, monitor, only_pid);
        let list = list.iter().copied();
        let list = list.filter(|&h| h == self.stage || is_other(h));
        let topmost = to_pass(list, self.stage, matters, desktop::is_topmost);
        for hwnd in self.windows() {
            if !desktop::is_topmost(hwnd) {
                put(hwnd, HWND_TOPMOST)?;
            }
        }
        self.forbidden_by = go_below(&topmost, matters, |above| put(self.stage, above));
        let _ = put(self.wallpaper, self.stage);
        self.placed = true;
        Ok(true)
    }

    /// Do both lie where they belong on their monitor?
    pub fn is_in_place(&self, list: &[HWND], monitor: &RECT, only_pid: Option<u32>) -> bool {
        // Those of a monitor where the stage steps aside may lie anywhere.
        let matters = |h| is_other(h) && desktop::matters(h, monitor, only_pid);
        self.placed && lie_between(list, self.windows(), matters, desktop::is_topmost)
    }
}

/// Is it neither one of ours nor one that the input method adds to them?
fn is_other(hwnd: HWND) -> bool {
    desktop::process(hwnd) != std::process::id()
}

fn put(hwnd: HWND, after: HWND) -> Result<()> {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) }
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

/// The topmost windows of `list` that the stage has to go below yet, from top to bottom.
fn to_pass(
    list: impl Iterator<Item = HWND>,
    stage: HWND,
    matters: impl Fn(HWND) -> bool,
    is_topmost: impl Fn(HWND) -> bool,
) -> Vec<HWND> {
    let mut to_pass = vec![];
    let mut above_all_normal = true;
    for hwnd in list {
        if !is_topmost(hwnd) {
            above_all_normal = false;
        } else if hwnd == stage {
            // Below those already, unless a window lies above it as well. One that forbids to go there would only drive it up
            // again.
            if above_all_normal {
                to_pass.clear();
            }
        } else if above_all_normal || matters(hwnd) {
            to_pass.push(hwnd);
        }
    }
    to_pass
}

/// Finds the place below the lowest of `topmost`, which come from top to bottom, with `go`. Windows lets nobody go below a
/// window of a program with more rights. One that does not matter may lie below us as well, so then it is the next one up. But
/// not beyond one that does, for that would be covered. Returns that one. If all forbid it, the stage stays where it is.
fn go_below(
    topmost: &[HWND],
    matters: impl Fn(HWND) -> bool,
    mut go: impl FnMut(HWND) -> Result<()>,
) -> Option<HWND> {
    for &hwnd in topmost.iter().rev() {
        match go(hwnd) {
            Ok(()) => return None,
            // For any other reason, the next look has to do it.
            Err(e) if matters(hwnd) => return (e.code() == E_ACCESSDENIED).then_some(hwnd),
            // One that has closed by now does not matter either.
            Err(_) => {}
        }
    }
    None
}

/// Are the stage and the wallpaper below all topmost windows and above all others? Those that do not matter may lie anywhere;
/// the input method puts one of its own between our two.
fn lie_between(
    list: &[HWND],
    [stage, wallpaper]: [HWND; 2],
    matters: impl Fn(HWND) -> bool,
    is_topmost: impl Fn(HWND) -> bool,
) -> bool {
    let at = |ours| list.iter().position(|&h| h == ours);
    let (Some(first), Some(last)) = (at(stage), at(wallpaper)) else {
        return false;
    };
    if first > last || !is_topmost(stage) || !is_topmost(wallpaper) {
        return false;
    }
    let (above, between, below) = (&list[..first], &list[first + 1..last], &list[last + 1..]);
    above.iter().all(|&h| is_topmost(h) || !matters(h))
        && !between.iter().any(|&h| matters(h))
        && !below.iter().any(|&h| is_topmost(h) && matters(h))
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
    fn the_stage_is_not_moved_from_below_a_window() {
        // Two that are topmost, of which nobody sees the second one, and a window.
        let [stage, bar, hidden, a] = [1, 2, 3, 4].map(|h| HWND(h as _));
        let passes = |list: &[HWND], topmost: &[HWND]| {
            let is_topmost = |h| topmost.contains(&h);
            to_pass(list.iter().copied(), stage, |h| h != hidden, is_topmost)
        };
        let all = [stage, bar, hidden];
        assert_eq!(passes(&[stage, bar, hidden, a], &all), [bar, hidden]);
        assert_eq!(passes(&[bar, stage, hidden, a], &all), [hidden]);
        assert_eq!(passes(&[bar, hidden, stage, a], &all), []);
        // It is not among the topmost ones any more, and comes back above all of them.
        assert_eq!(passes(&[bar, hidden, a, stage], &all[1..]), [bar, hidden]);
        // A window has come between them.
        assert_eq!(passes(&[bar, a, stage], &all), [bar]);
        // Those of input methods may come last in the list, wherever they are.
        assert_eq!(passes(&[stage, a, hidden], &all), []);
        assert_eq!(passes(&[stage, a, bar], &all), [bar]);
    }

    #[test]
    fn a_window_that_forbids_it_is_passed_over_only_if_nobody_sees_it() {
        // From top to bottom: a menu, a bar, and two that nobody sees.
        let [menu, bar, hidden, other] = [1, 2, 3, 4].map(|h| HWND(h as _));
        let all = [menu, bar, hidden, other];
        let went = |all: &[HWND], forbids: &[HWND], error: HRESULT| {
            let mut tried = vec![];
            let seen = |h| h == menu || h == bar;
            let forbidden_by = go_below(all, seen, |h| {
                tried.push(h);
                match forbids.contains(&h) {
                    true => Err(error.into()),
                    false => Ok(()),
                }
            });
            (tried, forbidden_by)
        };
        let tried = |all: &[HWND], forbids: &[HWND]| went(all, forbids, E_ACCESSDENIED).0;
        assert_eq!(tried(&all, &[]), [other]);
        assert_eq!(tried(&all, &[other]), [other, hidden]);
        assert_eq!(tried(&all, &[other, hidden]), [other, hidden, bar]);
        // The bar would be covered, although the menu lets us.
        assert_eq!(tried(&all, &[other, hidden, bar]), [other, hidden, bar]);
        let by = |forbids: &[HWND], error| went(&all, forbids, error).1;
        assert_eq!(by(&[other, hidden, bar], E_ACCESSDENIED), Some(bar));
        assert_eq!(by(&[other, hidden], E_ACCESSDENIED), None);
        // That has nothing to do with rights.
        assert_eq!(by(&[other, hidden, bar], E_FAIL), None);
        assert_eq!(tried(&[hidden], &[hidden]), [hidden]);
    }

    #[test]
    fn ours_lie_between_the_topmost_windows_and_the_others() {
        // A bar, our two, two windows, and one that nobody sees.
        let [bar, stage, wallpaper, a, b, hidden] = [1, 2, 3, 4, 5, 6].map(|h| HWND(h as _));
        let topmost = [bar, stage, wallpaper, hidden];
        let is_placed = |list: &[HWND], topmost: &[HWND]| {
            let is_topmost = |h| topmost.contains(&h);
            lie_between(list, [stage, wallpaper], |h| h != hidden, is_topmost)
        };
        for good in [
            &[bar, stage, wallpaper, a, b][..],
            &[stage, wallpaper],
            &[hidden, bar, stage, wallpaper, a],
            &[bar, stage, hidden, wallpaper, a],
            &[stage, wallpaper, hidden],
        ] {
            assert!(is_placed(good, &topmost), "{good:?}");
        }
        for wrong in [
            &[a, stage, wallpaper, b][..],
            &[stage, a, wallpaper, b],
            &[stage, wallpaper, bar, a],
            &[wallpaper, stage, a],
            &[stage, a],
            &[a, b],
        ] {
            assert!(!is_placed(wrong, &topmost), "{wrong:?}");
        }
        // They have lost their place among the topmost ones.
        assert!(!is_placed(&[stage, wallpaper, a], &[stage]));
        assert!(!is_placed(&[stage, wallpaper, a], &[wallpaper]));
    }

    #[test]
    fn those_of_each_monitor_have_a_place_of_their_own() {
        // The stage and the wallpaper of two monitors, a bar on the second one, and a window on both.
        let [stage, wallpaper, second, third, bar, a] = [1, 2, 3, 4, 5, 6].map(|h| HWND(h as _));
        let placed = |list: &[HWND]| {
            let on_first = |h| h == a;
            let on_second = |h| h == a || h == bar;
            [
                lie_between(list, [stage, wallpaper], on_first, |h| h != a),
                lie_between(list, [second, third], on_second, |h| h != a),
            ]
        };
        // Whose come first does not matter, for they never lie over each other.
        for list in [
            [bar, stage, wallpaper, second, third, a],
            [bar, second, third, stage, wallpaper, a],
            [bar, stage, second, third, wallpaper, a],
            // The bar is only in the way where it is seen.
            [stage, wallpaper, bar, second, third, a],
        ] {
            assert_eq!(placed(&list), [true, true], "{list:?}");
        }
        for (list, expected) in [
            ([stage, wallpaper, second, third, bar, a], [true, false]),
            ([second, bar, third, stage, wallpaper, a], [true, false]),
            ([bar, stage, wallpaper, a, second, third], [true, false]),
            ([bar, stage, wallpaper, third, second, a], [true, false]),
            ([bar, stage, a, wallpaper, second, third], [false, false]),
        ] {
            assert_eq!(placed(&list), expected, "{list:?}");
        }
        assert_eq!(placed(&[bar, stage, wallpaper, a]), [true, false]);
    }
}
