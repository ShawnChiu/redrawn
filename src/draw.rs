//! Draws windows into the stage with DWM's live pictures of them.
use crate::args::Args;
use crate::capture::{Capture, Picture};
use crate::desktop::{self, Window, overlap};
use crate::dress::{Dress, Dresser};
use crate::events::CHANGED;
use crate::glass::{Glass, Pane};
use crate::look::Look;
use crate::overlay::size;
use crate::settings::Settings;
use crate::shader::{Output, Shaded, Shaders};
use crate::shadow::{Kind, Shadows, WindowShadow};
use crate::tree::{Outer, Tree};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Compositor;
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
/// How much of a glide the old contents of a window stay as they are after its size has changed, for those that need
/// some time to paint.
const HOLD: f32 = 0.4;
/// How long they stay at most, in seconds, or a window that changes its size all the time would never be seen.
const LONGEST: f64 = 0.5;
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
    /// None when windows are to be opaque. Takes the InteropCompositor.
    glass: Option<Glass>,
    /// Whether any window lets something through. If not, there need be no wallpaper on the stage.
    see_through: bool,
    /// Whether windows are seen closing, for which a picture of each has to be at hand.
    closing: bool,
    /// Without ordinal 147, all windows go through one.
    pub shaders: Shaders,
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
    /// What is on the stage. Holds `visual`, in which all the rest is.
    outer: Outer,
    visual: IDCompositionVisual3,
    /// The picture in it. One of our own around DWM's, to be stretched. None with a public thumbnail, which lies above
    /// everything that is a visual.
    content: Option<IDCompositionVisual>,
    /// What is in that instead of DWM's picture, for a window with a shader.
    output: Option<IDCompositionVisual2>,
    /// It has jumped to another size, for which there is no output yet.
    jumped: bool,
    /// The look of a program window. Holds the picture then.
    pub dress: Option<Dress>,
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
}

/// Only what is solid of it can be seen, and that is not seen while there is DWM's picture above it.
struct Below {
    visual: IDCompositionVisual3,
    size: (i32, i32),
    solid: RECT,
    opaque: bool,
    at: Instant,
}

struct Old {
    visual: IDCompositionVisual3,
    size: (i32, i32),
    begin: f64,
    /// When the window got another size since then.
    resized: f64,
    /// Was that never more than a nudge? Then it takes less time.
    nudged: bool,
    /// If not, it goes all at once after `LATE`.
    fades: bool,
}

impl Old {
    /// When it begins to fade.
    fn end(&self, look: &Look) -> f64 {
        let hold = HOLD * look.animation * self.pace();
        (self.resized + hold as f64).min(self.begin + LONGEST)
    }

    fn pace(&self) -> f32 {
        if self.nudged { 0.4 } else { 1.0 }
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

    /// Puts it where it belongs, for a parent that is at this point of the stage.
    pub fn seen_from(&self, x: i32, y: i32) -> Result<()> {
        unsafe {
            self.visual.SetOffsetX2((self.place.left - x) as f32)?;
            self.visual.SetOffsetY2((self.place.top - y) as f32)
        }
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
            let glass = compositor.filter(|_| !args.plain && !args.no_glass);
            let shadows = Shadows::new(dcomp.clone(), interop);
            let dresser = Dresser::new(dcomp.clone(), d2d);

            let target = dcomp.CreateTargetForHwnd(stage, true)?;
            let tree = Tree::new(&dcomp, target)?;
            let mark = args.mark.then(|| mark_surface(&dcomp)).transpose()?;
            dcomp.Commit()?;
            Ok(Self {
                stage,
                device,
                dcomp,
                create_visual,
                tree,
                refused: None,
                mark,
                glass: glass.map(Glass::new),
                see_through: settings.see_through(),
                closing: !args.no_motion,
                shaders: Shaders::new(settings.shaders()),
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

    /// For settings that have changed. What is on the stage stays until the next `draw`.
    pub fn renew_looks(&mut self, settings: &Settings) {
        self.see_through = settings.see_through();
        self.shaders.load(settings.shaders());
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
    #[cfg(test)]
    pub fn glazed(&self) -> usize {
        self.drawn.iter().filter(|d| d.pane.is_some()).count()
    }

    /// Windows of which pictures are taken for the moment when they go.
    #[cfg(test)]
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
        new.seen_from(0, 0)?;
        unsafe { self.tree.floor.AddVisual(&new.visual, false, None)? };
        // Kept until the new one is there, so that nothing flashes.
        let old = self.wallpaper.replace(new);
        let has_own = |d: &Drawn| d.pane.as_ref().is_some_and(|p| p.wallpaper.is_some());
        if old.is_none() || self.drawn.iter().any(has_own) {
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
            Some(output) => (None, self.through(&output.chain)?.cast()?),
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
    ) -> Vec<HWND> {
        if let Some((refused, create)) = self.refused
            && !windows.iter().any(|w| same(w, &refused))
        {
            self.refused = None;
            self.create_visual = Some(create);
        }
        let without = self.create_visual.is_none();
        // Those that are DWM's pictures already stay so until then.
        let there = self.drawn.iter();
        let there = there.filter(|d| d.way() != Way::Shader && !d.window.kept);
        let there: Vec<Window> = there.map(|d| d.window).collect();
        let need_not_wait = |window: &Window| there.iter().any(|t| same(t, window));
        let mut waiting = self
            .shaders
            .choose(windows, monitor, without, need_not_wait);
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

    /// Makes the stage show `windows`, given top to bottom. Touches only what differs. False when
    /// one that is there to see cannot be drawn.
    pub fn draw(&mut self, windows: &[Window], monitor: &RECT) -> Result<bool> {
        let mut changed = self.lay_below();
        for dress in self.drawn.iter_mut().filter_map(|d| d.dress.as_mut()) {
            changed |= dress.settle()?;
        }
        if self.drawn.iter().map(|d| &d.window).eq(windows) && !self.covers() {
            if changed {
                unsafe { self.dcomp.Commit()? };
            }
            return Ok(true);
        }
        let public = self.drawn.iter().filter(|d| d.content.is_none());
        let before: Vec<Window> = public.map(|d| d.window).collect();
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
            let mut new = self.create(window, monitor);
            let public = new.is_err() && self.create_visual.is_some() && self.has_public(window);
            if public {
                // It may have been too new.
                new = self.create(window, monitor);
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
                    self.refused = self.create_visual.take().map(|create| (*window, create));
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
            let kept = if drawn.output.is_some() {
                let _ = uncover(drawn);
                self.shaders.end(&drawn.window);
                drawn.window.kept = true;
                drawn.kept = Some(drawn.window.size);
                self.closing && drawn.window.moves
            } else {
                self.keep(drawn).is_ok()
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
            window.map_or(Ok(()), |w| self.cover(drawn, w.size))
        });
        self.drawn = all;
        done
    }

    /// Lays the last picture of a window over it when it has jumped to another size. The new contents have to be
    /// squeezed or drawn out, and may be late.
    fn cover(&self, drawn: &mut Drawn, new: (i32, i32)) -> Result<()> {
        let size = drawn.window.size;
        if new == size || !drawn.window.numbers().snapshot {
            return Ok(());
        }
        drawn.jumped = drawn.output.is_some();
        if drawn.old.as_ref().is_some_and(|o| o.size == size) {
            return Ok(());
        }
        // If the newest one came after the jump, it has the new size, even if there are still the old contents in it.
        let newest = drawn.capture.as_ref().and_then(Capture::newest);
        let visual = match newest.filter(|p| p.size == size) {
            Some(picture) => self.still(&picture).ok(),
            None => take_below(drawn)?.map(|b| b.visual),
        };
        if visual.is_some_and(|visual| self.lay(drawn, visual, new).is_ok()) {
            // At once, for copying a picture for the next one takes its time.
            unsafe { self.dcomp.Commit()? };
        }
        Ok(())
    }

    fn lay(&self, drawn: &mut Drawn, visual: IDCompositionVisual3, new: (i32, i32)) -> Result<()> {
        let Some(content) = &drawn.content else {
            return Err(E_NOTIMPL.into());
        };
        unsafe { content.AddVisual(&visual, false, None)? };
        uncover(drawn)?;
        let now = self.next_frame();
        drawn.old = Some(Old {
            visual,
            size: drawn.window.size,
            begin: now,
            resized: now,
            nudged: is_nudge(drawn.window.size, new),
            fades: true,
        });
        stretch(drawn)
    }

    /// The sizes of the old contents that windows are covered by.
    #[cfg(test)]
    pub fn covering(&self) -> Vec<(i32, i32)> {
        let old = self.drawn.iter().filter_map(|d| d.old.as_ref());
        old.map(|o| o.size).collect()
    }

    /// Leaves the old contents of windows that change their size again as they are, but for those that fade already.
    pub fn hold(&mut self, now: f64, resized: impl Fn(HWND) -> Option<(i32, i32)>) {
        for drawn in &mut self.drawn {
            let (hwnd, look) = (drawn.window.hwnd, drawn.window.numbers());
            if let Some(old) = &mut drawn.old
                && now < old.end(look)
                && let Some(new) = resized(hwnd)
            {
                old.resized = now;
                old.nudged &= is_nudge(old.size, new);
            }
        }
    }

    /// Leaves the last picture of a window that was closing below DWM's until that is there, or what came out of a shader
    /// last over it.
    fn bridge(&self, new: &mut Drawn, before: &mut Drawn) -> Result<()> {
        if new.way() != Way::Dwm || desktop::is_secret(new.window.hwnd) {
            return Ok(());
        }
        if let Some(last) = take_below(before)? {
            let part = hidden(last.size, last.solid);
            let part = part.filter(|_| last.size == new.window.size);
            return part.map_or(Ok(()), |part| self.put_below(new, last, part));
        }
        let (Some(from), Some(output), Some(content)) =
            (&before.content, &before.output, &new.content)
        else {
            return Ok(());
        };
        unsafe {
            from.RemoveVisual(output)?;
            content.AddVisual(output, false, None)?;
        }
        let now = self.next_frame();
        new.old = Some(Old {
            visual: output.cast()?,
            size: before.window.size,
            begin: now,
            resized: now,
            nudged: false,
            fades: false,
        });
        stretch(new)
    }

    /// Is there a window that is covered by its old contents?
    pub fn covers(&self) -> bool {
        self.drawn.iter().any(|d| d.old.is_some())
    }

    /// Lets go of the old contents bit by bit.
    fn fade(&self, drawn: &mut Drawn) -> Result<()> {
        let Some(old) = &drawn.old else {
            return Ok(());
        };
        let opacity = self.opacity(old, drawn.window.numbers());
        if opacity <= 0.0 {
            return uncover(drawn);
        }
        unsafe { old.visual.SetOpacity2(opacity) }
    }

    fn opacity(&self, old: &Old, look: &Look) -> f32 {
        let now = self.next_frame();
        if !old.fades {
            let time = (now - old.begin) as f32;
            return if time < LATE { 1.0 } else { 0.0 };
        }
        let time = (now - old.end(look)) as f32 / old.pace();
        1.0 - look.done(time.max(0.0) / (1.0 - HOLD))
    }

    /// Puts the last picture of a window in the place of DWM's.
    fn keep(&self, drawn: &mut Drawn) -> Result<()> {
        let newest = drawn.capture.as_ref().and_then(Capture::newest);
        // If something shines through a newer one, the contents were already gone.
        let is_last = |below: &Below| {
            let newer = newest.as_ref().filter(|p| p.at != below.at);
            newer.is_none_or(|p| !p.is_opaque())
        };
        let below = take_below(drawn)?.filter(is_last);
        let below = match (below, &newest) {
            (Some(below), _) => below,
            (None, Some(newest)) => self.below(newest)?,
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
        drawn.kept = Some(below.size);
        drawn.below = Some(below);
        stretch(drawn)
    }

    /// Sees to it that what lies below DWM's pictures is up to date. True if something has changed.
    fn lay_below(&mut self) -> bool {
        let mut all = std::mem::take(&mut self.drawn);
        let mut changed = false;
        for drawn in &mut all {
            let Some(picture) = drawn.capture.as_ref().and_then(Capture::newest) else {
                continue;
            };
            if drawn.below.as_ref().is_some_and(|b| b.at == picture.at) {
                continue;
            }
            let fits = picture.size == drawn.window.size;
            let stays = fits && picture.is_opaque();
            let was_opaque = drawn.below.as_ref().is_some_and(|b| b.opaque);
            if was_opaque && !stays && picture.at.elapsed() <= SHINING {
                continue;
            }
            let part = hidden(picture.size, picture.solid);
            changed |= match part.filter(|_| fits) {
                Some(part) => {
                    let new = self.below(&picture);
                    new.and_then(|new| self.put_below(drawn, new, part)).is_ok()
                }
                None => drawn.below.is_some() && take_below(drawn).is_ok(),
            };
        }
        self.drawn = all;
        changed
    }

    fn below(&self, picture: &Picture) -> Result<Below> {
        Ok(Below {
            visual: self.still(picture)?,
            size: picture.size,
            solid: picture.solid,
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
        let each = self.dresser.paths.is_none();
        let Some(state) = window.look.filter(|_| each) else {
            return unsafe { visual.SetClip2(&part) };
        };
        // Without the InteropCompositor, the corners are cut from each of the two. Their edges would be drawn twice.
        let radius = state.look.radius.iter().copied().fold(0.0, f32::max) * state.scale();
        let (edge, (w, h)) = (state.border() + 1.0, window.size);
        let part = D2D_RECT_F {
            left: part.left.max(edge),
            top: part.top.max(edge),
            right: part.right.min(w as f32 - edge),
            bottom: part.bottom.min(h as f32 - edge),
        };
        self.dresser.round(visual, part, [(radius, radius); 4])
    }

    /// A copy of a picture as a visual.
    fn still(&self, picture: &Picture) -> Result<IDCompositionVisual3> {
        let (w, h) = picture.size;
        let (right, bottom) = (w as u32, h as u32);
        let part = D3D11_BOX {
            right,
            bottom,
            back: 1,
            ..Default::default()
        };
        unsafe {
            let (format, alpha) = (DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED);
            let surface = self.dcomp.CreateSurface(right, bottom, format, alpha)?;
            let mut at = POINT::default();
            let to: IDXGISurface = surface.BeginDraw(None, &mut at)?;
            let (to, from): (ID3D11Texture2D, _) = (to.cast()?, picture.texture()?);
            let (x, y) = (at.x as u32, at.y as u32);
            let context = self.device.GetImmediateContext()?;
            context.CopySubresourceRegion(&to, 0, x, y, 0, &from, 0, Some(&part));
            surface.EndDraw()?;
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(&surface)?;
            visual.cast()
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
            .filter(|d| !d.window.kept && d.output.is_none())
            .try_for_each(|drawn| {
                let mut window = drawn.window;
                let Some(place) = desktop::rect_and_frame(window.hwnd) else {
                    return Ok(());
                };
                if can_cover(window.hwnd) {
                    self.cover(drawn, size(&place.1))?;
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
        let before = std::mem::replace(&mut drawn.window, *window);
        if let (Some(_), Some(picture)) = (&drawn.content, &drawn.picture)
            && reach(&before) != reach(window)
            && !window.kept
        {
            let properties = picture_properties(reach(window));
            unsafe { DwmUpdateThumbnailProperties(picture.id, &properties)? };
        }
        if before.output != window.output && !window.kept {
            self.renew(drawn, before.size)?;
        }
        if before.moves != window.moves {
            self.capture(drawn);
            if !window.moves {
                take_below(drawn)?;
            }
        }
        self.arrange(drawn, monitor)
    }

    /// Shows the new output of a window. If it is on its way to another size, the one before lies over that as its old
    /// contents: nothing is drawn into that any more.
    fn renew(&self, drawn: &mut Drawn, before: (i32, i32)) -> Result<()> {
        let output = self.shaders.output(&drawn.window);
        let (Some(output), Some(content), Some(old)) = (output, &drawn.content, &drawn.output)
        else {
            return Ok(());
        };
        let glides = size(&drawn.window.frame) != drawn.window.size;
        // There can be more than one new size on the way to the last one.
        if !glides || !drawn.jumped {
            return unsafe { old.SetContent(&output.chain) };
        }
        drawn.jumped = false;
        let (old, new) = (old.cast()?, self.through(&output.chain)?);
        unsafe { content.AddVisual(&new, true, None)? };
        uncover(drawn)?;
        let now = self.next_frame();
        drawn.output = Some(new);
        drawn.old = Some(Old {
            visual: old,
            size: before,
            begin: now,
            resized: now,
            nudged: is_nudge(before, drawn.window.size),
            fades: true,
        });
        Ok(())
    }

    fn through(&self, output: &IDXGISwapChain1) -> Result<IDCompositionVisual2> {
        unsafe {
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(output)?;
            // After a glide the InteropCompositor has it off by a few millionths. With soft edges, that can cost the
            // last row.
            visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            Ok(visual)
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

    fn create(&mut self, window: &Window, monitor: &RECT) -> Result<Drawn> {
        unsafe {
            let visual: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
            let mut picture = None;
            let mut content = None;
            let mut output = None;
            let way = self.way(window);
            if way != Way::Public {
                let around: IDCompositionVisual = self.dcomp.CreateVisual()?.cast()?;
                around.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                if way == Way::Shader
                    && let Some(from) = self.shaders.output(window)
                {
                    let made = self.through(&from.chain)?;
                    around.AddVisual(&made, true, None)?;
                    output = Some(made);
                } else {
                    let (thumbnail, made) = self.picture(window.hwnd, reach(window))?;
                    around.AddVisual(&made, true, None)?;
                    picture = Some(thumbnail);
                }
                visual.AddVisual(&around, true, None)?;
                content = Some(around);
            }
            let mut edges = vec![];
            let mut top = content.clone();
            if let Some(mark) = &self.mark {
                for _ in 0..4 {
                    let edge = self.dcomp.CreateVisual()?;
                    edge.SetContent(mark)?;
                    edge.SetBitmapInterpolationMode(
                        DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    )?;
                    visual.AddVisual(&edge, true, top.as_ref())?;
                    top = Some(edge.cast()?);
                    edges.push(edge);
                }
            }
            let mut drawn = Drawn {
                window: *window,
                picture,
                outer: self.tree.outer(&visual)?,
                visual,
                content,
                dress: None,
                pane: None,
                shadow: None,
                edges,
                capture: None,
                below: None,
                kept: None,
                old: None,
                output,
                jumped: false,
            };
            self.capture(&mut drawn);
            self.arrange(&mut drawn, monitor)?;
            Ok(drawn)
        }
    }

    /// Has pictures taken of a window for as long as it is to be seen closing.
    fn capture(&self, drawn: &mut Drawn) {
        let wanted = self.closing && drawn.window.moves && drawn.way() == Way::Dwm;
        if !wanted {
            drawn.capture = None;
        } else if drawn.capture.is_none() {
            let hwnd = drawn.window.hwnd;
            let tell = || CHANGED.set();
            drawn.capture = Some(Capture::new(&self.device, hwnd, PICTURES, true, tell));
        }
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
        let fits = |b: &Below| b.size == drawn.window.size;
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
            begin_with_frame(output, &drawn.window)?;
        }
        // A window is better drawn without a part of its look than not at all.
        if let Err(e) = self.dress(drawn) {
            self.lacks(drawn, "look", &e);
            undress(drawn)?;
        }
        self.fade(drawn)?;
        stretch(drawn)?;
        if let Err(e) = self.glaze(drawn, monitor) {
            self.lacks(drawn, "blur", &e);
            unglaze(drawn)?;
        }
        if let Err(e) = self.shade(drawn) {
            self.lacks(drawn, "shadow", &e);
            unshade(drawn)?;
        }
        Ok(())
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
        let Some(state) = drawn.window.look else {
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
        dresser.fit(dress, inside(&drawn.window), state)
    }

    /// Lets what lies behind a program window through, blurred.
    fn glaze(&mut self, drawn: &mut Drawn, monitor: &RECT) -> Result<()> {
        let (Some(_), Some(state), Some(wallpaper)) =
            (&drawn.dress, drawn.window.look, &self.wallpaper)
        else {
            return unglaze(drawn);
        };
        if state.opacity() >= 1.0 {
            return unglaze(drawn);
        }
        let kind = |w: &Behind| (w.progman, w.place, w.number());
        let own = drawn.pane.as_ref().map(|p| p.wallpaper.as_ref().map(kind));
        let xray = state.look.xray;
        if own.is_some_and(|own| own != xray.then(|| kind(wallpaper))) {
            unglaze(drawn)?; // For one with the new wallpaper, or of the other sort.
        }
        let mut own = None;
        if xray && drawn.pane.is_none() {
            let captured = wallpaper.captured.clone();
            own = Some(self.behind(wallpaper.progman, wallpaper.place, captured)?);
        }
        let (Some(glass), dresser, Some(dress)) =
            (&mut self.glass, &mut self.dresser, &drawn.dress)
        else {
            return Ok(()); // There is no wallpaper without them.
        };
        let pane = match &mut drawn.pane {
            Some(pane) => pane,
            none => none.insert(glass.pane(&drawn.outer, own)?),
        };
        let Window { rect, frame, .. } = drawn.window;
        let seen = RECT {
            left: frame.left.max(monitor.left) - rect.left,
            top: frame.top.max(monitor.top) - rect.top,
            right: frame.right.min(monitor.right) - rect.left,
            bottom: frame.bottom.min(monitor.bottom) - rect.top,
        };
        glass.fit(pane, dresser, inside(&drawn.window), seen, state)?;
        if let Some(wallpaper) = &pane.wallpaper {
            let (x, y) = (rect.left - monitor.left, rect.top - monitor.top);
            wallpaper.seen_from(x + seen.left, y + seen.top)?;
        }
        dress.picture.set_opacity(state.opacity())
    }

    /// Puts our shadow under a window that is to have one and cuts its picture to the frame, or
    /// takes both away again.
    fn shade(&mut self, drawn: &mut Drawn) -> Result<()> {
        let (shadows, Some(content)) = (&mut self.shadows, &drawn.content) else {
            return Ok(());
        };
        let wanted = |kind: &Kind| self.interop || matches!(kind, Kind::Look(_));
        let kind = match drawn.window.shadow.filter(wanted) {
            Some(Kind::Look(state)) if drawn.pane.is_some() => Kind::Glass(state),
            Some(kind) => kind,
            None => return unshade(drawn),
        };
        let shadow = match &mut drawn.shadow {
            Some(shadow) => shadow,
            none => {
                let new = shadows.shadow(kind)?;
                let picture = drawn.dress.as_ref().map_or(content, |d| &d.all);
                unsafe { drawn.visual.AddVisual(&new.visual, false, picture)? };
                none.insert(new)
            }
        };
        shadows.dress(shadow, kind)?;
        shadow.place(inside(&drawn.window))?;
        if drawn.dress.is_some() {
            // Cut already.
            return unsafe { content.SetClip(None::<&IDCompositionClip>) };
        }
        cut_to_frame(content, drawn)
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
            let window = now[at].window;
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

/// The frame as seen from the window's top left corner.
fn inside(Window { rect, frame, .. }: &Window) -> RECT {
    RECT {
        left: frame.left - rect.left,
        top: frame.top - rect.top,
        right: frame.right - rect.left,
        bottom: frame.bottom - rect.top,
    }
}

/// Stretches DWM's picture from the real frame to the one that is shown.
fn stretch(drawn: &Drawn) -> Result<()> {
    let Some(content) = &drawn.content else {
        return Ok(());
    };
    // With a border, only what is inside it: DWM's own line has to stay below it.
    let wide = drawn.window.look.filter(|_| drawn.dress.is_some());
    // From middle to middle of the outermost pixels, or that line would shine into them.
    let edge = wide.map_or(0.0, |state| state.border()) + 0.5;
    let part = |shown: i32, real: i32| {
        let inside = |length: i32| (length as f32 - 2.0 * edge).max(1.0);
        inside(shown) / inside(real)
    };
    let (w, h) = size(&drawn.window.frame);
    let real = drawn.kept.unwrap_or(drawn.window.size);
    let (across, down) = (part(w, real.0), part(h, real.1));
    let RECT { left, top, .. } = inside(&drawn.window);
    let (left, top) = (left as f32 + edge, top as f32 + edge);
    // Where that begins: at the origin of what cuts it, or where it is without that.
    let (x, y) = if drawn.dress.is_some() {
        (0.5, 0.5)
    } else {
        (left, top)
    };
    unsafe {
        content.SetTransform2(&Matrix3x2::scale(across, down))?;
        content.SetOffsetX2(x - left * across)?;
        content.SetOffsetY2(y - top * down)?;
        if let Some(old) = &drawn.old {
            let (across, down) = (part(real.0, old.size.0), part(real.1, old.size.1));
            let visual: &IDCompositionVisual = &old.visual;
            visual.SetTransform2(&Matrix3x2::scale(across, down))?;
            visual.SetOffsetX2(left - edge * across)?;
            visual.SetOffsetY2(top - edge * down)?;
        }
    }
    Ok(())
}

/// Puts a picture that has nothing of what is outside the frame where that begins.
fn begin_with_frame(visual: &IDCompositionVisual, window: &Window) -> Result<()> {
    let RECT { left, top, .. } = inside(window);
    unsafe {
        visual.SetOffsetX2(left as f32)?;
        visual.SetOffsetY2(top as f32)
    }
}

/// The part of a picture that DWM's picture hides when it lies below that, if it is most of the window.
fn hidden((w, h): (i32, i32), solid: RECT) -> Option<D2D_RECT_F> {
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
        (Some(old), Some(content)) => unsafe { content.RemoveVisual(&old.visual) },
        _ => Ok(()),
    }
}

/// `content` is DWM's picture, still in the size of the real window.
fn cut_to_frame(content: &IDCompositionVisual, drawn: &Drawn) -> Result<()> {
    let RECT { left, top, .. } = inside(&drawn.window);
    let (w, h) = drawn.kept.unwrap_or(drawn.window.size);
    let clip = D2D_RECT_F {
        left: left as f32,
        top: top as f32,
        right: (left + w) as f32,
        bottom: (top + h) as f32,
    };
    unsafe { content.SetClip2(&clip) }
}

/// Leaves a window as opaque as it is.
fn unglaze(drawn: &mut Drawn) -> Result<()> {
    if let Some(pane) = drawn.pane.take() {
        pane.remove(&drawn.outer)?;
        if let Some(dress) = &drawn.dress {
            dress.picture.set_opacity(1.0)?;
        }
    }
    Ok(())
}

/// Puts DWM's picture back in the place of the look.
fn undress(drawn: &mut Drawn) -> Result<()> {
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
