//! The end of the pipe that belongs to redrawn. All of it happens on threads of its own, which sleep as long as there is no
//! panel: one listens, one reads the settings that come, and one tells. The main loop only takes what they have finished.
use crate::events::CHANGED;
use crate::settings::Moment;
use redrawn_config::pipe::{
    Ask, LONGEST, MOST_WAITING, Mistake, PATIENCE, Report, Said, VERSION, Wire, add, hello, path,
    user, version,
};
use redrawn_config::settings::{Looks, parse};
use std::collections::VecDeque;
use std::io::Result;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::*;
use windows::core::{Error, HSTRING};

/// How often to try to get the name, for a redrawn that has just ended may still have it, and how long to wait each time.
const TRIES: u32 = 20;
const AGAIN: Duration = Duration::from_millis(250);

pub struct Pipe(Arc<Mail>);

/// What has happened at the other end, in the order in which it did.
pub enum Event {
    Came(Guest),
    Asked(Ask),
    /// Settings, read already.
    Preview {
        number: u32,
        looks: std::result::Result<Box<Looks>, Mistake>,
        came: Moment,
    },
    Gone,
}

/// The panel, as far as the main loop has to know it.
pub struct Guest {
    pub process: u32,
    reports: SyncSender<Report>,
}

/// What settings are read with, but for their text.
pub struct Reading {
    pub folder: PathBuf,
    pub said: Said,
}

#[derive(Default)]
struct Mail {
    all: Mutex<Waiting>,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting {
    /// Of the panel that is there, or was last.
    asks: VecDeque<Ask>,
    /// When the last preview came.
    came: Moment,
    guest: Option<Guest>,
    is_gone: bool,
    /// For the main loop.
    events: Vec<Event>,
}

impl Guest {
    /// Never waits. False if so much has been told already that nobody seems to listen.
    pub fn tell(&self, report: Report) -> bool {
        self.reports.try_send(report).is_ok()
    }
}

impl Pipe {
    pub fn new(name: String, reading: Reading) -> Self {
        let mail = Arc::new(Mail::default());
        let (listener, reader) = (mail.clone(), mail.clone());
        std::thread::spawn(move || {
            if let Err(e) = open(&name).and_then(|wire| listen(&wire, &listener)) {
                eprintln!("no settings panel can connect: {e}");
            }
        });
        std::thread::spawn(move || {
            loop {
                reader.read(&reading);
            }
        });
        Self(mail)
    }

    /// All that has happened since the last time. Whatever comes after that waits for the next time.
    pub fn take(&self) -> Vec<Event> {
        let events = std::mem::take(&mut self.0.all.lock().unwrap().events);
        if !events.is_empty() {
            self.0.changed.notify_all();
        }
        events
    }
}

impl Mail {
    /// Waits while there is too much already, and so does whoever sends it.
    fn put(&self, ask: Ask) {
        let is_full = |all: &mut Waiting| all.asks.len() >= MOST_WAITING;
        let all = self.all.lock().unwrap();
        let mut all = self.changed.wait_while(all, is_full).unwrap();
        if matches!(ask, Ask::Preview { .. }) {
            all.came = Moment::now();
        }
        add(&mut all.asks, ask);
        self.changed.notify_all();
    }

    fn come(&self, guest: Guest) {
        // The last one has to be gone for everybody.
        let all = self.all.lock().unwrap();
        let mut all = self.changed.wait_while(all, |all| all.is_gone).unwrap();
        all.guest = Some(guest);
        self.changed.notify_all();
    }

    fn go(&self) {
        self.all.lock().unwrap().is_gone = true;
        self.changed.notify_all();
    }

    /// Waits until the main loop has taken the last events, and makes new ones of all that has come. So there is at most
    /// one preview in each frame, and the last one of those that came during the one before.
    fn read(&self, reading: &Reading) {
        let has_nothing = |all: &mut Waiting| {
            let is_new = !all.asks.is_empty() || all.guest.is_some() || all.is_gone;
            !is_new || !all.events.is_empty()
        };
        let all = self.all.lock().unwrap();
        let mut all = self.changed.wait_while(all, has_nothing).unwrap();
        let (guest, came) = (all.guest.take(), all.came);
        let (asks, is_gone) = (std::mem::take(&mut all.asks), all.is_gone);
        all.is_gone = false;
        self.changed.notify_all();
        drop(all);
        let asks = asks.into_iter().filter_map(|ask| match ask {
            // Nobody would ever see it.
            Ask::Preview { .. } if is_gone => None,
            Ask::Preview { number, text } => {
                let looks = reading.read(&text);
                Some(Event::Preview {
                    number,
                    looks,
                    came,
                })
            }
            ask => Some(Event::Asked(ask)),
        });
        let events = guest.map(Event::Came).into_iter().chain(asks);
        let events = events.chain(is_gone.then_some(Event::Gone)).collect();
        self.all.lock().unwrap().events = events;
        CHANGED.set();
    }
}

impl Reading {
    fn read(&self, text: &str) -> std::result::Result<Box<Looks>, Mistake> {
        let read = || parse(text, &self.folder, &self.said.given());
        // Anybody may send anything, and this thread has to go on.
        let read = catch_unwind(AssertUnwindSafe(read));
        let read = read.unwrap_or_else(|_| Err((0, "this cannot be read".into())));
        read.map(Box::new)
            .map_err(|wrong| Mistake::of(text, &wrong))
    }
}

/// Only for programs of this user, on this computer. The name is had by nobody else as long as this is there.
fn open(name: &str) -> Result<Wire> {
    let user = user()?;
    let rights = HSTRING::from(format!("O:{user}D:P(A;;GRGW;;;{user})"));
    let mut last = Error::empty();
    for _ in 0..TRIES {
        match create(&HSTRING::from(path(name)), &rights) {
            Ok(pipe) => return Wire::new(pipe),
            Err(e) => last = e,
        }
        std::thread::sleep(AGAIN);
    }
    Err(last.into())
}

fn create(path: &HSTRING, rights: &HSTRING) -> windows::core::Result<OwnedHandle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // Room for what is sent while nobody listens, on each side.
    const ROOM: u32 = LONGEST as u32 / 16;
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(rights, 1, &mut descriptor, None)?;
        let rights = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            path,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            ROOM,
            ROOM,
            0,
            Some(&rights),
        );
        let error = Error::from_thread();
        LocalFree(Some(HLOCAL(descriptor.0)));
        if pipe.is_invalid() {
            return Err(error);
        }
        Ok(OwnedHandle::from_raw_handle(pipe.0))
    }
}

/// One panel after the other. Always with the same pipe, so that nobody can take the name in between.
fn listen(wire: &Wire, mail: &Mail) -> Result<()> {
    loop {
        wire.wait()?;
        // Whatever goes wrong is over with this panel.
        let _ = attend(wire, mail);
        wire.renew()?;
    }
}

fn attend(wire: &Wire, mail: &Mail) -> Result<()> {
    let process = wire.process()?;
    wire.send(&hello())?;
    if version(&wire.receive(Some(PATIENCE))?) != Some(VERSION) {
        // It has to read ours before it is sent away.
        let _ = wire.receive(Some(PATIENCE));
        return Ok(());
    }
    let (reports, to_tell) = sync_channel(MOST_WAITING);
    mail.come(Guest { process, reports });
    std::thread::scope(|all| {
        all.spawn(|| tell(wire, to_tell));
        while let Ok(message) = wire.receive(None)
            && let Some(ask) = Ask::decode(&message)
        {
            mail.put(ask);
        }
        mail.go();
        wire.cut();
        // The other thread ends when the main loop has let go of the guest.
    });
    Ok(())
}

/// Until the main loop has nothing more to do with this panel, or that does not listen.
fn tell(wire: &Wire, reports: Receiver<Report>) {
    for report in reports {
        if wire.send(&report.encode()).is_err() {
            break;
        }
    }
    wire.cut();
}

#[cfg(test)]
mod tests {
    use super::*;
    use redrawn_config::pipe::{Client, Failed, LONGEST_TEXT, Reports, Status};
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::time::Instant;

    /// Nobody else has a pipe of this name.
    fn name(test: &str) -> String {
        format!("redrawn-test-{}-{test}", std::process::id())
    }

    fn pipe(name: &str) -> Pipe {
        let (folder, said) = (PathBuf::new(), Said::default());
        Pipe::new(name.into(), Reading { folder, said })
    }

    /// Asks again until there is something, for five seconds at most.
    fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(found) = check() {
                return found;
            }
            assert!(Instant::now() < end, "it never came");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn connect(name: &str) -> (Client, Reports) {
        wait_for(|| Client::connect_to(name).ok())
    }

    /// The next event, taken as the main loop does.
    fn next(pipe: &Pipe) -> Event {
        let mut events = wait_for(|| Some(pipe.take()).filter(|all| !all.is_empty()));
        assert_eq!(events.len(), 1);
        events.remove(0)
    }

    fn guest(pipe: &Pipe) -> Guest {
        match next(pipe) {
            Event::Came(guest) => guest,
            _ => panic!("something came before the guest"),
        }
    }

    /// Without any of the rules that a good panel keeps.
    fn raw(name: &str) -> File {
        wait_for(|| {
            let mut how = OpenOptions::new();
            how.read(true).write(true).open(path(name)).ok()
        })
    }

    /// Whether it is sent away, while the main loop goes on.
    fn is_cut(pipe: &Pipe, mut file: File) -> bool {
        let (ended, end) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = file.read_to_end(&mut vec![]);
            let _ = ended.send(());
        });
        let start = Instant::now();
        while start.elapsed() < PATIENCE * 5 {
            pipe.take();
            if end.recv_timeout(Duration::from_millis(5)).is_ok() {
                return true;
            }
        }
        false
    }

    fn framed(message: &[u8]) -> Vec<u8> {
        [&(message.len() as u32).to_le_bytes(), message].concat()
    }

    #[test]
    fn both_sides_hear_each_other_until_one_is_gone() {
        let name = name("both");
        let pipe = pipe(&name);
        for _ in 0..3 {
            let (client, mut reports) = connect(&name);
            let guest = guest(&pipe);
            assert_eq!(guest.process, std::process::id());
            let status = Report::Status(Status::default());
            assert!(guest.tell(status.clone()));
            assert_eq!(reports.next(), Some(status));
            assert!(client.ask(Ask::On(false)));
            assert!(matches!(next(&pipe), Event::Asked(Ask::On(false))));
            // One at a time.
            assert!(matches!(Client::connect_to(&name), Err(Failed::Busy)));
            drop(client);
            assert_eq!(reports.next(), None);
            assert!(matches!(next(&pipe), Event::Gone));
        }
        // When redrawn lets go of it, as at its end.
        let (client, mut reports) = connect(&name);
        drop(guest(&pipe));
        assert_eq!(reports.next(), None);
        assert!(!client.ask(Ask::List));
        assert!(matches!(next(&pipe), Event::Gone));
        assert!(matches!(
            Client::connect_to("redrawn-none"),
            Err(Failed::Absent)
        ));
    }

    #[test]
    fn only_the_last_of_many_previews_is_read() {
        let name = name("many");
        let pipe = pipe(&name);
        let (client, _reports) = connect(&name);
        let _guest = guest(&pipe);
        // As long as one that somebody has written, which takes longer to read.
        let rule = "\n[[rule]]\nmatch.exe = 'a.exe'\nradius = 3 # All that this one says.";
        let rest = include_str!("../../../docs/examples/config.toml").to_string() + &rule.repeat(8);
        for number in 1..=500 {
            let text = format!("{rest}\n[[rule]]\nmatch = 'true'\nradius = {}", number % 40);
            assert!(client.ask(Ask::Preview { number, text }));
        }
        assert!(client.ask(Ask::List));
        // All of it has come before the main loop looks for the first time.
        wait_for(|| {
            let all = pipe.0.all.lock().unwrap();
            let is_read = |e: &Event| matches!(e, Event::Asked(Ask::List));
            (all.asks.contains(&Ask::List) || all.events.iter().any(is_read)).then_some(())
        });
        let mut seen = vec![];
        let mut lists = false;
        while !lists {
            let events = wait_for(|| Some(pipe.take()).filter(|all| !all.is_empty()));
            let previews = events.iter().filter_map(|event| match event {
                Event::Preview { number, looks, .. } => {
                    assert!(looks.is_ok());
                    Some(*number)
                }
                _ => None,
            });
            let previews: Vec<_> = previews.collect();
            assert!(previews.len() <= 1, "{previews:?} in one frame");
            seen.extend(previews);
            lists = events.iter().any(|e| matches!(e, Event::Asked(Ask::List)));
        }
        // One may have been read before the others came.
        assert!(seen.len() <= 2, "{seen:?}");
        assert_eq!(seen.last(), Some(&500));
    }

    #[test]
    fn a_wrong_preview_is_answered_with_its_place() {
        let name = name("wrong");
        let pipe = pipe(&name);
        let (client, _reports) = connect(&name);
        let _guest = guest(&pipe);
        let text = "[look]\nradius = 'ö'".to_string();
        assert!(client.ask(Ask::Preview { number: 7, text }));
        match next(&pipe) {
            Event::Preview { number, looks, .. } => {
                let mistake = looks.unwrap_err();
                assert_eq!((number, mistake.at), (7, Some((2, 16))), "{mistake:?}");
            }
            _ => panic!("no preview"),
        }
        let text = "a".repeat(LONGEST_TEXT + 1);
        assert!(!client.ask(Ask::Preview { number: 8, text }));
    }

    #[test]
    fn whoever_talks_nonsense_or_not_enough_is_sent_away() {
        let name = name("nonsense");
        let pipe = pipe(&name);
        let hello = framed(&hello());
        let long = framed(&[9; 5]);
        for (what, said) in [
            ("no redrawn", framed(b"hello there")),
            ("another version", framed(b"redrawn\x63\0\0\0")),
            ("much too long", vec![255; 100]),
            ("nothing", vec![]),
            ("half a message", hello[..6].to_vec()),
            ("nonsense", [&hello[..], &long].concat()),
            ("too long", [&hello[..], &[0, 0, 0, 99]].concat()),
            ("half of another", [&hello[..], &long[..6]].concat()),
        ] {
            println!("{what}");
            let mut file = raw(&name);
            file.write_all(&said).unwrap();
            assert!(is_cut(&pipe, file), "{what}");
        }
        // Nothing of this has done any harm.
        wait_for(|| {
            pipe.take();
            Client::connect_to(&name).ok()
        });
    }

    #[test]
    fn whoever_never_listens_holds_nobody_up() {
        let name = name("deaf");
        let pipe = pipe(&name);
        let mut file = raw(&name);
        file.write_all(&framed(&hello())).unwrap();
        let guest = guest(&pipe);
        let what = "a".repeat(LONGEST / 2);
        let report = Report::Previewed {
            number: 1,
            mistake: Some(Mistake { at: None, what }),
        };
        let told = (0..1000).take_while(|_| guest.tell(report.clone())).count();
        assert!(told <= MOST_WAITING + 1, "{told}");
        // It is sent away although redrawn still has it.
        wait_for(|| match pipe.take().first() {
            Some(Event::Gone) => Some(()),
            _ => None,
        });
        drop(guest);
        connect(&name);
    }

    #[test]
    fn whoever_never_stops_waits_for_the_main_loop() {
        let name = name("endless");
        let pipe = pipe(&name);
        let mut file = raw(&name);
        file.write_all(&framed(&hello())).unwrap();
        let _guest = guest(&pipe);
        let sender = std::thread::spawn(move || {
            let message = framed(&Ask::List.encode());
            (0..3_000)
                .take_while(|_| file.write_all(&message).is_ok())
                .count()
        });
        std::thread::sleep(Duration::from_millis(300));
        let waiting = pipe.0.all.lock().unwrap();
        assert!(waiting.asks.len() <= MOST_WAITING && waiting.events.len() <= MOST_WAITING);
        drop(waiting);
        let mut heard = 0;
        while heard < 3_000 {
            let events = wait_for(|| Some(pipe.take()).filter(|all| !all.is_empty()));
            assert!(events.len() <= MOST_WAITING + 1);
            heard += events.len();
        }
        assert_eq!(sender.join().unwrap(), 3_000);
    }

    #[test]
    fn nobody_else_gets_the_name() {
        let name = name("name");
        let pipe = pipe(&name);
        let (_client, _reports) = connect(&name);
        let rights = HSTRING::from("D:P(A;;GRGW;;;WD)");
        assert!(create(&HSTRING::from(path(&name)), &rights).is_err());
        let _guest = guest(&pipe);
    }

    /// Or a panel would say something to whoever has taken the name.
    #[test]
    fn a_pipe_belongs_to_nobody_but_the_user() {
        let wire = open(&name("owner")).unwrap();
        assert!(wire.is_ours().unwrap());
        // Windows itself, and everybody.
        for other in ["S-1-5-18", "S-1-1-0"] {
            assert!(!wire.belongs_to(other).unwrap());
        }
    }
}
