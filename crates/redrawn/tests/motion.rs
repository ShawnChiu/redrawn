//! Checks how windows get from one place to another on the stage, frame by frame, on cloaked windows.
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use support::ideal::*;
use support::*;
use windows::Win32::Foundation::{RECT, TRUE};
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The description, written down a second time: how long it takes, and the inner points of the curve.
const TIME: f32 = 0.25;
const CURVE: [f32; 4] = [0.17, 0.0, 0.11, 1.0];

/// How much of the way is done after so many seconds.
fn curve(time: f32) -> f32 {
    let t = (time / TIME).clamp(0.0, 1.0);
    let [x1, y1, x2, y2] = CURVE;
    let bezier = |s: f32, a: f32, b: f32| {
        let r = 1.0 - s;
        3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
    };
    let steps = (0..=2000).map(|i| i as f32 / 2000.0);
    let s = steps
        .take_while(|&s| bezier(s, x1, x2) <= t)
        .last()
        .unwrap();
    bezier(s, y1, y2)
}

const ALL: [&[&str]; 2] = [&["--no-glass"], &["--no-glass", "--no-interop"]];
const ON_THE_WAY: Duration = Duration::from_millis(400);
/// Longer than a window has to rest before a change is a jump.
const REST: Duration = Duration::from_millis(120);

/// One that keeps all of its colour, at rest on the stage.
fn settled(camera: &mut Camera, at: Place) -> TestWindow {
    let window = bare_window(RED, at, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    settle(camera, at);
    window
}

/// Waits until the window is seen in its place.
fn settle(camera: &mut Camera, at: Place) {
    settle_as(camera, RED, at);
}

/// The same for one that is seen in another colour.
fn settle_as(camera: &mut Camera, color: Rgb, at: Place) {
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?.place_of(color);
        let there = seen == Some(at);
        there.then_some(()).ok_or(format!("{seen:?}, not {at:?}"))
    });
    pump(REST);
}

/// Repaints at once.
fn jump(window: &TestWindow, to: Place) {
    window.place(to);
    let _ = unsafe { UpdateWindow(window.hwnd) };
}

/// Another window that never rests, so that the program is always waiting for a frame.
struct Restless(Arc<AtomicBool>, Option<JoinHandle<()>>);

impl Restless {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                let window = TestWindow::new(GREEN, (0, 1000, 50, 50));
                for step in (0..1000).cycle() {
                    if stop.load(Relaxed) {
                        return;
                    }
                    window.place((step, 1000, 50, 50));
                    pump(Duration::from_millis(1));
                }
            }
        });
        Self(stop, Some(thread))
    }
}

impl Drop for Restless {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
        let _ = self.1.take().map(JoinHandle::join);
    }
}

fn sides((x, y, w, h): Place) -> [f32; 4] {
    [x, y, x + w, y + h].map(|v| v as f32)
}

/// How many frames are not where the curve has them at their time, when it begins at the best moment
/// for all of them, and that moment.
fn off_the_curve(frames: &[(f32, Place)], from: Place, to: Place) -> (usize, f32) {
    let (from, to) = (sides(from), sides(to));
    let is_off = |&&(time, place): &&(f32, Place), begin: f32| {
        let done = |late: f32| curve(time - begin + late);
        // The times of the frames are not exact to the millisecond.
        let (now, slack) = (done(0.0), done(0.001) - done(-0.001));
        let mut each = sides(place).into_iter().zip(from.into_iter().zip(to));
        each.any(|(seen, (from, to))| {
            let way = to - from;
            (seen - from - way * now).abs() > 1.0 + slack * way.abs()
        })
    };
    let first = frames.first().map_or(0.0, |f| f.0);
    let begins = (-160..160).map(|i| first + i as f32 / 4000.0);
    let count = |begin| frames.iter().filter(|f| is_off(f, begin)).count();
    let all = begins.map(|begin| (count(begin), begin));
    all.min_by(|a, b| a.0.cmp(&b.0)).unwrap()
}

/// The places in a film, without the frames in which nothing of the window has changed.
fn places(film: &[(f32, Picture)]) -> Vec<(f32, Place)> {
    let place = |(time, seen): &(f32, Picture)| (*time, seen.place_of(RED).expect("no window"));
    let mut places: Vec<_> = film.iter().map(place).collect();
    places.dedup_by_key(|p| p.1);
    places
}

#[test]
fn a_window_glides_along_the_curve_in_one_frame_after_the_other() {
    let _alone = alone();
    let a = (100, 100, 400, 300);
    let ways = [
        ("moved", (1200, 500, 400, 300)),
        ("resized", (100, 100, 1500, 800)),
        ("both", (900, 300, 900, 160)),
    ];
    for (way, busy) in [(ALL[0], false), (ALL[0], true), (ALL[1], false)] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let _other = busy.then(Restless::start);
        let window = settled(&mut camera, a);
        let (mut all, mut off, mut jumps, mut back) = (0, 0, 0, 0);
        for (name, b) in ways {
            for (from, to) in [(a, b), (b, a), (a, b), (b, a)] {
                jump(&window, to);
                let film = camera.film(ON_THE_WAY);
                let mut places = places(&film);
                assert_eq!(places.last().unwrap().1, to, "{places:?}");
                // At first it is still where it was.
                places.retain(|p| p.1 != from);
                let (wrong, begin) = off_the_curve(&places, from, to);
                println!(
                    "{way:?} busy {busy} {name}: {wrong} of {} off the curve",
                    places.len()
                );
                if wrong > 0 {
                    for (time, place) in &places {
                        let done = curve(time - begin);
                        println!("  {:.1} ms, {done:.3}: {place:?}", (time - begin) * 1e3);
                    }
                }
                all += places.len();
                off += wrong;
                let far = |place: Place| {
                    let both = sides(place).into_iter().zip(sides(to));
                    both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
                };
                let goes_back = |pair: &[(f32, Place)]| far(pair[0].1) < far(pair[1].1);
                back += places.windows(2).any(goes_back) as u32;
                jumps += 1;
                pump(REST);
            }
        }
        // Now and then a commit comes a frame late.
        assert!(all > 100, "seen in {all} places");
        assert!(off * 10 <= all, "{off} of {all}");
        // DWM cuts a window that becomes smaller a frame before anything else. If that happens just before a
        // frame, the program cannot hear of it in time.
        assert!(back * 5 <= jumps, "{back} of {jumps} jumps went back");
    }
}

/// All that belongs to it has the size of the same moment.
#[test]
fn a_window_keeps_its_look_in_one_frame_after_the_other() {
    let _alone = alone();
    let (a, b) = ((100, 100, 300, 200), (700, 300, 500, 330));
    for (way, (_, soft)) in ALL.into_iter().zip(WAYS) {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = settled(&mut camera, a);
        for (from, to) in [(a, b), (b, a)] {
            jump(&window, to);
            let film = camera.film(ON_THE_WAY);
            let mut checked = 0;
            for (time, seen) in &film {
                let at = seen.place_of(RED).expect("no window");
                if at != from {
                    println!("{way:?}, {time}: {at:?}");
                    let ideal = |layers| {
                        let (size, state) = ((at.2, at.3), (false, true));
                        Ideal::layered(&BUILT_IN, RED, size, state, layers)
                    };
                    // The fallback cuts the old contents, the new ones and what fills the corners each by themselves.
                    let layered = (way == ALL[1]).then(|| ideal(3));
                    let layered = layered.as_ref().map(|ideal| [(ideal, at)]);
                    // At some sizes the corners are a little further off than at those that others test, and the layers add to
                    // that: up to 0.3 at 100 to 200 %.
                    let most = if way == ALL[1] { 0.35 } else { soft.0 + 0.02 };
                    let soft = (most, soft.1 * 1.1);
                    let (scene, other) = ([(&ideal(1), at)], layered.as_ref().map(|l| &l[..]));
                    if let Err(e) = compare_between(seen, &scene, other, soft) {
                        save(seen);
                        panic!("{e}, {at:?}");
                    }
                    checked += 1;
                }
            }
            assert!(checked > 5);
            settle(&mut camera, to);
        }
    }
}

/// DWM's picture of a window gets larger later than the window, and smaller sooner than what we draw.
/// It has to reach the shadow on all sides nevertheless, from the first frame to the last.
#[test]
fn picture_and_shadow_stay_together_on_the_way_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (small, large) = ((700, 300, 400, 300), (300, 200, 900, 700));
    let window = settled(&mut camera, small);
    let ideal = Ideal::new(RED, SIZE, (false, true));
    let (x, y) = (SIZE.0 / 2, SIZE.1 / 2);
    let wide = border_width() as usize;
    let beside = [(-1, y), (x, -1), (SIZE.0, y), (x, SIZE.1)].map(|(x, y)| ideal.at(x, y).0[3]);
    for (from, to, name) in [(small, large, "larger"), (large, small, "smaller")] {
        let (mut frames, mut wrong) = (0, 0);
        for i in 0..20 {
            window.place(from);
            pump(ON_THE_WAY);
            // At all moments of a frame.
            unsafe { DCompositionWaitForCompositorClock(None, 100) };
            std::thread::sleep(Duration::from_millis(i % 16));
            jump(&window, to);
            for (time, seen) in camera.film(ON_THE_WAY) {
                let at = |x: usize, y: usize| seen.pixels[y * seen.width + x];
                let red = |p: [u8; 4]| p[2] > p[1].saturating_add(60);
                // These lines go through the window wherever it is.
                let across: Vec<_> = (0..seen.width).map(|x| at(x, 450)).collect();
                let down: Vec<_> = (0..seen.pixels.len() / seen.width)
                    .map(|y| at(900, y))
                    .collect();
                let ends = |line: &[[u8; 4]]| {
                    let Some(first) = line.iter().position(|p| red(*p)) else {
                        return (0, 0); // It fills only a corner.
                    };
                    let last = line.iter().rposition(|p| red(*p)).unwrap();
                    // Next comes the border.
                    (line[first - 1 - wide][3], line[last + 1 + wide][3])
                };
                let ((left, right), (top, bottom)) = (ends(&across), ends(&down));
                let sides = [left, top, right, bottom];
                let mut both = sides.iter().zip(beside);
                frames += 1;
                if both.any(|(seen, wanted)| (*seen as f32 - wanted).abs() > 15.0) {
                    println!("{name} {i}, {time}: {sides:?} instead of {beside:?}");
                    wrong += 1;
                }
            }
        }
        println!("{name}: {wrong} of {frames} frames have a gap");
        assert!(frames > 200 && wrong * 50 < frames);
    }
}

/// The largest part of the way that the curve takes in one frame, and a little more.
const STEEPEST: f32 = 3.5 / TIME / 60.0;

#[test]
fn a_second_jump_goes_on_from_where_the_window_is_seen_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (a, b) = ((100, 100, 400, 300), (1300, 100, 400, 300));
    let window = settled(&mut camera, a);
    for _ in 0..5 {
        jump(&window, b);
        let mut film = camera.film(Duration::from_millis(75));
        let seen = film.last().map(|(_, seen)| seen.place_of(RED));
        jump(&window, a);
        film.extend(camera.film(ON_THE_WAY));
        let places = film.iter().map(|(_, seen)| seen.place_of(RED).unwrap().0);
        let places: Vec<i32> = places.collect();
        println!("turned at {seen:?}: {places:?}");
        assert!(places.iter().any(|&x| x > 400), "it never went");
        // Two frames at once when one was late.
        let most = 2.0 * STEEPEST * 1200.0;
        for pair in places.windows(2) {
            assert!((pair[0] - pair[1]).abs() as f32 <= most, "a jump: {pair:?}");
        }
        settle(&mut camera, a);
    }
}

/// Moves a window and a popup, which never glides, together in many small steps. Returns how far apart they are seen in
/// each frame.
fn animated(window: &TestWindow, popup: &TestWindow, camera: &mut Camera) -> Vec<i32> {
    let mut apart = vec![];
    for step in 1..=60 {
        jump(window, (100 + 15 * step, 100, 400, 300));
        popup.place((100 + 15 * step, 600, 400, 100));
        for (_, seen) in camera.film(Duration::from_millis(16)) {
            let row = &seen.pixels[650 * seen.width..][..seen.width];
            let left = row
                .iter()
                .position(|p| *p == [GREEN.2, GREEN.1, GREEN.0, 255]);
            if let (Some(left), Some(at)) = (left, seen.place_of(RED)) {
                apart.push(left as i32 - 1 - at.0);
            }
        }
    }
    apart
}

#[test]
fn what_another_program_animates_is_followed_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let window = settled(&mut camera, (100, 100, 400, 300));
    let popup = TestWindow::new(GREEN, (100, 600, 400, 100));
    pump(REST);
    let apart = animated(&window, &popup, &mut camera);
    println!("{apart:?}");
    assert!(apart.len() > 25);
    // Its first step looks like a jump. If it comes between two windows being read, it is one more.
    assert!(apart.iter().all(|a| a.abs() <= 45), "far behind");
    let late = &apart[apart.len() / 2..];
    let together = late.iter().filter(|a| **a == 0).count();
    assert!(together * 10 > late.len() * 8, "still behind at the end");
}

/// A program that is dragged says so. No input is needed for that.
#[test]
fn a_dragged_window_is_followed() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (a, b) = ((100, 100, 400, 300), (900, 400, 600, 300));
    let window = settled(&mut camera, a);
    let tell = |event| unsafe { NotifyWinEvent(event, window.hwnd, OBJID_WINDOW.0, 0) };
    for to in [b, a, b] {
        tell(EVENT_SYSTEM_MOVESIZESTART);
        pump(REST);
        jump(&window, to);
        let film = camera.film(ON_THE_WAY);
        tell(EVENT_SYSTEM_MOVESIZEEND);
        let corner = |seen: &Picture| seen.place_of(RED).map(|(x, y, ..)| (x, y));
        let places: Vec<_> = film.iter().map(|(_, seen)| corner(seen)).collect();
        // In a direction in which it gets smaller, it may be there a frame earlier.
        let there = |(x, y)| [a.0, b.0].contains(&x) && [a.1, b.1].contains(&y);
        let between = |p: &Option<(i32, i32)>| !p.is_some_and(there);
        assert!(!places.iter().any(between), "{places:?}");
        settle(&mut camera, to);
    }
    // And afterwards it glides again.
    jump(&window, a);
    assert!(places(&camera.film(ON_THE_WAY)).len() > 5);
}

#[test]
fn a_window_glides_in_from_outside_and_out_again() {
    let _alone = alone();
    let (width, _) = screen();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let inside = (700, 200, 400, 300);
    let window = settled(&mut camera, inside);
    for x in [width + 300, -900] {
        let outside = (x, 200, 400, 300);
        for to in [outside, inside] {
            println!("to {to:?}");
            jump(&window, to);
            let film = camera.film(ON_THE_WAY);
            // While it is only partly on the screen, one side of it is that of the screen.
            let left = film
                .iter()
                .filter_map(|(_, seen)| Some(seen.place_of(RED)?.0));
            let left: Vec<i32> = left.collect();
            println!("  {left:?}");
            let between = left.iter().filter(|&&x| x != inside.0).count();
            assert!(between > 3);
            if to == inside {
                settle(&mut camera, to);
            } else {
                camera.expect(&[]);
                pump(REST);
            }
        }
    }
}

/// Window managers put the windows of other workspaces there, which is as good as hiding them.
#[test]
fn a_window_does_not_fly_to_where_it_is_parked_or_back() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (inside, parked) = ((700, 200, 400, 300), (-32768, -32768, 400, 300));
    let window = settled(&mut camera, inside);
    for (to, before, after) in [(parked, Some(inside), None), (inside, None, Some(inside))] {
        jump(&window, to);
        let film = camera.film(ON_THE_WAY);
        let mut seen: Vec<_> = film.iter().map(|(_, seen)| seen.place_of(RED)).collect();
        // The first picture may still be from before.
        seen.dedup();
        assert!(
            [&[after][..], &[before, after]].contains(&&seen[..]),
            "{seen:?}"
        );
        pump(REST);
    }
}

#[test]
fn a_window_glides_to_the_whole_screen_and_back() {
    let _alone = alone();
    let (w, h) = screen();
    let (small, large) = ((500, 300, 400, 300), (0, 0, w, h));
    let ideal = Ideal::new(RED, (400, 300), (false, true));
    for (way, (_, soft)) in ALL.into_iter().zip(WAYS) {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = settled(&mut camera, small);
        for maximized in [true, false, true, false] {
            let more = if maximized {
                WS_MAXIMIZE
            } else {
                WINDOW_STYLE(0)
            };
            let to = if maximized { large } else { small };
            // In one step, as Windows does it.
            unsafe {
                SetWindowLongPtrW(
                    window.hwnd,
                    GWL_STYLE,
                    (FRAMED | WS_VISIBLE | more).0 as isize,
                )
            };
            jump(&window, to);
            let film = camera.film(ON_THE_WAY);
            let widths = film.iter().map(|(_, seen)| {
                let row = &seen.pixels[450 * seen.width..][..seen.width];
                row.iter().filter(|p| p[3] == 255).count()
            });
            let widths: Vec<_> = widths.collect();
            println!("{way:?} {maximized}: {widths:?}");
            assert!(widths.iter().filter(|w| (420..1900).contains(*w)).count() > 3);
            if maximized {
                camera.expect(&[(&window, large)]);
            } else {
                expect_look(&mut camera, &ideal, small, soft);
            }
            pump(REST);
        }
    }
}

/// A maximized window reaches a little beyond the screen, and that is not to be seen on the way.
#[test]
fn a_maximized_window_shows_only_its_frame_on_the_way() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let window = TestWindow::with(GRAY, (500, 300, 600, 400), WS_OVERLAPPEDWINDOW, NO_STYLE);
    let from = sides(frame_of(&window));
    // It may come a little later, and opens then.
    camera.film(ON_THE_WAY * 2);
    let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE;
    unsafe { SetWindowLongPtrW(window.hwnd, GWL_STYLE, style.0 as isize) };
    let (w, h) = screen();
    jump(&window, (-8, -8, w + 16, h + 16));
    let to = sides(frame_of(&window));
    let mut checked = 0;
    for (_, seen) in camera.film(ON_THE_WAY) {
        let opaque = |p: &[u8; 4]| p[3] > 250;
        let row = &seen.pixels[500 * seen.width..][..seen.width];
        let left = row.iter().position(opaque).expect("no window") as f32;
        let mut column = seen.pixels[800..].iter().step_by(seen.width);
        let top = column.position(opaque).expect("no window") as f32;
        let part = (left - from[0]) / (to[0] - from[0]);
        // Without the look and its shadow, and not there yet.
        if part > 0.1 && part < 0.99 {
            let wanted = from[1] + part * (to[1] - from[1]);
            assert!((top - wanted).abs() < 2.0, "{top} instead of {wanted}");
            checked += 1;
        }
    }
    assert!(checked > 5, "only {checked}");
}

/// Whatever happens to it on the way.
#[test]
fn a_window_can_go_on_the_way() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (a, b) = ((100, 100, 400, 300), (1300, 600, 500, 400));
    let ideal = Ideal::new(RED, (500, 400), (false, true));
    for how in ["closed", "hidden", "minimized"] {
        println!("{how}");
        let window = settled(&mut camera, a);
        jump(&window, b);
        wait_for(|| {
            let at = camera.look().and_then(|seen| seen.place_of(RED));
            (at != Some(a)).then_some(()).ok_or("it stays".into())
        });
        match how {
            "closed" => _ = unsafe { DestroyWindow(window.hwnd) },
            "hidden" => window.show(SW_HIDE),
            _ => window.show(SW_SHOWMINNOACTIVE),
        }
        camera.expect(&[]);
        if how != "closed" {
            // It is seen where it is, not on its way from where it was.
            window.show(SW_SHOWNOACTIVATE);
            expect_look(&mut camera, &ideal, b, WAYS[0].1);
        }
    }
}

/// How much of its size a window has when it begins to open.
const OPENING: f32 = 0.944272;

/// How opaque the middle of the stage is in the row and column through a point, and how far that reaches: from the left,
/// from the top, and the width and height. None while there is nothing.
fn translucent(seen: &Picture, (x, y): (i32, i32)) -> Option<(f32, Place)> {
    let alpha = |x: i32, y: i32| seen.pixels[y as usize * seen.width + x as usize][3];
    let middle = alpha(x, y);
    // What is around a window is fainter, but not by much while it is hardly there at all.
    let same = |x: i32, y: i32| alpha(x, y) as f32 > 0.8 * middle as f32;
    let (right, bottom) = (seen.width as i32, seen.height as i32);
    let left = (0..x).rev().take_while(|&x| same(x, y)).last().unwrap_or(x);
    let top = (0..y).rev().take_while(|&y| same(x, y)).last().unwrap_or(y);
    let w = (left..right).take_while(|&x| same(x, y)).count() as i32;
    let h = (top..bottom).take_while(|&y| same(x, y)).count() as i32;
    // Without the border.
    let wide = border_width();
    let place = (left - wide, top - wide, w + 2 * wide, h + 2 * wide);
    (middle > 5).then_some((middle as f32 / 255.0, place))
}

/// The stage looks at the desktop at the beginning of each frame, and that takes a while.
#[test]
fn a_window_opens_even_if_it_is_shown_while_the_stage_looks() {
    let _alone = alone();
    let place = |i: i32| (60 + i % 10 * 180, 60 + i / 10 * 150, 140, 100);
    let window = |i| {
        let window = bare_window(RED, place(i), FRAMED, NO_STYLE);
        set_look(&window, false, true);
        window
    };
    // The more there are, the longer it takes.
    let _old: Vec<_> = (0..12).map(window).collect();
    let new: Vec<_> = (12..52).map(|i| (i, window(i))).collect();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    for (_, window) in &new {
        window.show(SW_HIDE);
    }
    camera.film(Duration::from_millis(500));
    for (i, window) in &new {
        let late = Duration::from_micros(25 * (*i as u64 - 12));
        unsafe { DCompositionWaitForCompositorClock(None, 100) };
        let start = Instant::now();
        while start.elapsed() < late {
            std::hint::spin_loop();
        }
        window.show(SW_SHOWNOACTIVATE);
        let (x, y, w, h) = place(*i);
        let first = wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let alpha = seen.pixels[(y + h / 2) as usize * seen.width + (x + w / 2) as usize][3];
            (alpha > 0).then_some(alpha).ok_or("not seen".into())
        });
        assert!(first < 255, "there at once, {late:?} after the frame began");
    }
}

#[test]
fn a_window_opens_along_the_curve_in_one_frame_after_the_other() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    let middle = (800, 500);
    for way in ALL {
        // Something to be seen when the window is not.
        let small = TestWindow::new(GREEN, (0, 0, 50, 50));
        let old = bare_window(RED, at, FRAMED, NO_STYLE);
        set_look(&old, false, true);
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        // It was there when the stage came.
        let film = camera.film(Duration::from_millis(700));
        let seen: Vec<_> = film
            .iter()
            .filter_map(|(_, p)| translucent(p, middle))
            .collect();
        assert!(
            !seen.is_empty() && seen.iter().all(|s| *s == (1.0, at)),
            "{seen:?}"
        );
        old.show(SW_SHOWMINNOACTIVE);
        camera.expect(&[(&small, (0, 0, 50, 50))]);
        for how in ["new", "restored", "shown"] {
            println!("{way:?} {how}");
            if how == "restored" {
                // The new one has to close first.
                camera.expect(&[(&small, (0, 0, 50, 50))]);
            }
            let window = match how {
                "new" => &bare_window(RED, at, FRAMED, NO_STYLE),
                _ => &old,
            };
            set_look(window, false, true);
            if how == "restored" {
                window.show(SW_SHOWNOACTIVATE);
            } else if how == "shown" {
                window.show(SW_HIDE);
                camera.expect(&[(&small, (0, 0, 50, 50))]);
                window.show(SW_SHOWNOACTIVATE);
            }
            let film = camera.film(ON_THE_WAY);
            let mut off = 0;
            let seen = film
                .iter()
                .filter_map(|(t, p)| Some((t, translucent(p, middle)?)));
            let seen: Vec<_> = seen.collect();
            for (time, (opacity, place)) in &seen {
                // By the opacity one can tell how far it is.
                let part = 1.0 - (1.0 - OPENING) * (1.0 - opacity);
                let (w, h) = (at.2 as f32 * part, at.3 as f32 * part);
                let (x, y) = (middle.0 as f32 - w / 2.0, middle.1 as f32 - h / 2.0);
                let wanted = [x, y, x + w, y + h];
                let far = sides(*place)
                    .into_iter()
                    .zip(wanted)
                    .map(|(a, b)| (a - b).abs());
                let far = far.fold(0.0, f32::max);
                println!("  {time:.3}: {opacity:.3} {place:?}, off by {far:.1}");
                off += (far > 1.6) as u32;
            }
            assert!(seen.len() > 8, "seen only {} times", seen.len());
            assert!(
                off <= 1,
                "in {off} frames size and opacity do not belong together"
            );
            assert_eq!(seen.last().unwrap().1, (1.0, at));
            // The time that it takes from a third to nearly all.
            let when = |least: f32| seen.iter().find(|s| s.1.0 >= least).unwrap().0;
            let time = when(0.98) - when(0.33);
            assert!((time - 0.155).abs() < 0.03, "{time}");
        }
    }
}

/// How visible a closing window is in each frame, if its size and its colour belong to that.
fn closing(film: &[(f32, Picture)], at: Place) -> Vec<f32> {
    let middle = (at.0 + at.2 / 2, at.1 + at.3 / 2);
    let mut all = vec![];
    for (time, seen) in film {
        let Some((opacity, place)) = translucent(seen, middle) else {
            all.push(0.0);
            continue;
        };
        let part = 1.0 - (1.0 - OPENING) * (1.0 - opacity);
        let inwards = |length: i32| length as f32 * (1.0 - part) / 2.0;
        let (x, y) = (inwards(at.2), inwards(at.3));
        let mut wanted = sides(at);
        for (side, by) in wanted.iter_mut().zip([x, y, -x, -y]) {
            *side += by;
        }
        let far = sides(place).into_iter().zip(wanted);
        let far = far.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let own = [RED.2, RED.1, RED.0].map(|c| c as f32 * opacity);
        for (x, y) in [(0, 0), (-at.2 / 3, -at.3 / 3), (at.2 / 3, at.3 / 3)] {
            let (x, y) = (middle.0 + x, middle.1 + y);
            let pixel = seen.pixels[y as usize * seen.width + x as usize];
            let mut both = pixel.iter().zip(own);
            let right = both.all(|(a, b)| (*a as f32 - b).abs() <= 2.0);
            assert!(right, "{time}: {pixel:?} at {x},{y} instead of {own:?}");
        }
        // The edge cannot be found exactly while it is hardly there.
        assert!(opacity < 0.05 || far <= 2.0, "{time}: {opacity}, {place:?}");
        all.push(opacity);
    }
    all
}

#[test]
fn a_window_closes_along_the_curve_in_one_frame_after_the_other() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    for (way, busy) in [(ALL[0], false), (ALL[0], true), (ALL[1], false)] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let _other = busy.then(Restless::start);
        for how in ["closed", "hidden", "minimized"].repeat(2) {
            let window = settled(&mut camera, at);
            // Longer than there is between two pictures of it.
            pump(ON_THE_WAY);
            camera.look();
            match how {
                "closed" => drop(window),
                "hidden" => window.show(SW_HIDE),
                _ => window.show(SW_SHOWMINNOACTIVE),
            }
            let seen = closing(&camera.film(ON_THE_WAY), at);
            println!("{way:?} busy {busy} {how}: {seen:.2?}");
            assert!(seen.is_sorted_by(|a, b| a >= b));
            assert_eq!(seen.last(), Some(&0.0));
            let between = seen.iter().filter(|o| (0.02..0.98).contains(*o));
            assert!((8.0..=14.0).contains(&at_60_hz(between.count())));
            pump(ON_THE_WAY);
        }
    }
}

#[test]
fn a_window_that_comes_back_opens_from_where_it_is_seen_in_one_frame() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let window = settled(&mut camera, at);
    for (away, back) in [
        (SW_HIDE, SW_SHOWNOACTIVATE),
        (SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE),
    ] {
        pump(ON_THE_WAY);
        camera.look();
        window.show(away);
        let mut film = camera.film(Duration::from_millis(70));
        window.show(back);
        let _ = unsafe { UpdateWindow(window.hwnd) };
        film.extend(camera.film(ON_THE_WAY));
        let seen = closing(&film, at);
        println!("{seen:.2?}");
        let least = seen.iter().copied().fold(1.0, f32::min);
        assert!((0.05..0.9).contains(&least), "{least}");
        // At most what the curve does in two frames.
        assert!(seen.windows(2).all(|p| (p[0] - p[1]).abs() < 0.4));
        assert_eq!(seen.last(), Some(&1.0));
        // It is alive again.
        for color in [GREEN, RED] {
            recolour(&window, color);
            wait_for(|| {
                let now = camera.look().ok_or("no picture arrived")?.at(800, 500);
                (now == color).then_some(()).ok_or(format!("{now:?}"))
            });
        }
    }
}

#[test]
fn a_window_closes_from_where_it_glides() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (a, b) = ((100, 100, 400, 300), (1300, 100, 400, 300));
    let window = settled(&mut camera, a);
    pump(ON_THE_WAY);
    jump(&window, b);
    let mut film = camera.film(Duration::from_millis(60));
    window.show(SW_HIDE);
    film.extend(camera.film(ON_THE_WAY));
    let middle = |seen: &Picture| {
        let row = &seen.pixels[250 * seen.width..][..seen.width];
        let red = |p: &[u8; 4]| p[2] > 20 && p[2] > p[1].saturating_mul(2);
        let first = row.iter().position(red)?;
        Some((first + row.iter().rposition(red)?) as i32 / 2)
    };
    let seen: Vec<_> = film.iter().filter_map(|(_, p)| middle(p)).collect();
    println!("{seen:?}");
    let last = *seen.last().unwrap();
    assert!((320..1400).contains(&last), "it went on to {last}");
    let there = seen.iter().filter(|x| (*x - last).abs() <= 2).count();
    assert!(there > 5, "it did not stay where it was seen");
    camera.expect(&[]);
}

#[test]
fn each_animation_goes_by_its_own_settings_in_one_frame_after_the_other() {
    let _alone = alone();
    let config = Config::new(
        r#"
        [look]
        curve = "linear"
        open = { style = "slide", time = 0.4, y = 100 }
        close = { time = 0.3, size = 1, x = 200, opacity = 1 }
        move.time = 0.5
        resize = "none"
    "#,
    );
    let (at, middle) = ((300, 200, 1000, 500), (800, 450));
    let frames = |seconds: f32| (seconds * refresh_rate() as f32) as i32;
    let near = |a: i32, b: f32| (a as f32 - b).abs() <= 2.0;
    for way in ALL {
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        pump(REST);
        let window = bare_window(RED, at, FRAMED, NO_STYLE);
        set_look(&window, false, true);
        let film = camera.film(Duration::from_millis(600));
        let seen = film.iter().filter_map(|(_, p)| translucent(p, middle));
        let seen: Vec<(f32, Place)> = seen.collect();
        println!("{way:?} opening: {seen:.2?}");
        for (opacity, (x, y, w, h)) in &seen {
            let below = 100.0 * scale() * (1.0 - opacity);
            // The edge cannot be found exactly while it is hardly there.
            let is_there = near(*y, 200.0 + below) || *opacity < 0.1;
            assert!(is_there && near(*x, 300.0), "{opacity}: {x},{y}");
            assert!(*opacity < 0.1 || (*w, *h) == (1000, 500));
        }
        let between = seen.iter().filter(|(o, _)| (0.05..0.95).contains(o));
        assert!((between.count() as i32 - frames(0.36)).abs() <= 3);
        assert_eq!(seen.last(), Some(&(1.0, at)));

        settle(&mut camera, at);
        jump(&window, (800, 200, 1000, 500));
        let seen = places(&camera.film(Duration::from_millis(700)));
        println!("{way:?} moving: {seen:?}");
        let (first, last) = (seen[1], seen[seen.len() - 1]);
        for (time, (x, y, w, h)) in &seen[1..seen.len() - 1] {
            let done = first.1.0 as f32 + (time - first.0) * 1000.0;
            assert!((*x as f32 - done).abs() < 4.0, "{x} after {time} s");
            assert_eq!((*y, *w, *h), (200, 1000, 500));
        }
        assert!((frames(last.0 - first.0) - frames(0.5)).abs() <= 3);
        assert_eq!(last.1, (800, 200, 1000, 500));

        pump(REST);
        window.place((600, 100, 700, 800));
        let film = camera.film(ON_THE_WAY);
        let red = |p: &Picture| (0..1900).filter(|x| p.at(*x, 450).0 > 100).count();
        let mut seen: Vec<_> = film.iter().map(|(_, p)| red(p)).collect();
        seen.dedup();
        println!("{way:?} another size: {seen:?}");
        // DWM is a frame ahead of it.
        assert!(seen.len() <= 3);
        settle(&mut camera, (600, 100, 700, 800));

        pump(Duration::from_millis(600));
        camera.look();
        drop(window);
        let film = camera.film(Duration::from_millis(500));
        let seen = film.iter().map(|(_, p)| p.place_of(RED));
        let seen: Vec<Option<Place>> = seen.collect();
        println!("{way:?} closing: {seen:?}");
        let there = seen.iter().position(Option::is_none).unwrap();
        assert!((there as i32 - frames(0.3)).abs() <= 3);
        assert!(seen[there..].iter().all(Option::is_none));
        let across = 200.0 * scale();
        for (i, place) in seen[..there].iter().enumerate() {
            let (x, y, w, h) = place.unwrap();
            let done = i as f32 / there as f32;
            assert_eq!((y, w, h), (100, 700, 800));
            assert!((x as f32 - 600.0 - across * done).abs() < across * 0.15);
        }
        program.quit();
        assert_eq!(program.finish().1.lines().count(), 1, "it complains");
    }
}

#[test]
fn a_window_without_an_animation_comes_and_goes_at_once() {
    let _alone = alone();
    let config = Config::new("[look]\nopen = 'none'\nclose = 'none'\nmove = 'none'");
    let at = (300, 200, 1000, 600);
    for way in ALL {
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        pump(REST);
        let mut seen = |change: &mut dyn FnMut()| {
            camera.look();
            change();
            let film = camera.film(Duration::from_millis(300));
            let mut seen: Vec<_> = film
                .iter()
                .map(|(_, p)| translucent(p, (800, 500)))
                .collect();
            seen.dedup();
            println!("{way:?} {seen:.2?}");
            pump(Duration::from_millis(500));
            seen
        };
        let mut window = None;
        let come = seen(&mut || {
            let new = bare_window(RED, at, FRAMED, NO_STYLE);
            set_look(&new, false, true);
            window = Some(new);
        });
        let there = |at| Some((1.0, at));
        // What it is like until it is painted does not count.
        assert_eq!(come.last(), Some(&there(at)));
        assert!(
            come.iter()
                .flatten()
                .all(|(o, place)| (*o, *place) == (1.0, at))
        );
        let away = (500, 250, 1000, 600);
        let gone = seen(&mut || window.as_ref().unwrap().place(away));
        assert!(gone.iter().all(|s| *s == there(at) || *s == there(away)));
        assert_eq!(gone.last(), Some(&there(away)));
        let gone = seen(&mut || drop(window.take()));
        assert!(gone.iter().all(|s| *s == there(away) || s.is_none()));
        assert_eq!(gone.last(), Some(&None));
    }
}

/// Between the same windows as before, whatever these do.
#[test]
fn a_closing_window_keeps_its_place_in_the_order() {
    let _alone = alone();
    let lower = TestWindow::new(GREEN, (300, 200, 300, 600));
    let gone = bare_window(RED, (400, 300, 600, 400), FRAMED, NO_STYLE);
    set_look(&gone, false, true);
    let upper = TestWindow::new(BLUE, (700, 200, 100, 600));
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    pump(ON_THE_WAY * 2);
    gone.show(SW_HIDE);
    let (mut over, mut film) = (0, vec![]);
    for step in 0..20 {
        upper.place((700, 200 + step, 100, 600));
        film.extend(camera.film(Duration::from_millis(16)));
    }
    for (_, seen) in film {
        assert_eq!(seen.at(750, 500), BLUE);
        // The red one lies over the green one, less and less.
        let (r, g, _) = seen.at(500, 500);
        over += (r > GREEN.0 + 10 && g > RED.1 + 10) as u32;
    }
    assert!(over > 1, "seen over the lower one in {over} frames");
    camera.expect(&[
        (&upper, (700, 219, 100, 600)),
        (&lower, (300, 200, 300, 600)),
    ]);
}

#[test]
fn the_newest_picture_is_seen_closing() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let window = settled(&mut camera, (300, 200, 300, 200));
    // Twice in less time than there is between two pictures, the second time to another size.
    let at = (300, 200, 1000, 600);
    window.place((300, 200, 600, 400));
    pump(Duration::from_millis(40));
    window.place(at);
    settle(&mut camera, at);
    pump(ON_THE_WAY);
    window.show(SW_HIDE);
    let seen = closing(&camera.film(ON_THE_WAY), at);
    assert!(seen.len() > 8 && seen.last() == Some(&0.0), "{seen:?}");
}

/// Longer than it takes until the program has a new picture of a window and has looked at it.
const LOOKED_AT: Duration = Duration::from_millis(700);

/// A window that has nothing but a composition to show, like Windows Terminal. Here that is DWM's picture of another
/// window, which is out of sight.
struct Composed {
    window: TestWindow,
    picture: isize,
    _source: TestWindow,
}

impl Composed {
    fn new(at: Place) -> Self {
        let window = bare_window(RED, at, FRAMED, WS_EX_NOREDIRECTIONBITMAP);
        set_look(&window, false, true);
        // Windows are only painted while they are on the screen.
        let source = TestWindow::new(RED, at);
        source.place((0, -3000, at.2, at.3));
        let picture = unsafe { DwmRegisterThumbnail(window.hwnd, source.hwnd).unwrap() };
        let new = Self {
            window,
            picture,
            _source: source,
        };
        new.show(255);
        new
    }

    /// Has contents of this opacity from the next frame on.
    fn show(&self, opacity: u8) {
        let (_, _, right, bottom) = place_of(self.window.hwnd);
        lay(self.picture, [0, 0, right, bottom], opacity);
    }
}

/// Shows DWM's picture of a window in this part of the one that it is for.
fn lay(picture: isize, [left, top, right, bottom]: [i32; 4], opacity: u8) {
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
        rcDestination: RECT {
            left,
            top,
            right,
            bottom,
        },
        opacity,
        fVisible: TRUE,
        ..Default::default()
    };
    unsafe { DwmUpdateThumbnailProperties(picture, &properties).unwrap() };
}

/// A window that is translucent on its left and at its edges, like a browser with a blurred sidebar. The rest is red.
struct Browser {
    window: TestWindow,
    /// Of two windows that are out of sight, the red one above the other.
    pictures: [isize; 2],
    _sources: [TestWindow; 2],
}

impl Browser {
    fn new(at: Place, side: i32) -> Self {
        let window = bare_window(RED, at, FRAMED, WS_EX_NOREDIRECTIONBITMAP);
        set_look(&window, false, true);
        // Windows are only painted while they are on the screen.
        let sources = [GREEN, RED].map(|color| TestWindow::new(color, at));
        let pictures = sources.each_ref().map(|source| {
            source.place((0, -3000, at.2, at.3));
            unsafe { DwmRegisterThumbnail(window.hwnd, source.hwnd).unwrap() }
        });
        let new = Self {
            window,
            pictures,
            _sources: sources,
        };
        new.place(at, side);
        new
    }

    /// With a side as wide as that.
    fn place(&self, at: Place, side: i32) {
        const EDGE: i32 = 12;
        self.window.place(at);
        let (_, _, w, h) = at;
        lay(self.pictures[0], [0, 0, w, h], 100);
        lay(self.pictures[1], [side, EDGE, w - EDGE, h - EDGE], 255);
    }
}

/// Programs that draw with a composition take it down before they hide their window.
#[test]
fn a_window_that_loses_its_contents_first_closes_with_them_in_one_frame() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    for way in ALL {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        for how in ["closed", "hidden"].repeat(2) {
            let composed = Composed::new(at);
            settle(&mut camera, at);
            pump(LOOKED_AT);
            camera.look();
            composed.show(0);
            // Without them for a frame or two.
            let mut film = camera.film(Duration::from_millis(25));
            match how {
                "closed" => drop(composed),
                _ => composed.window.show(SW_HIDE),
            }
            film.extend(camera.film(ON_THE_WAY));
            let seen = closing(&film, at);
            println!("{way:?} {how}: {seen:.2?}");
            assert!(seen.is_sorted_by(|a, b| a >= b));
            assert_eq!(seen.last(), Some(&0.0));
            let between = seen.iter().filter(|o| (0.02..0.98).contains(*o));
            assert!((8.0..=14.0).contains(&at_60_hz(between.count())));
        }
    }
}

#[test]
fn nothing_old_shines_through_a_window() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    for way in ALL {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let composed = Composed::new(at);
        settle(&mut camera, at);
        for opacity in [255, 128, 0, 255, 0, 128] {
            composed.show(opacity);
            camera.film(LOOKED_AT); // Or it would run out of buffers.
            let seen = camera.look().unwrap();
            let [.., alpha] = seen.pixels[500 * seen.width + 800];
            println!("{way:?}: {opacity} is seen as {alpha}");
            assert!(alpha.abs_diff(opacity) <= 1);
        }
    }
}

/// Neither at its corners, nor where it is always translucent, nor where it has just become so.
#[test]
fn nothing_old_shines_through_the_sides_of_a_window() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    for way in [ALL[0], ALL[1], &[], &["--no-xray"], &["--no-interop"]] {
        // The first one has no pictures to lay below windows.
        let [without, with] = [&["--no-motion"][..], &[]].map(|more| {
            let program = Program::with_motion(&[way, more].concat());
            let mut camera = Camera::on(&program);
            let whole = bare_window(RED, (40, 40, 220, 900), FRAMED, NO_STYLE);
            set_look(&whole, false, true);
            let browser = Browser::new(at, 100);
            [100, 400].map(|side| {
                browser.place(at, side);
                camera.film(LOOKED_AT); // Or it would run out of buffers.
                camera.look().unwrap().clone()
            })
        });
        for (seen, wanted) in with.iter().zip(&without) {
            save(seen);
            let same = difference(seen, wanted);
            assert!(same.is_ok(), "{way:?}: {}", same.unwrap_err());
        }
    }
}

/// DWM shows a window smaller a frame before the program can do anything about it.
#[test]
fn a_window_that_becomes_narrower_is_not_cut_in_one_frame() {
    let _alone = alone();
    const SIDE: i32 = 150;
    let place = |i: usize, w: i32| {
        let i = i as i32;
        (40 + 940 * (i % 2), 40 + 200 * (i / 2), w, 170)
    };
    let (large, small) = (880, 500);
    for way in ALL {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let whole = [0, 1, 2, 3].map(|i| {
            let window = bare_window(RED, place(i, large), FRAMED, NO_STYLE);
            set_look(&window, false, true);
            window
        });
        let browsers = [4, 5, 6, 7].map(|i| Browser::new(place(i, large), SIDE));
        let to = |i: usize, w: i32| match i {
            0..4 => jump(&whole[i], place(i, w)),
            _ => browsers[i - 4].place(place(i, w), SIDE),
        };
        camera.film(LOOKED_AT);
        let mut cut = [vec![], vec![]];
        for round in 0..4 {
            for i in 0..8 {
                // Late in a frame, at any moment.
                let part = 0.5 + (4 * round + i % 4) as f32 / 32.0;
                unsafe { DCompositionWaitForCompositorClock(None, 100) };
                let (begin, late) = (Instant::now(), part / refresh_rate() as f32);
                while begin.elapsed().as_secs_f32() < late {}
                to(i, small);
                let (left, top, w, h) = place(i, large);
                let is_red = |seen: &Picture, x: i32| {
                    let (r, g, _) = seen.at(x, top + h / 2);
                    r > g.saturating_add(60)
                };
                let film = camera.film(Duration::from_millis(80));
                let red = |(_, seen): &(f32, Picture)| {
                    let row = left..left + w;
                    row.filter(|&x| is_red(seen, x)).count()
                };
                let wide: Vec<usize> = film.iter().map(red).collect();
                if wide.windows(2).any(|w| w[0] + 20 < w[1]) {
                    cut[i / 4].push(part);
                }
            }
            for i in 0..8 {
                to(i, large);
            }
            camera.film(LOOKED_AT + ON_THE_WAY);
        }
        println!("{way:?}: cut when they changed at these parts of a frame: {cut:.2?}");
        assert!(cut.iter().all(|all| all.is_empty()), "{cut:.2?}");
    }
}

/// How much of each frame is still red in the middle of a window that has turned from red to blue.
fn still_red(film: &[(f32, Picture)], at: (i32, i32)) -> Vec<f32> {
    still(film, at, [RED, BLUE])
}

fn still(film: &[(f32, Picture)], (x, y): (i32, i32), [old, new]: [Rgb; 2]) -> Vec<f32> {
    let each = film.iter().map(|(time, seen)| {
        let now = seen.at(x, y);
        let red = (now.0 as f32 - new.0 as f32) / (old.0 as f32 - new.0 as f32);
        for (now, old, new) in [(now.1, old.1, new.1), (now.2, old.2, new.2)] {
            let both = old as f32 * red + new as f32 * (1.0 - red);
            assert!((now as f32 - both).abs() < 4.0, "{time}: {now}, not {both}");
        }
        red
    });
    each.collect()
}

#[test]
fn old_contents_give_way_to_new_ones_in_one_frame_after_the_other() {
    let _alone = alone();
    let (small, large) = ((300, 200, 600, 400), (300, 200, 1100, 800));
    let middle = (500, 350);
    // Swaps red and blue. A picture that did not go through it would show.
    let shader = ShaderFile::new("swapped", "return Picture[at.xy].bgra;");
    let through = ["--no-glass", "--shader", shader.path()];
    for (way, busy) in [
        (ALL[0], false),
        (ALL[0], true),
        (ALL[1], false),
        (&through, false),
        (&through, true),
    ] {
        let swapped = way == through;
        let seen_as = |(r, g, b): Rgb| if swapped { (b, g, r) } else { (r, g, b) };
        let colors = [RED, BLUE].map(seen_as);
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let _other = busy.then(Restless::start);
        let window = bare_window(RED, small, FRAMED, NO_STYLE);
        set_look(&window, false, true);
        settle_as(&mut camera, colors[0], small);
        for to in [large, small, large, small] {
            recolour(&window, RED);
            pump(Duration::from_millis(700));
            camera.look();
            window.place(to);
            recolour(&window, BLUE);
            let _ = unsafe { UpdateWindow(window.hwnd) };
            let film = camera.film(ON_THE_WAY);
            let red = still(&film, middle, colors);
            println!("{way:?} busy {busy}: {red:.2?}");
            // The old contents cover all of the new ones at first.
            let covered = red.iter().take_while(|r| **r > 0.99).count();
            assert!(at_60_hz(covered) >= 3.0);
            for (_, seen) in &film[..covered] {
                let mut above_the_other = seen.pixels[..1000 * seen.width].iter().enumerate();
                let is_old = |p: &[u8; 4]| {
                    let (more, less) = if swapped { (p[0], p[2]) } else { (p[2], p[0]) };
                    less <= more.saturating_add(2)
                };
                // Where there were no old ones, the new ones are seen at once, and where the end of a window was that grows.
                let ((left, top, w, h), end) = match to == large {
                    true => (small, (20.0 * scale()) as i32),
                    false => (large, 0),
                };
                let less = border_width() + end;
                let (right, bottom) = (left + w - less, top + h - less);
                let is_there = |at: usize| {
                    let (x, y) = ((at % seen.width) as i32, (at / seen.width) as i32);
                    x < right && y < bottom
                };
                if let Some((at, p)) = above_the_other.find(|(at, p)| is_there(*at) && !is_old(p)) {
                    save(seen);
                    panic!("{p:?} at {},{}", at % seen.width, at / seen.width);
                }
            }
            assert!(red.is_sorted_by(|a, b| a + 0.01 >= *b));
            // Two steps of the curve at most.
            assert!(red.windows(2).all(|p| p[0] - p[1] < 0.5 * p[0] + 0.05));
            assert!(red.last().unwrap().abs() < 0.01);
        }
        // Nothing covers one that only moves.
        recolour(&window, RED);
        pump(Duration::from_millis(700));
        camera.look();
        window.place((320, 210, 600, 400));
        recolour(&window, BLUE);
        let _ = unsafe { UpdateWindow(window.hwnd) };
        let red = still(&camera.film(ON_THE_WAY), middle, colors);
        println!("moved: {red:.2?}");
        assert!(red.iter().all(|r| r.abs() < 0.01 || (r - 1.0).abs() < 0.01));
        assert!(red.iter().filter(|r| **r > 0.5).count() <= 3);
    }
}

#[test]
fn no_window_is_left_out_when_many_jump_at_once_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let place = |i: i32, w: i32| (20 + 460 * i, 100, w, w);
    let windows: Vec<_> = (0..4)
        .map(|i| bare_window(RED, place(i, 200), FRAMED, NO_STYLE))
        .collect();
    for window in &windows {
        set_look(window, false, true);
    }
    for w in [440, 200, 440, 200] {
        for window in &windows {
            recolour(window, RED);
        }
        pump(Duration::from_millis(700));
        camera.look();
        for (i, window) in windows.iter().enumerate() {
            window.place(place(i as i32, w));
        }
        for window in &windows {
            recolour(window, BLUE);
            let _ = unsafe { UpdateWindow(window.hwnd) };
        }
        let film = camera.film(ON_THE_WAY);
        for i in 0..4 {
            let red = still_red(&film, (100 + 460 * i, 200));
            println!("{w} {i}: {red:.2?}");
            assert!(red.iter().take_while(|r| **r > 0.99).count() >= 3);
            assert!(red.last().unwrap().abs() < 0.01);
        }
    }
}

/// Two pictures one over the other let as much through as one.
#[test]
fn a_window_stays_as_translucent_while_it_has_two_contents() {
    let _alone = alone();
    for only in [false, true] {
        let window = bare_window(RED, (300, 200, 600, 400), FRAMED, NO_STYLE);
        set_look(&window, false, true);
        let program = Program::with_motion(xray(only));
        let mut camera = Camera::on(&program);
        let before = camera.film(ON_THE_WAY * 3);
        let before = before.last().unwrap().1.at(500, 350);
        assert_ne!(before, RED);
        window.place((300, 200, 1100, 800));
        for (time, seen) in camera.film(ON_THE_WAY) {
            let (r, g, b) = seen.at(500, 350);
            let far = [(r, before.0), (g, before.1), (b, before.2)];
            let far = far.map(|(a, b)| a.abs_diff(b)).into_iter().max().unwrap();
            assert!(far <= 2, "{time}: {:?}, not {before:?}", (r, g, b));
        }
    }
}

#[test]
fn a_window_can_jump_or_go_while_it_has_two_contents() {
    let _alone = alone();
    let (small, large) = ((300, 200, 600, 400), (300, 200, 1100, 800));
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    // Before and after there is a picture of the new contents.
    for wait in [60, 200] {
        for goes in [false, true] {
            let window = settled(&mut camera, small);
            pump(ON_THE_WAY * 2);
            window.place(large);
            pump(Duration::from_millis(wait));
            if goes {
                camera.look();
                window.show(SW_HIDE);
                closing_colours(&camera.film(ON_THE_WAY));
                camera.expect(&[]);
            } else {
                window.place((300, 200, 900, 500));
                recolour(&window, BLUE);
                let film = camera.film(ON_THE_WAY);
                let red = still_red(&film, (500, 350));
                println!("{red:.2?}");
                assert!(red.is_sorted_by(|a, b| a + 0.01 >= *b));
                let seen = film.last().unwrap().1.place_of(BLUE);
                assert_eq!(seen, Some((300, 200, 900, 500)));
            }
            drop(window);
            camera.expect(&[]);
        }
    }
}

/// Some programs show an empty window for a while after each change of its size.
#[test]
fn an_empty_window_does_not_cover_its_contents() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    // Until there is a picture of its new contents.
    for wait in [20, 70] {
        let window = settled(&mut camera, (300, 200, 600, 400));
        pump(ON_THE_WAY);
        recolour(&window, GREEN);
        jump(&window, (300, 200, 1100, 800));
        pump(Duration::from_millis(150));
        recolour(&window, BLUE);
        let _ = unsafe { UpdateWindow(window.hwnd) };
        pump(Duration::from_millis(wait));
        camera.look();
        jump(&window, (300, 200, 1000, 700));
        let film = camera.film(ON_THE_WAY);
        let red = still_red(&film, (500, 350));
        println!("{red:.2?}");
        assert!(red.is_sorted_by(|a, b| a + 0.01 >= *b));
        drop(window);
        camera.expect(&[]);
    }
}

/// A window at rest with red contents, of which there is a picture.
fn red_again(camera: &mut Camera, window: &TestWindow) {
    recolour(window, RED);
    pump(LOOKED_AT);
    camera.look();
}

/// Some window managers do that to have it painted.
#[test]
fn a_window_that_is_only_nudged_does_not_stand_still_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let (x, y, w, h) = (300, 200, 1000, 600);
    let window = settled(&mut camera, (x, y, w, h));
    for _ in 0..3 {
        red_again(&mut camera, &window);
        recolour(&window, BLUE);
        jump(&window, (x, y, w - 1, h));
        pump(Duration::from_millis(10));
        jump(&window, (x, y, w, h));
        let film = camera.film(ON_THE_WAY);
        let red = still_red(&film, (x + w / 2, y + h / 2));
        println!("{red:.2?}");
        let until = |least: f32| {
            let at = red.iter().position(|r| *r < least).expect("they stay");
            film[at].0 - film[0].0
        };
        let (fades, gone) = (until(0.98), until(0.05));
        println!("fades after {fades:.3} s, gone after {gone:.3} s");
        // What it paints has some time to come, and then that is soon seen.
        assert!(fades > 0.03 && gone < 0.15);
    }
}

/// Somebody else brings a window to another size step by step. It is empty from the first one on, and paints only after
/// the last one.
#[test]
fn an_empty_window_is_not_seen_while_its_size_changes_in_one_frame() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    let through = ["--no-glass", "--shader", shader.path()];
    for way in [ALL[0], ALL[1], &through] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = settled(&mut camera, (100, 200, 900, 600));
        for (from, to) in [(900, 1300), (1300, 900)] {
            red_again(&mut camera, &window);
            let (mut step, mut painted) = (0, false);
            let film = camera.film_while(Duration::from_millis(800), |now| {
                let next = (now.as_millis() as i32 / 17 + 1).min(12);
                if next > step {
                    let left = (1.0 - next as f32 / 12.0).powi(3);
                    window.place((100, 200, to + ((from - to) as f32 * left) as i32, 600));
                    if step == 0 {
                        recolour(&window, GREEN);
                    }
                    let _ = unsafe { UpdateWindow(window.hwnd) };
                    step = next;
                } else if !painted && now > Duration::from_millis(11 * 17 + 40) {
                    recolour(&window, BLUE);
                    painted = true;
                }
            });
            let green = film.iter().map(|(_, seen)| seen.at(500, 500).1);
            let empty = green.filter(|g| *g > BLUE.1 + 4).count();
            println!("{way:?} to {to}: {empty} of {} are empty", film.len());
            assert_eq!(empty, 0);
            let red = still_red(&film, (500, 500));
            println!("{red:.2?}");
            assert!(red.is_sorted_by(|a, b| a + 0.01 >= *b));
            assert!(red[0] > 0.99 && red.last().unwrap().abs() < 0.01);
        }
    }
}

/// A window that gets another size as a browser does: at first there still are the old contents, with a few pixels more
/// beside them, then there is nothing, and only then it is painted.
fn painted_late(
    camera: &mut Camera,
    window: &TestWindow,
    (from, to): (Place, Place),
    paint: impl Fn(),
) -> Vec<(f32, Picture)> {
    draw_lines(window, RED);
    pump(LOOKED_AT);
    camera.look();
    let (empty, mut step, mut next) = (GREEN, 0, Duration::ZERO);
    // Longer than two frames, or DWM may never draw the empty window, and nobody could know of it.
    let between = (2.5 / refresh_rate() as f32).max(0.03);
    camera.film_while(ON_THE_WAY * 2, |now| {
        if now < next {
            return;
        }
        next = now + Duration::from_secs_f32(between);
        match step {
            0 => {
                stop_painting(window);
                window.place(to);
                window.paint(empty, (from.2, 0, to.2 - from.2, to.3));
                window.paint(dark(RED), (from.2, 0, 6 * scale() as i32, to.3));
            }
            1 => window.paint(empty, (0, 0, to.2, to.3)),
            2 => paint(),
            _ => {}
        }
        step += 1;
    })
}

#[test]
fn what_is_new_in_a_window_does_not_go_again_in_one_frame() {
    let _alone = alone();
    for way in ALL {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let (small, large) = ((300, 200, 700, 600), (300, 200, 1100, 600));
        let window = settled(&mut camera, small);
        let film = painted_late(&mut camera, &window, (small, large), || {
            draw_lines(&window, BLUE);
            let _ = unsafe { UpdateWindow(window.hwnd) };
        });
        // Between two lines, where there was nothing of it before.
        let film: Vec<_> = film.iter().map(|(_, seen)| seen.at(1030, 510)).collect();
        println!("{way:?}: {film:?}");
        assert!(film.iter().all(|c| c.1 < 100), "it is seen empty");
        let is_new = |c: &Rgb| c.2 > 150;
        let begin = film.iter().position(is_new).expect("it does not come");
        assert!(film[begin..].iter().all(is_new), "it goes again");
    }
}

/// There is much less in it than before.
#[test]
fn a_window_that_was_empty_has_its_new_contents_in_time() {
    let _alone = alone();
    for way in ALL {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let (large, small) = ((300, 200, 1100, 600), (300, 200, 700, 600));
        let window = settled(&mut camera, large);
        let film = painted_late(&mut camera, &window, (large, small), || {
            recolour(&window, BLUE);
            let _ = unsafe { UpdateWindow(window.hwnd) };
            for at in [100, 200] {
                window.paint(dark(BLUE), (at, 0, 20, 600));
                window.paint(dark(BLUE), (0, at, 700, 20));
            }
        });
        // How much of the old ones is left. What is empty has as little of that colour as what is new.
        let all = (RED.0 - BLUE.0) as f32;
        let left = |seen: &Picture| (seen.at(650, 510).0 as f32 - BLUE.0 as f32) / all;
        let red: Vec<_> = film.iter().map(|(_, seen)| left(seen)).collect();
        println!("{way:?}: {red:.2?}");
        let gone = red.iter().position(|r| *r < 0.01).expect("they stay");
        let time = film[gone].0 - film[0].0;
        println!("gone after {time:.3} s");
        // Together with the animation, which takes 0.25 s, and not only after it.
        assert!(time < TIME + 3.0 / refresh_rate() as f32);
    }
}

/// How long all of the old contents are seen, and any of them, of a window that turns blue and gets another size every
/// so many milliseconds.
fn old_ones(camera: &mut Camera, window: &TestWindow, every: u128) -> (f32, f32) {
    let mut step = 0;
    let film = camera.film_while(Duration::from_millis(1200), |now| {
        let next = now.as_millis() / every + 1;
        if next > step {
            window.place((300, 200, 700 + next as i32 % 10 * 40, 600));
            if step == 0 {
                recolour(window, BLUE);
            }
            let _ = unsafe { UpdateWindow(window.hwnd) };
            step = next;
        }
    });
    let red = still_red(&film, (500, 500));
    println!("every {every} ms: {red:.2?}");
    assert!(red.is_sorted_by(|a, b| a + 0.01 >= *b), "they come back");
    let until = |least: f32| {
        let at = red.iter().position(|r| *r < least).expect("they stay");
        film[at].0 - film[0].0
    };
    let both = (until(0.99), until(0.01));
    println!(
        "all of the old ones for {:.3} s, some for {:.3} s",
        both.0, both.1
    );
    both
}

#[test]
fn a_window_that_never_rests_is_seen_after_half_a_second_in_one_frame() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    let through = ["--no-glass", "--shader", shader.path()];
    for way in [ALL[0], ALL[1], &through] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = settled(&mut camera, (300, 200, 700, 600));
        // In the second case, each change is a jump of its own.
        for every in [17, 70] {
            window.place((300, 200, 700, 600));
            red_again(&mut camera, &window);
            println!("{way:?}");
            let (all, some) = old_ones(&mut camera, &window, every);
            // It takes some frames until anything is seen, and one more with a shader.
            let late = 6.0 / refresh_rate() as f32;
            assert!((0.42..0.5 + late).contains(&all) && some < 0.7 + late);
        }
    }
}

#[test]
fn without_a_snapshot_new_contents_are_seen_as_they_come_in_one_frame() {
    let _alone = alone();
    let config = Config::new("[look]\nresize = { snapshot = false }");
    let shader = ShaderFile::new("same", SAME);
    let without = ["--no-glass", "--config", config.path()];
    let through = [&without[..], &["--shader", shader.path()]].concat();
    for way in [&without[..], &through] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = settled(&mut camera, (300, 200, 600, 400));
        for to in [(300, 200, 1100, 800), (300, 200, 600, 400)] {
            red_again(&mut camera, &window);
            window.place(to);
            recolour(&window, BLUE);
            let _ = unsafe { UpdateWindow(window.hwnd) };
            let red = still_red(&camera.film(ON_THE_WAY), (500, 350));
            println!("{way:?}: {red:.2?}");
            assert!(red.iter().all(|r| r.abs() < 0.01 || (r - 1.0).abs() < 0.01));
            assert!(red.iter().filter(|r| **r > 0.5).count() <= 3);
        }
    }
}

/// The user has to see what he does, even if there still are old contents when he begins.
#[test]
fn a_drag_does_not_keep_the_old_contents_in_one_frame() {
    let _alone = alone();
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    let window = settled(&mut camera, (300, 200, 1100, 600));
    red_again(&mut camera, &window);
    window.place((300, 200, 700, 600));
    recolour(&window, BLUE);
    let _ = unsafe { UpdateWindow(window.hwnd) };
    pump(Duration::from_millis(50));
    let tell = |event| unsafe { NotifyWinEvent(event, window.hwnd, OBJID_WINDOW.0, 0) };
    tell(EVENT_SYSTEM_MOVESIZESTART);
    let (_, some) = old_ones(&mut camera, &window, 17);
    tell(EVENT_SYSTEM_MOVESIZEEND);
    assert!(some < 0.25);
}

/// All that is seen in the middle of a red window has its colour, more or less of it.
fn closing_colours(film: &[(f32, Picture)]) {
    for (time, seen) in film {
        let [b, g, r, a] = seen.pixels[350 * seen.width + 500];
        let part = a as f32 / 255.0;
        for (now, own) in [(r, RED.0), (g, RED.1), (b, RED.2)] {
            let far = (now as f32 - own as f32 * part).abs();
            assert!(far <= 2.0, "{time}: {:?}", [b, g, r, a]);
        }
    }
}

/// DWM's picture of such a window has the invisible borders that one drags, the kept one has not.
#[test]
fn the_kept_picture_lies_where_the_live_one_was() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    // The sides of the red in the middle row, and those in the middle column.
    let red = |seen: &Picture| {
        let is_red = |x: usize, y: usize| {
            let [b, g, r, a] = seen.pixels[y * seen.width + x];
            a > 20
                && r as i32 > 3 * b as i32
                && r as i32 > 3 * g as i32
                && r as f32 > 0.7 * a as f32
        };
        let row: Vec<_> = (0..seen.width).filter(|&x| is_red(x, 500)).collect();
        let column: Vec<_> = (0..seen.height).filter(|&y| is_red(800, y)).collect();
        let ends = |line: &[usize]| Some([*line.first()? as i32, *line.last()? as i32]);
        Some([ends(&row)?, ends(&column)?])
    };
    let known = || TestWindow::with(RED, at, WS_OVERLAPPEDWINDOW, NO_STYLE);
    // Windows draws this one larger than its program does.
    let (x, y, w, h) = at;
    let its_own = |v: i32| (v as f32 / scale()).round() as i32;
    let small = (its_own(x), its_own(y), its_own(w), its_own(h));
    let enlarged = || TestWindow::enlarged(RED, small, WS_OVERLAPPEDWINDOW);
    let shader = ShaderFile::new("same", SAME);
    for (way, new) in [
        (ALL[0], &known as &dyn Fn() -> TestWindow),
        (ALL[0], &enlarged),
        (&["--no-glass", "--shader", shader.path()], &enlarged),
    ] {
        let window = new();
        set_look(&window, false, true);
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        pump(ON_THE_WAY * 2);
        let before = red(camera.look().unwrap()).unwrap();
        window.show(SW_HIDE);
        let film = camera.film(ON_THE_WAY);
        // One of the first frames, when it has hardly shrunk.
        let kept = film
            .iter()
            .find(|(_, p)| p.pixels[500 * p.width + 800][3] < 250);
        let kept = red(&kept.unwrap().1).unwrap();
        println!("{before:?}, then {kept:?}");
        let far = before.iter().flatten().zip(kept.iter().flatten());
        assert!(far.into_iter().all(|(a, b)| (a - b).abs() <= 3));
    }
}

/// Nothing is kept of a window that is only out of sight, or that nobody may have a picture of. One that is hardly there
/// may have one or not.
#[test]
fn not_every_window_closes() {
    let _alone = alone();
    let at = (300, 200, 1000, 600);
    let program = Program::with_motion(ALL[0]);
    let mut camera = Camera::on(&program);
    for why in ["parked", "protected", "new"] {
        let window = bare_window(RED, at, FRAMED, NO_STYLE);
        set_look(&window, false, true);
        if why == "protected" {
            unsafe { SetWindowDisplayAffinity(window.hwnd, WDA_EXCLUDEFROMCAPTURE).unwrap() };
            pump(ON_THE_WAY * 2);
        } else if why == "parked" {
            settle(&mut camera, at);
            pump(ON_THE_WAY);
        } else {
            pump(Duration::from_millis(30));
        }
        camera.look();
        if why == "parked" {
            window.place((-32768, -32768, 1000, 600));
        } else {
            drop(window);
        }
        let film = camera.film(ON_THE_WAY);
        let seen = film.iter().filter_map(|(_, p)| translucent(p, (800, 500)));
        let seen: Vec<_> = seen.map(|s| s.0).collect();
        println!("{why}: {seen:?}");
        assert!(why == "new" || seen.len() <= 2);
        camera.expect(&[]);
    }
}

/// How many updates a program makes in two seconds, while a window jumps so many times, and then goes if it did.
fn updates(jumps: i32) -> i32 {
    let window = bare_window(RED, (100, 100, 400, 300), FRAMED, NO_STYLE);
    let program = Program::with_motion(&["--seconds", "2"]);
    pump(Duration::from_millis(500));
    for i in 1..=jumps {
        window.place((100 + 300 * i, 100, 400 + 100 * i, 300));
        pump(Duration::from_millis(300));
    }
    if jumps > 0 {
        window.show(SW_HIDE);
    }
    let (_, text) = program.finish();
    let updates = text.split("updates ").nth(1);
    let updates = updates.and_then(|t| t.split(',').next());
    updates.and_then(|n| n.parse().ok()).expect(&text)
}

#[test]
fn the_program_rests_when_all_have_arrived() {
    let _alone = alone();
    let (none, two) = (updates(0), updates(2));
    println!("{none} updates, and {two} with two jumps and a closing");
    // Four a second for the poll, and a few at the start.
    assert!(none < 25, "{none}");
    let most = 3.0 * TIME * refresh_rate() as f32 * 1.3;
    assert!((two - none) as f32 <= most, "{two}, but {none} without");
    assert!(two - none > 20, "{two}, and {none} without");
}
