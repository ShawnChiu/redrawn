//! Windows that do one thing over and over, for a person to see whether redrawn draws it right. Pick a scene in the
//! list while redrawn runs. This program knows nothing of redrawn and judges nothing.
#![windows_subsystem = "windows"]

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// None when another scene has been picked, or the program is to end.
type Scene = fn() -> Option<()>;

const SCENES: [(&str, &str, Scene); 16] = [
    (
        "Open and close",
        "The window comes and goes smoothly. Nothing of it stays behind, and it never flashes.",
        open_and_close,
    ),
    (
        "Hide and show",
        "As when it is closed and opened, although it is only hidden.",
        hide_and_show,
    ),
    (
        "Minimise and restore",
        "It goes away and comes back with all of its contents. No empty or old picture on the way.",
        minimise_and_restore,
    ),
    (
        "Maximise and restore",
        "It fills the screen above the taskbar, without a line or a gap at the edges, and comes back.",
        maximise_and_restore,
    ),
    (
        "Move in one jump",
        "It glides from one place to the other. Shadow and border stay with it.",
        jump,
    ),
    (
        "Move in small steps",
        "It follows as closely as without redrawn. Shadow and border never lag behind.",
        steps,
    ),
    (
        "Larger and smaller",
        "The size changes smoothly. All four edge lines end up in place, and the number is sharp.",
        resize,
    ),
    (
        "Nudge by one pixel",
        "The colour changes at once. The old one does not stay for a while, and nothing jumps.",
        nudge,
    ),
    (
        "Second jump on the way",
        "It turns towards the third place from where it is seen, without going back first.",
        second_jump,
    ),
    (
        "Contents that come late",
        "The window is empty for 50 ms after each change. The empty window should hardly be seen.",
        late,
    ),
    (
        "Size that never stops changing",
        "The window grows and shrinks all the time. Lines and border stay together, and it does not flicker.",
        never_stops,
    ),
    (
        "Change of focus",
        "The focus goes to and fro. Border, shadow and colour change over softly, only on these two.",
        focus,
    ),
    (
        "Light and dark",
        "A light and a dark window at rest. Round corners, a clean border and an even shadow.",
        light_and_dark,
    ),
    (
        "Small window",
        "Small windows have whole corners and a shadow that fits them.",
        small,
    ),
    (
        "One over another",
        "Over hard stripes. The upper shadow lies on the lower window, and nothing shines through wrongly.",
        over,
    ),
    (
        "Partly transparent",
        "The stripes show through the upper window, blurred if redrawn has glass for it.",
        transparent,
    ),
];

const LIGHT: u32 = rgb(244, 244, 240);
const DARK: u32 = rgb(36, 38, 44);
const BLUE: u32 = rgb(40, 80, 190);
const GREEN: u32 = rgb(40, 140, 80);
/// Added to a colour: nothing is painted in it yet, or it has hard stripes instead of a grid.
const LATE: u32 = 1 << 24;
const STRIPES: u32 = 1 << 25;

static CHANGED: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
static CONTROL: AtomicIsize = AtomicIsize::new(0);
static LIST: AtomicIsize = AtomicIsize::new(0);
static TEXT: AtomicIsize = AtomicIsize::new(0);

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from_le_bytes([r, g, b, 0])
}

fn handle(of: &AtomicIsize) -> HWND {
    HWND(of.load(Relaxed) as _)
}

/// Pixels for a length at 100 %.
fn px(length: i32) -> i32 {
    length * unsafe { GetDpiForWindow(handle(&CONTROL)) } as i32 / 96
}

fn work_area() -> RECT {
    let mut area = RECT::default();
    let to = Some(&raw mut area as _);
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, to, flags) };
    area
}

/// Handles messages until there are none. False once the program is to end.
fn pump() -> bool {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        if message.message == WM_QUIT {
            QUIT.store(true, Relaxed);
        }
        unsafe { DispatchMessageW(&message) };
    }
    !QUIT.load(Relaxed)
}

fn rest(milliseconds: u64) -> Option<()> {
    let end = Instant::now() + Duration::from_millis(milliseconds);
    loop {
        if !pump() || CHANGED.load(Relaxed) {
            return None;
        }
        if Instant::now() >= end {
            return Some(());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// One of the windows of a scene. Places are in pixels at 100 %, from the right of the control window on.
struct Window(HWND);

impl Window {
    fn new(colour: u32, x: i32, y: i32, w: i32, h: i32) -> Self {
        // A tool window is left alone by window managers that arrange windows.
        Self::with(WS_EX_TOOLWINDOW, colour, (x, y, w, h))
    }

    fn with(ex: WINDOW_EX_STYLE, colour: u32, at: (i32, i32, i32, i32)) -> Self {
        unsafe {
            let (class, name, style) = (w!("RedrawnScene"), w!("scene"), WS_OVERLAPPEDWINDOW);
            let hwnd = CreateWindowExW(ex, class, name, style, 0, 0, 0, 0, None, None, None, None);
            let window = Self(hwnd.unwrap());
            let dark = BOOL::from(colour & 0xffffff == DARK);
            let which = DWMWA_USE_IMMERSIVE_DARK_MODE;
            let _ = DwmSetWindowAttribute(window.0, which, &raw const dark as _, 4);
            let corners = DWMWCP_ROUND;
            let which = DWMWA_WINDOW_CORNER_PREFERENCE;
            let _ = DwmSetWindowAttribute(window.0, which, &raw const corners as _, 4);
            SetWindowLongPtrW(window.0, GWLP_USERDATA, colour as isize);
            window.place(at.0, at.1, at.2, at.3);
            window.show(SW_SHOWNOACTIVATE);
            window
        }
    }

    fn place(&self, x: i32, y: i32, w: i32, h: i32) {
        let area = work_area();
        let (x, y) = (area.left + px(380 + x), area.top + px(20 + y));
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(self.0, None, x, y, px(w), px(h), flags);
            let _ = UpdateWindow(self.0);
        }
    }

    fn show(&self, how: SHOW_WINDOW_CMD) {
        unsafe {
            let _ = ShowWindow(self.0, how);
            let _ = UpdateWindow(self.0);
        }
    }

    fn colour(&self) -> u32 {
        unsafe { GetWindowLongPtrW(self.0, GWLP_USERDATA) as u32 }
    }

    fn paint(&self, colour: u32) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, colour as isize);
            let _ = InvalidateRect(Some(self.0), None, false);
            let _ = UpdateWindow(self.0);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn open_and_close() -> Option<()> {
    loop {
        rest(1000)?;
        let _window = Window::new(LIGHT, 80, 60, 520, 360);
        rest(1500)?;
    }
}

fn hide_and_show() -> Option<()> {
    let window = Window::new(LIGHT, 80, 60, 520, 360);
    loop {
        rest(1200)?;
        window.show(SW_HIDE);
        rest(1200)?;
        window.show(SW_SHOWNA);
    }
}

fn minimise_and_restore() -> Option<()> {
    // With a button on the taskbar, to have somewhere to go.
    let window = Window::with(WS_EX_APPWINDOW, LIGHT, (80, 60, 520, 360));
    loop {
        rest(1200)?;
        window.show(SW_SHOWMINNOACTIVE);
        rest(1200)?;
        window.show(SW_SHOWNOACTIVATE);
    }
}

fn maximise_and_restore() -> Option<()> {
    let window = Window::new(LIGHT, 80, 60, 520, 360);
    loop {
        rest(1500)?;
        window.show(SW_SHOWMAXIMIZED);
        // The list goes above it, or nobody could pick another scene. Placed below a list that is topmost, the window would
        // become so, too, and redrawn leaves those alone.
        let (list, flags) = (handle(&CONTROL), SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let _ = unsafe { SetWindowPos(list, Some(HWND_TOP), 0, 0, 0, 0, flags) };
        rest(2000)?;
        window.show(SW_SHOWNOACTIVATE);
    }
}

fn jump() -> Option<()> {
    let window = Window::new(LIGHT, 20, 20, 360, 260);
    loop {
        rest(1200)?;
        window.place(480, 280, 360, 260);
        rest(1200)?;
        window.place(20, 20, 360, 260);
    }
}

fn steps() -> Option<()> {
    let window = Window::new(LIGHT, 20, 100, 360, 260);
    let (mut from, mut to) = (20, 500);
    loop {
        rest(1000)?;
        for step in 1..=30 {
            // Fast at first and slow in the end.
            let left = (1.0 - step as f32 / 30.0).powi(3);
            window.place(to + ((from - to) as f32 * left) as i32, 100, 360, 260);
            rest(14)?;
        }
        (from, to) = (to, from);
    }
}

fn resize() -> Option<()> {
    let window = Window::new(LIGHT, 40, 40, 420, 300);
    loop {
        for (w, h) in [(760, 520), (420, 300), (260, 200), (420, 300)] {
            rest(1200)?;
            window.place(40, 40, w, h);
        }
    }
}

fn nudge() -> Option<()> {
    let window = Window::new(BLUE, 80, 60, 600, 400);
    let mut colours = [GREEN, BLUE].into_iter().cycle();
    loop {
        rest(1200)?;
        window.paint(colours.next()?);
        window.place(80, 60, 599, 400);
        rest(10)?;
        window.place(80, 60, 600, 400);
    }
}

fn second_jump() -> Option<()> {
    let window = Window::new(LIGHT, 20, 20, 300, 220);
    loop {
        rest(1200)?;
        window.place(540, 20, 300, 220);
        rest(90)?;
        window.place(280, 340, 360, 260);
        rest(1200)?;
        window.place(20, 20, 300, 220);
    }
}

fn late() -> Option<()> {
    let window = Window::new(LIGHT, 40, 40, 420, 300);
    loop {
        for (w, h) in [(780, 540), (420, 300)] {
            rest(1200)?;
            window.paint(window.colour() | LATE);
            window.place(40, 40, w, h);
            rest(50)?;
            window.paint(window.colour() & !LATE);
        }
    }
}

fn never_stops() -> Option<()> {
    let window = Window::new(LIGHT, 40, 40, 420, 300);
    let start = Instant::now();
    loop {
        let part = (start.elapsed().as_secs_f32() * 2.0).sin() * 0.5 + 0.5;
        let [w, h] = [(360.0, 420.0), (260.0, 260.0)].map(|(least, more)| least + more * part);
        window.place(40, 40, w as i32, h as i32);
        rest(14)?;
    }
}

fn focus() -> Option<()> {
    let windows = [
        Window::new(LIGHT, 20, 80, 400, 320),
        Window::new(DARK, 450, 80, 400, 320),
    ];
    for window in windows.iter().cycle() {
        // Only from one of our own, never from a program that the person has turned to.
        if is_ours(unsafe { GetForegroundWindow() }) {
            let _ = unsafe { SetForegroundWindow(window.0) };
        }
        rest(1500)?;
    }
    Some(())
}

fn is_ours(hwnd: HWND) -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
    process == unsafe { GetCurrentProcessId() }
}

fn light_and_dark() -> Option<()> {
    let _light = Window::new(LIGHT, 20, 60, 400, 320);
    let _dark = Window::new(DARK, 460, 60, 400, 320);
    loop {
        rest(1000)?;
    }
}

fn small() -> Option<()> {
    let _light = Window::new(LIGHT, 60, 60, 220, 140);
    let _dark = Window::new(DARK, 320, 60, 160, 110);
    let _tiny = Window::new(BLUE, 520, 60, 120, 80);
    loop {
        rest(1000)?;
    }
}

fn over() -> Option<()> {
    let _lower = Window::new(LIGHT | STRIPES, 40, 40, 600, 440);
    let _dark = Window::new(DARK, 120, 140, 340, 260);
    let _light = Window::new(LIGHT, 400, 260, 340, 260);
    loop {
        rest(1000)?;
    }
}

fn transparent() -> Option<()> {
    let _lower = Window::new(LIGHT | STRIPES, 40, 40, 600, 440);
    let upper = Window::with(WS_EX_TOOLWINDOW | WS_EX_LAYERED, BLUE, (240, 180, 520, 360));
    let _ = unsafe { SetLayeredWindowAttributes(upper.0, COLORREF(0), 180, LWA_ALPHA) };
    upper.paint(BLUE);
    loop {
        rest(1000)?;
    }
}

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(scene_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("RedrawnScene"),
            ..Default::default()
        };
        RegisterClassW(&class);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as _),
            lpszClassName: w!("RedrawnScenes"),
            ..class
        });
        control()?;
    }
    while pump() {
        let chosen = unsafe { SendMessageW(handle(&LIST), LB_GETCURSEL, None, None).0 };
        let (_, what, scene) = SCENES[chosen.max(0) as usize];
        CHANGED.store(false, Relaxed);
        let what = HSTRING::from(what);
        let _ = unsafe { SetWindowTextW(handle(&TEXT), &what) };
        scene();
    }
    Ok(())
}

fn control() -> Result<()> {
    unsafe {
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let (class, name) = (w!("RedrawnScenes"), w!("redrawn scenes"));
        let ex = WINDOW_EX_STYLE(0);
        let window = CreateWindowExW(ex, class, name, style, 0, 0, 0, 0, None, None, None, None)?;
        CONTROL.store(window.0 as isize, Relaxed);
        let area = work_area();
        let (x, y) = (area.left + px(10), area.top + px(20));
        SetWindowPos(window, None, x, y, px(340), px(520), SWP_NOZORDER)?;
        let font = font(px(15));
        let child = |class, style: i32, y, h| -> Result<HWND> {
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32);
            let (x, y, w, h) = (px(8), px(y), px(308), px(h));
            let parent = Some(window);
            let child =
                CreateWindowExW(ex, class, None, style, x, y, w, h, parent, None, None, None)?;
            let font = Some(WPARAM(font.0 as usize));
            SendMessageW(child, WM_SETFONT, font, None);
            Ok(child)
        };
        let list = child(w!("LISTBOX"), LBS_NOTIFY | WS_BORDER.0 as i32, 8, 370)?;
        let text = child(w!("STATIC"), 0, 390, 80)?;
        LIST.store(list.0 as isize, Relaxed);
        TEXT.store(text.0 as isize, Relaxed);
        for (name, ..) in SCENES {
            let name = HSTRING::from(name);
            let name = Some(LPARAM(name.as_ptr() as isize));
            SendMessageW(list, LB_ADDSTRING, None, name);
        }
        SendMessageW(list, LB_SETCURSEL, Some(WPARAM(0)), None);
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = SetFocus(Some(list));
    }
    Ok(())
}

fn font(height: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

extern "system" fn control_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if (w.0 >> 16) as u32 == LBN_SELCHANGE => CHANGED.store(true, Relaxed),
        WM_SETFOCUS => _ = unsafe { SetFocus(Some(handle(&LIST))) },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(0)
}

extern "system" fn scene_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return LRESULT(1),
        // The scene says when they go.
        WM_CLOSE => {}
        // A window with the focus passes the arrow keys on, so that they still pick scenes.
        WM_KEYDOWN => unsafe {
            let _ = SetForegroundWindow(handle(&CONTROL));
            let _ = PostMessageW(Some(handle(&LIST)), message, w, l);
        },
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(0)
}

fn fill(dc: HDC, colour: u32, (left, top, right, bottom): (i32, i32, i32, i32)) {
    let area = RECT {
        left,
        top,
        right,
        bottom,
    };
    unsafe {
        let brush = CreateSolidBrush(COLORREF(colour));
        FillRect(dc, &area, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// All at once, so that nothing flickers that redrawn would be blamed for.
fn paint(hwnd: HWND) {
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let screen = BeginPaint(hwnd, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(hwnd, &mut area);
        let (w, h) = (area.right.max(1), area.bottom.max(1));
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let before = SelectObject(dc, bitmap.into());
        contents(dc, GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32, (w, h));
        let _ = BitBlt(screen, 0, 0, w, h, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        let _ = EndPaint(hwnd, &paint);
    }
}

fn contents(dc: HDC, colour: u32, (w, h): (i32, i32)) {
    let back = colour & 0xffffff;
    fill(dc, back, (0, 0, w, h));
    if colour & LATE != 0 {
        return;
    }
    let [r, g, b, _] = back.to_le_bytes();
    let is_light = r as u32 + g as u32 + b as u32 > 380;
    let ink = if is_light { DARK } else { LIGHT };
    let faint = rgb(r ^ 40, g ^ 40, b ^ 40);
    let step = px(40);
    if colour & STRIPES != 0 {
        for x in (0..w).step_by(step as usize) {
            fill(dc, rgb(0, 0, 0), (x, 0, x + step / 2, h));
        }
    } else {
        for x in (step..w).step_by(step as usize) {
            fill(dc, faint, (x, 0, x + 1, h));
        }
        for y in (step..h).step_by(step as usize) {
            fill(dc, faint, (0, y, w, y + 1));
        }
    }
    let edge = rgb(230, 30, 160);
    let wide = px(2);
    for side in [
        (0, 0, w, wide),
        (0, h - wide, w, h),
        (0, 0, wide, h),
        (w - wide, 0, w, h),
    ] {
        fill(dc, edge, side);
    }
    let size: Vec<u16> = format!("{w} x {h}").encode_utf16().collect();
    let row: Vec<u16> = "Sphinx of black quartz, judge my vow. 0123456789"
        .encode_utf16()
        .collect();
    unsafe {
        SetTextColor(dc, COLORREF(ink));
        SetBkColor(dc, COLORREF(back));
        let small = font(px(14));
        let before = SelectObject(dc, small.into());
        if colour & STRIPES == 0 {
            for y in (px(12)..h - px(20)).step_by(px(22) as usize) {
                let _ = TextOutW(dc, px(12), y, &row);
            }
        }
        let large = font(px(30).min(h / 2));
        SelectObject(dc, large.into());
        let mut at = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let mut size = size;
        DrawTextW(
            dc,
            &mut size,
            &mut at,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, before);
        for font in [small, large] {
            let _ = DeleteObject(font.into());
        }
    }
}
