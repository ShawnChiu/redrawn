//! One redrawn at a time in each session, whatever its pipe is called.
use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::{HSTRING, Result};

/// That this one is the first, for as long as this lives.
pub struct First(#[expect(dead_code, reason = "it only has to stay open")] OwnedHandle);

/// None if one with this name runs already.
pub fn claim(name: &str) -> Result<Option<First>> {
    // `Local` is this session alone.
    let name = HSTRING::from(format!(r"Local\redrawn-stage-{name}"));
    unsafe {
        // That it is there is all that counts, so nobody ever owns it.
        let claim = match CreateMutexW(None, false, &name) {
            Ok(claim) => claim,
            // It belongs to one that runs as administrator, or as another user.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return Ok(None),
            Err(e) => return Err(e),
        };
        let was_there = GetLastError() == ERROR_ALREADY_EXISTS;
        let claim = OwnedHandle::from_raw_handle(claim.0);
        Ok((!was_there).then_some(First(claim)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_at_a_time() {
        let name = format!("redrawn-test-{}-one", std::process::id());
        let other = format!("redrawn-test-{}-other", std::process::id());
        let first = claim(&name).unwrap().expect("nobody else");
        // Whoever comes too late does not keep the name either.
        for _ in 0..2 {
            assert!(claim(&name).unwrap().is_none());
        }
        assert!(claim(&other).unwrap().is_some());
        drop(first);
        assert!(claim(&name).unwrap().is_some());
    }

    #[test]
    fn a_name_that_cannot_be_had_is_no_other_redrawn() {
        // There are no folders in it.
        assert!(claim(r"redrawn-test\nowhere").is_err());
    }
}
