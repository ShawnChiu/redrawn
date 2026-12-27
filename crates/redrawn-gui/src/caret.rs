//! Where the caret is in text that an input method is still composing. GPUI takes the place that the input method gives
//! only together with a new text, and only beside characters that are not converted yet. So when the user goes through
//! what is converted, as with the arrow keys in 注音, its caret stays at the end.
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::Ime::*;

/// All in UTF-16 units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    /// From the beginning of the composition.
    pub at: usize,
    /// Of the whole composition, to tell whether the field still has the same one.
    pub length: usize,
}

/// What the input method says with this `WM_IME_COMPOSITION`. To be asked after GPUI has seen it.
pub fn said(hwnd: HWND, flags: LPARAM) -> Option<Caret> {
    if flags.0 as u32 & (GCS_CURSORPOS.0 | GCS_COMPSTR.0) == 0 {
        return None;
    }
    unsafe {
        let context = ImmGetContext(hwnd);
        if context.is_invalid() {
            return None;
        }
        // Without a place to write to, the first one is only how many bytes there are.
        let bytes = ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0);
        let mut text = vec![0u16; bytes.max(0) as usize / 2];
        let to = Some(text.as_mut_ptr().cast());
        ImmGetCompositionStringW(context, GCS_COMPSTR, to, (text.len() * 2) as u32);
        let cursor = ImmGetCompositionStringW(context, GCS_CURSORPOS, None, 0);
        let _ = ImmReleaseContext(hwnd, context);
        caret(cursor, &text)
    }
}

/// None if there is no composition or no place in it.
fn caret(cursor: i32, text: &[u16]) -> Option<Caret> {
    // Some answer in the lower half only.
    let at = usize::from(u16::try_from(cursor).ok()?);
    let length = text.len();
    if length == 0 || at > length {
        return None;
    }
    // Never between the halves of one character.
    let is_half = |i: usize| text.get(i).is_some_and(|c| (0xdc00..0xe000).contains(c));
    let at = at.saturating_sub(is_half(at) as usize);
    Some(Caret { at, length })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cursor: i32, text: &str) -> Option<usize> {
        let text: Vec<u16> = text.encode_utf16().collect();
        caret(cursor, &text).map(|caret| caret.at)
    }

    #[test]
    fn the_caret_is_where_the_input_method_says() {
        assert_eq!(at(4, "今天晚上"), Some(4));
        // Going back through characters that are converted.
        assert_eq!(at(3, "今天晚上"), Some(3));
        assert_eq!(at(0, "今天晚上"), Some(0));
        // Typing goes on in the middle.
        assert_eq!(at(3, "今天ㄏ晚上"), Some(3));
    }

    #[test]
    fn what_makes_no_sense_is_left_alone() {
        assert_eq!(at(0, ""), None);
        assert_eq!(at(5, "今天"), None);
        assert_eq!(at(-1, "今天"), None);
        assert_eq!(at(-2, "今天"), None);
    }

    #[test]
    fn a_character_is_never_cut_in_two() {
        assert_eq!(at(1, "𠮷野"), Some(0));
        assert_eq!(at(2, "𠮷野"), Some(2));
        assert_eq!(at(3, "𠮷野"), Some(3));
        // A lone low surrogate at index 0 must not underflow.
        assert_eq!(caret(0, &[0xdc00]), Some(Caret { at: 0, length: 1 }));
    }
}
