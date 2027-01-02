//! What is on the desktop right now. Only reads, never changes anything.
use crate::act::Doing;
use crate::cover::Covered;
use crate::look::{Act, Far, LOOK, Look, Numbers, State, Style, ZOOM};
use crate::overlay::size;
use crate::settings::Choice;
use crate::shadow::{DwmShadow, Kind};
use redrawn_config::mixture::Mixture;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// A window as it has to be drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub hwnd: HWND,
    /// Tells a new window from a closed one whose handle it got.
    pub thread: u32,
    /// The whole window in screen pixels, with its invisible borders. DWM's picture starts here.
    pub rect: RECT,
    /// The part of it that looks like the window.
    pub frame: RECT,
    /// Of the real frame, and so of its picture.
    pub size: (i32, i32),
    pub alpha: u8,
    /// The shadow that is ours to draw. None leaves DWM's picture of the window as it is.
    pub shadow: Option<Kind>,
    /// Of a window that is to have a look of our own.
    pub look: Option<State>,
    /// Has a look, or would have one if it were not maximized, and so glides from place to place, if that is wanted.
    pub moves: bool,
    /// Of every window with such a look.
    pub state: Option<State>,
    /// The number of what came out of its shader, which is shown instead of DWM's picture. 0 if there is nothing.
    pub output: u32,
    /// Gone from the desktop. Only a picture that was kept of it is still to be seen, closing.
    pub kept: bool,
    /// Opens or closes, so that all of it is seen smaller. If not, its size changes where `frame` has another one.
    pub zooms: bool,
    /// Whether there is a file of the user's that can draw it while it does each of `Act`.
    pub files: [bool; 4],
    /// What such a file is to draw now, instead of all that but for the place.
    pub doing: Option<Doing>,
    /// What is seen over it of its contents from before its size changed.
    pub covered: Option<Covered>,
    /// Only pretends to have this size. Its program knows nothing of it, and paints nothing new for that.
    pub pretends: bool,
}

/// One that shows a part of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// Stays the same when its place or size changes.
    pub name: [u16; 32],
    pub place: RECT,
}

/// Fails when there is none, as can be for a moment while they change.
pub fn monitors() -> Result<Vec<Monitor>> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // One that has just gone is left out.
        if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) }.as_bool() {
            let list = unsafe { &mut *(list.0 as *mut Vec<Monitor>) };
            list.push(Monitor {
                name: info.szDevice,
                place: info.monitorInfo.rcMonitor,
            });
        }
        TRUE
    }
    let mut list: Vec<Monitor> = vec![];
    let to = LPARAM(&raw mut list as isize);
    unsafe { EnumDisplayMonitors(None, None, Some(each), to) }.ok()?;
    if list.is_empty() {
        return Err(Error::new(E_FAIL, "there is no monitor"));
    }
    Ok(list)
}

/// The desktop's own window, which shows the wallpaper. Gone while Explorer restarts.
pub fn progman() -> Option<HWND> {
    let found = find("Progman")?;
    unsafe { IsWindowVisible(found) }.as_bool().then_some(found)
}

fn find(class: &str) -> Option<HWND> {
    unsafe { FindWindowW(&HSTRING::from(class), None) }.ok()
}

/// The window of the compositor, to notice when that has restarted. Nothing says so by itself,
/// and what we have drawn is lost then.
pub struct Dwm {
    window: HWND,
    process: u32,
}

impl Dwm {
    pub fn find() -> Option<Self> {
        let window = find("Dwm")?;
        let process = process(window);
        Some(Self { window, process })
    }

    pub fn restarted(&mut self) -> bool {
        if process(self.window) == self.process {
            return false;
        }
        match Self::find() {
            Some(new) if new.process == self.process => *self = new,
            _ => return true,
        }
        false
    }
}

/// All top-level windows, top to bottom.
pub fn top_level(ours: &[HWND]) -> Vec<HWND> {
    for _ in 0..3 {
        if let Some(list) = chain()
            && ours.iter().all(|h| list.contains(h))
        {
            return list;
        }
    }
    enumerated()
}

/// Follows the real order from window to window. It can change on the way: then the walk ends
/// early or comes by the same window twice, and has no result.
fn chain() -> Option<Vec<HWND>> {
    let mut list = Vec::with_capacity(512);
    let mut seen = HashSet::new();
    let mut next = unsafe { GetTopWindow(None) }.ok()?;
    loop {
        if !seen.insert(next.0) {
            return None;
        }
        list.push(next);
        // The end and a window that has just closed look the same but for the error.
        unsafe { SetLastError(ERROR_SUCCESS) };
        match unsafe { GetWindow(next, GW_HWNDNEXT) } {
            Ok(hwnd) => next = hwnd,
            Err(e) if e.code() == ERROR_INVALID_WINDOW_HANDLE.to_hresult() => return None,
            Err(_) => return Some(list),
        }
    }
}

/// Always complete, but windows that belong to an input method come last, whatever their place.
fn enumerated() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut list = Vec::with_capacity(512);
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

pub fn ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32)
}

pub fn process(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

pub fn thread(hwnd: HWND) -> u32 {
    unsafe { GetWindowThreadProcessId(hwnd, None) }
}

pub fn is_topmost(hwnd: HWND) -> bool {
    ex_style(hwnd).contains(WS_EX_TOPMOST)
}

pub fn rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(rect)
}

pub fn frame(hwnd: HWND) -> Option<RECT> {
    dwm_attribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS)
}

fn dwm_attribute<T: Default>(hwnd: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    let size = size_of::<T>() as u32;
    unsafe { DwmGetWindowAttribute(hwnd, which, &raw mut value as *mut c_void, size) }.ok()?;
    Some(value)
}

/// The windows to draw, top to bottom, from those in `below`. Some may be off the screen. `front` is the one with the
/// focus, once for all of them, so that no two can be active. `look` says how a program window is to look, if not as DWM
/// draws it. It is told whether that is dark and whether it is active.
pub fn to_draw(
    below: &[HWND],
    progman: HWND,
    front: HWND,
    look: impl Fn(HWND, bool, bool) -> Option<Arc<Choice>>,
) -> Vec<Window> {
    let mut list = vec![];
    for &hwnd in below {
        // "Show desktop" raises it, and it covers whatever is below it.
        if hwnd == progman {
            break;
        }
        list.extend(visible(hwnd, &look, front));
    }
    list
}

/// Has a place on the desktop, even if it is cloaked.
pub fn is_there(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

/// Has it still a place, and is it not another one that has got its handle?
pub fn is_the_same(hwnd: HWND, thread: u32) -> bool {
    is_there(hwnd) && self::thread(hwnd) == thread
}

/// Is it there for the user to see?
pub fn is_showing(hwnd: HWND) -> bool {
    is_there(hwnd) && dwm_attribute(hwnd, DWMWA_CLOAKED).is_some_and(counts)
}

/// `DWMWA_CLOAKED` says who hides a window: the program itself, the shell, or its owner.
pub fn counts(cloaked: u32) -> bool {
    cloaked == 0
}

/// Does it matter on this monitor whether it lies above the stage or below?
pub fn matters(hwnd: HWND, monitor: &RECT) -> bool {
    is_showing(hwnd) && frame(hwnd).is_some_and(|f| is_seen(constant_alpha(hwnd), &f, monitor))
}

/// Is there anything to see on the monitor of one that is showing? Not if it is empty, or on another monitor or none.
fn is_seen(alpha: u8, frame: &RECT, monitor: &RECT) -> bool {
    alpha != 0 && overlap(frame, monitor)
}

fn visible(
    hwnd: HWND,
    look: impl Fn(HWND, bool, bool) -> Option<Arc<Choice>>,
    front: HWND,
) -> Option<Window> {
    if !is_showing(hwnd) {
        return None;
    }
    let (rect, frame) = rect_and_frame(hwnd)?;
    if is_parked(&rect) {
        return None;
    }
    let state = state(hwnd, look, front);
    let look = state.clone();
    let look = look.filter(|_| !unsafe { IsZoomed(hwnd) }.as_bool());
    let shadow = match &look {
        Some(state) => own_shadow(state),
        None => shadow(hwnd).map(Kind::Dwm),
    };
    let alpha = constant_alpha(hwnd);
    if alpha == 0 {
        return None;
    }
    Some(Window {
        hwnd,
        thread: thread(hwnd),
        rect,
        frame,
        size: size(&frame),
        alpha,
        shadow,
        look,
        moves: state
            .as_ref()
            .is_some_and(|state| state.choice.look.moves()),
        state,
        output: 0,
        kept: false,
        zooms: false,
        files: [false; 4],
        doing: None,
        covered: None,
        pretends: false,
    })
}

/// Its program does not want anybody to have pictures of it. A capture of it is empty.
pub fn is_secret(hwnd: HWND) -> bool {
    let mut affinity = 0;
    let known = unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) };
    known.is_ok() && affinity != WDA_NONE.0
}

/// The window that has the contents of this one. Store apps are in a frame that belongs to Windows; the window in it is
/// the app's own.
pub fn contents(hwnd: HWND) -> HWND {
    let class = w!("Windows.UI.Core.CoreWindow");
    unsafe { FindWindowExW(Some(hwnd), None, class, None) }.unwrap_or(hwnd)
}

/// The file name of the program that a window is of, in small letters.
pub fn program(hwnd: HWND) -> Option<String> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process(hwnd)).ok()?;
        let process = Owned::new(process);
        let path = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, path, &mut length).ok()?;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    Some(path.rsplit('\\').next()?.to_lowercase())
}

/// Of a window, as Windows knows it: nobody has to wait for its program.
pub fn title(hwnd: HWND) -> String {
    let mut title = [0; 1024];
    let length = unsafe { InternalGetWindowText(hwnd, &mut title) };
    String::from_utf16_lossy(&title[..length.max(0) as usize])
}

impl Window {
    /// The look that the settings make of it, even while it has none.
    pub fn chosen(&self) -> &Look {
        self.state
            .as_ref()
            .map_or(&LOOK, |state| &state.choice.look)
    }

    /// Is it to be seen closing when it goes?
    pub fn closes(&self) -> bool {
        self.moves && self.chosen().close.time() > 0.0
    }

    /// Without a look of ours, is it cut to its frame? What DWM has outside that would show while it glides. This goes by the
    /// settings alone, or a window would look different when nothing `moves` for another reason.
    pub fn is_cut(&self) -> bool {
        let state = self.state.as_ref();
        state.is_some_and(|state| state.choice.look.moves())
    }

    /// Its handle can come again, but not with the same thread.
    pub fn id(&self) -> (isize, u32) {
        (self.hwnd.0 as isize, self.thread)
    }

    /// What becomes of its colours with these numbers.
    pub fn colours(&self, numbers: &Numbers) -> Mixture {
        match &self.look {
            Some(_) => numbers.colours(),
            // Of a maximized one, only what a file could do as well.
            None => numbers.shader,
        }
    }

    /// What is seen of it now.
    pub fn wear(&mut self, numbers: Numbers) {
        let both = [self.look.as_mut(), self.state.as_mut()];
        both.into_iter()
            .flatten()
            .for_each(|state| state.numbers = numbers.clone());
        if let Some(state) = &self.look {
            self.shadow = own_shadow(state);
        }
    }

    pub fn has_file(&self, act: Act) -> bool {
        self.files[act as usize]
    }

    /// What it is like when it begins to open, or has closed. Without the file that is to draw that, it is as if nobody had
    /// asked for one.
    pub fn far(&self, act: Act) -> Far {
        let look = self.chosen();
        let far = if act == Act::Close {
            look.closing
        } else {
            look.opening
        };
        match look.change(act).style {
            Style::Own(_) if !self.has_file(act) => ZOOM,
            _ => far,
        }
    }

    /// Keeps DWM's picture of it from being larger than at another place. Where it was, in width or in
    /// height, a window that is not gliding goes back there in that direction. True when it was.
    pub fn limit(&mut self, (rect, frame): (RECT, RECT), glides: bool) -> bool {
        let (now, other) = (self.size, size(&frame));
        self.size = (now.0.min(other.0), now.1.min(other.1));
        if now.0 > other.0 && !glides {
            (self.rect.left, self.rect.right) = (rect.left, rect.right);
            (self.frame.left, self.frame.right) = (frame.left, frame.right);
        }
        if now.1 > other.1 && !glides {
            (self.rect.top, self.rect.bottom) = (rect.top, rect.bottom);
            (self.frame.top, self.frame.bottom) = (frame.top, frame.bottom);
        }
        now != self.size
    }

    /// Shows a picture of another size, from before or after a change of the window. If it is not gliding, its frame
    /// is as large as that. `rests` tells whether the right and the lower side stay where they are then, and not those
    /// across from them.
    pub fn fit(&mut self, picture: (i32, i32), glides: bool, rests: (bool, bool)) {
        self.size = picture;
        if glides {
            return;
        }
        let (w, h) = size(&self.frame);
        let (x, y) = (picture.0 - w, picture.1 - h);
        let (rect, frame) = (&mut self.rect, &mut self.frame);
        if rests.0 {
            (rect.left, frame.left) = (rect.left - x, frame.left - x);
        } else {
            (rect.right, frame.right) = (rect.right + x, frame.right + x);
        }
        if rests.1 {
            (rect.top, frame.top) = (rect.top - y, frame.top - y);
        } else {
            (rect.bottom, frame.bottom) = (rect.bottom + y, frame.bottom + y);
        }
    }

    /// One just off the screen can throw its shadow into it, and a file may draw one that moves at either end of its way.
    pub fn is_on(&self, monitor: &RECT) -> bool {
        let reach = self.shadow.as_ref();
        let reach = reach.map_or(self.frame, |s| s.reach(self.frame));
        let ends = self
            .doing
            .map_or([reach; 2], |doing| [doing.from, doing.to]);
        [reach, ends[0], ends[1]]
            .iter()
            .any(|r| overlap(r, monitor))
    }
}

/// Window managers put the windows of other workspaces this far away, which is as good as hiding them.
fn is_parked(rect: &RECT) -> bool {
    [rect.left, rect.top]
        .iter()
        .any(|v| v.unsigned_abs() >= 30_000)
}

/// Both of the same moment, although the window may be moving: the picture is cut by the
/// difference between them.
pub fn rect_and_frame(hwnd: HWND) -> Option<(RECT, RECT)> {
    let mut now = rect(hwnd)?;
    let mut frame = now;
    for _ in 0..5 {
        frame = self::frame(hwnd)?;
        let before = std::mem::replace(&mut now, rect(hwnd)?);
        if before == now {
            break;
        }
    }
    Some((now, frame))
}

/// The state of a program window. None for menus, input methods, the shell's helpers, and those that
/// have a shape of their own.
pub fn state(
    hwnd: HWND,
    look: impl Fn(HWND, bool, bool) -> Option<Arc<Choice>>,
    front: HWND,
) -> Option<State> {
    let info = info(hwnd)?;
    if !dwm_draws_frame(hwnd, info.dwStyle) {
        return None;
    }
    let dark = is_dark(hwnd);
    let active = is_active(hwnd, front, looks_active(&info), thread);
    let choice = look(hwnd, dark, active)?;
    Some(State {
        numbers: choice.numbers.clone(),
        choice,
        dark,
        active,
        dpi: dpi(hwnd)?,
        line: dwm_attribute(hwnd, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS).unwrap_or(0),
        round: round(
            dwm_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE),
            info.dwStyle,
            ex_style(hwnd),
            is_fixed(hwnd),
        ),
    })
}

/// How far from each corner DWM begins to cut a window round whose frame it draws, in DIPs. Windows 10 does not, and has no
/// `corner` to ask for. For some that it leaves square, see `cut`.
fn round(
    corner: Option<DWM_WINDOW_CORNER_PREFERENCE>,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    is_fixed: bool,
) -> f32 {
    match corner {
        None | Some(DWMWCP_DONOTROUND) => 0.0,
        _ if is_fixed => 0.0,
        Some(corner) if has_small_corners(corner, style, ex_style) => 4.0,
        _ => 8.0,
    }
}

/// What can be asked about the frame of a window and matters to DWM when it cuts the corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// How round the program wants them.
    pub corner: Option<i32>,
    /// As far as it is about the frame.
    pub style: u32,
    /// The window has taken all of the frame for its contents. If it has asked DWM to extend the frame into them, they are
    /// cut, and otherwise they are not.
    pub is_filled: bool,
}

impl Frame {
    pub fn of(hwnd: HWND) -> Option<Self> {
        let info = info(hwnd)?;
        Some(Self {
            corner: dwm_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE),
            style: (info.dwStyle & (WS_CAPTION | WS_THICKFRAME)).0,
            is_filled: info.rcClient == info.rcWindow,
        })
    }
}

/// Left to itself, DWM gives them to tool windows with a system menu.
fn has_small_corners(
    corner: DWM_WINDOW_CORNER_PREFERENCE,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
) -> bool {
    corner == DWMWCP_ROUNDSMALL
        || corner == DWMWCP_DEFAULT
            && ex_style.contains(WS_EX_TOOLWINDOW)
            && style.contains(WS_CAPTION | WS_SYSMENU)
}

/// Maximized windows have square corners and no shadow. Snapped ones are taken to be the same.
pub fn is_fixed(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() || IsWindowArranged(hwnd).as_bool() }
}

/// Does a window count as active, and can its title bar be right if it says so? One that is slow to hear that it has lost the
/// focus still looks active, but only those of one thread can do so together. During a change there is no window in `front`
/// for a moment.
fn is_active(hwnd: HWND, front: HWND, looks_active: bool, thread: impl Fn(HWND) -> u32) -> bool {
    let goes_with = || front.is_invalid() || thread(hwnd) == thread(front);
    hwnd == front || looks_active && goes_with()
}

/// That of a window with a look.
fn own_shadow(state: &State) -> Option<Kind> {
    (state.numbers.shadow > 0.0).then(|| Kind::Look(state.clone()))
}

/// Which shadow DWM gives a window. None when it has none, and also when it is not certain that it
/// has one: a shadow that is not on the real screen must never be added.
fn shadow(hwnd: HWND) -> Option<DwmShadow> {
    // Windows 10 does not know this attribute, and its shadows are other ones.
    let corner: DWM_WINDOW_CORNER_PREFERENCE = dwm_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE)?;
    if is_fixed(hwnd) || !shadows_wanted() {
        return None;
    }
    let info = info(hwnd)?;
    let style = info.dwStyle;
    // Asking for round corners brings a shadow to any window. Without that, only the windows
    // whose frame DWM draws have one. One that has taken all of its frame for itself has a shadow
    // only if it has asked DWM to extend the frame into it, which cannot be seen from outside.
    let asks = corner == DWMWCP_ROUND || corner == DWMWCP_ROUNDSMALL;
    if !asks && (info.rcClient == info.rcWindow || !dwm_draws_frame(hwnd, style)) {
        return None;
    }
    let small = has_small_corners(corner, style, ex_style(hwnd));
    Some(DwmShadow {
        dark: !small && is_dark(hwnd),
        active: !small && looks_active(&info),
        small,
        dpi: dpi(hwnd)?,
    })
}

fn info(hwnd: HWND) -> Option<WINDOWINFO> {
    let mut info = WINDOWINFO {
        cbSize: size_of::<WINDOWINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowInfo(hwnd, &mut info) }.ok()?;
    Some(info)
}

/// Whether the frame looks active, which is what DWM goes by.
fn looks_active(info: &WINDOWINFO) -> bool {
    info.dwWindowStatus == WS_ACTIVECAPTION.0
}

fn is_dark(hwnd: HWND) -> bool {
    let dark = dwm_attribute::<BOOL>(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE);
    dark.is_some_and(|dark| dark.as_bool())
}

fn style(hwnd: HWND) -> WINDOW_STYLE {
    WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32)
}

fn has_frame(style: WINDOW_STYLE) -> bool {
    style.contains(WS_CAPTION) || style.contains(WS_THICKFRAME)
}

/// Not of windows with per-pixel alpha, whose attributes cannot be read.
pub fn has_known_alpha(hwnd: HWND) -> bool {
    !ex_style(hwnd).contains(WS_EX_LAYERED)
        || unsafe { GetLayeredWindowAttributes(hwnd, None, None, None) }.is_ok()
}

fn dwm_draws_frame(hwnd: HWND, style: WINDOW_STYLE) -> bool {
    has_frame(style) && is_rendered(hwnd) && has_known_alpha(hwnd)
}

fn is_rendered(hwnd: HWND) -> bool {
    // Off as well for a window with a region of its own.
    let rendered = dwm_attribute::<BOOL>(hwnd, DWMWA_NCRENDERING_ENABLED);
    rendered.is_some_and(|on| on.as_bool())
}

/// Has it a frame that looks as before there was DWM?
pub fn draws_its_own_frame(hwnd: HWND) -> bool {
    has_frame(style(hwnd)) && !is_rendered(hwnd)
}

/// The system setting "Show shadows under windows".
fn shadows_wanted() -> bool {
    let mut on = TRUE;
    let to = Some(&raw mut on as *mut c_void);
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let _ = unsafe { SystemParametersInfoW(SPI_GETDROPSHADOW, 0, to, flags) };
    on.as_bool()
}

/// The monitor that most of `place` is on, or else the nearest one.
pub fn monitor_of(place: &RECT) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromRect(place, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
    }
    Some(info.rcMonitor)
}

/// The one that a window is scaled by now.
fn dpi(hwnd: HWND) -> Option<u32> {
    let (mut x, mut y) = (0, 0);
    let (awareness, own) = unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y).ok()?;
        let context = GetWindowDpiAwarenessContext(hwnd);
        let awareness = GetAwarenessFromDpiAwarenessContext(context);
        (awareness, GetDpiForWindow(hwnd))
    };
    Some(dpi_of(awareness, own, x))
}

/// Windows stretches the picture of a window that does not follow the scale of its monitor, and what that window says
/// then is not how large it is seen.
fn dpi_of(awareness: DPI_AWARENESS, window: u32, monitor: u32) -> u32 {
    let follows = awareness == DPI_AWARENESS_PER_MONITOR_AWARE && window != 0;
    if follows { window } else { monitor }
}

pub fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left.max(b.left) < a.right.min(b.right) && a.top.max(b.top) < a.bottom.min(b.bottom)
}

fn constant_alpha(hwnd: HWND) -> u8 {
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    if ex_style(hwnd).contains(WS_EX_LAYERED) {
        // Fails for windows with per-pixel alpha, which the picture keeps.
        let _ =
            unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)) };
    }
    if flags.contains(LWA_ALPHA) {
        alpha
    } else {
        255
    }
}

/// Does a window cover the whole monitor, as games and full-screen videos do? That may be the one with the focus, or the
/// uppermost one there: a video plays on while the user works on another monitor.
pub fn full_screen(list: &[HWND], progman: HWND, monitor: &RECT) -> bool {
    let front = unsafe { GetForegroundWindow() };
    // What lies below the desktop is not to be seen.
    let above = list.iter().copied().take_while(|&h| h != progman);
    let seen = above.filter(|&h| is_showing(h) && constant_alpha(h) != 0);
    let upper = uppermost(seen, monitor, ex_style, frame);
    let mut both = std::iter::once(front).chain(upper);
    // The desktop itself, the task view and the like cover everything as well.
    both.any(|h| {
        process(h) != process(progman)
            && frame(h).is_some_and(|f| is_full_screen(&f, style(h), is_topmost(h), monitor))
    })
}

/// The first one of `list` with a part on the monitor, but for what programs lay over the whole desktop for themselves: hints,
/// frames around windows and the like.
fn uppermost(
    list: impl Iterator<Item = HWND>,
    monitor: &RECT,
    ex_style: impl Fn(HWND) -> WINDOW_EX_STYLE,
    frame: impl Fn(HWND) -> Option<RECT>,
) -> Option<HWND> {
    let aside = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
    let mut windows = list.filter(|&h| ex_style(h) & aside == WINDOW_EX_STYLE(0));
    windows.find(|&h| frame(h).is_some_and(|f| overlap(&f, monitor)))
}

/// A maximized window may cover everything too when the taskbar hides itself, but it still has a
/// frame to restore it to. Programs take that frame off when they go full screen. Topmost ones
/// are launchers and screenshot tools, and lie above the stage anyway.
fn is_full_screen(frame: &RECT, style: WINDOW_STYLE, topmost: bool, monitor: &RECT) -> bool {
    let covers = frame.left <= monitor.left
        && frame.top <= monitor.top
        && frame.right >= monitor.right
        && frame.bottom >= monitor.bottom;
    let usable = style.contains(WS_VISIBLE) && !style.contains(WS_MINIMIZE);
    covers && usable && !topmost && !(style.contains(WS_MAXIMIZE) && has_frame(style))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn decide(frame: (i32, i32, i32, i32), style: WINDOW_STYLE) -> bool {
        let (left, top, right, bottom) = frame;
        let frame = RECT {
            left,
            top,
            right,
            bottom,
        };
        is_full_screen(&frame, style | WS_VISIBLE, false, &MONITOR)
    }

    #[test]
    fn windows_are_as_round_as_dwm_makes_them() {
        let (frame, tool) = (WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW);
        let none = WINDOW_EX_STYLE::default();
        for (corner, style, ex_style, is_fixed, wanted) in [
            (Some(DWMWCP_DEFAULT), frame, none, false, 8.0),
            (Some(DWMWCP_DEFAULT), frame, tool, false, 4.0),
            (Some(DWMWCP_DEFAULT), WS_CAPTION, tool, false, 8.0),
            (Some(DWMWCP_ROUND), frame, tool, false, 8.0),
            (Some(DWMWCP_ROUNDSMALL), frame, none, false, 4.0),
            (Some(DWMWCP_DONOTROUND), frame, none, false, 0.0),
            (Some(DWMWCP_ROUND), frame, none, true, 0.0),
            (Some(DWMWCP_ROUNDSMALL), frame, tool, true, 0.0),
            (None, frame, none, false, 0.0),
        ] {
            let found = round(corner, style, ex_style, is_fixed);
            assert_eq!(
                found, wanted,
                "{corner:?}, {style:?}, {ex_style:?}, {is_fixed}"
            );
        }
    }

    #[test]
    fn only_what_is_seen_on_a_monitor_can_be_in_the_way_there() {
        let seen = |alpha, left, right| {
            let (top, bottom) = (100, 200);
            let frame = RECT {
                left,
                top,
                right,
                bottom,
            };
            is_seen(alpha, &frame, &MONITOR)
        };
        assert!(seen(255, 100, 200) && seen(1, 100, 200) && seen(255, -100, 1));
        assert!(!seen(0, 100, 200));
        // Empty, on the monitor beside it, and where window managers put what is to be hidden.
        assert!(!seen(255, 100, 100) && !seen(255, 1920, 3840) && !seen(255, -32000, -31000));
    }

    #[test]
    fn a_window_that_windows_stretches_has_the_scale_of_its_monitor() {
        let per_monitor = DPI_AWARENESS_PER_MONITOR_AWARE;
        assert_eq!(dpi_of(per_monitor, 144, 96), 144);
        assert_eq!(dpi_of(per_monitor, 0, 120), 120);
        // An unaware one says 96, and a system aware one what the primary monitor had.
        assert_eq!(dpi_of(DPI_AWARENESS_UNAWARE, 96, 192), 192);
        assert_eq!(dpi_of(DPI_AWARENESS_SYSTEM_AWARE, 144, 96), 96);
        assert_eq!(dpi_of(DPI_AWARENESS_INVALID, 144, 96), 96);
    }

    #[test]
    fn only_what_goes_with_the_window_in_front_is_active() {
        // The second one is of the same thread, and the third one of another.
        let [window, same, other] = [1, 2, 3].map(|h| HWND(h as _));
        let thread = |h: HWND| if h == other { 2 } else { 1 };
        let active = |front, looks| is_active(window, front, looks, thread);
        assert!(!active(other, true));
        assert!(active(same, true) && active(HWND::default(), true));
        for front in [other, same, HWND::default()] {
            assert!(!active(front, false));
        }
        assert!(active(window, false), "slow to hear that it has got it");
    }

    #[test]
    fn only_program_windows_have_a_frame() {
        assert!(has_frame(WS_POPUP | WS_CAPTION) && has_frame(WS_POPUP | WS_THICKFRAME));
        assert!(has_frame(WS_OVERLAPPEDWINDOW));
        // A menu has a line around it, which is a part of a title bar for Windows.
        assert!(!has_frame(WS_POPUP) && !has_frame(WS_POPUP | WS_BORDER));
    }

    #[test]
    fn a_window_that_somebody_hides_is_not_there() {
        // By the program itself, by the shell, as on another virtual desktop, or by its owner.
        for cloaked in [1, 2, 4, 3] {
            assert!(!counts(cloaked), "{cloaked}");
        }
        assert!(counts(0));
    }

    #[test]
    fn a_window_is_cut_to_its_frame_also_when_nothing_moves() {
        let mut window = Window {
            state: Some(crate::look::State::of(crate::look::LOOK.clone())),
            ..Default::default()
        };
        assert!(!window.moves && window.is_cut());
        window.state = None;
        assert!(!window.is_cut());
    }

    #[test]
    fn a_bare_window_over_everything_is_full_screen() {
        assert!(decide((0, 0, 1920, 1080), WS_POPUP));
        assert!(decide((-1, -1, 1921, 1081), WS_POPUP));
        // Some programs stay maximized and only drop their frame.
        assert!(decide((0, 0, 1920, 1080), WS_POPUP | WS_MAXIMIZE));
        // Others keep the frame and push it off the screen.
        assert!(decide((-8, -31, 1928, 1088), WS_OVERLAPPEDWINDOW));
    }

    #[test]
    fn every_monitor_has_an_uppermost_window() {
        let place = |left, right| RECT {
            left,
            right,
            ..MONITOR
        };
        let (left, right) = (place(-1920, 0), MONITOR);
        let none = WINDOW_EX_STYLE(0);
        let uppermost = |list: &[(WINDOW_EX_STYLE, RECT)], monitor| {
            let all = (0..list.len()).map(|i| HWND(i as _));
            let of = |h: HWND| list[h.0 as usize];
            uppermost(all, monitor, |h| of(h).0, |h| Some(of(h).1)).map(|h| h.0 as usize)
        };
        let list = [(none, place(100, 900)), (none, left), (none, right)];
        assert_eq!(uppermost(&list, &right), Some(0));
        assert_eq!(uppermost(&list, &left), Some(1));
        // One that is on both.
        let list = [(none, place(-10, 900)), (none, left)];
        assert_eq!(uppermost(&list, &left), Some(0));
        assert_eq!(uppermost(&list[1..], &right), None);
        // Something that is laid over all monitors.
        for aside in [
            WS_EX_TOPMOST,
            WS_EX_NOACTIVATE | WS_EX_LAYERED,
            WS_EX_TRANSPARENT | WS_EX_LAYERED,
            WS_EX_TOOLWINDOW,
        ] {
            let list = [(aside, place(-1920, 1920)), (WS_EX_APPWINDOW, left)];
            assert_eq!(uppermost(&list, &left), Some(1), "{aside:?}");
        }
    }

    #[test]
    fn a_maximized_window_is_not() {
        let whole = (0, 0, 1920, 1080);
        assert!(!decide(whole, WS_OVERLAPPEDWINDOW | WS_MAXIMIZE));
        assert!(!decide(whole, WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE));
        assert!(!decide(
            (0, 0, 1920, 1079),
            WS_OVERLAPPEDWINDOW | WS_MAXIMIZE
        ));
    }

    #[test]
    fn a_window_that_leaves_something_free_is_not() {
        assert!(!decide((0, 0, 1920, 1079), WS_POPUP));
        assert!(!decide((1, 0, 1920, 1080), WS_POPUP));
        assert!(!decide((8, 59, 1912, 1072), WS_OVERLAPPEDWINDOW));
        assert!(!decide((1920, 0, 3840, 1080), WS_POPUP));
    }

    #[test]
    fn a_minimized_window_is_not() {
        assert!(!decide((0, 0, 1920, 1080), WS_POPUP | WS_MINIMIZE));
    }

    #[test]
    fn a_topmost_window_is_not() {
        let style = WS_POPUP | WS_VISIBLE;
        assert!(is_full_screen(&MONITOR, style, false, &MONITOR));
        assert!(!is_full_screen(&MONITOR, style, true, &MONITOR));
    }

    #[test]
    fn the_chain_and_the_enumeration_know_the_same_windows() {
        // Other programs may open and close windows in between.
        let same = (0..20).any(|_| {
            let (chain, enumerated) = (chain(), enumerated());
            chain.is_some_and(|c| {
                c.len() >= enumerated.len() && enumerated.iter().all(|h| c.contains(h))
            })
        });
        assert!(same);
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
            let mut window = Window {
                rect,
                frame,
                size: crate::overlay::size(&frame),
                ..Default::default()
            };
            let mut gliding = window.clone();
            assert_eq!(
                window.limit(place(before), false),
                now != limited,
                "{now:?}"
            );
            assert_eq!((window.rect, window.frame), place(limited), "{now:?}");
            assert_eq!(window.size, crate::overlay::size(&window.frame), "{now:?}");
            // One that glides stays where it is, and only its picture is limited.
            gliding.limit(place(before), true);
            assert_eq!((gliding.rect, gliding.frame), place(now), "{now:?}");
            assert_eq!(gliding.size, window.size, "{now:?}");
        }
    }

    #[test]
    fn a_window_far_away_is_parked() {
        let at = |left, top| {
            is_parked(&RECT {
                left,
                top,
                right: left + 800,
                bottom: top + 600,
            })
        };
        // Where window managers put them, and where Windows puts minimized ones.
        assert!(at(-32768, -32768) && at(-32000, -32000));
        assert!(at(-30_000, 0) && at(0, 30_000) && at(32_000, 100));
        // Off the screen, on another one or beside the others in a long row.
        for (left, top) in [(0, 0), (-808, 0), (1920, 0), (-7680, -4320), (15_360, 0)] {
            assert!(!at(left, top), "{left},{top}");
        }
    }

    #[test]
    fn touching_is_not_overlapping() {
        let at = |left, right| RECT {
            left,
            right,
            ..MONITOR
        };
        assert!(overlap(&at(1919, 2000), &MONITOR));
        assert!(!overlap(&at(1920, 2000), &MONITOR));
        assert!(!overlap(&at(5, 5), &MONITOR));
    }
}
