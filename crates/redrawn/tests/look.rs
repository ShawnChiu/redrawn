//! Checks the look of program windows against its description, on cloaked windows.
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use support::ideal::*;
use support::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How long the change of colour takes, and how much of it is at most done in a hundredth of that time.
const FADE: f32 = 0.25;
const STEEPEST: f32 = 0.03;

#[test]
fn corners_follow_the_superellipse_at_every_size() {
    let _alone = alone();
    // One with a title bar cannot be made that small.
    let window = bare_window(RED, AT, WS_POPUP | WS_THICKFRAME, NO_STYLE);
    for (way, soft) in WAYS {
        println!("with {way:?}");
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        // The last two are too small for whole corners, at any scale.
        let [w, h, side] = [48.0, 19.0, 20.0].map(|v| (v * scale()).round() as i32);
        for (w, h) in [(400, 300), (701, 90), (1201, 803), (w, h), (side, side)] {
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
        // DWM's own shade for the title bar changes after a while.
        let title = COLORREF(0x5a3c46);
        let (kind, to) = (DWMWA_CAPTION_COLOR, &raw const title as _);
        unsafe { DwmSetWindowAttribute(window.hwnd, kind, to, 4) }.unwrap();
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
        let line = dwms_line();
        for y in top + line..top + h - line {
            // Neither the corners nor the line.
            let near = y < top + around || y >= top + h - around;
            let cut = if near { around } else { line };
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
            (1.0 - into / radius).max(0.0).powf(CORNER)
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

/// Without ordinal 147, one that cannot be captured is a public thumbnail. Those lie above everything else that is
/// drawn, so what is above it has to be one, too.
#[test]
fn a_secret_window_keeps_its_place_without_147() {
    let _alone = alone();
    let below = bare_window(GREEN, (100, 100, 400, 300), FRAMED, NO_STYLE);
    let secret = bare_window(BLUE, (300, 200, 400, 300), FRAMED, NO_STYLE);
    let above = bare_window(RED, (600, 300, 400, 300), FRAMED, NO_STYLE);
    let apart = bare_window(RED, (1200, 300, 400, 300), FRAMED, NO_STYLE);
    for window in [&below, &secret, &above, &apart] {
        set_look(window, false, true);
    }
    unsafe { SetWindowDisplayAffinity(secret.hwnd, WDA_MONITOR).unwrap() };
    let program = Program::with_looks(&["--no-147"]);
    let mut camera = Camera::on(&program);
    // Our own captures of it are black.
    let black = (0, 0, 0);
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        let now = [(200, 200), (450, 350), (550, 450), (650, 450), (900, 500)];
        let now = now.map(|(x, y)| seen.at(x, y));
        let right = now == [GREEN, black, black, RED, RED];
        right.then_some(()).ok_or(format!("{now:?}"))
    });
    camera.film(Duration::from_millis(700));
    let seen = camera.look().unwrap();
    save(seen);
    // Only the look has round corners.
    let corners = [(101, 101), (998, 302), (1201, 301)].map(|(x, y)| seen.at(x, y));
    println!("{corners:?}");
    assert!(corners[0] != GREEN && corners[1] == RED && corners[2] != RED);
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
fn never_apart(way: &[&str], place: fn(i32) -> Place, all: bool) {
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
    let program = Program::with_looks(way);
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
    never_apart(&[], |left| (left, 200, 400, 300), true);
}

/// Pulled by its left side. DWM's picture of it may be a frame late, but corners and border have to
/// be those of one and the same moment.
#[test]
fn a_window_that_is_resized_is_never_torn() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    for way in [&[][..], &["--shader", shader.path()]] {
        println!("with {way:?}");
        never_apart(way, |left| (left, 200, 1000 - left, 300), false);
    }
}

/// DWM's picture of a window gets larger later than the window, and smaller sooner than what we draw.
/// Neither may leave a gap between the picture and the shadow beside it.
#[test]
fn picture_and_frame_change_size_in_one_frame() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let shader = ShaderFile::new("same", SAME);
    let ideal = Ideal::new(RED, SIZE, LIGHT);
    let beside = ideal.at(SIZE.0, 150).0[3];
    for (way, grows) in [
        (&[][..], true),
        (&[], false),
        (&["--shader", shader.path()], true),
        (&["--shader", shader.path()], false),
    ] {
        let begin = (AT.0, AT.1, AT.2 + if grows { 0 } else { 500 }, AT.3);
        window.place(begin);
        let program = Program::with_looks(way);
        let mut camera = Camera::on(&program);
        let whole = Ideal::new(RED, (begin.2, begin.3), LIGHT);
        expect_look(&mut camera, &whole, begin, WAYS[0].1);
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
                // Next comes the border.
                let next = end.map_or(0, |end| row[end + 1 + border_width() as usize][3]);
                frames += 1;
                wrong += ((next as f32 - beside).abs() > 15.0) as u32;
            }
        }
        println!("with {way:?}, larger {grows}: {wrong} of {frames} frames have a gap");
        // It is known how large what comes out of a shader is, but only guessed of DWM's picture.
        let allowed = if way.is_empty() { frames / 8 } else { 0 };
        assert!(frames > 20 && wrong <= allowed);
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

/// The border and the shadow go along with the colour, and nothing that is behind them shines through meanwhile.
#[test]
fn border_and_shadow_change_slowly() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", SAME);
    let window = bare_window(BLUE, AT, FRAMED, NO_STYLE);
    let other = TestWindow::new(GREEN, (900, 200, 50, 50));
    let [with, without] = WAYS.map(|(way, _)| way);
    let own = format!("shader = '{}'", file.name());
    for (way, more) in [
        (with, ""),
        (without, ""),
        // Another way of drawing the window begins and ends with that.
        (with, &own[..]),
        (without, &own),
    ] {
        let config = Config::new(&format!(
            "[look]
            border = 8
            border_color = '#00ff00ff'
            shadow_size = 30
            transition = {{ time = 0.4, curve = 'linear' }}
            [[rule]]
            match = {{ focused = false }}
            border_color = '#ff0000ff'
            shadow_size = 15
            {more}"
        ));
        set_look(&window, false, true);
        let program = Program::with_looks(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        pump(Duration::from_millis(500));
        // In the middle of the left side, and beside it.
        let middle = (AT.1 + AT.3 / 2) as usize;
        let points = [AT.0 + 4, AT.0 - 12].map(|x| x as usize);
        let mut ends = vec![];
        for on in [false, true] {
            camera.look();
            activate(&window, &other, on);
            let film = camera.film(Duration::from_millis(800));
            let seen = film
                .iter()
                .map(|(_, p)| points.map(|x| p.pixels[middle * p.width + x]));
            let seen: Vec<[[u8; 4]; 2]> = seen.collect();
            println!("{way:?} {more} active {on}: {seen:?}");
            // Green and blue in BGRA, for there is more of the one the less there is of the other.
            let part = |p: &[[u8; 4]; 2]| if on { p[0][1] } else { p[0][2] } as f32 / 255.0;
            let all: Vec<f32> = seen.iter().map(part).collect();
            // By the times of the frames, for some may be missing.
            let times: Vec<f32> = film.iter().map(|(time, _)| *time).collect();
            let first = all.iter().position(|v| *v > 0.02).expect("no change");
            let last = all.iter().rposition(|v| *v < 0.98).unwrap();
            let takes = (times[last] - times[first]) / (all[last] - all[first]);
            let frame = 1.0 / refresh_rate() as f32;
            assert!((takes - 0.4).abs() <= 3.0 * frame, "it takes {takes} s");
            let between: Vec<f32> = times.windows(2).map(|t| t[1] - t[0]).collect();
            let is_even = |(v, time): (&[f32], &f32)| v[1] - v[0] <= time / 0.4 + 0.06;
            assert!(all.is_sorted() && all.windows(2).zip(&between).all(is_even));
            for [border, _] in &seen {
                assert!(border[3] >= 253, "something shines through");
                assert!((border[1] as i32 + border[2] as i32 - 255).abs() <= 4);
            }
            let shadow: Vec<u8> = seen.iter().map(|p| p[1][3]).collect();
            let far = |v: &[u8]| v[1] as i32 - v[0] as i32;
            let same_way = |v: &[u8]| if on { far(v) >= -1 } else { far(v) <= 1 };
            let is_near = |(v, time): (&[u8], &f32)| far(v).abs() as f32 <= 6.0 + 360.0 * time;
            assert!(shadow.windows(2).all(same_way));
            assert!(shadow.windows(2).zip(&between).all(is_near));
            ends.push(shadow[shadow.len() - 1]);
        }
        assert!(ends[1] > ends[0] + 10, "{ends:?}");
    }
}

/// How large each colour of `palette` is, and how many there are in a row, one below the other for each opacity.
const PATCH: i32 = 20;
const COLORS: [Rgb; 10] = [
    RED,
    GREEN,
    BLUE,
    YELLOW,
    GRAY,
    (0, 0, 0),
    (255, 255, 255),
    (255, 0, 0),
    (0, 255, 0),
    (0, 0, 255),
];
const OPACITIES: [u8; 4] = [255, 200, 100, 0];

/// A window with all of them, that lets something through.
fn palette() -> TestWindow {
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    stop_painting(&window);
    let pixel = |i: i32| {
        let (x, y) = (i % SIZE.0 / PATCH, i / SIZE.0 / PATCH);
        let (r, g, b) = COLORS[x as usize % COLORS.len()];
        let a = OPACITIES[y as usize % OPACITIES.len()];
        [b, g, r, 255].map(|v| (v as f32 * a as f32 / 255.0).round() as u8)
    };
    let pixels: Vec<[u8; 4]> = (0..SIZE.0 * SIZE.1).map(pixel).collect();
    unsafe {
        // Without that, DWM takes all of it for opaque.
        let nowhere = CreateRectRgn(0, 0, -1, -1);
        let through = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: TRUE,
            hRgnBlur: nowhere,
            ..Default::default()
        };
        DwmEnableBlurBehindWindow(window.hwnd, &through).unwrap();
        let _ = DeleteObject(nowhere.into());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE.0,
                biHeight: -SIZE.1,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let (dc, from) = (GetDC(Some(window.hwnd)), pixels.as_ptr().cast());
        let (w, h) = SIZE;
        let lines = SetDIBitsToDevice(
            dc,
            0,
            0,
            w as u32,
            h as u32,
            0,
            0,
            0,
            h as u32,
            from,
            &info,
            DIB_RGB_COLORS,
        );
        assert_eq!(lines, h);
        ReleaseDC(Some(window.hwnd), dc);
    }
    window
}

/// What DWM makes of them has to be what the settings say, also where a window lets something through, and where there is
/// no such colour.
#[test]
fn colours_are_mixed_as_the_file_says() {
    const SAME: [[f32; 4]; 3] = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ];
    let only =
        |[r, g, b]: [f32; 3], add| [[r, 0.0, 0.0, add], [0.0, g, 0.0, add], [0.0, 0.0, b, add]];
    let dark = [
        [0.574, -1.430, -0.144, 1.0],
        [-0.426, -0.430, -0.144, 1.0],
        [-0.426, -1.430, 0.856, 1.0],
    ];
    let _alone = alone();
    let window = palette();
    let mut plain: Option<Picture> = None;
    for (shader, rows, saturation) in [
        ("\"\"", SAME, 1.0),
        ("\"\"", SAME, 0.5),
        ("\"\"", SAME, 0.0),
        ("\"warm\"", only([1.0, 0.85, 0.65], 0.0), 1.0),
        ("\"invert\"", only([-1.0; 3], 1.0), 1.0),
        ("\"invert\"", only([-1.0; 3], 1.0), 0.5),
        ("[3, 2, 1]", only([3.0, 2.0, 1.0], 0.0), 1.0),
        (&format!("{dark:?}"), dark, 1.0),
        (
            "[[1, 0, 0, -0.3], [0, 1, 0, -0.3], [0, 0, 1, -0.3]]",
            only([1.0; 3], -0.3),
            1.0,
        ),
        (
            "[[1, 0, 0, 0.3], [0, 1, 0, 0.3], [0, 0, 1, 0.3]]",
            only([1.0; 3], 0.3),
            1.0,
        ),
    ] {
        let config = Config::new(&format!(
            "[look]\nshader = {shader}\n[[rule]]\nmatch.focused = false\nsaturation = {saturation}"
        ));
        for style in [FRAMED, FRAMED | WS_MAXIMIZE] {
            // Without a look, it keeps the colour that it has without the focus.
            let saturation = if style == FRAMED { saturation } else { 1.0 };
            window.set_style(style);
            let program = Program::with_looks(&["--config", config.path()]);
            let mut camera = Camera::on(&program);
            program.expect_shown(true);
            camera.film(Duration::from_millis(300));
            let seen = camera.look().unwrap().clone();
            let plain = plain.get_or_insert_with(|| seen.clone());
            let mut worst = (0.0, String::new());
            for (y, x) in
                (0..SIZE.1 / PATCH - 1).flat_map(|y| (0..SIZE.0 / PATCH).map(move |x| (y, x)))
            {
                // Those in the corners are cut.
                if x == 0 || x == SIZE.0 / PATCH - 1 || y == 0 {
                    continue;
                }
                let at = |v: i32, from: i32| (from + v * PATCH + PATCH / 2) as usize;
                let at = at(y, AT.1) * seen.width + at(x, AT.0);
                let [b, g, r, a] = plain.pixels[at].map(f32::from);
                let mixed = rows.map(|row| row[0] * r + row[1] * g + row[2] * b + row[3] * a);
                let gray = 0.213 * mixed[0] + 0.715 * mixed[1] + 0.072 * mixed[2];
                let [r, g, b] = mixed.map(|v| (gray + (v - gray) * saturation).clamp(0.0, 255.0));
                let off = seen.pixels[at].iter().zip([b, g, r, a]);
                let off = off.map(|(s, w)| (*s as f32 - w).abs()).fold(0.0, f32::max);
                if off > worst.0 {
                    let from = plain.pixels[at];
                    worst = (
                        off,
                        format!("{:?} of {from:?}, not {:?}", seen.pixels[at], [b, g, r, a]),
                    );
                }
            }
            println!("{shader} {saturation} {}: {worst:?}", style == FRAMED);
            assert!(worst.0 <= 1.01);
        }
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
fn wrong_frames(way: &[&str], how: &str, times: u32, busy: bool) -> u32 {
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
                match how {
                    "hidden" => window.as_ref().unwrap().show(SW_HIDE),
                    "minimized" => window.as_ref().unwrap().show(SW_SHOWMINNOACTIVE),
                    _ => window = None,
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
        for how in ["hidden", "closed", "minimized"] {
            for busy in [false, true] {
                println!("with {way:?}, {how}, another moves {busy}");
                assert_eq!(wrong_frames(way, how, 20, busy), 0);
            }
        }
    }
}
