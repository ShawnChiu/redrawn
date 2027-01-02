//! Windows that have nothing to show. A program can make a layered window and never say what is to be seen of it. Nothing
//! is then, or only the border and the shadow that DWM gives it if it has a frame. But DWM's picture of it is a grey card
//! with an icon. Such a window is not drawn at all: a frame around nothing is of no use to anybody.
use crate::desktop::{self, Monitor};
use crate::draw::Thumbnail;
use crate::log;
use crate::overlay::size;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

type Size = (i32, i32);

/// Of the window that is there to show what a card is like. No card is that small.
const SAMPLE: Size = (1, 1);

/// Finds them. Windows promises nothing about cards, so whenever something is not as expected, a window counts as one that
/// has something to show.
#[derive(Default)]
pub struct Cards {
    sample: Option<Sample>,
    /// What the sample was made for. A card does not have the same size everywhere.
    made_for: (Vec<Monitor>, u32),
    /// The pictures of those windows that may have nothing to show. Kept, because asking for one takes far longer than asking
    /// for its size. None for a window that DWM has refused.
    asked: Vec<(Id, Option<Thumbnail>)>,
}

/// As of `desktop::Window`.
type Id = (isize, u32);

impl Cards {
    /// Has to be told of all monitors before `leave_out`, whenever somebody looks at the desktop.
    pub fn fit(&mut self, monitors: &[Monitor]) {
        let dpi = self.sample.as_ref().map_or(0, Sample::dpi);
        if self.made_for.0 == monitors && self.made_for.1 == dpi {
            return;
        }
        self.asked.clear();
        self.sample = Sample::new()
            .inspect_err(|e| log::say(&format!("cannot tell which windows are empty: {e}")))
            .ok();
        let dpi = self.sample.as_ref().map_or(0, Sample::dpi);
        self.made_for = (monitors.to_vec(), dpi);
    }

    /// Takes those that have nothing to show out of `list`. Topmost ones stay: they are not drawn.
    pub fn leave_out(&mut self, list: &mut Vec<HWND>) {
        let Some(sample) = &self.sample else {
            return;
        };
        let card = sample.card();
        let mut before = std::mem::take(&mut self.asked);
        list.retain(|&hwnd| {
            if !may_be_empty(hwnd) {
                return true;
            }
            let id = (hwnd.0 as isize, desktop::thread(hwnd));
            let known = before.iter().position(|(known, _)| *known == id);
            let asked = match known {
                Some(at) => before.swap_remove(at),
                None => (id, picture(sample.host.0, hwnd).ok()),
            };
            let picture = asked.1.as_ref().and_then(size_of_picture);
            self.asked.push(asked);
            let frame = desktop::frame(hwnd).map(|frame| size(&frame));
            !is_card(picture, card, frame)
        });
    }
}

/// Costs next to nothing, and is false for nearly all windows.
fn may_be_empty(hwnd: HWND) -> bool {
    !desktop::has_known_alpha(hwnd) && !desktop::is_topmost(hwnd) && desktop::is_showing(hwnd)
}

/// `card` is the picture of the sample. A window that happens to have the size of a card could be either.
fn is_card(picture: Option<Size>, card: Option<Size>, frame: Option<Size>) -> bool {
    let card = card.filter(|&card| card != SAMPLE);
    card.is_some() && picture == card && frame.is_some_and(|frame| Some(frame) != card)
}

fn picture(host: HWND, of: HWND) -> Result<Thumbnail> {
    unsafe { DwmRegisterThumbnail(host, of) }.map(Thumbnail::public)
}

/// None once the window has closed.
fn size_of_picture(picture: &Thumbnail) -> Option<Size> {
    let size = unsafe { DwmQueryThumbnailSourceSize(picture.id) }.ok()?;
    Some((size.cx, size.cy))
}

/// A window of ours that has nothing to show for certain.
struct Sample {
    picture: Thumbnail,
    window: Hidden,
    /// Where all pictures belong. As it is never shown, neither are they.
    host: Hidden,
}

impl Sample {
    fn new() -> Result<Self> {
        let (window, host) = (Hidden::new()?, Hidden::new()?);
        let picture = picture(host.0, window.0)?;
        Ok(Self {
            picture,
            window,
            host,
        })
    }

    fn card(&self) -> Option<Size> {
        size_of_picture(&self.picture)
    }

    fn dpi(&self) -> u32 {
        unsafe { GetDpiForWindow(self.window.0) }
    }
}

struct Hidden(HWND);

impl Hidden {
    fn new() -> Result<Self> {
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let (class, (w, h)) = (w!("Static"), SAMPLE);
        let (parent, menu, module) = (None, None, None);
        let window = unsafe {
            CreateWindowExW(
                ex, class, None, WS_POPUP, 0, 0, w, h, parent, menu, module, None,
            )
        };
        window.map(Self)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: Option<Size> = Some((300, 162));

    #[test]
    fn a_window_whose_picture_is_a_card_has_nothing_to_show() {
        for frame in [(640, 400), (40, 30), (300, 163), (301, 162)] {
            assert!(is_card(CARD, CARD, Some(frame)), "{frame:?}");
        }
    }

    #[test]
    fn a_window_with_a_picture_of_its_own_is_shown() {
        for size in [(640, 400), (300, 163), (1, 1)] {
            assert!(!is_card(Some(size), CARD, Some(size)), "{size:?}");
        }
        // Just as it changes its size.
        assert!(!is_card(Some((640, 400)), CARD, Some((650, 410))));
    }

    #[test]
    fn a_window_is_shown_if_nobody_can_tell() {
        let frame = Some((640, 400));
        // It could be either.
        assert!(!is_card(CARD, CARD, CARD));
        // DWM refuses the sample, the window, or both, or the window has just closed.
        assert!(!is_card(CARD, None, frame));
        assert!(!is_card(None, CARD, frame) && !is_card(None, None, frame));
        assert!(!is_card(CARD, CARD, None));
        // Windows has no cards any more: every picture is as large as its window.
        let own = Some(SAMPLE);
        assert!(!is_card(own, own, frame) && !is_card(own, own, own));
    }
}
