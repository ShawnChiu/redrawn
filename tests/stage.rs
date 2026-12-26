//! Starts the built program on cloaked windows and checks every pixel of what it draws.
mod support;

use std::cell::RefCell;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const NO_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

/// The usual way and both fallbacks have to give the same pictures.
fn each_way(test: impl Fn(&Program, &mut Camera)) {
    for way in [&[][..], &["--no-147"], &["--no-interop"]] {
        println!("with {way:?}");
        let program = Program::start(way);
        test(&program, &mut Camera::on(&program));
    }
}

#[test]
fn draws_overlapping_windows_in_their_order() {
    let _alone = alone();
    each_way(|_, camera| {
        let (a, b, c) = (
            (100, 100, 400, 300),
            (300, 250, 500, 300),
            (-50, 350, 500, 200),
        );
        let red = TestWindow::new(RED, a);
        let green = TestWindow::new(GREEN, b);
        let blue = TestWindow::new(BLUE, c);
        camera.expect(&[(&blue, c), (&green, b), (&red, a)]);
        red.put_below(blue.hwnd);
        camera.expect(&[(&blue, c), (&red, a), (&green, b)]);
        blue.put_below(green.hwnd);
        camera.expect(&[(&red, a), (&green, b), (&blue, c)]);
        blue.put_below(HWND_TOP);
        camera.expect(&[(&blue, c), (&red, a), (&green, b)]);
    });
}

#[test]
fn follows_every_kind_of_change() {
    let _alone = alone();
    each_way(|_, camera| {
        let a = (100, 100, 400, 300);
        let mut b = (300, 250, 500, 300);
        let red = TestWindow::new(RED, a);
        let green = TestWindow::new(GREEN, b);
        camera.expect(&[(&green, b), (&red, a)]);
        // Moved, partly off the screen, smaller, and larger than any screen.
        for place in [
            (350, 20, 500, 300),
            (1700, 900, 500, 300),
            (350, 20, 120, 90),
            (-300, 380, 2700, 400),
        ] {
            b = place;
            green.place(b);
            camera.expect(&[(&green, b), (&red, a)]);
        }
        red.show(SW_HIDE);
        camera.expect(&[(&green, b)]);
        red.show(SW_SHOWNA); // Also raises it.
        camera.expect(&[(&red, a), (&green, b)]);
        green.show(SW_SHOWMINNOACTIVE);
        camera.expect(&[(&red, a)]);
        green.show(SW_SHOWNOACTIVATE);
        green.put_below(red.hwnd);
        camera.expect(&[(&red, a), (&green, b)]);
        drop(red);
        camera.expect(&[(&green, b)]);
        let c = (400, 300, 200, 200);
        let blue = TestWindow::new(BLUE, c);
        camera.expect(&[(&blue, c), (&green, b)]);
    });
}

#[test]
fn leaves_nothing_stale_after_many_changes() {
    let _alone = alone();
    each_way(|_, camera| {
        let mut state = 12345u32;
        let mut random = |below: i32| {
            state = state.wrapping_mul(1103515245).wrapping_add(12345);
            (state >> 16) as i32 % below
        };
        // Top to bottom.
        let mut windows: Vec<(TestWindow, Place)> = vec![];
        for step in 0..600 {
            // Crowded, so that a wrong order shows.
            let corner = (random(500), random(300));
            let place = (corner.0, corner.1, 200 + random(500), 150 + random(400));
            let at = random(windows.len().max(1) as i32) as usize;
            match random(6) {
                0 if windows.len() < 8 => {
                    let color = [RED, GREEN, BLUE, YELLOW][step % 4];
                    windows.insert(0, (TestWindow::new(color, place), place));
                }
                1 if windows.len() > 4 => drop(windows.remove(at)),
                2 if windows.len() > 1 => {
                    let window = windows.remove(at);
                    window.0.put_below(windows[0].0.hwnd);
                    windows.insert(1, window);
                }
                3 if !windows.is_empty() => {
                    let window = windows.remove(at);
                    window.0.show(SW_HIDE);
                    window.0.show(SW_SHOWNA); // Also raises it.
                    windows.insert(0, window);
                }
                _ if !windows.is_empty() => {
                    windows[at].0.place(place);
                    windows[at].1 = place;
                }
                _ => {}
            }
            if step % 20 == 0 {
                pump(Duration::from_millis(1));
            }
        }
        let scene: Vec<_> = windows.iter().map(|(w, at)| (w, *at)).collect();
        camera.expect(&scene);
        windows.clear();
        camera.expect(&[]);
    });
}

#[test]
fn keeps_constant_opacity() {
    let _alone = alone();
    each_way(|_, camera| {
        let (a, b) = ((100, 100, 400, 300), (300, 250, 500, 300));
        let _red = TestWindow::new(RED, a);
        let green = TestWindow::with(GREEN, b, WS_POPUP, WS_EX_LAYERED);
        for alpha in [255, 128, 0, 128, 0, 255] {
            green.set_alpha(alpha);
            camera.expect_colors(&[(GREEN, b, alpha), (RED, a, 255)]);
        }
    });
}

#[test]
fn draws_a_window_that_has_only_a_colour_key() {
    let _alone = alone();
    let a = (100, 100, 400, 300);
    let red = TestWindow::with(RED, a, WS_POPUP, WS_EX_LAYERED);
    let unused = COLORREF(0x123456);
    unsafe { SetLayeredWindowAttributes(red.hwnd, unused, 0, LWA_COLORKEY).unwrap() };
    each_way(|_, camera| camera.expect(&[(&red, a)]));
}

/// Well below the program's slow poll, which would find every change in the end.
const AT_ONCE: Duration = Duration::from_millis(130);

/// Every kind of change has an event that brings it to the stage at once.
#[test]
fn every_kind_of_change_arrives_at_once() {
    let _alone = alone();
    let at = (100, 100, 400, 300);
    let red = TestWindow::new(RED, at);
    let green = TestWindow::new(GREEN, at);
    let clock = TestWindow::new(BLUE, (0, 0, 20, 20));
    let blue = RefCell::default();
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    let kinds: [(&str, &dyn Fn(), Rgb); 10] = [
        ("hide", &|| green.show(SW_HIDE), RED),
        ("show", &|| green.show(SW_SHOWNA), GREEN),
        ("minimize", &|| green.show(SW_SHOWMINNOACTIVE), RED),
        ("restore", &|| green.show(SW_SHOWNOACTIVATE), GREEN),
        ("lower", &|| green.put_below(red.hwnd), RED),
        ("raise", &|| green.put_below(HWND_TOP), GREEN),
        ("move away", &|| green.place((900, 100, 400, 300)), RED),
        ("move back", &|| green.place(at), GREEN),
        (
            "open",
            &|| drop(blue.replace(Some(TestWindow::new(BLUE, at)))),
            BLUE,
        ),
        ("close", &|| drop(blue.take()), GREEN),
    ];
    let mut slow = kinds.map(|(name, ..)| Some(name));
    for round in 0..3 {
        for (i, (name, change, color)) in kinds.iter().enumerate() {
            // The poll comes a fixed time after the last look at the desktop. So bring about a
            // look first, and the poll cannot come to help by chance.
            let x = 40 + 40 * ((round * kinds.len() + i) % 20) as i32;
            clock.place((x, 0, 20, 20));
            wait_for_color(&mut camera, x + 10, 10, BLUE);
            pump(Duration::from_millis(40));
            let start = Instant::now();
            change();
            wait_for_color(&mut camera, 300, 200, *color);
            println!("{name}: {:?}", start.elapsed());
            if start.elapsed() < AT_ONCE {
                slow[i] = None;
            }
        }
        // A busy computer may delay a change, but not the same one three times.
        if slow.iter().all(Option::is_none) {
            return;
        }
    }
    panic!("too slow: {:?}", slow.iter().flatten().collect::<Vec<_>>());
}

fn wait_for_color(camera: &mut Camera, x: i32, y: i32, color: Rgb) {
    wait_for(|| match camera.look().map(|p| p.at(x, y)) {
        Some(found) if found == color => Ok(()),
        found => Err(format!("{found:?} instead of {color:?}")),
    });
}

/// How often the program looked at the desktop, once it has ended.
fn updates(program: Program) -> i32 {
    let (_, text) = program.finish();
    let updates = text.split("updates ").nth(1);
    let updates = updates.and_then(|t| t.split(',').next());
    updates.and_then(|n| n.parse().ok()).expect(&text)
}

#[test]
fn ignores_windows_that_nobody_sees() {
    let _alone = alone();
    let start = Instant::now();
    let program = Program::start(&["--seconds", "2"]);
    let mut closed = 0;
    while start.elapsed() < Duration::from_millis(1800) {
        drop(TestWindow::hidden((100, 100, 400, 300)));
        closed += 1;
        pump(Duration::from_millis(5));
    }
    let updates = updates(program);
    println!("{closed} hidden windows opened and closed, {updates} updates");
    // Four a second for the poll, and a few at the start.
    assert!(
        closed > 60 && updates < 25,
        "{closed} windows, {updates} updates"
    );
}

/// There is nothing to wait for then, whether a window has the focus or not.
#[test]
fn a_file_that_is_missing_costs_nothing() {
    let _alone = alone();
    let window = bare_window(RED, (300, 200, 700, 500), FRAMED, NO_STYLE);
    // Windows go slowly from one look to another, which takes some updates in any case.
    let mut usual = None;
    let keys = ["shader", "transition", "open", "close", "move", "resize"];
    let missing = keys.map(|key| format!("{key} = 'missing.hlsl'"));
    for setting in [String::new()].iter().chain(&missing) {
        let config = Config::new(&format!("[look]\n{setting}"));
        let program = Program::with_motion(&["--seconds", "3", "--config", config.path()]);
        for active in [true, false, true, false] {
            set_look(&window, true, active);
            pump(Duration::from_millis(500));
        }
        let updates = updates(program);
        println!("{setting}: {updates} updates");
        let usual = *usual.get_or_insert(updates);
        assert!(updates < usual + 40, "{setting}: {updates} updates");
    }
}

#[test]
fn works_at_most_once_a_frame() {
    let _alone = alone();
    let red = TestWindow::new(RED, (0, 100, 400, 300));
    let hertz = refresh_rate();
    let start = Instant::now();
    let program = Program::start(&[]);
    let mut moves = 0;
    // Longer on a busy computer, which makes fewer in that time.
    while start.elapsed() < Duration::from_millis(if moves > 6 * hertz { 1800 } else { 8000 }) {
        moves += 1;
        red.place((moves % 1000, 100, 400, 300));
        pump(Duration::ZERO);
    }
    program.quit();
    let updates = updates(program);
    // A quarter more, for what is drawn after the last move.
    let most = (start.elapsed().as_secs_f32() * hertz as f32 * 1.25) as i32;
    println!("{moves} moves, {updates} updates of at most {most}");
    assert!(moves > most * 3 / 2, "too few moves to tell: {moves}");
    assert!(updates < most, "{updates} updates, not {most}");
}

#[test]
fn draws_input_method_windows_in_their_real_place() {
    let _alone = alone();
    let (a, b) = ((100, 100, 400, 300), (300, 250, 500, 300));
    let red = TestWindow::new(RED, a);
    let green = TestWindow::of_class(IME_CLASS, GREEN, b, WS_POPUP, NO_STYLE);
    let list = top_level();
    let place = |w: &TestWindow| list.iter().position(|&h| h == w.hwnd);
    assert!(
        place(&green) > place(&red),
        "EnumWindows does not list it last"
    );
    let program = Program::start(&[]);
    Camera::on(&program).expect(&[(&green, b), (&red, a)]);
}

#[test]
fn the_hotkey_switches_it_off_and_on() {
    let _alone = alone();
    let (a, b) = ((100, 100, 400, 300), (500, 400, 400, 300));
    let red = TestWindow::new(RED, a);
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    camera.expect(&[(&red, a)]);
    for _ in 0..2 {
        program.expect_shown(true);
        program.press_hotkey();
        program.expect_shown(false);
        // It does nothing while it is off.
        red.place(b);
        pump(Duration::from_millis(400));
        assert!(!program.is_shown());
        camera.expect(&[(&red, a)]);
        program.press_hotkey();
        camera.expect(&[(&red, b)]);
        program.expect_shown(true);
        red.place(a);
        camera.expect(&[(&red, a)]);
    }
}

#[test]
fn steps_aside_for_a_full_screen_program() {
    let _alone = alone();
    let (w, h) = screen();
    let _red = TestWindow::new(RED, (100, 100, 400, 300));
    let program = Program::start(&[]);
    program.expect_shown(true);
    let game = TestWindow::new(GREEN, (0, 0, w, h));
    program.expect_shown(false);
    drop(game);
    program.expect_shown(true);
    // Launchers and screenshot tools are topmost.
    let _launcher = TestWindow::with(GREEN, (0, 0, w, h), WS_POPUP, WS_EX_TOPMOST);
    pump(Duration::from_millis(400));
    program.expect_shown(true);
}

#[test]
fn shows_the_wallpaper() {
    let _alone = alone();
    let (w, h) = screen();
    let red = TestWindow::new(RED, (100, 100, 400, 300));
    let program = Program::start(&[]);
    let mut camera = Camera::on_wallpaper(&program);
    camera.expect(&[(&program.desk, (0, 0, w, h))]);
    // The desktop reaches over other monitors too, here one to the left.
    let wide = (-w, 0, 2 * w, h);
    program.desk.place(wide);
    camera.expect(&[(&program.desk, wide)]);
    // Without it, as while Explorer restarts, only the real windows are right.
    program.expect_shown(true);
    program.desk.show(SW_HIDE);
    program.expect_shown(false);
    program.desk.show(SW_SHOWNA);
    program.expect_shown(true);
    camera.expect(&[(&program.desk, wide)]);
    Camera::on(&program).expect(&[(&red, (100, 100, 400, 300))]);
}

#[test]
fn draws_a_framed_window_one_to_one() {
    let _alone = alone();
    let (x, y, w, h) = (100, 100, 400, 300);
    let framed = TestWindow::with(RED, (x, y, w, h), WS_OVERLAPPEDWINDOW, NO_STYLE);
    let (mut start, mut client) = (POINT::default(), RECT::default());
    unsafe {
        ClientToScreen(framed.hwnd, &mut start).unwrap();
        GetClientRect(framed.hwnd, &mut client).unwrap();
    }
    assert!(start.x > x && start.y > y, "it has a frame");
    let inside = (start.x, start.y);
    let end = (start.x + client.right - 1, start.y + client.bottom - 1);
    let dark = (RED.0 / 2, RED.1 / 2, RED.2 / 2);
    // The outline's ends, except at the rounded lower corners, and the colour next to it.
    let expected = [
        (inside, dark),
        ((end.0, inside.1), dark),
        ((inside.0, inside.1 + 100), dark),
        ((end.0, inside.1 + 100), dark),
        ((inside.0 + 100, end.1), dark),
        ((inside.0 + 1, inside.1 + 1), RED),
        ((end.0 - 1, inside.1 + 100), RED),
        ((inside.0 + 100, end.1 - 1), RED),
    ];
    // Corners, border and shadow come from DWM; all ways have to show the same, as far as the
    // window reaches. Further out the shadow is ours, see shadow.rs.
    let first: RefCell<Option<Picture>> = RefCell::default();
    each_way(|_, camera| {
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            for ((x, y), color) in expected {
                if seen.at(x, y) != color {
                    let found = seen.at(x, y);
                    return Err(format!("{found:?} instead of {color:?} at {x},{y}"));
                }
            }
            let mut seen = seen.clone();
            for (i, pixel) in seen.pixels.iter_mut().enumerate() {
                let (px, py) = ((i % seen.width) as i32, (i / seen.width) as i32);
                if !(px >= x && px < x + w && py >= y && py < y + h) {
                    *pixel = NOTHING;
                }
            }
            difference(&seen, first.borrow_mut().get_or_insert(seen.clone()))
        });
    });
}

#[test]
fn marks_every_window() {
    let _alone = alone();
    let (a, b) = ((100, 100, 400, 300), (300, 250, 500, 300));
    let _red = TestWindow::new(RED, a);
    let w = screen().0 as usize;
    for way in [&["--mark"][..], &["--mark", "--no-interop"]] {
        let green = TestWindow::new(GREEN, b);
        let program = Program::start(way);
        let mut camera = Camera::on(&program);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let edges = [(100, 200), (102, 200), (300, 400), (500, 251), (799, 549)];
            let inside = [((103, 200), RED), ((303, 400), GREEN), ((500, 253), GREEN)];
            let marked = edges.iter().all(|&(x, y)| seen.at(x, y) == MARK);
            let kept = inside.iter().all(|&((x, y), color)| seen.at(x, y) == color);
            if marked && kept {
                Ok(())
            } else {
                Err(format!("marked {marked}, kept the inside {kept}"))
            }
        });
        // The outline is our own drawing and does not vanish with the window by itself.
        drop(green);
        wait_for(|| match camera.look().unwrap().pixels[549 * w + 799] {
            NOTHING => Ok(()),
            pixel => Err(format!("{pixel:?} left of a closed window")),
        });
    }
}

/// The stage directly above the wallpaper, and only topmost windows above both.
fn in_place(program: &Program) -> Result<(), String> {
    let list = chain();
    let place = |hwnd| list.iter().position(|&h| h == hwnd);
    let stage = place(program.stage).ok_or("the stage is gone")?;
    let wallpaper = place(program.wallpaper).ok_or("the wallpaper is gone")?;
    // Programs of other tests lie somewhere between, cloaked; and nobody sees hidden windows.
    let seen = |h: &&HWND| is_seen(**h);
    if stage > wallpaper {
        return Err("the wallpaper lies above the stage".into());
    }
    if list[stage + 1..wallpaper].iter().any(|h| is_seen(*h)) {
        return Err("something lies between the two".into());
    }
    if ![program.stage, program.wallpaper]
        .iter()
        .all(|&h| is_topmost(h))
    {
        return Err("not topmost any more".into());
    }
    if !list[..stage].iter().filter(seen).all(|&h| is_topmost(h)) {
        return Err("a normal window lies above".into());
    }
    if list[wallpaper..]
        .iter()
        .filter(seen)
        .any(|&h| is_topmost(h))
    {
        return Err("a topmost window lies below".into());
    }
    Ok(())
}

#[test]
fn keeps_both_windows_in_place() {
    let _alone = alone();
    let program = Program::start(&[]);
    let ours = [program.stage, program.wallpaper];
    wait_for(|| in_place(&program));
    let (w, h) = screen();
    for hwnd in ours {
        let wanted =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        assert!(ex_style(hwnd).contains(wanted), "{:?}", ex_style(hwnd));
        assert!(is_cloaked(hwnd));
        assert_eq!(place_of(hwnd), (0, 0, w, h));
        let mark = unsafe { GetPropW(hwnd, windows::core::w!("NonRudeHWND")) };
        assert!(!mark.is_invalid(), "not marked for the shell");
    }
    // Everything that could go wrong with their place.
    restack(program.stage, program.wallpaper);
    wait_for(|| in_place(&program));
    for hwnd in ours {
        restack(hwnd, HWND_NOTOPMOST);
        wait_for(|| in_place(&program));
    }
    for hwnd in ours {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(hwnd, None, 50, 60, 700, 500, flags).unwrap() };
        wait_for(|| match place_of(hwnd) {
            place if place == (0, 0, w, h) => Ok(()),
            place => Err(format!("still at {place:?}")),
        });
    }
}

#[test]
fn stays_below_topmost_windows() {
    let _alone = alone();
    let (a, b) = ((100, 100, 400, 300), (300, 250, 500, 300));
    let program = Program::start(&[]);
    wait_for(|| in_place(&program));
    let mut camera = Camera::on(&program);
    let red = TestWindow::new(RED, a);
    let green = TestWindow::with(GREEN, b, WS_POPUP, WS_EX_TOPMOST);
    camera.expect(&[(&red, a)]);
    green.put_below(program.wallpaper);
    assert!(is_topmost(green.hwnd));
    wait_for(|| {
        let list = chain();
        let place = |hwnd| list.iter().position(|&h| h == hwnd);
        let above = place(green.hwnd) < place(program.stage);
        above
            .then_some(())
            .ok_or("the topmost window is still below".into())
    });
    camera.expect(&[(&red, a)]);
}

#[test]
fn ends_by_itself_after_the_given_time() {
    let _alone = alone();
    let start = Instant::now();
    let (code, text) = Program::start(&["--seconds", "1"]).finish();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("failed 0"), "{text}");
    let took = start.elapsed().as_secs_f32();
    assert!((1.0..3.0).contains(&took), "took {took} s");
}

#[test]
fn leaves_no_window_behind_when_killed() {
    let _alone = alone();
    let mut program = Program::start(&[]);
    let pid = program.child.id();
    program.child.kill().unwrap();
    program.child.wait().unwrap();
    wait_for(|| {
        let left = windows_of(pid).len();
        let gone = unsafe { !IsWindow(Some(program.stage)).as_bool() };
        (left == 0 && gone)
            .then_some(())
            .ok_or(format!("{left} windows left"))
    });
}

#[test]
fn the_watchdog_ends_a_stuck_program() {
    let _alone = alone();
    let mut program = Program::start(&[]);
    // Healthy for longer than the watchdog waits.
    pump(Duration::from_secs(4));
    assert!(program.child.try_wait().unwrap().is_none());
    unsafe {
        let main = GetWindowThreadProcessId(program.stage, None);
        let main = OpenThread(THREAD_SUSPEND_RESUME, false, main).unwrap();
        assert_eq!(SuspendThread(main), 0);
        CloseHandle(main).unwrap();
    }
    let start = Instant::now();
    let code = wait_for(|| {
        let ended = program.child.try_wait().unwrap();
        ended.ok_or("the watchdog did nothing".into())
    });
    println!("ended after {:?}", start.elapsed());
    assert_eq!(code.code(), Some(3));
    assert!(windows_of(program.child.id()).is_empty());
    let (_, text) = program.finish();
    assert!(text.contains("was stuck"), "it said: {text}");
}
