//! What is left of windows that have gone, and until when. The last picture of a window has to be at hand before it goes:
//! it lies below DWM's all the time, wherever that hides it.
use crate::capture::Came;
use crate::desktop::Window;
use crate::turn::Id;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

/// How long something may shine through a window that was opaque until it is believed. The window may be about to go.
const SHINING: Duration = Duration::from_millis(100);

/// What becomes of the picture below DWM's.
#[derive(Debug, PartialEq)]
pub enum Lay {
    Leave,
    /// The newest one goes there.
    Put,
    /// It would be seen.
    Take,
}

/// What a window is seen closing with.
#[derive(Debug, PartialEq)]
pub enum Last {
    /// What a shader has made of it is on the stage already, and stays there.
    Shown,
    Below,
    Newest,
}

/// `below` is the picture that lies there now, and `newest` the one that may take its place, of a window as large as `size`.
pub fn lay(below: Option<Came>, newest: Came, size: (i32, i32), now: Instant) -> Lay {
    let fits = newest.seen.size == size;
    let stays = fits && newest.seen.is_opaque();
    let was_opaque = below.is_some_and(|below| below.seen.is_opaque());
    if was_opaque && !stays && now.duration_since(newest.at) <= SHINING {
        Lay::Leave
    } else if fits && newest.seen.hidden().is_some() {
        Lay::Put
    } else if below.is_some() {
        Lay::Take
    } else {
        Lay::Leave
    }
}

/// None if there is no picture of it at all.
pub fn last(is_shaded: bool, below: Option<Came>, newest: Option<Came>) -> Option<Last> {
    if is_shaded {
        return Some(Last::Shown);
    }
    let newer = newest.filter(|newest| below.is_none_or(|below| below.at != newest.at));
    match (below, newer) {
        // If something shines through a newer one, the contents were already gone.
        (Some(_), newer) if newer.is_none_or(|newer| !newer.seen.is_opaque()) => Some(Last::Below),
        (_, newer) => newer.map(|_| Last::Newest),
    }
}

/// Adds the windows that are closing, each above the one that was below it. `stack` is all that is on the stage, top to
/// bottom, and whether only a picture is left of it. `kept` says what is to be drawn of a window, if anything.
pub fn add_kept(
    windows: &mut Vec<Window>,
    stack: &[(Id, bool)],
    kept: impl Fn(HWND) -> Option<Window>,
) {
    for (i, (id, is_kept)) in stack.iter().enumerate().rev() {
        let place = |id: &Id| windows.iter().position(|w| w.id() == *id);
        if !is_kept || place(id).is_some() {
            continue;
        }
        let at = stack[i + 1..].iter().find_map(|(below, _)| place(below));
        if let Some(window) = kept(HWND(id.0 as _)) {
            windows.insert(at.unwrap_or(windows.len()), window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Seen;
    use windows::Win32::Foundation::RECT;

    const SIZE: (i32, i32) = (600, 400);

    /// A picture with this much that nothing shines through, from the left.
    fn came(at: Instant, size: (i32, i32), solid: i32) -> Came {
        let solid = RECT {
            right: solid,
            bottom: size.1,
            ..Default::default()
        };
        let seen = Seen {
            solid,
            ..Seen::of_size(size)
        };
        Came { seen, at }
    }

    #[test]
    fn the_newest_picture_lies_below_where_it_is_hidden() {
        let at = Instant::now();
        let later = at + Duration::from_millis(10);
        let lay = |below, new| lay(below, new, SIZE, later);
        let (whole, most, little) = (
            came(at, SIZE, 600),
            came(at, SIZE, 400),
            came(at, SIZE, 200),
        );
        assert_eq!(lay(None, whole), Lay::Put);
        assert_eq!(lay(Some(whole), whole), Lay::Put);
        // Beside what is hidden, something else shines through all the time.
        assert_eq!(lay(None, most), Lay::Put);
        assert_eq!(lay(Some(most), most), Lay::Put);
        assert_eq!(lay(None, little), Lay::Leave);
        assert_eq!(lay(Some(most), little), Lay::Take);
        // Not as large as the window now is.
        assert_eq!(lay(None, came(at, (500, 400), 500)), Lay::Leave);
        assert_eq!(lay(Some(most), came(at, (500, 400), 500)), Lay::Take);
    }

    #[test]
    fn a_window_that_was_opaque_keeps_its_picture_while_it_may_be_about_to_go() {
        let at = Instant::now();
        let after = |ms, new| {
            let whole = came(at - Duration::from_millis(500), SIZE, 600);
            lay(Some(whole), new, SIZE, at + Duration::from_millis(ms))
        };
        for new in [came(at, SIZE, 0), came(at, (500, 400), 500)] {
            assert_eq!(after(0, new), Lay::Leave);
            assert_eq!(after(100, new), Lay::Leave);
            assert_eq!(after(101, new), Lay::Take);
        }
        assert_eq!(after(50, came(at, SIZE, 400)), Lay::Leave);
        assert_eq!(after(101, came(at, SIZE, 400)), Lay::Put);
    }

    #[test]
    fn a_window_closes_with_the_last_picture_that_has_its_contents() {
        let at = Instant::now();
        let later = at + Duration::from_millis(10);
        let (below, whole, empty) = (
            Some(came(at, SIZE, 600)),
            Some(came(later, SIZE, 600)),
            Some(came(later, SIZE, 0)),
        );
        assert_eq!(last(false, None, None), None);
        assert_eq!(last(false, below, None), Some(Last::Below));
        assert_eq!(last(false, below, below), Some(Last::Below));
        assert_eq!(last(false, below, whole), Some(Last::Newest));
        assert_eq!(last(false, below, empty), Some(Last::Below));
        // Something may always have shone through it.
        assert_eq!(last(false, None, empty), Some(Last::Newest));
        assert_eq!(last(true, None, None), Some(Last::Shown));
        assert_eq!(last(true, below, whole), Some(Last::Shown));
    }

    #[test]
    fn a_closing_window_stays_above_the_one_that_was_below_it() {
        let window = |hwnd: isize| Window {
            hwnd: HWND(hwnd as _),
            ..Default::default()
        };
        let stacked = |now: &[isize], stack: &[(isize, bool)]| {
            let mut windows = now.iter().map(|&hwnd| window(hwnd)).collect();
            let stack: Vec<_> = stack.iter().map(|&(h, kept)| ((h, 0), kept)).collect();
            // Of the ninth, nothing is to be drawn any more.
            let kept = |hwnd: HWND| (hwnd.0 as isize != 9).then(|| window(hwnd.0 as _));
            add_kept(&mut windows, &stack, kept);
            let all = windows.iter().map(|w| w.hwnd.0 as isize);
            all.collect::<Vec<_>>()
        };
        assert_eq!(
            stacked(&[1, 3], &[(1, false), (2, true), (3, false)]),
            [1, 2, 3]
        );
        assert_eq!(stacked(&[1], &[(1, false), (2, true)]), [1, 2]);
        // One above the other, and the rest in another order now.
        assert_eq!(
            stacked(&[4, 1], &[(1, false), (2, true), (3, true), (4, false)]),
            [2, 3, 4, 1]
        );
        // The one below it has gone at once.
        assert_eq!(stacked(&[4], &[(2, true), (3, false), (4, false)]), [2, 4]);
        // Here again, or closed.
        assert_eq!(stacked(&[2, 1], &[(1, false), (2, true)]), [2, 1]);
        assert_eq!(stacked(&[1], &[(9, true), (1, false)]), [1]);
    }
}
