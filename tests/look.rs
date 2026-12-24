//! Checks the look of program windows against its description, on cloaked windows.
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The description of the look, written down a second time.
const RADIUS: f32 = 13.0;
const EXPONENT: f32 = 2.618;

/// The border's colour and its opacity at the top and at the bottom.
fn border((dark, active): State) -> (f32, f32, f32) {
    match (dark, active) {
        (true, true) => (255.0, 37.0, 14.0),
        (true, false) => (255.0, 23.0, 5.0),
        (false, true) => (0.0, 51.0, 26.0),
        (false, false) => (0.0, 20.0, 8.0),
    }
}

/// How much colour the picture of a window that is not active keeps, how long the change takes,
/// and how much of it is at most done in a hundredth of that time.
const INACTIVE_COLOUR: f32 = 0.5;
const FADE: f32 = 0.25;
const STEEPEST: f32 = 0.03;

/// Dark, and active.
type State = (bool, bool);
const LIGHT: State = (false, false);
const STATES: [State; 4] = [LIGHT, (false, true), (true, true), (true, false)];

const AT: Place = (300, 200, 400, 300);
const SIZE: (i32, i32) = (400, 300);
const NO_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

/// The usual way and the fallback for corners, with how far a pixel on their edge may be off. In the
/// fallback three soft edges lie on top of each other, which makes it a little too soft, and
/// more so while an effect is on.
const WAYS: [(&[&str], Soft); 2] = [(&[], (0.09, 1.5)), (&["--no-interop"], (0.45, 3.8))];

/// How far off a pixel on a smooth edge may be, and how far all of a corner together.
type Soft = (f32, f32);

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

/// With this much of its colour left, by Direct2D's definition.
fn with_colour((r, g, b): Rgb, left: f32) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| c as f32);
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    [r, g, b].map(|c| grey + (c - grey) * left)
}

/// What the stage has to show of a window of one colour, seen from the frame's top left corner.
struct Ideal {
    size: (i32, i32),
    /// BGRA, premultiplied, and whether a smooth edge goes through that pixel.
    pixels: Vec<([f32; 4], bool)>,
}

/// How much of what surrounds a window belongs to its picture. The shadow ends before.
const AROUND: i32 = 64;

impl Ideal {
    fn new(color: Rgb, size: (i32, i32), state: State) -> Self {
        let (w, h) = size;
        let wide = scale().round().max(1.0) as i32;
        let radius = RADIUS * scale();
        let inner = (w - 2 * wide, h - 2 * wide);
        let (line, from, to) = border(state);
        let color = with_colour(color, if state.1 { 1.0 } else { INACTIVE_COLOUR });
        let across = w + 2 * AROUND;
        let places =
            (0..across * (h + 2 * AROUND)).map(|i| (i % across - AROUND, i / across - AROUND));
        let shapes: Vec<f32> = places.clone().map(|at| covered(size, radius, at)).collect();
        let shadow = blurred(&shapes, across as usize, state.1);
        let pixel = |((x, y), (shape, shadow)): ((i32, i32), (f32, f32))| {
            let picture = covered(inner, radius - wide as f32, (x - wide, y - wide));
            let line_alpha = (from + (to - from) * (y as f32 + 0.5) / h as f32) / 255.0;
            let mix = |color: f32, line: f32| {
                shape * (picture * color + (1.0 - picture) * line_alpha * line)
            };
            let [b, g, r] = [color[2], color[1], color[0]].map(|c| mix(c, line));
            let own = mix(255.0, 255.0);
            // Not where the picture is, even if that lets something through.
            let below = if picture < 1.0 {
                0.62 * 255.0 * shadow
            } else {
                0.0
            };
            let smooth = |part: f32| part > 0.0 && part < 1.0;
            let edge = smooth(shape) || smooth(picture);
            ([b, g, r, own + (1.0 - own / 255.0) * below], edge)
        };
        let pixels = places
            .zip(shapes.iter().copied().zip(shadow))
            .map(pixel)
            .collect();
        Self { size, pixels }
    }

    fn at(&self, x: i32, y: i32) -> ([f32; 4], bool) {
        let (w, h) = self.size;
        let near = |v: i32, length: i32| (-AROUND..length + AROUND).contains(&v);
        if !near(x, w) || !near(y, h) {
            return ([0.0; 4], false);
        }
        self.pixels[((y + AROUND) * (w + 2 * AROUND) + x + AROUND) as usize]
    }

    fn with_opacity(mut self, opacity: f32) -> Self {
        let all = self.pixels.iter_mut().flat_map(|(pixel, _)| pixel);
        all.for_each(|v| *v *= opacity);
        self
    }
}

/// The shadow of a shape, given in rows, by the plain definition of a Gaussian blur.
fn blurred(shape: &[f32], width: usize, active: bool) -> Vec<f32> {
    let (sigma, down) = if active { (11.3, 3.3) } else { (5.7, 1.7) };
    let (sigma, down) = (sigma * scale(), down * scale());
    let reach = (3.5 * sigma) as i32;
    // One way and then the other: turns rows into columns each time.
    let blur = |from: &[f32], width: usize, shift: f32| {
        let weight = |d: i32| (-(d as f32 - shift).powi(2) / (2.0 * sigma * sigma)).exp();
        let weights: Vec<f32> = (-reach..=reach).map(weight).collect();
        let all: f32 = weights.iter().sum();
        let height = from.len() / width;
        let mut to = vec![0.0; from.len()];
        for (y, row) in from.chunks(width).enumerate() {
            for x in 0..width {
                let near = weights.iter().zip(-reach..=reach);
                let sum: f32 = near
                    .filter_map(|(w, d)| Some(w * row.get(usize::try_from(x as i32 - d).ok()?)?))
                    .sum();
                to[x * height + y] = sum / all;
            }
        }
        to
    };
    let turned = blur(shape, width, 0.0);
    blur(&turned, shape.len() / width, down)
}

/// Waits until the stage shows this and nothing else.
fn expect_look(camera: &mut Camera, ideal: &Ideal, at: Place, soft: Soft) {
    expect_looks(camera, &[(ideal, at)], soft);
}

/// The same for several, given top to bottom.
fn expect_looks(camera: &mut Camera, scene: &[(&Ideal, Place)], (soft, corner): Soft) {
    // The corners of a tiny window's shadow are those of a larger one, and so a little too dark.
    // The ellipses of the fallback cut a little further into it.
    let tiny = scene.iter().any(|(i, _)| i.size.0.min(i.size.1) < 80);
    // Each one is rounded.
    let flat = if tiny { 20.0 } else { 1.5 * scene.len() as f32 };
    let wanted = |x, y| {
        let mut all = ([0.0; 4], false);
        for (ideal, at) in scene {
            let (pixel, edge) = ideal.at(x - at.0, y - at.1);
            let through = 1.0 - all.0[3] / 255.0;
            all.1 |= edge && through > 0.0;
            all.0 = std::array::from_fn(|i| all.0[i] + through * pixel[i]);
        }
        all
    };
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        for (i, seen_) in seen.pixels.iter().enumerate() {
            let (x, y) = ((i % seen.width) as i32, (i / seen.width) as i32);
            let (wanted, edge) = wanted(x, y);
            if !close(seen_, wanted, if edge { soft * 255.0 } else { flat }) {
                return Err(format!("{seen_:?} instead of {wanted:?} at {x},{y}"));
            }
        }
        let r = (RADIUS * scale()).ceil() as i32;
        for (left, top, w, h) in scene.iter().map(|s| s.1).filter(|_| !tiny) {
            for (x, y) in [(0, 0), (w - r, 0), (0, h - r), (w - r, h - r)] {
                let all = (0..r * r).map(|i| (left + x + i % r, top + y + i / r));
                let off = all.map(|(x, y)| {
                    let seen = seen.pixels[y as usize * seen.width + x as usize];
                    let both = seen.iter().zip(wanted(x, y).0);
                    both.map(|(a, b)| (*a as f32 - b).abs()).fold(0.0, f32::max) / 255.0
                });
                let off: f32 = off.sum();
                if off > corner {
                    return Err(format!("the corner at {x},{y} is off by {off} pixels"));
                }
            }
        }
        Ok(())
    });
    save(camera.look().unwrap());
}

fn close(seen: &[u8; 4], wanted: [f32; 4], allowed: f32) -> bool {
    let mut both = seen.iter().zip(wanted);
    both.all(|(a, b)| (*a as f32 - b).abs() <= allowed)
}

#[test]
fn corners_follow_the_superellipse_at_every_size() {
    let _alone = alone();
    // One with a title bar cannot be made that small.
    let window = bare_window(RED, AT, WS_POPUP | WS_THICKFRAME, NO_STYLE);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        // The last two are too small for whole corners.
        for (w, h) in [(400, 300), (701, 90), (1201, 803), (60, 24), (25, 25)] {
            let at = (300, 200, w, h);
            println!("{w} by {h}");
            window.place(at);
            assert_eq!(place_of(window.hwnd), at);
            expect_look(&mut camera, &Ideal::new(RED, (w, h), LIGHT), at, soft);
        }
    }
}

#[test]
fn a_window_lies_on_the_look_of_another() {
    let _alone = alone();
    let (above, below) = ((300, 200, 400, 300), (200, 100, 400, 300));
    let lower = bare_window(BLUE, below, FRAMED, NO_STYLE);
    let upper = bare_window(RED, above, FRAMED, NO_STYLE);
    set_look(&lower, true, false);
    set_look(&upper, false, true);
    let looks = [
        (&Ideal::new(RED, SIZE, (false, true)), above),
        (&Ideal::new(BLUE, SIZE, (true, false)), below),
    ];
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        expect_looks(&mut Camera::on(&program), &looks, soft);
    }
}

#[test]
fn border_and_shadow_go_by_the_state_of_the_window() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        for state in STATES {
            println!("dark and active {state:?}");
            set_look(&window, state.0, state.1);
            expect_look(&mut camera, &Ideal::new(RED, SIZE, state), AT, soft);
        }
    }
}

#[test]
fn the_border_takes_the_place_of_dwms_line() {
    let _alone = alone();
    let window = with_corners(RED, AT, DWMWCP_ROUND);
    let (_, soft) = WAYS[0];
    for state in STATES {
        println!("dark and active {state:?}");
        set_look(&window, state.0, state.1);
        // A window without such a line would prove nothing.
        let program = Program::start(&[]);
        let mut camera = Camera::on(&program);
        wait_for(
            || match camera.look().ok_or("no picture arrived")?.at(300, 350) {
                (0, 0, 0) => Err("not drawn yet".into()),
                color if color == dark(RED) => Err("DWM draws no line".into()),
                _ => Ok(()),
            },
        );
        drop(program);
        let program = Program::with_looks(&[]);
        expect_look(
            &mut Camera::on(&program),
            &Ideal::new(RED, SIZE, state),
            AT,
            soft,
        );
    }
}

/// All that is inside the border, in the place where DWM has it.
#[test]
fn the_content_stays_where_it_is() {
    let _alone = alone();
    let dark = ((45, 45, 52), (true, true));
    let light = ((235, 235, 240), (false, false));
    for (color, state) in [dark, light] {
        let window = TestWindow::with(color, AT, WS_OVERLAPPEDWINDOW, NO_STYLE);
        set_look(&window, state.0, state.1);
        let (left, top, w, h) = frame_of(&window);
        let mut pictures = vec![];
        for way in [&["--plain"][..], &[], &["--no-interop"]] {
            let program = Program::with_looks(way);
            let mut camera = Camera::on(&program);
            pictures.push(wait_for(|| {
                let seen = camera.look().ok_or("no picture arrived")?;
                let drawn = seen.at(left + w / 2, top + h / 2) != (0, 0, 0);
                drawn.then(|| seen.clone()).ok_or("not drawn yet".into())
            }));
            save(&pictures[pictures.len() - 1]);
        }
        let around = (RADIUS * scale()).ceil() as i32;
        for y in top + 1..top + h - 1 {
            // Not the corners, nor the row or column next to the frame.
            let near = y < top + around || y >= top + h - around;
            let cut = if near { around } else { 1 };
            for x in left + cut..left + w - cut {
                let [plain, look, fallback] = [0, 1, 2].map(|i: usize| pictures[i].at(x, y));
                // Blending rounds a little differently.
                let wanted = with_colour(plain, if state.1 { 1.0 } else { INACTIVE_COLOUR });
                let near = |seen: Rgb| {
                    let seen = [seen.0, seen.1, seen.2];
                    let mut both = seen.iter().zip(wanted);
                    both.all(|(a, b)| (*a as f32 - b).abs() <= 1.5)
                };
                assert!(
                    near(look) && near(fallback),
                    "{plain:?}, {look:?}, {fallback:?} at {x},{y}"
                );
            }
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

/// Its colour key makes the whole picture transparent, so that all below it shows: neither shadow
/// nor border.
#[test]
fn nothing_lies_under_the_picture() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, WS_EX_LAYERED);
    window.set_alpha(255);
    let key = COLORREF(u32::from_le_bytes([RED.0, RED.1, RED.2, 0]));
    let wide = scale().round().max(1.0);
    let radius = RADIUS * scale() - wide;
    // By the pixel's outer corner. One that is only partly inside belongs to the smooth edge.
    let out = |at: i32, length: i32| {
        let into = at.min(length - 1 - at) as f32 - wide;
        if into < 0.0 {
            2.0
        } else {
            (1.0 - into / radius).max(0.0).powf(EXPONENT)
        }
    };
    let all = (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y)));
    let inside: Vec<_> = all
        .filter(|&(x, y)| out(x, SIZE.0) + out(y, SIZE.1) < 1.0)
        .collect();
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    for state in STATES {
        println!("dark and active {state:?}");
        set_look(&window, state.0, state.1);
        window.set_alpha(255);
        expect_look(&mut camera, &Ideal::new(RED, SIZE, state), AT, WAYS[0].1);
        unsafe { SetLayeredWindowAttributes(window.hwnd, key, 0, LWA_COLORKEY).unwrap() };
        wait_for(|| {
            let seen = camera.look().unwrap();
            let alpha =
                |(x, y)| seen.pixels[(y + AT.1) as usize * seen.width + (x + AT.0) as usize][3];
            let darkest = inside.iter().map(|&at| (alpha(at), at)).max().unwrap();
            if darkest.0 == 0 {
                Ok(())
            } else {
                Err(format!("{darkest:?} shows"))
            }
        });
    }
}

#[test]
fn a_windows_own_opacity_is_that_of_its_whole_look() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, WS_EX_LAYERED);
    window.set_alpha(128);
    let ideal = Ideal::new(RED, SIZE, LIGHT).with_opacity(128.0 / 255.0);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        expect_look(&mut Camera::on(&program), &ideal, AT, soft);
    }
}

/// It has a shape of its own, which a border around its frame would not fit.
#[test]
fn a_window_with_a_region_stays_as_it_is() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let ideal = Ideal::new(RED, SIZE, LIGHT);
    let (_, soft) = WAYS[0];
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    for _ in 0..2 {
        expect_look(&mut camera, &ideal, AT, soft);
        window.set_region(Some((0, 0, 400, 300)));
        camera.expect(&[(&window, AT)]);
        window.set_region(None);
    }
}

/// Without ordinal 147 there is no look at all.
#[test]
fn public_thumbnails_stay_plain() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let program = Program::with_looks(&["--no-147"]);
    Camera::on(&program).expect(&[(&window, AT)]);
}

/// Its look goes when it is maximized and comes back afterwards.
#[test]
fn a_change_of_style_is_followed() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let ideal = Ideal::new(RED, SIZE, LIGHT);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        for _ in 0..2 {
            expect_look(&mut camera, &ideal, AT, soft);
            window.set_style(FRAMED | WS_MAXIMIZE);
            camera.expect(&[(&window, AT)]);
            window.set_style(FRAMED);
        }
    }
}

/// Looks at every frame while a window goes to `place` of one number after the other, which is where
/// its left side then is. `all` checks the picture too, not only what is ours.
fn never_apart(place: fn(i32) -> Place, all: bool) {
    let stop = Arc::new(AtomicBool::new(false));
    let mover = std::thread::spawn({
        let stop = stop.clone();
        move || {
            let window = bare_window(RED, place(0), FRAMED, NO_STYLE);
            let mut left = 0;
            while !stop.load(Relaxed) {
                left = (left + 3) % 600;
                window.place(place(left));
                pump(Duration::ZERO);
            }
        }
    });
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    let (_, _, w, h) = place(0);
    let ideal = Ideal::new(RED, (w, h), LIGHT);
    // The shadow gets there four pixels left of the frame.
    let four_left = (ideal.at(-5, 150).0[3] + ideal.at(-4, 150).0[3]) / 2.0;
    let mut looks = 0;
    let mut wrong = None;
    let start = Instant::now();
    // Longer where it gets to see only a few frames.
    while wrong.is_none()
        && start.elapsed() < Duration::from_millis(if looks > 30 { 1500 } else { 8000 })
    {
        if let Some(seen) = camera.look() {
            let row = &seen.pixels[350 * seen.width..][..seen.width];
            let left = row.iter().position(|p| p[3] as f32 > four_left);
            // At 0 the shadow may begin outside the screen, and then the place is not known.
            if let Some(left) = left.filter(|&left| left > 0) {
                let left = left + 4;
                looks += 1;
                let at = place(left as i32);
                let differs = |&(x, y): &(i32, i32)| {
                    // Seen from its left or right side, a wide window looks the same as any other.
                    let from_left = x - at.0;
                    let right = from_left > at.2 / 2;
                    let same = if right {
                        from_left - at.2 + w
                    } else {
                        from_left
                    };
                    let (wanted, edge) = ideal.at(same, y - at.1);
                    if !all && (edge || wanted[3] > 250.0) {
                        return false;
                    }
                    let seen = &seen.pixels[y as usize * seen.width + x as usize];
                    !close(seen, wanted, if edge { 25.0 } else { 1.5 })
                };
                let rows = (150..220).chain([350]).chain(480..560);
                let mut pixels = rows.flat_map(|y| (0..seen.width as i32).map(move |x| (x, y)));
                wrong = pixels.find(differs).map(|pixel| (at, pixel));
            }
        }
        pump(Duration::from_millis(4));
    }
    // Before anything fails, or its window would be in the way of the other tests.
    stop.store(true, Relaxed);
    mover.join().unwrap();
    assert_eq!(wrong, None, "the window's place and the first wrong pixel");
    assert!(looks > 30, "only {looks} looks at it");
}

#[test]
fn a_moving_window_keeps_its_look() {
    let _alone = alone();
    never_apart(|left| (left, 200, 400, 300), true);
}

/// Pulled by its left side. DWM's picture of it may be a frame late, but corners and border have to
/// be those of one and the same moment.
#[test]
fn a_window_that_is_resized_is_never_torn() {
    let _alone = alone();
    never_apart(|left| (left, 200, 1000 - left, 300), false);
}

/// DWM's picture of a window gets larger later than the window, and smaller sooner than what we draw.
/// Neither may leave a gap between the picture and the shadow beside it.
#[test]
fn picture_and_frame_change_size_in_one_frame() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    let ideal = Ideal::new(RED, SIZE, LIGHT);
    expect_look(&mut camera, &ideal, AT, WAYS[0].1);
    let beside = ideal.at(SIZE.0, 150).0[3];
    for grows in [true, false] {
        let (mut frames, mut wrong) = (0, 0);
        for step in 1..=100 {
            let more = if grows { step } else { 100 - step } * 5;
            // The hardest moment to grow is right after the start of a frame. To shrink, it is any other.
            if grows {
                unsafe { DCompositionWaitForCompositorClock(None, 100) };
            } else {
                std::thread::sleep(Duration::from_millis(13));
            }
            window.place((AT.0, AT.1, AT.2 + more, AT.3));
            pump(Duration::ZERO);
            while let Some(seen) = camera.next() {
                let row = &seen.pixels[350 * seen.width..][..seen.width];
                let end = row.iter().rposition(|p| p[2] > p[1].saturating_add(60));
                // Next comes the border, which is one pixel wide.
                let next = end.map_or(0, |end| row[end + 2][3]);
                frames += 1;
                wrong += ((next as f32 - beside).abs() > 15.0) as u32;
            }
        }
        println!("larger {grows}: {wrong} of {frames} frames have a gap");
        assert!(frames > 20 && wrong * 8 < frames);
    }
}

/// Watches how much colour a window of RED has in its middle: the time of each new picture, in
/// seconds, and the colour in it. None while there is no window.
fn watch(camera: &mut Camera, time: Duration) -> Vec<(f32, f32)> {
    let [grey, ..] = with_colour(RED, 0.0);
    let mut list = vec![];
    let (start, first) = (Instant::now(), camera.time);
    let mut last = first;
    while start.elapsed() < time {
        if let Some(seen) = camera.look() {
            let (r, g, _) = seen.at(500, 350);
            // Before a new window has painted itself, DWM may show it in a neutral grey.
            let there = seen.pixels[350 * seen.width + 500][3] == 255 && r != g;
            if there && camera.time != last {
                last = camera.time;
                let at = (last - first).as_secs_f32();
                list.push((at, (r as f32 - grey) / (RED.0 as f32 - grey)));
            }
        }
        pump(Duration::from_millis(2));
    }
    list
}

/// Changes its look. That alone is no event for the program, but the move of another window is.
fn activate(window: &TestWindow, other: &TestWindow, on: bool) {
    set_look(window, false, on);
    let (x, y, w, h) = place_of(other.hwnd);
    other.place((x + 1, y, w, h));
}

#[test]
fn colour_goes_and_comes_back_slowly() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let other = TestWindow::new(GREEN, (900, 200, 50, 50));
    for (way, _) in WAYS {
        println!("with {way:?}");
        set_look(&window, false, true);
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        wait_for(
            || match watch(&mut camera, Duration::from_millis(50)).last() {
                Some((_, colour)) if *colour > 0.98 => Ok(()),
                seen => Err(format!("not drawn yet: {seen:?}")),
            },
        );
        let mut between = 0;
        // DWM draws only five frames a second while the display is off, and may miss it all.
        for _ in 0..4 {
            if between > 0 {
                break;
            }
            // The last two turns come while the ones before them still go on.
            for (on, time) in [
                (false, 700),
                (true, 700),
                (false, 700),
                (true, 60),
                (false, 60),
                (true, 700),
            ] {
                activate(&window, &other, on);
                let seen = watch(&mut camera, Duration::from_millis(time));
                println!("active {on}: {seen:.3?}");
                for pair in seen.windows(2) {
                    let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
                    // A turn reaches the screen up to a frame late, and the change before it goes on.
                    let time = t1 - t0 + 1.0 / refresh_rate() as f32;
                    let most = STEEPEST * time / FADE * 100.0 * (1.0 - INACTIVE_COLOUR);
                    assert!((c1 - c0).abs() <= most + 0.02, "a jump from {c0} to {c1}");
                }
                between += seen.iter().filter(|(_, c)| *c > 0.53 && *c < 0.97).count();
                if time == 700 {
                    let end = if on { 1.0 } else { INACTIVE_COLOUR };
                    let last = seen.last().expect("nothing changed").1;
                    assert!((last - end).abs() < 0.02, "ends at {last} instead of {end}");
                }
            }
        }
        assert!(between > 0, "never seen on its way");
    }
}

#[test]
fn a_new_window_starts_without_a_change_of_colour() {
    let _alone = alone();
    let program = Program::with_looks(&[]);
    let mut camera = Camera::on(&program);
    let mut seen = vec![];
    // More than once, because a single one may come between two frames.
    for _ in 0..6 {
        let _window = bare_window(RED, AT, FRAMED, NO_STYLE);
        seen.extend(watch(&mut camera, Duration::from_millis(500)));
    }
    assert!(!seen.is_empty());
    let right = |(_, colour): &(f32, f32)| (colour - INACTIVE_COLOUR).abs() < 0.02;
    assert!(seen.iter().all(right), "{seen:.3?}");
}

/// How many frames showed something else than the window or what lies behind it, while one went away
/// so many times. DWM puts a card in the place of a hidden window's picture. While the display is off
/// it draws so few frames that this hardly ever sees one. Meanwhile, another one may be moving.
fn wrong_frames(way: &[&str], hide: bool, times: u32, busy: bool) -> u32 {
    let (w, h) = screen();
    let _behind = TestWindow::new(GREEN, (0, 0, w - 1, h));
    let other = TestWindow::new(BLUE, (900, 600, 50, 50));
    let program = Program::with_looks(way);
    let mut camera = Camera::on(&program);
    let mut wrong = 0;
    for i in 0..times {
        let window = bare_window(RED, AT, FRAMED, NO_STYLE);
        set_look(&window, false, true);
        // In the card, in the rest of the window, and in its shadow. Neither look nor colour is
        // still changing when it goes.
        let points = [(450, 250), (650, 450), (500, 503)];
        let mut before = None;
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let now = points.map(|(x, y)| seen.at(x, y));
            let same = before.replace(now) == Some(now);
            let drawn = now[..2] == [RED; 2] && now[2] != GREEN;
            (same && drawn).then_some(()).ok_or(format!("{now:?}"))
        });
        // At any moment between two frames, which are 200 ms apart while the display is off.
        let start = Instant::now() + Duration::from_micros((i as u64 * 76_700) % 200_000);
        let mut window = Some(window);
        let mut gone = false;
        let mut step = 0;
        while !gone {
            if start.elapsed() > Duration::from_secs(5) {
                let seen = camera.look().unwrap();
                panic!("the window stays, {:?}", points.map(|(x, y)| seen.at(x, y)));
            }
            if window.is_some() && Instant::now() > start {
                if hide {
                    window.as_ref().unwrap().show(SW_HIDE);
                } else {
                    window = None;
                }
            }
            if busy {
                step += 1;
                other.place((900 + step % 500, 600, 50, 50));
            }
            while let Some(seen) = camera.next() {
                let now = points.map(|(x, y)| seen.at(x, y));
                gone = now == [GREEN; 3];
                if Some(now) != before && !gone {
                    wrong += 1;
                    println!("  {i}: {now:?}");
                }
            }
            pump(Duration::from_millis(1));
        }
    }
    wrong
}

#[test]
fn a_window_goes_in_one_frame() {
    let _alone = alone();
    for (way, _) in WAYS {
        for (hide, busy) in [(true, false), (false, false), (true, true), (false, true)] {
            println!("with {way:?}, hidden {hide}, another moves {busy}");
            assert_eq!(wrong_frames(way, hide, 20, busy), 0);
        }
    }
}
