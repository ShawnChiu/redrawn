//! Checks what files of the user's draw while windows open, close and go to other places, frame by frame, on cloaked windows.
mod support;

use std::time::Duration;
use support::ideal::*;
use support::*;
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNA};

/// After that, there is a picture of a window for when it moves or goes.
const LOOKED_AT: Duration = Duration::from_millis(700);
/// How long the animations take here, in seconds, and how long they are filmed.
const TIME: f32 = 0.4;
const FILM: Duration = Duration::from_millis(600);
/// The same for the focus. The stage looks for it only now and then, for these windows never have it.
const NOTICED: Duration = Duration::from_millis(900);
const PLACE: Place = (400, 200, 900, 600);

/// All three animations drawn by one file.
fn all_by(file: &ShaderFile, more: &str) -> Config {
    let own = format!("{{ style = '{}', time = {TIME} }}", file.name());
    Config::new(&format!(
        "[look]\nopen = {own}\nclose = {own}\nmove = {own}\n{more}"
    ))
}

fn window(color: Rgb, at: Place, dark: bool) -> TestWindow {
    let window = bare_window(color, at, FRAMED, NO_STYLE);
    set_look(&window, dark, true);
    draw_lines(&window, color);
    window
}

/// Lets that much time pass, and says what is seen then. A camera at which nobody looks keeps what was first.
fn rest(camera: &mut Camera, time: Duration) -> Picture {
    let film = camera.film(time);
    film.last()
        .map_or_else(|| camera.look().unwrap().clone(), |(_, seen)| seen.clone())
}

/// How many pixels differ by more than `allowed`, by how much at most, and where the first one is.
fn differences(a: &Picture, b: &Picture, allowed: u8) -> (usize, u8, (usize, usize)) {
    let far = |(a, b): (&[u8; 4], &[u8; 4])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let far = a.pixels.iter().zip(&b.pixels).map(|p| far(p).unwrap());
    let (mut count, mut most, mut first) = (0, 0, (0, 0));
    for (i, far) in far.enumerate() {
        if far > allowed {
            if count == 0 {
                first = (i % a.width, i / a.width);
            }
            count += 1;
        }
        most = most.max(far);
    }
    (count, most, first)
}

/// The same two pictures but for the edges of round corners, which are not cut in the same way.
fn are_alike(a: &Picture, b: &Picture) -> bool {
    let (count, most, _) = differences(a, b, 2);
    count < 200 && most <= 40
}

/// In how many frames of a film something is seen. Shows how it changes.
fn count(what: &str, film: &[(f32, Picture)], is: impl Fn(&Picture) -> bool) -> (usize, usize) {
    let seen: Vec<bool> = film.iter().map(|(_, p)| is(p)).collect();
    let line: String = seen.iter().map(|is| if *is { '#' } else { '.' }).collect();
    println!("{what}: {line}");
    let first = seen.iter().position(|is| *is).unwrap_or(seen.len());
    let many = seen[first..].iter().take_while(|is| **is).count();
    (first, many)
}

/// So many frames as an animation takes, but for a few.
fn is_all_of_it(frames: usize) -> bool {
    (at_60_hz(frames) - 60.0 * TIME).abs() <= 3.0
}

#[test]
fn a_file_that_changes_nothing_shows_the_window_as_it_is() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return Window(uv);");
    for (way, more) in [
        (&["--no-glass"][..], ""),
        (&["--no-glass", "--no-interop"], ""),
        (&[], ""),
        (&[], "xray = true"),
    ] {
        let config = all_by(&file, more);
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        let _below = window(BLUE, (300, 120, 700, 800), false);
        let without = rest(&mut camera, LOOKED_AT + LOOKED_AT);
        let new = window(RED, PLACE, true);
        let film = camera.film(FILM);
        let (_, there) = film.last().unwrap();
        save(there);
        let is_rest = |seen: &Picture| differences(seen, there, 2).0 == 0;
        let is_there = |seen: &Picture| are_alike(seen, there);
        let is_drawn = |seen: &Picture| is_there(seen) && !is_rest(seen);
        println!("{way:?} {more}");
        let (first, many) = count("opens", &film, is_there);
        // Before it paints, it is there with nothing in it.
        assert!(at_60_hz(first) <= 8.0 && first + many == film.len());
        assert!(is_all_of_it(count("a file", &film, is_drawn).1));

        pump(LOOKED_AT);
        camera.look();
        drop(new);
        let film = camera.film(FILM);
        let (_, many) = count("closes", &film, is_there);
        assert!(is_all_of_it(many));
        // Not a frame with anything else.
        assert!(
            film[many..]
                .iter()
                .all(|(_, p)| differences(p, &without, 2).0 == 0)
        );
        assert!(is_all_of_it(count("a file", &film, is_drawn).1));
        says_nothing(program);
    }
}

/// One of the examples does the same as the way that is built in.
#[test]
fn the_example_opens_and_closes_a_window_as_without_it() {
    let _alone = alone();
    let example = include_str!("../shaders/open/zoom.hlsl");
    let (_, body) = example.split_once("SV_Target").unwrap();
    let body = body.trim().strip_prefix('{').unwrap();
    // It makes a mark beside the window, or nobody would know that it is the file that draws.
    let mark = "if (all(at.xy < 100)) return float4(0, 1, 0, 1);";
    let file = ShaderFile::beside_config(
        "own",
        &format!("{mark}\n{}", body.strip_suffix('}').unwrap()),
    );
    let of = |style: &str| {
        let own = format!("{{ style = '{style}', time = {TIME}, curve = 'linear' }}");
        format!("[look]\nopen = {own}\nclose = {own}")
    };
    let films = ["zoom", file.name()].map(|style| {
        let config = Config::new(&of(style));
        let program = Program::with_motion(&["--config", config.path()]);
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        pump(LOOKED_AT);
        let new = window(RED, PLACE, true);
        let opens = camera.film(FILM);
        pump(LOOKED_AT);
        camera.look();
        drop(new);
        let closes = camera.film(FILM);
        says_nothing(program);
        for film in [&opens, &closes] {
            let is_marked = |t: &&Option<[f32; 3]>| **t == Some([0.0, 1.0, 0.0]);
            let marked = told(film).iter().filter(is_marked).count();
            println!("{style}: {marked} frames by a file");
            assert!(if style == "zoom" {
                marked == 0
            } else {
                is_all_of_it(marked)
            });
        }
        [opens, closes]
    });
    // How much of its middle is seen, and how much lets the wallpaper through at its edges.
    let middle = (PLACE.0 + PLACE.2 / 2 + 5, PLACE.1 + PLACE.3 / 2 + 5);
    let of = |seen: &Picture| {
        let (r, ..) = seen.at(middle.0, middle.1);
        let row = &seen.pixels[middle.1 as usize * seen.width..][..seen.width];
        let wide = row.iter().filter(|p| p[2] as f32 > 0.6 * r as f32).count();
        (r as i32, wide as i32)
    };
    let gray = of(&films[0][1].last().unwrap().1).0;
    for both in films[0].iter().zip(&films[1]) {
        let [built_in, own] = [both.0, both.1].map(|film| {
            let all = film.iter().map(|(_, p)| of(p));
            let all: Vec<(i32, i32)> = all.filter(|(r, _)| *r > gray + 20).collect();
            println!("{all:?}");
            all
        });
        // One of the two may begin within a frame.
        let near = |a: &(i32, i32)| {
            let mut all = own.iter();
            all.any(|b| (a.0 - b.0).abs() <= 6 && (a.1 - b.1).abs() <= 3)
        };
        let far = built_in.iter().filter(|a| !near(a)).count();
        assert!(far <= 2, "{far} of {} frames are not there", built_in.len());
    }
}

/// Far from every window.
const BESIDE: (i32, i32) = (60, 60);

/// What a file has written beside the window, frame by frame.
fn told(film: &[(f32, Picture)]) -> Vec<Option<[f32; 3]>> {
    let of = |(_, seen): &(f32, Picture)| {
        let [b, g, r, a] = seen.pixels[BESIDE.1 as usize * seen.width + BESIDE.0 as usize];
        (a == 255).then(|| [r, g, b].map(|v| v as f32 / 255.0))
    };
    film.iter().map(of).collect()
}

#[test]
fn a_file_is_told_what_happens_to_a_window() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return 0;");
    let own = format!(
        "{{ style = '{}', time = {TIME}, curve = 'linear' }}",
        file.name()
    );
    let config = Config::new(&format!(
        "[look]\nopen = {own}\nclose = {own}\nmove = {own}"
    ));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let part = |v: i32| v as f32 / 2000.0;
    let new = (900, 350, PLACE.2, PLACE.3);
    let (wide, high) = screen();
    let round = 13.0 * scale();
    // What it is told while the window opens, moves and closes. None for what changes.
    let same = |all: [f32; 3]| [all.map(Some); 3];
    for (body, wanted) in [
        (
            "return float4(Closing, 0, Progress, 1);",
            [
                [Some(0.0), Some(0.0), None],
                [Some(0.0), Some(0.0), None],
                [Some(1.0), Some(0.0), None],
            ],
        ),
        (
            "return float4(Time < 0.02, Time > 0.36, Time, 1);",
            [[None; 3]; 3],
        ),
        (
            "return float4(Size / 2000, Scale / 4, 1);",
            same([part(PLACE.2), part(PLACE.3), scale() / 4.0]),
        ),
        (
            "return float4(Screen / 4000, Radius / 100, 1);",
            same([wide as f32 / 4000.0, high as f32 / 4000.0, round / 100.0]),
        ),
        ("return float4(Active, Dark, 0, 1);", same([1.0, 1.0, 0.0])),
        (
            "return float4(0, 0, Seed, 1);",
            [[Some(0.0), Some(0.0), None]; 3],
        ),
        (
            "return float4(From.xy / 2000, 0, 1);",
            [
                [Some(part(PLACE.0)), Some(part(PLACE.1)), Some(0.0)],
                [Some(part(PLACE.0)), Some(part(PLACE.1)), Some(0.0)],
                [Some(part(new.0)), Some(part(new.1)), Some(0.0)],
            ],
        ),
        (
            "return float4(To.xy / 2000, 0, 1);",
            [
                [Some(part(PLACE.0)), Some(part(PLACE.1)), Some(0.0)],
                [Some(part(new.0)), Some(part(new.1)), Some(0.0)],
                [Some(part(new.0)), Some(part(new.1)), Some(0.0)],
            ],
        ),
        (
            "return float4(From.zw / 2000, To.z / 2000, 1);",
            same([part(PLACE.2), part(PLACE.3), part(PLACE.2)]),
        ),
        (
            "return float4(all(abs((at.xy - lerp(From.xy, To.xy, Progress)) / Size - uv) < 0.001), 0, 0, 1);",
            same([1.0, 0.0, 0.0]),
        ),
    ] {
        file.write(body);
        // It reads the file again.
        pump(LOOKED_AT);
        camera.look();
        let window = window(RED, PLACE, true);
        let opens = camera.film(FILM);
        window.place(new);
        let moves = camera.film(FILM);
        drop(window);
        let closes = camera.film(FILM);
        println!("{body}");
        let mut seeds = vec![];
        for (i, (film, wanted)) in [opens, moves, closes].iter().zip(wanted).enumerate() {
            let told = told(film);
            let begin = told
                .iter()
                .position(Option::is_some)
                .expect("no file is used");
            let all: Vec<[f32; 3]> = told[begin..].iter().map_while(|t| *t).collect();
            println!("{all:.2?}");
            assert!(is_all_of_it(all.len()));
            for told in &all {
                for (told, wanted) in told.iter().zip(wanted) {
                    assert!(
                        wanted.is_none_or(|w| (told - w).abs() < 0.006),
                        "{told}, {wanted:?}"
                    );
                }
            }
            let third: Vec<f32> = all.iter().map(|t| t[2]).collect();
            if body.contains("Seed") {
                assert!(third.iter().all(|seed| *seed == third[0]));
                seeds.push(third[0]);
            }
            if body.contains("Progress, 1") {
                // Along a straight line, to 1 or back to 0.
                let done = |i: usize| i as f32 / all.len() as f32;
                let wanted = |n: usize| if i == 2 { 1.0 - done(n) } else { done(n) };
                let is_even = |(n, seen): (usize, &f32)| (seen - wanted(n)).abs() < 0.08;
                assert!(third.iter().enumerate().all(is_even));
            }
            if body.contains("Time") {
                assert!(third.is_sorted() && all[0][0] == 1.0 && all[all.len() - 1][1] == 1.0);
            }
        }
        // Another one every time.
        assert!(seeds.is_empty() || seeds.iter().any(|seed| *seed != seeds[0]));
    }
    says_nothing(program);
}

/// Whatever happens on the way, it goes on from where it is, and ends where the window is.
#[test]
fn a_window_can_change_while_a_file_draws_it() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return float4(Progress, Closing, uv.x, 1);");
    let own = format!(
        "{{ style = '{}', time = {TIME}, curve = 'linear' }}",
        file.name()
    );
    let config = Config::new(&format!(
        "[look]\nopen = {own}\nclose = {own}\nmove = {own}"
    ));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    pump(LOOKED_AT);
    let other = window(BLUE, (100, 700, 300, 300), true);
    let after = Duration::from_millis(150);
    // Each of the steps comes so much later than the one before.
    type Step = fn(&TestWindow, &TestWindow);
    let hide: Step = |w, _| w.show(SW_HIDE);
    let show: Step = |w, _| w.show(SW_SHOWNA);
    let away: Step = |w, _| w.place((600, 300, PLACE.2, PLACE.3));
    let back: Step = |w, _| w.place(PLACE);
    let large: Step = |w, _| w.place((300, 100, 1100, 800));
    let below: Step = |w, other| w.put_below(other.hwnd);
    let wait: Step = |_, _| {};
    // And in how many parts of the film the file draws. One can be a part of another.
    for (name, steps, end, parts) in [
        ("closes and is back", vec![hide, show], Some(PLACE), 1),
        (
            "closes, is back, and closes",
            vec![hide, show, hide],
            None,
            1,
        ),
        ("moves", vec![away], Some((600, 300, PLACE.2, PLACE.3)), 1),
        ("moves and closes", vec![away, hide], None, 1),
        (
            "moves twice",
            vec![wait, wait, wait, wait, away, back],
            Some(PLACE),
            2,
        ),
        (
            "becomes larger",
            vec![large],
            Some((300, 100, 1100, 800)),
            1,
        ),
        ("goes below another one", vec![below], Some(PLACE), 1),
        (
            "moves and becomes larger",
            vec![wait, wait, wait, wait, away, large],
            Some((300, 100, 1100, 800)),
            2,
        ),
    ] {
        rest(&mut camera, LOOKED_AT);
        let window = window(RED, PLACE, true);
        let mut steps = steps.into_iter().enumerate();
        let mut next = steps.next();
        let film = camera.film_while(LOOKED_AT * 2, |time| {
            if let Some((i, step)) = next
                && time >= after * (i as u32 + 1)
            {
                step(&window, &other);
                next = steps.next();
            }
        });
        let told = told(&film);
        let line = told.iter().map(|told| match told {
            Some([progress, closing, _]) => {
                format!("{}{:.2}", if *closing > 0.5 { "-" } else { "" }, progress)
            }
            None => ".".into(),
        });
        println!("{name}: {}", line.collect::<Vec<_>>().join(" "));
        for pair in told.windows(2) {
            if let [Some(a), Some(b)] = pair {
                // Another move begins from the start.
                let begins = b[0] < 0.05 && b[1] < 0.5 && name.contains("moves");
                assert!((a[0] - b[0]).abs() < 0.12 || begins, "from {a:?} to {b:?}");
            }
        }
        let begins = |i: usize| told[i].is_some() && (i == 0 || told[i - 1].is_none());
        let found = (0..told.len()).filter(|i| begins(*i)).count();
        assert_eq!(found, parts, "{name}");
        let (_, last) = film.last().unwrap();
        assert_eq!(last.place_of(RED), end, "{name}");
        drop(window);
    }
    says_nothing(program);
}

/// A window manager may have more windows than fit on the screen.
#[test]
fn a_file_draws_windows_that_come_from_beyond_the_screen_and_go_there() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return float4(Progress, Closing, 0, 1);");
    let config = Config::new(&format!(
        "[look]\nmove = {{ style = '{}', time = {TIME}, curve = 'linear' }}",
        file.name()
    ));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let beyond = (screen().0 + 100, PLACE.1, PLACE.2, PLACE.3);
    let window = window(RED, beyond, true);
    for (to, late) in [(PLACE, 6.0), (beyond, 1.0), (PLACE, 6.0)] {
        rest(&mut camera, LOOKED_AT);
        window.place(to);
        let told = told(&camera.film(FILM));
        println!("to {to:?}: {told:.2?}");
        // One that has not been there is captured only from now on.
        let begin = told.iter().position(Option::is_some).unwrap();
        let first = told[begin].unwrap()[0] * 60.0 * TIME;
        assert!(first <= late, "it begins {first} frames late");
        let many = told[begin..].iter().take_while(|t| t.is_some()).count();
        assert!(is_all_of_it(
            many + refresh_rate() as usize * first as usize / 60
        ));
        assert!(told[begin + many..].iter().all(Option::is_none));
    }
    says_nothing(program);
}

/// It need not do anything before.
#[test]
fn a_new_file_draws_a_window_that_was_there_before() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return float4(Active, 1, 0, 1);");
    let config = Config::new("");
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let window = window(RED, PLACE, true);
    set_look(&window, true, false);
    rest(&mut camera, LOOKED_AT * 2);
    let own = format!("{{ style = '{}', time = {TIME} }}", file.name());
    // One that has not been active for long does not become so for a moment.
    config.write(&format!("[look]\nfocus = {own}"));
    let all = middles(&camera.film(LOOKED_AT * 2));
    println!("not active: {all:?}");
    assert!(all.iter().all(|c| *c == (0, 255, 0) || *c == all[0]));
    assert!(all[all.len() - 1] == (0, 255, 0));

    config.write(&format!("[look]\nclose = {own}"));
    rest(&mut camera, LOOKED_AT * 2);
    drop(window);
    let green = |seen: &Picture| seen.at(BESIDE.0, BESIDE.1) == (0, 255, 0);
    let (first, many) = count("closes", &camera.film(FILM), green);
    assert!(first <= 2 && is_all_of_it(many));
    says_nothing(program);
}

#[test]
fn without_a_good_file_windows_zoom_and_glide() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return Nothing;");
    let config = all_by(&file, "");
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    pump(LOOKED_AT);
    let new = (900, 350, PLACE.2, PLACE.3);
    // How many frames a window is drawn by the file in, while it opens, moves and closes, and in how many it is only partly
    // there or neither here nor there.
    let mut go = || {
        let green = |film: &[(f32, Picture)]| {
            let is_green = |t: &&Option<[f32; 3]>| **t == Some([0.0, 1.0, 0.0]);
            told(film).iter().filter(is_green).count()
        };
        let window = window(RED, PLACE, true);
        let opens = camera.film(FILM);
        window.place(new);
        let moves = camera.film(FILM);
        drop(window);
        let closes = camera.film(FILM);
        let middle = |(_, seen): &&(f32, Picture)| {
            let (x, y) = (PLACE.0 + 455, PLACE.1 + 305);
            (20..235).contains(&seen.pixels[y as usize * seen.width + x as usize][3])
        };
        let between = |(_, seen): &&(f32, Picture)| {
            let at = seen.place_of(RED).map_or(0, |(x, ..)| x);
            at > PLACE.0 + 5 && at < new.0 - 5
        };
        let built_in = [
            opens.iter().filter(middle).count(),
            moves.iter().filter(between).count(),
        ];
        let own = [green(&opens), green(&moves), green(&closes)];
        println!("{own:?} by the file, {built_in:?} without it");
        pump(LOOKED_AT);
        (own, built_in)
    };
    let is_built_in = |(own, built_in): ([usize; 3], [usize; 2])| {
        own == [0; 3] && built_in.iter().all(|n| at_60_hz(*n) >= 8.0)
    };
    let is_own = |(own, built_in): ([usize; 3], [usize; 2])| {
        own.into_iter().all(is_all_of_it) && built_in == [0; 2]
    };
    assert!(is_built_in(go()));
    file.write("return float4(0, 1, 0, 1);");
    pump(LOOKED_AT);
    assert!(is_own(go()));
    // One that is no good any more changes nothing.
    file.write("return Neither;");
    pump(LOOKED_AT);
    assert!(is_own(go()));
    config.write("");
    pump(LOOKED_AT);
    let (own, _) = go();
    assert_eq!(own, [0; 3]);
    program.quit();
    let said = program.finish().1;
    println!("{said}");
    assert!(said.contains(" failed 2, "), "once for each mistake");
}

/// What is seen in the middle of the window, frame by frame.
fn middles(film: &[(f32, Picture)]) -> Vec<Rgb> {
    let at = (PLACE.0 + PLACE.2 / 2 + 5, PLACE.1 + PLACE.3 / 2 + 5);
    film.iter().map(|(_, seen)| seen.at(at.0, at.1)).collect()
}

/// How a value goes along a line in so many frames as an animation takes.
fn is_even(values: &[f32], from: f32, to: f32) -> bool {
    let inner = |v: &&f32| (**v - from).abs() > 0.01 && (**v - to).abs() > 0.01;
    let is_there = |v: &f32| (v - to).abs() < 0.01;
    let many = values.iter().filter(inner).count();
    let far = values.windows(2).map(|w| (w[0] - w[1]).abs());
    let sorted = values
        .windows(2)
        .all(|w| (w[1] - w[0]) * (to - from) >= -0.001);
    is_all_of_it(many + 1)
        && sorted
        && far.fold(0.0, f32::max) < 0.12
        && is_there(&values[values.len() - 1])
}

#[test]
fn a_file_draws_windows_that_are_not_active() {
    let _alone = alone();
    // The red of the window is what is left of it when it is active.
    let file = ShaderFile::beside_config(
        "own",
        "return float4(Picture[at.xy].r * Active, 1 - Active, 0.5, 1);",
    );
    let focus = format!(
        "{{ style = '{}', time = {TIME}, curve = 'linear' }}",
        file.name()
    );
    let config = Config::new(&format!(
        "[look]\nopacity = 1\ninactive_saturation = 0\nfocus = {focus}"
    ));
    let program = Program::with_motion(&["--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let window = window(RED, PLACE, true);
    let is_red = |c: &Rgb| c.0 > 100 && c.2 < 40;
    assert!(is_red(&middles(&[(0.0, rest(&mut camera, LOOKED_AT))])[0]));
    for _ in 0..2 {
        // It loses the focus. Until a first picture has gone through the file, it is as it was.
        set_look(&window, true, false);
        let film = middles(&camera.film(NOTICED));
        println!("loses it: {film:?}");
        let begin = film.iter().position(|c| !is_red(c)).unwrap();
        assert!(at_60_hz(begin) <= 8.0);
        let own = &film[begin..];
        assert!(
            own.iter().all(|c| (126..=129).contains(&c.2)),
            "something else"
        );
        let green: Vec<f32> = own.iter().map(|c| c.1 as f32 / 255.0).collect();
        assert!(is_even(&green, 0.0, 1.0));
        // It goes on being drawn by the file. What it paints is seen there.
        assert_eq!(
            middles(&[(0.0, rest(&mut camera, LOOKED_AT))])[0],
            (0, 255, 127)
        );

        set_look(&window, true, true);
        let film = middles(&camera.film(NOTICED + LOOKED_AT));
        println!("gets it: {film:?}");
        let end = film.iter().position(is_red).unwrap();
        assert!(film[end..].iter().all(is_red));
        // And then there is the window itself.
        let own = film[..end].iter().map(|c| c.1 as f32 / 255.0);
        let green: Vec<f32> = own.chain([0.0]).collect();
        assert!(is_even(&green, 1.0, 0.0));
    }
    says_nothing(program);
}

/// Who types into a window that has just got the focus sees that at once.
#[test]
fn a_window_that_gets_the_focus_is_live_all_the_time() {
    let _alone = alone();
    let file = ShaderFile::beside_config(
        "own",
        "return float4(Picture[at.xy].rgb * lerp(0.5, 1, Active), 1);",
    );
    let focus = format!("{{ style = '{}', time = 0.2 }}", file.name());
    let config = Config::new(&format!("[look]\nfocus = {focus}"));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let window = window(RED, PLACE, true);
    set_look(&window, true, false);
    let before = middles(&[(0.0, rest(&mut camera, LOOKED_AT))])[0];
    assert!((90..=110).contains(&before.0), "no file is used");
    let step = Duration::from_millis(100);
    let mut next = 1;
    let mut changes = vec![];
    set_look(&window, true, true);
    let start = std::time::Instant::now();
    let film = camera.film_while(step * 9, |time| {
        if time >= step * next {
            recolour(&window, if next % 2 == 1 { GREEN } else { RED });
            changes.push(start.elapsed().as_secs_f32());
            next += 1;
        }
    });
    let is_green = |c: Rgb| c.1 > c.0;
    let all = middles(&film);
    let mut seen = vec![];
    for i in 1..all.len() {
        if is_green(all[i]) != is_green(all[i - 1]) {
            seen.push(film[i].0);
        }
    }
    println!("changes {changes:.3?}\nseen    {seen:.3?}\n{all:?}");
    assert_eq!(seen.len(), changes.len());
    // In the end there is only DWM's picture.
    let after = |i: usize| seen[i] - changes[i];
    let last = after(seen.len() - 1);
    assert!((0..seen.len()).all(|i| (after(i) - last).abs() < 0.05));
    says_nothing(program);
}

/// A file for windows at any time is told the same.
#[test]
fn a_shader_is_told_how_active_a_window_is() {
    let _alone = alone();
    let file = ShaderFile::beside_config("own", "return float4(0, Active, 0.5, 1);");
    let config = Config::new("");
    let set = |focus: &str| {
        config.write(&format!(
            "[look]\nshader = '{}'\ninactive_saturation = 1\nfocus = {focus}",
            file.name()
        ))
    };
    set(&format!("{{ time = {TIME}, curve = 'linear' }}"));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let window = window(RED, PLACE, true);
    let mut go = |active: bool| {
        rest(&mut camera, LOOKED_AT);
        set_look(&window, true, active);
        let film = middles(&camera.film(NOTICED));
        println!("{active}: {film:?}");
        assert!(film.iter().all(|c| c.0 == 0 && (126..=129).contains(&c.2)));
        film.iter().map(|c| c.1 as f32 / 255.0).collect::<Vec<_>>()
    };
    assert!(is_even(&go(false), 1.0, 0.0));
    assert!(is_even(&go(true), 0.0, 1.0));
    set("'none'");
    let between = |v: &f32| *v > 0.01 && *v < 0.99;
    assert!(!go(false).iter().any(between));
    assert!(!go(true).iter().any(between));
    says_nothing(program);
}

/// Files work together: what draws a window on its way gets what comes out of the one that it goes through at any time.
#[test]
fn a_window_that_goes_through_a_shader_can_be_drawn_by_other_files() {
    let _alone = alone();
    // Red becomes blue, and only while the other file draws, a part of it is green.
    let shader = ShaderFile::beside_config("shader", "return Picture[at.xy].bgra;");
    let own = ShaderFile::beside_config(
        "own",
        "return Window(uv) + float4(0, 0.5, 0, 0) * Contents(uv).a;",
    );
    let own = format!(
        "{{ style = '{}', time = {TIME}, curve = 'linear' }}",
        own.name()
    );
    let all =
        format!("open = {own}\nclose = {own}\nmove = {own}\ninactive_saturation = 1\nopacity = 1");
    let always = format!("[look]\nshader = '{}'\n{all}", shader.name());
    let focus = format!("[look]\nfocus = '{}'\n{all}", shader.name());
    let without = format!("[look]\n{all}");
    let there = (420, 230, PLACE.2, PLACE.3);
    for (way, look, active, is_swapped) in [
        (&[][..], &always, true, true),
        (&["--no-glass"], &always, false, true),
        (&[], &focus, false, true),
        (&[], &focus, true, false),
        // Only with what everybody may use.
        (&["--no-147"], &without, true, false),
        (&["--no-147", "--no-interop"], &always, true, true),
    ] {
        let config = Config::new(look);
        let program = Program::with_motion(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        rest(&mut camera, LOOKED_AT);
        println!("{way:?} {}", if is_swapped { "swapped" } else { "" });
        let window = bare_window(RED, PLACE, FRAMED, NO_STYLE);
        set_look(&window, true, active);
        let (r, g, b) = RED;
        let (r, g, b) = if is_swapped { (b, g, r) } else { (r, g, b) };
        let is = |c: &Rgb, wanted: Rgb| {
            let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
            near(c.0, wanted.0) && near(c.1, wanted.1) && near(c.2, wanted.2)
        };
        let go = |what: &str, film: Vec<(f32, Picture)>, ends: bool| {
            let all = middles(&film);
            println!("{what}: {all:?}");
            let own = |c: &Rgb| is(c, (r, g + 127, b));
            let begin = all.iter().position(own).expect("no file is used");
            let many = all[begin..].iter().take_while(|c| own(c)).count();
            assert!(is_all_of_it(many), "{many} frames");
            // And then the window without that, or nothing.
            let after = &all[begin + many..];
            let wanted = |c: &Rgb| {
                if ends {
                    !own(c) && !is(c, (r, g, b))
                } else {
                    is(c, (r, g, b))
                }
            };
            assert!(!after.is_empty() && after.iter().all(wanted), "{after:?}");
        };
        go("opens", camera.film(FILM + LOOKED_AT), false);
        window.place(there);
        go("moves", camera.film(FILM), false);
        rest(&mut camera, LOOKED_AT);
        drop(window);
        go("closes", camera.film(FILM), true);
        says_nothing(program);
    }
}
