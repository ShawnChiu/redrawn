//! Checks the shadows on the stage against the ones DWM itself draws, on cloaked windows.
mod support;

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

/// DWM draws a frame and a shadow for it.
const FRAMED: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0);

/// Where a window that takes its frame keeps the procedure it had before.
const PAINTER: PCWSTR = w!("painter");

unsafe extern "system" fn bare(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_NCCALCSIZE && w.0 != 0 {
        return LRESULT(0);
    }
    unsafe {
        let before = std::mem::transmute::<*mut c_void, WNDPROC>(GetPropW(hwnd, PAINTER).0);
        CallWindowProcW(before, hwnd, message, w, l)
    }
}

/// A window with a frame's styles that has taken all of the frame for itself, so that all that
/// shows of it is the window. DWM then gives it a shadow only when it asks for corners, and its
/// public picture keeps the whole of that shadow.
fn bare_window(color: Rgb, at: Place, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE) -> TestWindow {
    let window = TestWindow::with(color, at, style, ex);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    unsafe {
        let before = GetWindowLongPtrW(window.hwnd, GWLP_WNDPROC);
        SetPropW(window.hwnd, PAINTER, Some(HANDLE(before as _))).unwrap();
        SetWindowLongPtrW(window.hwnd, GWLP_WNDPROC, bare as *const () as isize);
        SetWindowPos(window.hwnd, None, 0, 0, 0, 0, flags).unwrap();
    }
    assert_eq!(place_of(window.hwnd), at);
    window
}

fn with_corners(color: Rgb, at: Place, corners: DWM_WINDOW_CORNER_PREFERENCE) -> TestWindow {
    let window = bare_window(color, at, FRAMED, WINDOW_EX_STYLE(0));
    prefer_corners(&window, corners);
    window
}

/// Dark, and looking as if it had the focus, which it never gets.
fn set_look(window: &TestWindow, dark: bool, active: bool) {
    let on = BOOL::from(dark);
    unsafe {
        let which = DWMWA_USE_IMMERSIVE_DARK_MODE;
        DwmSetWindowAttribute(window.hwnd, which, &raw const on as _, 4).unwrap();
        let active = Some(WPARAM(active as usize));
        SendMessageW(window.hwnd, WM_NCACTIVATE, active, Some(LPARAM(0)));
    }
}

fn prefer_corners(window: &TestWindow, corners: DWM_WINDOW_CORNER_PREFERENCE) {
    let which = DWMWA_WINDOW_CORNER_PREFERENCE;
    unsafe { DwmSetWindowAttribute(window.hwnd, which, &raw const corners as _, 4).unwrap() };
}

fn frame_of(window: &TestWindow) -> Place {
    let mut r = RECT::default();
    let which = DWMWA_EXTENDED_FRAME_BOUNDS;
    unsafe { DwmGetWindowAttribute(window.hwnd, which, &raw mut r as _, 16).unwrap() };
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn screen() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// DWM's own picture of windows and their shadows, where the stage should have them: given bottom
/// to top, each with its opacity. Not to be asked for while the program runs, which would draw the
/// window used here.
fn as_dwm_shows(windows: &[(&TestWindow, u8)]) -> Picture {
    // DWM draws nothing for a picture that lies outside its window, so that one is made larger
    // than the screen, by this much on every side.
    const AROUND: i32 = 600;
    let (width, height) = screen();
    let all = (-AROUND, -AROUND, width + 2 * AROUND, height + 2 * AROUND);
    let host = TestWindow::with(BLUE, all, WS_POPUP, WS_EX_NOREDIRECTIONBITMAP);
    assert_eq!(place_of(host.hwnd), all);
    let pictures: Vec<isize> = windows
        .iter()
        .map(|(window, opacity)| {
            let (x, y, w, h) = place_of(window.hwnd);
            let picture = unsafe { DwmRegisterThumbnail(host.hwnd, window.hwnd).unwrap() };
            let mut properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left: x + AROUND,
                    top: y + AROUND,
                    right: x + AROUND + w,
                    bottom: y + AROUND + h,
                },
                opacity: *opacity,
                fVisible: TRUE,
                ..Default::default()
            };
            // Without a source rectangle, DWM shows a window that has no invisible borders with
            // its whole shadow around it. One that has them it would stretch to fit, so that one is
            // asked for as it is, which ends at its borders.
            if frame_of(window) != place_of(window.hwnd) {
                properties.dwFlags |= DWM_TNP_RECTSOURCE;
                properties.rcSource = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
            }
            unsafe { DwmUpdateThumbnailProperties(picture, &properties).unwrap() };
            picture
        })
        .collect();
    let mut camera = Camera::on_own(&host);
    wait_for(|| camera.look().map(|_| ()).ok_or("no picture arrived".into()));
    pump(Duration::from_millis(300));
    let seen = camera.look().unwrap();
    let pixels: Vec<[u8; 4]> = seen
        .pixels
        .chunks(seen.width)
        .skip(AROUND as usize)
        .take(height as usize)
        .flat_map(|row| &row[AROUND as usize..][..width as usize])
        .copied()
        .collect();
    for picture in pictures {
        unsafe { DwmUnregisterThumbnail(picture).unwrap() };
    }
    Picture {
        width: width as usize,
        height: height as usize,
        pixels,
    }
}

/// Is anything drawn around the window?
fn around(picture: &Picture, window: &TestWindow) -> bool {
    let (x, y, w, h) = place_of(window.hwnd);
    let mut pixels = picture.pixels.iter().enumerate();
    pixels.any(|(i, p)| {
        let (px, py) = ((i % picture.width) as i32, (i / picture.width) as i32);
        *p != NOTHING && !(px >= x && px < x + w && py >= y && py < y + h)
    })
}

/// The picture of one window that DWM does give a shadow: a test without one would prove nothing.
fn with_shadow(window: &TestWindow) -> Picture {
    let picture = as_dwm_shows(&[(window, 255)]);
    assert!(around(&picture, window), "DWM casts no shadow");
    picture
}

/// Waits until the stage is within 3 of 255 of `wanted` everywhere in `area`.
fn shows_in(camera: &mut Camera, wanted: &Picture, area: Place) {
    let (x, y, w, h) = area;
    wait_for(|| {
        let seen = camera.look().ok_or("no picture arrived")?;
        let mut wrong = seen.pixels.iter().zip(&wanted.pixels).enumerate();
        let off = |&(i, (a, b)): &(usize, (&[u8; 4], &[u8; 4]))| {
            let (px, py) = ((i % seen.width) as i32, (i / seen.width) as i32);
            let inside = px >= x && px < x + w && py >= y && py < y + h;
            inside && a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 3)
        };
        let Some((i, (a, b))) = wrong.find(off) else {
            return Ok(());
        };
        let count = 1 + wrong.filter(off).count();
        let (x, y) = (i % seen.width, i / seen.width);
        Err(format!(
            "{count} wrong pixels, the first at {x},{y}: {a:?} instead of {b:?}"
        ))
    });
}

fn shows(camera: &mut Camera, wanted: &Picture) {
    let (width, height) = screen();
    shows_in(camera, wanted, (0, 0, width, height));
}

/// How opaque the stage is at a point, once it shows anything.
fn alpha(camera: &mut Camera, x: i32, y: i32) -> u8 {
    camera.look().map_or(0, |seen| {
        seen.pixels[y as usize * seen.width + x as usize][3]
    })
}

fn drawn(camera: &mut Camera, x: i32, y: i32) {
    wait_for(|| match alpha(camera, x, y) {
        255 => Ok(()),
        _ => Err("the window is not drawn".into()),
    });
}

#[test]
fn casts_the_shadow_dwm_casts_on_every_side() {
    let _alone = alone();
    for (corners, dark, active) in [
        (DWMWCP_ROUND, false, false),
        (DWMWCP_ROUND, false, true),
        (DWMWCP_ROUND, true, false),
        (DWMWCP_ROUND, true, true),
        (DWMWCP_ROUNDSMALL, false, false),
    ] {
        println!("corners {}, dark {dark}, active {active}", corners.0);
        let window = with_corners(RED, (300, 200, 400, 300), corners);
        set_look(&window, dark, active);
        let wanted = with_shadow(&window);
        let program = Program::start(&[]);
        shows(&mut Camera::on(&program), &wanted);
    }
}

/// Windows without a frame get one when they ask for rounded corners.
#[test]
fn casts_a_shadow_for_a_popup_that_asks_for_corners() {
    let _alone = alone();
    let window = TestWindow::new(RED, (300, 200, 400, 300));
    prefer_corners(&window, DWMWCP_ROUND);
    let wanted = with_shadow(&window);
    let program = Program::start(&[]);
    shows(&mut Camera::on(&program), &wanted);
}

/// Without a preference of their own, DWM gives the small kind to tool windows with a system
/// menu. DWM's public picture of a window with a frame ends at its invisible borders, so only that
/// much can be compared; further out, the shadow is only ours.
#[test]
fn chooses_the_shadow_that_dwm_chooses_by_style() {
    let _alone = alone();
    let at = (300, 200, 400, 300);
    for style in [FRAMED, FRAMED | WS_SYSMENU, WS_OVERLAPPEDWINDOW] {
        println!("style {:#x}", style.0);
        let window = TestWindow::with(RED, at, style, WINDOW_EX_STYLE(0));
        let wanted = as_dwm_shows(&[(&window, 255)]);
        let program = Program::start(&[]);
        let mut camera = Camera::on(&program);
        shows_in(&mut camera, &wanted, at);
        assert!(alpha(&mut camera, 298, 350) > 0, "no shadow further out");
    }
}

/// Windows that are too small for whole corners, and one of another size than any before.
#[test]
fn fits_the_shadow_to_tiny_windows() {
    let _alone = alone();
    for (w, h) in [(24, 24), (25, 60), (200, 32)] {
        let window = TestWindow::new(RED, (300, 200, w, h));
        prefer_corners(&window, DWMWCP_ROUND);
        let wanted = with_shadow(&window);
        let program = Program::start(&[]);
        shows(&mut Camera::on(&program), &wanted);
    }
}

#[test]
fn overlapping_shadows_keep_order_and_opacity() {
    let _alone = alone();
    let below = with_corners(GREEN, (300, 200, 400, 300), DWMWCP_ROUND);
    let above = bare_window(RED, (500, 300, 400, 300), FRAMED, WS_EX_LAYERED);
    prefer_corners(&above, DWMWCP_ROUND);
    above.set_alpha(128);
    let wanted = as_dwm_shows(&[(&below, 255), (&above, 128)]);
    let program = Program::start(&[]);
    shows(&mut Camera::on(&program), &wanted);
}

#[test]
fn a_window_just_off_the_screen_throws_its_shadow_in() {
    let _alone = alone();
    let (width, height) = screen();
    for (at, seen) in [
        ((width + 1, 200, 400, 300), (width - 10, 350)),
        ((-401, 200, 400, 300), (10, 350)),
        ((300, height + 1, 400, 300), (500, height - 10)),
    ] {
        // Painted on the screen first, as a window has been that is moved off it.
        let window = with_corners(RED, (300, 200, 400, 300), DWMWCP_ROUND);
        window.place(at);
        let wanted = with_shadow(&window);
        let program = Program::start(&[]);
        let mut camera = Camera::on(&program);
        shows(&mut camera, &wanted);
        assert!(
            alpha(&mut camera, seen.0, seen.1) > 0,
            "no shadow at {at:?}"
        );
    }
}

#[test]
fn a_change_of_look_or_size_is_followed() {
    let _alone = alone();
    let (a, b) = ((300, 200, 400, 300), (340, 230, 700, 90));
    let window = with_corners(RED, a, DWMWCP_ROUND);
    let states = [(a, false, false), (a, true, true), (b, true, true)];
    let wanted = states.map(|(at, dark, active)| {
        window.place(at);
        set_look(&window, dark, active);
        with_shadow(&window)
    });
    window.place(a);
    set_look(&window, false, false);
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    for i in [0, 1, 2, 1, 0] {
        let (at, dark, active) = states[i];
        window.place(at);
        set_look(&window, dark, active);
        shows(&mut camera, &wanted[i]);
    }
}

/// A window's frame and its place have to be of the same moment, or its picture is cut in the wrong
/// place.
#[test]
fn a_moving_window_is_never_cut() {
    let _alone = alone();
    let stop = Arc::new(AtomicBool::new(false));
    let mover = std::thread::spawn({
        let stop = stop.clone();
        move || {
            let window = with_corners(RED, (0, 200, 400, 300), DWMWCP_ROUND);
            let mut x = 0;
            while !stop.load(Relaxed) {
                x = (x + 3) % 1000;
                window.place((x, 200, 400, 300));
                pump(Duration::ZERO);
            }
        }
    });
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    // How wide it was, and how often.
    let mut widths = BTreeMap::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        if let Some(seen) = camera.look() {
            let row = seen.pixels.iter().skip(350 * seen.width).take(seen.width);
            *widths
                .entry(row.filter(|p| p[3] == 255).count())
                .or_insert(0) += 1;
        }
        pump(Duration::from_millis(4));
    }
    stop.store(true, Relaxed);
    mover.join().unwrap();
    widths.remove(&0); // Before it was drawn for the first time.
    // DWM's border lets something through, one pixel on each side.
    assert!(widths.keys().eq([&398]), "widths and how often: {widths:?}");
}

#[test]
fn a_window_that_loses_its_shadow_is_whole_again() {
    let _alone = alone();
    let at = (300, 200, 400, 300);
    let window = TestWindow::with(RED, at, FRAMED, WINDOW_EX_STYLE(0));
    // DWM draws neither frame nor shadow for a window with a region of its own.
    let set_region = |on: bool| unsafe {
        let region = on.then(|| CreateRectRgn(0, 0, at.2, at.3));
        assert_ne!(SetWindowRgn(window.hwnd, region, true), 0);
    };
    let with = as_dwm_shows(&[(&window, 255)]);
    set_region(true);
    let without = as_dwm_shows(&[(&window, 255)]);
    set_region(false);
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    for on in [false, true, false] {
        set_region(on);
        shows_in(&mut camera, if on { &without } else { &with }, at);
        wait_for(|| match alpha(&mut camera, 290, 350) {
            further if (further == 0) == on => Ok(()),
            further => Err(format!("region {on}: alpha {further} further out")),
        });
    }
}

/// No shadow on the real screen, so none on the stage.
#[test]
fn a_window_without_a_frame_gets_no_shadow() {
    let _alone = alone();
    let (a, b) = ((300, 200, 400, 300), (900, 200, 300, 200));
    let popup = TestWindow::new(GREEN, b);
    // Has the styles of a frame, but has taken all of it for itself and asked for nothing.
    let bare = bare_window(RED, a, FRAMED, WINDOW_EX_STYLE(0));
    let program = Program::start(&[]);
    Camera::on(&program).expect(&[(&bare, a), (&popup, b)]);
}

#[test]
fn a_maximized_window_gets_no_shadow() {
    let _alone = alone();
    let window = TestWindow::with(RED, (300, 200, 400, 300), FRAMED, WINDOW_EX_STYLE(0));
    let program = Program::start(&[]);
    let mut camera = Camera::on(&program);
    drawn(&mut camera, 500, 350);
    wait_for(|| match alpha(&mut camera, 290, 350) {
        0 => Err("no shadow to begin with".into()),
        _ => Ok(()),
    });
    // Maximizing it in the usual way would give it the focus.
    let style = FRAMED | WS_MAXIMIZE | WS_VISIBLE;
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    unsafe {
        SetWindowLongPtrW(window.hwnd, GWL_STYLE, style.0 as isize);
        SetWindowPos(window.hwnd, None, 0, 0, 0, 0, flags).unwrap();
        assert!(IsZoomed(window.hwnd).as_bool());
    }
    wait_for(|| match alpha(&mut camera, 290, 350) {
        0 => Ok(()),
        further => Err(format!("alpha {further} left of a maximized window")),
    });
}

/// Without ordinal 147 or the InteropCompositor, windows look as DWM's public picture has them:
/// its shadow to the right, inside the invisible borders, and none of ours further out.
#[test]
fn the_fallbacks_add_no_shadow() {
    let _alone = alone();
    let _window = TestWindow::with(RED, (300, 200, 400, 300), FRAMED, WINDOW_EX_STYLE(0));
    for way in [&[][..], &["--no-147"], &["--no-interop"]] {
        let program = Program::start(way);
        let mut camera = Camera::on(&program);
        drawn(&mut camera, 500, 350);
        wait_for(|| {
            let seen = (alpha(&mut camera, 290, 350), alpha(&mut camera, 694, 350));
            match seen {
                (left, right) if right > 0 && (left > 0) == way.is_empty() => Ok(()),
                seen => Err(format!("{way:?}: alpha left and right of it {seen:?}")),
            }
        });
    }
}

#[test]
fn marks_the_frame_and_keeps_the_shadow() {
    let _alone = alone();
    let _window = with_corners(RED, (300, 200, 400, 300), DWMWCP_ROUND);
    let program = Program::start(&["--mark"]);
    let mut camera = Camera::on(&program);
    drawn(&mut camera, 500, 350);
    wait_for(|| {
        let edges = [(300, 350), (699, 350), (500, 200), (500, 499)];
        let shaded = alpha(&mut camera, 290, 350) > 0;
        let seen = camera.look().unwrap();
        let marked = edges.iter().all(|&(x, y)| seen.at(x, y) == MARK);
        if marked && shaded {
            Ok(())
        } else {
            Err(format!("marked {marked}, shadow {shaded}"))
        }
    });
}
