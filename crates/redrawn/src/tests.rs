//! The parts that a whole program cannot be brought to do from outside. All windows are cloaked.
use super::*;
use capture::{Capture, EVERY_FRAME, Picture};
use shader::Shader;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;

const NOBODY: HWND = HWND(std::ptr::null_mut());

/// The allocator that there is anyway, and how much each thread has got from it and not given back.
struct Counting;

thread_local!(static HELD: Cell<isize> = const { Cell::new(0) });

/// In bytes, of this thread.
pub fn held() -> isize {
    HELD.get()
}

fn count(bytes: isize) {
    // There is none any more while a thread ends.
    let _ = HELD.try_with(|held| held.set(held.get() + bytes));
}

// SAFETY: all is done by `System`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Windows and the program's counters belong to the whole process.
fn alone() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct Test(HWND);

impl Test {
    fn window(ex: WINDOW_EX_STYLE) -> Self {
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            let (class, name) = (w!("STATIC"), w!("redrawn test"));
            let hwnd = CreateWindowExW(
                ex, class, name, WS_POPUP, 50, 60, 300, 200, None, None, None, None,
            );
            let hwnd = hwnd.unwrap();
            let on = TRUE;
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &raw const on as _, 4).unwrap();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Self(hwnd)
        }
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// One that gets a look.
fn framed() -> Test {
    let window = Test::window(WINDOW_EX_STYLE(0));
    let style = WS_POPUP | WS_VISIBLE | WS_CAPTION;
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    unsafe {
        SetWindowLongPtrW(window.0, GWL_STYLE, style.0 as isize);
        SetWindowPos(window.0, None, 0, 0, 0, 0, flags).unwrap();
    }
    window
}

/// Only changes how its title bar looks.
fn activate(window: &Test, on: bool) {
    let on = Some(WPARAM(on as usize));
    unsafe { SendMessageW(window.0, WM_NCACTIVATE, on, Some(LPARAM(0))) };
}

/// Draws this process's windows, all cloaked.
fn app() -> App {
    let args = Args {
        cloak: true,
        plain: true,
        only_pid: Some(std::process::id()),
        ..Args::default()
    };
    App::new(args).unwrap()
}

fn is_shown(app: &mut App) -> bool {
    // Three steps at most: one for each window, and one to see that all is done.
    for _ in 0..3 {
        app.update();
    }
    !app.overlay.is_off()
}

fn drawn(app: &App) -> usize {
    app.painter.as_ref().map_or(0, Painter::count)
}

unsafe extern "system" fn failing_147(
    _: HWND,
    _: HWND,
    _: u32,
    _: *const DWM_THUMBNAIL_PROPERTIES,
    _: *mut c_void,
    _: *mut *mut c_void,
    _: *mut isize,
) -> HRESULT {
    E_INVALIDARG
}

/// Fails so many times for one window.
static REFUSE: Mutex<(isize, u32)> = Mutex::new((0, 0));
static REAL_147: Mutex<Option<draw::CreateVisual>> = Mutex::new(None);

unsafe extern "system" fn refusing_147(
    stage: HWND,
    source: HWND,
    flags: u32,
    properties: *const DWM_THUMBNAIL_PROPERTIES,
    device: *mut c_void,
    visual: *mut *mut c_void,
    id: *mut isize,
) -> HRESULT {
    let mut refuse = REFUSE.lock().unwrap();
    if refuse.0 == source.0 as isize && refuse.1 > 0 {
        refuse.1 -= 1;
        return E_INVALIDARG;
    }
    let real = REAL_147.lock().unwrap().unwrap();
    unsafe { real(stage, source, flags, properties, device, visual, id) }
}

#[test]
fn goes_back_to_147_when_the_window_that_it_refused_is_gone() {
    let _alone = alone();
    let mut app = app();
    let _first = Test::window(WINDOW_EX_STYLE(0));
    assert!(is_shown(&mut app));
    let painter = app.painter.as_mut().unwrap();
    *REAL_147.lock().unwrap() = painter.create_visual.replace(refusing_147);
    let has_147 = |app: &App| app.painter.as_ref().unwrap().create_visual.is_some();
    let second = Test::window(WINDOW_EX_STYLE(0));
    for (times, kept) in [(1, true), (2, false)] {
        let refused = Test::window(WINDOW_EX_STYLE(0));
        *REFUSE.lock().unwrap() = (refused.0.0 as isize, times);
        assert!(is_shown(&mut app));
        assert_eq!((drawn(&app), has_147(&app)), (3, kept));
        // Any other window makes no difference.
        let other = Test::window(WINDOW_EX_STYLE(0));
        assert!(is_shown(&mut app));
        drop(other);
        assert!(is_shown(&mut app));
        assert_eq!((drawn(&app), has_147(&app)), (3, kept));
        drop(refused);
        assert!(is_shown(&mut app));
        assert_eq!((drawn(&app), has_147(&app)), (2, true));
    }
    drop(second);
}

/// Explorer's window may be too new at first, and then it must not be given up for good.
#[test]
fn tries_again_when_the_wallpaper_cannot_be_drawn() {
    let _alone = alone();
    let window = framed();
    let mut app = app_with(&window);
    let progman = desktop::progman(app.args.only_pid).unwrap();
    let painter = app.painter.as_mut().unwrap();
    assert!(painter.wallpaper.is_some());
    *REAL_147.lock().unwrap() = painter.create_visual.replace(refusing_147);
    painter.clear_wallpaper().unwrap();
    *REFUSE.lock().unwrap() = (progman.0 as isize, 2);
    let before = FAILURES.load(Relaxed);
    for there in [false, false, true] {
        app.update();
        assert!(!app.overlay.is_off());
        assert_eq!(drawn(&app), 1);
        let painter = app.painter.as_ref().unwrap();
        assert_eq!(painter.wallpaper.is_some(), there);
        // Without it there is nothing to be seen through a window.
        assert_eq!(painter.glazed(), there as usize);
        assert_eq!(FAILURES.load(Relaxed), before + 1, "said once");
    }
}

#[test]
fn glass_comes_back_with_147() {
    let _alone = alone();
    let window = framed();
    let mut app = app_with(&window);
    let glazed = |app: &App| app.painter.as_ref().unwrap().glazed();
    assert_eq!(glazed(&app), 1);
    let painter = app.painter.as_mut().unwrap();
    *REAL_147.lock().unwrap() = painter.create_visual.replace(refusing_147);
    let refused = Test::window(WINDOW_EX_STYLE(0));
    *REFUSE.lock().unwrap() = (refused.0.0 as isize, 2);
    assert!(is_shown(&mut app));
    assert_eq!((drawn(&app), glazed(&app)), (2, 0));
    drop(refused);
    assert!(is_shown(&mut app));
    assert_eq!((drawn(&app), glazed(&app)), (1, 1));
}

/// For all windows that show nothing else, and not any longer than there is one.
#[test]
fn the_wallpaper_is_blurred_once() {
    let _alone = alone();
    let windows = [framed(), framed(), framed()];
    let mut app = app_with(&windows[0]);
    let count = |app: &App| {
        let painter = app.painter.as_ref().unwrap();
        (painter.glazed(), painter.blurred())
    };
    for (text, wanted) in [
        ("", (3, 1)),
        ("[look]\nxray = false", (3, 0)),
        ("[look]\nblur = 5", (3, 1)),
        ("[look]\nopacity = 1", (3, 1)),
        ("[look]\nplain = true", (0, 0)),
        ("[look]\nopacity = 0.5", (3, 1)),
        ("[look]\nxray = false\nopacity = 0.5", (3, 0)),
        // Without a picture that stays for a while when a window closes.
        ("[look]\nanimation = 0", (3, 1)),
    ] {
        app.settings = Settings::of(text);
        assert!(is_shown(&mut app));
        assert_eq!(count(&app), wanted, "{text}");
    }
    let [last, others @ ..] = windows;
    drop(others);
    assert!(is_shown(&mut app));
    assert_eq!(count(&app), (1, 1));
    drop(last);
    app.update();
    assert_eq!(count(&app), (0, 0));
}

/// Also while they are on their way to another blur.
#[test]
fn the_wallpaper_is_blurred_once_for_windows_that_change_together() {
    let _alone = alone();
    let windows = [framed(), framed(), framed()];
    let mut app = app_with(&windows[0]);
    app.settings = Settings::of(
        "
        [look]
        transition.time = 0.3
        [[rule]]
        match = { focused = true }
        blur = 4
        blur_saturation = 1
    ",
    );
    assert!(is_shown(&mut app));
    for active in [true, false] {
        for window in &windows {
            activate(window, active);
        }
        for _ in 0..40 {
            app.update();
            let painter = app.painter.as_ref().unwrap();
            assert_eq!((painter.glazed(), painter.blurred()), (3, 1));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn the_hotkey_can_be_taken_only_once() {
    // The first one may fail too, when a stage is running right now.
    let _first = take_hotkey();
    std::thread::spawn(|| assert!(take_hotkey().is_err()))
        .join()
        .unwrap();
    let _ = unsafe { UnregisterHotKey(None, 1) };
}

#[test]
fn a_window_is_limited_in_each_direction_by_itself() {
    let place = |(left, top, right, bottom)| {
        let frame = RECT {
            left,
            top,
            right,
            bottom,
        };
        let rect = RECT {
            left: left - 8,
            right: right + 8,
            bottom: bottom + 8,
            ..frame
        };
        (rect, frame)
    };
    let before = (100, 100, 500, 400);
    for (now, limited) in [
        ((100, 100, 500, 400), (100, 100, 500, 400)),
        ((300, 200, 700, 500), (300, 200, 700, 500)), // Only moved.
        ((100, 100, 505, 400), (100, 100, 500, 400)), // Pulled larger by each side.
        ((95, 100, 500, 400), (100, 100, 500, 400)),
        ((100, 90, 500, 400), (100, 100, 500, 400)),
        ((100, 100, 500, 420), (100, 100, 500, 400)),
        ((110, 100, 500, 390), (110, 100, 500, 390)), // Smaller.
        ((95, 110, 500, 400), (100, 110, 500, 400)),  // Pulled by a corner.
        ((90, 120, 490, 430), (90, 100, 490, 400)),
    ] {
        let (rect, frame) = place(now);
        let mut window = desktop::Window {
            rect,
            frame,
            size: overlay::size(&frame),
            ..Default::default()
        };
        let mut gliding = window.clone();
        assert_eq!(
            window.limit(place(before), false),
            now != limited,
            "{now:?}"
        );
        assert_eq!((window.rect, window.frame), place(limited), "{now:?}");
        assert_eq!(window.size, overlay::size(&window.frame), "{now:?}");
        // One that glides stays where it is, and only its picture is limited.
        gliding.limit(place(before), true);
        assert_eq!((gliding.rect, gliding.frame), place(now), "{now:?}");
        assert_eq!(gliding.size, window.size, "{now:?}");
    }
}

#[test]
fn listens_to_everything_that_changes_the_picture() {
    // The end-to-end tests cannot bring about all of these.
    for event in [
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_MOVESIZESTART,
        EVENT_SYSTEM_MOVESIZEEND,
        EVENT_OBJECT_DESTROY,
        EVENT_OBJECT_SHOW,
        EVENT_OBJECT_HIDE,
        EVENT_OBJECT_REORDER,
        EVENT_OBJECT_LOCATIONCHANGE,
        EVENT_OBJECT_CLOAKED,
        EVENT_OBJECT_UNCLOAKED,
    ] {
        let heard = events::EVENTS
            .iter()
            .any(|(a, b)| (*a..=*b).contains(&event));
        assert!(heard, "{event:#x}");
    }
}

#[test]
fn says_when_events_cannot_be_heard() {
    let _alone = alone();
    let before = FAILURES.load(Relaxed);
    assert_eq!(events::hook(&events::EVENTS, None), events::EVENTS.len());
    assert_eq!(FAILURES.load(Relaxed), before);
    assert_eq!(events::hook(&[(5, 3)], None), 0);
    assert_eq!(FAILURES.load(Relaxed), before + 1);
}

#[test]
fn leaves_out_cloaked_windows() {
    let _alone = alone();
    let window = Test::window(WINDOW_EX_STYLE(0));
    assert!(!desktop::is_showing(window.0, None));
    assert!(desktop::is_showing(window.0, Some(std::process::id())));
    assert!(!desktop::is_showing(window.0, Some(4)));
    // Hidden by somebody else, as on another virtual desktop, is hidden for tests too.
    for (cloaked, for_a_test) in [(1, true), (2, false), (4, false), (3, false)] {
        assert!(!desktop::counts(cloaked, None));
        assert_eq!(desktop::counts(cloaked, Some(1)), for_a_test, "{cloaked}");
    }
    assert!(desktop::counts(0, None));
}

#[test]
fn goes_on_with_public_thumbnails_when_147_fails() {
    let _alone = alone();
    let mut app = app();
    let _first = Test::window(WINDOW_EX_STYLE(0));
    assert!(is_shown(&mut app));
    assert_eq!(drawn(&app), 1);
    app.painter.as_mut().unwrap().create_visual = Some(failing_147);
    let _second = Test::window(WINDOW_EX_STYLE(0));
    let before = FAILURES.load(Relaxed);
    assert!(is_shown(&mut app));
    assert_eq!(drawn(&app), 2);
    assert!(app.painter.as_ref().unwrap().create_visual.is_none());
    assert_eq!(FAILURES.load(Relaxed), before);
}

#[test]
fn steps_aside_when_a_window_cannot_be_drawn() {
    let _alone = alone();
    let mut app = app();
    assert!(is_shown(&mut app));
    let _window = Test::window(WINDOW_EX_STYLE(0));
    let painter = app.painter.as_mut().unwrap();
    // Without a window to draw into, neither kind of thumbnail works.
    let stage = std::mem::take(&mut painter.stage);
    assert!(!is_shown(&mut app));
    assert_eq!(drawn(&app), 0);
    app.painter.as_mut().unwrap().stage = stage;
    assert!(is_shown(&mut app));
    assert_eq!(drawn(&app), 1);
}

#[test]
fn a_shadow_that_cannot_be_drawn_is_no_reason_to_step_aside() {
    let _alone = alone();
    let mut app = app();
    let monitor = desktop::monitor().unwrap();
    let window = Test::window(WINDOW_EX_STYLE(0));
    let list = [window.0];
    let mut seen = desktop::to_draw(&list, NOBODY, app.args.only_pid, NOBODY, |_, _, _| None);
    // As a window off the screen whose shadow alone reaches in.
    seen[0].frame.left += monitor.right;
    seen[0].frame.right += monitor.right;
    let painter = app.painter.as_mut().unwrap();
    // Without a window to draw into, neither kind of thumbnail works.
    painter.stage = HWND::default();
    assert!(painter.draw(&seen, &monitor).unwrap());
    assert_eq!(painter.count(), 0);
}

#[test]
fn a_window_that_closed_meanwhile_is_no_failure() {
    let _alone = alone();
    let mut app = app();
    let monitor = desktop::monitor().unwrap();
    let window = Test::window(WINDOW_EX_STYLE(0));
    let list = [window.0];
    let seen = desktop::to_draw(&list, NOBODY, app.args.only_pid, NOBODY, |_, _, _| None);
    assert_eq!(seen.len(), 1);
    drop(window);
    let before = FAILURES.load(Relaxed);
    let painter = app.painter.as_mut().unwrap();
    assert!(painter.draw(&seen, &monitor).unwrap());
    assert!(painter.create_visual.is_some());
    assert_eq!(FAILURES.load(Relaxed), before);
}

#[test]
fn steps_aside_and_starts_afresh_after_a_failure() {
    let _alone = alone();
    let mut app = app();
    let _window = Test::window(WINDOW_EX_STYLE(0));
    assert!(is_shown(&mut app));
    // Only one painter can have the stage, so a new one cannot be made.
    let other = app.painter.take();
    assert!(!is_shown(&mut app));
    assert!(app.painter.is_none() && app.retry.is_some());
    drop(other);
    // However long the steps before took.
    app.retry = Some(Instant::now() + Duration::from_secs(60));
    assert!(!is_shown(&mut app), "it waits a little");
    app.retry = None;
    assert!(is_shown(&mut app));
    assert_eq!(drawn(&app), 1);
}

#[test]
fn replaces_everything_after_a_failure() {
    let _alone = alone();
    let mut app = app();
    let _window = Test::window(WINDOW_EX_STYLE(0));
    assert!(is_shown(&mut app));
    let wallpaper = app.wallpaper.as_mut().unwrap();
    unsafe { DwmUnregisterThumbnail(wallpaper.picture.id).unwrap() };
    wallpaper.source = RECT::default(); // So that it has to be set again.
    assert!(!is_shown(&mut app));
    assert!(app.wallpaper.is_none() && app.painter.is_none());
    app.retry = None;
    assert!(is_shown(&mut app));
    assert_eq!(drawn(&app), 1);
}

#[test]
fn shows_nothing_before_it_has_drawn() {
    let _alone = alone();
    let mut app = app();
    let parent = Test::window(WINDOW_EX_STYLE(0));
    let inside = unsafe {
        let (class, style) = (w!("STATIC"), WS_CHILD);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            None,
            style,
            0,
            0,
            9,
            9,
            Some(parent.0),
            None,
            None,
            None,
        )
    };
    // It is nowhere among the top-level windows, and moving it does not help.
    let stage = std::mem::replace(&mut app.overlay.stage, inside.unwrap());
    assert!(!is_shown(&mut app));
    assert!(app.trouble.is_empty(), "{}", app.trouble);
    app.overlay.stage = stage;
    assert!(is_shown(&mut app));
}

#[test]
fn shows_and_hides_one_window_at_a_time() {
    let _alone = alone();
    let mut app = app();
    let steps = |app: &mut App, on| std::array::from_fn(|_| app.overlay.step(on).unwrap());
    assert_eq!(steps(&mut app, true), [false, false, true]);
    assert_eq!(steps(&mut app, false), [false, false, true]);
}

#[test]
fn only_program_windows_have_a_look() {
    let _alone = alone();
    let window = Test::window(WS_EX_LAYERED);
    let me = Some(std::process::id());
    let state = |style: WINDOW_STYLE, look: Option<_>| {
        let style = WS_POPUP | WS_VISIBLE | style;
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        unsafe {
            SetWindowLongPtrW(window.0, GWL_STYLE, style.0 as isize);
            SetWindowPos(window.0, None, 0, 0, 0, 0, flags).unwrap();
        }
        let look = |_, _, _| look.clone();
        desktop::to_draw(&[window.0], NOBODY, me, NOBODY, look)
            .remove(0)
            .look
    };
    let look = |style| state(style, Some(settings::choice_of(look::LOOK.clone())));
    assert!(look(WS_CAPTION).is_none(), "an unknown opacity");
    unsafe { SetLayeredWindowAttributes(window.0, COLORREF(0), 200, LWA_ALPHA).unwrap() };
    assert!(look(WS_CAPTION).is_some());
    assert!(look(WS_THICKFRAME).is_some());
    assert!(state(WS_CAPTION, None).is_none());
    assert!(look(WS_BORDER).is_none());
    assert!(look(WS_CAPTION | WS_MAXIMIZE).is_none());

    let on = TRUE;
    unsafe {
        let which = DWMWA_USE_IMMERSIVE_DARK_MODE;
        DwmSetWindowAttribute(window.0, which, &raw const on as _, 4).unwrap();
    }
    for active in [true, false] {
        activate(&window, active);
        let state = look(WS_CAPTION).unwrap();
        assert_eq!((state.dark, state.active), (true, active));
    }
}

#[test]
fn a_dropped_thumbnail_is_unregistered() {
    let _alone = alone();
    let app = app();
    let window = Test::window(WINDOW_EX_STYLE(0));
    for lasts in [0, 200].map(Duration::from_millis) {
        let id = unsafe { DwmRegisterThumbnail(app.overlay.stage, window.0) }.unwrap();
        let works = || unsafe { DwmQueryThumbnailSourceSize(id) }.is_ok();
        assert!(works());
        let start = Instant::now();
        drop(draw::Thumbnail { id, lasts });
        while works() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(start.elapsed() >= lasts, "{:?}", start.elapsed());
    }
}

#[test]
fn only_what_goes_with_the_window_in_front_is_active() {
    let _alone = alone();
    let window = framed();
    let same_thread = Test::window(WINDOW_EX_STYLE(0));
    // That of another thread, and of another process.
    let other = unsafe { GetDesktopWindow() };
    let active = |front, testing| {
        let look = |_, _, _| Some(settings::choice_of(look::LOOK.clone()));
        desktop::state(window.0, look, front, testing)
            .unwrap()
            .active
    };
    activate(&window, true);
    assert!(!active(other, false));
    assert!(active(other, true));
    assert!(active(same_thread.0, false));
    assert!(active(HWND::default(), false));
    activate(&window, false);
    for front in [other, same_thread.0, HWND::default()] {
        assert!(!active(front, false) && !active(front, true));
    }
    assert!(active(window.0, false));
}

/// With looks, while this window is not active.
fn app_with(window: &Test) -> App {
    let mut app = app();
    app.args.plain = false;
    app.settings = Settings::new(&app.args);
    app.painter = None; // It was made without.
    activate(window, false);
    assert!(is_shown(&mut app));
    app
}

#[test]
fn pictures_are_taken_only_for_animations() {
    let _alone = alone();
    let window = framed();
    let mut app = app_with(&window);
    let captured = |app: &App| app.painter.as_ref().unwrap().captured();
    assert_eq!(captured(&app), 1);
    for (text, wanted) in [
        ("[look]\nanimation = 0", 0),
        ("", 1),
        ("[look]\nplain = true", 0),
        ("[look]\nclose = 'none'", 1),
        ("[look]\nclose = 'none'\nresize = 'none'", 0),
        ("[look]\nclose.time = 0\nresize.snapshot = false", 0),
        ("[look]\nresize = 'none'", 1),
    ] {
        app.settings = Settings::of(text);
        assert!(is_shown(&mut app));
        assert_eq!(captured(&app), wanted, "{text}");
    }
}

/// Nothing comes between what is typed and what is seen.
#[test]
fn a_window_with_the_focus_goes_through_no_file_that_is_for_the_others() {
    let _alone = alone();
    let (window, file) = (framed(), File::new());
    file.write("Picture[at.xy] * 0.5");
    let mut app = app_with(&window);
    let shaded = |app: &App| app.painter.as_ref().unwrap().shaders.count();
    let name = file.0.display();
    let text = format!("[[rule]]\nmatch.focused = false\nshader = '{name}'");
    app.settings = Settings::of(&text);
    let painter = app.painter.as_mut().unwrap();
    painter.renew_looks(&app.settings);
    for active in [true, false, true, false] {
        activate(&window, active);
        let mut most = 0;
        let start = Instant::now();
        while start.elapsed().as_millis() < 900 {
            app.update();
            most = most.max(shaded(&app));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(shaded(&app), !active as usize);
        assert!(most <= 1);
    }
}

/// There can be a newer one by the time that the program hears of the jump.
#[test]
fn a_window_is_covered_by_a_picture_from_before_it_jumped() {
    let _alone = alone();
    let window = framed();
    fill(&window, 0x102030);
    let mut app = app_with(&window);
    for (i, (w, h)) in [(700, 500), (300, 200)].into_iter().enumerate() {
        let rests = Instant::now();
        while rests.elapsed().as_millis() < 900 {
            app.update();
            std::thread::sleep(Duration::from_millis(10));
        }
        let (_, frame) = desktop::rect_and_frame(window.0).unwrap();
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(window.0, None, 0, 0, w, h, flags).unwrap() };
        fill(&window, 0x102031 + i as u32);
        std::thread::sleep(Duration::from_millis(300));
        app.update();
        let covering = app.painter.as_ref().unwrap().covering();
        assert_eq!(covering, [overlay::size(&frame)]);
    }
}

fn dress(app: &App) -> Option<&dress::Dress> {
    app.painter.as_ref().unwrap().drawn[0].dress.as_ref()
}

/// The look of the only window, and the window without one.
fn has_effects(app: &App) -> [bool; 2] {
    let is_on = dress(app).is_some_and(|dress| dress.tint.is_on());
    [is_on, app.painter.as_ref().unwrap().drawn[0].tint.is_on()]
}

#[test]
fn an_active_window_has_no_effect_once_its_colour_is_back() {
    let _alone = alone();
    let window = framed();
    let mut app = app_with(&window);
    assert_eq!(has_effects(&app), [true, false]);
    activate(&window, true);
    assert!(is_shown(&mut app));
    assert_eq!(has_effects(&app), [true, false], "it comes back slowly");
    std::thread::sleep(Duration::from_millis(400));
    assert!(is_shown(&mut app));
    assert_eq!(has_effects(&app), [false; 2]);
}

/// Only what `shader` makes of them. That it has no focus does not count.
#[test]
fn a_maximized_window_gets_its_colours_without_a_look() {
    let _alone = alone();
    let window = framed();
    let mut app = app_with(&window);
    for (text, wanted) in [("", false), ("[look]\nshader = 'warm'", true)] {
        app.settings = Settings::of(text);
        for (style, has_look) in [(WS_MAXIMIZE, false), (WINDOW_STYLE(0), true)] {
            let style = WS_POPUP | WS_VISIBLE | WS_CAPTION | style;
            unsafe { SetWindowLongPtrW(window.0, GWL_STYLE, style.0 as isize) };
            assert!(is_shown(&mut app));
            assert_eq!(dress(&app).is_some(), has_look);
            assert_eq!(has_effects(&app), [has_look, wanted && !has_look], "{text}");
        }
    }
}

#[test]
fn a_window_is_drawn_without_a_look_that_fails() {
    let _alone = alone();
    // The wallpaper has to be blurred again by the new one, which fails before the corners do. It says so only once.
    for (xray, failures) in [(false, [0, 1]), (true, [1, 1])] {
        let window = framed();
        let mut app = app_with(&window);
        app.settings = Settings::of(&format!("[look]\nxray = {xray}"));
        assert!(is_shown(&mut app));
        // Nothing of one compositor can be used in the tree of another.
        let other = windows::UI::Composition::Compositor::new().unwrap();
        app.painter.as_mut().unwrap().glass = Some(glass::Glass::new(other, device()));
        let before = FAILURES.load(Relaxed);
        for (text, has_look, failures) in [
            ("border_color = '#ff0000'", true, failures[0]),
            ("corner = 'bevel'", false, failures[1]),
        ] {
            app.settings = Settings::of(&format!("[look]\nxray = {xray}\n{text}"));
            assert!(is_shown(&mut app));
            assert_eq!(drawn(&app), 1);
            assert_eq!(dress(&app).is_some(), has_look);
            let glazed = app.painter.as_ref().unwrap().glazed();
            assert_eq!(glazed == 1, has_look && !xray);
            assert_eq!(FAILURES.load(Relaxed), before + failures);
        }
    }
}

fn device() -> ID3D11Device {
    let mut device = None;
    let (kind, flags) = (D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT);
    let (none, version) = (HMODULE::default(), D3D11_SDK_VERSION);
    let made = Some(&raw mut device);
    unsafe { D3D11CreateDevice(None, kind, none, flags, None, version, made, None, None) }.unwrap();
    device.unwrap()
}

/// The colour of a pixel.
fn pixel(texture: &ID3D11Texture2D, x: i32, y: i32) -> [u8; 4] {
    unsafe {
        let device = texture.GetDevice().unwrap();
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 1,
            Height: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            MiscFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        };
        let mut copy = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut copy))
            .unwrap();
        let (copy, context) = (copy.unwrap(), device.GetImmediateContext().unwrap());
        let (left, top) = (x as u32, y as u32);
        let part = D3D11_BOX {
            left,
            top,
            front: 0,
            right: left + 1,
            bottom: top + 1,
            back: 1,
        };
        context.CopySubresourceRegion(&copy, 0, 0, 0, 0, texture, 0, Some(&part));
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context
            .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))
            .unwrap();
        let pixel = *(map.pData as *const [u8; 4]);
        context.Unmap(&copy, 0);
        pixel
    }
}

fn fill(window: &Test, color: u32) {
    unsafe {
        let dc = GetDC(Some(window.0));
        let brush = CreateSolidBrush(COLORREF(color));
        let mut all = RECT::default();
        GetClientRect(window.0, &mut all).unwrap();
        FillRect(dc, &all, brush);
        let _ = DeleteObject(brush.into());
        ReleaseDC(Some(window.0), dc);
    }
}

#[test]
fn captures_the_last_picture_of_a_window() {
    let _alone = alone();
    let window = Test::window(WINDOW_EX_STYLE(0));
    let fill = |color| fill(&window, color);
    let device = device();
    let told = Arc::new(AtomicU32::new(0));
    let tell = told.clone();
    let capture = Capture::new(
        &device,
        window.0,
        Duration::from_millis(250),
        true,
        move || {
            tell.fetch_add(1, Relaxed);
        },
    );
    // The size of the newest picture, and the colour in its last corner. A window that has just grown is not all painted.
    let seen = || {
        let picture = capture.newest().filter(Picture::is_opaque)?;
        let (w, h) = picture.size;
        Some((w, h, pixel(&picture.texture().unwrap(), w - 2, h - 2)))
    };
    let expect = |wanted: (i32, i32, [u8; 4])| {
        let start = Instant::now();
        while seen() != Some(wanted) {
            assert!(
                start.elapsed().as_secs() < 3,
                "{:?}, not {wanted:?}",
                seen()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    fill(0x0000ff);
    expect((300, 200, [0, 0, 255, 255]));
    assert!(told.load(Relaxed) > 0);
    // Two changes in less time than there is between two pictures.
    fill(0x00ff00);
    std::thread::sleep(Duration::from_millis(50));
    fill(0xff0000);
    expect((300, 200, [255, 0, 0, 255]));
    for (i, (w, h)) in [(800, 600), (310, 610), (290, 100)].into_iter().enumerate() {
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(window.0, None, 0, 0, w, h, flags).unwrap() };
        fill(0x102030 + i as u32);
        expect((w, h, [0x10, 0x20, 0x30 + i as u8, 255]));
    }
    let last = seen();
    drop(window);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(seen(), last);
}

/// Of a window that has outgrown its buffers, there is one that is cut off, and often with the old contents.
#[test]
fn a_capture_has_only_whole_pictures() {
    let _alone = alone();
    for every in [EVERY_FRAME, Duration::from_millis(50)] {
        let window = Test::window(WINDOW_EX_STYLE(0));
        let capture = Capture::new(&device(), window.0, every, every != EVERY_FRAME, || ());
        let sizes = [(300, 200), (800, 600), (300, 200), (300, 700)];
        let mut seen = vec![];
        for (i, (w, h)) in sizes.into_iter().enumerate() {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe { SetWindowPos(window.0, None, 0, 0, w, h, flags).unwrap() };
            fill(&window, 0x102030 + i as u32);
            let start = Instant::now();
            while seen.last() != Some(&[(w, h); 2]) && start.elapsed().as_secs() < 3 {
                seen.extend(capture.newest().map(|p| [p.size, p.filled]));
                seen.dedup();
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(seen, sizes.map(|size| [size; 2]), "{every:?}");
    }
}

#[test]
fn a_capture_leaves_nothing_behind() {
    let _alone = alone();
    let device = device();
    let after = |times: i32| {
        for _ in 0..times {
            let window = Test::window(WINDOW_EX_STYLE(0));
            let capture = Capture::new(&device, window.0, Duration::from_millis(250), false, || ());
            while capture.newest().is_none() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        std::thread::sleep(Duration::from_millis(1000));
        // Direct3D puts off destroying the buffers until it has something else to do.
        unsafe { device.GetImmediateContext().unwrap().Flush() };
        std::thread::sleep(Duration::from_millis(500));
        let mut handles = 0;
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles).unwrap() };
        handles
    };
    let (before, now) = (after(10), after(30));
    // Windows itself never gives back one for each window.
    assert!(now < before + 30 + 15, "{before} handles, and then {now}");
}

/// A file that is gone in the end.
struct File(std::path::PathBuf);

impl File {
    fn new() -> Self {
        let name = format!("redrawn-test-{}.hlsl", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn write(&self, result: &str) {
        let head = "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target";
        std::fs::write(&self.0, format!("{head} {{ return {result}; }}")).unwrap();
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn a_window_goes_through_a_shader() {
    let _alone = alone();
    let (window, file) = (Test::window(WINDOW_EX_STYLE(0)), File::new());
    let path: &'static std::path::Path = Box::leak(file.0.clone().into_boxed_path());
    let values = shader::Values {
        scale: 1.25,
        dark: false,
        recipe: turn::Recipe {
            files: [None, Some(path)],
            active: 1.0,
            ..turn::Recipe::NONE
        },
    };
    fill(&window, 0x0000ff);
    let before = FAILURES.load(Relaxed);
    let shader = Shader::new(Some(path.into()), shader::Use::Look);
    let shaded = shader.window(window.0, values);
    // The size of what comes out, and the colour near the last corner.
    let seen = || {
        let output = shaded.output()?;
        let (w, h) = output.size;
        // The one that was shown last.
        let texture = unsafe { output.chain.GetBuffer::<ID3D11Texture2D>(1) }.unwrap();
        Some(((w, h), pixel(&texture, w - 2, h - 2)))
    };
    let expect = |wanted| {
        let start = Instant::now();
        while seen() != wanted {
            assert!(
                start.elapsed().as_secs() < 3,
                "{:?}, not {wanted:?}",
                seen()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let failed = |times: u32| {
        let start = Instant::now();
        while FAILURES.load(Relaxed) < before + times {
            assert!(start.elapsed().as_secs() < 3, "nothing was said");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(FAILURES.load(Relaxed), before + times, "said once");
    };
    failed(1); // There is no file.
    assert!(!shaded.is_coming() && seen().is_none());
    file.write("Pictures[at.xy]");
    failed(2);
    assert!(seen().is_none());
    // Red in BGRA is the third.
    file.write("Picture[at.xy]");
    expect(Some(((300, 200), [0, 0, 255, 255])));
    file.write("Picture.Sample(Smooth, uv).bgra");
    expect(Some(((300, 200), [255, 0, 0, 255])));
    fill(&window, 0x00ff00);
    expect(Some(((300, 200), [0, 255, 0, 255])));
    let first = shaded.output().unwrap().number;
    file.write("float4(Scale / 5, Active, Dark, 1) * (at.x == Size.x - 1.5 && abs(uv.y * Size.y - at.y) < 0.1)");
    expect(Some(((300, 200), [0, 255, 64, 255])));
    shaded.tell(shader::Values {
        dark: true,
        recipe: turn::Recipe {
            active: 0.0,
            ..values.recipe
        },
        ..values
    });
    expect(Some(((300, 200), [255, 0, 64, 255])));
    file.write("nothing");
    failed(3);
    assert_eq!(
        shaded.output().unwrap().number,
        first,
        "the last good one stays"
    );
    let nothing = shader.window(HWND(1 as _), values);
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !nothing.is_coming(),
        "it is known at once when a window cannot be captured"
    );
    file.write("Picture.Sample(Smooth, uv)");
    for (i, (w, h)) in [(800, 600), (310, 610), (290, 100)].into_iter().enumerate() {
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(window.0, None, 0, 0, w, h, flags).unwrap() };
        fill(&window, 0x102030 + i as u32);
        expect(Some(((w, h), [0x10, 0x20, 0x30 + i as u8, 255])));
        assert_ne!(shaded.output().unwrap().number, first);
    }
    // At rest nothing is drawn, unless the shader goes by the time.
    let count = || unsafe {
        shaded
            .output()
            .unwrap()
            .chain
            .GetLastPresentCount()
            .unwrap()
    };
    std::thread::sleep(Duration::from_millis(100));
    let still = count();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(count(), still);
    file.write("frac(Time)");
    std::thread::sleep(Duration::from_millis(700));
    assert!(count() > still + 15, "only {} pictures", count() - still);
}
