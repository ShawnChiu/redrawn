//! Ordinal 147 of dwmapi, for as long as it works.
use crate::draw::CreateVisual;
use crate::turn::Id;

/// When it cannot draw one window, all of them do without it until that one is gone: a public thumbnail lies above whatever it
/// draws.
pub struct Ordinal {
    works: Option<CreateVisual>,
    /// The window that it could not draw, and itself.
    refused: Option<(Id, CreateVisual)>,
}

impl Ordinal {
    /// None if this Windows does not have it, or if it is not wanted.
    pub fn new(works: Option<CreateVisual>) -> Self {
        Self {
            works,
            refused: None,
        }
    }

    pub fn get(&self) -> Option<CreateVisual> {
        self.works
    }

    pub fn works(&self) -> bool {
        self.works.is_some()
    }

    pub fn give_up(&mut self, window: Id) {
        self.refused = self.works.take().map(|create| (window, create));
    }

    /// Tries again if the window that it could not draw is not among those that are `there`.
    pub fn look(&mut self, mut there: impl Iterator<Item = Id>) {
        let is_gone = |(refused, _): &mut (Id, CreateVisual)| !there.any(|id| id == *refused);
        if let Some((_, create)) = self.refused.take_if(is_gone) {
            self.works = Some(create);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_NOTIMPL, HWND};
    use windows::Win32::Graphics::Dwm::DWM_THUMBNAIL_PROPERTIES;
    use windows::core::HRESULT;

    unsafe extern "system" fn nothing(
        _: HWND,
        _: HWND,
        _: u32,
        _: *const DWM_THUMBNAIL_PROPERTIES,
        _: *mut std::ffi::c_void,
        _: *mut *mut std::ffi::c_void,
        _: *mut isize,
    ) -> HRESULT {
        E_NOTIMPL
    }

    #[test]
    fn comes_back_when_the_window_that_it_refused_is_gone() {
        let [first, refused, other] = [(1, 1), (2, 1), (3, 1)];
        let mut ordinal = Ordinal::new(Some(nothing));
        ordinal.look([first].into_iter());
        assert!(ordinal.works());
        ordinal.give_up(refused);
        // Any other window makes no difference.
        for there in [
            vec![first, refused, other],
            vec![refused],
            vec![other, refused],
        ] {
            ordinal.look(there.into_iter());
            assert!(!ordinal.works() && ordinal.get().is_none());
        }
        // Another one can have its handle.
        ordinal.look([first, (refused.0, 2)].into_iter());
        assert!(ordinal.works());
    }

    #[test]
    fn never_comes_if_it_was_not_there() {
        let mut ordinal = Ordinal::new(None);
        ordinal.give_up((1, 1));
        ordinal.look(std::iter::empty());
        assert!(!ordinal.works());
    }
}
