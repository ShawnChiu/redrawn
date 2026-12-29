//! Checks what program windows let through, on cloaked windows.
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use support::ideal::{CORNER, Outline, RADIUS, dwms_line};
use support::*;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Dwm::DWMWCP_ROUND;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

/// It lies on the stage as well, where windows can blur it.
#[test]
fn the_wallpaper_lies_below_all_windows() {
    let _alone = alone();
    let (w, h) = screen();
    let at = (100, 100, 400, 300);
    let red = TestWindow::new(RED, at);
    let mut program = Program::with_glass(&[]);
    let mut camera = Camera::on(&program);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
    // The desktop reaches over other monitors too, here one to the left.
    let wide = (-w, 0, 2 * w, h);
    program.desk.place(wide);
    camera.expect(&[(&red, at), (&program.desk, wide)]);
    // Explorer closes and starts again.
    program.desk.show(SW_HIDE);
    program.expect_shown(false);
    program.desk = Program::new_desk(YELLOW);
    program.expect_shown(true);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
    // Or so fast that nobody sees it gone.
    program.desk = Program::new_desk(BLUE);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
}

/// The description, written down a second time.
const DARK: f32 = 0.92;
const LIGHT: f32 = 0.95;
const BLUR: f32 = 20.0;
const SATURATION: f32 = 1.8;

const NO_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);
/// How much of its colour a window keeps that is not active.
const INACTIVE_COLOUR: f32 = 0.5;

const AT: Place = (300, 200, 400, 300);

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// How far DWM's blur may be from the calculated one. It is further off next to an edge of the
/// glass when a hard change of colour lies about 15 pixels from it.
const CLOSE: f32 = 7.0;

fn floats((r, g, b): Rgb) -> [f32; 3] {
    [r, g, b].map(|c| c as f32)
}

/// With this much of its colour left, by Direct2D's definition.
fn with_colour([r, g, b]: [f32; 3], left: f32) -> [f32; 3] {
    let gray = 0.213 * r + 0.715 * g + 0.072 * b;
    [r, g, b].map(|c| gray + (c - gray) * left)
}

/// What a rectangle of `behind` looks like through the glass, row by row in RGB.
fn through(behind: &Picture, at: Place) -> Vec<[f32; 3]> {
    blurred(behind, at, at)
}

/// The same with xray: the whole wallpaper is blurred, whatever the window covers.
fn through_xray(behind: &Picture, at: Place) -> Vec<[f32; 3]> {
    blurred(
        behind,
        at,
        (0, 0, behind.width as i32, behind.height as i32),
    )
}

/// Only what is in `all` counts. Beyond its edges it is taken to go on mirrored.
fn blurred(behind: &Picture, (left, top, w, h): Place, all: Place) -> Vec<[f32; 3]> {
    let sigma = BLUR * scale();
    let reach = (4.0 * sigma) as i32;
    let weight = |d: i32| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp();
    let weights: Vec<f32> = (-reach..=reach).map(weight).collect();
    let sum: f32 = weights.iter().sum();
    let mirrored = |at: i32, from: i32, size: i32| {
        let at = (at - from).rem_euclid(2 * size);
        from + at.min(2 * size - 1 - at)
    };
    let mix = |pixel: &dyn Fn(i32) -> [f32; 3]| {
        let mut mixed = [0.0; 3];
        for (weight, d) in weights.iter().zip(-reach..) {
            for (to, from) in mixed.iter_mut().zip(pixel(d)) {
                *to += from * weight / sum;
            }
        }
        mixed
    };
    // Across first, for all rows that the ones wanted are mixed from.
    let (first, last) = (
        (top - reach).max(all.1),
        (top + h + reach).min(all.1 + all.3),
    );
    let mut rows = Vec::with_capacity((w * (last - first)) as usize);
    for y in first..last {
        for x in left..left + w {
            rows.push(mix(&|d| {
                floats(behind.at(mirrored(x + d, all.0, all.2), y))
            }));
        }
    }
    let mut now = Vec::with_capacity((w * h) as usize);
    for y in top..top + h {
        for x in 0..w {
            now.push(mix(&|d| {
                rows[((mirrored(y + d, all.1, all.3) - first) * w + x) as usize]
            }));
        }
    }
    for pixel in &mut now {
        *pixel = with_colour(*pixel, SATURATION).map(|c| c.clamp(0.0, 255.0));
    }
    now
}

/// How much `seen` differs inside a window from what `wanted` makes of the glass at a pixel. Leaves
/// out the border and the corners, which are not the glass's.
fn difference_inside(
    seen: &Picture,
    window: Place,
    glass: &[[f32; 3]],
    glass_at: Place,
    allowed: f32,
    wanted: impl Fn([f32; 3], i32, i32) -> [f32; 3],
) -> Result<(), String> {
    let (left, top, w, h) = window;
    let corner = (13.0 * scale()).ceil() as i32;
    // Where DWM gives a window its line, a hollow one has a shade next to it as well.
    let line = dwms_line() + 2;
    for y in top.max(glass_at.1)..(top + h).min(glass_at.1 + glass_at.3) {
        for x in left.max(glass_at.0)..(left + w).min(glass_at.0 + glass_at.2) {
            let across = (x - left).min(left + w - 1 - x);
            let down = (y - top).min(top + h - 1 - y);
            if across.min(down) < line || across.max(down) < corner {
                continue;
            }
            let through = glass[((y - glass_at.1) * glass_at.2 + x - glass_at.0) as usize];
            let wanted = wanted(through, x, y);
            let (r, g, b) = seen.at(x, y);
            let off = [r, g, b].into_iter().zip(wanted).map(|(a, b)| a as f32 - b);
            if off.map(f32::abs).fold(0.0, f32::max) > allowed {
                return Err(format!("{:?} instead of {wanted:?} at {x},{y}", (r, g, b)));
            }
        }
    }
    Ok(())
}

/// A program window that is nothing but a hole, so that all that shows inside its border is glass.
fn hollow(at: Place) -> TestWindow {
    // Black, for then its outline has the same colour.
    let window = bare_window((0, 0, 0), at, FRAMED, WS_EX_LAYERED);
    unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 0, LWA_COLORKEY).unwrap() };
    window
}

/// Waits until the stage shows these windows over the wallpaper.
fn picture_of(camera: &mut Camera, program: &Program, scene: &[(&TestWindow, Place)]) -> Picture {
    let (w, h) = screen();
    let desk = [(&program.desk, (0, 0, w, h))];
    camera.expect(&[scene, &desk].concat());
    camera.look().unwrap().clone()
}

/// `PATCHES` as windows, or on the wallpaper, and a picture of them.
fn patched(
    camera: &mut Camera,
    program: &Program,
    on_wallpaper: bool,
) -> (Vec<TestWindow>, Picture) {
    if on_wallpaper {
        for (color, at) in PATCHES {
            program.desk.paint(color, at);
        }
        expect_pixel(camera, (1000, 500), GREEN);
        return (vec![], camera.look().unwrap().clone());
    }
    let patches = patches();
    let behind = picture_of(camera, program, &placed(&patches));
    (patches, behind)
}

/// Waits until a hollow window shows `behind` through its glass.
fn expect_glass(camera: &mut Camera, behind: &Picture, at: Place) {
    expect_through(through, camera, behind, at);
}

/// What the glass makes of what is behind a window.
type Through = fn(&Picture, Place) -> Vec<[f32; 3]>;

fn expect_through(through: Through, camera: &mut Camera, behind: &Picture, at: Place) {
    let (left, top) = (at.0.max(0), at.1.max(0));
    let right = (at.0 + at.2).min(behind.width as i32);
    let bottom = (at.1 + at.3).min(behind.height as i32);
    let on_screen = (left, top, right - left, bottom - top);
    let glass = through(behind, on_screen);
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        difference_inside(seen, at, &glass, on_screen, CLOSE, |glass, _, _| glass)
    });
    save(camera.look().unwrap());
}

/// Windows that lie partly under `AT` and beside it.
const PATCHES: [(Rgb, Place); 3] = [
    (BLUE, (550, 300, 300, 150)),
    (YELLOW, (360, 100, 100, 220)),
    (GREEN, (200, 440, 1000, 200)),
];

fn patches() -> Vec<TestWindow> {
    let make = |(color, at): (Rgb, Place)| TestWindow::new(color, at);
    PATCHES.into_iter().map(make).collect()
}

/// As they are to be given to `picture_of`: the last one is the uppermost.
fn placed(patches: &[TestWindow]) -> Vec<(&TestWindow, Place)> {
    let places = PATCHES.map(|(_, at)| at);
    patches.iter().zip(places).rev().collect()
}

fn expect_pixel(camera: &mut Camera, (x, y): (i32, i32), color: Rgb) {
    wait_for(|| match camera.look().map(|p| p.at(x, y)) {
        Some(seen) if seen == color => Ok(()),
        other => Err(format!("{other:?} instead of {color:?} at {x},{y}")),
    });
    pump(Duration::from_millis(100));
}

/// No other colour here is near it.
const PINK: Rgb = (230, 60, 200);

/// Yellow stripes, and a picture of them. They are windows, or with xray on the wallpaper; a window
/// lies over some rows of them then, with which the second picture is.
fn stripes(
    camera: &mut Camera,
    program: &Program,
    xray: bool,
) -> (Vec<TestWindow>, Picture, Picture) {
    let mut windows = vec![];
    for i in 0..5 {
        let at = (150 + 240 * i, 0, 90, 900);
        if xray {
            program.desk.paint(YELLOW, at);
        } else {
            windows.push(TestWindow::new(YELLOW, at));
        }
    }
    expect_pixel(camera, (1120, 850), YELLOW);
    let behind = camera.look().unwrap().clone();
    if xray {
        windows.push(TestWindow::new(PINK, (0, 320, screen().0, 230)));
        expect_pixel(camera, (200, 400), PINK);
    }
    let all = camera.look().unwrap().clone();
    (windows, behind, all)
}

/// The wallpaper and all windows below it. Its own border and shadow must not get into it.
#[test]
fn glass_shows_blurred_what_lies_below() {
    let _alone = alone();
    let patches = patches();
    let mut program = Program::with_glass(xray(false));
    let mut camera = Camera::on(&program);
    let mut behind = picture_of(&mut camera, &program, &placed(&patches));
    let window = hollow(AT);
    prefer_corners(&window, DWMWCP_ROUND);
    for (dark, active) in [(false, false), (true, true)] {
        set_look(&window, dark, active);
        expect_glass(&mut camera, &behind, AT);
        // Beside its round corner there is no glass, which would have no blue here.
        let (_, _, blue) = camera.look().unwrap().at(AT.0, AT.1 + AT.3 - 1);
        assert!(blue > 20, "{blue}");
    }
    // Another size, and then another wallpaper.
    let small = (400, 250, 200, 130);
    window.place(small);
    expect_glass(&mut camera, &behind, small);
    window.place(AT);
    program.desk = Program::new_desk(YELLOW);
    for pixel in &mut behind.pixels {
        if *pixel == [GRAY.2, GRAY.1, GRAY.0, 255] {
            *pixel = [YELLOW.2, YELLOW.1, YELLOW.0, 255];
        }
    }
    expect_glass(&mut camera, &behind, AT);
}

/// Its own picture lies over the glass and lets a part of it through; its opacity counts for both.
#[test]
fn a_program_window_lets_a_little_through() {
    let _alone = alone();
    for only in [false, true] {
        let program = Program::with_glass(xray(only));
        let mut camera = Camera::on(&program);
        let (_patches, behind) = patched(&mut camera, &program, only);
        let through = if only { through_xray } else { through };
        let glass = through(&behind, AT);
        let window = bare_window(RED, AT, FRAMED, WS_EX_LAYERED);
        // One that is not active has lost some of its colour.
        for (dark, active, opacity) in [
            (false, false, LIGHT),
            (true, true, DARK),
            (true, false, DARK),
        ] {
            set_look(&window, dark, active);
            let picture = with_colour(floats(RED), if active { 1.0 } else { INACTIVE_COLOUR });
            for alpha in [255, 128] {
                window.set_alpha(alpha);
                let alpha = alpha as f32 / 255.0;
                let wanted = |glass: [f32; 3], x, y| {
                    let (r, g, b) = behind.at(x, y);
                    std::array::from_fn(|c| {
                        let own = picture[c] * opacity + glass[c] * (1.0 - opacity);
                        own * alpha + [r, g, b][c] as f32 * (1.0 - alpha)
                    })
                };
                wait_for(|| {
                    let seen = camera.look().ok_or("no picture arrived")?;
                    difference_inside(seen, AT, &glass, AT, 1.8, wanted)
                });
                save(camera.look().unwrap());
            }
        }
    }
}

/// What is transparent in it shows the glass even if the rest lets nothing through.
#[test]
fn an_opaque_look_has_glass_where_the_window_is_transparent() {
    let _alone = alone();
    let config = Config::new("[look]\nopacity = 1");
    for only in [false, true] {
        let way = [xray(only), &["--config", config.path()]].concat();
        let program = Program::with_glass(&way);
        let mut camera = Camera::on(&program);
        let (_patches, behind) = patched(&mut camera, &program, only);
        let through = if only { through_xray } else { through };
        let window = hollow(AT);
        set_look(&window, false, true);
        expect_through(through, &mut camera, &behind, AT);
        // Half of it is painted, and that stays as it is.
        window.paint(RED, (0, 0, AT.2 / 2, AT.3));
        expect_pixel(&mut camera, (AT.0 + 100, AT.1 + 150), RED);
        let glass = through(&behind, AT);
        let is_painted = |x| x < AT.0 + AT.2 / 2;
        let wanted = |glass, x, _| if is_painted(x) { floats(RED) } else { glass };
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            difference_inside(seen, AT, &glass, AT, CLOSE, wanted)
        });
    }
}

/// While the colour goes and comes back, the picture lets as much through as before and after.
#[test]
fn a_change_of_colour_leaves_the_opacity() {
    let _alone = alone();
    for only in [false, true] {
        opacity_stays(xray(only));
    }
}

fn opacity_stays(way: &[&str]) {
    let program = Program::with_glass(way);
    let mut camera = Camera::on(&program);
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, true, true);
    let at = |colour: f32| {
        let glass = GRAY.0 as f32; // Gray stays gray.
        with_colour(floats(RED), colour).map(|c| c * DARK + glass * (1.0 - DARK))
    };
    let (grey, full) = (at(0.0)[0], at(1.0)[0]);
    let colour = |camera: &mut Camera| {
        let (r, g, b) = camera.look().ok_or("no picture arrived")?.at(500, 350);
        let colour = (r as f32 - grey) / (full - grey);
        let near = |(seen, wanted): (u8, f32)| (seen as f32 - wanted).abs() < 2.0;
        let right = [r, g, b].into_iter().zip(at(colour)).all(near);
        right.then_some(colour).ok_or(format!("{:?}", (r, g, b)))
    };
    let expect = |camera: &mut Camera, wanted: f32| {
        wait_for(|| {
            let seen = colour(camera)?;
            let there = (seen - wanted).abs() < 0.02;
            there.then_some(()).ok_or(format!("{seen}"))
        });
    };
    expect(&mut camera, 1.0);
    let mut between = 0;
    // DWM draws only five frames a second while the display is off, and may miss it all.
    for turn in 0..12 {
        let active = turn % 2 == 1;
        set_look(&window, true, active);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(800) {
            let seen = colour(&mut camera).unwrap();
            between += (seen > INACTIVE_COLOUR + 0.03 && seen < 0.97) as u32;
            pump(Duration::from_millis(2));
        }
        expect(&mut camera, if active { 1.0 } else { INACTIVE_COLOUR });
        if active && between > 0 {
            return;
        }
    }
    panic!("never seen on its way");
}

/// DWM draws glass anew only when something changes under the glass itself.
#[test]
fn glass_is_right_after_changes_beside_it() {
    let _alone = alone();
    let beside = AT.0 + AT.2;
    let mover = TestWindow::new(YELLOW, (beside + 60, 0, 300, 700));
    let program = Program::with_glass(xray(false));
    let mut camera = Camera::on(&program);
    let window = hollow(AT);
    for round in 0..8 {
        let x = beside + [2, 40, 11, 63, 5, 29, 71, 3][round];
        mover.place((x, 0, 300, 700));
        wait_for(
            || match camera.look().map(|p| (p.at(x, 100), p.at(x - 1, 100))) {
                Some((line, GRAY)) if line == dark(YELLOW) => Ok(()),
                other => Err(format!("{other:?} at {x}")),
            },
        );
        pump(Duration::from_millis(100));
        let seen = camera.look().unwrap().clone();
        // Nothing but the gray wallpaper is under it, and gray stays gray.
        for x in AT.0 + 20..beside - 2 {
            let (r, g, b) = seen.at(x, 350);
            let near = |c: u8| c.abs_diff(GRAY.0) <= 1;
            assert!(near(r) && near(g) && near(b), "{:?} at {x}", (r, g, b));
        }
    }
    // And something that is there to see.
    drop(window);
    let at = (beside - 60, 0, 300, 700);
    mover.place(at);
    let behind = picture_of(&mut camera, &program, &[(&mover, at)]);
    let _window = hollow(AT);
    expect_glass(&mut camera, &behind, AT);
}

/// Beyond the screen there is nothing, which must not get into the blur.
#[test]
fn glass_ends_with_the_screen() {
    let _alone = alone();
    for only in [false, true] {
        let (w, h) = screen();
        let corners = [(-150, -120), (w - 220, h - 170), (0, 0), (w - 390, 100)];
        let program = Program::with_glass(xray(only));
        let mut camera = Camera::on(&program);
        let (_patches, behind) = patched(&mut camera, &program, only);
        let window = hollow(AT);
        for (x, y) in corners {
            let at = (x, y, 400, 300);
            window.place(at);
            let through = if only { through_xray } else { through };
            expect_through(through, &mut camera, &behind, at);
        }
    }
}

#[test]
fn glass_follows_the_order_of_windows() {
    let _alone = alone();
    let at = (550, 300, 400, 100);
    let program = Program::with_glass(xray(false));
    let mut camera = Camera::on(&program);
    let empty = picture_of(&mut camera, &program, &[]);
    let blue = TestWindow::new(BLUE, at);
    let behind = picture_of(&mut camera, &program, &[(&blue, at)]);
    let window = hollow(AT);
    for _ in 0..2 {
        expect_glass(&mut camera, &behind, AT);
        window.put_below(blue.hwnd);
        let glass = through(&empty, AT);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            difference_inside(seen, AT, &glass, AT, CLOSE, |glass, x, y| {
                let (r, g, b) = behind.at(x, y);
                let covered = (r, g, b) != GRAY;
                let blue = [r, g, b].map(|c| c as f32);
                if covered { blue } else { glass }
            })
        });
        window.put_below(HWND_TOP);
    }
    // Glass over glass, and over the border and the shadow around that.
    expect_glass(&mut camera, &behind, AT);
    let behind = camera.look().unwrap().clone();
    let upper = (500, 220, 400, 240);
    let _upper = hollow(upper);
    expect_glass(&mut camera, &behind, upper);
}

/// How to start the program, and what glass makes of a row that is like those above and below it.
fn way(only: bool) -> (&'static [&'static str], Through) {
    let through: Through = match only {
        true => |behind, at| blurred(behind, at, (0, at.1, behind.width as i32, at.3)),
        false => through,
    };
    (xray(only), through)
}

/// Where the left side of the moving window begins, so that its shadow is on the screen.
const LEFTMOST: i32 = 30;

/// Looks at every frame while a hollow window goes over stripes: glass and border have to be in the
/// same place, and the stripes in the glass where the stripes are.
fn never_apart(xray: bool, place: fn(i32) -> Place) {
    let (args, through) = way(xray);
    let program = Program::with_glass(args);
    let mut camera = Camera::on(&program);
    let (_stripes, behind, around) = stripes(&mut camera, &program, xray);
    let (go, stop) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let mover = std::thread::spawn({
        let (go, stop) = (go.clone(), stop.clone());
        move || {
            let mut left = LEFTMOST;
            let window = hollow(place(left));
            while !stop.load(Relaxed) {
                if go.load(Relaxed) {
                    left = LEFTMOST + (left - LEFTMOST + 3) % 570;
                }
                window.place(place(left));
                pump(Duration::ZERO);
            }
        }
    });
    // A new window has painted nothing yet, which is not what is looked at here.
    let at = place(LEFTMOST);
    let line = (at.0, 350, at.2, 1);
    let glass = through(&behind, line);
    let right =
        |seen: &Picture| difference_inside(seen, at, &glass, line, CLOSE, |glass, _, _| glass);
    let start = Instant::now();
    while !camera.look().is_some_and(|seen| right(seen).is_ok()) {
        if start.elapsed() > Duration::from_secs(5) {
            break; // What follows says what is wrong, and stops the other thread.
        }
        pump(Duration::from_millis(4));
    }
    go.store(true, Relaxed);
    // All rows are alike, so one of them is enough.
    let all: Vec<_> = (LEFTMOST..LEFTMOST + 570)
        .step_by(3)
        .map(|left| {
            let at = place(left);
            let line = (at.0, 350, at.2, 1);
            (at, line, through(&behind, line))
        })
        .collect();
    let mut places = std::collections::BTreeSet::new();
    let mut wrong = None;
    let start = Instant::now();
    while wrong.is_none() && start.elapsed() < Duration::from_secs(3) {
        if let Some(seen) = camera.look() {
            // Its shadow says where the window's own things are: it begins just outside the border.
            let dark = |x: i32| (seen.at(x, 350).0 as f32) < 0.85 * around.at(x, 350).0 as f32;
            // A stripe that has just come in at an edge makes for the largest differences.
            let fits = all.iter().find(|(at, line, glass)| {
                let same = |glass: [f32; 3], _, _| glass;
                dark(at.0 - 1)
                    && dark(at.0 + at.2)
                    && difference_inside(seen, *at, glass, *line, 16.0, same).is_ok()
            });
            match fits {
                Some((at, ..)) => _ = places.insert(at.0),
                None => wrong = Some(seen.clone()),
            }
        }
        pump(Duration::from_millis(4));
    }
    // Before anything fails, or its window would be in the way of the other tests.
    stop.store(true, Relaxed);
    mover.join().unwrap();
    if let Some(wrong) = wrong {
        save(&wrong);
        panic!("in no place do glass, border and shadow fit together");
    }
    assert!(places.len() > 5, "seen in only {} places", places.len());
}

#[test]
fn glass_moves_with_its_window() {
    let _alone = alone();
    for xray in [false, true] {
        never_apart(xray, |left| (left, 200, 400, 300));
    }
}

#[test]
fn glass_is_resized_with_its_window() {
    let _alone = alone();
    // Just beside a stripe, which may not get into the glass.
    for xray in [false, true] {
        never_apart(xray, |left| (left, 200, 1080 - left, 300));
    }
}

/// Another window that glides beside it in the same way says where it is.
#[test]
fn glass_glides_with_its_window() {
    let _alone = alone();
    for xray in [false, true] {
        never_apart_gliding(xray);
    }
}

fn never_apart_gliding(xray: bool) {
    let (args, through) = way(xray);
    let program = Program::with_motion(args);
    let mut camera = Camera::on(&program);
    let (_stripes, behind, around) = stripes(&mut camera, &program, xray);
    let place = |x, y, w| (x, y, w, 200);
    let guide = bare_window(RED, place(60, 100, 400), FRAMED, NO_STYLE);
    set_look(&guide, false, true);
    let window = hollow(place(60, 400, 400));
    pump(Duration::from_millis(600));
    // More than once, because the program may look at the desktop between the two jumps.
    let mut wrong = vec![];
    for (x, w) in [(900, 700), (60, 400), (900, 700)] {
        guide.place(place(x, 100, w));
        window.place(place(x, 400, w));
        let film = camera.film(Duration::from_millis(400));
        let mut seen = 0;
        wrong = vec![];
        for (_, picture) in &film {
            let Some((x, _, w, _)) = picture.place_of(RED) else {
                continue;
            };
            let line = (x, 500, w, 1);
            let glass = through(&behind, line);
            let at = place(x, 400, w);
            let same = |glass: [f32; 3], _, _| glass;
            if let Err(e) = difference_inside(picture, at, &glass, line, 16.0, same) {
                wrong.push((at, e));
            }
            // It ends with the window: beside its shadow the stripes are sharp.
            for x in [x - 60, x + w + 60] {
                if (0..behind.width as i32).contains(&x) && picture.at(x, 500) != around.at(x, 500)
                {
                    wrong.push((at, format!("{:?} beside it", picture.at(x, 500))));
                }
            }
            seen += 1;
        }
        assert!(seen > 8, "seen only {seen} times");
        if wrong.is_empty() {
            return;
        }
        println!("{wrong:?}");
    }
    panic!("{wrong:?}");
}

/// Then a program window is opaque, and what it leaves free is just free.
#[test]
fn without_glass_all_is_sharp_and_opaque() {
    let _alone = alone();
    let _patches = patches();
    let all: [&[&str]; 5] = [
        &["--plain"],
        &["--no-glass"],
        &["--no-interop"],
        &["--no-147"],
        &[],
    ];
    for way in all {
        println!("with {way:?}");
        let hole = hollow(AT);
        let opaque = bare_window(RED, (800, 250, 300, 250), FRAMED, NO_STYLE);
        set_look(&opaque, false, true); // Or it would lose colour.
        // With glass, there is none for windows that have no look.
        let mut free = Some((GRAY, 255));
        if way.is_empty() || way == ["--no-147"] {
            hole.set_style(WS_POPUP);
            opaque.set_style(WS_POPUP);
        } else if way == ["--no-interop"] {
            free = None; // The border lies under all of the picture then.
        } else {
            free = Some(((0, 0, 0), 0)); // The wallpaper is not on the stage.
        }
        let program = Program::with_glass(way);
        let mut camera = Camera::on(&program);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let mut wanted = vec![(950, 380, (RED, 255))];
            if let Some(free) = free {
                wanted.extend([(320, 400, free), (549, 350, free), (358, 280, free)]);
                wanted.extend([(552, 350, (BLUE, 255)), (362, 280, (YELLOW, 255))]);
            }
            for (x, y, wanted) in wanted {
                let alpha = seen.pixels[y as usize * seen.width + x as usize][3];
                let seen = (seen.at(x, y), alpha);
                if seen != wanted {
                    return Err(format!("{seen:?} instead of {wanted:?} at {x},{y}"));
                }
            }
            Ok(())
        });
    }
}

#[test]
fn xray_shows_only_the_wallpaper() {
    let _alone = alone();
    shows_only_the_wallpaper(&[]);
}

/// Then the picture of the wallpaper is a captured one.
#[test]
fn xray_shows_only_the_wallpaper_without_ordinal_147() {
    let _alone = alone();
    shows_only_the_wallpaper(&["--no-147"]);
}

/// As if there were no windows in between, whether they stand still or move.
fn shows_only_the_wallpaper(way: &[&str]) {
    let mut program = Program::with_glass(way);
    let mut camera = Camera::on(&program);
    let (_, behind) = patched(&mut camera, &program, true);
    let between = TestWindow::new(RED, (250, 150, 300, 300));
    let window = hollow(AT);
    let expect = |camera: &mut Camera, behind: &Picture, at: Place| {
        expect_through(through_xray, camera, behind, at);
    };
    expect(&mut camera, &behind, AT);
    let line = (AT.0, 380, AT.2, 1);
    let glass = through_xray(&behind, line);
    let mut seen = 0;
    for step in 0..60 {
        between.place((250 + 7 * step, 150, 300, 300));
        pump(Duration::from_millis(16));
        while let Some(picture) = camera.next() {
            difference_inside(picture, AT, &glass, line, CLOSE, |glass, _, _| glass).unwrap();
            seen += 1;
        }
    }
    // DWM draws only five frames a second while the display is off.
    assert!(seen > 4, "seen only {seen} times");
    for at in [(420, 260, 500, 200), (-150, 300, 400, 300)] {
        window.place(at);
        expect(&mut camera, &behind, at);
    }
    window.place(AT);
    // The desktop reaches over another monitor to the left.
    let (w, h) = screen();
    program.desk.place((-200, 0, w + 200, h));
    for (color, (x, y, w, h)) in PATCHES {
        program.desk.paint(color, (x + 200, y, w, h));
    }
    expect(&mut camera, &behind, AT);
    // Explorer starts again.
    program.desk = Program::new_desk(GREEN);
    let mut plain = behind.clone();
    plain.pixels.fill([GREEN.2, GREEN.1, GREEN.0, 255]);
    expect(&mut camera, &plain, AT);
    // And leaves a while in which there is no wallpaper.
    program.desk.show(SW_HIDE);
    program.expect_shown(false);
    program.desk = Program::new_desk(GRAY);
    program.expect_shown(true);
    plain.pixels.fill([GRAY.2, GRAY.1, GRAY.0, 255]);
    expect(&mut camera, &plain, AT);
}

/// Below the border there is what is really behind the window, and sharp.
#[test]
fn glass_ends_at_the_border() {
    let _alone = alone();
    for xray in [false, true] {
        let program = Program::with_glass(way(xray).0);
        let mut camera = Camera::on(&program);
        expect_pixel(&mut camera, (400, 350), GRAY);
        // Its right side is below the middle of the other one.
        let _black = TestWindow::new((0, 0, 0), (200, 100, 300, 600));
        expect_pixel(&mut camera, (400, 350), (0, 0, 0));
        let window = hollow(AT);
        set_look(&window, false, false);
        let glass = if xray { 90.0 } else { 45.0 };
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let there = (seen.at(499, 350).0 as f32 - glass).abs() < 8.0;
            there
                .then_some(())
                .ok_or(format!("{:?}", seen.at(499, 350)))
        });
        let seen = camera.look().unwrap();
        for y in [AT.1, AT.1 + AT.3 - 1] {
            let (dark, light) = (seen.at(494, y).0, seen.at(505, y).0);
            assert!(dark < 3 && light > 40, "{dark} and {light}, xray: {xray}");
        }
    }
}

/// The picture of the wallpaper and its blur are cut only once: cut one by one, they would cover
/// more of the pixels on the edge than the window does.
#[test]
fn xray_has_no_rim() {
    let _alone = alone();
    let program = Program::with_glass(&[]);
    let mut camera = Camera::on(&program);
    let window = hollow(AT);
    set_look(&window, false, false);
    expect_pixel(&mut camera, (800, 600), GRAY);
    let mut look_over = |color: Rgb| {
        let between = TestWindow::new(color, (200, 100, 700, 600));
        between.put_below(window.hwnd);
        expect_pixel(&mut camera, (800, 600), color);
        pump(Duration::from_millis(200));
        save(camera.look().unwrap());
        (between, camera.look().unwrap().clone())
    };
    let (_black, over_black) = look_over((0, 0, 0));
    let (_gray, over_gray) = look_over(GRAY);
    // The border has no glass.
    let line = scale().round().max(1.0);
    let outline = Outline::new((AT.2, AT.3), [(RADIUS * scale(), CORNER); 4]);
    for y in -3..AT.3 + 3 {
        for x in -3..AT.2 + 3 {
            // All that is seen over black is glass, with the same line on it as over gray.
            let at = |p: &Picture| p.at(AT.0 + x, AT.1 + y).0 as f32;
            let seen = at(&over_black) / at(&over_gray);
            let wanted = outline.covered(line, (x, y));
            let off = (seen - wanted).abs();
            assert!(off < 0.12, "{seen} instead of {wanted} at {x},{y}");
        }
    }
}

/// Also of one that has no room for whole corners, and of one that is not all on the screen.
#[test]
fn glass_has_the_corners_of_its_window() {
    let _alone = alone();
    let (w, h) = screen();
    // The glass takes the colour of what is behind it, or shows the wallpaper, which has none.
    let _green = TestWindow::new((0, 255, 0), (150, 100, w, h - 200));
    let window = hollow(AT);
    for (xray, radius, at) in [
        (false, RADIUS, AT),
        (false, 100.0, (300, 200, 260, 160)),
        (false, 60.0, (w - 250, 200, 400, 300)),
        (true, RADIUS, AT),
        (true, 100.0, (300, 200, 260, 160)),
        (true, 60.0, (w - 250, 200, 400, 300)),
    ] {
        println!("with a radius of {radius} at {at:?}, xray: {xray}");
        window.place(at);
        let config = Config::new(&format!(
            "[look]\nxray = {xray}\nradius = {radius}\nborder = 0\nshadow = false\nblur_saturation = 0"
        ));
        let program = Program::with_glass(&["--config", config.path()]);
        let mut camera = Camera::on(&program);
        let glass = if xray { 90.0 } else { 0.715 * 255.0 };
        let outline = Outline::new((at.2, at.3), [(radius * scale(), CORNER); 4]);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            for y in -3..at.3 + 3 {
                for x in -3..(at.2 + 3).min(w - at.0) {
                    let red = seen.at(at.0 + x, at.1 + y).0 as f32 / glass;
                    let wanted = outline.covered(dwms_line() as f32, (x, y));
                    if (red - wanted).abs() > 0.12 {
                        return Err(format!("{red} instead of {wanted} at {x},{y}"));
                    }
                }
            }
            Ok(())
        });
        save(camera.look().unwrap());
    }
}

/// The wallpaper in it stands still meanwhile, and nothing of the window in between gets in.
#[test]
fn xray_holds_while_a_window_opens_and_closes() {
    let _alone = alone();
    let whole = (200, 340, 1000, 200);
    let window = hollow(whole);
    window.show(SW_HIDE);
    let program = Program::with_motion(&[]);
    let mut camera = Camera::on(&program);
    let (_stripes, behind, around) = stripes(&mut camera, &program, true);
    window.put_below(HWND_TOP);
    // Far from its sides, for they are not where they will be while it is smaller.
    let line = (400, 440, 600, 1);
    let glass = through_xray(&behind, (0, line.1, behind.width as i32, 1));
    for how in [SW_SHOWNOACTIVATE, SW_HIDE].repeat(2) {
        window.show(how);
        let film = camera.film(Duration::from_millis(500));
        let mut between = 0;
        for (time, picture) in &film {
            // How much there is of the glass is what fits best; then all of it has to fit.
            let each = (line.0..line.0 + line.2).flat_map(|x| {
                let ground = floats(around.at(x, line.1));
                let (seen, glass) = (floats(picture.at(x, line.1)), glass[x as usize]);
                (0..3).map(move |c| (seen[c] - ground[c], glass[c] - ground[c]))
            });
            let square: f32 = each.clone().map(|(_, glass)| glass * glass).sum();
            let there = each.clone().map(|(seen, glass)| seen * glass).sum::<f32>() / square;
            let off = each.map(|(seen, glass)| (seen - glass * there).abs());
            let off = off.fold(0.0, f32::max);
            if off > 8.0 {
                save(picture);
            }
            assert!(
                off < 8.0,
                "{off} off at {time} s with {how:?}, {there} there"
            );
            between += (0.05..0.95).contains(&there) as u32;
        }
        // Long enough for the stage to have a picture of it that it can keep.
        pump(Duration::from_millis(400));
        assert!(
            between > 2,
            "seen only {between} times on its way with {how:?}"
        );
    }
}

/// What is in a window with a look goes through a surface of its own, and is seen in the same frame as in one without.
#[test]
fn what_is_new_in_a_window_is_not_late() {
    let _alone = alone();
    for (opacity, only) in [("0.9", false), ("0.9", true), ("1", true)] {
        let config = Config::new(&format!("[look]\nopacity = {opacity}"));
        let program = Program::with_glass(&[xray(only), &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        let dressed = bare_window(RED, AT, FRAMED, NO_STYLE);
        set_look(&dressed, false, true);
        let bare = TestWindow::new(RED, (800, 200, 400, 300));
        expect_pixel(&mut camera, (1000, 350), RED);
        pump(Duration::from_millis(600));
        let all = (0, 0, 400, 300);
        let (mut late, mut changes) = ([0, 0], 0);
        let mut is_light = [false; 2];
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            changes += 1;
            let color = [(0, 0, 0), (255, 255, 255)][changes % 2];
            let both = [&dressed, &bare];
            for i in [changes / 2 % 2, 1 - changes / 2 % 2] {
                both[i].paint(color, all);
            }
            let next = Instant::now() + Duration::from_millis(43);
            while Instant::now() < next {
                while let Some(seen) = camera.next() {
                    let now = [(500, 350), (1000, 350)].map(|(x, y)| seen.at(x, y).0 > 127);
                    for (i, late) in late.iter_mut().enumerate() {
                        // The other one has changed, and this one has not.
                        *late += (now[i] == is_light[i] && now[1 - i] != is_light[1 - i]) as usize;
                    }
                    is_light = now;
                }
                pump(Duration::from_millis(1));
            }
        }
        println!("{late:?} of {changes} late with an opacity of {opacity}, xray: {only}");
        assert!(changes > 40, "changed only {changes} times");
        // Whenever one of them is late, the other one seems to be so in the frame in which that catches up.
        assert!(late[0] <= late[1] + changes / 20, "{late:?} of {changes}");
    }
}

/// From one look to the other and back, frame by frame: nothing jumps, nothing is missing, and in the end all is as if it had
/// always been so.
#[test]
fn glass_goes_from_one_look_to_another() {
    let _alone = alone();
    const TIME: f32 = 0.5;
    for (with, without, is_hollow) in [
        ("xray = false", "blur = 4\nblur_saturation = 1", true),
        ("xray = true", "blur = 4\nblur_saturation = 1", true),
        ("xray = false", "xray = true", true),
        (
            "xray = false",
            "xray = true\nblur = 4\nopacity = 0.6",
            false,
        ),
        ("opacity = 1\nxray = false", "opacity = 0.4", false),
        ("opacity = 1\nxray = true", "opacity = 0.4\nblur = 4", false),
    ] {
        println!("from {with:?} to {without:?}");
        let config = Config::new(&format!(
            "[look]\nsaturation = 1\ntransition = {{ time = {TIME}, curve = 'linear' }}\n{with}\n\
             [[rule]]\nmatch = {{ focused = false }}\n{without}"
        ));
        let window = match is_hollow {
            true => hollow(AT),
            false => bare_window(BLUE, AT, FRAMED, NO_STYLE),
        };
        // Both what is on the wallpaper alone and what hides that, far from the border.
        let lines = |seen: &Picture| -> Vec<[f32; 3]> {
            let at = |y: i32| (AT.0 + 30..AT.0 + AT.2 - 30).map(move |x| (x, y));
            let all = [240, 400].into_iter().flat_map(at);
            all.map(|(x, y)| floats(seen.at(x, y))).collect()
        };
        let apart = |a: &[[f32; 3]], b: &[[f32; 3]]| {
            let all = a.as_flattened().iter().zip(b.as_flattened());
            all.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        let begin = |active: bool| {
            set_look(&window, false, active);
            let program = Program::with_glass(&["--config", config.path()]);
            let mut camera = Camera::on(&program);
            window.show(SW_HIDE);
            let between = stripes(&mut camera, &program, true).0;
            window.show(SW_SHOWNOACTIVATE);
            window.put_below(HWND_TOP);
            pump(Duration::from_millis(900));
            let there = lines(camera.look().unwrap());
            (program, camera, between, there)
        };
        let there = begin(true).3;
        let (_program, mut camera, _between, here) = begin(false);
        assert!(apart(&here, &there) > 20.0, "nothing to be seen");
        for (active, wanted) in [(true, &there), (false, &here)].repeat(2) {
            set_look(&window, false, active);
            // Only these lines of each frame, for whole ones would take too much memory.
            let (mut last, start) = (None::<(Instant, Vec<_>)>, Instant::now());
            let (mut most, mut changes) = (0.0, 0);
            while start.elapsed() < Duration::from_secs_f32(TIME + 0.4) {
                while let Some(seen) = camera.next() {
                    let now = (Instant::now(), lines(seen));
                    if let Some(last) = &last {
                        let (time, step) = ((now.0 - last.0).as_secs_f32(), apart(&last.1, &now.1));
                        let allowed = 12.0 + 2.0 * 255.0 * time / TIME;
                        if step > allowed {
                            save(seen);
                        }
                        assert!(step <= allowed, "{step} within {time} s, active: {active}");
                        changes += (step > 0.0) as u32;
                        most = step.max(most);
                    }
                    last = Some(now);
                }
                pump(Duration::from_millis(1));
            }
            let off = apart(&last.unwrap().1, wanted);
            println!("{changes} steps of {most} at most, {off} off in the end");
            assert!(changes > 5, "only {changes} steps");
            assert!(off <= 1.0, "{off} off in the end");
        }
    }
}

/// Glass and wallpaper change in the same frame.
#[test]
fn glass_is_never_behind_the_wallpaper() {
    let _alone = alone();
    for xray in [false, true] {
        let program = Program::with_glass(way(xray).0);
        let mut camera = Camera::on(&program);
        let _between = xray.then(|| TestWindow::new(RED, (250, 150, 300, 400)));
        let _window = hollow(AT);
        // The same as the wallpaper beside it: gray stays gray.
        expect_pixel(&mut camera, (400, 350), GRAY);
        camera.look(); // Not at what came before it was painted.
        let (w, h) = screen();
        let mut shades = std::collections::BTreeSet::new();
        for step in 0..60 {
            let shade = 40 + step * 3;
            program.desk.paint((shade, shade, shade), (0, 0, w, h));
            pump(Duration::from_millis(16));
            while let Some(picture) = camera.next() {
                let (free, glass) = (picture.at(1000, 800).0, picture.at(400, 350).0);
                assert!(free.abs_diff(glass) <= 2, "{glass} on {free}, xray: {xray}");
                shades.insert(free);
            }
        }
        assert!(shades.len() > 4, "seen only {shades:?}");
    }
}
