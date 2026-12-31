//! The newest picture of a window, from Windows.Graphics.Capture. It outlives the window, and only takes public functions.
use crate::cover::Blank;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice};
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::*;

/// The alpha of what counts as opaque. Terminals with a blurred background of their own have a little less than 255.
const OPAQUE: u8 = 250;

/// By how much two pixels beside each other have to differ in some colour to count as an edge.
const EDGE: u8 = 16;
/// With less of them than this, an empty window looks like one that is not.
const SOME: usize = 8;
/// How wide the line is at most that Windows draws around a window.
const FRAME: usize = 4;
/// By how much a window has to grow for something to be in what is new of it. A scroll bar is this wide.
const MORE: i32 = 32;
/// So far beyond their end there may be something of the old contents, too: the buffers of some programs are as large as
/// their window with the part of its frame that nobody sees.
const BEYOND: i32 = 16;

/// So many pixels of the upper edge tell whether the corner is cut. DWM never cuts more of it, at any scale.
const CORNER: i32 = 64;
/// With a lower alpha, there is nothing in them, or only a shadow.
const FAINT: u8 = 16;

/// The time between two pictures if none is to be missing.
pub const EVERY_FRAME: Duration = Duration::from_millis(1);

/// What is to be found out about each picture.
#[derive(Clone, Copy, PartialEq)]
pub enum Wanted {
    Nothing,
    /// Where it is solid, and how much there is in it.
    Solid,
    /// Whether DWM has cut its corners.
    Corners,
}

/// Ends soon after it is dropped.
pub struct Capture(Arc<Mutex<State>>);

struct State {
    running: Option<Running>,
    newest: Option<Picture>,
    blank: Blank,
    /// The time between two pictures, at least.
    every: Duration,
    /// It could not begin.
    failed: bool,
    /// Called on another thread after each new picture, or only after one with another solid part if somebody wants to know
    /// that, and when it has failed.
    tell: Arc<dyn Fn() + Send + Sync>,
}

struct Running {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

/// Of the visible part of a window. Windows has one buffer less as long as somebody has it.
#[derive(Clone, PartialEq)]
pub struct Picture {
    frame: Direct3D11CaptureFrame,
    /// What is in use of the texture, from its top left corner.
    pub size: (i32, i32),
    /// Of the window. More than `size` if it has outgrown its buffers.
    pub all: (i32, i32),
    /// Of a window that has just grown, the rest may still be empty. Windows tells the new size one picture too early.
    pub filled: (i32, i32),
    /// Is it that one?
    early: bool,
    /// Around its middle, where nothing behind the window shines through, as far as its middle row and its middle column
    /// tell. Empty if nobody wanted to know.
    pub solid: RECT,
    /// How many edges there are in these two, and where the last one is but for those of the window itself.
    edges: usize,
    last: (i32, i32),
    /// Whether DWM has cut the corners. None if that cannot be seen, or nobody wanted to know.
    is_cut: Option<bool>,
    /// When it came.
    pub at: Instant,
}

/// What is to be remembered of a picture, to see whether a program has painted since.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub size: (i32, i32),
    pub solid: RECT,
    pub edges: usize,
    pub last: (i32, i32),
    pub early: bool,
}

/// A picture, for those who only want to know what it is like, and when it came.
#[derive(Clone, Copy, Debug)]
pub struct Came {
    pub seen: Seen,
    pub at: Instant,
}

impl Seen {
    /// If nobody has looked at more than that.
    pub fn of_size(size: (i32, i32)) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// Nothing behind the window shines through, but for its edges: those may belong to a frame.
    pub fn is_opaque(&self) -> bool {
        let RECT {
            left,
            top,
            right,
            bottom,
        } = self.solid;
        let is_all = |from, to, length| from <= length / 16 && to >= length - length / 16;
        is_all(left, right, self.size.0) && is_all(top, bottom, self.size.1)
    }

    /// The part of it that DWM's picture hides when this one lies below that, if it is most of the window.
    pub fn hidden(&self) -> Option<RECT> {
        let ((w, h), solid) = (self.size, self.solid);
        // What is only a part of the window, beside something else, may have round corners.
        let from = |at: i32| if at > 4 { at + 8 } else { at };
        let [left, top] = [solid.left, solid.top].map(from);
        let [right, bottom] =
            [(w, solid.right), (h, solid.bottom)].map(|(all, to)| all - from(all - to));
        let is_most = 2 * (right - left) > w && 2 * (bottom - top) > h;
        is_most.then_some(RECT {
            left,
            top,
            right,
            bottom,
        })
    }

    /// Is there enough in it to tell whether a later one is painted?
    pub fn can_tell(&self) -> bool {
        self.edges >= SOME
    }

    /// Has the program painted its window for this size, as far as one can tell? Until then, there is nothing in it: what lies
    /// behind shines through, or there is only a colour. Or there still are the old contents with nothing beside them, and for
    /// one picture where they were on the screen. If it `was_empty` in the meantime, whatever there is in it now is new.
    pub fn is_painted_since(&self, before: &Seen, was_empty: bool) -> bool {
        let far = |r: RECT, (w, h): (i32, i32)| [r.left, r.top, w - r.right, h - r.bottom];
        let (old, new) = (far(before.solid, before.size), far(self.solid, self.size));
        // What shone through beside the solid part may have grown with the window.
        let [w, h] = [(self.size.0, before.size.0), (self.size.1, before.size.1)]
            .map(|(new, old)| (new as f32 / old.max(1) as f32).max(1.0));
        let is_as_far = |i: usize| new[i] as f32 <= old[i] as f32 * [w, h][i % 2] + 8.0;
        let was_solid = before.solid.left < before.solid.right;
        let is_full = 4 * self.edges >= before.edges || was_empty && self.can_tell();
        // Where it has grown: the end of the old contents, and the last edge now.
        let grown = [
            (self.size.0, before.size.0, self.last.0),
            (self.size.1, before.size.1, self.last.1),
        ];
        let mut grown = grown.into_iter().filter(|(new, old, _)| new - old > MORE);
        // Old contents with nothing beside them end with an edge there, unless that nothing looks like the rest.
        let goes_on = |(_, old, last): (i32, i32, i32)| last < old - 2 * FRAME as i32;
        let is_beyond =
            |(new, old, last): (i32, i32, i32)| last > old + BEYOND.min((new - old) / 4);
        let has_more = grown.clone().any(is_beyond) || grown.all(goes_on);
        let is_whole = !was_solid || (0..4).all(is_as_far);
        !self.early && before.can_tell() && is_full && has_more && is_whole
    }
}

impl Capture {
    /// With at most one picture in the time `every`. It takes 10 ms to begin, so that is done by another thread. A thread
    /// of Windows finds out what is `wanted`, so `device` has to be protected.
    pub fn new(
        device: &ID3D11Device,
        hwnd: HWND,
        every: Duration,
        wanted: Wanted,
        tell: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let new = Self(Arc::new(Mutex::new(State {
            running: None,
            newest: None,
            blank: Blank::default(),
            every,
            failed: false,
            tell: Arc::new(tell),
        })));
        let (state, device, hwnd) = (Arc::downgrade(&new.0), device.clone(), hwnd.0 as isize);
        std::thread::spawn(move || {
            let begin = || {
                let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let item: GraphicsCaptureItem =
                    unsafe { interop.CreateForWindow(HWND(hwnd as _))? };
                start(&state, &device, &item, item.Size()?, wanted)
            };
            let running = begin();
            let Some(state) = state.upgrade() else {
                return;
            };
            let mut now = state.lock().unwrap();
            now.failed = running.is_err();
            let tell = now.tell.clone();
            // If the window has changed since, there already is a better one. This one ends when the state is free: a
            // picture may be waiting for it.
            let spare = match (&now.running, running) {
                (None, Ok(running)) => now.running.replace(running),
                (_, running) => running.ok(),
            };
            let failed = now.failed;
            drop(now);
            drop(spare);
            keep_time(&state);
            if failed {
                tell();
            }
        });
        new
    }

    /// Changes the time between two pictures. If Windows refuses that, it stays as it is.
    pub fn set_every(&self, every: Duration) {
        self.0.lock().unwrap().every = every;
        keep_time(&self.0);
    }

    /// There will never be a picture.
    pub fn has_failed(&self) -> bool {
        self.0.lock().unwrap().failed
    }

    /// Whether DWM has cut the corners of the window, as soon as a picture has shown it.
    pub fn is_cut(&self) -> Option<bool> {
        self.0.lock().unwrap().newest.as_ref()?.is_cut
    }

    pub fn blank(&self) -> Blank {
        self.0.lock().unwrap().blank
    }

    /// None as long as there is none yet.
    pub fn newest(&self) -> Option<Picture> {
        self.0.lock().unwrap().newest.clone()
    }
}

impl Drop for Capture {
    /// Closing a session never returns while the window is just being destroyed. That is a reason to drop it, so it is
    /// done later, and by a thread that nobody waits for.
    fn drop(&mut self) {
        let old = self.0.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(old);
        });
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = (self.session.Close(), self.pool.Close());
    }
}

/// See `Picture::copy`.
pub fn copy(
    context: &ID3D11DeviceContext,
    (from, (w, h)): (&ID3D11Texture2D, (i32, i32)),
    (to, at): (&ID3D11Texture2D, POINT),
    (corner, edge): (i32, i32),
) {
    let copy = |(x, y): (i32, i32), (left, top): (i32, i32), (across, down): (i32, i32)| {
        let part = D3D11_BOX {
            left: left as u32,
            top: top as u32,
            front: 0,
            right: (left + across) as u32,
            bottom: (top + down) as u32,
            back: 1,
        };
        let (x, y) = ((at.x + x) as u32, (at.y + y) as u32);
        unsafe { context.CopySubresourceRegion(to, 0, x, y, 0, from, 0, Some(&part)) };
    };
    copy((0, 0), (0, 0), (w, h));
    if w.min(h) < 4 * corner.max(edge) {
        return;
    }
    if corner > 0 {
        for (y, from) in [(0, edge), (h - corner, h - corner - edge)] {
            copy((0, y), (corner, from), (corner, corner));
            copy((w - corner, y), (w - 2 * corner, from), (corner, corner));
        }
    }
    if edge > 0 {
        let (across, down) = (w - 2 * corner, h - 2 * corner);
        copy((corner, 0), (corner, edge), (across, edge));
        copy((corner, h - edge), (corner, h - 2 * edge), (across, edge));
        copy((0, corner), (edge, corner), (edge, down));
        copy((w - edge, corner), (w - 2 * edge, corner), (edge, down));
    }
}

impl Picture {
    pub fn texture(&self) -> Result<ID3D11Texture2D> {
        let access: IDirect3DDxgiInterfaceAccess = self.frame.Surface()?.cast()?;
        unsafe { access.GetInterface() }
    }

    pub fn came(&self) -> Came {
        let (seen, at) = (self.seen(), self.at);
        Came { seen, at }
    }

    pub fn seen(&self) -> Seen {
        Seen {
            size: self.size,
            solid: self.solid,
            edges: self.edges,
            last: self.last,
            early: self.early,
        }
    }

    /// Copies it to the place `at`. So much of each corner and along each edge is filled with what is beside it: what Windows
    /// has cut off or drawn there may come to lie in the middle of a window.
    pub fn copy(
        &self,
        context: &ID3D11DeviceContext,
        to: &ID3D11Texture2D,
        at: POINT,
        cut: (i32, i32),
    ) -> Result<()> {
        copy(context, (&self.texture()?, self.size), (to, at), cut);
        Ok(())
    }

    fn look_at_corner(&self, device: &ID3D11Device) -> Result<Option<bool>> {
        let across = CORNER.min(self.size.0 / 2).max(1) as u32;
        let edge = self.line(device, (0, 0), (across, 1))?;
        let alphas: Vec<u8> = edge.iter().map(|pixel| pixel[3]).collect();
        Ok(self::is_cut(&alphas))
    }

    /// Finds out what the middle row and the middle column tell.
    fn look(&mut self, device: &ID3D11Device) -> Result<()> {
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let (mut found, mut edges) = ([(0, 0, 0); 2], 0);
        let lines = [((0, h / 2), (w, 1)), ((w / 2, 0), (1, h))];
        for (found, (at, size)) in found.iter_mut().zip(lines) {
            let line = self.line(device, at, size)?;
            let length = line.len();
            let shines = |&i: &usize| line[i][3] < OPAQUE;
            let is_edge = |&i: &usize| {
                let (a, b) = (line[i - 1], line[i]);
                (0..3).any(|color| a[color].abs_diff(b[color]) > EDGE)
            };
            let all: Vec<usize> = (1..length).filter(is_edge).collect();
            edges += all.len();
            let last = all.iter().rfind(|&&i| i + FRAME < length);
            let begin = (0..length / 2).rev().find(shines).map_or(0, |i| i + 1);
            let end = (length / 2..length).find(shines).unwrap_or(length);
            *found = (begin as i32, end as i32, last.map_or(0, |&i| i as i32));
        }
        let [(left, right, across), (top, bottom, down)] = found;
        self.solid = RECT {
            left,
            top,
            right,
            bottom,
        };
        (self.edges, self.last) = (edges, (across, down));
        Ok(())
    }

    /// Some pixels of a row or of a column of it. That takes the graphics card a moment.
    fn line(
        &self,
        device: &ID3D11Device,
        (x, y): (u32, u32),
        (across, down): (u32, u32),
    ) -> Result<Vec<[u8; 4]>> {
        let line = D3D11_TEXTURE2D_DESC {
            Width: across,
            Height: down,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let part = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: x + across,
            bottom: y + down,
            back: 1,
        };
        unsafe {
            let mut to = None;
            device.CreateTexture2D(&line, None, Some(&mut to))?;
            let to = to.ok_or(Error::empty())?;
            let context = device.GetImmediateContext()?;
            context.CopySubresourceRegion(&to, 0, 0, 0, 0, &self.texture()?, 0, Some(&part));
            context.Flush();
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            // Whoever waits in there keeps all others from the device.
            let now = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
            while let Err(e) = context.Map(&to, 0, D3D11_MAP_READ, now, Some(&mut map)) {
                if e.code() != DXGI_ERROR_WAS_STILL_DRAWING {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let (length, step) = match down {
                1 => (across as usize, 4),
                _ => (down as usize, map.RowPitch as usize),
            };
            let pixel = |i: usize| *(map.pData as *const u8).add(i * step).cast::<[u8; 4]>();
            let all = (0..length).map(pixel).collect();
            context.Unmap(&to, 0);
            Ok(all)
        }
    }
}

/// Whether DWM has cut the corner in which an edge with these alphas begins. There is only a shadow then. None if there is
/// nothing beside it either, as in a picture that is only a pixel or two wide.
fn is_cut(edge: &[u8]) -> Option<bool> {
    let (corner, beside) = edge.split_first()?;
    let most = *beside.iter().max()?;
    (most >= FAINT).then_some(*corner < most / 2)
}

/// How large a buffer is for a window of this size. A little larger, so that one that the user pulls at rarely needs
/// new ones.
fn room(size: SizeInt32) -> SizeInt32 {
    let up = |length: i32| (length.max(1) + 255) / 256 * 256;
    SizeInt32 {
        Width: up(size.Width),
        Height: up(size.Height),
    }
}

/// Tells the session the time between two pictures. That may have changed since it began.
fn keep_time(state: &Mutex<State>) {
    let known = || {
        let now = state.lock().unwrap();
        (now.every, now.running.as_ref().map(|r| r.session.clone()))
    };
    let (mut every, mut session) = known();
    while let Some(to) = session {
        let _ = to.SetMinUpdateInterval(every.into());
        let last = every;
        (every, session) = known();
        // Another thread may have told it a newer one just before.
        if every == last {
            break;
        }
    }
}

fn start(
    // Does not keep it, or a capture would never end.
    state: &Weak<Mutex<State>>,
    device: &ID3D11Device,
    item: &GraphicsCaptureItem,
    size: SizeInt32,
    wanted: Wanted,
) -> Result<Running> {
    let solid = wanted == Wanted::Solid;
    let every = state.upgrade().map(|s| s.lock().unwrap().every);
    let room = room(size);
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let device_for_it: IDirect3DDevice =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
    // One is kept, and Windows needs another one for the next picture.
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device_for_it, format, 2, room)?;
    let (state, device, again) = (state.clone(), device.clone(), item.clone());
    // The size that Windows has told last.
    let told = Mutex::new((size.Width, size.Height));
    // On a thread of Windows.
    let arrived = move |pool: Ref<Direct3D11CaptureFramePool>, _: Ref<_>| {
        while let Ok(frame) = pool.ok()?.TryGetNextFrame() {
            let Some(state) = state.upgrade() else {
                break;
            };
            let size = frame.ContentSize()?;
            let all = (size.Width, size.Height);
            let before = std::mem::replace(&mut *told.lock().unwrap(), all);
            let filled = (all.0.min(before.0), all.1.min(before.1));
            // A window that has outgrown its buffers is cut off. What it had in them before is still whole, unless
            // there were other pictures since that are missing.
            let is_cut = all.0 > room.Width || all.1 > room.Height;
            if !is_cut || !solid {
                let mut new = Picture {
                    frame,
                    size: if is_cut { filled } else { all },
                    all,
                    filled,
                    early: all != before,
                    solid: RECT::default(),
                    edges: 0,
                    last: (0, 0),
                    is_cut: None,
                    at: Instant::now(),
                };
                if wanted == Wanted::Corners {
                    new.is_cut = new.look_at_corner(&device).unwrap_or_default();
                }
                if solid {
                    let _ = new.look(&device); // If that fails, it counts as one that is not solid.
                }
                let mut now = state.lock().unwrap();
                let is_like = |p: &Picture| solid && p.solid == new.solid;
                let is_news = !now.newest.as_ref().is_some_and(is_like);
                if solid {
                    now.blank.note(&new.seen(), new.at);
                }
                now.newest = Some(new);
                let tell = now.tell.clone();
                drop(now);
                if is_news {
                    tell();
                }
            }
            if self::room(size) != room {
                // If the window stays as it is, there would be no other picture, not even after `Recreate`.
                let state_for_it = Arc::downgrade(&state);
                let new = start(&state_for_it, &device, &again, size, wanted)?;
                let old = state.lock().unwrap().running.replace(new);
                drop(old); // The state is free by now. Another picture may be waiting for it.
                keep_time(&state);
                break;
            }
        }
        Ok(())
    };
    pool.FrameArrived(&TypedEventHandler::new(arrived))?;
    let session = pool.CreateCaptureSession(item)?;
    session.SetIsBorderRequired(false)?;
    session.SetIsCursorCaptureEnabled(false)?;
    // Without it some pictures are missing, which is better than having none.
    let _ = session.SetMinUpdateInterval(every.unwrap_or(EVERY_FRAME).into());
    session.StartCapture()?;
    Ok(Running { pool, session })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What there was in the pictures of real windows at 125 %.
    #[test]
    fn a_cut_corner_is_seen_in_the_edge_beside_it() {
        let begins = |begin: &[u8], rest| [begin, &[rest; 54]].concat();
        let cut = [8, 9, 10, 10, 11, 12, 45, 75, 96, 106];
        assert_eq!(is_cut(&begins(&cut, 112)), Some(true));
        // With DWM's line along the edge, and without it.
        let line = [108, 108, 109, 109, 109, 109, 109, 109, 109, 110];
        assert_eq!(is_cut(&begins(&line, 110)), Some(false));
        assert_eq!(is_cut(&[255; 64]), Some(false));
        // One that lets much through is cut where there is less still.
        assert_eq!(is_cut(&begins(&cut, 40)), Some(true));
        assert_eq!(is_cut(&[40; 64]), Some(false));
        // Nothing has been painted yet.
        assert_eq!(is_cut(&[0; 64]), None);
        assert_eq!(is_cut(&[12; 64]), None);
        assert_eq!(is_cut(&[255]), None);
    }

    #[test]
    fn a_window_is_painted_when_there_is_as_much_in_it() {
        let seen = |(w, h): (i32, i32), [left, top, right, bottom]: [i32; 4], edges| Seen {
            size: (w, h),
            solid: RECT {
                left,
                top,
                right: w - right,
                bottom: h - bottom,
            },
            edges,
            last: (w - 20, h - 20),
            early: false,
        };
        let (small, large) = ((600, 400), (1200, 400));
        let before = seen(small, [2; 4], 100);
        for (now, is_painted) in [
            (seen(large, [2; 4], 100), true),
            (seen(large, [2; 4], 30), true),
            // Only a colour, or some of the program's own frame.
            (seen(large, [2; 4], 0), false),
            (seen(large, [2; 4], 20), false),
            // Nothing in the new part: what lies behind shines through there, or there is only a colour.
            (seen(large, [2, 2, 600, 2], 100), false),
            (
                Seen {
                    last: (600, 380),
                    ..seen(large, [2; 4], 100)
                },
                false,
            ),
            (
                Seen {
                    early: true,
                    ..seen(large, [2; 4], 100)
                },
                false,
            ),
        ] {
            assert_eq!(now.is_painted_since(&before, false), is_painted, "{now:?}");
        }
        // One that lets something through on its left, which may have grown with it.
        let before = seen(small, [150, 0, 0, 0], 100);
        for (left, is_painted) in [(150, true), (300, true), (500, false)] {
            let now = seen(large, [left, 0, 0, 0], 100);
            assert_eq!(now.is_painted_since(&before, false), is_painted, "{left}");
        }
        // One that lets something through everywhere, and one in which there was next to nothing.
        let glass = Seen {
            solid: RECT::default(),
            ..seen(small, [0; 4], 100)
        };
        assert!(glass.is_painted_since(&glass, false));
        let blank = seen(small, [2; 4], 3);
        assert!(!seen(large, [2; 4], 100).is_painted_since(&blank, false));
        // One that grows in both directions, and one that hardly does.
        let before = seen(small, [2; 4], 100);
        for (size, last, is_painted) in [
            ((1200, 800), (600, 400), false),
            ((1200, 800), (700, 10), true),
            ((1200, 800), (10, 500), true),
            ((1200, 800), (700, 400), true),
            ((630, 400), (600, 380), true),
            ((640, 400), (611, 380), true),
            // The old one, which goes on for a few pixels.
            ((1200, 800), (611, 411), false),
            // Nothing in the new part, but nor does the old one end anywhere.
            ((1200, 800), (300, 200), true),
            ((1200, 800), (300, 400), false),
            ((1200, 800), (597, 200), false),
        ] {
            let now = Seen {
                last,
                ..seen(size, [2; 4], 100)
            };
            assert_eq!(now.is_painted_since(&before, false), is_painted, "{last:?}");
        }
        // One that was empty in between, of which one cannot expect as much.
        for (edges, is_painted) in [(20, true), (4, false)] {
            let now = seen(large, [2; 4], edges);
            assert_eq!(now.is_painted_since(&before, true), is_painted, "{edges}");
        }
        let cut = Seen {
            last: (600, 380),
            ..seen(large, [2; 4], 100)
        };
        assert!(!cut.is_painted_since(&before, true));
    }
}
