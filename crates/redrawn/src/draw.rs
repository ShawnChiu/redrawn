//! Draws windows into the stage with DWM's live pictures of them.
use crate::act::{self, Acting, Doing, Scene, Suit, Worn};
use crate::args::Args;
use crate::capture::{Capture, EVERY_FRAME, Picture, Seen};
use crate::contents::{Contents, Lent};
use crate::desktop::{self, Window, overlap};
use crate::dress::{Dress, Dresser, Tint};
use crate::events::CHANGED;
use crate::files::{Files, Sheet, Tools, larger};
use crate::glass::{Front, Glass, Pane};
use crate::look::{Act, Look, State, Style};
use crate::overlay::size;
use crate::resize::{self, Resizing};
use crate::settings::Settings;
use crate::shader::{Output, Shaded, Shaders};
use crate::shadow::{self, Kind, Shadows, WindowShadow};
use crate::tree::{Outer, Tree};
use crate::turn::Turns;
use redrawn_config::mixture::Mixture;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::{Compositor, Visual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows::core::*;
use windows_numerics::Matrix3x2;

const MARK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};
const MARK_WIDTH: i32 = 3;
/// How old the picture of a window that closes or jumps to another size may be.
const PICTURES: Duration = Duration::from_millis(250);
/// How long something may shine through a window that was opaque until it is believed. The window may be about to go.
const SHINING: Duration = Duration::from_millis(100);
/// How long the old contents of a window stay as they are after its size has changed, in seconds. Somebody who animates that
/// has changed it again by then, and most programs have begun to paint.
const HOLD: f64 = 0.024;
/// How long they fade at least, as a part of the animation. Usually they are gone together with that.
const FADE: f64 = 0.4;
/// For which part of it they wait for the program to paint new ones if one cannot tell when it has.
const PATIENCE: f64 = 0.4;
/// How long they stay at most, in seconds, or a window that changes its size all the time would never be seen.
const LONGEST: f64 = 0.5;
/// How long a new window is held back at most until there is a picture of it for the file that draws it.
const COMING: Duration = Duration::from_millis(500);
/// How much of the old contents, from their right and their lower end, does not lie over the new ones of a window that
/// grows, in DIPs. There often is a border or a scroll bar, which would be seen in the middle of it.
const END: f32 = 20.0;
/// How far from each corner Windows begins to cut a window round, in DIPs.
const ROUND: f32 = 8.0;
/// How long one of DWM's pictures lasts after it was taken off the stage. It is still seen until that is committed and
/// the next frame begins, and would be empty.
const LEAVING: Duration = Duration::from_millis(500);
/// How long after a new one of them was put there it can be relied on, in seconds. When the computer is busy, there is
/// nothing to see of it for a quarter of a second at worst.
const LATE: f32 = 0.3;

/// dwmapi ordinal 147, `DwmpCreateSharedThumbnailVisual`.
pub type CreateVisual = unsafe extern "system" fn(
    HWND,
    HWND,
    u32,
    *const DWM_THUMBNAIL_PROPERTIES,
    *mut c_void,
    *mut *mut c_void,
    *mut isize,
) -> HRESULT;
/// Undocumented; without it, ordinal 147 refuses the properties.
const DWM_TNP_ENABLE3D: u32 = 0x4000000;

pub struct Painter {
    pub stage: HWND,
    device: ID3D11Device,
    dcomp: IDCompositionDesktopDevice,
    pub create_visual: Option<CreateVisual>,
    tree: Tree,
    /// The window that 147 could not draw, and 147 itself, for when that window is gone.
    refused: Option<(Window, CreateVisual)>,
    mark: Option<IDCompositionSurface>,
    shadows: Shadows,
    /// Without the InteropCompositor, windows that have no look stay as DWM pictures them.
    interop: bool,
    pub dresser: Dresser,
    /// None without the InteropCompositor, or when windows are to have no look.
    pub glass: Option<Glass>,
    /// Whether nothing is to be seen through windows, whatever they look like.
    opaque: bool,
    /// Whether any window may let something through. If not, there need be no wallpaper on the stage.
    see_through: bool,
    /// Whether windows are seen closing, for which a picture of each has to be at hand.
    closing: bool,
    /// Without ordinal 147, all windows go through one.
    pub shaders: Shaders,
    resizers: Files,
    actors: Files,
    /// New windows that wait for a first picture, each since then.
    coming: Vec<(Window, Capture, Instant)>,
    /// Windows are opaque as long as there is none.
    pub wallpaper: Option<Behind>,
    /// The last try to draw it failed, which is said only once.
    no_wallpaper: bool,
    /// Top to bottom.
    pub drawn: Vec<Drawn>,
    /// Those that cannot be drawn, to say so only once.
    failed: HashSet<isize>,
}

pub struct Drawn {
    window: Window,
    /// None with a shader, and while a public thumbnail is still to be registered.
    picture: Option<Thumbnail>,
    /// What is on the stage. Holds `around`, and that `visual`, in which all the rest is but for what a file draws.
    outer: Outer,
    around: IDCompositionVisual3,
    visual: IDCompositionVisual3,
    /// The picture in it. One of our own around DWM's, to be stretched. None with a public thumbnail, which lies above
    /// everything that is a visual.
    content: Option<IDCompositionVisual>,
    /// Of `content`, while the window has no look.
    pub tint: Tint,
    /// Around that which is live in it, to be cut.
    live: Option<IDCompositionVisual>,
    /// What is in that instead of DWM's picture, for a window with a shader.
    output: Option<Through>,
    /// The look of a program window. Holds the picture then.
    pub dress: Option<Dress>,
    /// Shows what is in that.
    front: Option<Front>,
    pane: Option<Pane>,
    shadow: Option<WindowShadow>,
    edges: Vec<IDCompositionVisual2>,
    /// For the moment when the window goes or jumps to another size.
    capture: Option<Capture>,
    /// Its newest picture, below DWM's. That is cut a frame before we hear of it when the window becomes smaller, and some
    /// programs take their contents away before they hide the window. Once it has gone, in the place of DWM's.
    below: Option<Below>,
    /// The size of what is shown of it since then.
    kept: Option<(i32, i32)>,
    /// What it looked like before it jumped to another size or lost its shader, over what it looks like now.
    old: Option<Old>,
    /// While a file draws it, that is seen instead of all this.
    acting: Option<Acting>,
}

/// Where the picture of a window comes from.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Shader,
    /// Ordinal 147.
    Dwm,
    /// A public thumbnail.
    Public,
}

impl Drawn {
    fn way(&self) -> Way {
        match (&self.content, &self.output) {
            (None, _) => Way::Public,
            (_, Some(_)) => Way::Shader,
            _ => Way::Dwm,
        }
    }

    /// How wide the border around its picture is, in which DWM's own line is hidden.
    fn border(&self) -> f32 {
        let state = self.window.look.as_ref().filter(|_| self.dress.is_some());
        state.map_or(0.0, |state| state.border())
    }

    /// Whether its contents keep their size on the way to another one.
    fn crops(&self) -> bool {
        let Window { kept, zooms, .. } = self.window;
        !kept && !zooms && !self.window.chosen().stretch
    }

    /// How much of its contents is seen where its frame is as large as `shown`. If that is not the same, they are stretched:
    /// without it, there would be nothing where a window is seen larger than it ever was.
    fn part(&self, shown: (i32, i32)) -> (i32, i32) {
        let real = self.kept.unwrap_or(self.window.size);
        if !self.crops() {
            return real;
        }
        let old = self.old.as_ref();
        if old.is_some_and(|old| old.own.is_some()) {
            return shown; // It is drawn for that size.
        }
        // DWM's picture of it grows a little later.
        let most = old.map_or(real, |old| larger(real, old.reach()));
        (shown.0.min(most.0), shown.1.min(most.1))
    }
}

/// What came out of a shader.
struct Through {
    visual: IDCompositionVisual2,
    chain: IDXGISwapChain1,
    /// See `Output`.
    coloured: bool,
    /// The same for the files that draw the window.
    lent: Option<Arc<Lent>>,
}

/// Only what is solid of it can be seen, and that is not seen while there is DWM's picture above it.
struct Below {
    visual: IDCompositionVisual3,
    surface: IDCompositionSurface,
    /// The same for a file that draws how the window closes.
    sheet: Option<Sheet>,
    seen: Seen,
    opaque: bool,
    at: Instant,
}

struct Old {
    /// What lies over the live picture and what lies below it, from the upper left corner of the frame on.
    over: IDCompositionVisual2,
    below: IDCompositionVisual2,
    /// What is in each piece of them.
    content: IUnknown,
    /// Makes that out of the old and the new contents, if the user has a file for it.
    own: Option<Resizing>,
    pieces: Vec<(Part, IDCompositionVisual3)>,
    seen: Seen,
    /// Where nothing shines through.
    solid: Option<D2D_RECT_F>,
    /// How wide the edges are that may not be seen in the middle of the window, for they were below the border.
    border: f32,
    begin: f64,
    /// When the window got another size since then.
    resized: f64,
    /// How much of them was seen when they were last held.
    most: f32,
    /// When there were new contents for that.
    painted: Option<f64>,
    /// The size that it has got, and since when.
    to: (i32, i32),
    since: Instant,
    /// Has there been nothing in the window at that size?
    emptied: bool,
    /// Are they the same, because the window only pretends to change? Then there is no waiting for new ones.
    same: bool,
    /// Was that never more than a nudge? Then it takes less time.
    nudged: bool,
    /// If not, it goes all at once after `LATE`.
    fades: bool,
    /// Draws into them until then, if they are not old at all.
    _live: Option<Arc<Shaded>>,
}

impl Old {
    /// How much of the frame there are contents for, with the new ones that there will be.
    fn reach(&self) -> (i32, i32) {
        larger(self.seen.size, self.to)
    }

    fn opacity(&self, now: f64, look: &Look) -> f32 {
        if !self.fades {
            let time = (now - self.begin) as f32;
            return if time < LATE { 1.0 } else { 0.0 };
        }
        let (begin, time) = (self.end(look), self.time(look));
        let end = (self.resized + time).max(begin + FADE * time);
        let part = (now - begin) / (end - begin);
        self.most * (1.0 - look.resize.curve.faded(part as f32))
    }

    /// When they begin to fade.
    fn end(&self, look: &Look) -> f64 {
        self.painted.unwrap_or(self.latest(look))
    }

    /// When nobody waits for new ones any longer: the window has got there.
    fn latest(&self, look: &Look) -> f64 {
        let part = if self.seen.can_tell() { 1.0 } else { PATIENCE };
        (self.resized + part * self.time(look)).min(self.begin + LONGEST)
    }

    /// Takes note of whether there are new ones. If the window is empty again after that, what is left of these waits.
    fn wait(&mut self, is_painted: bool, now: f64, look: &Look) {
        let waits = now >= self.resized + HOLD && now < self.latest(look);
        if waits && is_painted != self.painted.is_some() {
            self.most = self.opacity(now, look);
            self.painted = is_painted.then_some(now);
        }
    }

    /// How long all of that takes.
    fn time(&self, look: &Look) -> f64 {
        look.resize.time() as f64 * if self.nudged { 0.4 } else { 1.0 }
    }
}

/// A part of the old contents, and how it lies in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    /// None for all of them.
    of: Option<D2D_RECT_F>,
    scale: (f32, f32),
    at: (f32, f32),
    /// Below the live picture, for as long as there is nothing in that.
    below: bool,
    /// There are new contents in its place.
    fades: bool,
    /// Not stretched, but for the last pixel.
    exact: bool,
}

/// Along one direction: from where to where in the frame a part of the old contents is seen, which one, and whether there are
/// new ones below it.
#[derive(Debug, PartialEq)]
struct Span {
    to: (i32, i32),
    of: (i32, i32),
    fades: bool,
}

/// Lays old contents of the length `old` over new ones of the length `new`, neither of them stretched. From where the old ones
/// end, their last pixel goes on up to `far`. `cut` is where they are cut once more.
fn spans(old: i32, new: i32, far: i32, cut: i32) -> Vec<Span> {
    let (old, new) = (old.max(1), new.max(1));
    let mut ends = [cut, old, new, far];
    ends.sort_unstable();
    let mut begin = 0;
    let mut all = vec![];
    for end in ends {
        if end > begin {
            all.push(Span {
                to: (begin, end),
                of: if begin < old {
                    (begin, end)
                } else {
                    (old - 1, old)
                },
                fades: begin < new,
            });
            begin = end;
        }
    }
    all
}

/// The same in both directions. Once the new contents are painted, there are only old ones over them that belong there, and
/// below them only what they will hide. Until then, nothing is seen of the empty window. The last ones of the length `end`
/// do not belong there if the window grows.
fn cropped(
    old: (i32, i32),
    new: (i32, i32),
    far: (i32, i32),
    solid: Option<D2D_RECT_F>,
    is_painted: bool,
    end: i32,
) -> Vec<Part> {
    let mut parts = vec![];
    let cut = |old: i32, new: i32| {
        if is_painted && new > old {
            old - end
        } else {
            old
        }
    };
    let cut = (cut(old.0, new.0), cut(old.1, new.1));
    for y in &spans(old.1, new.1, far.1, cut.1) {
        for x in &spans(old.0, new.0, far.0, cut.0) {
            let along = |s: &Span| {
                let scale = (s.to.1 - s.to.0) as f32 / (s.of.1 - s.of.0) as f32;
                (scale, s.to.0 as f32 - s.of.0 as f32 * scale)
            };
            let ((across, left), (down, top)) = (along(x), along(y));
            let is_over = x.to.0 < cut.0 && y.to.0 < cut.1;
            let fades = x.fades && y.fades;
            let part = Part {
                of: Some(D2D_RECT_F {
                    left: x.of.0 as f32,
                    top: y.of.0 as f32,
                    right: x.of.1 as f32,
                    bottom: y.of.1 as f32,
                }),
                scale: (across, down),
                at: (left, top),
                below: fades && !is_over && is_painted,
                fades,
                exact: true,
            };
            parts.push(part);
            if fades && is_over {
                parts.extend(part.solid(solid));
            }
        }
    }
    parts
}

/// Windows cuts the corners of the new contents round and draws a `line` there. In the middle of a window that is still larger,
/// the old ones are seen in these places. What is as wide as the border at the right and at the bottom is hidden already.
/// `beyond` is how much further the window itself goes, less how far its own corners reach into it: no such place may lie
/// there if they are cut from each piece.
fn corners(
    old: (i32, i32),
    new: (i32, i32),
    beyond: (i32, i32),
    border: i32,
    (radius, line): (f32, f32),
) -> Vec<Part> {
    // How wide such a place is, so many rows from the end of the window, with the pixels that are only partly in it.
    let wide = |row: i32| {
        let (far, free) = (radius - row as f32 - 0.5, radius - line - 0.5);
        (radius - (free * free - far * far).max(0.0).sqrt()).ceil() as i32
    };
    let mut parts = vec![];
    for (is_right, is_below) in [(true, false), (true, true), (false, true)] {
        let is_free = is_right && beyond.0 >= 0 || is_below && beyond.1 >= 0;
        if !(is_free && (is_right && new.0 < old.0 || is_below && new.1 < old.1)) {
            continue;
        }
        let (first, rows) = (if is_below { border } else { 0 }, radius.ceil() as i32);
        // Two rows at once, for each piece takes its time.
        for row in (first..rows).step_by(2) {
            let next = (row + 2).min(rows);
            let (left, right) = match is_right {
                true => (new.0 - wide(row), new.0 - border),
                false => (0, wide(row)),
            };
            let (top, bottom) = match is_below {
                true => (new.1 - next, new.1 - row),
                false => (row, next),
            };
            parts.push(Part {
                of: Some(D2D_RECT_F {
                    left: left as f32,
                    top: top as f32,
                    right: right as f32,
                    bottom: bottom as f32,
                }),
                ..Part::WHOLE
            });
        }
    }
    parts
}

impl Part {
    /// All of it as it is.
    const WHOLE: Self = Self {
        of: None,
        scale: (1.0, 1.0),
        at: (0.0, 0.0),
        below: false,
        fades: false,
        exact: true,
    };

    /// What of it lies below the live picture, too.
    fn solid(self, solid: Option<D2D_RECT_F>) -> Option<Self> {
        let mut of = solid?;
        if let Some(own) = self.of {
            of = D2D_RECT_F {
                left: of.left.max(own.left),
                top: of.top.max(own.top),
                right: of.right.min(own.right),
                bottom: of.bottom.min(own.bottom),
            };
        }
        (of.left < of.right && of.top < of.bottom).then_some(Self {
            of: Some(of),
            below: true,
            ..self
        })
    }
}

/// Some window managers make a window a pixel smaller and larger again to have it painted. That may leave it empty for a
/// moment, but it should not be seen to stand still.
fn is_nudge((w, h): (i32, i32), (new_w, new_h): (i32, i32)) -> bool {
    (new_w - w).abs().max((new_h - h).abs()) <= 2
}

/// The wallpaper, below all windows, for what is blurred behind them.
pub struct Behind {
    progman: HWND,
    place: RECT,
    pub visual: IDCompositionVisual,
    /// None if it has been captured.
    _picture: Option<Thumbnail>,
    captured: Option<Output>,
}

impl Behind {
    /// Which captured picture it is, or else 0.
    fn number(&self) -> u32 {
        self.captured.as_ref().map_or(0, |o| o.number)
    }
}

/// Unregisters itself.
pub struct Thumbnail {
    pub id: isize,
    /// How long it lasts then.
    pub lasts: Duration,
}

impl Thumbnail {
    /// No part of what is committed, so it has to go at once.
    fn public(id: isize) -> Self {
        let lasts = Duration::ZERO;
        Self { id, lasts }
    }
}

impl Drop for Thumbnail {
    /// On a thread of its own: DWM can take a second for one when it is busy, and with a few of
    /// them the watchdog would end the program.
    fn drop(&mut self) {
        let (id, lasts) = (self.id, self.lasts);
        std::thread::spawn(move || {
            std::thread::sleep(lasts);
            // Fails when the window has closed: DWM has given it up by itself then.
            let _ = unsafe { DwmUnregisterThumbnail(id) };
        });
    }
}

impl Painter {
    pub fn new(stage: HWND, args: &Args, settings: &Settings) -> Result<Self> {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.unwrap();
            // Captures use it on threads of their own.
            let shared: ID3D11Multithread = device.GetImmediateContext()?.cast()?;
            let _ = shared.SetMultithreadProtected(true);
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let drawing = d2d.CreateDevice(&device.cast::<IDXGIDevice>()?)?;

            let mut interop = Err(Error::empty());
            if !args.no_interop {
                interop = dispatcher_queue().and_then(|_| interop_compositor(&drawing));
                if let Err(e) = &interop {
                    eprintln!("no InteropCompositor, using DirectComposition: {e}");
                }
            }
            let dcomp = match interop {
                Ok(device) => device,
                Err(_) => DCompositionCreateDevice3(&drawing)?,
            };
            let create_visual = if args.no_147 { None } else { ordinal_147() };
            if create_visual.is_none() && !args.no_147 {
                eprintln!("no dwmapi ordinal 147, using captured pictures");
            }

            // Only the InteropCompositor's device is a `Compositor` as well.
            let compositor = dcomp.cast::<Compositor>().ok();
            let interop = compositor.is_some();
            let glass = compositor.filter(|_| !args.plain);
            let glass = glass.map(|c| Glass::new(c, device.clone()));
            let shadows = Shadows::new(dcomp.clone(), interop);
            let dresser = Dresser::new(dcomp.clone(), d2d);

            let target = dcomp.CreateTargetForHwnd(stage, true)?;
            let tree = Tree::new(&dcomp, target)?;
            let mark = args.mark.then(|| mark_surface(&dcomp)).transpose()?;
            dcomp.Commit()?;
            Ok(Self {
                stage,
                resizers: Files::new(&resize::SORT, &device, settings.resizers()),
                actors: Files::new(&act::SORT, &device, settings.actors()),
                coming: vec![],
                device,
                dcomp,
                create_visual,
                tree,
                refused: None,
                mark,
                glass,
                opaque: args.no_glass,
                see_through: settings.see_through() && !args.no_glass,
                closing: !args.no_motion,
                shaders: Shaders::new(settings.shaders(), settings.has_files()),
                wallpaper: None,
                no_wallpaper: false,
                shadows,
                interop,
                dresser,
                drawn: vec![],
                failed: HashSet::new(),
            })
        }
    }

    /// For as long as nobody sees the stage. Whatever costs time even then comes to an end.
    pub fn rest(&mut self) {
        self.shaders.end_all();
        self.coming.clear();
        for drawn in &mut self.drawn {
            let _ = unact(drawn).and_then(|_| uncover(drawn));
        }
    }

    /// For settings that have changed. What is on the stage stays until the next `draw`.
    pub fn renew_looks(&mut self, settings: &Settings) {
        self.see_through = settings.see_through() && !self.opaque;
        self.shaders.load(settings.shaders(), settings.has_files());
        self.resizers.load(settings.resizers());
        self.actors.load(settings.actors());
        self.shadows.forget();
        self.dresser.forget();
        if let Some(glass) = &mut self.glass {
            glass.forget();
        }
    }

    pub fn count(&self) -> usize {
        self.drawn.len()
    }

    /// Windows with something blurred behind them.
    #[cfg(all(test, feature = "visual"))]
    pub fn glazed(&self) -> usize {
        self.drawn.iter().filter(|d| d.pane.is_some()).count()
    }

    /// How often the wallpaper is blurred for those that show nothing else.
    #[cfg(all(test, feature = "visual"))]
    pub fn blurred(&self) -> usize {
        self.glass.as_ref().map_or(0, Glass::count)
    }

    /// Windows of which pictures are taken for the moment when they go.
    #[cfg(all(test, feature = "visual"))]
    pub fn captured(&self) -> usize {
        self.drawn.iter().filter(|d| d.capture.is_some()).count()
    }

    /// Fails when the graphics device is gone.
    pub fn check_device(&self) -> Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }
    }

    /// When DWM draws what is committed now, in seconds.
    pub fn next_frame(&self) -> f64 {
        let (mut now, mut a_second) = (0, 1);
        unsafe {
            // Neither ever fails.
            let _ = QueryPerformanceCounter(&mut now);
            let _ = QueryPerformanceFrequency(&mut a_second);
        }
        // It stands still while the display is off.
        let frames = unsafe { self.dcomp.GetFrameStatistics() };
        let next = frames.map_or(now, |f| f.nextEstimatedFrameTime.max(now));
        next as f64 / a_second as f64
    }

    /// Puts the wallpaper on the stage, if there is to be one. `desktop` is the place of its
    /// window, which covers all monitors.
    pub fn draw_wallpaper(&mut self, progman: HWND, desktop: &RECT, monitor: &RECT) -> Result<()> {
        if self.glass.is_none() {
            return Ok(());
        }
        if !self.see_through {
            // Not before nothing is seen of it any more.
            let is_seen = self.drawn.iter().any(|d| d.pane.is_some());
            return if is_seen {
                Ok(())
            } else {
                self.clear_wallpaper()
            };
        }
        let place = RECT {
            left: desktop.left - monitor.left,
            top: desktop.top - monitor.top,
            right: desktop.right - monitor.left,
            bottom: desktop.bottom - monitor.top,
        };
        let mut output = None;
        if self.create_visual.is_none() {
            output = self.shaders.wallpaper(progman).and_then(Shaded::output);
        }
        let number = output.as_ref().map_or(0, |o| o.number);
        let is_live = |w: &Behind| w.number() == number || w.number() == 0;
        let fits = |w: &Behind| w.progman == progman && w.place == place && is_live(w);
        if self.wallpaper.as_ref().is_some_and(fits) {
            return Ok(());
        }
        let output = output.filter(|o| o.size == size(&place));
        if self.create_visual.is_none() && output.is_none() {
            return self.clear_wallpaper(); // Until there is one that fits.
        }
        match self.lay_wallpaper(progman, place, output) {
            Ok(()) => self.no_wallpaper = false,
            Err(e) => {
                // Explorer's new window may be too new for 147, so every update tries again.
                self.clear_wallpaper()?;
                if !std::mem::replace(&mut self.no_wallpaper, true) {
                    crate::complain(&format!("cannot draw the wallpaper on the stage: {e}"));
                }
            }
        }
        Ok(())
    }

    fn lay_wallpaper(
        &mut self,
        progman: HWND,
        place: RECT,
        captured: Option<Output>,
    ) -> Result<()> {
        // A new picture for a new size too: it is rare, and the area may have to grow.
        let new = self.behind(progman, place, captured)?;
        unsafe {
            new.visual.SetOffsetX2(place.left as f32)?;
            new.visual.SetOffsetY2(place.top as f32)?;
            self.tree.floor.AddVisual(&new.visual, false, None)?;
        }
        // Kept until the new one is there, so that nothing flashes.
        let old = self.wallpaper.replace(new);
        let has_it = |d: &Drawn| d.pane.as_ref().is_some_and(Pane::has_wallpaper);
        if old.is_none() || self.drawn.iter().any(has_it) {
            self.forget_looks();
        }
        unsafe {
            if let Some(old) = &old {
                self.tree.floor.RemoveVisual(&old.visual)?;
            }
            self.dcomp.Commit()
        }
    }

    fn behind(&self, progman: HWND, place: RECT, captured: Option<Output>) -> Result<Behind> {
        let (picture, visual) = match &captured {
            Some(output) => (None, self.through(output.clone())?.visual.cast()?),
            None => {
                let (picture, visual) = self.picture(progman, area(&place))?;
                (Some(picture), visual)
            }
        };
        Ok(Behind {
            progman,
            place,
            visual,
            _picture: picture,
            captured,
        })
    }

    pub fn clear_wallpaper(&mut self) -> Result<()> {
        let Some(old) = self.wallpaper.take() else {
            return Ok(());
        };
        self.forget_looks();
        unsafe {
            self.tree.floor.RemoveVisual(&old.visual)?;
            self.dcomp.Commit()
        }
    }

    /// Has all windows arranged again, for what does not depend on them.
    fn forget_looks(&mut self) {
        for drawn in &mut self.drawn {
            drawn.window.look = None;
        }
    }

    /// Decides how each of `windows` is drawn, given top to bottom. Leaves out those that still have to wait for their
    /// first picture, and returns them.
    pub fn choose(
        &mut self,
        windows: &mut Vec<Window>,
        progman: HWND,
        monitor: &RECT,
        turns: &mut Turns,
    ) -> Vec<HWND> {
        let is_gone = |(refused, _): &mut (Window, _)| !windows.iter().any(|w| same(w, refused));
        if let Some((_, create)) = self.refused.take_if(is_gone) {
            self.create_visual = Some(create);
        }
        let without = self.create_visual.is_none();
        // Those that are DWM's pictures already stay so until then.
        let there = self.drawn.iter();
        let there = there.filter(|d| d.way() != Way::Shader && !d.window.kept);
        let there: Vec<Window> = there.map(|d| d.window.clone()).collect();
        let is_drawn = |window: &Window| there.iter().any(|t| same(t, window));
        let shaders = &mut self.shaders;
        let mut waiting = shaders.choose(windows, monitor, without, turns, is_drawn);
        if without {
            // A public thumbnail lies above all visuals, so what is above such a window has to be one, too.
            let mut public: Vec<RECT> = vec![];
            for window in windows.iter_mut().rev() {
                if window.output == 0 || public.iter().any(|below| overlap(below, &window.frame)) {
                    // It can neither be dressed nor fitted to a size.
                    (window.output, window.moves) = (0, false);
                    (window.look, window.shadow, window.state) = (None, None, None);
                    public.push(window.frame);
                }
            }
            if self.glass.is_some()
                && self.see_through
                && let Some(wallpaper) = self.shaders.wallpaper(progman)
                && wallpaper.output().is_none()
                && wallpaper.is_coming()
            {
                waiting.push(progman);
            }
        }
        waiting
    }

    /// Leaves out new windows that a file is to draw while they open, until there is a picture of them for it, and returns
    /// them.
    pub fn await_pictures(
        &mut self,
        windows: &mut Vec<Window>,
        is_new: impl Fn(HWND) -> bool,
    ) -> Vec<HWND> {
        let mut before = std::mem::take(&mut self.coming);
        let mut waiting = vec![];
        windows.retain(|window| {
            let is_drawn = || self.drawn.iter().any(|d| same(&d.window, window));
            if !self.closing
                || window.output != 0
                || !is_new(window.hwnd)
                || is_drawn()
                || !self.can_act(window, Act::Open)
            {
                return true;
            }
            let known = before.iter().position(|(w, ..)| same(w, window));
            let (_, capture, since) = match known {
                Some(at) => before.swap_remove(at),
                None => {
                    let tell = || CHANGED.set();
                    let new = Capture::new(&self.device, window.hwnd, EVERY_FRAME, true, tell);
                    (window.clone(), new, Instant::now())
                }
            };
            let is_hopeless = capture.has_failed() || since.elapsed() >= COMING;
            let waits = capture.newest().is_none() && !is_hopeless;
            if waits {
                waiting.push(window.hwnd);
            }
            self.coming.push((window.clone(), capture, since));
            !waits
        });
        waiting
    }

    /// Is there a file that is to draw a window while it does that, and can?
    fn can_act(&self, window: &Window, act: Act) -> bool {
        let change = window.chosen().change(act);
        let Style::Own(file) = &change.style else {
            return false;
        };
        let can = change.time() > 0.0 && window.moves && self.way(window) != Way::Public;
        can && self.actors.tools(file).is_some() && !desktop::is_secret(window.hwnd)
    }

    /// Takes note of what there are files for that can draw each window now.
    pub fn find_files(&self, windows: &mut [Window]) {
        for window in windows.iter_mut().filter(|w| w.moves) {
            let mut all = self.drawn.iter();
            let drawn = all.find(|d| same(&d.window, window));
            let acts = drawn.is_some_and(|d| d.acting.is_some());
            let last = drawn.and_then(|d| d.below.as_ref()?.sheet.as_ref());
            let shaded = match drawn {
                Some(drawn) => drawn.output.as_ref().and_then(|o| o.lent.as_ref()),
                None => self.shaders.output(window).and_then(|o| o.lent.as_ref()),
            };
            let has_last = acts || last.is_some() || shaded.is_some();
            let coming = self.coming.iter().find(|(w, ..)| same(w, window));
            let capture = drawn.map_or(coming.map(|(_, c, _)| c), |d| d.capture.as_ref());
            let has_picture = has_last || capture.is_some_and(|c| c.newest().is_some());
            // Until it closes, there will be one. One that comes from beyond the screen can be drawn as soon as there is.
            let will_have = has_last || !window.kept && window.output == 0;
            for (act, has_contents) in [
                (Act::Open, has_picture),
                (Act::Close, will_have),
                (Act::Move, has_picture || drawn.is_none()),
            ] {
                window.files[act as usize] = has_contents && self.can_act(window, act);
            }
        }
    }

    /// Makes the stage show `windows`, given top to bottom. Touches only what differs. False when
    /// one that is there to see cannot be drawn.
    pub fn draw(&mut self, windows: &[Window], monitor: &RECT) -> Result<bool> {
        let changed = self.lay_below();
        if self.drawn.iter().map(|d| &d.window).eq(windows) && !self.covers() {
            if changed {
                unsafe { self.dcomp.Commit()? };
            }
            return Ok(true);
        }
        let public = self.drawn.iter().filter(|d| d.content.is_none());
        let before: Vec<Window> = public.map(|d| d.window.clone()).collect();
        self.failed
            .retain(|&id| windows.iter().any(|w| w.hwnd.0 as isize == id));

        let (mut now, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.drawn)
            .into_iter()
            .partition(|d| windows.iter().any(|w| same(w, &d.window)));
        for drawn in &gone {
            self.tree.remove(&drawn.outer)?;
        }
        // From the top, because raising one window is the most common change of order: only
        // that one is then out of place.
        let mut complete = true;
        // Public ones stay until the new pictures are on the screen.
        let mut old = vec![];
        let mut at = 0;
        for window in windows {
            if let Some(further) = now[at..].iter().position(|d| same(&d.window, window)) {
                if further > 0 {
                    let moved = now.remove(at + further);
                    self.tree.remove(&moved.outer)?;
                    self.insert(&moved, now.get(at))?;
                    now.insert(at, moved);
                }
                let is_back = now[at].kept.is_some() && !window.kept;
                let is_other = is_back || !window.kept && now[at].way() != self.way(window);
                let done = now[at].window == *window && now[at].old.is_none()
                    || (!is_other && self.follow(&mut now[at], window, monitor).is_ok());
                if done {
                    at += 1;
                    continue;
                }
                // Its thumbnail no longer works, or the window is back, or it has or had a shader. A new
                // one may.
                self.tree.remove(&now[at].outer)?;
                old.push(now.remove(at));
            }
            if window.kept {
                continue; // There is nothing to make a new one of.
            }
            // Whoever draws it goes on with what he has until there are new pictures.
            let before = old.last_mut().filter(|o| same(&o.window, window));
            let acting = before.and_then(|before| {
                let acting = before.acting.take()?;
                let removed = unsafe { before.around.RemoveVisual(&acting.visual) };
                removed.is_ok().then_some(acting)
            });
            let mut new = self.create(window, monitor, acting);
            let public = new.is_err() && self.create_visual.is_some() && self.has_public(window);
            if public {
                // It may have been too new.
                new = self.create(window, monitor, None);
            }
            match new {
                Ok(mut new) => {
                    if let Some(before) = old.last_mut().filter(|o| same(&o.window, window)) {
                        let _ = self.bridge(&mut new, before);
                    }
                    self.insert(&new, now.get(at))?;
                    now.insert(at, new);
                    at += 1;
                }
                Err(e) if public => {
                    eprintln!("dwmapi ordinal 147 fails, using captured pictures: {e}");
                    CHANGED.set(); // Until there are some, public thumbnails.
                    self.refused = self
                        .create_visual
                        .take()
                        .map(|create| (window.clone(), create));
                    for drawn in &now {
                        self.tree.remove(&drawn.outer)?;
                    }
                    // `now` keeps the old pictures until the new ones are there.
                    return self.draw(windows, monitor);
                }
                // Of a window off the screen only the shadow is missed, which is no reason to
                // step aside.
                Err(e) => complete &= !(self.report(window, &e) && overlap(&window.frame, monitor)),
            }
        }
        complete &= self.restack(&mut now, &before, monitor);
        self.drawn = now;
        unsafe { self.dcomp.Commit()? };
        if old.iter().any(|d| d.content.is_none()) {
            unsafe { self.dcomp.WaitForCommitCompletion()? };
        }
        Ok(complete)
    }

    /// Takes windows off the stage and leaves all others as they are. One that is to be seen closing stays,
    /// as a picture.
    pub fn take_off(&mut self, is_gone: impl Fn(HWND) -> bool) -> Result<()> {
        let mut all = std::mem::take(&mut self.drawn);
        let mut done = Ok(());
        all.retain_mut(|drawn| {
            if drawn.window.kept || !is_gone(drawn.window.hwnd) {
                return true;
            }
            let closes = drawn.window.chosen().close.time() > 0.0;
            let closes = closes && self.closing && drawn.window.moves;
            let kept = if drawn.output.is_some() {
                let _ = uncover(drawn);
                self.shaders.end(&drawn.window);
                drawn.window.kept = true;
                drawn.kept = Some(drawn.window.size);
                closes
            } else {
                closes && self.keep(drawn).is_ok()
            };
            if !kept && let Err(e) = self.tree.remove(&drawn.outer) {
                done = Err(e);
            }
            // At once, for copying a picture for the next one takes its time.
            if let Err(e) = unsafe { self.dcomp.Commit() } {
                done = Err(e);
            }
            drawn.capture = None;
            kept
        });
        self.drawn = all;
        done
    }

    /// Covers the windows that jump to another size, if `can_cover` says that their pictures are good for that.
    pub fn cover_all(
        &mut self,
        windows: &[Window],
        can_cover: impl Fn(HWND) -> bool,
    ) -> Result<()> {
        let mut all = std::mem::take(&mut self.drawn);
        let done = all.iter_mut().try_for_each(|drawn| {
            let window = windows.iter().find(|w| same(w, &drawn.window));
            let window = window.filter(|w| can_cover(w.hwnd));
            window.map_or(Ok(()), |w| self.cover(drawn, w.size, w.pretends))
        });
        self.drawn = all;
        done
    }

    /// Lays the last picture of a window over it when it has jumped to another size. The new contents may be late, and are
    /// not for the size that is seen. If it only `pretends`, or did, just a file of the user's can make something of that.
    fn cover(&mut self, drawn: &mut Drawn, new: (i32, i32), pretends: bool) -> Result<()> {
        let (size, same) = (drawn.window.size, pretends || drawn.window.pretends);
        let is_covered = drawn.old.as_ref().is_some_and(|o| o.seen.size == size);
        if new == size || is_covered || !drawn.window.chosen().snapshot {
            return Ok(());
        }
        let (mut own, mut border) = (None, drawn.border());
        let (content, seen) = if let Some(output) = &drawn.output {
            // For the new size there will be another one. Nothing more is drawn into this one then.
            let last = contents(drawn).filter(|last| last.size() == size || same);
            own = last.and_then(|last| self.own(drawn, &last, new));
            let content = match &own {
                Some(own) => {
                    border = 0.0;
                    own.surface.cast()?
                }
                None if same => return Ok(()),
                None => output.chain.cast()?,
            };
            (content, Seen::of_size(size))
        } else {
            // If the newest one came after the jump, it has the new size, even if there are still the old contents in it.
            let newest = drawn.capture.as_ref().and_then(Capture::newest);
            if let Some(picture) = newest.filter(|p| p.size == size || same) {
                own = self.own(drawn, &Contents::Picture(picture.clone()), new);
                let content = match &own {
                    Some(own) => own.surface.cast(),
                    None if same => return Ok(()),
                    None => {
                        let new = self.copy(&picture, cut_off(drawn));
                        new.and_then(|new| new.cast())
                    }
                };
                let Ok(content) = content else {
                    return Ok(());
                };
                border = 0.0; // It has been filled in.
                (content, picture.seen())
            } else if same {
                return Ok(());
            } else if let Some(below) = take_below(drawn)? {
                (below.surface.cast()?, below.seen)
            } else {
                return Ok(());
            }
        };
        if self.lay(drawn, content, own, seen, border, new).is_ok() {
            if let Some(old) = &mut drawn.old {
                old.same = same;
            }
            // At once, for copying a picture for the next one takes its time.
            unsafe { self.dcomp.Commit()? };
        }
        Ok(())
    }

    /// None if the user has no file for that, or if it is no good.
    fn own(&self, drawn: &Drawn, last: &Contents, to: (i32, i32)) -> Option<Resizing> {
        let Style::Own(file) = &drawn.window.chosen().resize.style else {
            return None;
        };
        let tools = self.resizers.tools(file)?;
        Resizing::new(tools, &self.dcomp, last, to, cut_off(drawn)).ok()
    }

    /// Lays old contents over a window.
    fn lay(
        &mut self,
        drawn: &mut Drawn,
        content: IUnknown,
        own: Option<Resizing>,
        seen: Seen,
        border: f32,
        to: (i32, i32),
    ) -> Result<()> {
        uncover(drawn)?;
        let (Some(around), Some(live)) = (&drawn.content, &drawn.live) else {
            return Err(E_NOTIMPL.into());
        };
        let (over, below) = unsafe { (self.dcomp.CreateVisual()?, self.dcomp.CreateVisual()?) };
        unsafe {
            around.AddVisual(&over, true, live)?;
            around.AddVisual(&below, false, live)?;
        }
        if let Some(capture) = &drawn.capture {
            capture.set_every(EVERY_FRAME);
        }
        let now = self.next_frame();
        drawn.old = Some(Old {
            over,
            below,
            content,
            own,
            pieces: vec![],
            seen,
            solid: hidden(seen),
            border,
            begin: now,
            resized: now,
            most: 1.0,
            painted: None,
            to,
            since: Instant::now(),
            emptied: false,
            same: false,
            nudged: is_nudge(seen.size, to),
            fades: true,
            _live: None,
        });
        self.fit(drawn)
    }

    /// The sizes of the old contents that windows are covered by.
    #[cfg(all(test, feature = "visual"))]
    pub fn covering(&self) -> Vec<(i32, i32)> {
        let old = self.drawn.iter().filter_map(|d| d.old.as_ref());
        old.map(|o| o.seen.size).collect()
    }

    /// Leaves what is still seen of the old contents of windows that change their size again.
    pub fn hold(&mut self, now: f64, resized: impl Fn(HWND) -> Option<(i32, i32)>) {
        for drawn in &mut self.drawn {
            let (hwnd, look) = (drawn.window.hwnd, drawn.window.chosen());
            if let Some(old) = &mut drawn.old
                && now < old.begin + LONGEST
                && let Some(new) = resized(hwnd)
            {
                old.most = old.opacity(now, look);
                // A window that becomes smaller has been covered before, when it did.
                if old.to != new {
                    (old.since, old.emptied) = (Instant::now(), false);
                }
                (old.resized, old.painted, old.to) = (now, None, new);
                old.nudged &= is_nudge(old.seen.size, new);
                if old.own.as_mut().is_some_and(|own| own.go_to(new).is_err()) {
                    old.most = 0.0; // Nothing more is seen of it.
                }
            }
        }
    }

    /// Leaves the last picture of a window that was closing below DWM's until that is there, or what came out of a shader
    /// last over it.
    fn bridge(&mut self, new: &mut Drawn, before: &mut Drawn) -> Result<()> {
        if new.way() != Way::Dwm || desktop::is_secret(new.window.hwnd) {
            return Ok(());
        }
        if let Some(last) = take_below(before)? {
            let part = hidden(last.seen);
            let part = part.filter(|_| last.seen.size == new.window.size);
            return part.map_or(Ok(()), |part| self.put_below(new, last, part));
        }
        if let Some(output) = &before.output {
            let seen = Seen::of_size(before.window.size);
            let (content, border) = (output.chain.cast()?, new.border());
            self.lay(new, content, None, seen, border, new.window.size)?;
        }
        if let Some(old) = &mut new.old {
            old.fades = false;
            // Whoever types would see nothing of it otherwise.
            old._live = self.shaders.left(&new.window);
        }
        Ok(())
    }

    /// Is there a window that is covered by its old contents?
    pub fn covers(&self) -> bool {
        self.drawn.iter().any(|d| d.old.is_some())
    }

    /// Puts the last picture of a window in the place of DWM's.
    fn keep(&mut self, drawn: &mut Drawn) -> Result<()> {
        let newest = drawn.capture.as_ref().and_then(Capture::newest);
        // If something shines through a newer one, the contents were already gone.
        let is_last = |below: &Below| {
            let newer = newest.as_ref().filter(|p| p.at != below.at);
            newer.is_none_or(|p| !p.is_opaque())
        };
        let below = take_below(drawn)?.filter(is_last);
        let below = match (below, &newest) {
            (Some(below), _) => below,
            (None, Some(newest)) => self.below(newest, drawn)?,
            _ => return Err(E_NOTIMPL.into()),
        };
        let Some(content) = &drawn.content else {
            return Err(E_NOTIMPL.into());
        };
        begin_with_frame(&below.visual, &drawn.window)?;
        unsafe {
            content.RemoveAllVisuals()?;
            content.AddVisual(&below.visual, true, None)?;
        }
        drawn.old = None;
        drawn.window.kept = true;
        drawn.kept = Some(below.seen.size);
        drawn.below = Some(below);
        self.fit(drawn)
    }

    /// Sees to it that what lies below DWM's pictures is up to date. True if something has changed.
    fn lay_below(&mut self) -> bool {
        let mut all = std::mem::take(&mut self.drawn);
        let mut changed = false;
        // While there are old contents, there is a new picture in every frame, and most of it is hidden by them.
        let is_seen = |d: &&mut Drawn| d.old.is_none() && d.acting.is_none();
        for drawn in all.iter_mut().filter(is_seen) {
            let Some(picture) = drawn.capture.as_ref().and_then(Capture::newest) else {
                continue;
            };
            let closes = drawn.window.has_file(Act::Close);
            let is_known = |b: &Below| b.at == picture.at && (b.sheet.is_some() || !closes);
            if drawn.below.as_ref().is_some_and(is_known) {
                continue;
            }
            let fits = picture.size == drawn.window.size;
            let stays = fits && picture.is_opaque();
            let was_opaque = drawn.below.as_ref().is_some_and(|b| b.opaque);
            if was_opaque && !stays && picture.at.elapsed() <= SHINING {
                continue;
            }
            let part = hidden(picture.seen());
            changed |= match part.filter(|_| fits) {
                Some(part) => {
                    let new = self.below(&picture, drawn);
                    new.and_then(|new| self.put_below(drawn, new, part)).is_ok()
                }
                None => drawn.below.is_some() && take_below(drawn).is_ok(),
            };
        }
        self.drawn = all;
        changed
    }

    fn below(&self, picture: &Picture, drawn: &Drawn) -> Result<Below> {
        let surface = self.copy(picture, (0, 0))?;
        let mut sheet = None;
        if drawn.window.has_file(Act::Close) {
            let (new, frame) = (Sheet::new(&self.device, picture.size)?, cut_off(drawn));
            let context = unsafe { self.device.GetImmediateContext()? };
            picture.copy(&context, &new.texture, POINT::default(), frame)?;
            sheet = Some(new);
        }
        let visual = unsafe { self.dcomp.CreateVisual()? };
        unsafe { visual.SetContent(&surface)? };
        Ok(Below {
            visual: visual.cast()?,
            surface,
            sheet,
            seen: picture.seen(),
            opaque: picture.is_opaque(),
            at: picture.at,
        })
    }

    fn put_below(&self, drawn: &mut Drawn, new: Below, part: D2D_RECT_F) -> Result<()> {
        begin_with_frame(&new.visual, &drawn.window)?;
        self.cut_below(&new.visual, part, &drawn.window)?;
        if let Some(content) = &drawn.content {
            unsafe { content.AddVisual(&new.visual, true, None)? };
        }
        take_below(drawn)?;
        drawn.below = Some(new);
        Ok(())
    }

    /// Lets only this part of what lies below DWM's picture be seen.
    fn cut_below(
        &self,
        visual: &IDCompositionVisual,
        part: D2D_RECT_F,
        window: &Window,
    ) -> Result<()> {
        let look = window.look.as_ref();
        let Some(state) = look.filter(|_| !self.interop) else {
            return unsafe { visual.SetClip2(&part) };
        };
        // The corners are cut from each of the two. Their edges would be drawn twice if these were not a little further in.
        let (form, (w, h)) = (state.form(), window.size);
        let edge = form.border;
        let radius = (form.largest() - edge).max(0.0);
        let radius = radius + (radius / 2.0).sqrt();
        let part = D2D_RECT_F {
            left: part.left.max(edge),
            top: part.top.max(edge),
            right: part.right.min(w as f32 - edge),
            bottom: part.bottom.min(h as f32 - edge),
        };
        self.dresser.round(visual, part, [(radius, radius); 4])
    }

    /// A copy of a picture for a visual. For `frame`, see `Picture::copy`.
    fn copy(&self, picture: &Picture, frame: (i32, i32)) -> Result<IDCompositionSurface> {
        let (w, h) = (picture.size.0 as u32, picture.size.1 as u32);
        unsafe {
            let (format, alpha) = (DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED);
            let surface = self.dcomp.CreateSurface(w, h, format, alpha)?;
            let mut at = POINT::default();
            let to: IDXGISurface = surface.BeginDraw(None, &mut at)?;
            let context = self.device.GetImmediateContext()?;
            let copied = picture.copy(&context, &to.cast()?, at, frame);
            surface.EndDraw()?;
            copied.map(|_| surface)
        }
    }

    /// Adds the windows that are closing, each above the one that was below it. `kept` says what is to
    /// be drawn of a window, if anything.
    pub fn add_kept(&self, windows: &mut Vec<Window>, kept: impl Fn(HWND) -> Option<Window>) {
        for (i, drawn) in self.drawn.iter().enumerate().rev() {
            let is_back = || windows.iter().any(|w| same(w, &drawn.window));
            if !drawn.window.kept || is_back() {
                continue;
            }
            if let Some(window) = kept(drawn.window.hwnd) {
                let place = |below: &Drawn| windows.iter().position(|w| same(w, &below.window));
                let at = self.drawn[i + 1..].iter().find_map(place);
                windows.insert(at.unwrap_or(windows.len()), window);
            }
        }
    }

    /// Makes the pictures of windows smaller that have become so, and leaves all others as they are. One
    /// that glides keeps its place, and what is left of its picture is stretched over it. Covers those that jump, too:
    /// both have to go by the same place, or a window that changes in between would be left out.
    pub fn shrink(
        &mut self,
        monitor: &RECT,
        glides: impl Fn(HWND) -> bool,
        can_cover: impl Fn(HWND) -> bool,
    ) -> Result<()> {
        let mut all = std::mem::take(&mut self.drawn);
        let mut changed = false;
        let done = all
            .iter_mut()
            .filter(|d| !d.window.kept && !d.window.pretends && d.output.is_none())
            .try_for_each(|drawn| {
                let mut window = drawn.window.clone();
                let Some(place) = desktop::rect_and_frame(window.hwnd) else {
                    return Ok(());
                };
                if can_cover(window.hwnd) {
                    self.cover(drawn, size(&place.1), false)?;
                }
                if window.limit(place, glides(window.hwnd)) {
                    changed = true;
                    self.follow(drawn, &window, monitor)?;
                }
                Ok(())
            });
        self.drawn = all;
        if changed {
            unsafe { self.dcomp.Commit()? };
        }
        done
    }

    fn has_public(&self, window: &Window) -> bool {
        let picture = unsafe { DwmRegisterThumbnail(self.stage, window.hwnd) };
        picture.map(Thumbnail::public).is_ok()
    }

    fn insert(&self, new: &Drawn, below: Option<&Drawn>) -> Result<()> {
        self.tree.insert(&new.outer, below.map(|b| &b.outer))
    }

    fn follow(&mut self, drawn: &mut Drawn, window: &Window, monitor: &RECT) -> Result<()> {
        let before = std::mem::replace(&mut drawn.window, window.clone());
        if let (Some(_), Some(picture)) = (&drawn.content, &drawn.picture)
            && reach(&before) != reach(window)
            && !window.kept
        {
            let properties = picture_properties(reach(window));
            unsafe { DwmUpdateThumbnailProperties(picture.id, &properties)? };
        }
        if before.output != window.output
            && !window.kept
            && let Some(shown) = &mut drawn.output
            && let Some(output) = self.shaders.output(window)
        {
            unsafe { shown.visual.SetContent(&output.chain)? };
            shown.chain = output.chain.clone();
            (shown.coloured, shown.lent) = (output.coloured, output.lent.clone());
        }
        if !window.kept
            && before.look.map(|s| s.form()) != window.look.as_ref().map(|s| s.form())
            && let Some(below) = &drawn.below
            && let Some(part) = hidden(below.seen)
        {
            self.cut_below(&below.visual, part, window)?;
        }
        if !window.kept && self.has_captures(drawn) != drawn.capture.is_some() {
            self.capture(drawn);
            if drawn.capture.is_none() {
                take_below(drawn)?;
            }
        }
        self.arrange(drawn, monitor)
    }

    fn through(&self, output: Output) -> Result<Through> {
        let Output {
            chain,
            coloured,
            lent,
            ..
        } = output;
        unsafe {
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(&chain)?;
            // After a glide the InteropCompositor has it off by a few millionths. With soft edges, that can cost the
            // last row.
            visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            Ok(Through {
                visual,
                chain,
                coloured,
                lent,
            })
        }
    }

    fn way(&self, window: &Window) -> Way {
        if window.output != 0 {
            Way::Shader
        } else if self.create_visual.is_some() {
            Way::Dwm
        } else {
            Way::Public
        }
    }

    /// False when the window has closed in the meantime, which is no failure.
    fn report(&mut self, window: &Window, e: &Error) -> bool {
        if !unsafe { IsWindowVisible(window.hwnd) }.as_bool() {
            return false;
        }
        let id = window.hwnd.0 as isize;
        if self.failed.insert(id) {
            crate::complain(&format!("cannot draw window {id:#x}: {e}"));
        }
        true
    }

    /// `acting` is what already draws the window.
    fn create(&mut self, window: &Window, monitor: &RECT, acting: Option<Acting>) -> Result<Drawn> {
        unsafe {
            let visual: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
            let around: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
            around.AddVisual(&visual, true, None)?;
            let mut picture = None;
            let mut content = None;
            let mut live = None;
            let mut output = None;
            let way = self.way(window);
            if way != Way::Public {
                let around: IDCompositionVisual = self.dcomp.CreateVisual()?.cast()?;
                around.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                let holds: IDCompositionVisual = self.dcomp.CreateVisual()?.cast()?;
                around.AddVisual(&holds, true, None)?;
                if way == Way::Shader
                    && let Some(from) = self.shaders.output(window)
                {
                    let made = self.through(from.clone())?;
                    holds.AddVisual(&made.visual, true, None)?;
                    output = Some(made);
                } else {
                    let (thumbnail, made) = self.picture(window.hwnd, reach(window))?;
                    holds.AddVisual(&made, true, None)?;
                    picture = Some(thumbnail);
                }
                visual.AddVisual(&around, true, None)?;
                (content, live) = (Some(around), Some(holds));
            }
            let outer = self.tree.outer(&around)?;
            let mut edges = vec![];
            if let Some(mark) = &self.mark {
                let marks = self.dcomp.CreateVisual()?.cast()?;
                outer.lay_on_top(&marks)?;
                for _ in 0..4 {
                    let edge = self.dcomp.CreateVisual()?;
                    edge.SetContent(mark)?;
                    edge.SetBitmapInterpolationMode(
                        DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    )?;
                    marks.AddVisual(&edge, false, None)?;
                    edges.push(edge);
                }
            }
            let mut drawn = Drawn {
                window: window.clone(),
                picture,
                outer,
                around,
                visual,
                content,
                live,
                tint: Tint::default(),
                dress: None,
                front: None,
                pane: None,
                shadow: None,
                edges,
                capture: None,
                below: None,
                kept: None,
                old: None,
                acting: None,
                output,
            };
            let coming = self.coming.iter().position(|(w, ..)| same(w, window));
            if let Some(at) = coming {
                drawn.capture = Some(self.coming.swap_remove(at).1);
            }
            self.capture(&mut drawn);
            if let Some(acting) = acting {
                show(&mut drawn, acting)?;
            }
            self.arrange(&mut drawn, monitor)?;
            if let (Some(_), Some(capture), None) = (coming, &drawn.capture, &drawn.acting) {
                capture.set_every(PICTURES); // It came too late, or not at all.
            }
            Ok(drawn)
        }
    }

    fn has_captures(&self, drawn: &Drawn) -> bool {
        let window = &drawn.window;
        let needs = window.doing.is_some() || window.chosen().needs_pictures();
        self.closing && window.moves && needs && drawn.way() == Way::Dwm
    }

    /// Has pictures taken of a window for as long as its last one may be needed.
    fn capture(&self, drawn: &mut Drawn) {
        if !self.has_captures(drawn) {
            drawn.capture = None;
        } else if drawn.capture.is_none() {
            let hwnd = drawn.window.hwnd;
            let tell = || CHANGED.set();
            drawn.capture = Some(Capture::new(&self.device, hwnd, PICTURES, true, tell));
        }
    }

    /// Brings the picture of a window, which has the size of the real one, into the frame that is shown, and lets go of its old
    /// contents bit by bit. Its look depends on whether there still are any.
    fn fit(&mut self, drawn: &mut Drawn) -> Result<()> {
        let (now, look) = (self.next_frame(), drawn.window.chosen());
        let shown = size(&drawn.window.frame);
        let mut is_painted = true;
        let shaded = drawn.output.as_ref().and_then(|_| contents(drawn));
        if let Some(old) = &mut drawn.old {
            let newest = drawn.capture.as_ref().and_then(Capture::newest);
            let newest = newest.filter(|p| p.size == old.to);
            let seen = newest.as_ref().map(Picture::seen);
            let is_empty = seen.is_some_and(|new| !new.can_tell());
            let was_empty = |c: &Capture| c.was_empty(old.to, old.since);
            let was_empty = is_empty || drawn.capture.as_ref().is_some_and(was_empty);
            old.emptied |= old.seen.can_tell() && was_empty;
            let is_new = seen.is_some_and(|new| new.is_painted_since(&old.seen, old.emptied));
            let is_new = is_new || old.same;
            old.wait(is_new, now, look);
            is_painted = now >= old.end(look);
            let new = shaded.or(newest.map(Contents::Picture));
            if let (true, Some(own), Some(new)) = (is_painted, &mut old.own, &new) {
                own.take(new);
            }
        }
        let opacity = drawn.old.as_ref().map(|old| old.opacity(now, look));
        let mut is_over = opacity.is_some_and(|opacity| opacity <= 0.0);
        if let (false, Some(opacity), Some(old)) = (is_over, opacity, &mut drawn.old)
            && let Some(own) = &mut old.own
        {
            match own.draw(
                &self.dcomp,
                shown,
                1.0 - opacity,
                drawn.window.state.as_ref(),
            ) {
                Ok(true) => {
                    old.content = own.surface.cast()?;
                    old.pieces.clear();
                }
                Ok(false) => {}
                Err(_) => is_over = true,
            }
        }
        if is_over {
            uncover(drawn)?;
        }
        // A window is better drawn without a part of its look than not at all.
        if let Err(e) = self.dress(drawn) {
            self.lacks(drawn, "look", &e);
            undress(drawn)?;
        }
        let (Some(content), Some(live)) = (&drawn.content, &drawn.live) else {
            return Ok(());
        };
        let (real, seen) = (drawn.kept.unwrap_or(drawn.window.size), drawn.part(shown));
        // From middle to middle of the outermost pixels inside the border, or DWM's line below that would shine into them.
        let border = drawn.border();
        let edge = border + 0.5;
        let part = |shown: i32, real: i32| {
            let inside = |length: i32| (length as f32 - 2.0 * edge).max(1.0);
            inside(shown) / inside(real)
        };
        let (across, down) = (part(shown.0, seen.0), part(shown.1, seen.1));
        let frame = inside(&drawn.window);
        let (left, top) = (frame.left as f32 + edge, frame.top as f32 + edge);
        // Where that begins: at the origin of what cuts it, or where it is without that.
        let (x, y) = if drawn.dress.is_some() {
            (0.5, 0.5)
        } else {
            (left, top)
        };
        let crops = drawn.crops();
        let is_own = drawn.old.as_ref().is_some_and(|old| old.own.is_some());
        let state = drawn.window.state.as_ref();
        let scale = state.map_or(1.0, |s| s.scale());
        let own = match state {
            Some(state) if !self.interop => state.form().largest().ceil() as i32,
            _ => 0,
        };
        unsafe {
            content.SetTransform2(&Matrix3x2::scale(across, down))?;
            content.SetOffsetX2(x - left * across)?;
            content.SetOffsetY2(y - top * down)?;
            if is_own {
                // Otherwise it would shine through.
                live.SetClip2(&D2D_RECT_F::default())?;
            } else if drawn.window.pretends || crops && (shown != real || drawn.old.is_some()) {
                // DWM's line and shadow would be in the middle of a window that becomes smaller.
                live.SetClip2(&D2D_RECT_F {
                    left: frame.left as f32,
                    top: frame.top as f32,
                    right: (frame.left + real.0) as f32 - border,
                    bottom: (frame.top + real.1) as f32 - border,
                })?;
            } else {
                live.SetClip(None::<&IDCompositionClip>)?;
            }
        }
        let (Some(old), Some(opacity)) = (&mut drawn.old, opacity) else {
            return Ok(());
        };
        let parts = if is_own {
            vec![Part::WHOLE]
        } else if crops {
            let without = |(w, h): (i32, i32), border: f32| (w - border as i32, h - border as i32);
            let (before, now) = (without(old.seen.size, old.border), without(real, border));
            let far = larger(real, old.reach());
            let end = (END * scale) as i32;
            let mut parts = cropped(before, now, far, old.solid, is_painted, end);
            let beyond = (shown.0 - real.0 - own, shown.1 - real.1 - own);
            let line = state.map_or(1.0, |s| s.line as f32);
            let cut = (ROUND * scale, line);
            parts.extend(corners(old.seen.size, real, beyond, border as i32, cut));
            parts
        } else {
            let last = old.seen.size;
            let (across, down) = (part(real.0, last.0), part(real.1, last.1));
            let all = Part {
                scale: (across, down),
                at: (edge - edge * across, edge - edge * down),
                fades: true,
                exact: false,
                ..Part::WHOLE
            };
            [all].into_iter().chain(all.solid(old.solid)).collect()
        };
        begin_with_frame(&old.over, &drawn.window)?;
        begin_with_frame(&old.below, &drawn.window)?;
        self.put(old, &parts)?;
        for (_, piece) in old.pieces.iter().filter(|(part, _)| part.fades) {
            unsafe { piece.SetOpacity2(opacity)? };
        }
        Ok(())
    }

    /// Makes the pieces of old contents what `parts` says.
    fn put(&self, old: &mut Old, parts: &[Part]) -> Result<()> {
        if old.pieces.iter().map(|(part, _)| part).eq(parts) {
            return Ok(());
        }
        unsafe {
            old.pieces.clear();
            old.over.RemoveAllVisuals()?;
            old.below.RemoveAllVisuals()?;
            for part in parts {
                let piece: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
                piece.SetContent(&old.content)?;
                if part.exact {
                    piece.SetBitmapInterpolationMode(
                        DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    )?;
                    if self.interop {
                        // It has them off by a few millionths, which would show where two pieces meet. Without it, round
                        // corners are cut from each piece, and would be jagged.
                        piece.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                    }
                }
                if let Some(of) = &part.of {
                    piece.SetClip2(of)?;
                }
                let (across, down) = part.scale;
                // Its own method of that name takes another sort of matrix.
                let flat: &IDCompositionVisual = &piece;
                flat.SetTransform2(&Matrix3x2::scale(across, down))?;
                piece.SetOffsetX2(part.at.0)?;
                piece.SetOffsetY2(part.at.1)?;
                let to = if part.below { &old.below } else { &old.over };
                to.AddVisual(&piece, false, None)?;
                old.pieces.push((*part, piece));
            }
        }
        Ok(())
    }

    /// DWM's live picture of a window as a visual, from ordinal 147.
    fn picture(&self, of: HWND, area: RECT) -> Result<(Thumbnail, IDCompositionVisual)> {
        let create = self.create_visual.ok_or(Error::from(E_NOTIMPL))?;
        let (mut raw, mut id) = (std::ptr::null_mut(), 0);
        let properties = picture_properties(area);
        let device = self.dcomp.as_raw();
        unsafe {
            create(self.stage, of, 2, &properties, device, &mut raw, &mut id).ok()?;
            let lasts = LEAVING;
            let thumbnail = Thumbnail { id, lasts };
            Ok((thumbnail, IUnknown::from_raw(raw).cast()?))
        }
    }

    /// Puts a drawn window where its real one is.
    fn arrange(&mut self, drawn: &mut Drawn, monitor: &RECT) -> Result<()> {
        let Window { rect, frame, .. } = &drawn.window;
        let (left, top) = (frame.left - rect.left, frame.top - rect.top);
        let (w, h) = size(frame);
        let (x, y) = (rect.left - monitor.left, rect.top - monitor.top);
        let opacity = drawn.window.alpha as f32 / 255.0;
        drawn.outer.place(x as f32, y as f32, opacity)?;
        let fits = |b: &Below| b.seen.size == drawn.window.size;
        if !drawn.window.kept && !drawn.below.as_ref().is_none_or(fits) {
            take_below(drawn)?;
        }
        unsafe {
            let m = MARK_WIDTH;
            let strips = [
                (0, 0, w, m),
                (0, h - m, w, m),
                (0, 0, m, h),
                (w - m, 0, m, h),
            ];
            for (edge, (x, y, w, h)) in drawn.edges.iter().zip(strips) {
                let stretch = Matrix3x2::scale(w as f32, h as f32);
                edge.SetTransform2(
                    &(stretch * Matrix3x2::translation((left + x) as f32, (top + y) as f32)),
                )?;
            }
        }
        if drawn.content.is_none()
            && let Some(picture) = &drawn.picture
        {
            self.arrange_public(picture, &drawn.window, monitor)?;
        }
        if let Some(output) = &drawn.output {
            begin_with_frame(&output.visual, &drawn.window)?;
        }
        let file = self.file(&drawn.window).filter(|_| has_contents(drawn));
        if file.is_none() {
            unact(drawn)?;
        }
        self.fit(drawn)?;
        if let Err(e) = self.tint(drawn) {
            self.lacks(drawn, "window in other colours", &e);
        }
        if let Err(e) = self.glaze(drawn, monitor) {
            self.lacks(drawn, "blur", &e);
            unglaze(drawn)?;
        }
        if let Err(e) = self.shade(drawn) {
            self.lacks(drawn, "shadow", &e);
            unshade(drawn)?;
        }
        if let Some(file) = file
            && let Err(e) = self.act(drawn, file, monitor)
        {
            self.lacks(drawn, "window with a file", &e);
            unact(drawn)?;
        }
        Ok(())
    }

    /// What is to be drawn of a window that is on its way, and the file that is to do so, if there is one.
    fn file(&self, window: &Window) -> Option<(Doing, Arc<Tools>)> {
        let doing = window.doing?;
        match &window.chosen().change(doing.act).style {
            Style::Own(file) => Some((doing, self.actors.tools(file)?)),
            _ => None,
        }
    }

    fn act(
        &mut self,
        drawn: &mut Drawn,
        (doing, tools): (Doing, Arc<Tools>),
        monitor: &RECT,
    ) -> Result<()> {
        let screen = size(monitor);
        let known = drawn.acting.take();
        let is_new = known.is_none();
        let mut acting = match known {
            Some(acting) => acting,
            None => Acting::new(tools.clone(), &self.dcomp, screen)?,
        };
        let done = acting.go_on(tools, &self.dcomp, screen);
        let done = done.and_then(|_| self.play(drawn, &mut acting, doing, monitor));
        if !is_new {
            // Even if it has failed, for it has to be taken off then.
            drawn.acting = Some(acting);
            return done;
        }
        done.and_then(|_| show(drawn, acting))
    }

    fn play(
        &mut self,
        drawn: &mut Drawn,
        acting: &mut Acting,
        doing: Doing,
        monitor: &RECT,
    ) -> Result<()> {
        let (window, screen) = (drawn.window.clone(), size(monitor));
        let (cut, shadow) = (cut_off(drawn), self.shadow(drawn));
        if window.kept && drawn.output.is_none() {
            if let Some(last) = drawn.below.as_mut().and_then(|b| b.sheet.take()) {
                acting.hold(last);
            }
        } else if let Some(newest) = contents(drawn) {
            acting.take(&newest, cut)?;
        }
        let glass = window.look.as_ref().filter(|_| drawn.pane.is_some());
        let side = window.look.as_ref().map_or(0, |state| {
            let (w, h) = size(&doing.to);
            let form = state.form();
            w.min(h)
                .min(2 * (form.largest() + 2.0 * form.border).ceil() as i32 + 2)
        });
        let look = window
            .look
            .as_ref()
            .map(|state| (state.form(), state.border_color()));
        let worn = (look, shadow, glass.is_some(), side);
        if acting.needs(&worn) {
            let (suit, glass) = self.suits(&worn, window.look.as_ref())?;
            let glass = match (glass, acting.mask(), &mut self.glass) {
                (Some(suit), Some(known), _) => Some((suit, known.clone())),
                (Some(suit), None, Some(glass)) => {
                    if let Some(pane) = &mut drawn.pane {
                        pane.unmask();
                    }
                    Some((suit, glass.surface(screen)?))
                }
                _ => None,
            };
            acting.wear(worn, suit, glass)?;
        }
        acting.draw(&Scene {
            doing,
            place: window.frame,
            monitor: *monitor,
            state: window.state.clone(),
            colours: colours(drawn),
            opacity: glass.map_or(1.0, |state| state.numbers.opacity),
        })?;
        let x = monitor.left - window.rect.left;
        let y = monitor.top - window.rect.top;
        unsafe {
            acting.visual.SetOffsetX2(x as f32)?;
            acting.visual.SetOffsetY2(y as f32)?;
        }
        if let Some(pane) = &mut drawn.pane
            && let (Some(glass), Some(mask)) = (&mut self.glass, acting.mask())
        {
            glass.mask(pane, mask, ((x, y), screen))?;
        }
        Ok(())
    }

    /// What a file is to put on a window, and the same for where something shows through it.
    fn suits(
        &mut self,
        (look, shadow, has_glass, side): &Worn,
        state: Option<&State>,
    ) -> Result<(Suit, Option<Suit>)> {
        let corners = match state {
            Some(state) => self.dresser.corners(state, (*side, *side)),
            None => (vec![255; 16], 1),
        };
        let colors = look.as_ref();
        let colors = colors.map_or([[0.0; 4]; 2], |(_, colors)| *colors);
        let shadow = match shadow {
            Some(source) => Some(self.shadows.picture(source)?),
            None => None,
        };
        let glass = has_glass.then(|| Suit::new(&self.device, &corners, [[0.0; 4]; 2], None));
        let suit = Suit::new(&self.device, &corners, colors, shadow)?;
        Ok((suit, glass.transpose()?))
    }

    fn lacks(&mut self, drawn: &Drawn, part: &str, e: &Error) {
        if self.failed.insert(drawn.window.hwnd.0 as isize) {
            crate::complain(&format!("cannot draw a {part}: {e}"));
        }
    }

    /// Gives a program window its look, or takes it away again.
    fn dress(&mut self, drawn: &mut Drawn) -> Result<()> {
        let (dresser, Some(content)) = (&mut self.dresser, &drawn.content) else {
            return Ok(());
        };
        let Some(state) = &drawn.window.look else {
            return undress(drawn);
        };
        let dress = match &mut drawn.dress {
            Some(dress) => dress,
            none => {
                let new = none.insert(dresser.dress()?);
                unsafe {
                    drawn.visual.AddVisual(&new.all, true, content)?;
                    drawn.visual.RemoveVisual(content)?;
                    new.picture.inner().AddVisual(content, true, None)?;
                }
                new
            }
        };
        let frame = inside(&drawn.window);
        dresser.fit(dress, frame, state)?;
        let Some(glass) = &mut self.glass else {
            return Ok(());
        };
        let front = match &mut drawn.front {
            Some(front) => front,
            none => {
                let below = drawn.around.cast::<Visual>()?;
                let new = glass.front(&drawn.outer, &below, dress.picture.outer())?;
                new.show(drawn.acting.is_none())?;
                none.insert(new)
            }
        };
        glass.fit_front(front, dresser, frame, state)
    }

    /// Has DWM change the colours of a window.
    fn tint(&self, drawn: &mut Drawn) -> Result<()> {
        let Some(content) = &drawn.content else {
            return Ok(());
        };
        let to = colours(drawn);
        let bare = match &mut drawn.dress {
            Some(dress) => {
                dress.tint.set(&self.dcomp, dress.picture.outer(), to)?;
                Mixture::SAME
            }
            None => to,
        };
        drawn.tint.set(&self.dcomp, content, bare)
    }

    /// Lets what lies behind a program window through, blurred. Also behind one whose look is opaque: something in the window
    /// itself may be transparent, and no picture of it tells that for sure without a look at every pixel.
    fn glaze(&mut self, drawn: &mut Drawn, monitor: &RECT) -> Result<()> {
        let (Some(_), Some(state), Some(_)) = (&drawn.dress, &drawn.window.look, &self.wallpaper)
        else {
            return unglaze(drawn);
        };
        let (Some(glass), dresser, Some(front)) =
            (&mut self.glass, &mut self.dresser, &drawn.front)
        else {
            return Ok(()); // There is no wallpaper without them.
        };
        let pane = drawn.pane.get_or_insert_default();
        let floor = self.tree.floor.cast()?;
        glass.furnish(pane, &drawn.outer, &floor, size(monitor), state)?;
        if drawn.acting.is_some() {
            return Ok(()); // The file says where it is seen.
        }
        let Window { rect, frame, .. } = drawn.window;
        let seen = RECT {
            left: frame.left.max(monitor.left) - rect.left,
            top: frame.top.max(monitor.top) - rect.top,
            right: frame.right.min(monitor.right) - rect.left,
            bottom: frame.bottom.min(monitor.bottom) - rect.top,
        };
        glass.fit(pane, dresser, inside(&drawn.window), seen, state)?;
        let (x, y) = (rect.left - monitor.left, rect.top - monitor.top);
        pane.seen_from(x, y)?;
        front.set_opacity(state.numbers.opacity)
    }

    /// Puts our shadow under a window that is to have one and cuts its picture to the frame, or
    /// takes both away again.
    fn shade(&mut self, drawn: &mut Drawn) -> Result<()> {
        let Some(source) = self.shadow(drawn).filter(|_| drawn.content.is_some()) else {
            return unshade(drawn);
        };
        let (shadows, Some(content)) = (&mut self.shadows, &drawn.content) else {
            return Ok(());
        };
        let shadow = match &mut drawn.shadow {
            Some(shadow) => shadow,
            none => {
                let new = shadows.shadow()?;
                let picture = drawn.dress.as_ref().map_or(content, |d| &d.all);
                unsafe { drawn.visual.AddVisual(&new.visual, false, picture)? };
                none.insert(new)
            }
        };
        shadows.dress(shadow, source)?;
        shadow.place(inside(&drawn.window))?;
        if drawn.dress.is_some() {
            // Cut already.
            return unsafe { content.SetClip(None::<&IDCompositionClip>) };
        }
        cut_to_frame(content, drawn)
    }

    /// The one that a window is to have.
    fn shadow(&self, drawn: &Drawn) -> Option<shadow::Source> {
        let kind = match drawn.window.shadow.clone()? {
            Kind::Look(state) if drawn.pane.is_some() => Kind::Glass(state),
            Kind::Dwm(_) if !self.interop => return None,
            kind => kind,
        };
        Some(kind.source())
    }

    /// Public thumbnails lie in the order in which they were registered. Registers all again
    /// from the lowest one that is out of place. False when one cannot be drawn.
    fn restack(&mut self, now: &mut Vec<Drawn>, before: &[Window], monitor: &RECT) -> bool {
        let public = (0..now.len()).filter(|&at| now[at].content.is_none());
        let public: Vec<usize> = public.collect();
        let in_place = public.iter().rev().zip(before.iter().rev());
        let in_place = in_place.take_while(|(at, b)| same(&now[**at].window, b));
        let out_of_place = public.len() - in_place.count();
        // Unregistered only when the new ones are there, so that nothing flashes.
        let mut old = vec![];
        let mut complete = true;
        for &at in public[..out_of_place].iter().rev() {
            let window = now[at].window.clone();
            let new = unsafe { DwmRegisterThumbnail(self.stage, window.hwnd) };
            let new = new.map(Thumbnail::public);
            let new = new.and_then(|t| self.arrange_public(&t, &window, monitor).map(|_| t));
            match new {
                Ok(new) => old.push(now[at].picture.replace(new)),
                Err(e) => {
                    complete &= !(self.report(&window, &e) && overlap(&window.frame, monitor));
                    let failed = now.remove(at);
                    let _ = self.tree.remove(&failed.outer);
                }
            }
        }
        complete
    }

    fn arrange_public(&self, picture: &Thumbnail, window: &Window, monitor: &RECT) -> Result<()> {
        let Window { rect, frame, .. } = window;
        let moved = |r: RECT, x: i32, y: i32| RECT {
            left: r.left + x,
            top: r.top + y,
            right: r.right + x,
            bottom: r.bottom + y,
        };
        let mut source = reach(window);
        if self.mark.is_some() {
            // Public thumbnails cover our own visuals, so they have to leave the outline free.
            let inside = RECT {
                left: frame.left + MARK_WIDTH,
                top: frame.top + MARK_WIDTH,
                right: frame.right - MARK_WIDTH,
                bottom: frame.bottom - MARK_WIDTH,
            };
            source = moved(inside, -rect.left, -rect.top);
        }
        let destination = moved(source, rect.left - monitor.left, rect.top - monitor.top);
        set_public(picture, source, destination, window.alpha)
    }
}

/// What DWM has to make of the colours of a window.
fn colours(drawn: &Drawn) -> Mixture {
    let window = &drawn.window;
    if drawn.output.as_ref().is_some_and(|o| o.coloured) {
        return Mixture::SAME; // They are in the picture already.
    }
    let state = window.state.as_ref();
    state.map_or(Mixture::SAME, |state| window.colours(&state.numbers))
}

/// The frame as seen from the window's top left corner.
fn inside(Window { rect, frame, .. }: &Window) -> RECT {
    RECT {
        left: frame.left - rect.left,
        top: frame.top - rect.top,
        right: frame.right - rect.left,
        bottom: frame.bottom - rect.top,
    }
}

/// Puts a picture that has nothing of what is outside the frame where that begins.
fn begin_with_frame(visual: &IDCompositionVisual, window: &Window) -> Result<()> {
    let RECT { left, top, .. } = inside(window);
    unsafe {
        visual.SetOffsetX2(left as f32)?;
        visual.SetOffsetY2(top as f32)
    }
}

/// Is there anything for a file to draw?
fn has_contents(drawn: &Drawn) -> bool {
    let has_last = drawn.below.as_ref().is_some_and(|b| b.sheet.is_some());
    drawn.acting.is_some() || drawn.window.kept && has_last || contents(drawn).is_some()
}

/// The newest that there is, for a file to draw with.
fn contents(drawn: &Drawn) -> Option<Contents> {
    match &drawn.output {
        Some(output) => Some(Contents::Shaded(output.lent.clone()?)),
        None => Some(Contents::Picture(drawn.capture.as_ref()?.newest()?)),
    }
}

/// How much of each corner of its picture may be missing, because Windows cuts it round, and how much of each edge, because
/// there is a line of DWM's. See `Picture::copy`.
fn cut_off(drawn: &Drawn) -> (i32, i32) {
    let state = drawn.window.state.as_ref();
    let scale = state.map_or(1.0, |s| s.scale());
    let corner = (ROUND * scale).ceil() as i32 + 1;
    (corner, drawn.border() as i32)
}

/// The part of a picture that DWM's picture hides when it lies below that, if it is most of the window.
fn hidden(seen: Seen) -> Option<D2D_RECT_F> {
    let ((w, h), solid) = (seen.size, seen.solid);
    // What is only a part of the window, beside something else, may have round corners.
    let from = |at: i32| if at > 4 { at + 8 } else { at };
    let [left, top] = [solid.left, solid.top].map(from);
    let [right, bottom] =
        [(w, solid.right), (h, solid.bottom)].map(|(all, to)| all - from(all - to));
    let is_most = 2 * (right - left) > w && 2 * (bottom - top) > h;
    is_most.then_some(D2D_RECT_F {
        left: left as f32,
        top: top as f32,
        right: right as f32,
        bottom: bottom as f32,
    })
}

fn take_below(drawn: &mut Drawn) -> Result<Option<Below>> {
    let below = drawn.below.take();
    if let (Some(below), Some(content)) = (&below, &drawn.content) {
        unsafe {
            content.RemoveVisual(&below.visual)?;
            below.visual.SetClip(None)?;
        }
    }
    Ok(below)
}

fn uncover(drawn: &mut Drawn) -> Result<()> {
    match (drawn.old.take(), &drawn.content) {
        (Some(old), Some(content)) => {
            if let (Some(capture), None) = (&drawn.capture, &drawn.acting) {
                capture.set_every(PICTURES);
            }
            unsafe {
                content.RemoveVisual(&old.over)?;
                content.RemoveVisual(&old.below)
            }
        }
        _ => Ok(()),
    }
}

/// `content` is what `Painter::fit` has brought into the frame. Where that has stretched it, it still has its own size here.
fn cut_to_frame(content: &IDCompositionVisual, drawn: &Drawn) -> Result<()> {
    let RECT { left, top, .. } = inside(&drawn.window);
    let (w, h) = drawn.part(size(&drawn.window.frame));
    let clip = D2D_RECT_F {
        left: left as f32,
        top: top as f32,
        right: (left + w) as f32,
        bottom: (top + h) as f32,
    };
    unsafe { content.SetClip2(&clip) }
}

/// Puts what a file has drawn in the place of a window.
fn show(drawn: &mut Drawn, acting: Acting) -> Result<()> {
    unsafe {
        drawn.around.AddVisual(&acting.visual, false, None)?;
        drawn.visual.SetOpacity2(0.0)?;
    }
    if let Some(front) = &drawn.front {
        front.show(false)?;
    }
    if let Some(capture) = &drawn.capture {
        capture.set_every(EVERY_FRAME);
    }
    drawn.acting = Some(acting);
    Ok(())
}

/// Shows the window itself again.
fn unact(drawn: &mut Drawn) -> Result<()> {
    if let Some(pane) = &mut drawn.pane {
        pane.unmask();
    }
    let Some(acting) = drawn.acting.take() else {
        return Ok(());
    };
    if let (Some(capture), None) = (&drawn.capture, &drawn.old) {
        capture.set_every(PICTURES);
    }
    unsafe {
        drawn.around.RemoveVisual(&acting.visual)?;
        drawn.visual.SetOpacity2(1.0)?;
    }
    match &drawn.front {
        Some(front) => front.show(true),
        None => Ok(()),
    }
}

/// Leaves a window as opaque as it is.
fn unglaze(drawn: &mut Drawn) -> Result<()> {
    if let Some(pane) = drawn.pane.take() {
        pane.remove(&drawn.outer)?;
        if let Some(front) = &drawn.front {
            front.set_opacity(1.0)?;
        }
    }
    Ok(())
}

/// Puts DWM's picture back in the place of the look.
fn undress(drawn: &mut Drawn) -> Result<()> {
    if let Some(front) = drawn.front.take() {
        front.remove(&drawn.outer)?;
    }
    if let (Some(dress), Some(content)) = (drawn.dress.take(), &drawn.content) {
        let outer = &dress.all;
        unsafe {
            let _ = dress.picture.inner().RemoveVisual(content);
            drawn.visual.AddVisual(content, true, outer)?;
            drawn.visual.RemoveVisual(outer)?;
        }
    }
    Ok(())
}

/// Leaves a window as DWM pictures it: whole, and without a shadow of ours.
fn unshade(drawn: &mut Drawn) -> Result<()> {
    if let Some(old) = drawn.shadow.take() {
        unsafe { drawn.visual.RemoveVisual(&old.visual)? };
    }
    match &drawn.content {
        // While it glides, what DWM has outside its frame would show.
        Some(content) if drawn.window.moves && drawn.dress.is_none() => {
            cut_to_frame(content, drawn)
        }
        Some(content) => unsafe { content.SetClip(None::<&IDCompositionClip>) },
        None => Ok(()),
    }
}

/// How much of a window's picture to take, from the window's top left corner. DWM draws it 1:1
/// whatever the size, but the shadow needs room as well. The same for most windows, so that a
/// resize rarely needs an update.
fn reach(window: &Window) -> RECT {
    area(&window.rect)
}

fn area(place: &RECT) -> RECT {
    let (w, h) = size(place);
    RECT {
        left: 0,
        top: 0,
        right: (w + 120).max(3000),
        bottom: (h + 120).max(3000),
    }
}

/// Only flags and values known to work: others can bring down DWM.
fn picture_properties(area: RECT) -> DWM_THUMBNAIL_PROPERTIES {
    DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_SOURCECLIENTAREAONLY
            | DWM_TNP_VISIBLE
            | DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_OPACITY
            | DWM_TNP_ENABLE3D,
        rcDestination: area,
        rcSource: area,
        opacity: 255,
        fVisible: TRUE,
        fSourceClientAreaOnly: FALSE,
    }
}

fn same(a: &Window, b: &Window) -> bool {
    (a.hwnd, a.thread) == (b.hwnd, b.thread)
}

fn set_public(picture: &Thumbnail, source: RECT, destination: RECT, alpha: u8) -> Result<()> {
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE
            | DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: destination,
        rcSource: source,
        opacity: alpha,
        fVisible: TRUE,
        fSourceClientAreaOnly: FALSE,
    };
    unsafe { DwmUpdateThumbnailProperties(picture.id, &properties) }
}

/// The desktop's picture, filling a window of its own: public thumbnails cover everything else
/// in their window.
pub struct Wallpaper {
    pub progman: HWND,
    pub picture: Thumbnail,
    pub source: RECT,
}

impl Wallpaper {
    pub fn new(host: HWND, progman: HWND) -> Result<Self> {
        Ok(Self {
            progman,
            picture: Thumbnail::public(unsafe { DwmRegisterThumbnail(host, progman)? }),
            source: RECT::default(),
        })
    }

    /// `desktop` is the source window's place; it covers all monitors.
    pub fn draw(&mut self, desktop: &RECT, monitor: &RECT) -> Result<()> {
        let (w, h) = size(monitor);
        let (x, y) = (monitor.left - desktop.left, monitor.top - desktop.top);
        let at = |left, top| RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let source = at(x, y);
        if source != self.source {
            set_public(&self.picture, source, at(0, 0), 255)?;
            self.source = source;
        }
        Ok(())
    }
}

fn ordinal_147() -> Option<CreateVisual> {
    unsafe {
        let dwmapi = GetModuleHandleW(w!("dwmapi.dll")).ok()?;
        let found = GetProcAddress(dwmapi, PCSTR(147 as *const u8))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            CreateVisual,
        >(found))
    }
}

/// The InteropCompositor needs one on its thread. A thread can have only one, so it outlives a
/// painter that has to be replaced.
fn dispatcher_queue() -> Result<()> {
    thread_local!(static QUEUE: RefCell<Option<DispatcherQueueController>> = RefCell::default());
    QUEUE.with_borrow_mut(|queue| {
        if queue.is_none() {
            let options = DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            };
            *queue = Some(unsafe { CreateDispatcherQueueController(options)? });
        }
        Ok(())
    })
}

/// A `Compositor` that is also a DirectComposition device, so that windows drawn by ordinal 147
/// can use Windows.UI.Composition too. Undocumented:
/// https://blog.adeltax.com/interopcompositor-and-coredispatcher/
fn interop_compositor(d2d: &ID2D1Device) -> Result<IDCompositionDesktopDevice> {
    type Create = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;
    const PARTNER: GUID = GUID::from_u128(0x22118adf_23f1_4801_bcfa_66cbf48cc51b);
    const DEVICE: GUID = GUID::from_u128(0xe7894c70_af56_4f52_b382_4b3cd263dc6f);
    unsafe {
        let mut raw = std::ptr::null_mut();
        factory::<Compositor, IActivationFactory>()?
            .query(&PARTNER, &mut raw)
            .ok()?;
        let partner = IUnknown::from_raw(raw);
        // The first method after IUnknown's three and IInspectable's three.
        let methods = *(partner.as_raw() as *const *const *const c_void);
        let create = std::mem::transmute::<*const c_void, Create>(*methods.add(6));
        let mut raw = std::ptr::null_mut();
        let none = std::ptr::null_mut();
        create(partner.as_raw(), d2d.as_raw(), none, &DEVICE, &mut raw).ok()?;
        IUnknown::from_raw(raw).cast()
    }
}

/// One loud pixel, to be stretched.
fn mark_surface(dcomp: &IDCompositionDesktopDevice) -> Result<IDCompositionSurface> {
    unsafe {
        let format = DXGI_FORMAT_B8G8R8A8_UNORM;
        let surface = dcomp.CreateSurface(1, 1, format, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
        let mut offset = POINT::default();
        let context: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
        context.Clear(Some(&MARK));
        surface.EndDraw()?;
        Ok(surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_lie_over_each_other_without_a_gap() {
        let span = |from: i32, to: i32, of: (i32, i32), fades: bool| Span {
            to: (from, to),
            of,
            fades,
        };
        // Larger, smaller, and larger again before it has got there.
        assert_eq!(
            spans(600, 1100, 1100, 600),
            [
                span(0, 600, (0, 600), true),
                span(600, 1100, (599, 600), true)
            ]
        );
        assert_eq!(
            spans(1100, 600, 1100, 1100),
            [
                span(0, 600, (0, 600), true),
                span(600, 1100, (600, 1100), false)
            ]
        );
        assert_eq!(
            spans(600, 800, 1000, 575),
            [
                span(0, 575, (0, 575), true),
                span(575, 600, (575, 600), true),
                span(600, 800, (599, 600), true),
                span(800, 1000, (599, 600), false)
            ]
        );
        // Of the same size, and smaller than what is cut off.
        assert_eq!(spans(600, 600, 600, 600), [span(0, 600, (0, 600), true)]);
        assert_eq!(spans(20, 20, 20, -5), [span(0, 20, (0, 20), true)]);
    }

    #[test]
    fn old_contents_fill_the_corners_of_new_ones() {
        let (old, border) = ((90, 70), 1);
        for new in [(60, 70), (60, 80), (90, 50), (60, 50), (120, 90)] {
            let parts = corners(old, new, (0, 0), border, (10.0, 1.0));
            for (x, y) in (0..new.0).flat_map(|x| (0..new.1).map(move |y| (x, y))) {
                let point = (x as f32 + 0.5, y as f32 + 0.5);
                let is_in = |p: &&Part| {
                    let of = p.of.unwrap();
                    (of.left..of.right).contains(&point.0) && (of.top..of.bottom).contains(&point.1)
                };
                let there = parts.iter().filter(is_in).count();
                // From the middle of the circle that its corner is a part of.
                let far = |at: f32, all: i32| (10.0 - at).max(at - all as f32 + 10.0).max(0.0);
                let away = far(point.0, new.0).hypot(far(point.1, new.1));
                let ends = (x >= new.0 - 10, y >= new.1 - 10);
                let is_inside = ends.0 && new.0 < old.0 || ends.1 && new.1 < old.1;
                let is_hidden = x >= new.0 - border || y >= new.1 - border && ends.1;
                match away {
                    _ if !is_inside || is_hidden => assert_eq!(there, 0, "{new:?}: {x},{y}"),
                    9.01.. => assert_eq!(there, 1, "{new:?}: {x},{y}"),
                    ..7.0 => assert_eq!(there, 0, "{new:?}: {x},{y}"),
                    _ => assert!(there <= 1, "{new:?}: {x},{y}"),
                }
            }
        }
    }

    #[test]
    fn old_contents_keep_away_from_the_corners_of_the_window() {
        let ends = |beyond| {
            let parts = corners((90, 70), (60, 50), beyond, 1, (10.0, 1.0));
            let is_right = |p: &Part| p.of.unwrap().left > 0.0;
            let is_below = |p: &Part| p.of.unwrap().top > 20.0;
            let is_there = |ends| parts.iter().any(|p| (is_right(p), is_below(p)) == ends);
            [(true, false), (true, true), (false, true)].map(is_there)
        };
        assert_eq!(ends((0, 0)), [true, true, true]);
        assert_eq!(ends((0, -1)), [true, true, false]);
        assert_eq!(ends((-1, 0)), [false, true, true]);
        assert_eq!(ends((-1, -1)), [false, false, false]);
    }

    /// What is seen in each pixel: whether there are old contents over the live ones or below them, and which pixel of them.
    #[test]
    fn old_contents_are_where_they_were() {
        let solid = Some(D2D_RECT_F {
            left: 2.0,
            top: 0.0,
            right: 8.0,
            bottom: 8.0,
        });
        let sizes = [
            ((8, 8), (16, 12)),
            ((16, 12), (8, 8)),
            ((8, 12), (16, 8)),
            ((8, 8), (8, 8)),
        ];
        for ((old, new), (is_painted, end)) in sizes
            .into_iter()
            .flat_map(|s| [(true, 0), (true, 3), (true, 9), (false, 3)].map(|how| (s, how)))
        {
            let far = (old.0.max(new.0), old.1.max(new.1));
            let parts = cropped(old, new, far, solid, is_painted, end);
            for (x, y) in (0..far.0).flat_map(|x| (0..far.1).map(move |y| (x, y))) {
                let point = (x as f32 + 0.5, y as f32 + 0.5);
                let at = |part: &Part| {
                    let of = part.of.unwrap();
                    let from = (
                        (point.0 - part.at.0) / part.scale.0,
                        (point.1 - part.at.1) / part.scale.1,
                    );
                    let across = (of.left..of.right).contains(&from.0);
                    let down = (of.top..of.bottom).contains(&from.1);
                    (across && down).then_some((from.0 as i32, from.1 as i32))
                };
                let seen = |below: bool| {
                    let there = parts.iter().filter(|p| p.below == below);
                    let there: Vec<_> = there.filter_map(|p| Some((at(p)?, p.fades))).collect();
                    assert!(there.len() <= 1, "{x},{y}: {there:?}");
                    there.first().copied()
                };
                let (over, below) = (seen(false), seen(true));
                let was = (x.min(old.0 - 1), y.min(old.1 - 1));
                let (is_old, is_new) = (was == (x, y), x < new.0 && y < new.1);
                // They only fade where there are new ones, and once these are painted, only hide them where they were, but
                // not at their end if that is in the middle now.
                let at_end = new.0 > old.0 && x >= old.0 - end || new.1 > old.1 && y >= old.1 - end;
                let is_over = is_old && !at_end || !is_new || !is_painted;
                let wanted = is_over.then_some((was, is_new));
                assert_eq!(over, wanted, "{old:?} to {new:?}: {x},{y}");
                let is_solid = is_old && (2..8).contains(&x) && y < 8;
                let wanted = is_new && (is_solid || !is_over);
                assert_eq!(below, wanted.then_some((was, true)), "{x},{y}");
            }
        }
    }
}
