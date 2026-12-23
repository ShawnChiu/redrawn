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

/// Events, not only the slow poll, have to bring changes to the stage.
#[test]
fn follows_at_once() {
    let _alone = alone();
    let mut place = (100, 100, 400, 300);
    let red = TestWindow::new(RED, place);
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    camera.expect(&[(&red, place)]);
    let mut delays = vec![];
    for _ in 0..21 {
        pump(Duration::from_millis(37));
        let start = Instant::now();
        place.0 += 20;
        red.place(place);
        wait_for(|| match camera.look().unwrap().at(place.0, 200) {
            // The outline has arrived at its new place.
            c if c == (RED.0 / 2, RED.1 / 2, RED.2 / 2) => Ok(()),
            c => Err(format!("still {c:?}")),
        });
        delays.push(start.elapsed());
    }
    delays.sort();
    println!("median {:?}, worst {:?}", delays[10], delays[20]);
    assert!(delays[10] < Duration::from_millis(100), "{delays:?}");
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
    // Corners, border and shadow come from DWM; all ways have to show the same.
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
            difference(seen, first.borrow_mut().get_or_insert(seen.clone()))
        });
    });
}

#[test]
fn marks_every_window() {
    let _alone = alone();
    let (a, b) = ((100, 100, 400, 300), (300, 250, 500, 300));
    let _red = TestWindow::new(RED, a);
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) } as usize;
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
    let list = top_level();
    let at = list.iter().position(|&h| h == program.stage);
    let at = at.ok_or("the stage is gone")?;
    if list.get(at + 1) != Some(&program.wallpaper) {
        return Err("the wallpaper is not directly below the stage".into());
    }
    if !list[..at + 2].iter().all(|&h| is_topmost(h)) {
        return Err("not among the topmost windows".into());
    }
    if list.get(at + 2).is_some_and(|&h| is_topmost(h)) {
        return Err("not at the bottom of the topmost windows".into());
    }
    Ok(())
}

#[test]
fn keeps_both_windows_in_place() {
    let _alone = alone();
    let program = Program::start(&[]);
    let ours = [program.stage, program.wallpaper];
    wait_for(|| in_place(&program));
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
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
fn draws_a_topmost_window_only_when_it_is_below() {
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
    camera.expect(&[(&green, b), (&red, a)]);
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
}
