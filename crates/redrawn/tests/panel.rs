//! Checks what the settings panel can ask of the program, on cloaked windows. Either this process is the panel, or one that
//! it starts, to be ended in the middle of something.
mod support;

use redrawn_config::look::Act;
use redrawn_config::pipe::*;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use support::ideal::*;
use support::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// A pipe that nobody else has, not the user's own redrawn either.
fn pipe_name() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Relaxed);
    format!("redrawn-test-{}-{count}", std::process::id())
}

/// This process as the panel.
struct Panel {
    client: Client,
    reports: Receiver<Report>,
    status: Status,
}

impl Panel {
    fn new(name: &str) -> Self {
        let connect = || Client::connect_to(name).map_err(|e| format!("{e:?}"));
        let (client, reports) = wait_for(connect);
        let (tell, heard) = channel();
        std::thread::spawn(move || reports.for_each(|report| drop(tell.send(report))));
        let mut new = Self {
            client,
            reports: heard,
            status: Status::default(),
        };
        new.status = new.status();
        new
    }

    fn ask(&self, ask: Ask) {
        assert!(self.client.ask(ask));
    }

    /// The next thing that is told.
    fn next(&self) -> Report {
        wait_for(|| self.reports.try_recv().map_err(|e| e.to_string()))
    }

    fn status(&self) -> Status {
        match self.next() {
            Report::Status(status) => status,
            other => panic!("{other:?}"),
        }
    }

    /// Shows settings, and says what is wrong with them.
    fn preview(&self, number: u32, text: &str) -> Option<Mistake> {
        let text = text.into();
        self.ask(Ask::Preview { number, text });
        match self.next() {
            Report::Previewed { number: n, mistake } if n == number => mistake,
            other => panic!("{other:?}"),
        }
    }

    fn list(&self) -> Vec<Listed> {
        self.ask(Ask::List);
        match self.next() {
            Report::Windows(windows) => windows,
            other => panic!("{other:?}"),
        }
    }

    fn play(&self, window: &TestWindow, act: Act) -> bool {
        let window = window.hwnd.0 as i64;
        self.ask(Ask::Play { window, act });
        match self.next() {
            Report::Played {
                window: w,
                act: a,
                begins,
            } if (w, a) == (window, act) => begins,
            other => panic!("{other:?}"),
        }
    }
}

/// Another process as the panel.
struct Other(Child);

impl Other {
    /// It asks for a preview of this text, or else to be held. Without a name it only has a window.
    fn start(name: &str, preview: Option<&str>) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["other_panel", "--exact"]);
        command.env("REDRAWN_PIPE", name);
        if let Some(text) = preview {
            command.env("REDRAWN_PREVIEW", text);
        }
        Self(command.creation_flags(CREATE_NO_WINDOW.0).spawn().unwrap())
    }

    /// Its window, which stands for that of the panel.
    fn window(&self) -> HWND {
        wait_for(|| {
            let all = windows_of(self.0.id());
            let own = all.into_iter().find(|&h| has_test_class(h));
            own.ok_or("the other panel has no window".into())
        })
    }

    fn kill(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn has_test_class(hwnd: HWND) -> bool {
    let mut name = [0; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..length as usize]) == "RedrawnTest"
}

/// With REDRAWN_PIPE set, this process is such a panel, until it is ended.
#[test]
fn other_panel() {
    let Ok(name) = std::env::var("REDRAWN_PIPE") else {
        return;
    };
    let _alone = alone();
    // The panel is topmost unless the user has it otherwise.
    let ex = if name.is_empty() {
        WINDOW_EX_STYLE(0)
    } else {
        WS_EX_TOPMOST
    };
    let _window = TestWindow::with(BLUE, (0, 0, 50, 50), WS_POPUP, ex);
    let panel = (!name.is_empty()).then(|| Panel::new(&name));
    match (&panel, std::env::var("REDRAWN_PREVIEW")) {
        (Some(panel), Ok(text)) => assert_eq!(panel.preview(1, &text), None),
        (Some(panel), Err(_)) => panel.ask(Ask::Hold(true)),
        (None, _) => {}
    }
    pump(Duration::from_secs(60));
}

const BLUE_OUT: Rgb = (0, 0, 255);
const GREEN_OUT: Rgb = (0, 255, 0);

/// Square corners, and a wide border of one colour.
fn look(color: Rgb) -> (String, Numbers) {
    let (r, g, b) = color;
    let text = format!(
        "[look]\nradius = 0\nborder = 4\nborder_color = '#{r:02x}{g:02x}{b:02x}'\ntransition = 'none'\n"
    );
    let numbers = Numbers {
        radius: 0.0,
        border: 4.0,
        colors: Some([(color, 255); 2]),
        ..BUILT_IN
    };
    (text, numbers)
}

fn expect(camera: &mut Camera, numbers: &Numbers) {
    let ideal = Ideal::with(numbers, RED, SIZE, (false, true));
    expect_look(camera, &ideal, AT, WAYS[0].1);
}

/// One that looks as if it had the focus.
fn window() -> TestWindow {
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    window
}

fn with_pipe(name: &str, config: &Config) -> Program {
    Program::with_looks(&["--config", config.path(), "--pipe", name])
}

/// On the clock that pictures go by.
fn clock() -> Duration {
    let (mut now, mut a_second) = (0, 1);
    unsafe {
        QueryPerformanceCounter(&mut now).unwrap();
        QueryPerformanceFrequency(&mut a_second).unwrap();
    }
    Duration::from_secs_f64(now as f64 / a_second as f64)
}

#[test]
fn a_preview_is_seen_at_once_and_never_nothing() {
    let _alone = alone();
    let _window = window();
    let [(blue, blue_look), (green, _)] = [BLUE_OUT, GREEN_OUT].map(look);
    let config = Config::new(&blue);
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    expect(&mut camera, &blue_look);
    let panel = Panel::new(&name);
    let mut late = vec![];
    for number in 0..10 {
        let (text, new) = match number % 2 {
            0 => (&green, GREEN_OUT),
            _ => (&blue, BLUE_OUT),
        };
        pump(Duration::from_millis(150));
        camera.look();
        let mut asked = None;
        let mut times = vec![];
        let end = Instant::now() + Duration::from_millis(200);
        while Instant::now() < end {
            if asked.is_none() {
                asked = Some(clock());
                let text = text.clone();
                panel.ask(Ask::Preview { number, text });
            }
            let is_new = camera.next().is_some();
            if is_new {
                let time = camera.time;
                let seen = camera.look().unwrap();
                let border = seen.at(AT.0 + 1, AT.1 + SIZE.1 / 2);
                let middle = seen.at(AT.0 + SIZE.0 / 2, AT.1 + SIZE.1 / 2);
                // Always the window, and one of both looks.
                assert_eq!(middle, RED);
                assert!([BLUE_OUT, GREEN_OUT].contains(&border), "{border:?}");
                times.extend((border == new).then_some(time));
            }
            pump(Duration::from_millis(!is_new as u64));
        }
        let first = times.first().expect("it was never seen");
        late.push((*first - asked.unwrap()).as_secs_f32() * refresh_rate() as f32);
        let mistake = None;
        assert_eq!(panel.next(), Report::Previewed { number, mistake });
    }
    println!("seen after so many frames: {late:.1?}");
    late.sort_by(f32::total_cmp);
    assert!(
        late[late.len() / 2] <= 3.0 && late[late.len() - 1] <= 6.0,
        "{late:?}"
    );
    drop(panel);
    expect(&mut camera, &blue_look);
    says_nothing(program);
}

#[test]
fn a_wrong_preview_changes_nothing_and_is_answered() {
    let _alone = alone();
    let _window = window();
    let (blue, blue_look) = look(BLUE_OUT);
    let config = Config::new(&blue);
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    expect(&mut camera, &blue_look);
    let panel = Panel::new(&name);
    for (text, at) in [
        ("[look]\nradius = 'a'", (2, 16)),
        ("[look]\n\nno = 1", (3, 8)),
    ] {
        camera.look();
        let mistake = panel.preview(1, text).expect("a mistake");
        println!("{mistake:?}");
        assert_eq!(mistake.at, Some(at));
        assert!(camera.film(Duration::from_millis(150)).is_empty());
    }
    expect(&mut camera, &blue_look);
    says_nothing(program);
}

#[test]
fn the_file_wins_when_it_is_saved_later() {
    let _alone = alone();
    let _window = window();
    let [(blue, blue_look), (green, green_look)] = [BLUE_OUT, GREEN_OUT].map(look);
    let config = Config::new(&blue);
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    let panel = Panel::new(&name);
    let file = panel.status.file.clone().unwrap();
    assert!(
        file.ends_with(&format!("{}.toml", std::process::id())),
        "{file}"
    );
    assert_eq!((panel.status.on, &panel.status.mistake), (true, &None));
    assert!(!panel.status.said.plain && !panel.status.said.no_xray);
    // Saved with the preview still there, and something else than that.
    let red = green.replace("00ff00", "ff0000");
    assert_eq!(panel.preview(1, &red), None);
    config.write(&green);
    expect(&mut camera, &green_look);
    // Then a preview is newer again.
    assert_eq!(panel.preview(2, &blue), None);
    expect(&mut camera, &blue_look);
    // With a mistake it does not win, but is told, and also when that is gone.
    config.write("[look]\nradius = 'a'");
    assert_eq!(panel.status().mistake.unwrap().at, Some((2, 16)));
    expect(&mut camera, &blue_look);
    config.write(&green);
    assert_eq!(panel.status().mistake, None);
    expect(&mut camera, &green_look);
    // Also during a pause.
    panel.ask(Ask::On(false));
    assert!(!panel.status().on);
    config.write("no");
    assert_eq!(panel.status().mistake.unwrap().at.unwrap().0, 1);
}

#[test]
fn without_the_panel_all_is_as_the_file_says() {
    let _alone = alone();
    let _window = window();
    let [(blue, blue_look), (green, green_look)] = [BLUE_OUT, GREEN_OUT].map(look);
    let config = Config::new(&blue);
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    for _ in 0..3 {
        let other = Other::start(&name, Some(&green));
        expect(&mut camera, &green_look);
        camera.look();
        let asked = clock();
        other.kill();
        let film = camera.film(Duration::from_millis(300));
        assert!(!film.is_empty());
        println!(
            "{:?} after it was ended, at the latest",
            camera.time.saturating_sub(asked)
        );
        expect(&mut camera, &blue_look);
    }
    says_nothing(program);
}

#[test]
fn a_pause_that_is_held_ends_with_the_panel() {
    let _alone = alone();
    let _window = window();
    let config = Config::new("");
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    program.expect_shown(true);
    let panel = Panel::new(&name);
    for _ in 0..3 {
        panel.ask(Ask::Hold(true));
        program.expect_shown(false);
        panel.ask(Ask::Hold(false));
        program.expect_shown(true);
    }
    // It does not count as a pause for the switch.
    assert!(panel.reports.try_recv().is_err());
    // The hot key does, in between as well.
    panel.ask(Ask::Hold(true));
    program.expect_shown(false);
    program.press_hotkey();
    assert!(!panel.status().on);
    panel.ask(Ask::Hold(false));
    pump(Duration::from_millis(300));
    assert!(!program.is_shown());
    program.press_hotkey();
    assert!(panel.status().on);
    program.expect_shown(true);
    drop(panel);
    let other = Other::start(&name, None);
    program.expect_shown(false);
    other.kill();
    program.expect_shown(true);
    says_nothing(program);
}

#[test]
fn a_pause_stays_without_the_panel() {
    let _alone = alone();
    let _window = window();
    let config = Config::new("");
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    program.expect_shown(true);
    let panel = Panel::new(&name);
    panel.ask(Ask::On(false));
    assert!(!panel.status().on);
    program.expect_shown(false);
    drop(panel);
    pump(Duration::from_millis(300));
    assert!(!program.is_shown());
    // The next one knows, and can end it. So can the hot key.
    let panel = Panel::new(&name);
    assert!(!panel.status.on);
    panel.ask(Ask::On(true));
    assert!(panel.status().on);
    program.expect_shown(true);
    panel.ask(Ask::On(false));
    assert!(!panel.status().on);
    program.press_hotkey();
    assert!(panel.status().on);
    program.expect_shown(true);
    panel.ask(Ask::Quit);
    let (code, said) = program.finish();
    assert_eq!((code, said.lines().count()), (Some(0), 1), "{said}");
}

#[test]
fn every_window_is_listed_from_front_to_back() {
    let _alone = alone();
    let there = (800, 200, 400, 300);
    let back = bare_window(GREEN, there, FRAMED, NO_STYLE);
    let front = window();
    set_look(&back, true, false);
    unsafe { SetWindowTextW(front.hwnd, w!("視窗")).unwrap() };
    // No program's window is without a frame, or never seen.
    let _others = [
        TestWindow::new(BLUE, (10, 10, 50, 50)),
        TestWindow::hidden((10, 10, 50, 50)),
    ];
    let own = std::env::current_exe().unwrap();
    let exe = own.file_name().unwrap().to_str().unwrap().to_lowercase();
    // One of them is as Windows draws it, and still there.
    let config = Config::new("[[rule]]\nmatch = 'dark'\nplain = true");
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    program.expect_shown(true);
    let panel = Panel::new(&name);
    let listed = |window: &TestWindow, title: &str, dark, (x, y, w, h): Place| Listed {
        window: window.hwnd.0 as i64,
        exe: exe.clone(),
        title: title.into(),
        dark,
        focused: !dark,
        place: [x, y, x + w, y + h],
    };
    let wanted = [
        listed(&front, "視窗", false, AT),
        listed(&back, "redrawn test", true, there),
    ];
    assert_eq!(panel.list(), wanted);
    // The same during a pause.
    panel.ask(Ask::On(false));
    panel.status();
    program.expect_shown(false);
    assert_eq!(panel.list(), wanted);
    drop(back);
    assert_eq!(panel.list(), wanted[..1]);
}

/// The window that counts as the one with the focus.
fn put_in_front(program: &Program, hwnd: HWND) {
    let front = Some(HANDLE(hwnd.0));
    unsafe { SetPropW(program.desk.hwnd, w!("RedrawnTestFront"), front).unwrap() };
}

/// As the switch of the panel does it.
fn keep_on_top(hwnd: HWND, on: bool) {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags).unwrap() };
}

#[test]
fn the_window_before_the_panel_keeps_the_look_of_the_focus() {
    let _alone = alone();
    let window = window();
    // Its title bar knows nothing of it.
    set_look(&window, false, false);
    let without = Numbers {
        radius: 0.0,
        ..BUILT_IN
    };
    let with = Numbers {
        border: 4.0,
        colors: Some([(GREEN_OUT, 255); 2]),
        inactive_colour: 1.0,
        ..without
    };
    let config = Config::new(
        "[look]\nradius = 0\ntransition = 'none'\n[[rule]]\nmatch = 'focused'\nborder = 4\nborder_color = '#00ff00'",
    );
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    let mut expect_focus = |on: bool| {
        let look = if on { &with } else { &without };
        let ideal = Ideal::with(look, RED, SIZE, (false, on));
        expect_look(&mut camera, &ideal, AT, WAYS[0].1);
    };
    expect_focus(false);
    put_in_front(&program, window.hwnd);
    expect_focus(true);
    // One of another program takes it away, unless that is the panel.
    let stranger = Other::start("", None);
    put_in_front(&program, stranger.window());
    expect_focus(false);
    put_in_front(&program, window.hwnd);
    expect_focus(true);
    let other = Other::start(
        &name,
        Some(&std::fs::read_to_string(config.path()).unwrap()),
    );
    put_in_front(&program, other.window());
    pump(Duration::from_millis(600));
    expect_focus(true);
    // Among the others it has the focus for itself.
    keep_on_top(other.window(), false);
    expect_focus(false);
    keep_on_top(other.window(), true);
    expect_focus(true);
    other.kill();
    expect_focus(false);
}

#[test]
fn a_hidden_window_before_the_panel_does_not_steal_previous_focus() {
    let _alone = alone();
    let window = window();
    set_look(&window, false, false);
    let hidden = TestWindow::hidden(AT);
    let without = Numbers {
        radius: 0.0,
        ..BUILT_IN
    };
    let with = Numbers {
        border: 4.0,
        colors: Some([(GREEN_OUT, 255); 2]),
        inactive_colour: 1.0,
        ..without
    };
    let config = Config::new(
        "[look]\nradius = 0\ntransition = 'none'\n[[rule]]\nmatch = 'focused'\nborder = 4\nborder_color = '#00ff00'",
    );
    let name = pipe_name();
    let program = with_pipe(&name, &config);
    let mut camera = Camera::on(&program);
    let mut expect_focus = |on: bool| {
        let look = if on { &with } else { &without };
        let ideal = Ideal::with(look, RED, SIZE, (false, on));
        expect_look(&mut camera, &ideal, AT, WAYS[0].1);
    };
    put_in_front(&program, window.hwnd);
    expect_focus(true);
    // Mimics opening from the tray icon: a hidden non-topmost window briefly takes foreground before the panel.
    put_in_front(&program, hidden.hwnd);
    pump(Duration::from_millis(200));
    let other = Other::start(
        &name,
        Some(&std::fs::read_to_string(config.path()).unwrap()),
    );
    put_in_front(&program, other.window());
    pump(Duration::from_millis(600));
    expect_focus(true);
    other.kill();
    says_nothing(program);
}

/// Waits until the window is seen in its place.
fn settle(camera: &mut Camera, at: Place) {
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?.place_of(RED);
        let there = seen == Some(at);
        there.then_some(()).ok_or(format!("{seen:?}, not {at:?}"))
    });
}

/// How the window is seen during a film, how opaque and where. Its real place never changes.
fn played(
    panel: &Panel,
    camera: &mut Camera,
    window: &TestWindow,
    act: Act,
) -> Vec<(f32, f32, Option<Place>)> {
    pump(Duration::from_millis(700));
    camera.look();
    let window_of = window.hwnd.0 as i64;
    panel.ask(Ask::Play {
        window: window_of,
        act,
    });
    let film = camera.film_while(Duration::from_millis(1900), |_| {
        assert_eq!(place_of(window.hwnd), AT);
    });
    let begins = true;
    let window = window_of;
    assert_eq!(
        panel.next(),
        Report::Played {
            window,
            act,
            begins
        }
    );
    let middle = (AT.0 + SIZE.0 / 2, AT.1 + SIZE.1 / 2);
    let seen = film.iter().map(|(time, seen)| {
        let alpha = seen.pixels[middle.1 as usize * seen.width + middle.0 as usize][3];
        (*time, alpha as f32 / 255.0, seen.place_of(RED))
    });
    let seen: Vec<_> = seen.collect();
    println!("{act:?}");
    seen.iter().for_each(|(time, opacity, place)| {
        println!("  {time:.3}: {opacity:.2} {place:?}");
    });
    // In the end it stands where it is, pixel by pixel.
    let ideal = Ideal::with(&BUILT_IN, RED, SIZE, (false, true));
    expect_look(camera, &ideal, AT, WAYS[0].1);
    seen
}

#[test]
fn an_animation_is_played_and_the_window_stands_where_it_was() {
    let _alone = alone();
    let window = window();
    let config = Config::new("");
    let name = pipe_name();
    let program = Program::with_motion(&["--no-glass", "--config", config.path(), "--pipe", &name]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let panel = Panel::new(&name);
    let between = |all: &[(f32, f32, Option<Place>)]| {
        let some = all.iter().filter(|s| (0.02..0.98).contains(&s.1));
        some.count()
    };

    let seen = played(&panel, &mut camera, &window, Act::Open);
    // It may be drawn once or twice more as it is, before it goes.
    let gone = seen.iter().position(|s| s.1 < 1.0).expect("it never goes");
    let (before, seen) = seen.split_at(gone);
    assert!(before.len() <= 2 && before.iter().all(|s| s.2 == Some(AT)));
    assert_eq!(seen[0].1, 0.0, "it is gone first");
    assert!(seen.is_sorted_by(|a, b| a.1 <= b.1) && between(seen) >= 6);
    assert_eq!(seen.last().unwrap().1, 1.0);

    let seen = played(&panel, &mut camera, &window, Act::Close);
    // Gone for a while, and then there at once.
    let gap = seen.windows(2).position(|t| t[1].0 - t[0].0 > 0.6);
    let (closing, back) = seen.split_at(gap.expect("no pause") + 1);
    assert!(closing.is_sorted_by(|a, b| a.1 >= b.1) && between(closing) >= 6);
    assert_eq!(closing.last().unwrap().1, 0.0);
    assert!(back.iter().all(|s| (s.1, s.2) == (1.0, Some(AT))));

    let seen = played(&panel, &mut camera, &window, Act::Move);
    let places: Vec<Place> = seen.iter().map(|s| s.2.expect("no window")).collect();
    let all = |of: fn(&Place) -> i32| places.iter().map(of).collect::<Vec<_>>();
    assert!(places.iter().all(|p| (p.2, p.3) == SIZE), "another size");
    let far = *all(|p| p.0).iter().max().unwrap();
    assert_eq!(far, AT.0 + (150.0 * scale()).round() as i32);
    assert!(places.len() > 16);
    assert_eq!(places.last(), Some(&AT));

    let seen = played(&panel, &mut camera, &window, Act::Resize);
    let places: Vec<Place> = seen.iter().map(|s| s.2.expect("no window")).collect();
    assert!(places.iter().all(|p| (p.0, p.1) == (AT.0, AT.1)), "moved");
    let least = places.iter().map(|p| (p.2, p.3)).min().unwrap();
    assert_eq!(least, (SIZE.0 * 72 / 100, SIZE.1 * 80 / 100));
    assert!(places.len() > 16);
    assert_eq!(places.last(), Some(&AT));

    // Nothing to play: no such window, no such animation, or a pause.
    let gone = TestWindow::hidden(AT);
    assert!(!panel.play(&gone, Act::Open));
    assert_eq!(panel.preview(1, "[look]\nmove = 'none'"), None);
    assert!(!panel.play(&window, Act::Move));
    assert!(panel.play(&window, Act::Resize));
    // Whatever is played ends with the panel.
    drop(panel);
    pump(Duration::from_millis(400));
    let ideal = Ideal::with(&BUILT_IN, RED, SIZE, (false, true));
    expect_look(&mut camera, &ideal, AT, WAYS[0].1);
    let panel = Panel::new(&name);
    panel.ask(Ask::On(false));
    panel.status();
    assert!(!panel.play(&window, Act::Open));
    drop(panel);
    says_nothing(program);
}

/// A real change in the middle counts.
#[test]
fn a_window_can_move_or_go_while_it_is_played() {
    let _alone = alone();
    let config = Config::new("");
    let name = pipe_name();
    let program = Program::with_motion(&["--no-glass", "--config", config.path(), "--pipe", &name]);
    let mut camera = Camera::on(&program);
    let panel = Panel::new(&name);
    let there = (700, 350, 500, 250);
    for act in [Act::Open, Act::Close, Act::Move, Act::Resize] {
        let window = window();
        settle(&mut camera, AT);
        pump(Duration::from_millis(600));
        assert!(panel.play(&window, act));
        pump(Duration::from_millis(150));
        window.place(there);
        pump(Duration::from_millis(1500));
        settle(&mut camera, there);
        assert!(panel.play(&window, act));
        pump(Duration::from_millis(150));
        drop(window);
        pump(Duration::from_millis(1200));
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let is_empty = seen.pixels.iter().all(|p| *p == NOTHING);
            is_empty
                .then_some(())
                .ok_or(format!("something is left after {act:?}"))
        });
    }
    says_nothing(program);
}

/// Files of the user's draw it as they would if it were real.
#[test]
fn files_draw_what_is_played() {
    let _alone = alone();
    let window = window();
    // Blue in the middle of the way.
    let body = "return float4(0, 0, 1, 1);";
    let file = ShaderFile::beside_config("play", body);
    let config = Config::new(&format!(
        "[look]\nresize = '{0}'\nmove = '{0}'\nopen = '{0}'\nclose = '{0}'",
        file.name()
    ));
    let name = pipe_name();
    let program = Program::with_motion(&["--no-glass", "--config", config.path(), "--pipe", &name]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    settle(&mut camera, AT);
    let panel = Panel::new(&name);
    for act in [Act::Open, Act::Close, Act::Move, Act::Resize] {
        pump(Duration::from_millis(800));
        camera.look();
        assert!(panel.play(&window, act));
        let film = camera.film(Duration::from_millis(1900));
        let (x, y) = (AT.0 + 200, AT.1 + 150);
        let is_blue = |(time, seen): &(f32, Picture)| (seen.at(x, y) == BLUE_OUT).then_some(*time);
        let blue: Vec<f32> = film.iter().filter_map(is_blue).collect();
        println!("{act:?}: {blue:.2?}");
        assert!(blue.len() >= 5, "{act:?}: blue {} times", blue.len());
        let twice = blue.windows(2).filter(|t| t[1] - t[0] > 0.3).count();
        let ways = matches!(act, Act::Move | Act::Resize) as usize;
        assert_eq!(twice, ways, "{act:?}: there and back");
        settle(&mut camera, AT);
    }
    says_nothing(program);
}
