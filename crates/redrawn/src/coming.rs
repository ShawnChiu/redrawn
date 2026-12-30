//! New windows that a file is to draw while they open, and for how long they are held back until there is a picture of them
//! for it.
use crate::desktop::Window;
use crate::turn::Id;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

/// After that it opens without the file, for there may never be one.
const LONGEST: Duration = Duration::from_millis(500);

/// Each since when.
#[derive(Default)]
pub struct Coming(Vec<(Id, Instant)>);

impl Coming {
    /// Leaves out those of `windows` that have to wait longer at the time `now`, and returns them. `needs` tells whether a
    /// window cannot open without a picture, and `is_coming` whether there is none yet but may be one.
    pub fn step(
        &mut self,
        windows: &mut Vec<Window>,
        now: Instant,
        needs: impl Fn(&Window) -> bool,
        is_coming: impl Fn(&Window) -> bool,
    ) -> Vec<HWND> {
        let before = std::mem::take(&mut self.0);
        let mut waiting = vec![];
        windows.retain(|window| {
            if !needs(window) {
                return true;
            }
            let known = before.iter().find(|(id, _)| *id == window.id());
            let since = known.map_or(now, |(_, since)| *since);
            self.0.push((window.id(), since));
            let waits = is_coming(window) && now.duration_since(since) < LONGEST;
            if waits {
                waiting.push(window.hwnd);
            }
            !waits
        });
        waiting
    }

    /// Those of which pictures are to be taken: all that wait, and those that have waited and are not on the stage yet.
    pub fn all(&self) -> impl Iterator<Item = Id> {
        self.0.iter().map(|(id, _)| *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(hwnd: isize) -> Window {
        Window {
            hwnd: HWND(hwnd as _),
            ..Default::default()
        }
    }

    /// The windows that are to be seen at that time, of two of which one needs a picture. `is_coming` is about that one.
    fn seen(coming: &mut Coming, at: Instant, is_coming: bool) -> Vec<isize> {
        let mut windows = vec![window(1), window(2)];
        let waiting = coming.step(&mut windows, at, |w| w.hwnd.0 as isize == 2, |_| is_coming);
        assert_eq!(windows.len() + waiting.len(), 2);
        assert!(coming.all().eq([(2, 0)]));
        windows.iter().map(|w| w.hwnd.0 as isize).collect()
    }

    #[test]
    fn a_window_waits_for_its_first_picture_but_not_for_ever() {
        let begin = Instant::now();
        let after = |ms| begin + Duration::from_millis(ms);
        let mut coming = Coming::default();
        for (ms, is_coming, all) in [(0, true, false), (30, true, false), (40, false, true)] {
            assert_eq!(seen(&mut coming, after(ms), is_coming).len() == 2, all);
        }
        let mut coming = Coming::default();
        for (ms, all) in [
            (0, false),
            (250, false),
            (499, false),
            (500, true),
            (900, true),
        ] {
            let wanted = if all { vec![1, 2] } else { vec![1] };
            assert_eq!(seen(&mut coming, after(ms), true), wanted, "after {ms} ms");
        }
    }

    #[test]
    fn each_window_waits_since_it_came() {
        let begin = Instant::now();
        let mut coming = Coming::default();
        let mut waiting = |ms, all: &[isize]| {
            let mut windows = all.iter().map(|&hwnd| window(hwnd)).collect();
            let now = begin + Duration::from_millis(ms);
            let waiting = coming.step(&mut windows, now, |_| true, |_| true);
            waiting.iter().map(|h| h.0 as isize).collect::<Vec<_>>()
        };
        assert_eq!(waiting(0, &[1]), [1]);
        assert_eq!(waiting(300, &[2, 1]), [2, 1]);
        assert_eq!(waiting(600, &[2, 1]), [2]);
        // Gone for a while, and new again.
        assert_eq!(waiting(700, &[2]), [2]);
        assert_eq!(waiting(750, &[2, 1]), [2, 1]);
        assert_eq!(waiting(900, &[2, 1]), [1]);
    }
}
