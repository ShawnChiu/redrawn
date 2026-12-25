//! Checks what is seen of the contents of a window while its size changes, frame by frame, on cloaked windows.
mod support;

use std::time::Duration;
use support::ideal::*;
use support::*;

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

/// How far the only window reaches to the right in the row in which `INSIDE` is.
fn width(seen: &Picture) -> i32 {
    let row = &seen.pixels[INSIDE.1 as usize * seen.width..][..seen.width];
    let last = row.iter().rposition(|p| p[3] == 255);
    last.map_or(0, |at| at as i32 + 1) - SMALL.0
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
    for (way, look, keep) in [
        (&["--no-glass"][..], "", true),
        (&["--no-glass", "--no-interop"], "", true),
        (&["--no-glass", "--shader", shader.path()], "", true),
        (&["--no-glass"], "[look]\nresize = 'stretch'", false),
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
        program.quit();
        assert_eq!(program.finish().1.lines().count(), 1, "it complains");
    }
}

/// Neither a line nor a gap where the old contents end or the new ones do.
#[test]
fn nothing_else_is_seen_between_the_contents_in_one_frame() {
    let _alone = alone();
    for way in [&["--no-glass"][..], &["--no-glass", "--no-interop"]] {
        let program = Program::with_motion(way);
        let mut camera = Camera::on(&program);
        let window = window(&mut camera, RED, SMALL);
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
                let edge = border_width() + 1;
                let mut row = SMALL.0 + edge..SMALL.0 + width(seen) - edge;
                if let Some(x) = row.find(|&x| far(seen.at(x, INSIDE.1)) > 6.0) {
                    others.push((to.2, i, x, seen.at(x, INSIDE.1)));
                    save(seen);
                }
            }
        }
        println!("{way:?}: {others:?}");
        // For one frame, DWM's own line and shadow lie over a window that becomes smaller.
        let known = |(to, i, x, _): &&(i32, usize, i32, Rgb)| {
            (*to, *i) == (SMALL.2, 0) && (x - SMALL.0 - SMALL.2).abs() < 60
        };
        assert_eq!(others.iter().filter(known).count(), others.len());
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
    let program = Program::with_motion(&["--no-glass"]);
    let mut camera = Camera::on(&program);
    let window = window(&mut camera, RED, SMALL);
    // Later, there would be something from an earlier time in the new part of the window.
    for times in [[30, 70], [0, 0], [0, 50], [0, 150], [0, 0], [0, 900]] {
        let (all, some, empty) = old_ones(&mut camera, &window, times);
        println!("{times:?} ms: {all:.1} and {some:.1} frames more, {empty:.2} empty");
        // Nobody waits for ever.
        assert!(empty < 0.03 || times[1] == 900);
        assert!(all < 6.5 && some < 5.0);
    }
}
