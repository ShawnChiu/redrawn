//! The end of the pipe that belongs to the panel.
use super::{
    Ask, LONGEST_TEXT, PATIENCE, Report, VERSION, Wire, add, hello, name as own_name, path, version,
};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, SECURITY_ANONYMOUS};

/// A connection to redrawn, for as long as this is there. With it goes all that hangs on it, at once: what was asked just
/// before may be lost, too.
pub struct Client(Arc<Shared>);

/// What redrawn says, one after the other, until it or the client is gone. Each waits for the next one, so this needs a
/// thread of its own, which does nothing else for long: as long as it does not ask, redrawn notices nothing of the end.
pub struct Reports(Option<Arc<Shared>>);

#[derive(Debug)]
pub enum Failed {
    /// No redrawn is running, or it is one without a pipe.
    Absent,
    /// It has another panel already, or has just lost one.
    Busy,
    /// It is of another version, this one, and has to be started again after an update.
    Version(u32),
    /// Whoever is there is no redrawn, or belongs to another user.
    Stranger,
    Broken(std::io::Error),
}

struct Shared {
    wire: Wire,
    /// None when no more are sent.
    waiting: Mutex<Option<VecDeque<Ask>>>,
    more: Condvar,
}

impl Client {
    /// To the redrawn of this session.
    pub fn connect() -> Result<(Self, Reports), Failed> {
        Self::connect_to(&own_name())
    }

    /// To the one that was started with `--pipe` and this name.
    pub fn connect_to(name: &str) -> Result<(Self, Reports), Failed> {
        let wire = open(name)?;
        wire.send(&hello()).map_err(Failed::Broken)?;
        let theirs = wire.receive(Some(PATIENCE)).map_err(Failed::Broken)?;
        match version(&theirs) {
            Some(VERSION) => {}
            Some(other) => return Err(Failed::Version(other)),
            None => return Err(Failed::Stranger),
        }
        let shared = Arc::new(Shared {
            wire,
            waiting: Mutex::new(Some(VecDeque::new())),
            more: Condvar::new(),
        });
        let sender = shared.clone();
        std::thread::spawn(move || sender.send_all());
        Ok((Self(shared.clone()), Reports(Some(shared))))
    }

    /// Never waits. A preview takes the place of one that has not been sent yet. False if that is not possible: redrawn is
    /// gone or does not listen, or the text is too long.
    pub fn ask(&self, ask: Ask) -> bool {
        if matches!(&ask, Ask::Preview { text, .. } if text.len() > LONGEST_TEXT) {
            return false;
        }
        let mut waiting = self.0.waiting.lock().unwrap();
        let added = waiting.as_mut().is_some_and(|all| add(all, ask));
        self.0.more.notify_one();
        added
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Iterator for Reports {
    type Item = Report;

    fn next(&mut self) -> Option<Report> {
        let shared = self.0.as_ref()?;
        let message = shared.wire.receive(None).ok();
        let report = message.and_then(|message| Report::decode(&message));
        if report.is_none() {
            shared.end();
            // The pipe is closed when nobody has it any more.
            self.0 = None;
        }
        report
    }
}

/// Or redrawn would take the panel for one that hears nothing.
impl Drop for Reports {
    fn drop(&mut self) {
        if let Some(shared) = &self.0 {
            shared.end();
        }
    }
}

impl Shared {
    fn send_all(&self) {
        while let Some(ask) = self.next() {
            if self.wire.send(&ask.encode()).is_err() {
                self.end();
            }
        }
    }

    fn next(&self) -> Option<Ask> {
        let all = self.waiting.lock().unwrap();
        let is_empty = |all: &mut Option<VecDeque<Ask>>| all.as_ref().is_some_and(|a| a.is_empty());
        let mut all = self.more.wait_while(all, is_empty).unwrap();
        all.as_mut()?.pop_front()
    }

    fn end(&self) {
        self.waiting.lock().unwrap().take();
        self.more.notify_all();
        self.wire.cut();
    }
}

/// The pipe with this name, if it belongs to this user. Whoever is at the other end can find out nothing about this
/// process, and do nothing in its name.
pub fn open(name: &str) -> Result<Wire, Failed> {
    let mut how = OpenOptions::new();
    how.read(true).write(true);
    how.custom_flags(FILE_FLAG_OVERLAPPED.0);
    how.security_qos_flags(SECURITY_ANONYMOUS.0);
    let pipe =
        how.open(path(name))
            .map_err(|e| match e.raw_os_error().map(|code| code as u32) {
                Some(code) if code == ERROR_FILE_NOT_FOUND.0 => Failed::Absent,
                Some(code) if code == ERROR_PIPE_BUSY.0 => Failed::Busy,
                _ => Failed::Broken(e),
            })?;
    let wire = Wire::new(pipe.into()).map_err(Failed::Broken)?;
    if !wire.is_ours().map_err(Failed::Broken)? {
        return Err(Failed::Stranger);
    }
    Ok(wire)
}
