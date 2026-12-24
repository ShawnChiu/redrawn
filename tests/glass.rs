//! Checks what program windows let through, on cloaked windows.
mod support;

use support::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// It lies on the stage as well, where windows can blur it.
#[test]
fn the_wallpaper_lies_below_all_windows() {
    let _alone = alone();
    let (w, h) = screen();
    let at = (100, 100, 400, 300);
    let red = TestWindow::new(RED, at);
    let mut program = Program::with_glass(&[]);
    let mut camera = Camera::on(&program);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
    // The desktop reaches over other monitors too, here one to the left.
    let wide = (-w, 0, 2 * w, h);
    program.desk.place(wide);
    camera.expect(&[(&red, at), (&program.desk, wide)]);
    // Explorer closes and starts again.
    program.desk.show(SW_HIDE);
    program.expect_shown(false);
    program.desk = Program::new_desk(YELLOW);
    program.expect_shown(true);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
    // Or so fast that nobody sees it gone.
    program.desk = Program::new_desk(BLUE);
    camera.expect(&[(&red, at), (&program.desk, (0, 0, w, h))]);
}
