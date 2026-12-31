//! Which windows DWM has really cut. It leaves some square that take all of their frame for themselves, and nothing that can
//! be asked about them is different from what it is of the ones that it cuts. Only a picture shows it.
use crate::desktop::{Frame, Window};
use crate::look::State;
use crate::turn::Id;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::HWND;

/// `P` takes pictures of a window.
pub struct Cuts<P>(HashMap<Id, Cut<P>>);

struct Cut<P> {
    /// With another one, DWM may have cut the window since, or not any more.
    frame: Frame,
    /// None as long as no picture has shown it.
    is_cut: Option<bool>,
    /// Until then.
    pictures: Option<P>,
}

impl<P> Cuts<P> {
    pub fn new() -> Self {
        Self(HashMap::new())
    }

    /// Takes each of `windows` for square until a picture shows that DWM has cut it. A gap in a corner is only a gap, but
    /// filling one that is whole hides what is there. Only those are looked at of which `has_gaps` says that it matters.
    /// `begin` has pictures taken of a window, if it can, and `shows` tells whether it is cut in them.
    ///
    /// All others are not looked at any longer. DWM leaves a window square while it is maximized, and a picture of that would
    /// count for good.
    pub fn correct(
        &mut self,
        windows: &mut [Window],
        mut has_gaps: impl FnMut(&State, (i32, i32)) -> bool,
        frame: impl Fn(HWND) -> Option<Frame>,
        begin: impl Fn(HWND) -> Option<P>,
        shows: impl Fn(HWND, &P) -> Option<bool>,
    ) {
        let mut looked_at = HashSet::new();
        for window in windows {
            let (id, hwnd, size) = (window.id(), window.hwnd, window.size);
            let Some(look) = window.look.as_mut().filter(|look| look.round > 0.0) else {
                continue;
            };
            if !has_gaps(look, size) {
                continue;
            }
            looked_at.insert(id);
            // One that has just gone stays as it was.
            if let Some(frame) = frame(hwnd)
                && self.0.get(&id).is_none_or(|cut| cut.frame != frame)
            {
                let new = Cut {
                    frame,
                    is_cut: None,
                    pictures: None,
                };
                self.0.insert(id, new);
            }
            let is_cut = self.0.get_mut(&id).and_then(|cut| {
                if cut.is_cut.is_none() {
                    cut.pictures = cut.pictures.take().or_else(|| begin(hwnd));
                    cut.is_cut = cut.pictures.as_ref().and_then(|p| shows(hwnd, p));
                }
                if cut.is_cut.is_some() {
                    cut.pictures = None;
                }
                cut.is_cut
            });
            if is_cut != Some(true) {
                look.round = 0.0;
            }
        }
        for (id, cut) in &mut self.0 {
            if !looked_at.contains(id) {
                cut.pictures = None;
            }
        }
    }

    /// Looks at no window until the next time. What is known stays.
    pub fn rest(&mut self) {
        self.0.values_mut().for_each(|cut| cut.pictures = None);
    }

    pub fn forget(&mut self, has_gone: impl Fn(Id) -> bool) {
        self.0.retain(|id, _| !has_gone(*id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LOOK;
    use std::cell::Cell;

    const FILLED: Frame = Frame {
        corner: Some(0),
        style: 0,
        is_filled: true,
    };

    /// A window whose picture shows this, and how often pictures of it were begun.
    struct Desk {
        cuts: Cuts<()>,
        frame: Option<Frame>,
        shows: Option<bool>,
        begun: Cell<u32>,
    }

    impl Desk {
        fn new() -> Self {
            Self {
                cuts: Cuts::new(),
                frame: Some(FILLED),
                shows: None,
                begun: Cell::new(0),
            }
        }

        /// How round it is taken for if that is what can be asked.
        fn round(&mut self, round: f32, has_gaps: bool) -> f32 {
            let look = State {
                round,
                ..State::of(LOOK.clone())
            };
            let mut windows = [Window {
                look: Some(look),
                ..Default::default()
            }];
            let begin = |_| {
                self.begun.set(self.begun.get() + 1);
                Some(())
            };
            let (frame, shows) = (self.frame, self.shows);
            let has_gaps = |_: &State, _| has_gaps;
            self.cuts
                .correct(&mut windows, has_gaps, |_| frame, begin, |_, _| shows);
            windows[0].look.as_ref().unwrap().round
        }
    }

    #[test]
    fn a_window_is_square_until_its_picture_shows_that_it_is_cut() {
        let mut desk = Desk::new();
        assert_eq!([desk.round(8.0, true), desk.round(8.0, true)], [0.0; 2]);
        desk.shows = Some(true);
        assert_eq!([desk.round(8.0, true), desk.round(4.0, true)], [8.0, 4.0]);
        assert_eq!(desk.begun.get(), 1);
        // DWM leaves it square while it is maximized.
        assert_eq!([desk.round(0.0, true), desk.round(8.0, true)], [0.0, 8.0]);
        // It is the same one when it is about to go.
        desk.frame = None;
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 1));
    }

    /// Some are maximized as soon as they are there, before the first picture has come.
    #[test]
    fn what_a_window_is_like_while_it_is_maximized_does_not_count() {
        let mut desk = Desk::new();
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 1));
        desk.shows = Some(false);
        assert_eq!((desk.round(0.0, true), desk.begun.get()), (0.0, 1));
        desk.shows = Some(true);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 2));
    }

    #[test]
    fn a_window_that_is_not_there_is_not_looked_at() {
        let mut desk = Desk::new();
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 1));
        let nothing = |_: &State, _| unreachable!();
        desk.cuts
            .correct(&mut [], nothing, |_| None, |_| None, |_, _| None);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 2));
    }

    #[test]
    fn no_window_is_looked_at_during_a_rest() {
        let mut desk = Desk::new();
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 1));
        desk.cuts.rest();
        desk.shows = Some(true);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 2));
        desk.cuts.rest();
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 2));
    }

    #[test]
    fn a_window_that_has_no_gaps_any_more_is_not_looked_at() {
        let mut desk = Desk::new();
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 1));
        // Not with another frame either.
        desk.frame = Some(Frame {
            is_filled: false,
            ..FILLED
        });
        assert_eq!((desk.round(8.0, false), desk.begun.get()), (8.0, 1));
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 2));
    }

    #[test]
    fn a_window_that_dwm_leaves_square_stays_as_it_is() {
        let mut desk = Desk::new();
        desk.shows = Some(false);
        assert_eq!([desk.round(8.0, true), desk.round(8.0, true)], [0.0; 2]);
        assert_eq!(desk.begun.get(), 1);
    }

    #[test]
    fn a_window_with_another_frame_is_looked_at_again() {
        let mut desk = Desk::new();
        desk.shows = Some(true);
        assert_eq!(desk.round(8.0, true), 8.0);
        let other = Frame {
            is_filled: false,
            ..FILLED
        };
        (desk.frame, desk.shows) = (Some(other), None);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 2));
        desk.shows = Some(false);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (0.0, 2));
    }

    #[test]
    fn no_pictures_are_taken_where_nothing_would_be_filled() {
        let mut desk = Desk::new();
        desk.shows = Some(true);
        assert_eq!([desk.round(8.0, false), desk.round(0.0, true)], [8.0, 0.0]);
        assert_eq!(desk.begun.get(), 0);
    }

    #[test]
    fn nothing_is_known_of_a_window_that_has_gone() {
        let mut desk = Desk::new();
        desk.shows = Some(true);
        desk.round(8.0, true);
        desk.cuts.forget(|_| false);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 1));
        desk.cuts.forget(|_| true);
        assert_eq!((desk.round(8.0, true), desk.begun.get()), (8.0, 2));
    }
}
