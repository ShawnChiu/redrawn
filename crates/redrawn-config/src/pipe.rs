//! What redrawn and its panel say to each other, over a named pipe. Each message is its length, as four bytes, and then so
//! many bytes: one for the kind, and what belongs to it. Numbers begin with their lowest byte, and a text or a list with
//! how long it is. The first message from both sides is `hello`, which stays as it is in all versions.
mod client;
mod wire;

use crate::look::Act;
use crate::settings::{Given, Wrong};
pub use client::{Client, Failed, Reports};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;
pub use wire::{Wire, name, path, user};

/// To be raised with every change of what is said here. Only the same versions talk to each other.
pub const VERSION: u32 = 2;
/// In bytes. No message is longer, and none with settings either.
pub const LONGEST: usize = 1 << 20;
pub const LONGEST_TEXT: usize = 256 << 10;
/// So many windows are told of at most, the ones in front. With the longest names and titles they still fit into a message.
pub const MOST_WINDOWS: usize = 256;
/// So many messages may wait on either side.
pub const MOST_WAITING: usize = 64;
/// Whoever takes longer to say or to hear something that has begun is cut off.
pub const PATIENCE: Duration = Duration::from_secs(2);

const HELLO: &[u8] = b"redrawn";

/// What the panel wants.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Draw by these settings, a whole file. Until the panel is gone, or the file is changed after that.
    Preview {
        number: u32,
        text: String,
    },
    /// Go on or pause, as with the hot key. It stays so without the panel.
    On(bool),
    /// Pause until this is taken back, or the panel is gone.
    Hold(bool),
    Quit,
    /// Which windows are there?
    List,
    /// Show how a window does that.
    Play {
        window: i64,
        act: Act,
    },
}

/// What redrawn tells.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// The first one, and again with every change.
    Status(Status),
    /// Whether a preview is seen now. If there is a mistake, everything has stayed as it was. There is none of this for one
    /// that a newer one has overtaken.
    Previewed {
        number: u32,
        mistake: Option<Mistake>,
    },
    /// From front to back.
    Windows(Vec<Listed>),
    /// Whether that is to be seen. Not without the window or an animation, and not during a pause.
    Played { window: i64, act: Act, begins: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub on: bool,
    /// The settings, even if there is no such file yet. None if redrawn is not to read any.
    pub file: Option<String>,
    /// What is wrong in that.
    pub mistake: Option<Mistake>,
    pub said: Said,
    /// The file name of the program that keeps redrawn from drawing, in small letters. Empty if the name is not known, and
    /// None if nothing is in the way.
    pub blocked: Option<String>,
}

/// `Given` for as long as one likes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub plain: bool,
    pub no_xray: bool,
    pub shaders: Vec<(Option<String>, PathBuf)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// In which line, from 1 on, and at which byte of the text. None if it is about the whole file.
    pub at: Option<(u32, u32)>,
    pub what: String,
}

/// A window of a program that redrawn draws, or would without a pause.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub window: i64,
    /// In small letters.
    pub exe: String,
    pub title: String,
    pub dark: bool,
    pub focused: bool,
    /// The left, top, right and bottom side in pixels, without borders that nobody sees.
    pub place: [i32; 4],
}

impl Said {
    pub fn of(given: &Given) -> Self {
        Self {
            plain: given.plain,
            no_xray: given.no_xray,
            shaders: given.shaders.to_vec(),
        }
    }

    pub fn given(&self) -> Given<'_> {
        Given {
            plain: self.plain,
            no_xray: self.no_xray,
            shaders: &self.shaders,
        }
    }
}

impl Mistake {
    pub fn of(text: &str, (at, what): &Wrong) -> Self {
        let before = text.bytes().take(*at);
        let line = before.filter(|b| *b == b'\n').count() + 1;
        Self {
            at: Some((line as u32, *at as u32)),
            what: what.clone(),
        }
    }
}

/// Puts it with those that wait. A preview takes the place of one that still does, so that whatever was asked after that one
/// goes by the newest. False if there are too many.
pub fn add(waiting: &mut VecDeque<Ask>, new: Ask) -> bool {
    let is_preview = |ask: &Ask| matches!(ask, Ask::Preview { .. });
    let mut all = waiting.iter_mut();
    if let Some(old) = all.find(|old| is_preview(old) && is_preview(&new)) {
        *old = new;
        return true;
    }
    let has_room = waiting.len() < MOST_WAITING;
    if has_room {
        waiting.push_back(new);
    }
    has_room
}

pub fn hello() -> Vec<u8> {
    [HELLO, &VERSION.to_le_bytes()].concat()
}

/// None if that is no `hello`.
pub fn version(hello: &[u8]) -> Option<u32> {
    let number = hello.strip_prefix(HELLO)?;
    Some(u32::from_le_bytes(number.try_into().ok()?))
}

impl Ask {
    pub fn encode(&self) -> Vec<u8> {
        let mut to = Writer::default();
        match self {
            Self::Preview { number, text } => to.kind(0).number(*number).text(text),
            Self::On(on) => to.kind(1).flag(*on),
            Self::Hold(on) => to.kind(2).flag(*on),
            Self::Quit => to.kind(3),
            Self::List => to.kind(4),
            Self::Play { window, act } => to.kind(5).handle(*window).act(*act),
        };
        to.0
    }

    /// None if it makes no sense.
    pub fn decode(message: &[u8]) -> Option<Self> {
        let mut from = Reader(message);
        let ask = match from.byte()? {
            0 => Self::Preview {
                number: from.number()?,
                text: from.text().filter(|text| text.len() <= LONGEST_TEXT)?,
            },
            1 => Self::On(from.flag()?),
            2 => Self::Hold(from.flag()?),
            3 => Self::Quit,
            4 => Self::List,
            5 => Self::Play {
                window: from.handle()?,
                act: from.act()?,
            },
            _ => return None,
        };
        from.0.is_empty().then_some(ask)
    }
}

impl Report {
    pub fn encode(&self) -> Vec<u8> {
        let mut to = Writer::default();
        match self {
            Self::Status(status) => {
                let Status {
                    on,
                    file,
                    mistake,
                    said,
                    blocked,
                } = status;
                to.kind(0).flag(*on);
                let text = |to: &mut Writer, text: &String| {
                    to.text(text);
                };
                to.maybe(file.as_ref(), text);
                to.maybe(mistake.as_ref(), Writer::mistake);
                to.flag(said.plain).flag(said.no_xray);
                to.list(&said.shaders, |to, (program, file)| {
                    to.maybe(program.as_ref(), text);
                    to.text(&file.to_string_lossy());
                });
                to.maybe(blocked.as_ref(), text)
            }
            Self::Previewed { number, mistake } => {
                to.kind(1).number(*number);
                to.maybe(mistake.as_ref(), Writer::mistake)
            }
            Self::Windows(windows) => to.kind(2).list(windows, |to, one| {
                to.handle(one.window).text(&one.exe).text(&one.title);
                to.flag(one.dark).flag(one.focused);
                for side in one.place {
                    to.number(side as u32);
                }
            }),
            Self::Played {
                window,
                act,
                begins,
            } => to.kind(3).handle(*window).act(*act).flag(*begins),
        };
        to.0
    }

    pub fn decode(message: &[u8]) -> Option<Self> {
        let mut from = Reader(message);
        let report = match from.byte()? {
            0 => Self::Status(Status {
                on: from.flag()?,
                file: from.maybe(Reader::text)?,
                mistake: from.maybe(Reader::mistake)?,
                said: Said {
                    plain: from.flag()?,
                    no_xray: from.flag()?,
                    shaders: from.list(|from| {
                        let program = from.maybe(Reader::text)?;
                        Some((program, from.text()?.into()))
                    })?,
                },
                blocked: from.maybe(Reader::text)?,
            }),
            1 => Self::Previewed {
                number: from.number()?,
                mistake: from.maybe(Reader::mistake)?,
            },
            2 => Self::Windows(from.list(|from| {
                Some(Listed {
                    window: from.handle()?,
                    exe: from.text()?,
                    title: from.text()?,
                    dark: from.flag()?,
                    focused: from.flag()?,
                    place: [
                        from.number()? as i32,
                        from.number()? as i32,
                        from.number()? as i32,
                        from.number()? as i32,
                    ],
                })
            })?),
            3 => Self::Played {
                window: from.handle()?,
                act: from.act()?,
                begins: from.flag()?,
            },
            _ => return None,
        };
        from.0.is_empty().then_some(report)
    }
}

const ACTS: [Act; 4] = [Act::Open, Act::Close, Act::Move, Act::Resize];

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn kind(&mut self, kind: u8) -> &mut Self {
        self.0.push(kind);
        self
    }

    fn flag(&mut self, on: bool) -> &mut Self {
        self.kind(on as u8)
    }

    fn number(&mut self, number: u32) -> &mut Self {
        self.0.extend(number.to_le_bytes());
        self
    }

    fn handle(&mut self, window: i64) -> &mut Self {
        self.0.extend(window.to_le_bytes());
        self
    }

    fn act(&mut self, act: Act) -> &mut Self {
        self.kind(act as u8)
    }

    fn text(&mut self, text: &str) -> &mut Self {
        self.number(text.len() as u32);
        self.0.extend(text.as_bytes());
        self
    }

    fn list<T>(&mut self, all: &[T], each: impl Fn(&mut Self, &T)) -> &mut Self {
        self.number(all.len() as u32);
        all.iter().for_each(|one| each(self, one));
        self
    }

    fn maybe<T>(&mut self, value: Option<T>, put: impl FnOnce(&mut Self, T)) -> &mut Self {
        self.flag(value.is_some());
        if let Some(value) = value {
            put(self, value);
        }
        self
    }

    fn mistake(&mut self, mistake: &Mistake) {
        let place = |to: &mut Self, (line, byte): (u32, u32)| {
            to.number(line).number(byte);
        };
        self.maybe(mistake.at, place).text(&mistake.what);
    }
}

/// Of what is left of a message. None where there is less than there has to be, or something else.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }

    fn byte(&mut self) -> Option<u8> {
        self.bytes().map(|[byte]| byte)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn handle(&mut self) -> Option<i64> {
        self.bytes().map(i64::from_le_bytes)
    }

    fn act(&mut self) -> Option<Act> {
        ACTS.get(self.byte()? as usize).copied()
    }

    fn text(&mut self) -> Option<String> {
        let length = self.number()? as usize;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(str::from_utf8(text).ok()?.into())
    }

    /// Takes no room before there is something to put there: the number may be a lie.
    fn list<T>(&mut self, each: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let length = self.number()?;
        (0..length).map(|_| each(self)).collect()
    }

    fn maybe<T>(&mut self, read: impl Fn(&mut Self) -> Option<T>) -> Option<Option<T>> {
        match self.flag()? {
            true => read(self).map(Some),
            false => Some(None),
        }
    }

    fn mistake(&mut self) -> Option<Mistake> {
        let place = |from: &mut Self| Some((from.number()?, from.number()?));
        Some(Mistake {
            at: self.maybe(place)?,
            what: self.text()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(number: u32) -> Ask {
        let text = format!("[look]\nradius = {number} # ö");
        Ask::Preview { number, text }
    }

    fn asks() -> Vec<Ask> {
        let plays = ACTS.map(|act| Ask::Play { window: -7, act });
        let others = [
            preview(3),
            Ask::On(true),
            Ask::Hold(false),
            Ask::Quit,
            Ask::List,
        ];
        others.into_iter().chain(plays).collect()
    }

    fn reports() -> Vec<Report> {
        let mistake = |at| Mistake {
            at,
            what: "nö".into(),
        };
        let window = Listed {
            window: i64::MAX,
            exe: "a.exe".into(),
            title: "視窗".into(),
            dark: true,
            focused: false,
            place: [-5, 0, 7, i32::MAX],
        };
        vec![
            Report::Status(Status::default()),
            Report::Status(Status {
                on: true,
                file: Some("C:/設定/config.toml".into()),
                mistake: Some(mistake(Some((3, 70)))),
                said: Said {
                    plain: true,
                    no_xray: true,
                    shaders: vec![
                        (None, "a.hlsl".into()),
                        (Some("b.exe".into()), "c.hlsl".into()),
                    ],
                },
                blocked: Some("程式.exe".into()),
            }),
            Report::Previewed {
                number: u32::MAX,
                mistake: Some(mistake(None)),
            },
            Report::Windows(vec![]),
            Report::Windows(vec![window.clone(), window]),
            Report::Played {
                window: 8,
                act: Act::Close,
                begins: true,
            },
        ]
    }

    #[test]
    fn everything_that_is_said_is_understood() {
        for ask in asks() {
            assert_eq!(Ask::decode(&ask.encode()), Some(ask));
        }
        for report in reports() {
            assert_eq!(Report::decode(&report.encode()), Some(report));
        }
        assert_eq!(version(&hello()), Some(VERSION));
    }

    #[test]
    fn nonsense_is_not_understood_and_does_no_harm() {
        // Too short, too long, or with any byte another one. Whatever comes of the last, nothing breaks.
        fn check<T: PartialEq + std::fmt::Debug>(message: Vec<u8>, read: fn(&[u8]) -> Option<T>) {
            for length in 0..message.len() {
                assert_eq!(read(&message[..length]), None);
            }
            assert_eq!(read(&[&message[..], &[0]].concat()), None);
            for i in 0..message.len() {
                for byte in [0, 1, 2, 127, 255] {
                    let mut other = message.clone();
                    other[i] = byte;
                    read(&other);
                }
            }
        }
        asks().iter().for_each(|a| check(a.encode(), Ask::decode));
        reports()
            .iter()
            .for_each(|r| check(r.encode(), Report::decode));
        // A list of four billion windows, a text that is none, and one that is longer than its message.
        assert_eq!(Report::decode(&[2, 255, 255, 255, 255]), None);
        assert_eq!(Ask::decode(&[0, 1, 0, 0, 0, 1, 0, 0, 0, 0xff]), None);
        assert_eq!(Ask::decode(&[0, 1, 0, 0, 0, 9, 0, 0, 0, b'a']), None);
        for other in [&b""[..], b"redrawn", b"redrawn12345", b"another1234"] {
            assert_eq!(version(other), None);
        }
    }

    #[test]
    fn a_text_has_a_limit() {
        let of = |length| Ask::Preview {
            number: 1,
            text: "a".repeat(length),
        };
        let most = of(LONGEST_TEXT);
        assert!(most.encode().len() <= LONGEST);
        assert_eq!(Ask::decode(&most.encode()), Some(most));
        assert_eq!(Ask::decode(&of(LONGEST_TEXT + 1).encode()), None);
    }

    #[test]
    fn the_most_windows_fit_into_a_message() {
        // Windows gives 1023 characters of a title, and 255 are the most that a file can have in its name.
        let window = Listed {
            window: 1,
            exe: "視".repeat(255),
            title: "視".repeat(1023),
            dark: false,
            focused: false,
            place: [0; 4],
        };
        let all = Report::Windows(vec![window; MOST_WINDOWS]);
        assert!(all.encode().len() <= LONGEST);
    }

    #[test]
    fn only_the_last_preview_counts() {
        let play = Ask::Play {
            window: 1,
            act: Act::Open,
        };
        let mut waiting = VecDeque::new();
        for ask in [Ask::On(true), preview(1), play.clone(), preview(2)] {
            assert!(add(&mut waiting, ask));
        }
        // What was to be played after the first one goes by the last one.
        assert_eq!(waiting, [Ask::On(true), preview(2), play]);
        while waiting.len() < MOST_WAITING {
            assert!(add(&mut waiting, Ask::List));
        }
        assert!(!add(&mut waiting, Ask::List));
        assert!(add(&mut waiting, preview(3)));
        assert_eq!((waiting.len(), &waiting[1]), (MOST_WAITING, &preview(3)));
    }

    #[test]
    fn a_mistake_is_in_the_line_of_its_byte() {
        let text = "[look]\nradius = 'ö'\nborder = x";
        let wrong = |at: usize| (at, "no".to_string());
        for (at, line) in [(0, 1), (6, 1), (7, 2), (text.len() - 1, 3)] {
            let mistake = Mistake::of(text, &wrong(at));
            assert_eq!(mistake.at, Some((line, at as u32)));
        }
    }
}
