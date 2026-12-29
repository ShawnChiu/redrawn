//! Checks that windows look as a file of settings says, on cloaked windows.
mod support;

use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use support::ideal::*;
use support::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[test]
fn corners_go_by_the_file() {
    expect_files(&[
        ("", BUILT_IN),
        (
            "radius = 0",
            Numbers {
                radius: 0.0,
                ..BUILT_IN
            },
        ),
        (
            "radius = 40",
            Numbers {
                radius: 40.0,
                ..BUILT_IN
            },
        ),
        (
            "corner = 'round'",
            Numbers {
                corner: 2.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = 30\ncorner = 'round'",
            Numbers {
                border: 4.0,
                radius: 30.0,
                corner: 2.0,
                ..BUILT_IN
            },
        ),
        (
            "corner = 'square'",
            Numbers {
                corner: f32::INFINITY,
                ..BUILT_IN
            },
        ),
        (
            "corner = 'scoop'",
            Numbers {
                corner: 0.5,
                ..BUILT_IN
            },
        ),
        (
            "corner = 6\nradius = 40",
            Numbers {
                corner: 6.0,
                radius: 40.0,
                ..BUILT_IN
            },
        ),
        // As wide in the corners as beside them, however straight or sharp those are.
        (
            "border = 4\nradius = 30\ncorner = 'bevel'",
            Numbers {
                border: 4.0,
                radius: 30.0,
                corner: 1.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = 30\ncorner = 6",
            Numbers {
                border: 4.0,
                radius: 30.0,
                corner: 6.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = 30\ncorner = 'scoop'",
            Numbers {
                border: 4.0,
                radius: 30.0,
                corner: 0.5,
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = 30\ncorner = 'notch'",
            Numbers {
                border: 4.0,
                radius: 30.0,
                corner: 0.0,
                ..BUILT_IN
            },
        ),
        // Clockwise from the upper left one.
        (
            "radius = [13, 6, 0, 10]",
            Numbers {
                corners: Some([13.0, 6.0, 0.0, 10.0].map(|radius| (radius, CORNER))),
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = [30, 14, 40, 20]\ncorner = ['round', 'notch', 3, 'scoop']",
            Numbers {
                border: 4.0,
                corners: Some([(30.0, 2.0), (14.0, 0.0), (40.0, 3.0), (20.0, 0.5)]),
                ..BUILT_IN
            },
        ),
        (
            "border = 2\nradius = [30, 14, 40, 8]\ncorner = ['round', 'square', 2.618, 2]",
            Numbers {
                border: 2.0,
                corners: Some([(30.0, 2.0), (0.0, 2.0), (40.0, CORNER), (8.0, 2.0)]),
                ..BUILT_IN
            },
        ),
        // A circle after a piece of the side, which leaves it half of the radius.
        (
            "border = 2\nradius = 36\ncorner = 'M0,40 V20 A20,20 0 0 1 20,0 H40'",
            Numbers {
                border: 2.0,
                radius: 18.0,
                corner: 2.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 4\nradius = 25\ncorner = ['m0,2 h2 v-2', 'M0,1 L1,0', 'M0,9 C0,9 0,0 0,0 L9,0', 'M0,3 a3 3 0 003-3']",
            Numbers {
                border: 4.0,
                corners: Some([(25.0, 0.0), (25.0, 1.0), (0.0, 2.0), (25.0, 0.5)]),
                ..BUILT_IN
            },
        ),
        // The hole in the shadow reaches further than the notch, and far beyond what the shadow makes softer.
        (
            "border = 12\nradius = 8\ncorner = 'notch'\nshadow_size = 2.4\nshadow_y = 0",
            Numbers {
                border: 12.0,
                radius: 8.0,
                corner: 0.0,
                shadow: Some((2.4, 0.0, 0.62)),
                ..BUILT_IN
            },
        ),
    ]);
}

#[test]
fn border_and_shadow_go_by_the_file() {
    expect_files(&[
        (
            "border = 0",
            Numbers {
                border: 0.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 4",
            Numbers {
                border: 4.0,
                ..BUILT_IN
            },
        ),
        // Wider than its corners are round.
        (
            "border = 12\nradius = 4",
            Numbers {
                border: 12.0,
                radius: 4.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 0\nradius = 0",
            Numbers {
                border: 0.0,
                radius: 0.0,
                ..BUILT_IN
            },
        ),
        (
            "border = 3\nborder_color = [\"#ff0000\", \"#0000ff80\"]",
            Numbers {
                border: 3.0,
                colors: Some([((255, 0, 0), 255), ((0, 0, 255), 128)]),
                ..BUILT_IN
            },
        ),
        (
            "shadow = false",
            Numbers {
                shadow: Some((1.0, 0.0, 0.0)),
                ..BUILT_IN
            },
        ),
        (
            "shadow_size = 14\nshadow_y = 6\nshadow_opacity = 0.9",
            Numbers {
                shadow: Some((14.0, 6.0, 0.9)),
                ..BUILT_IN
            },
        ),
        (
            "saturation = 1",
            Numbers {
                inactive_colour: 1.0,
                ..BUILT_IN
            },
        ),
        (
            "[[rule]]\nmatch.focused = false\nsaturation = 0",
            Numbers {
                inactive_colour: 0.0,
                ..BUILT_IN
            },
        ),
    ]);
}

/// The look that each of these settings gives a window.
fn expect_files(cases: &[(&str, Numbers)]) {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    for &(text, look) in cases {
        let config = Config::new(&format!("[look]\n{text}"));
        for (way, soft) in WAYS {
            let mut look = look;
            if !way.is_empty() {
                // Its edges are too soft to compare any but the usual corners.
                if look.radius > RADIUS || look.border > 1.0 {
                    continue;
                }
                // It has a circle for most others.
                if look.corner != CORNER && look.corner.is_finite() {
                    look.corner = 2.0;
                }
            }
            println!("with {way:?} and {text:?}");
            let program = Program::with_looks(&[way, &["--config", config.path()]].concat());
            let mut camera = Camera::on(&program);
            for state in [(false, true), (true, false)] {
                set_look(&window, state.0, state.1);
                let ideal = Ideal::with(&look, RED, SIZE, state);
                let all = look.corners.unwrap_or([(look.radius, look.corner); 4]);
                // An edge is softer the more it slants.
                let slanting = if all.iter().any(|c| c.1 == 1.0) {
                    0.15
                } else {
                    soft.0
                };
                // Without a shadow behind them, soft corners are a little further off.
                expect_look(&mut camera, &ideal, AT, (slanting, 1.2 * soft.1));
            }
        }
    }
}

/// What comes out of the shader here.
const BLUE_OUT: Rgb = (0, 0, 255);

fn own_name() -> String {
    let own = std::env::current_exe().unwrap();
    own.file_name().unwrap().to_str().unwrap().to_string()
}

#[test]
fn a_program_can_have_a_look_of_its_own() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let square = Numbers {
        radius: 0.0,
        ..BUILT_IN
    };
    let wide = Numbers {
        border: 3.0,
        ..square
    };
    let config = Config::new("");
    let program = Program::with_looks(&["--config", config.path()]);
    let mut camera = Camera::on(&program);
    for (name, look) in [
        (own_name().to_uppercase(), Some(wide)),
        ("other.exe".into(), Some(square)),
        (own_name(), None),
    ] {
        let more = if look.is_some() {
            "border = 3"
        } else {
            "plain = true"
        };
        config.write(&format!(
            "[look]\nradius = 0\n[[rule]]\nmatch.exe = \"{name}\"\n{more}"
        ));
        match look {
            Some(look) => {
                let ideal = Ideal::with(&look, RED, SIZE, (false, true));
                expect_look(&mut camera, &ideal, AT, WAYS[0].1);
            }
            None => camera.expect(&[(&window, AT)]),
        }
    }
}

/// The first look has square corners and a wide border of BLUE_OUT, and the other one round corners, a narrow green border and
/// a larger shadow. `more` is said for both.
fn two_looks(more: &str) -> (Config, [Numbers; 2]) {
    let config = Config::new(&format!(
        "[look]
        radius = 0
        border = 4
        border_color = '#0000ff'
        {more}
        [[rule]]
        match = 'focused && !dark'
        radius = 30
        border = 2
        border_color = '#00ff00'"
    ));
    let without = Numbers {
        radius: 0.0,
        border: 4.0,
        colors: Some([(BLUE_OUT, 255); 2]),
        ..BUILT_IN
    };
    let with = Numbers {
        radius: 30.0,
        border: 2.0,
        colors: Some([((0, 255, 0), 255); 2]),
        ..BUILT_IN
    };
    (config, [without, with])
}

/// Then nothing may be left of the other look: the corner of the window is full or empty, and never in between.
#[test]
fn a_rule_can_go_by_the_focus() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let (config, [without, with]) = two_looks("transition = 'none'");
    for (way, soft) in WAYS {
        println!("with {way:?}");
        set_look(&window, false, true);
        let program = Program::with_looks(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        // The edges of the other way are too soft for such corners.
        let is_exact = way.is_empty();
        if is_exact {
            let ideal = Ideal::with(&with, RED, SIZE, (false, true));
            expect_look(&mut camera, &ideal, AT, soft);
        }
        for (on, look) in [(false, &without), (true, &with)] {
            pump(Duration::from_millis(500));
            camera.look();
            set_look(&window, false, on);
            let film = camera.film(Duration::from_millis(1200));
            let at = |p: &Picture| p.pixels[(AT.1 as usize + 1) * p.width + AT.0 as usize + 1][3];
            let corner: Vec<u8> = film.iter().map(|(_, p)| at(p)).collect();
            println!("focused {on}: {corner:?}");
            let is_full: Vec<bool> = corner.iter().map(|a| *a >= 253).collect();
            assert!(corner.iter().all(|a| *a >= 253 || *a < 200));
            assert!(is_full.windows(2).all(|v| v[0] == v[1] || v[1] != on));
            assert_eq!(is_full.last(), Some(&!on));
            if is_exact {
                let ideal = Ideal::with(look, RED, SIZE, (false, on));
                expect_look(&mut camera, &ideal, AT, soft);
            }
        }
    }
}

/// How much is seen in a picture of the window, in one number for each part of its look: how much is missing in its upper left
/// corner, how wide its border is, how green that is, how dark the shadow beside it is, and how red its contents are.
fn parts(p: &Picture) -> [f32; 5] {
    let at = |x: i32, y: i32| p.pixels[(AT.1 + y) as usize * p.width + (AT.0 + x) as usize];
    let near = |i: i32| at(i % 30, i / 30)[3] as f32 / 255.0;
    let middle = SIZE.1 / 2;
    // The contents have less of either.
    let is_border = |x: &i32| at(*x, middle)[..2].iter().any(|v| *v > 100);
    [
        (0..900).map(|i| 1.0 - near(i)).sum(),
        (0..20).take_while(is_border).count() as f32,
        at(0, middle)[1] as f32,
        at(-8, middle)[3] as f32,
        at(SIZE.0 / 2, middle)[2] as f32,
    ]
}

/// All of it at once, in many small steps to the same end as at once.
#[test]
fn a_window_goes_from_one_look_to_another() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let (config, [without, with]) = two_looks("transition = { time = 0.5, curve = 'linear' }");
    for (way, soft) in WAYS {
        println!("with {way:?}");
        set_look(&window, false, true);
        let program = Program::with_looks(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        pump(Duration::from_millis(500));
        for (on, look) in [(false, &without), (true, &with), (false, &without)] {
            camera.look();
            set_look(&window, false, on);
            let film = camera.film(Duration::from_millis(1200));
            let film: Vec<(f32, [f32; 5])> = film.iter().map(|(t, p)| (*t, parts(p))).collect();
            println!("focused {on}");
            for part in 0..5 {
                let all: Vec<_> = film.iter().map(|(time, p)| (*time, p[part])).collect();
                println!("  {:.0?}", all.iter().map(|v| v.1).collect::<Vec<_>>());
                let far = all[all.len() - 1].1 - all[0].1;
                assert!(all.windows(2).all(|v| {
                    // Some frames may be missing. The corner is the fastest, for it goes with the square of the radius.
                    let part = 2.0 * (v[1].0 - v[0].0) / 0.5 + 0.07;
                    let step = (v[1].1 - v[0].1) * far.signum();
                    // The width goes by whole pixels, and others are rounded.
                    step >= -1.5 && step <= (part * far.abs()).max(1.5)
                }));
                assert!(far.abs() > 1.5);
            }
            // The edges of the other way are too soft for such corners.
            if way.is_empty() {
                let ideal = Ideal::with(look, RED, SIZE, (false, on));
                expect_look(&mut camera, &ideal, AT, soft);
            }
        }
    }
}

/// How many updates a program makes in two seconds, while a window gets another look so many times.
fn updates(changes: i32) -> i32 {
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    let (config, _) = two_looks("transition = 0.3");
    let program = Program::with_looks(&["--seconds", "2", "--config", config.path()]);
    pump(Duration::from_millis(500));
    for i in 1..=changes {
        set_look(&window, false, i % 2 == 1);
        pump(Duration::from_millis(600));
    }
    let (_, text) = program.finish();
    let updates = text.split("updates ").nth(1);
    let updates = updates.and_then(|t| t.split(',').next());
    updates.and_then(|n| n.parse().ok()).expect(&text)
}

#[test]
fn the_program_rests_when_a_look_is_there() {
    let _alone = alone();
    let (none, two) = (updates(0), updates(2));
    println!("{none} updates, and {two} with two changes");
    // Four a second for the poll, and a few at the start.
    assert!(none < 25, "{none}");
    let most = 2.0 * 0.3 * refresh_rate() as f32 * 1.3;
    assert!((two - none) as f32 <= most, "{two}, but {none} without");
    assert!(two - none > 15, "{two}, and {none} without");
}

/// With REDRAWN_HOST set to a window of another process, this one is a store app, whose contents are in there.
#[test]
fn guest() {
    let Ok(host) = std::env::var("REDRAWN_HOST") else {
        return;
    };
    let host = HWND(host.parse::<isize>().unwrap() as _);
    unsafe extern "system" fn answer(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, m, w, l) }
    }
    let class = WNDCLASSW {
        lpfnWndProc: Some(answer),
        lpszClassName: w!("Windows.UI.Core.CoreWindow"),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&class);
        let (name, ex) = (w!("redrawn test"), WS_EX_NOACTIVATE);
        let class = class.lpszClassName;
        // Never visible.
        CreateWindowExW(
            ex,
            class,
            name,
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(host),
            None,
            None,
            None,
        )
        .unwrap();
    }
    let end = Instant::now() + Duration::from_secs(60);
    while unsafe { IsWindow(Some(host)) }.as_bool() && Instant::now() < end {
        pump(Duration::from_millis(5));
    }
}

/// Such a process, there as long as the window.
struct Guest(Child);

impl Guest {
    fn within(window: &TestWindow) -> Self {
        let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/Guest.exe");
        std::fs::copy(std::env::current_exe().unwrap(), file).unwrap();
        let new = Command::new(file)
            .args(["guest", "--exact"])
            .env("REDRAWN_HOST", (window.hwnd.0 as isize).to_string())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
        Self(new.unwrap())
    }

    fn finish(mut self) {
        wait_for(|| {
            let ended = self.0.try_wait().unwrap();
            ended.ok_or("the guest is still there".into())
        });
    }
}

/// All that is seen of it is glass.
fn hollow(at: Place) -> TestWindow {
    let window = bare_window((0, 0, 0), at, FRAMED, WS_EX_LAYERED);
    unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 0, LWA_COLORKEY).unwrap() };
    window
}

#[test]
fn a_store_app_counts_as_the_program_that_it_is() {
    let _alone = alone();
    let config = Config::new(
        "[look]\nborder = 3\n[[rule]]\nmatch.exe = \"guest.exe\"\nradius = 0\n[[rule]]\nmatch.exe = \"other.exe\"\nradius = 40",
    );
    let there = (800, 200, 400, 300);
    let app = bare_window(RED, AT, FRAMED, NO_STYLE);
    let other = bare_window(GREEN, there, FRAMED, NO_STYLE);
    set_look(&app, false, true);
    let program = Program::with_looks(&["--config", config.path()]);
    let mut camera = Camera::on(&program);
    let all = Numbers {
        border: 3.0,
        ..BUILT_IN
    };
    let own = Numbers { radius: 0.0, ..all };
    let mut expect = |look: &Numbers| {
        let app = Ideal::with(look, RED, SIZE, (false, true));
        let other = Ideal::with(&all, GREEN, SIZE, LIGHT);
        expect_looks(&mut camera, &[(&other, there), (&app, AT)], WAYS[0].1);
    };
    expect(&all);
    let guest = Guest::within(&app);
    expect(&own);
    drop((app, other));
    guest.finish();
}

/// What is to be seen through windows, if other windows show it.
fn windows_below(all: &[(Rgb, Place)], on_wallpaper: bool) -> Vec<TestWindow> {
    let all = all.iter().filter(|_| !on_wallpaper);
    all.map(|(color, at)| TestWindow::new(*color, *at))
        .collect()
}

/// The same, if the wallpaper does.
fn paint_wallpaper(program: &Program, all: &[(Rgb, Place)], on_wallpaper: bool) {
    for (color, at) in all.iter().filter(|_| on_wallpaper) {
        program.desk.paint(*color, *at);
    }
}

/// Black and white meet in the middle of both, one with a blur and one without.
#[test]
fn two_programs_have_glass_of_their_own() {
    let _alone = alone();
    for only in [false, true] {
        let halves = [
            ((0, 0, 0), (100, 50, 1100, 300)),
            ((255, 255, 255), (100, 350, 1100, 300)),
        ];
        let below = windows_below(&halves, only);
        let there = (700, 200, 400, 300);
        let [app, other] = [AT, there].map(hollow);
        let guest = Guest::within(&app);
        let config =
            Config::new("[look]\nblur = 20\n[[rule]]\nmatch.exe = \"guest.exe\"\nblur = 0");
        let program = Program::with_glass(&[xray(only), &["--config", config.path()]].concat());
        paint_wallpaper(&program, &halves, only);
        let mut camera = Camera::on(&program);
        // Half a standard deviation below that line.
        let line = 350 + (10.0 * scale()).round() as i32;
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let now = [500, 900].map(|x| seen.at(x, line).0);
            let right = now[0] > 250 && now[1].abs_diff(176) < 5;
            right.then_some(()).ok_or(format!("{now:?}"))
        });
        drop((below, app, other));
        guest.finish();
    }
}

/// Black and white meet below the middle of a window.
#[test]
fn glass_goes_by_the_file() {
    let _alone = alone();
    for only in [false, true] {
        let halves = [
            ((0, 0, 0), (200, 100, 300, 600)),
            ((255, 255, 255), (500, 100, 300, 600)),
        ];
        let below = windows_below(&halves, only);
        let window = bare_window((0, 0, 0), AT, FRAMED, WS_EX_LAYERED);
        let key = |on| {
            let how = if on { LWA_COLORKEY } else { LWA_ALPHA };
            unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, how).unwrap() };
        };
        // A row of what is seen, in white, at these distances from where they meet.
        let expect = |text: &str, wanted: [(i32, f32); 4]| {
            println!("with {text:?}, xray: {only}");
            let config = Config::new(&format!("[look]\n{text}"));
            let program = Program::with_glass(&[xray(only), &["--config", config.path()]].concat());
            paint_wallpaper(&program, &halves, only);
            let mut camera = Camera::on(&program);
            wait_for(|| {
                let seen = camera.look().ok_or("no picture arrived")?;
                // An empty picture is black, too.
                let row = &seen.pixels[350 * seen.width..];
                let now = wanted.map(|(x, _)| row[(500 + x) as usize]);
                let mut both = now.iter().zip(wanted);
                let near = both.all(|(seen, (_, wanted))| {
                    seen[3] == 255 && (seen[2] as f32 - wanted).abs() < 5.0
                });
                near.then_some(()).ok_or(format!("{now:?}, not {wanted:?}"))
            });
            save(camera.look().unwrap());
        };
        // All that is seen of it is glass.
        key(true);
        expect(
            "blur = 0",
            [(-150, 0.0), (-3, 0.0), (3, 255.0), (150, 255.0)],
        );
        // By the normal distribution.
        let far = |sigmas: f32| (20.0 * sigmas * scale()).round() as i32;
        let one = [
            (-far(1.0), 40.5),
            (-far(0.5), 78.7),
            (far(0.5), 176.3),
            (far(1.0), 214.5),
        ];
        expect("", one);
        expect("blur = 40", one.map(|(x, wanted)| (2 * x, wanted)));
        // Its own picture is black, too.
        key(false);
        for dark in [false, true] {
            set_look(&window, dark, true);
            expect(
                "opacity = 0.6\nblur = 0",
                [(-150, 0.0), (-3, 0.0), (3, 102.0), (150, 102.0)],
            );
            expect(
                "opacity = 0\nblur = 0",
                [(-150, 0.0), (-3, 0.0), (3, 255.0), (150, 255.0)],
            );
            expect(
                "opacity = 1",
                [(-150, 0.0), (-3, 0.0), (3, 0.0), (150, 0.0)],
            );
        }
        drop(below);
    }
}

/// Its name is taken from the folder of the settings on.
#[test]
fn a_shader_goes_by_the_file() {
    let _alone = alone();
    let blue = ShaderFile::beside_config("blue", "return float4(0, 0, 1, 1);");
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let all = format!("[look]\nshader = '{}'", blue.name());
    let own = format!("[[rule]]\nmatch.exe = '{}'\nshader = ", own_name());
    for (text, color) in [
        (all.clone(), BLUE_OUT),
        (format!("{all}\n{own}''"), RED),
        (format!("{own}'{}'", blue.name()), BLUE_OUT),
    ] {
        let config = Config::new(&text);
        let program = Program::with_looks(&["--config", config.path()]);
        let ideal = Ideal::new(color, SIZE, (false, true));
        expect_look(&mut Camera::on(&program), &ideal, AT, WAYS[0].1);
    }
}

/// Writes `text` into the file while filming. No frame may show anything but `before` or, from some frame on, `after`.
fn save_and_see(camera: &mut Camera, config: &Config, text: &str, before: &Ideal, after: &Ideal) {
    println!("saving {text:?}");
    config.write(text);
    let film = camera.film(Duration::from_millis(1200));
    let shows = |seen: &Picture, ideal| compare(seen, &[(ideal, AT)], WAYS[0].1);
    let mut is_after = false;
    for (at, seen) in &film {
        let new = shows(seen, after);
        is_after |= new.is_ok();
        if let Err(e) = new
            && (is_after || shows(seen, before).is_err())
        {
            save(seen);
            panic!("{e} after {at} s, already changed: {is_after}");
        }
    }
    shows(camera.look().unwrap(), after).unwrap();
}

#[test]
fn a_saved_file_changes_windows_in_one_step() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let config = Config::new("");
    let program = Program::with_looks(&["--config", config.path()]);
    let mut camera = Camera::on(&program);
    let mut before = Ideal::new(RED, SIZE, (false, true));
    expect_look(&mut camera, &before, AT, WAYS[0].1);
    let looks = [
        (
            "radius = 0",
            Numbers {
                radius: 0.0,
                ..BUILT_IN
            },
        ),
        (
            "radius = 30\ncorner = 'squircle'\nborder = 4\nborder_color = '#0000ff'",
            Numbers {
                radius: 30.0,
                corner: 4.0,
                border: 4.0,
                colors: Some([(BLUE_OUT, 255); 2]),
                ..BUILT_IN
            },
        ),
        (
            "border = 0\nshadow = false",
            Numbers {
                border: 0.0,
                shadow: Some((1.0, 0.0, 0.0)),
                ..BUILT_IN
            },
        ),
        (
            "shadow_size = 14",
            Numbers {
                shadow: Some((14.0, 3.3, 0.62)),
                ..BUILT_IN
            },
        ),
    ];
    for (text, look) in looks {
        let after = Ideal::with(&look, RED, SIZE, (false, true));
        save_and_see(
            &mut camera,
            &config,
            &format!("[look]\n{text}"),
            &before,
            &after,
        );
        before = after;
    }
    // One that is no good changes nothing.
    let no_good = "[look]\nradius = 0\nborder = -1";
    save_and_see(&mut camera, &config, no_good, &before, &before);
    let after = Ideal::with(&looks[0].1, RED, SIZE, (false, true));
    let repaired = "[look]\nradius = 0\nborder = 1";
    save_and_see(&mut camera, &config, repaired, &before, &after);
    program.quit();
    let (_, text) = program.finish();
    let said = "line 3: border has to be a number from 0 to 20\n    border = -1";
    assert_eq!(text.matches(said).count(), 1, "{text}");
    assert_eq!(text.matches("line").count(), 1, "{text}");
}

/// What lies below DWM's picture goes with it.
#[test]
fn a_saved_file_changes_corners_in_one_step() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, false);
    let config = Config::new("");
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    let mut before = Ideal::new(RED, SIZE, LIGHT);
    expect_look(&mut camera, &before, AT, WAYS[0].1);
    for (name, corner) in [
        ("'bevel'", 1.0),
        ("2.618", CORNER),
        ("'squircle'", 4.0),
        ("'round'", 2.0),
        ("'notch'", 0.0),
        ("'square'", f32::INFINITY),
    ] {
        let look = Numbers {
            radius: 30.0,
            corner,
            ..BUILT_IN
        };
        let after = Ideal::with(&look, RED, SIZE, LIGHT);
        let text = format!("[look]\nradius = 30\ncorner = {name}");
        save_and_see(&mut camera, &config, &text, &before, &after);
        before = after;
    }
}

#[test]
fn a_shader_comes_and_goes_with_the_file() {
    let _alone = alone();
    let blue = ShaderFile::beside_config("blue", "return float4(0, 0, 1, 1);");
    let green = ShaderFile::beside_config("green", "return float4(0, 1, 0, 1);");
    let bad = ShaderFile::beside_config("bad", "return nothing;");
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let config = Config::new("");
    let program = Program::with_looks(&["--config", config.path()]);
    let mut camera = Camera::on(&program);
    let ideal = |color| Ideal::new(color, SIZE, (false, true));
    let mut before = ideal(RED);
    expect_look(&mut camera, &before, AT, WAYS[0].1);
    for (file, color) in [
        (blue.name(), BLUE_OUT),
        (green.name(), (0, 255, 0)),
        ("", RED),
        (green.name(), (0, 255, 0)),
        (bad.name(), RED),
        (blue.name(), BLUE_OUT),
    ] {
        let after = ideal(color);
        let text = format!("[look]\nshader = '{file}'");
        save_and_see(&mut camera, &config, &text, &before, &after);
        before = after;
    }
}

/// White through black, without anything in between.
#[test]
fn glass_comes_and_goes_with_the_file() {
    let _alone = alone();
    let _white = TestWindow::new((255, 255, 255), (200, 100, 600, 600));
    // They are changed after the one on top, which is not to be seen half changed until then.
    let beside = |i| (850 + 210 * (i % 4), 100 + 110 * (i / 4), 200, 100);
    let below = (0..20).map(|i| bare_window((0, 0, 0), beside(i), FRAMED, NO_STYLE));
    let _below: Vec<TestWindow> = below.collect();
    let window = bare_window((0, 0, 0), AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let config = Config::new("[look]\nopacity = 1");
    let program = Program::with_glass(&["--no-xray", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    let mut before = 0;
    let at = |seen: &Picture| seen.pixels[350 * seen.width + 500];
    let shows = |seen: &Picture, wanted: u8| {
        let [b, _, _, a] = at(seen);
        a == 255 && b.abs_diff(wanted) < 3
    };
    wait_for(|| {
        let right = camera.look().is_some_and(|seen| shows(seen, before));
        right.then_some(()).ok_or("not there".into())
    });
    for (text, after) in [
        ("opacity = 0.6", 102),
        ("opacity = 0.2\nblur = 0", 204),
        ("opacity = 1", 0),
        ("opacity = 0.6\nxray = true", 102 * GRAY.0 as i32 / 255),
        // Not the same as before, which would look like this with nothing blurred behind the window.
        ("opacity = 0.7", 76),
        ("opacity = 1", 0),
        ("opacity = 0.6\nxray = true", 102 * GRAY.0 as i32 / 255),
        ("opacity = 1", 0),
    ] {
        println!("saving {text:?}");
        let after = after as u8;
        config.write(&format!("[look]\n{text}"));
        let film = camera.film(Duration::from_millis(1200));
        let mut is_after = false;
        for (time, seen) in &film {
            is_after |= shows(seen, after);
            let right = shows(seen, if is_after { after } else { before });
            assert!(right, "{:?} after {time} s, changed: {is_after}", at(seen));
        }
        assert!(
            shows(camera.look().unwrap(), after),
            "{:?}",
            at(camera.look().unwrap())
        );
        before = after;
    }
    // Nor is the wallpaper left on the stage once no window has a look.
    config.write("[look]\nplain = true");
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        let alpha = seen.pixels[800 * seen.width + 1000][3];
        (alpha == 0).then_some(()).ok_or(format!("{alpha}"))
    });
}

/// The one in front lets only the wallpaper through, the other one all that lies behind it.
#[test]
fn xray_goes_by_the_file() {
    let _alone = alone();
    let green = TestWindow::new(GREEN, (100, 100, 1000, 500));
    let all = hollow((200, 200, 300, 300));
    let without = &["--no-xray"][..];
    for (way, text, is_green) in [
        (&[][..], String::new(), false),
        (without, String::new(), true),
        (without, "[look]\nxray = true".to_string(), false),
        (&[], "[look]\nxray = false".to_string(), true),
        (
            &[],
            format!(
                "[look]\nxray = true\n[[rule]]\nmatch.exe = '{}'\nxray = false",
                own_name()
            ),
            true,
        ),
    ] {
        let config = Config::new(&text);
        let program = Program::with_glass(&[way, &["--config", config.path()]].concat());
        let mut camera = Camera::on(&program);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let (r, g, b) = seen.at(350, 350);
            let grey = r.abs_diff(g) < 3 && g.abs_diff(b) < 3 && g > 50;
            let green = g > r.saturating_add(50);
            let right = if is_green { green } else { grey };
            right
                .then_some(())
                .ok_or(format!("{:?} with {way:?} {text}", (r, g, b)))
        });
    }
    drop((green, all));
}

#[test]
fn colours_behind_a_window_go_by_the_file() {
    let _alone = alone();
    for only in [false, true] {
        let green = [(GREEN, (200, 100, 600, 600))];
        let _below = windows_below(&green, only);
        let _window = hollow(AT);
        for (text, left) in [
            ("blur_saturation = 1", 1.0),
            ("blur_saturation = 0", 0.0),
            ("", 1.8),
            ("blur_saturation = 2", 2.0),
        ] {
            println!("with {text:?}, xray: {only}");
            let config = Config::new(&format!("[look]\n{text}"));
            let program = Program::with_glass(&[xray(only), &["--config", config.path()]].concat());
            paint_wallpaper(&program, &green, only);
            let mut camera = Camera::on(&program);
            let wanted = with_colour(GREEN, left).map(|c| c.clamp(0.0, 255.0));
            wait_for(|| {
                let (r, g, b) = camera.look().ok_or("no picture arrived")?.at(500, 350);
                let near = [r, g, b]
                    .iter()
                    .zip(wanted)
                    .all(|(a, b)| (*a as f32 - b).abs() < 3.0);
                near.then_some(())
                    .ok_or(format!("{:?}, not {wanted:?}", (r, g, b)))
            });
        }
    }
}

/// Then there is no need for the wallpaper on the stage either.
#[test]
fn what_is_off_costs_nothing() {
    let _alone = alone();
    let _window = bare_window(RED, AT, FRAMED, NO_STYLE);
    for (text, there) in [
        ("plain = true", false),
        ("opacity = 1", true),
        ("xray = false", true),
    ] {
        let config = Config::new(&format!("[look]\n{text}"));
        let program = Program::with_glass(&["--config", config.path()]);
        let mut camera = Camera::on(&program);
        program.expect_shown(true);
        camera.film(Duration::from_millis(300));
        let seen = camera.look().unwrap();
        let alpha = |x: usize, y: usize| seen.pixels[y * seen.width + x][3];
        assert_eq!(
            (alpha(500, 350), alpha(1000, 800) == 255),
            (255, there),
            "{text}"
        );
    }
}

/// Every place and width at which it is seen while it jumps from one to the other.
fn places(camera: &mut Camera, window: &TestWindow, to: Place) -> Vec<Place> {
    window.place(to);
    let film = camera.film(Duration::from_millis(600));
    let mut seen: Vec<_> = film.iter().filter_map(|(_, p)| p.place_of(RED)).collect();
    seen.dedup();
    seen
}

#[test]
fn animations_go_by_the_file() {
    let _alone = alone();
    let there = (900, 200, 400, 300);
    for (text, least, most) in [("animation = 0", 1, 2), ("animation = 0.5", 15, 99)] {
        let window = bare_window(RED, AT, FRAMED, NO_STYLE);
        set_look(&window, false, true);
        let config = Config::new(&format!("[look]\n{text}"));
        let program = Program::with_motion(&["--config", config.path(), "--no-glass"]);
        let mut camera = Camera::on(&program);
        wait_for(|| {
            let seen = camera.look().and_then(|p| p.place_of(RED));
            seen.map(|_| ()).ok_or("not there".into())
        });
        pump(Duration::from_millis(400));
        let seen = places(&mut camera, &window, there);
        println!("with {text:?}: {seen:?}");
        assert!((least..=most).contains(&seen.len()));
        assert!((seen.last().unwrap().0 - there.0).abs() <= 1);
        // And when it goes.
        pump(Duration::from_millis(400));
        drop(window);
        let film = camera.film(Duration::from_millis(800));
        let alphas = film.iter().map(|(_, p)| p.pixels[350 * p.width + 1100][3]);
        let fading = alphas.filter(|a| (1..255).contains(a)).count();
        println!("fading in {fading} pictures");
        assert!(if least == 1 { fading == 0 } else { fading > 10 });
    }
}

/// At the start there is no last good one, so all is as built in.
#[test]
fn a_file_that_is_no_good_changes_nothing() {
    let _alone = alone();
    let window = bare_window(RED, AT, FRAMED, NO_STYLE);
    set_look(&window, false, true);
    let config = Config::new("[look]\nradius = 40\nborder = -1\n");
    for (file, said) in [
        (
            config.path(),
            "line 3: border has to be a number from 0 to 20",
        ),
        ("no-such-file.toml", "there is no no-such-file.toml"),
    ] {
        let program = Program::with_looks(&["--config", file]);
        let ideal = Ideal::new(RED, SIZE, (false, true));
        expect_look(&mut Camera::on(&program), &ideal, AT, WAYS[0].1);
        program.quit();
        let (_, text) = program.finish();
        assert_eq!(text.matches(said).count(), 1, "{text}");
    }
}
