//! Checks what is seen of the contents of a window while its size changes, frame by frame, on cloaked windows.
mod support;

use std::path::Path;
use std::time::Duration;
use support::ideal::*;
use support::*;
use windows::Win32::Graphics::Dwm::DWMWCP_ROUND;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const SMALL: Place = (300, 200, 600, 400);
const LARGE: Place = (300, 200, 1100, 800);
/// Inside both, and beside the lines.
const INSIDE: (i32, i32) = (515, 355);
/// After that, there is a picture of a window for when its size changes.
const LOOKED_AT: Duration = Duration::from_millis(700);
const ON_THE_WAY: Duration = Duration::from_millis(400);

/// Seen for long enough to be covered by its own contents when its size changes.
fn window(camera: &mut Camera, color: Rgb, at: Place) -> TestWindow {
    let window = bare_window(color, at, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        let there = seen.pixels[INSIDE.1 as usize * seen.width + INSIDE.0 as usize][3] > 0;
        there.then_some(()).ok_or("it is not there".into())
    });
    pump(LOOKED_AT);
    window
}

/// The file that does the same as the built-in way.
fn example() -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = folder.join("../../docs/examples/shaders/resize/crop.hlsl");
    format!("[look]\nresize = '{}'", file.display())
}

/// How far the only window reaches to the right in the row in which `INSIDE` is.
fn width(seen: &Picture) -> i32 {
    let row = &seen.pixels[INSIDE.1 as usize * seen.width..][..seen.width];
    let last = row.iter().rposition(|p| p[3] == 255);
    last.map_or(0, |at| at as i32 + 1) - SMALL.0
}

/// How far down it does in that column.
fn height(seen: &Picture) -> i32 {
    let mut column = seen.pixels[INSIDE.0 as usize..].iter().step_by(seen.width);
    let last = column.rposition(|p| p[3] == 255);
    last.map_or(0, |at| at as i32 + 1) - SMALL.1
}

/// Whether every line is where it is while the window rests, as far as `to`.
fn lines_are_there(seen: &Picture, to: i32) -> bool {
    let green = |x: i32| seen.at(SMALL.0 + x, INSIDE.1).1 as i32;
    (1..(to - 20) / LINES).all(|i| green(i * LINES + 1) + 15 < green(i * LINES + 20))
}

#[test]
fn contents_keep_their_size_in_one_frame_after_the_other() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    let (built_in, example) = ("".to_string(), example());
    for (way, look, keep) in [
        (&["--no-glass"][..], &built_in, true),
        (&["--no-glass", "--no-interop"], &built_in, true),
        (&["--no-glass", "--shader", shader.path()], &built_in, true),
        (&["--no-glass"], &example, true),
        (&["--no-glass", "--no-interop"], &example, true),
        (&["--no-glass"], &"[look]\nresize = 'stretch'".into(), false),
    ] {
        let config = Config::new(look);
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        draw_lines(&window, RED);
        for (to, color) in [(LARGE, BLUE), (SMALL, RED), (LARGE, BLUE), (SMALL, RED)] {
            pump(LOOKED_AT);
            draw_lines(&window, color);
            window.place(to);
            let film = camera.film(ON_THE_WAY);
            let all: Vec<_> = film.iter().map(|(_, seen)| width(seen)).collect();
            // Where a window grows, its new contents are still to come.
            let as_it_is =
                |(_, seen): &(f32, Picture)| lines_are_there(seen, width(seen).min(SMALL.2));
            let others = film.iter().enumerate().filter(|(_, seen)| !as_it_is(seen));
            let others: Vec<usize> = others.map(|(i, _)| i).collect();
            println!("{way:?} {look} to {}: not {others:?} of {all:?}", to.2);
            let between = all
                .iter()
                .filter(|w| (SMALL.2 + 9..LARGE.2 - 9).contains(w));
            assert!(at_60_hz(between.count()) >= 6.0);
            if keep && let Some(&at) = others.get((to == SMALL) as usize) {
                save(&film[at].1);
            }
            // For one frame, DWM's own line and shadow lie over a window that becomes smaller.
            assert_eq!(others.len() <= (to == SMALL) as usize, keep, "{others:?}");
            let (_, last) = film.last().unwrap();
            assert!(lines_are_there(last, to.2) && last.at(INSIDE.0, INSIDE.1) == color);
        }
        drop(window);
        says_nothing(program);
    }
}

/// Neither a line nor a gap where the old contents end or the new ones do.
#[test]
fn nothing_else_is_seen_between_the_contents_in_one_frame() {
    let _alone = alone();
    let (built_in, example) = ("".to_string(), example());
    for (way, look) in [
        (&["--no-glass"][..], &built_in),
        (&["--no-glass", "--no-interop"], &built_in),
        (&["--no-glass"], &example),
        (&["--no-glass"], &"[look]\nresize.curve = 'spring'".into()),
    ] {
        let config = Config::new(look);
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        prefer_corners(&window, DWMWCP_ROUND);
        // How far a colour is from all that lie between the two.
        let far = |(r, g, b): Rgb| {
            let part = (r as f32 - BLUE.0 as f32) / (RED.0 as f32 - BLUE.0 as f32);
            let both = |old: u8, new: u8| old as f32 * part + new as f32 * (1.0 - part);
            let (green, blue) = (both(RED.1, BLUE.1), both(RED.2, BLUE.2));
            (g as f32 - green).abs().max((b as f32 - blue).abs())
        };
        let mut others = vec![];
        for round in 0..6 {
            let (to, color) = [(LARGE, BLUE), (SMALL, RED)][round % 2];
            pump(LOOKED_AT + Duration::from_millis(3 * round as u64));
            recolour(&window, color);
            window.place(to);
            for (i, (_, seen)) in camera.film(ON_THE_WAY).iter().enumerate() {
                // In the middle, and where Windows cuts the corners of the smaller one, but not those of the window.
                let (edge, round) = (border_width() + 1, 24);
                let mut rows = vec![(INSIDE.1, edge, 6.0), (SMALL.1 + edge, round, 30.0)];
                if height(seen) > SMALL.3 + round {
                    rows.push((SMALL.1 + SMALL.3 - edge, edge, 30.0));
                }
                for (y, edge, most) in rows {
                    let mut row = SMALL.0 + edge..SMALL.0 + width(seen) - edge;
                    if let Some(x) = row.find(|&x| far(seen.at(x, y)) > most) {
                        others.push((to.2, i, x, seen.at(x, y)));
                        save(seen);
                    }
                }
            }
        }
        println!("{way:?} {look}: {others:?}");
        // For one frame, DWM's own line and shadow lie over a window that becomes smaller.
        let known = |(to, i, x, _): &&(i32, usize, i32, Rgb)| {
            (*to, *i) == (SMALL.2, 0) && [0, SMALL.2].iter().any(|at| (x - SMALL.0 - at).abs() < 60)
        };
        assert_eq!(others.iter().filter(known).count(), others.len());
    }
}

/// A border or a scroll bar that a window had at its end is not left behind in the middle of it.
#[test]
fn the_old_end_of_a_window_that_grows_is_not_seen_in_one_frame() {
    let _alone = alone();
    let (built_in, example) = ("".to_string(), example());
    for (way, look) in [
        (&["--no-glass"][..], &built_in),
        (&["--no-glass", "--no-interop"], &built_in),
        (&["--no-glass"], &example),
    ] {
        let config = Config::new(look);
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        draw_bars(&window, RED);
        for _ in 0..3 {
            pump(LOOKED_AT);
            window.place(LARGE);
            let film = camera.film(ON_THE_WAY);
            // Until there are new contents, what is new of the window looks like that, too.
            let is_dark = |seen: &Picture, (x, y): (i32, i32)| seen.at(x, y).0 < RED.0 / 2;
            let (right, lower) = (SMALL.0 + SMALL.2, SMALL.1 + SMALL.3);
            let left_behind = |seen: &Picture| {
                let at = |by: i32| [(right + by, INSIDE.1), (INSIDE.0, lower + by)];
                let mut ends = at(-BAR / 2).into_iter().zip(at(BAR));
                ends.any(|(old, new)| is_dark(seen, old) && !is_dark(seen, new))
            };
            let wrong = film.iter().filter(|(_, seen)| left_behind(seen));
            let wrong: Vec<f32> = wrong.map(|(time, _)| time - film[0].0).collect();
            println!("{way:?} {look}: {wrong:.3?} of {} frames", film.len());
            assert!(at_60_hz(film.len()) > 15.0 && wrong.is_empty());
            window.place(SMALL);
        }
    }
}

/// It is larger for a while than it will be. There are no contents for that, so they are stretched a little.
#[test]
fn a_window_takes_its_contents_along_beyond_its_size_in_one_frame_after_the_other() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    let config = Config::new("[look]\nresize = { time = 0.5, curve = 'overshoot' }");
    for more in [&[][..], &["--no-interop"], &["--shader", shader.path()]] {
        let args = [&["--no-glass", "--config", config.path()], more].concat();
        let program = Program::with_motion(&args);
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        for (to, color) in [(LARGE, BLUE), (SMALL, RED), (LARGE, BLUE)] {
            draw_lines(&window, color);
            pump(LOOKED_AT);
            window.place(to);
            let film = camera.film(Duration::from_millis(700));
            let all: Vec<i32> = film.iter().map(|(_, seen)| width(seen)).collect();
            println!("{more:?} to {}: {all:?}", to.2);
            let beyond = |w: &&i32| if to == LARGE { **w > 1120 } else { **w < 580 };
            assert!(at_60_hz(all.iter().filter(beyond).count()) >= 5.0);
            // Up to its border, which is not opaque.
            assert!((all[all.len() - 1] - to.2).abs() <= border_width());
            for (i, (_, seen)) in film.iter().enumerate() {
                let w = width(seen);
                let stretched = (w as f32 / LARGE.2 as f32).max(1.0);
                let green = |x: i32| seen.at(SMALL.0 + x, INSIDE.1).1 as i32;
                // The old ones still end here, and new ones are still to come.
                let lines = 1..(w.min(SMALL.2) - 40) / LINES;
                let is_there = lines.clone().all(|line| {
                    let x = (line * LINES) as f32 * stretched;
                    let near = x as i32 - 2..x as i32 + 5;
                    near.map(green).min().unwrap() + 12 < green(x as i32 + 20)
                });
                // For one frame, DWM's own line and shadow lie over a window that becomes smaller.
                if !is_there && (to == LARGE || i > 0) {
                    save(seen);
                    panic!("not all of the lines {lines:?} are there in frame {i} of {w}");
                }
            }
        }
        says_nothing(program);
    }
}

/// How long all of the old contents are seen, and any of them, of a window that gets another size, and how much is seen of it
/// while it is empty. For `stale` milliseconds, its old contents are still in it, and then nothing until `painted`. The times
/// are what is more than the program is to take for it, in frames.
fn old_ones(
    camera: &mut Camera,
    window: &TestWindow,
    [stale, painted]: [u64; 2],
) -> (f32, f32, f32) {
    let [stale, painted] = [stale, painted].map(Duration::from_millis);
    draw_lines(window, RED);
    window.place(SMALL);
    pump(LOOKED_AT);
    stop_painting(window);
    window.place(LARGE);
    let mut left = vec![(painted, BLUE, true), (stale, GREEN, false)];
    let mut go_on = |now: Duration| {
        while let Some((_, color, lines)) = left.pop_if(|step| now >= step.0) {
            if lines {
                draw_lines(window, color);
            } else {
                recolour(window, color);
            }
        }
    };
    // Before the camera is busy.
    go_on(Duration::ZERO);
    pump(Duration::ZERO);
    let film = camera.film_while(ON_THE_WAY, go_on);
    let colors: Vec<Rgb> = film.iter().map(|(_, p)| p.at(INSIDE.0, INSIDE.1)).collect();
    let part = |c: u8, from: u8, to: u8| (c as f32 - from as f32) / (to as f32 - from as f32);
    // In the old part of the window as well as in the new one.
    let green = |seen: &Picture| {
        let edge = border_width() + 1;
        let row = SMALL.0 + edge..SMALL.0 + width(seen) - edge;
        let all = row.map(|x| part(seen.at(x, INSIDE.1).1, BLUE.1, GREEN.1));
        all.fold(0.0, f32::max)
    };
    let empty = film.iter().map(|(_, seen)| green(seen));
    let empty: Vec<f32> = empty.collect();
    // What is there in the end.
    let other = if painted < ON_THE_WAY { BLUE } else { GREEN };
    let red = colors.iter().map(|c| part(c.0, other.0, RED.0));
    let red: Vec<f32> = red.collect();
    println!("old {red:.2?}\nempty {empty:.2?}");
    let until = |least: f32| {
        let at = red.iter().position(|r| *r < least).expect("they stay");
        film[at].0 - film[0].0
    };
    let empty = empty.into_iter().fold(0.0, f32::max);
    // They wait for the program until the window has got there, and fade for a while.
    let begins = painted.as_secs_f32().clamp(0.025, 0.25);
    let ends = (begins + 0.1).max(0.25);
    let more = |time: f32, than: f32| (time - than) * refresh_rate() as f32;
    (more(until(0.98), begins), more(until(0.02), ends), empty)
}

#[test]
fn old_contents_wait_for_new_ones_in_one_frame_after_the_other() {
    let _alone = alone();
    for look in ["".to_string(), example()] {
        let config = Config::new(&look);
        let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        // Later, there would be something from an earlier time in the new part of the window.
        for times in [[30, 70], [0, 0], [0, 50], [0, 150], [0, 0], [0, 900]] {
            let (all, some, empty) = old_ones(&mut camera, &window, times);
            println!("{look} {times:?} ms: {all:.1} and {some:.1} frames more, {empty:.2} empty");
            // Nobody waits for ever.
            assert!(empty < 0.03 || times[1] == 900);
            // Some of that goes by the frames, and some is the time that it takes to look at pictures.
            let late = 4.0 + 0.04 * refresh_rate() as f32;
            assert!(all < late && some < late - 1.5);
        }
    }
}

/// What a file of the user's own is told.
#[test]
fn a_file_draws_a_window_on_its_way_in_one_frame_after_the_other() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "");
    let config = Config::new(&format!("[look]\nresize = '{}'", file.name()));
    let scale = (scale() / 4.0 * 255.0).round() as i32;
    let of_2000 = |length: i32| (length as f32 / 2000.0 * 255.0).round() as i32;
    let near = |(r, g, b): Rgb, wanted: [i32; 3]| {
        let far = [r, g, b].map(|c| c as i32).into_iter().zip(wanted);
        far.into_iter().all(|(a, b)| b < 0 || (a - b).abs() <= 1)
    };
    let (small, large) = (of_2000(SMALL.2), of_2000(LARGE.2));
    for (body, wanted) in [
        (
            "return float4(Progress, OldSize.x / 2000, NewSize.x / 2000, 1);",
            [-1, small, large],
        ),
        (
            "return float4(Progress, OldSize.y / 2000, NewSize.y / 2000, 1);",
            [-1, of_2000(SMALL.3), of_2000(LARGE.3)],
        ),
        (
            "return float4(Scale / 4, Active, Dark, 1);",
            [scale, 255, 0],
        ),
        (
            "return float4(all(abs(at.xy / Size - uv) < 0.0005), Size.x / 2000, 1, 1);",
            [255, -1, 255],
        ),
        ("return float4(0, Seed, 1, 1);", [0, -1, 255]),
    ] {
        file.write(body);
        let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, YELLOW, SMALL);
        pump(LOOKED_AT);
        camera.look();
        window.place(LARGE);
        let film = camera.film(ON_THE_WAY);
        let colors: Vec<Rgb> = film.iter().map(|(_, p)| p.at(INSIDE.0, INSIDE.1)).collect();
        println!("{body} {colors:?}");
        let is_own = |c: &Rgb| near(*c, wanted);
        let begin = colors
            .iter()
            .position(is_own)
            .expect("the file is not used");
        let end = colors.iter().rposition(is_own).unwrap() + 1;
        // From the first frame on, and until it has got there.
        assert!(begin <= 1 && at_60_hz(end - begin) >= 8.0);
        assert!(colors[begin..end].iter().all(is_own));
        assert!(colors[end..].iter().all(|c| *c == YELLOW) && end < colors.len());
        if body.contains("Progress") {
            let progress: Vec<u8> = colors[begin..end].iter().map(|c| c.0).collect();
            assert!(progress.is_sorted() && progress[0] < 9 && progress[progress.len() - 1] > 240);
        }
        if body.contains("Seed") {
            assert!(colors[begin..end].iter().all(|c| *c == colors[begin]));
        }
        if body.contains(" Size.x") {
            for (_, seen) in &film[begin..end] {
                let told = seen.at(INSIDE.0, INSIDE.1).1 as i32;
                assert!(
                    (told - of_2000(width(seen))).abs() <= 1,
                    "{told}, not {}",
                    width(seen)
                );
            }
        }
        drop(window);
    }
}

/// It draws with what has come out of the shader that the window goes through.
#[test]
fn a_file_draws_a_window_with_a_shader_in_one_frame_after_the_other() {
    let _alone = alone();
    let shader = ShaderFile::beside_config("shader", "return Picture[at.xy].bgra;");
    let file = ShaderFile::beside_config(
        "own",
        "return lerp(Old[int2(at.xy) % OldSize], New[at.xy], Progress) + float4(0, 0.5, 0, 0);",
    );
    let config = Config::new(&format!("[look]\nresize = '{}'", file.name()));
    for way in [&["--no-glass"][..], &["--no-glass", "--no-147"]] {
        let own = ["--config", config.path(), "--shader", shader.path()];
        let program = Program::with_motion(&[way, &own].concat());
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
        window.place(LARGE);
        recolour(&window, BLUE);
        let film = camera.film(ON_THE_WAY);
        let colors: Vec<Rgb> = film.iter().map(|(_, p)| p.at(INSIDE.0, INSIDE.1)).collect();
        println!("{way:?} {colors:?}");
        let near = |(r, g, b): Rgb, (wanted, more): (Rgb, u8)| {
            // Red and blue have changed places.
            let far = [(r, wanted.2), (g, wanted.1 + more), (b, wanted.0)];
            far.iter().all(|(a, b)| a.abs_diff(*b) <= 2)
        };
        let is_own = |c: &Rgb| c.1 >= RED.1.min(BLUE.1) + 120;
        let begin = colors.iter().position(is_own).expect("no file is used");
        let many = colors[begin..].iter().take_while(|c| is_own(c)).count();
        assert!(begin <= 1 && at_60_hz(many) >= 8.0);
        assert!(near(colors[begin], (RED, 127)));
        assert!(near(colors[begin + many - 1], (BLUE, 127)));
        let after = &colors[begin + many..];
        assert!(!after.is_empty() && after.iter().all(|c| near(*c, (BLUE, 0))));
        says_nothing(program);
    }
}

#[test]
fn without_a_good_file_contents_keep_their_size() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return Nothing;");
    let config = Config::new(&format!("[look]\nresize = '{}'", file.name()));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    let window = window(&mut camera, RED, SMALL);
    draw_lines(&window, RED);
    let mut go = |to: Place| {
        pump(LOOKED_AT);
        camera.look();
        window.place(to);
        let film = camera.film(ON_THE_WAY);
        film.into_iter().map(|(_, seen)| seen).collect::<Vec<_>>()
    };
    let is_green = |seen: &&Picture| seen.at(INSIDE.0, INSIDE.1) == (0, 255, 0);
    let kept = |film: &[Picture]| film.iter().all(|seen| lines_are_there(seen, SMALL.2));
    assert!(kept(&go(LARGE)));
    file.write("return float4(0, 1, 0, 1);");
    let film = go(SMALL);
    assert!(at_60_hz(film.iter().filter(is_green).count()) >= 8.0);
    assert!(!is_green(&film.last().unwrap()));
    // One that is no good any more changes nothing.
    file.write("return Neither;");
    assert!(at_60_hz(go(LARGE).iter().filter(is_green).count()) >= 8.0);
    config.write("");
    assert!(
        go(SMALL)
            .iter()
            .skip(1)
            .all(|seen| lines_are_there(seen, SMALL.2))
    );
    program.quit();
    let said = program.finish().1;
    println!("{said}");
    assert!(said.contains(" failed 2, "), "once for each mistake");
}

/// Larger than both sizes that the file began with, then smaller, then gone.
#[test]
fn a_window_can_change_again_while_a_file_draws_it() {
    let _alone = alone();
    let config = Config::new(&example());
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    for wait in [30, 110] {
        let window = window(&mut camera, RED, SMALL);
        pump(LOOKED_AT);
        for at in [
            LARGE,
            (200, 100, 1300, 900),
            (300, 200, 500, 300),
            (250, 150, 900, 850),
        ] {
            window.place(at);
            recolour(&window, BLUE);
            pump(Duration::from_millis(wait));
        }
        camera.film(ON_THE_WAY);
        let seen = camera.look().unwrap().place_of(BLUE);
        assert_eq!(seen, Some((250, 150, 900, 850)));
        pump(LOOKED_AT);
        window.place(SMALL);
        pump(Duration::from_millis(wait));
        window.show(SW_HIDE);
        pump(ON_THE_WAY);
        camera.expect(&[]);
        drop(window);
    }
    says_nothing(program);
}
