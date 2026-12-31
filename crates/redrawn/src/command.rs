//! What `redrawn pause` and the like say to the redrawn that runs, over a named pipe beside that of the panel. The
//! messages stay as they are in all versions, and so does the name of the pipe: a later `redrawn quit` has to be able
//! to end an older redrawn. Framed as `Wire` does it, one side says one word in small letters, and the other one
//! answers with `done`, `failed`, or `unknown` for a word that it does not know.
use crate::App;
use crate::events::CHANGED;
use crate::log;
use crate::pipe::open;
use redrawn_config::pipe::{Failed as Closed, PATIENCE, Wire, open as connect, path};
use std::fmt::{Display, Formatter};
use std::io::{Error, ErrorKind, Result as Io};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::core::{Error as Code, HSTRING, Owned};

/// So long a command takes at most, with all that it waits for.
const LIMIT: Duration = Duration::from_secs(5);
/// How long to wait before looking again at a pipe that is busy or not gone yet.
const AGAIN: Duration = Duration::from_millis(10);
/// So long a change may take until it can be seen. Nobody else is heard before that.
const SETTLED: Duration = Duration::from_secs(1);

const DONE: &[u8] = b"done";
const UNKNOWN: &[u8] = b"unknown";
const FAILED: &[u8] = b"failed";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Pause,
    Resume,
    Toggle,
    Quit,
}

/// The end that belongs to the redrawn that runs.
pub struct Commands(Arc<Queue>);

/// None when the main loop takes no more.
type Queue = Mutex<Option<Vec<Asked>>>;

/// A command that somebody waits for.
pub struct Asked {
    pub command: Command,
    came: Instant,
    answer: Sender<()>,
}

#[derive(Debug)]
pub enum Failed {
    /// No redrawn is running, or it is one without this pipe.
    Absent,
    Late,
    /// The other one is of a version without this command.
    Unknown,
    /// The other one belongs to another user.
    Stranger,
    Refused,
    /// The other one ended before it answered.
    Gone,
    Broken(Error),
}

impl Command {
    const ALL: [Self; 4] = [Self::Pause, Self::Resume, Self::Toggle, Self::Quit];

    /// None if there is no such command.
    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.word() == word)
    }

    fn word(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Toggle => "toggle",
            Self::Quit => "quit",
        }
    }
}

impl Commands {
    /// `name` is that of the panel's pipe. This one has a name of its own that is made from it.
    pub fn new(name: &str) -> Self {
        let (name, queue) = (own(name), Arc::new(Mutex::new(Some(vec![]))));
        let to_fill = queue.clone();
        std::thread::spawn(move || {
            if let Err(e) = open(&name).and_then(|wire| listen(&wire, &to_fill)) {
                log::say(&format!("redrawn hears no commands: {e}"));
            }
        });
        Self(queue)
    }

    /// All that has come since the last time, in that order. Never waits.
    pub fn take(&self) -> Vec<Asked> {
        let mut queue = self.0.lock().unwrap();
        queue.as_mut().map(std::mem::take).unwrap_or_default()
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        self.0.lock().unwrap().take();
    }
}

impl Asked {
    /// To be called once it is done. Never waits. Without it, as when this is dropped, the other end hears that
    /// it failed.
    pub fn done(self) {
        let _ = self.answer.send(());
    }
}

impl App {
    /// Does what somebody has asked for, as the hot key and the menu of the icon would. They wait for an answer.
    pub fn hear_commands(&mut self) {
        let all = self.commands.as_ref().map(Commands::take);
        for asked in all.unwrap_or_default() {
            match asked.command {
                Command::Pause => self.switch(|app| app.on = false),
                Command::Resume => self.switch(|app| app.on = true),
                Command::Toggle => self.toggle(),
                Command::Quit => self.quit(),
            }
            self.asked.push(asked);
        }
    }

    /// To be called when all screens have been told to show or to hide what they draw. Hiding it takes them more than one
    /// frame, and whoever has asked for a pause may count on seeing the real windows after it.
    pub fn answer_commands(&mut self) {
        let is_seen = self.screens.iter().any(|screen| !screen.overlay.is_off());
        settle(&mut self.asked, self.on || !is_seen);
    }
}

/// Answers all if what they have asked for `is_done`. What takes too long has failed.
fn settle(asked: &mut Vec<Asked>, is_done: bool) {
    if is_done {
        asked.drain(..).for_each(Asked::done);
    } else {
        asked.retain(|asked| asked.came.elapsed() < SETTLED);
    }
}

impl Display for Failed {
    fn fmt(&self, f: &mut Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Absent => "redrawn is not running",
            Self::Late => "redrawn did not do it in time",
            Self::Unknown => "the redrawn that runs is of a version without this command",
            Self::Stranger => "the redrawn that runs belongs to another user",
            Self::Refused => "redrawn could not do it",
            Self::Gone => "redrawn ended before it was done",
            Self::Broken(e) => return write!(f, "redrawn cannot be reached: {e}"),
        })
    }
}

fn own(name: &str) -> String {
    format!("{name}-commands")
}

/// One after the other. Always with the same pipe, so that nobody can take the name in between.
fn listen(wire: &Wire, queue: &Queue) -> Io<()> {
    loop {
        wire.wait()?;
        // Whatever goes wrong is over with this one.
        let _ = attend(wire, queue);
        if queue.lock().unwrap().is_none() {
            return Ok(());
        }
        wire.renew()?;
    }
}

fn attend(wire: &Wire, queue: &Queue) -> Io<()> {
    // Half of it for the word, and half for the answer.
    let soon = || Instant::now() + PATIENCE / 2;
    let word = wire.receive_by(soon())?;
    let command = std::str::from_utf8(&word).ok().and_then(Command::of);
    let answer = if let Some(command) = command {
        let (answer, answered) = channel();
        match queue.lock().unwrap().as_mut() {
            Some(all) => all.push(Asked {
                command,
                came: Instant::now(),
                answer,
            }),
            None => return Ok(()),
        }
        CHANGED.set();
        match answered.recv() {
            Ok(()) => DONE,
            // The process ends, which is all that somebody who said `quit` waits for. So that is no failure.
            Err(_) if queue.lock().unwrap().is_none() => return Ok(()),
            Err(_) => FAILED,
        }
    } else {
        UNKNOWN
    };
    wire.send(answer)?;
    // What has not been read when the pipe is renewed is lost. Whoever has read it goes.
    let _ = wire.receive_by(soon());
    Ok(())
}

/// Has the redrawn with this name do it, and waits until it is done.
pub fn send(name: &str, command: Command) -> Result<(), Failed> {
    ask(name, command, LIMIT)
}

fn ask(name: &str, command: Command, limit: Duration) -> Result<(), Failed> {
    let (name, end) = (own(name), Instant::now() + limit);
    let wire = reach(&name, end)?;
    // After the word it may be gone already. None if it may not be opened, as one that runs as administrator.
    let process = wire.maker().ok().and_then(|pid| unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok()?;
        Some(Owned::new(process))
    });
    let word = command.word().as_bytes();
    let answer = wire.send(word).and_then(|()| wire.receive_by(end));
    // The other end waits for that.
    drop(wire);
    match answer.as_deref() {
        // It may end before it gets to answer.
        Ok(DONE) | Err(_) if command == Command::Quit => {
            if has_ended(process.as_deref(), &name, end) {
                Ok(())
            } else {
                Err(Failed::Late)
            }
        }
        Ok(DONE) => Ok(()),
        Ok(UNKNOWN) => Err(Failed::Unknown),
        Ok(_) => Err(Failed::Refused),
        Err(_) if Instant::now() >= end => Err(Failed::Late),
        Err(_) => Err(Failed::Gone),
    }
}

/// Waits while the pipe is busy with somebody else.
fn reach(name: &str, end: Instant) -> Result<Wire, Failed> {
    loop {
        return match connect(name) {
            Ok(wire) => Ok(wire),
            Err(Closed::Busy) if Instant::now() < end => {
                std::thread::sleep(AGAIN);
                continue;
            }
            Err(Closed::Busy) => Err(Failed::Late),
            Err(Closed::Absent) => Err(Failed::Absent),
            Err(Closed::Broken(e)) if e.kind() != ErrorKind::PermissionDenied => {
                Err(Failed::Broken(e))
            }
            Err(_) => Err(Failed::Stranger),
        };
    }
}

/// Waits for the end of the process, or of its pipe if there is only that to go by.
fn has_ended(process: Option<&HANDLE>, name: &str, end: Instant) -> bool {
    let left = || end.saturating_duration_since(Instant::now());
    if let Some(process) = process {
        let woken = unsafe { WaitForSingleObject(*process, left().as_millis() as u32) };
        return woken == WAIT_OBJECT_0;
    }
    while !is_gone(name) {
        if left().is_zero() {
            return false;
        }
        std::thread::sleep(AGAIN);
    }
    true
}

/// Whether there is no pipe with this name. Does not connect to it.
fn is_gone(name: &str) -> bool {
    let is_free = unsafe { WaitNamedPipeW(&HSTRING::from(path(name)), 1) };
    !is_free.as_bool() && Code::from_thread().code() == ERROR_FILE_NOT_FOUND.to_hresult()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipe::tests::{framed, name, raw, wait_for};
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::thread::{scope, sleep, spawn};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    /// Tells the child of a test the name of its pipe, and how many milliseconds it goes on after `quit`.
    const CHILD: &str = "REDRAWN_TEST_COMMANDS";
    const SHORT: Duration = Duration::from_millis(300);

    fn start(name: &str) -> Commands {
        let commands = Commands::new(name);
        wait_for(|| (!is_gone(&own(name))).then_some(()));
        commands
    }

    /// The next command, taken as the main loop does.
    fn next(commands: &Commands) -> Asked {
        wait_for(|| commands.take().pop())
    }

    /// The answer to what is said without any of the rules, or nothing if there is none.
    fn answer(name: &str, said: &[u8]) -> Vec<u8> {
        let (mut file, mut heard) = (raw(&own(name)), vec![]);
        file.write_all(said).unwrap();
        // Fails when it is sent away, with all that came before that.
        let _ = file.read_to_end(&mut heard);
        heard
    }

    #[test]
    fn each_command_arrives_and_is_answered() {
        let name = name("command-each");
        let commands = start(&name);
        for command in [Command::Pause, Command::Resume, Command::Toggle] {
            scope(|all| {
                let sent = all.spawn(|| send(&name, command));
                let asked = next(&commands);
                assert_eq!(asked.command, command);
                assert!(!sent.is_finished());
                asked.done();
                assert!(sent.join().unwrap().is_ok());
            });
        }
        assert!(commands.take().is_empty());
        assert_eq!(Command::of("Pause"), None);
    }

    /// Every version there will ever be has to say and hear just this.
    #[test]
    fn the_messages_stay_as_they_are() {
        let name = name("command-raw");
        let commands = start(&name);
        for (said, command) in [
            (&b"\x05\0\0\0pause"[..], Command::Pause),
            (b"\x06\0\0\0resume", Command::Resume),
            (b"\x06\0\0\0toggle", Command::Toggle),
            (b"\x04\0\0\0quit", Command::Quit),
        ] {
            scope(|all| {
                all.spawn(|| {
                    let asked = next(&commands);
                    assert_eq!(asked.command, command);
                    asked.done();
                });
                let mut file = raw(&own(&name));
                file.write_all(said).unwrap();
                let mut heard = [0; 8];
                file.read_exact(&mut heard).unwrap();
                assert_eq!(&heard, b"\x04\0\0\0done");
            });
        }
        assert_eq!(own("redrawn-1"), "redrawn-1-commands");
    }

    #[test]
    fn commands_at_the_same_moment_all_get_through() {
        let name = &name("command-both");
        let commands = start(name);
        scope(|all| {
            let send = |command| all.spawn(move || send(name, command));
            let sent = [Command::Pause, Command::Toggle].repeat(4);
            let sent: Vec<_> = sent.into_iter().map(send).collect();
            let mut pauses = 0;
            for _ in 0..sent.len() {
                let asked = next(&commands);
                pauses += (asked.command == Command::Pause) as u32;
                asked.done();
            }
            assert_eq!(pauses, 4);
            assert!(sent.into_iter().all(|one| one.join().unwrap().is_ok()));
        });
    }

    #[test]
    fn whoever_says_nothing_or_nonsense_is_sent_away() {
        let long = [&[0, 0, 0, 99][..], b"pause"].concat();
        let cases = [
            ("unknown", framed(b"dance"), &b"\x07\0\0\0unknown"[..]),
            ("empty", framed(b""), b"\x07\0\0\0unknown"),
            ("no-text", framed(&[255; 9]), b"\x07\0\0\0unknown"),
            ("too-long", long, b""),
            ("silent", vec![], b""),
            ("half", framed(b"pause")[..6].to_vec(), b""),
        ];
        // Side by side, for some of them take their time.
        scope(|all| {
            for (what, said, expected) in cases {
                all.spawn(move || {
                    let name = name(&format!("command-{what}"));
                    let commands = start(&name);
                    let begin = Instant::now();
                    assert_eq!(answer(&name, &said), expected, "{what}");
                    assert!(begin.elapsed() < LIMIT, "{what}");
                    assert!(commands.take().is_empty(), "{what}");
                });
            }
        });
    }

    #[test]
    fn a_silent_one_holds_others_up_only_for_a_while() {
        let name = name("command-behind");
        let commands = start(&name);
        let _silent = raw(&own(&name));
        assert!(matches!(
            ask(&name, Command::Pause, SHORT),
            Err(Failed::Late)
        ));
        scope(|all| {
            let sent = all.spawn(|| send(&name, Command::Resume));
            // The other one may have been heard before it gave up.
            let is_resume = |asked: &Asked| asked.command == Command::Resume;
            wait_for(|| commands.take().into_iter().find(is_resume)).done();
            assert!(sent.join().unwrap().is_ok());
        });
    }

    #[test]
    fn a_change_is_answered_when_it_can_be_seen() {
        let name = name("command-settle");
        let commands = start(&name);
        scope(|all| {
            let sent = all.spawn(|| send(&name, Command::Pause));
            let mut asked = vec![next(&commands)];
            settle(&mut asked, false);
            assert!(asked.len() == 1 && !sent.is_finished());
            settle(&mut asked, true);
            assert!(asked.is_empty() && sent.join().unwrap().is_ok());
        });
        // It never comes to that, and others want to be heard as well.
        scope(|all| {
            let sent = all.spawn(|| send(&name, Command::Pause));
            let mut asked = vec![next(&commands)];
            asked[0].came = Instant::now().checked_sub(SETTLED).unwrap();
            settle(&mut asked, false);
            assert!(asked.is_empty());
            assert!(matches!(sent.join().unwrap(), Err(Failed::Refused)));
        });
    }

    #[test]
    fn what_is_dropped_has_failed() {
        let name = name("command-dropped");
        let commands = start(&name);
        for command in Command::ALL {
            scope(|all| {
                let sent = all.spawn(|| send(&name, command));
                drop(next(&commands));
                assert!(matches!(sent.join().unwrap(), Err(Failed::Refused)));
            });
        }
    }

    #[test]
    fn the_end_of_the_main_loop_is_no_silence() {
        let name = name("command-end");
        let commands = start(&name);
        scope(|all| {
            let sent = all.spawn(|| send(&name, Command::Pause));
            wait_for(|| {
                let queue = commands.0.lock().unwrap();
                queue.as_ref().is_some_and(|q| !q.is_empty()).then_some(())
            });
            drop(commands);
            assert!(matches!(sent.join().unwrap(), Err(Failed::Gone)));
        });
        wait_for(|| is_gone(&own(&name)).then_some(()));
        // Nor for somebody who comes after that.
        drop(start(&name));
        assert!(matches!(
            ask(&name, Command::Pause, PATIENCE),
            Err(Failed::Gone)
        ));
    }

    #[test]
    fn nobody_waits_for_ever() {
        let name = name("command-late");
        let absent = send(&name, Command::Quit).unwrap_err();
        assert_eq!(absent.to_string(), "redrawn is not running");
        let commands = start(&name);
        for command in [Command::Pause, Command::Quit] {
            let begin = Instant::now();
            assert!(matches!(ask(&name, command, SHORT), Err(Failed::Late)));
            assert!(begin.elapsed() >= SHORT && begin.elapsed() < LIMIT);
            next(&commands).done();
        }
        // Answered, but this process goes on.
        scope(|all| {
            let sent = all.spawn(|| ask(&name, Command::Quit, SHORT));
            next(&commands).done();
            assert!(matches!(sent.join().unwrap(), Err(Failed::Late)));
        });
    }

    #[test]
    fn quit_waits_for_the_end_of_the_process() {
        // Also for one that is gone before it could answer.
        for rest in [0, 200] {
            let name = name(&format!("command-quit-{rest}"));
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", "command::tests::is_the_child_of_another_test"]);
            child.env(CHILD, format!("{name} {rest}"));
            child.stdin(Stdio::null()).stdout(Stdio::null());
            child.creation_flags(CREATE_NO_WINDOW.0);
            let mut child = child.spawn().unwrap();
            wait_for(|| (!is_gone(&own(&name))).then_some(()));
            send(&name, Command::Quit).unwrap();
            let status = child.try_wait().unwrap().expect("it is still there");
            assert_eq!(status.code(), Some(7));
        }
    }

    /// Does nothing unless that test has started it.
    #[test]
    fn is_the_child_of_another_test() {
        let Ok(told) = std::env::var(CHILD) else {
            return;
        };
        let (name, rest) = told.split_once(' ').unwrap();
        let commands = Commands::new(name);
        let asked = next(&commands);
        assert_eq!(asked.command, Command::Quit);
        asked.done();
        sleep(Duration::from_millis(rest.parse().unwrap()));
        std::process::exit(7);
    }

    #[test]
    fn without_the_process_the_end_of_the_pipe_counts() {
        let name = own(&name("command-pipe"));
        let wire = open(&name).unwrap();
        assert!(!has_ended(None, &name, Instant::now() + SHORT / 3));
        let ends = spawn(move || {
            sleep(SHORT / 3);
            drop(wire);
        });
        assert!(has_ended(None, &name, Instant::now() + PATIENCE));
        ends.join().unwrap();
    }
}
