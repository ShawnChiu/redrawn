//! Checks windows that go through an HLSL file of the user's, on cloaked windows.
mod support;

use std::time::Duration;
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
