//! Checks windows that go through an HLSL file of the user's, on cloaked windows.
mod support;

use std::time::{Duration, Instant};
use support::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::*;

const AT: Place = (300, 200, 400, 300);

/// How the stage looks when all has come to rest, with everything that program windows have.
fn seen(way: &[&str]) -> Picture {
    let program = Program::with_glass(way);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    camera.film(Duration::from_millis(500));
    let seen = camera.look().unwrap().clone();
    save(&seen);
    seen
}

#[test]
fn a_shader_that_changes_nothing_changes_nothing() {
    let _alone = alone();
    let shader = ShaderFile::new("same", SAME);
    let menu = TestWindow::new(YELLOW, (900, 150, 120, 200));
    let red = TestWindow::with(RED, AT, WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0));
    let blue = bare_window(BLUE, (150, 350, 333, 251), FRAMED, WINDOW_EX_STYLE(0));
    let green = TestWindow::with(GREEN, (800, 200, 500, 401), FRAMED, WINDOW_EX_STYLE(0));
    set_look(&red, false, true);
    set_look(&blue, true, true);
    set_look(&green, true, false);
    for way in [&[][..], &["--no-xray"], &["--no-interop"]] {
        let plain = seen(way);
        let through = seen(&[way, &["--shader", shader.path()]].concat());
        difference(&through, &plain).unwrap_or_else(|e| panic!("{way:?}: {e}"));
    }
    // Windows itself draws one of these larger than its program does, and the other one reaches beyond the screen.
    let enlarged = TestWindow::enlarged(BLUE, (30, 400, 300, 201), WS_OVERLAPPEDWINDOW);
    let (w, h) = screen();
    green.set_style(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
    green.place((-8, -8, w + 16, h + 16));
    for only in [false, true] {
        let plain = seen(xray(only));
        let through = seen(&[xray(only), &["--shader", shader.path()]].concat());
        difference(&through, &plain).unwrap_or_else(|e| panic!("xray: {only}: {e}"));
    }
    green.show(SW_HIDE);
    drop(enlarged);
    // The program that it is for is another one.
    let inverted = ShaderFile::new("inverted", "return float4(1 - Picture[at.xy].rgb, 1);");
    let own = std::env::current_exe().unwrap();
    let own = own.file_name().unwrap().to_str().unwrap().to_uppercase();
    let (red_at, menu_at) = ((500, 400), (950, 160));
    let color = |way: &[&str]| {
        let seen = seen(way);
        (seen.at(red_at.0, red_at.1), seen.at(menu_at.0, menu_at.1))
    };
    let plain = color(&[]);
    let other = format!("other.exe={}", inverted.path());
    assert_eq!(color(&["--shader", &other]), plain);
    let own = format!("{own}={}", inverted.path());
    let changed = color(&["--shader", &own, "--shader", shader.path()]);
    assert_ne!(changed.0, plain.0);
    assert_eq!(changed.1, plain.1, "a menu has no shader");
    drop((menu, red, blue, green));
}

/// Nobody may have a picture of it, so it is drawn as without a shader, and at once.
#[test]
fn a_secret_window_has_no_shader() {
    let _alone = alone();
    let white = ShaderFile::new("white", "return 1;");
    let program = Program::with_looks(&["--shader", white.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    for (kind, wanted) in [
        (WDA_NONE, true),
        (WDA_EXCLUDEFROMCAPTURE, false),
        (WDA_MONITOR, false),
    ] {
        let window = bare_window(RED, AT, FRAMED, WINDOW_EX_STYLE(0));
        set_look(&window, false, true);
        unsafe { SetWindowDisplayAffinity(window.hwnd, kind).unwrap() };
        let start = Instant::now();
        let is_white = wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            // Its shadow is there as soon as the window.
            let beside = seen.pixels[350 * seen.width + 298];
            let there = beside[3] > 0;
            there
                .then(|| seen.at(500, 350) == (255, 255, 255))
                .ok_or(format!("{beside:?}"))
        });
        println!("{kind:?}: white {is_white} after {:?}", start.elapsed());
        assert_eq!(is_white, wanted);
        // Nothing tells of this, so it may take until the program looks again.
        assert!(start.elapsed() < Duration::from_millis(400));
        drop(window);
        wait_for(|| {
            let seen = camera.look().ok_or("no picture arrived")?;
            let gone = seen.pixels[350 * seen.width + 298][3] == 0;
            gone.then_some(()).ok_or("it stays".into())
        });
    }
}

/// What a shader leaves out is glass, and half of it is half glass.
#[test]
fn what_lies_behind_is_seen_through_a_shader() {
    let _alone = alone();
    for only in [false, true] {
        let popup = TestWindow::new(YELLOW, (400, 250, 200, 200));
        let red = bare_window(RED, AT, FRAMED, WINDOW_EX_STYLE(0));
        set_look(&red, false, true);
        let with = |body: &str| {
            let shader = ShaderFile::new("through", body);
            seen(&[xray(only), &["--shader", shader.path()]].concat())
        };
        let [none, half, all] = ["0", "Picture[at.xy] / 2", "Picture[at.xy]"]
            .map(|color| with(&format!("return {color};")));
        let points = [(320, 220), (500, 350), (600, 300), (690, 490)];
        for (x, y) in points {
            let [none, half, all] = [&none, &half, &all].map(|p| p.at(x, y));
            println!("{none:?}, {half:?}, {all:?}");
            let near = |none: u8, half: u8, all: u8| {
                (none as f32 + all as f32 - 2.0 * half as f32).abs() <= 3.0
            };
            assert!(near(none.0, half.0, all.0) && near(none.1, half.1, all.1));
            assert!(near(none.2, half.2, all.2));
        }
        let (middle, corner) = (none.at(500, 350), none.at(690, 490));
        if only {
            // The wallpaper: gray stays gray.
            let (r, g, b) = middle;
            assert!([r, g, b].iter().all(|c| c.abs_diff(GRAY.0) <= 1));
        } else {
            // The popup below it, blurred.
            assert!(middle.0 > 200 && middle.2 < 60 && corner.0 < 120);
        }
        drop((popup, red));
    }
}

#[test]
fn a_shader_of_windows_terminal_is_told_the_same() {
    let _alone = alone();
    let red = bare_window(RED, AT, FRAMED, WINDOW_EX_STYLE(0));
    set_look(&red, false, true);
    let file = ShaderFile::new("terminal", "");
    let text = "
        Texture2D shaderTexture;
        SamplerState samplerState;
        cbuffer PixelShaderSettings {
            float  Time;
            float  Scale;
            float2 Resolution;
            float4 Background;
        };
        float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET
        {
            if (pos.x < 100) return Background;
            if (pos.x < 200) return shaderTexture.Sample(samplerState, tex).bgra;
            return float4(Resolution / 400, Scale / 2, 1);
        }";
    std::fs::write(file.path(), text).unwrap();
    let seen = seen(&["--no-glass", "--shader", file.path()]);
    let colors = [350, 450, 600].map(|x| seen.at(x, 350));
    assert_eq!(colors[..2], [(0, 0, 0), (20, 40, 200)]);
    let (r, g, b) = colors[2];
    // At 100 % it lies right between two shades.
    let off = b as f32 - ideal::scale() / 2.0 * 255.0;
    assert!((r, g) == (255, 191) && off.abs() < 1.0, "{:?}", colors[2]);
}

/// No picture without a shader in between, and none that is empty.
#[test]
fn a_file_can_be_saved_at_any_time() {
    let _alone = alone();
    let red = bare_window(RED, AT, FRAMED, WINDOW_EX_STYLE(0));
    set_look(&red, false, true);
    let texts = ["return float4(0, 1, 0, 1);", "return float4(0, 0, 1, 1);"];
    let file = ShaderFile::new("saved", texts[0]);
    let program = Program::with_looks(&["--shader", file.path()]);
    let mut camera = Camera::on(&program);
    let mut seen = vec![];
    wait_for(|| {
        let now = camera.look().ok_or("no picture arrived")?.at(500, 350);
        (now == (0, 255, 0)).then_some(()).ok_or(format!("{now:?}"))
    });
    for i in 0..400 {
        file.write(texts[i / 40 % 2]);
        unsafe {
            let _ = InvalidateRect(Some(red.hwnd), None, true);
        }
        pump(Duration::from_millis(4));
        while let Some(picture) = camera.next() {
            seen.push(picture.at(500, 350));
        }
    }
    let count = |color: Rgb| seen.iter().filter(|c| **c == color).count();
    let counts = [count((0, 255, 0)), count((0, 0, 255))];
    println!("{counts:?} of {} pictures", seen.len());
    assert_eq!(counts[0] + counts[1], seen.len());
    assert!(counts[0] > 0 && counts[1] > 0);
    program.quit();
    println!("{}", program.finish().1);
}

/// How long a change takes here, in seconds.
const TIME: f32 = 0.8;
/// The stage looks for the focus only now and then, for these windows never have it.
const NOTICED: Duration = Duration::from_millis(250);
/// Until a window has come to rest, and it is drawn as before.
const CHANGED: Duration = Duration::from_millis(1600);

/// What windows look like with the focus, without it if they are dark, and if they are not. The last ones are files.
const COLOURS: [Rgb; 3] = [RED, (20, 220, 200), (200, 120, 0)];

/// The stage with one window that goes from one of these to another when it gets another state.
struct Going {
    program: Program,
    camera: Camera,
    window: TestWindow,
    _files: Vec<ShaderFile>,
    _config: Config,
}

impl Going {
    fn new(bodies: [&str; 2], transition: &str, look: &str) -> Self {
        let files: Vec<_> = (["one", "two"].iter().zip(bodies))
            .map(|(name, body)| ShaderFile::beside_config(name, body))
            .collect();
        let config = Config::new(&format!(
            "
            [look]
            saturation = 1
            opacity = 1
            curve = 'linear'
            transition = {{ time = {TIME}{transition} }}
            {look}
            [[rule]]
            match = {{ focused = false, dark = true }}
            shader = '{}'
            [[rule]]
            match = {{ focused = false, dark = false }}
            shader = '{}'
            ",
            files[0].name(),
            files[1].name()
        ));
        let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
        let camera = Camera::on(&program);
        program.expect_shown(true);
        let window = bare_window(RED, AT, FRAMED, WINDOW_EX_STYLE(0));
        set_look(&window, true, true);
        let mut new = Self {
            program,
            camera,
            window,
            _files: files,
            _config: config,
        };
        new.film(CHANGED, |_| ());
        new
    }

    /// One of the three, by its place in `COLOURS`.
    fn become_one_of(window: &TestWindow, which: usize) {
        set_look(window, which < 2, which == 0);
    }

    fn film(&mut self, time: Duration, then: impl FnMut(&TestWindow)) -> Vec<Picture> {
        let mut then = Some(then);
        let window = &self.window;
        let film = self.camera.film_while(time, |now| {
            if now >= time / 2
                && let Some(mut then) = then.take()
            {
                then(window);
            }
        });
        film.into_iter().map(|(_, seen)| seen).collect()
    }

    /// What is seen in the middle while it becomes one of them, and another one half way there if that is not the same.
    fn go(&mut self, to: usize, then: usize) -> Vec<Rgb> {
        Self::become_one_of(&self.window, to);
        let film = if then == to {
            self.film(CHANGED, |_| ())
        } else {
            let time = NOTICED + Duration::from_secs_f32(TIME);
            let mut film = self.film(time, |window| Self::become_one_of(window, then));
            film.extend(self.film(CHANGED, |_| ()));
            film
        };
        let film: Vec<_> = film.iter().map(|seen| seen.at(500, 350)).collect();
        println!("to {to} and then {then}: {film:?}");
        film
    }
}

fn near(a: Rgb, b: Rgb) -> bool {
    let far = [a.0.abs_diff(b.0), a.1.abs_diff(b.1), a.2.abs_diff(b.2)];
    far.into_iter().all(|far| far <= 3)
}

fn between(from: Rgb, to: Rgb, part: f32) -> Rgb {
    let mix = |from: u8, to: u8| (from as f32 * (1.0 - part) + to as f32 * part).round() as u8;
    (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

/// How much of the way each colour is. All have to be on it.
fn parts(film: &[Rgb], from: Rgb, to: Rgb) -> Vec<f32> {
    let part = |seen: &Rgb| {
        let part = (seen.1 as f32 - from.1 as f32) / (to.1 as f32 - from.1 as f32);
        let wanted = between(from, to, part.clamp(0.0, 1.0));
        assert!(near(*seen, wanted), "{seen:?} is not on the way");
        part
    };
    film.iter().map(part).collect()
}

/// No step is much larger than that of a few frames.
fn is_smooth(parts: &[f32]) -> bool {
    parts.windows(2).all(|two| (two[1] - two[0]).abs() < 0.12)
}

#[test]
fn a_file_fades_over_no_file_and_over_another_one() {
    let _alone = alone();
    let [_, one, two] = COLOURS;
    let body = |(r, g, b): Rgb| format!("return float4(float3({r}, {g}, {b}) / 255, 1);");
    let bodies = [body(one), body(two)];
    let mut going = Going::new([&bodies[0], &bodies[1]], "", "");
    for (from, to) in [(0, 1), (1, 2), (2, 0)] {
        let film = going.go(to, to);
        let parts = parts(&film, COLOURS[from], COLOURS[to]);
        assert!(is_smooth(&parts) && parts.is_sorted_by(|a, b| *a <= *b + 0.01));
        assert!(near(film[0], COLOURS[from]) || parts[0] < 0.12);
        assert!(near(film[film.len() - 1], COLOURS[to]));
        let inner = parts.iter().filter(|p| **p > 0.03 && **p < 0.97).count();
        assert!(at_60_hz(inner) > TIME * 60.0 * 0.6, "{inner} frames");
    }
    // Back again on the way.
    for (from, to) in [(0, 1), (1, 2), (2, 0)] {
        let film = going.go(to, from);
        let parts = parts(&film, COLOURS[from], COLOURS[to]);
        assert!(is_smooth(&parts));
        let most = parts.iter().copied().fold(0.0, f32::max);
        assert!((0.1..0.97).contains(&most), "{most}");
        assert!(near(film[film.len() - 1], COLOURS[from]));
        going.go(to, to);
    }
    says_nothing(going.program);
}

/// Nothing is mixed with what it draws then, but with what another file draws.
#[test]
fn a_file_can_do_the_change_itself() {
    let _alone = alone();
    let itself = "return float4(20 / 255.0, Amount * 220 / 255, 200 / 255.0, 1);";
    let mut going = Going::new([itself, "return float4(200, 120, 0, 255) / 255;"], "", "");
    let none = (20, 0, 200);
    for (to, from, to_color) in [(1, none, COLOURS[1]), (0, COLOURS[1], none)] {
        let film = going.go(to, to);
        let own: Vec<_> = film.iter().copied().filter(|c| !near(*c, RED)).collect();
        let parts = parts(&own, from, to_color);
        assert!(is_smooth(&parts) && parts.is_sorted_by(|a, b| *a <= *b + 0.01));
        assert!(parts[0] < 0.12 && parts[parts.len() - 1] > 0.88);
        assert_eq!(near(film[film.len() - 1], RED), to == 0);
    }
    going.go(1, 1);
    let film = going.go(2, 2);
    assert!(is_smooth(&parts(&film, COLOURS[1], COLOURS[2])));
    says_nothing(going.program);
}

/// From left to right, it shows `Old`, `New`, and the numbers with something that nothing else has.
const TELLS: &str = "
    if (uv.x < 0.33) return Old[at.xy];
    if (uv.x < 0.66) return New[at.xy];
    return float4(Progress, Seed, 1, 1);";

/// What it tells in each frame in which it draws.
fn told(film: &[Picture]) -> Vec<[Rgb; 3]> {
    told_at(film, [350, 500, 650])
}

fn told_at(film: &[Picture], from_left: [i32; 3]) -> Vec<[Rgb; 3]> {
    let all = film.iter().map(|p| from_left.map(|x| p.at(x, 350)));
    let own: Vec<_> = all.filter(|[.., told]| told.2 == 255).collect();
    for all in &own {
        println!("{all:?}");
    }
    own
}

#[test]
fn a_file_draws_a_change_from_old_to_new() {
    let _alone = alone();
    let own = ShaderFile::beside_config("own", TELLS);
    let transition = format!(", style = '{}'", own.name());
    // Without the focus there is a file, and with it there are only other colours.
    let swapped = "return Picture[at.xy].bgra;";
    let look = "shader = [0, 1, 0]";
    let mut going = Going::new([swapped, "return 1;"], &transition, look);
    let (green, blue) = ((0, RED.1, 0), (RED.2, RED.1, RED.0));
    let mut seeds = vec![];
    for (to, old, new) in [(1, green, blue), (0, blue, green)] {
        Going::become_one_of(&going.window, to);
        let film = going.film(CHANGED, |_| ());
        let told = told(&film);
        assert!(told.iter().all(|[a, b, _]| near(*a, old) && near(*b, new)));
        let progress: Vec<f32> = told.iter().map(|t| t[2].0 as f32 / 255.0).collect();
        assert!(progress.is_sorted() && is_smooth(&progress));
        assert!(progress[0] < 0.05 && progress[progress.len() - 1] > 0.9);
        assert!(told.iter().all(|t| t[2].1 == told[0][2].1));
        seeds.push(told[0][2].1);
        // Then it is the picture itself, or what its own file draws, and never empty.
        let last = film.last().unwrap();
        assert_ne!(last.at(650, 350).2, 255);
        assert!(film.iter().all(|p| p.pixels[350 * p.width + 500][3] == 255));
    }
    assert_ne!(seeds[0], seeds[1]);
    // Back on the way, it begins with what was seen then.
    Going::become_one_of(&going.window, 1);
    let time = NOTICED + Duration::from_secs_f32(TIME);
    let film = going.film(time, |window| Going::become_one_of(window, 0));
    let there = told(&film);
    let back = told(&going.film(CHANGED, |_| ()));
    let all = [there, back].concat();
    let turn = all.windows(2).position(|two| two[1][2].0 < two[0][2].0);
    let back = &all[turn.expect("it does not turn back") + 1..];
    assert!(at_60_hz(back.len()) > 20.0);
    assert!(
        back.iter()
            .all(|[a, b, _]| near(*a, green) && near(*b, green))
    );
    says_nothing(going.program);
}

/// A maximized window keeps all of its colour, also while a file draws it.
#[test]
fn a_file_draws_a_change_with_the_colours_that_the_window_has() {
    let _alone = alone();
    let own = ShaderFile::beside_config("own", TELLS);
    let config = Config::new(&format!(
        "
        [look]
        saturation = 1
        opacity = 1
        transition = {{ time = {TIME}, style = '{}' }}
        [[rule]]
        match.focused = false
        saturation = 0
        ",
        own.name()
    ));
    let program = Program::with_motion(&["--no-glass", "--config", config.path()]);
    let mut camera = Camera::on(&program);
    program.expect_shown(true);
    let (w, h) = screen();
    for is_maximized in [false, true] {
        let window = TestWindow::with(RED, AT, WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0));
        if is_maximized {
            window.set_style(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
            window.place((-8, -8, w + 16, h + 16));
        }
        set_look(&window, true, true);
        camera.film(CHANGED);
        set_look(&window, true, false);
        let film = camera.film(CHANGED).into_iter();
        let film: Vec<_> = film.map(|(_, seen)| seen).collect();
        let at = if is_maximized {
            [w / 6, w / 2, w * 5 / 6]
        } else {
            [350, 500, 650]
        };
        let told = told_at(&film, at);
        assert!(at_60_hz(told.len()) > 20.0);
        for [old, new, _] in told {
            assert!(near(old, RED), "{old:?}");
            assert_eq!(near(new, RED), is_maximized, "{new:?}");
            assert_eq!(near(new, (new.0, new.0, new.0)), !is_maximized, "{new:?}");
        }
        let last = film.last().unwrap().at(at[1], 350);
        assert_eq!(near(last, RED), is_maximized);
    }
    says_nothing(program);
}

/// Said once, and the window goes there as without it.
#[test]
fn a_file_for_changes_that_is_no_good_changes_nothing() {
    let _alone = alone();
    let bad = ShaderFile::beside_config("bad", "return Nothing;");
    let (r, g, b) = COLOURS[1];
    let body = format!("return float4(float3({r}, {g}, {b}) / 255, 1);");
    for name in [bad.name(), "missing.hlsl"] {
        let transition = format!(", style = '{name}'");
        let mut going = Going::new([&body, "return 1;"], &transition, "");
        for (from, to) in [(0, 1), (1, 0)] {
            let film = going.go(to, to);
            let parts = parts(&film, COLOURS[from], COLOURS[to]);
            assert!(is_smooth(&parts) && parts.is_sorted_by(|a, b| *a <= *b + 0.01));
            assert!(near(film[film.len() - 1], COLOURS[to]));
        }
        going.program.quit();
        let said = going.program.finish().1;
        println!("{said}");
        assert!(said.contains(name) && said.contains(" failed 1, "));
    }
}
