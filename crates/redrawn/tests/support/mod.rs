//! Cloaked windows to draw, the program to draw them, and a camera to look at the result.
//! Nothing here is ever visible on the screen, takes focus or looks at another program's window.
#![allow(dead_code)] // Each test binary uses a part of it.
pub mod ideal;

use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};
use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const RED: Rgb = (200, 40, 20);
pub const GREEN: Rgb = (30, 180, 60);
pub const BLUE: Rgb = (20, 60, 220);
pub const YELLOW: Rgb = (230, 200, 10);
pub const GRAY: Rgb = (90, 90, 90);
pub const MARK: Rgb = (255, 0, 255);
pub const NOTHING: [u8; 4] = [0; 4];

pub const IME_CLASS: PCWSTR = w!("RedrawnTestIme");

/// The program takes a window of this class for the desktop.
fn wallpaper_class() -> String {
    format!("RedrawnTestWallpaper{}", std::process::id())
}

pub type Rgb = (u8, u8, u8);
/// Left, top, width, height.
pub type Place = (i32, i32, i32, i32);

/// The program draws all windows of this process, so only one test at a time may have any.
pub fn alone() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static SETUP: Once = Once::new();
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    SETUP.call_once(|| unsafe {
        // Between two tests no thread uses COM. It would unload the capture library then, which
        // the `windows` crate goes on using.
        CoIncrementMTAUsage().unwrap();
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("RedrawnTest"),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let ime = WNDCLASSW {
            // Makes EnumWindows list its windows last, as it does with those of input methods.
            style: class.style | CS_IME,
            lpszClassName: IME_CLASS,
            ..class
        };
        assert_ne!(RegisterClassW(&ime), 0);
        let wallpaper = HSTRING::from(wallpaper_class());
        let wallpaper = WNDCLASSW {
            lpszClassName: PCWSTR(wallpaper.as_ptr()),
            ..class
        };
        assert_ne!(RegisterClassW(&wallpaper), 0);
    });
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    let (w, h) = screen();
    assert!(
        w >= 1920 && h >= 1080,
        "the tests need a primary screen of 1920x1080 or more, not {w}x{h}"
    );
    limit();
    guard
}

/// Ends all tests if this one still runs after two minutes. One that hangs in Windows would hold up the others for ever.
fn limit() {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let turn = TURN.fetch_add(1, Relaxed) + 1;
    let name = std::thread::current()
        .name()
        .unwrap_or_default()
        .to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(120));
        if TURN.load(Relaxed) == turn {
            // `eprintln` would be kept back until the test ends.
            let _ = writeln!(std::io::stderr(), "{name} is stuck");
            std::process::exit(101);
        }
    });
}

/// Lets this thread's windows answer for a while.
pub fn pump(time: Duration) {
    let end = Instant::now() + time;
    let mut message = MSG::default();
    loop {
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        // Neither these windows nor the program's may ever take the focus.
        let front = class_name(unsafe { GetForegroundWindow() });
        assert!(!front.starts_with("Redrawn"), "{front} took the focus");
        if Instant::now() >= end {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Asks again until `check` is content, or fails with its last complaint.
pub fn wait_for<T>(mut check: impl FnMut() -> std::result::Result<T, String>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match check() {
            Ok(value) => return value,
            Err(e) if Instant::now() > end => panic!("{e}"),
            Err(_) => pump(Duration::from_millis(5)),
        }
    }
}

/// One colour with a darker outline of one pixel, so that a shift by a pixel shows.
pub struct TestWindow {
    pub hwnd: HWND,
    pub color: Rgb,
}

impl TestWindow {
    pub fn new(color: Rgb, at: Place) -> Self {
        Self::with(color, at, WS_POPUP, WINDOW_EX_STYLE(0))
    }

    pub fn with(color: Rgb, at: Place, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE) -> Self {
        Self::of_class(w!("RedrawnTest"), color, at, style, ex)
    }

    pub fn of_class(
        class: PCWSTR,
        color: Rgb,
        at: Place,
        style: WINDOW_STYLE,
        ex: WINDOW_EX_STYLE,
    ) -> Self {
        let window = Self::not_shown_yet(class, color, at, style, ex);
        window.show(SW_SHOWNOACTIVATE);
        let _ = unsafe { UpdateWindow(window.hwnd) };
        window
    }

    /// Adds to what it shows.
    pub fn paint(&self, color: Rgb, (left, top, w, h): Place) {
        let (right, bottom) = (left + w, top + h);
        let area = RECT {
            left,
            top,
            right,
            bottom,
        };
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            let color = u32::from_le_bytes([color.0, color.1, color.2, 0]);
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(self.hwnd), dc);
        }
    }

    /// Cloaked for all its life. Never uncloak one, not even the hidden owner of one: that
    /// uncloaks the owned window too.
    fn not_shown_yet(
        class: PCWSTR,
        color: Rgb,
        at: Place,
        style: WINDOW_STYLE,
        ex: WINDOW_EX_STYLE,
    ) -> Self {
        let (x, y, w, h) = at;
        // Tool windows are left alone by tiling window managers.
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            let name = w!("redrawn test");
            let hwnd = CreateWindowExW(ex, class, name, style, x, y, w, h, None, None, None, None);
            let hwnd = hwnd.unwrap();
            let on = TRUE;
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &raw const on as _, 4).unwrap();
            let packed = u32::from_le_bytes([color.0, color.1, color.2, 0]);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, packed as isize);
            Self { hwnd, color }
        }
    }

    /// Of a program that knows nothing of scales, so that Windows enlarges it. The place is in its own pixels.
    pub fn enlarged(color: Rgb, at: Place, style: WINDOW_STYLE) -> Self {
        let set = |to| unsafe { SetThreadDpiAwarenessContext(to) };
        let before = set(DPI_AWARENESS_CONTEXT_UNAWARE);
        let window = Self::with(color, at, style, WINDOW_EX_STYLE(0));
        set(before);
        window
    }

    /// One that is never shown at all.
    pub fn hidden(at: Place) -> Self {
        let (x, y, w, h) = at;
        let (class, name) = (w!("RedrawnTest"), w!("redrawn test"));
        let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = unsafe {
            CreateWindowExW(
                ex, class, name, WS_POPUP, x, y, w, h, None, None, None, None,
            )
        };
        let (hwnd, color) = (hwnd.unwrap(), GRAY);
        Self { hwnd, color }
    }

    pub fn show(&self, how: SHOW_WINDOW_CMD) {
        let _ = unsafe { ShowWindow(self.hwnd, how) };
    }

    pub fn place(&self, at: Place) {
        let (x, y, w, h) = at;
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(self.hwnd, None, x, y, w, h, flags).unwrap() };
    }

    /// Maximizing a window in the usual way would give it the focus.
    pub fn set_style(&self, style: WINDOW_STYLE) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        let style = style | WS_VISIBLE;
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, style.0 as isize);
            SetWindowPos(self.hwnd, None, 0, 0, 0, 0, flags).unwrap();
        }
    }

    /// Cuts it to left, top, right and bottom, or makes it whole again.
    pub fn set_region(&self, to: Option<Place>) {
        unsafe {
            let region = to.map(|(l, t, r, b)| CreateRectRgn(l, t, r, b));
            assert_ne!(SetWindowRgn(self.hwnd, region, true), 0);
        }
    }

    pub fn put_below(&self, other: HWND) {
        restack(self.hwnd, other);
    }

    pub fn set_alpha(&self, alpha: u8) {
        unsafe { SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA).unwrap() };
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// DWM draws a frame and a shadow for it.
pub const FRAMED: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0);

/// Where a window that takes its frame keeps the procedure it had before.
const PAINTER: PCWSTR = w!("painter");

unsafe extern "system" fn bare(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_NCCALCSIZE && w.0 != 0 {
        return LRESULT(0);
    }
    if message == WM_GETMINMAXINFO {
        // It may be as small as a test likes.
        unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT::default() };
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
pub fn bare_window(color: Rgb, at: Place, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE) -> TestWindow {
    // With the usual frame less would show of it, so it takes the frame before anybody sees it.
    let window = TestWindow::not_shown_yet(w!("RedrawnTest"), color, at, style, ex);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    unsafe {
        let before = GetWindowLongPtrW(window.hwnd, GWLP_WNDPROC);
        SetPropW(window.hwnd, PAINTER, Some(HANDLE(before as _))).unwrap();
        SetWindowLongPtrW(window.hwnd, GWLP_WNDPROC, bare as *const () as isize);
        SetWindowPos(window.hwnd, None, 0, 0, 0, 0, flags).unwrap();
    }
    window.show(SW_SHOWNOACTIVATE);
    let _ = unsafe { UpdateWindow(window.hwnd) };
    assert_eq!(place_of(window.hwnd), at);
    window
}

pub fn with_corners(color: Rgb, at: Place, corners: DWM_WINDOW_CORNER_PREFERENCE) -> TestWindow {
    let window = bare_window(color, at, FRAMED, WINDOW_EX_STYLE(0));
    prefer_corners(&window, corners);
    window
}

pub fn prefer_corners(window: &TestWindow, corners: DWM_WINDOW_CORNER_PREFERENCE) {
    let which = DWMWA_WINDOW_CORNER_PREFERENCE;
    unsafe { DwmSetWindowAttribute(window.hwnd, which, &raw const corners as _, 4).unwrap() };
}

pub fn frame_of(window: &TestWindow) -> Place {
    let mut r = RECT::default();
    let which = DWMWA_EXTENDED_FRAME_BOUNDS;
    unsafe { DwmGetWindowAttribute(window.hwnd, which, &raw mut r as _, 16).unwrap() };
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Dark, and looking as if it had the focus, which it never gets.
pub fn set_look(window: &TestWindow, dark: bool, active: bool) {
    let on = BOOL::from(dark);
    unsafe {
        let which = DWMWA_USE_IMMERSIVE_DARK_MODE;
        DwmSetWindowAttribute(window.hwnd, which, &raw const on as _, 4).unwrap();
        let active = Some(WPARAM(active as usize));
        SendMessageW(window.hwnd, WM_NCACTIVATE, active, Some(LPARAM(0)));
    }
}

pub fn restack(hwnd: HWND, below: HWND) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd, Some(below), 0, 0, 0, 0, flags).unwrap() };
}

pub fn dark(c: Rgb) -> Rgb {
    (c.0 / 2, c.1 / 2, c.2 / 2)
}

/// How far the lines of a window that has some are from each other. The first ones are at its upper left corner.
pub const LINES: i32 = 40;

/// Has other contents from now on.
pub fn recolour(window: &TestWindow, color: Rgb) {
    repaint(window, color, 0);
}

/// It does not paint any more, whatever happens to it, until it gets another colour. What is in it stays.
pub fn stop_painting(window: &TestWindow) {
    repaint(window, (0, 0, 0), BUSY);
}

/// The same with lines, two pixels wide and a little darker. They count as that colour for `place_of`.
pub fn draw_lines(window: &TestWindow, color: Rgb) {
    repaint(window, color, 1);
}

/// The same with a much darker bar at its right and at its lower end, which its last pixels belong to.
pub fn draw_bars(window: &TestWindow, color: Rgb) {
    repaint(window, color, BARS);
}

/// How wide such a bar is.
pub const BAR: i32 = 12;

const BUSY: u8 = 2;
const BARS: u8 = 3;

fn repaint(window: &TestWindow, (r, g, b): Rgb, lines: u8) {
    unsafe {
        let contents = u32::from_le_bytes([r, g, b, lines]) as isize;
        SetWindowLongPtrW(window.hwnd, GWLP_USERDATA, contents);
        let _ = InvalidateRect(Some(window.hwnd), None, false);
    }
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message != WM_PAINT {
            return DefWindowProcW(hwnd, message, w, l);
        }
        let color = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
        let [r, g, b, lines] = color.to_le_bytes();
        if lines == BUSY {
            let _ = ValidateRect(Some(hwnd), None);
            return LRESULT(0);
        }
        let color = u32::from_le_bytes([r, g, b, 0]);
        let outline = dark((r, g, b));
        let outline = u32::from_le_bytes([outline.0, outline.1, outline.2, 0]);
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(hwnd, &mut area);
        for color in [outline, color] {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
            let _ = InflateRect(&mut area, -1, -1);
        }
        if lines == BARS {
            let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r / 4, g / 4, b / 4, 0])));
            let _ = InflateRect(&mut area, 1, 1);
            let right = RECT {
                left: area.right - BAR,
                ..area
            };
            let lower = RECT {
                top: area.bottom - BAR,
                ..area
            };
            for bar in [right, lower] {
                FillRect(dc, &bar, brush);
            }
            let _ = DeleteObject(brush.into());
        } else if lines != 0 {
            let [r, g, b] = [r, g, b].map(|c| c.saturating_sub(30));
            let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0])));
            for at in (LINES..area.right.max(area.bottom)).step_by(LINES as usize) {
                let upright = RECT {
                    left: at,
                    right: (at + 2).min(area.right),
                    ..area
                };
                let level = RECT {
                    top: at,
                    bottom: (at + 2).min(area.bottom),
                    ..area
                };
                for line in [upright, level] {
                    FillRect(dc, &line, brush);
                }
            }
            let _ = DeleteObject(brush.into());
        }
        let _ = EndPaint(hwnd, &paint);
        LRESULT(0)
    }
}

/// A shader that is gone in the end.
pub struct ShaderFile(PathBuf);

/// One that changes nothing.
pub const SAME: &str = "return Picture.Sample(Smooth, uv);";

impl ShaderFile {
    pub fn new(name: &str, body: &str) -> Self {
        Self::within(&std::env::temp_dir(), name, body)
    }

    /// In the folder of `Config`.
    pub fn beside_config(name: &str, body: &str) -> Self {
        Self::within(Path::new(env!("CARGO_TARGET_TMPDIR")), name, body)
    }

    fn within(folder: &Path, name: &str, body: &str) -> Self {
        let name = format!("redrawn-{}-{name}.hlsl", std::process::id());
        let new = Self(folder.join(name));
        new.write(body);
        new
    }

    pub fn name(&self) -> &str {
        self.0.file_name().unwrap().to_str().unwrap()
    }

    pub fn write(&self, body: &str) {
        let head = "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target";
        std::fs::write(&self.0, format!("{head}\n{{\n{body}\n}}\n")).unwrap();
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for ShaderFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A file of settings that is gone in the end. No program that a test starts ever sees the user's own.
pub struct Config(PathBuf);

impl Config {
    pub fn new(text: &str) -> Self {
        let new = Self(
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}.toml", std::process::id())),
        );
        new.write(text);
        new
    }

    pub fn write(&self, text: &str) {
        std::fs::write(&self.0, text).unwrap();
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The built program, cloaked and drawing only this process's windows.
pub struct Program {
    pub child: Child,
    pub stage: HWND,
    pub wallpaper: HWND,
    /// Stands for the user's desktop, which no test may look at.
    pub desk: TestWindow,
}

/// How to start the program so that only the wallpaper shows through windows, or all that lies below them.
pub fn xray(only: bool) -> &'static [&'static str] {
    if only { &[] } else { &["--no-xray"] }
}

impl Program {
    /// Without looks of its own.
    pub fn start(more: &[&str]) -> Self {
        Self::with_looks(&[more, &["--plain"]].concat())
    }

    /// With looks, but without anything behind windows that let something through.
    pub fn with_looks(more: &[&str]) -> Self {
        Self::with_glass(&[more, &["--no-glass"]].concat())
    }

    /// With all of the looks, but nothing glides.
    pub fn with_glass(more: &[&str]) -> Self {
        Self::with_motion(&[more, &["--no-motion"]].concat())
    }

    pub fn with_motion(more: &[&str]) -> Self {
        let desk = Self::new_desk(GRAY);
        let child = Command::new(env!("CARGO_BIN_EXE_redrawn"))
            .args(["--cloak", "--only-pid", &std::process::id().to_string()])
            // Should this process die, the program ends by itself.
            .args(["--seconds", "60"])
            .args(more)
            // For a run of all tests with something that they do not know of.
            .args(
                std::env::var("REDRAWN_ARGS")
                    .iter()
                    .flat_map(|a| a.split(' ')),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap();
        let find = |class| {
            wait_for(|| {
                let found = windows_of(child.id());
                let found = found.into_iter().find(|&h| class_name(h) == class);
                found.ok_or(format!("the program has no {class} window"))
            })
        };
        let (wallpaper, stage) = (find("RedrawnWallpaper"), find("Redrawn"));
        for hwnd in [wallpaper, stage] {
            wait_for(|| {
                is_cloaked(hwnd)
                    .then_some(())
                    .ok_or("the program's window is not cloaked".into())
            });
        }
        Self {
            child,
            stage,
            wallpaper,
            desk,
        }
    }

    /// Lets it end by itself.
    pub fn quit(&self) {
        unsafe {
            let main = GetWindowThreadProcessId(self.stage, None);
            PostThreadMessageW(main, WM_QUIT, WPARAM(0), LPARAM(0)).unwrap();
        }
    }

    /// Another window that the program takes for the desktop, as after a restart of Explorer.
    pub fn new_desk(color: Rgb) -> TestWindow {
        let class = HSTRING::from(wallpaper_class());
        let class = PCWSTR(class.as_ptr());
        let (w, h) = screen();
        TestWindow::of_class(class, color, (0, 0, w, h), WS_POPUP, WINDOW_EX_STYLE(0))
    }

    /// Presses the hotkey, but only for this program.
    pub fn press_hotkey(&self) {
        unsafe {
            let main = GetWindowThreadProcessId(self.stage, None);
            PostThreadMessageW(main, WM_HOTKEY, WPARAM(1), LPARAM(0)).unwrap();
        }
    }

    /// Waits until the program would show both windows, or neither. It notes when it would have
    /// done what, and the order has to be right: the bare wallpaper hides every window.
    pub fn expect_shown(&self, shown: bool) {
        wait_for(|| {
            let (stage, wallpaper) = (note(self.stage), note(self.wallpaper));
            if (stage.1, wallpaper.1) != (shown, shown) {
                return Err(format!(
                    "stage {stage:?}, wallpaper {wallpaper:?}, not {shown}"
                ));
            }
            let first = if shown { stage } else { wallpaper };
            assert_eq!(first.0, stage.0.min(wallpaper.0), "in the wrong order");
            Ok(())
        });
    }

    pub fn is_shown(&self) -> bool {
        note(self.stage).1 || note(self.wallpaper).1
    }

    /// Everything it printed, once it has ended by itself.
    pub fn finish(mut self) -> (Option<i32>, String) {
        let status = wait_for(|| match self.child.try_wait().unwrap() {
            Some(status) => Ok(status),
            None => Err("the program is still running".into()),
        });
        let mut text = String::new();
        let (out, err) = (self.child.stdout.take(), self.child.stderr.take());
        out.unwrap().read_to_string(&mut text).unwrap();
        err.unwrap().read_to_string(&mut text).unwrap();
        (status.code(), text)
    }
}

/// Ends a program that may not have complained about anything.
pub fn says_nothing(program: Program) {
    program.quit();
    let said = program.finish().1;
    assert_eq!(said.lines().count(), 1, "{said}");
}

impl Drop for Program {
    fn drop(&mut self) {
        let ended = self.child.try_wait().unwrap_or(None);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking()
            && let Some(mut complaints) = self.child.stderr.take()
        {
            let mut text = String::new();
            let _ = complaints.read_to_string(&mut text);
            match ended {
                Some(status) => println!("the program had ended by itself: {status}"),
                None => println!("the program was still running"),
            }
            println!("the program said: {text}");
        }
    }
}

/// Which step of the program last switched this window, and whether on.
fn note(hwnd: HWND) -> (isize, bool) {
    let note = unsafe { GetPropW(hwnd, w!("RedrawnShown")) }.0 as isize;
    (note / 2, note % 2 == 1)
}

pub fn screen() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

pub fn top_level() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut list = vec![];
    unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)).unwrap() };
    list
}

/// The same in their real order.
pub fn chain() -> Vec<HWND> {
    let mut list = vec![];
    let mut next = unsafe { GetTopWindow(None) };
    while let Ok(hwnd) = next
        && list.len() < 5000
    {
        list.push(hwnd);
        next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    }
    list
}

/// On the user's screen, or one of the windows that stand for them here.
pub fn is_seen(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) }.as_bool()
        && (!is_cloaked(hwnd) || pid_of(hwnd) == std::process::id())
}

/// How many frames of a screen with 60 Hz take as long as these.
pub fn at_60_hz(frames: usize) -> f32 {
    frames as f32 * 60.0 / refresh_rate() as f32
}

/// How many frames DWM draws in a second. The mode of the screen may say something else, above all that of a virtual one.
pub fn refresh_rate() -> i32 {
    let mut timing = DWM_TIMING_INFO {
        cbSize: size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing).unwrap() };
    let rate = timing.rateRefresh;
    (rate.uiNumerator as f32 / rate.uiDenominator as f32).round() as i32
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

pub fn is_topmost(hwnd: HWND) -> bool {
    ex_style(hwnd).contains(WS_EX_TOPMOST)
}

pub fn ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32)
}

pub fn place_of(hwnd: HWND) -> Place {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).unwrap() };
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn windows_of(pid: u32) -> Vec<HWND> {
    let mut list = top_level();
    list.retain(|&h| pid_of(h) == pid);
    list
}

fn class_name(hwnd: HWND) -> String {
    let mut name = [0; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..n as usize])
}

pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let to = &raw mut cloaked as *mut c_void;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, to, 4) }.is_ok() && cloaked != 0
}

/// Rows of BGRA pixels with premultiplied alpha.
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

/// Looks at one window through Windows.Graphics.Capture.
pub struct Camera {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    last: Option<Picture>,
    /// When DWM drew the last picture.
    pub time: Duration,
}

impl Camera {
    /// Only ever the stage of a program that draws nothing but this process's windows.
    pub fn on(program: &Program) -> Self {
        Self::open(program.stage).unwrap()
    }

    pub fn on_wallpaper(program: &Program) -> Self {
        Self::open(program.wallpaper).unwrap()
    }

    /// One of this process's own cloaked windows.
    pub fn on_own(window: &TestWindow) -> Self {
        assert_eq!(pid_of(window.hwnd), std::process::id());
        assert!(is_cloaked(window.hwnd));
        Self::open(window.hwnd).unwrap()
    }

    fn open(hwnd: HWND) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.unwrap();
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
        let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, format, 2, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        session.SetIsBorderRequired(false)?;
        // In units of 100 ns. The 16 ms that Windows starts with leave out every other frame at 60 Hz.
        session.SetMinUpdateInterval(TimeSpan { Duration: 10_000 })?;
        session.StartCapture()?;
        Ok(Self {
            device,
            context: context.unwrap(),
            pool,
            session,
            last: None,
            time: Duration::ZERO,
        })
    }

    /// The newest picture. Frames arrive only when something changed.
    pub fn look(&mut self) -> Option<&Picture> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            newest = Some(frame);
        }
        if let Some(frame) = newest {
            self.take(&frame);
        }
        self.last.as_ref()
    }

    /// The next picture, if there is one, without leaving any out.
    pub fn next(&mut self) -> Option<&Picture> {
        let frame = self.pool.TryGetNextFrame().ok()?;
        self.take(&frame);
        self.last.as_ref()
    }

    fn take(&mut self, frame: &Direct3D11CaptureFrame) {
        self.last = Some(self.read(frame).unwrap());
        // In units of 100 ns.
        let time = frame.SystemRelativeTime().unwrap().Duration;
        self.time = Duration::from_nanos(time as u64 * 100);
    }

    fn read(&self, frame: &Direct3D11CaptureFrame) -> Result<Picture> {
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        unsafe {
            let texture: ID3D11Texture2D = access.GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            let desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                MiscFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..desc
            };
            let mut copy = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let copy = copy.unwrap();
            self.context.CopyResource(&copy, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (width, height) = (desc.Width as usize, desc.Height as usize);
            let mut pixels = Vec::with_capacity(width * height);
            for y in 0..height {
                let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                pixels.extend_from_slice(std::slice::from_raw_parts(row.cast(), width));
            }
            self.context.Unmap(&copy, 0);
            Ok(Picture {
                width,
                height,
                pixels,
            })
        }
    }

    /// Every frame from now on that differs from the one before it, with its time in seconds.
    pub fn film(&mut self, time: Duration) -> Vec<(f32, Picture)> {
        self.film_while(time, |_| ())
    }

    /// The same, and tells `change` all the while how long it has done so.
    pub fn film_while(
        &mut self,
        time: Duration,
        mut change: impl FnMut(Duration),
    ) -> Vec<(f32, Picture)> {
        self.look();
        let (start, first) = (Instant::now(), self.time);
        let mut film: Vec<(f32, Picture)> = vec![];
        while start.elapsed() < time {
            // One at a time: from a large screen they come nearly as fast as they can be read, and windows have to go on.
            let is_new = self.next().is_some();
            if is_new {
                let at = (self.time - first).as_secs_f32();
                film.extend(self.last.take().map(|seen| (at, seen)));
            }
            change(start.elapsed());
            pump(Duration::from_millis(!is_new as u64));
        }
        if let Some((_, seen)) = film.last() {
            self.last = Some(seen.clone());
        }
        film
    }

    /// Waits until the stage shows exactly these windows, given top to bottom, and nothing else.
    pub fn expect(&mut self, scene: &[(&TestWindow, Place)]) {
        let scene: Vec<_> = scene.iter().map(|&(w, at)| (w.color, at, 255)).collect();
        self.expect_colors(&scene);
    }

    /// The same with an opacity for each.
    pub fn expect_colors(&mut self, scene: &[(Rgb, Place, u8)]) {
        let mut ideal: Option<Picture> = None;
        wait_for(|| {
            let seen = self.look().ok_or("no picture arrived")?;
            let ideal = ideal.get_or_insert_with(|| paint(scene, seen.width, seen.height));
            difference(seen, ideal)
        });
        save(self.last.as_ref().unwrap());
    }
}

impl Drop for Camera {
    /// Closing a session sometimes never returns, above all while its window is being destroyed. So it is done later,
    /// and by a thread that nobody waits for.
    fn drop(&mut self) {
        let (session, pool) = (self.session.clone(), self.pool.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = (session.Close(), pool.Close());
        });
    }
}

impl Picture {
    /// The place of the only window of this colour, which has the border of the built-in look.
    /// None when the middle of it cannot be seen.
    pub fn place_of(&self, color: Rgb) -> Option<Place> {
        let is_it = |pixel: &[u8; 4]| {
            let near = |(a, b): (&u8, u8)| a.abs_diff(b) < 40;
            pixel.iter().zip([color.2, color.1, color.0]).all(near)
        };
        let all = |of: Vec<bool>| {
            let first = of.iter().position(|&is| is)?;
            let last = of.iter().rposition(|&is| is)?;
            (of[first..=last].iter().all(|&is| is)).then_some((first as i32, last as i32))
        };
        // Any row through it, and then the column in its middle.
        let any = self.pixels.iter().position(is_it)? / self.width + 20;
        let row = self.pixels.get(any * self.width..)?.get(..self.width)?;
        let (left, right) = all(row.iter().map(is_it).collect())?;
        let middle = self.pixels[(left + right) as usize / 2..].iter();
        let (top, bottom) = all(middle.step_by(self.width).map(is_it).collect())?;
        let wide = ideal::border_width();
        let [w, h] = [right - left, bottom - top].map(|length| length + 1 + 2 * wide);
        Some((left - wide, top - wide, w, h))
    }

    pub fn at(&self, x: i32, y: i32) -> Rgb {
        let [b, g, r, _] = self.pixels[y as usize * self.width + x as usize];
        (r, g, b)
    }
}

fn paint(scene: &[(Rgb, Place, u8)], width: usize, height: usize) -> Picture {
    let mut pixels = vec![NOTHING; width * height];
    for &(color, (x, y, w, h), alpha) in scene.iter().rev() {
        for py in y.max(0)..(y + h).min(height as i32) {
            for px in x.max(0)..(x + w).min(width as i32) {
                let outline = px == x || py == y || px == x + w - 1 || py == y + h - 1;
                let c = if outline { dark(color) } else { color };
                let pixel = &mut pixels[py as usize * width + px as usize];
                for (to, from) in pixel.iter_mut().zip([c.2, c.1, c.0, 255]) {
                    let (from, to_, a) = (from as u32, *to as u32, alpha as u32);
                    *to = ((from * a + to_ * (255 - a) + 127) / 255) as u8;
                }
            }
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

pub fn difference(seen: &Picture, ideal: &Picture) -> std::result::Result<(), String> {
    if (seen.width, seen.height) != (ideal.width, ideal.height) {
        return Err("the picture has another size".into());
    }
    if seen.pixels == ideal.pixels {
        return Ok(());
    }
    // Blending rounds a little differently.
    let differs = |a: &[u8; 4], b: &[u8; 4]| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 2);
    let mut wrong = 0;
    let mut first = String::new();
    for (i, (a, b)) in seen.pixels.iter().zip(&ideal.pixels).enumerate() {
        if differs(a, b) {
            if wrong == 0 {
                let (x, y) = (i % seen.width, i / seen.width);
                first = format!("the first at {x},{y}: BGRA {a:?} instead of {b:?}");
            }
            wrong += 1;
        }
    }
    if wrong == 0 {
        return Ok(());
    }
    Err(format!("{wrong} wrong pixels, {first}"))
}

/// With REDRAWN_PICTURES set to a folder, every checked picture is kept there as a BMP.
pub fn save(picture: &Picture) {
    let Some(folder) = std::env::var_os("REDRAWN_PICTURES") else {
        return;
    };
    let test = std::thread::current().name().unwrap_or("test").to_string();
    let path = (0..)
        .map(|n| std::path::Path::new(&folder).join(format!("{test}-{n}.bmp")))
        .find(|p| !p.exists())
        .unwrap();
    let bytes = picture.pixels.as_flattened();
    let mut out = b"BM".to_vec();
    out.extend((54 + bytes.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((picture.width as i32).to_le_bytes());
    out.extend((-(picture.height as i32)).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0; 24]);
    out.extend(bytes);
    std::fs::write(path, out).unwrap();
}
