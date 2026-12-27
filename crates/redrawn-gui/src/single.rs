//! One panel at a time for each session and pipe: a second start brings the first one to the front, and ends.

use redrawn_config::pipe;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

/// That this one is the first, for as long as this lives.
pub struct First {
    /// Holds the name, and in it the number of this process.
    _claim: OwnedHandle,
    /// Set by each one that comes later.
    again: OwnedHandle,
}

/// None if one is there already for the redrawn of this pipe, which without a name is the usual one. That one has been
/// asked to come to the front, so this process is to end.
pub fn claim(name: Option<&str>) -> Result<Option<First>> {
    let name = name.map_or_else(pipe::name, String::from);
    // `Local` is this session alone.
    let claim = format!(r"Local\redrawn-panel-{name}");
    let again = HSTRING::from(format!("{claim}-again"));
    unsafe {
        // Before the claim, so that whoever finds that can count on it.
        let again = owned(CreateEventW(None, false, false, &again)?);
        let claim = owned(CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            size_of::<u32>() as u32,
            &HSTRING::from(claim),
        )?);
        let was_there = GetLastError() == ERROR_ALREADY_EXISTS;
        let view = MapViewOfFile(handle(&claim), FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if view.Value.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let process = AtomicU32::from_ptr(view.Value.cast());
        if was_there {
            // This one may take the foreground, for the user has just started it, and passes that on.
            let _ = AllowSetForegroundWindow(process.load(SeqCst));
            SetEvent(handle(&again))?;
        } else {
            process.store(GetCurrentProcessId(), SeqCst);
        }
        let _ = UnmapViewOfFile(view);
        Ok((!was_there).then_some(First {
            _claim: claim,
            again,
        }))
    }
}

impl First {
    /// Calls `come` on a thread of its own for every later start, also one from before this call. It stays the first one
    /// until the process ends.
    pub fn listen(self, come: impl Fn() + Send + 'static) {
        std::thread::spawn(move || {
            // All of it: the claim would end with this call otherwise.
            let first = self;
            while unsafe { WaitForSingleObject(handle(&first.again), INFINITE) } == WAIT_OBJECT_0 {
                come();
            }
        });
    }
}

/// Brings the window to the front, as far as a later start allows. It sends messages to the window.
pub fn to_front(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}

unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

fn handle(owned: &OwnedHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_later_one_calls_the_first() {
        let name = format!("redrawn-test-{}-one", std::process::id());
        let other = format!("redrawn-test-{}-other", std::process::id());
        let first = claim(Some(&name)).unwrap().expect("nobody else");
        // One that comes before anybody listens is heard too.
        assert!(claim(Some(&name)).unwrap().is_none());
        let (tell, heard) = channel();
        first.listen(move || {
            let _ = tell.send(());
        });
        let wait = || heard.recv_timeout(Duration::from_secs(5));
        assert_eq!(wait(), Ok(()));
        for _ in 0..2 {
            assert!(claim(Some(&name)).unwrap().is_none());
            assert_eq!(wait(), Ok(()));
        }
        assert!(claim(Some(&other)).unwrap().is_some());
    }
}
