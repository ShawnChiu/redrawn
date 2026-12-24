//! Checks the look of program windows against its description, on cloaked windows.
mod support;

use support::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The description of the look, written down a second time.
const RADIUS: f32 = 13.0;
const EXPONENT: f32 = 2.618;

const NO_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

/// The usual way and the fallback for corners, with how far a pixel on their edge may be off. In the
/// fallback three soft edges lie on top of each other, which makes it a little too soft.
const WAYS: [(&[&str], f32); 2] = [(&[], 0.09), (&["--no-interop"], 0.25)];

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// How much of a pixel lies in a rectangle at 0,0 whose corners are superellipses.
fn covered((w, h): (i32, i32), radius: f32, (x, y): (i32, i32)) -> f32 {
    let radius = radius.min(w as f32 / 2.0).min(h as f32 / 2.0);
    // The corners are all the same.
    let (x, y) = (x.min(w - 1 - x), y.min(h - 1 - y));
    if x < 0 || y < 0 {
        return 0.0;
    }
    if x as f32 > radius || y as f32 > radius {
        return 1.0;
    }
    const FINE: i32 = 16;
    let into = |at: i32, i: i32| {
        let from_side = at as f32 + (i as f32 + 0.5) / FINE as f32;
        ((radius - from_side).max(0.0) / radius).powf(EXPONENT)
    };
    let hits = (0..FINE * FINE).filter(|i| into(x, i / FINE) + into(y, i % FINE) <= 1.0);
    hits.count() as f32 / (FINE * FINE) as f32
}

/// What the stage has to show of a window that fills its frame: BGRA, premultiplied.
fn ideal(window: &TestWindow, (left, top, w, h): Place, (x, y): (i32, i32)) -> [f32; 4] {
    let (x, y) = (x - left, y - top);
    let outline = x == 0 || y == 0 || x == w - 1 || y == h - 1;
    let color = if outline {
        dark(window.color)
    } else {
        window.color
    };
    let shape = covered((w, h), RADIUS * scale(), (x, y));
    [color.2, color.1, color.0, 255].map(|c| c as f32 * shape)
}

/// Waits until the stage shows this one window with its look, and nothing around it.
fn expect_look(camera: &mut Camera, window: &TestWindow, at: Place, soft: f32) {
    let mut wanted: Vec<[f32; 4]> = vec![];
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        let place = |i: usize| ((i % seen.width) as i32, (i / seen.width) as i32);
        if wanted.is_empty() {
            let pixels = 0..seen.pixels.len();
            wanted = pixels.map(|i| ideal(window, at, place(i))).collect();
        }
        for (i, (seen, wanted)) in seen.pixels.iter().zip(&wanted).enumerate() {
            // Smooth edges are never quite the same.
            let edge = wanted[3] > 0.0 && wanted[3] < 255.0;
            let allowed = if edge { soft * 255.0 } else { 2.0 };
            let off = |(a, b): (&u8, &f32)| (*a as f32 - b).abs() > allowed;
            if seen.iter().zip(wanted).any(off) {
                return Err(format!("{seen:?} instead of {wanted:?} at {:?}", place(i)));
            }
        }
        Ok(())
    });
    save(camera.look().unwrap());
}

#[test]
fn corners_follow_the_superellipse_at_every_size() {
    let _alone = alone();
    // One with a title bar cannot be made that small.
    let style = WS_POPUP | WS_THICKFRAME;
    let window = bare_window(RED, (300, 200, 400, 300), style, NO_STYLE);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        // The last two are too small for whole corners.
        for (w, h) in [(400, 300), (701, 90), (1201, 803), (60, 24), (25, 25)] {
            let at = (300, 200, w, h);
            window.place(at);
            assert_eq!(place_of(window.hwnd), at);
            expect_look(&mut camera, &window, at, soft);
        }
    }
}

#[test]
fn all_other_windows_stay_as_they_are() {
    let _alone = alone();
    let (a, b, c) = ((50, 60, 300, 200), (400, 60, 300, 200), (750, 60, 300, 200));
    let popup = TestWindow::new(GREEN, a);
    let ime = TestWindow::of_class(IME_CLASS, BLUE, b, WS_POPUP, NO_STYLE);
    let maximized = bare_window(RED, c, FRAMED, NO_STYLE);
    maximized.set_style(FRAMED | WS_MAXIMIZE);
    let program = Program::with_looks(&[]);
    Camera::on(&program).expect(&[(&maximized, c), (&ime, b), (&popup, a)]);
}

/// It has a shape of its own, which the corners of its frame would not fit.
#[test]
fn a_window_with_a_region_stays_as_it_is() {
    let _alone = alone();
    let at = (300, 200, 400, 300);
    let window = bare_window(RED, at, FRAMED, NO_STYLE);
    let (_, soft) = WAYS[0];
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    for _ in 0..2 {
        expect_look(&mut camera, &window, at, soft);
        window.set_region(Some((0, 0, 400, 300)));
        camera.expect(&[(&window, at)]);
        window.set_region(None);
    }
}

/// Its look goes when it is maximized and comes back afterwards.
#[test]
fn a_change_of_style_is_followed() {
    let _alone = alone();
    let at = (300, 200, 400, 300);
    let window = bare_window(RED, at, FRAMED, NO_STYLE);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        for _ in 0..2 {
            expect_look(&mut camera, &window, at, soft);
            window.set_style(FRAMED | WS_MAXIMIZE);
            camera.expect(&[(&window, at)]);
            window.set_style(FRAMED);
        }
    }
}
