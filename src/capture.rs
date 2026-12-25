//! The newest picture of a window, from Windows.Graphics.Capture. It outlives the window, and only takes public functions.
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice};
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::*;

/// The alpha of what counts as opaque. Terminals with a blurred background of their own have a little less than 255.
const OPAQUE: u8 = 250;

/// The time between two pictures if none is to be missing.
pub const EVERY_FRAME: Duration = Duration::from_millis(1);

/// Ends soon after it is dropped.
pub struct Capture(Arc<Mutex<State>>);

struct State {
    running: Option<Running>,
    newest: Option<Picture>,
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
    /// Around its middle, where nothing behind the window shines through, as far as its middle row and its middle column
    /// tell. Empty if nobody wanted to know.
    pub solid: RECT,
    /// When it came.
    pub at: Instant,
}

impl Capture {
    /// With at most one picture in the time `every`. It takes 10 ms to begin, so that is done by another thread. With
    /// `alpha` it finds out where they are solid. A thread of Windows does that, so `device` has to be protected.
    pub fn new(
        device: &ID3D11Device,
        hwnd: HWND,
        every: Duration,
        alpha: bool,
        tell: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let new = Self(Arc::new(Mutex::new(State {
            running: None,
            newest: None,
            failed: false,
            tell: Arc::new(tell),
        })));
        let (state, device, hwnd) = (Arc::downgrade(&new.0), device.clone(), hwnd.0 as isize);
        std::thread::spawn(move || {
            let begin = || {
                let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let item: GraphicsCaptureItem =
                    unsafe { interop.CreateForWindow(HWND(hwnd as _))? };
                start(&state, &device, &item, item.Size()?, (every, alpha))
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
            if failed {
                tell();
            }
        });
        new
    }

    /// There will never be a picture.
    pub fn has_failed(&self) -> bool {
        self.0.lock().unwrap().failed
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

impl Picture {
    pub fn texture(&self) -> Result<ID3D11Texture2D> {
        let access: IDirect3DDxgiInterfaceAccess = self.frame.Surface()?.cast()?;
        unsafe { access.GetInterface() }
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

    /// That takes the graphics card a moment.
    fn find_solid(&self, device: &ID3D11Device) -> Result<RECT> {
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let from = self.texture()?;
        let mut found = [(0, 0); 2];
        let lines = [(0, h / 2, w, 1), (w / 2, 0, 1, h)];
        for (found, (x, y, across, down)) in found.iter_mut().zip(lines) {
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
                context.CopySubresourceRegion(&to, 0, 0, 0, 0, &from, 0, Some(&part));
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
                let alpha = |i: usize| *(map.pData as *const u8).add(i * step + 3);
                let shines = |&i: &usize| alpha(i) < OPAQUE;
                let begin = (0..length / 2).rev().find(shines).map_or(0, |i| i + 1);
                let end = (length / 2..length).find(shines).unwrap_or(length);
                *found = (begin as i32, end as i32);
                context.Unmap(&to, 0);
            }
        }
        let [(left, right), (top, bottom)] = found;
        Ok(RECT {
            left,
            top,
            right,
            bottom,
        })
    }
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

fn start(
    // Does not keep it, or a capture would never end.
    state: &Weak<Mutex<State>>,
    device: &ID3D11Device,
    item: &GraphicsCaptureItem,
    size: SizeInt32,
    (every, alpha): (Duration, bool),
) -> Result<Running> {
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
            if !is_cut || every == EVERY_FRAME {
                let mut new = Picture {
                    frame,
                    size: if is_cut { filled } else { all },
                    all,
                    filled,
                    solid: RECT::default(),
                    at: Instant::now(),
                };
                if alpha {
                    new.solid = new.find_solid(&device).unwrap_or_default();
                }
                let mut now = state.lock().unwrap();
                let is_like = |p: &Picture| alpha && p.solid == new.solid;
                let is_news = !now.newest.as_ref().is_some_and(is_like);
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
                let new = start(&state_for_it, &device, &again, size, (every, alpha))?;
                let old = state.lock().unwrap().running.replace(new);
                drop(old); // The state is free by now. Another picture may be waiting for it.
                break;
            }
        }
        Ok(())
    };
    pool.FrameArrived(&TypedEventHandler::new(arrived))?;
    let session = pool.CreateCaptureSession(item)?;
    session.SetIsBorderRequired(false)?;
    session.SetIsCursorCaptureEnabled(false)?;
    session.SetMinUpdateInterval(every.into())?;
    session.StartCapture()?;
    Ok(Running { pool, session })
}
