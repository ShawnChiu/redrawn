//! Of which windows pictures are taken, and what the user's files can draw with what there is of a window.
use crate::desktop::Window;
use redrawn_config::look::Act;

/// Is the last picture of a window needed that DWM draws, now or as soon as it goes or changes?
pub fn are_taken(window: &Window) -> bool {
    window.moves && (window.doing.is_some() || window.chosen().needs_pictures())
}

/// What there is of a window for a file to draw with.
#[derive(Clone, Copy, Default)]
pub struct Contents {
    /// It has been drawn before.
    pub is_drawn: bool,
    /// Something that is there also when it has gone: a file draws it already, or it goes through a shader, or a picture for
    /// that lies below DWM's.
    pub lasts: bool,
    /// A picture has come.
    pub has_picture: bool,
}

/// For which acts there is a file that can draw the window now. `can` tells whether there is a good one for it at all.
pub fn files(window: &Window, there: Contents, can: impl Fn(Act) -> bool) -> [bool; 4] {
    let has_picture = there.lasts || there.has_picture;
    let mut files = [false; 4];
    for (act, has_contents) in [
        (Act::Open, has_picture),
        // Until it closes, there will be one.
        (
            Act::Close,
            there.lasts || !window.kept && window.output == 0,
        ),
        // One that comes from beyond the screen can be drawn as soon as there is.
        (Act::Move, has_picture || !there.is_drawn),
    ] {
        files[act as usize] = has_contents && can(act);
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{LOOK, State};
    use redrawn_config::look::{Look, Style};
    use std::path::Path;

    /// One that the settings give this look.
    fn window(look: Look) -> Window {
        let state = State::of(look);
        Window {
            moves: state.choice.look.moves(),
            state: Some(state),
            ..Default::default()
        }
    }

    #[test]
    fn pictures_are_taken_of_what_is_seen_closing_or_changing_its_size() {
        let taken = |change: &dyn Fn(&mut Look)| {
            let mut look = LOOK.clone();
            change(&mut look);
            are_taken(&window(look))
        };
        assert!(taken(&|_| {}));
        assert!(taken(&|look| look.close.style = Style::None));
        assert!(taken(&|look| look.resize.style = Style::None));
        assert!(!taken(&|look| {
            look.close.style = Style::None;
            look.resize.style = Style::None;
        }));
        assert!(!taken(&|look| {
            look.close.style = Style::None;
            look.snapshot = false;
        }));
        // A file that draws how it goes to another place needs what is in it.
        assert!(taken(&|look| {
            look.close.style = Style::None;
            look.resize.style = Style::None;
            look.shift.style = Style::Own(Path::new("move.hlsl").into());
        }));
        // One without a look, as if the settings had never heard of it.
        assert!(!are_taken(&Window::default()));
    }

    #[test]
    fn a_file_draws_a_window_only_if_there_is_something_in_it() {
        let there = |is_drawn, lasts, has_picture| Contents {
            is_drawn,
            lasts,
            has_picture,
        };
        let files = |window: &Window, there| {
            let files = files(window, there, |_| true);
            [Act::Open, Act::Close, Act::Move].map(|act| files[act as usize])
        };
        let new = Window::default();
        // It opens without the file if there is no picture yet.
        assert_eq!(files(&new, there(false, false, false)), [false, true, true]);
        assert_eq!(files(&new, there(false, false, true)), [true; 3]);
        assert_eq!(files(&new, there(true, false, false)), [false, true, false]);
        assert_eq!(files(&new, there(true, true, false)), [true; 3]);
        // One that has gone gets no more pictures.
        let kept = Window {
            kept: true,
            ..Default::default()
        };
        assert_eq!(files(&kept, there(true, false, true)), [true, false, true]);
        assert_eq!(files(&kept, there(true, true, false)), [true; 3]);
        // Nor does one that goes through a shader: what comes out of that is all there is.
        let shaded = Window {
            output: 7,
            ..Default::default()
        };
        assert_eq!(files(&shaded, there(true, false, false)), [false; 3]);
        assert_eq!(files(&shaded, there(true, true, false)), [true; 3]);
        let none = super::files(&new, there(true, true, true), |_| false);
        assert_eq!(none, [false; 4]);
    }
}
