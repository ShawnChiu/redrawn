//! Checks windows that go through an HLSL file of the user's, on cloaked windows.
mod support;

use std::time::{Duration, Instant};
use support::*;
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
    for way in [&[][..], &["--no-interop"]] {
        let plain = seen(way);
        let through = seen(&[way, &["--shader", shader.path()]].concat());
        difference(&through, &plain).unwrap_or_else(|e| panic!("{way:?}: {e}"));
    }
    // Windows itself draws one of these larger than its program does, and the other one reaches beyond the screen.
    let enlarged = TestWindow::enlarged(BLUE, (30, 400, 300, 201), WS_OVERLAPPEDWINDOW);
    let (w, h) = screen();
    green.set_style(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
    green.place((-8, -8, w + 16, h + 16));
    let plain = seen(&[]);
    difference(&seen(&["--shader", shader.path()]), &plain).unwrap();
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
    let scale = (ideal::scale() / 2.0 * 255.0).round() as u8;
    assert_eq!(colors, [(0, 0, 0), (20, 40, 200), (255, 191, scale)]);
}
