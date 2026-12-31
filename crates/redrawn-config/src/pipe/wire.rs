//! How messages get from one side to the other, and who may be at the other end.
use super::{LONGEST, PATIENCE};
use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

/// One end of a pipe that was opened with `FILE_FLAG_OVERLAPPED`. One thread may send while another one receives.
pub struct Wire {
    pipe: OwnedHandle,
    /// Ends whatever is still on its way, and all after that.
    over: OwnedHandle,
}

/// Of the redrawn that belongs to this session of the user.
pub fn name() -> String {
    let mut session = 0;
    // Never fails for the own process.
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    format!("redrawn-{session}")
}

/// Where the pipe with a name is.
pub fn path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// The SID of the user that this process belongs to.
pub fn user() -> Result<String> {
    // Aligned for what is in it: a pointer, and the SID that it points to.
    let mut room = [0u64; 32];
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let (to, size) = (room.as_mut_ptr(), size_of_val(&room) as u32);
        let token = HANDLE(token.as_raw_handle());
        GetTokenInformation(token, TokenUser, Some(to.cast()), size, &mut 0)?;
        text((*to.cast::<TOKEN_USER>()).User.Sid)
    }
}

unsafe fn text(sid: PSID) -> Result<String> {
    let mut text = PWSTR::null();
    unsafe {
        ConvertSidToStringSidW(sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid.map_err(Error::other)
    }
}

fn event() -> windows::core::Result<OwnedHandle> {
    let event = unsafe { CreateEventW(None, true, false, None)? };
    Ok(unsafe { OwnedHandle::from_raw_handle(event.0) })
}

fn is(error: &windows::core::Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}

impl Wire {
    pub fn new(pipe: OwnedHandle) -> Result<Self> {
        let over = event()?;
        Ok(Self { pipe, over })
    }

    fn pipe(&self) -> HANDLE {
        HANDLE(self.pipe.as_raw_handle())
    }

    fn over(&self) -> HANDLE {
        HANDLE(self.over.as_raw_handle())
    }

    /// Whether the pipe was made by a program of the same user. Nobody can say so of himself who is not.
    pub fn is_ours(&self) -> Result<bool> {
        self.belongs_to(&user()?)
    }

    /// The same for the user with this SID.
    pub fn belongs_to(&self, user: &str) -> Result<bool> {
        let (mut owner, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        let what = OWNER_SECURITY_INFORMATION;
        unsafe {
            GetSecurityInfo(
                self.pipe(),
                SE_KERNEL_OBJECT,
                what,
                Some(&mut owner),
                None,
                None,
                None,
                Some(&mut all),
            )
            .ok()?;
            let owner = text(owner);
            LocalFree(Some(HLOCAL(all.0)));
            Ok(owner? == user)
        }
    }

    /// Of the one that has made the pipe: waits for somebody, however long that takes.
    pub fn wait(&self) -> Result<()> {
        match self.go(None, |o| unsafe { ConnectNamedPipe(self.pipe(), Some(o)) }) {
            // Somebody was faster, and is perhaps gone again, which the first message will show.
            Err(e) if is(&e, ERROR_PIPE_CONNECTED) || is(&e, ERROR_NO_DATA) => Ok(()),
            done => Ok(done.map(|_| ())?),
        }
    }

    /// Of the same: who is there?
    pub fn process(&self) -> Result<u32> {
        let mut pid = 0;
        unsafe { GetNamedPipeClientProcessId(self.pipe(), &mut pid)? };
        Ok(pid)
    }

    /// Of the other one: which process has made the pipe?
    pub fn maker(&self) -> Result<u32> {
        let mut pid = 0;
        unsafe { GetNamedPipeServerProcessId(self.pipe(), &mut pid)? };
        Ok(pid)
    }

    /// Of the one that has made the pipe: sends whoever is there away, and is ready for the next one. Nobody else may
    /// use it meanwhile.
    pub fn renew(&self) -> Result<()> {
        unsafe {
            let _ = DisconnectNamedPipe(self.pipe());
            Ok(ResetEvent(self.over())?)
        }
    }

    /// Ends all sending and receiving, also in other threads.
    pub fn cut(&self) {
        let _ = unsafe { SetEvent(self.over()) };
    }

    pub fn send(&self, message: &[u8]) -> Result<()> {
        if message.len() > LONGEST {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let all = [&(message.len() as u32).to_le_bytes(), message].concat();
        let (end, mut left) = (Instant::now() + PATIENCE, &all[..]);
        while !left.is_empty() {
            let sent = self.go(Some(end), |o| unsafe {
                WriteFile(self.pipe(), Some(left), None, Some(o))
            })?;
            left = &left[sent..];
        }
        Ok(())
    }

    /// The next message. Its beginning may take so long, or for ever.
    pub fn receive(&self, within: Option<Duration>) -> Result<Vec<u8>> {
        let mut first = [0];
        self.fill(&mut first, within.map(|time| Instant::now() + time))?;
        self.rest(first, Instant::now() + PATIENCE)
    }

    /// The next message, if all of it is there by then.
    pub fn receive_by(&self, end: Instant) -> Result<Vec<u8>> {
        let mut first = [0];
        self.fill(&mut first, Some(end))?;
        self.rest(first, end)
    }

    fn rest(&self, first: [u8; 1], end: Instant) -> Result<Vec<u8>> {
        let mut length = [first[0], 0, 0, 0];
        self.fill(&mut length[1..], Some(end))?;
        let length = u32::from_le_bytes(length) as usize;
        if length > LONGEST {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let mut message = vec![0; length];
        self.fill(&mut message, Some(end))?;
        Ok(message)
    }

    fn fill(&self, mut room: &mut [u8], end: Option<Instant>) -> Result<()> {
        while !room.is_empty() {
            let read = self.go(end, |o| unsafe {
                ReadFile(self.pipe(), Some(&mut *room), None, Some(o))
            })?;
            room = &mut room[read..];
        }
        Ok(())
    }

    /// Does one thing with the pipe, until `end` at the latest. How many bytes it was.
    fn go(
        &self,
        end: Option<Instant>,
        start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> windows::core::Result<usize> {
        let limit = match end {
            None => INFINITE,
            Some(end) => {
                let left = end
                    .checked_duration_since(Instant::now())
                    .filter(|left| !left.is_zero())
                    .ok_or_else(|| windows::core::Error::from(ERROR_TIMEOUT))?;
                // Round up sub-millisecond remainders, and stay below INFINITE.
                let extra = u128::from(left.subsec_nanos() % 1_000_000 != 0);
                left.as_millis()
                    .saturating_add(extra)
                    .min(u128::from(INFINITE - 1)) as u32
            }
        };
        let done = event()?;
        let mut state = OVERLAPPED {
            hEvent: HANDLE(done.as_raw_handle()),
            ..Default::default()
        };
        match start(&mut state) {
            Err(e) if !is(&e, ERROR_IO_PENDING) => return Err(e),
            _ => {}
        }
        // The first one counts if it is both.
        let events = [self.over(), state.hEvent];
        let woken = unsafe { WaitForMultipleObjects(&events, false, limit) };
        let is_done = woken.0 == WAIT_OBJECT_0.0 + 1;
        let mut bytes = 0;
        let result = unsafe {
            if !is_done {
                let _ = CancelIoEx(self.pipe(), Some(&state));
            }
            // Windows writes to `state` and what is read until this returns.
            GetOverlappedResult(self.pipe(), &state, &mut bytes, true)
        };
        match woken {
            WAIT_OBJECT_0 => Err(ERROR_OPERATION_ABORTED.into()),
            _ if !is_done => Err(ERROR_TIMEOUT.into()),
            _ => result.map(|_| bytes as usize),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
    use windows::core::HSTRING;

    fn pair(tag: &str) -> (Wire, std::fs::File) {
        let name = format!("redrawn-wire-test-{}-{tag}", std::process::id());
        let pipe_path = path(&name);
        let pipe = unsafe {
            let h = CreateNamedPipeW(
                &HSTRING::from(&pipe_path),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                None,
            );
            assert!(!h.is_invalid());
            OwnedHandle::from_raw_handle(h.0)
        };
        let wire = Wire::new(pipe).unwrap();
        let client = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&pipe_path)
            .unwrap();
        wire.wait().unwrap();
        (wire, client)
    }

    #[test]
    fn trickle_peer_cannot_bypass_deadline() {
        let (wire, mut client) = pair("trickle");
        let writer = std::thread::spawn(move || {
            while client.write_all(b"x").is_ok() {
                let until = Instant::now() + Duration::from_micros(100);
                while Instant::now() < until {
                    std::hint::spin_loop();
                }
            }
        });
        // Takes seconds to fill, however much is in the pipe already.
        let mut buf = [0u8; 30_000];
        let end = Instant::now() + Duration::from_millis(20);
        assert!(wire.fill(&mut buf, Some(end)).is_err());
        drop(wire);
        let _ = writer.join();
    }

    #[test]
    fn expired_deadline_fails_immediately() {
        let (wire, mut client) = pair("expired");
        client.write_all(b"hello").unwrap();
        let past = Instant::now() - Duration::from_millis(1);
        let mut buf = [0u8; 5];
        assert!(wire.fill(&mut buf, Some(past)).is_err());
    }
}
