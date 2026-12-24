//! The newest picture of a window, from Windows.Graphics.Capture. It outlives the window, and only takes public functions.
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::*;

/// Ends soon after it is dropped.
pub struct Capture(Arc<Mutex<State>>);

struct State {
    running: Option<Running>,
    newest: Option<Picture>,
    /// It could not begin.
    failed: bool,
    /// Called after each new picture, and when it has failed, on another thread.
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
    /// Of a window that has just grown, the rest may still be empty. Windows tells the new size one picture too early.
    pub filled: (i32, i32),
}

impl Capture {
    /// With at most one picture in the time `every`. It takes 10 ms to begin, so that is done by another thread.
    pub fn new(
        device: &ID3D11Device,
        hwnd: HWND,
        every: Duration,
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
                start(&state, &device, &item, item.Size()?, every)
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
    every: Duration,
) -> Result<Running> {
    let room = room(size);
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let device_for_it: IDirect3DDevice =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
    // One is kept, and Windows needs another one for the next picture.
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device_for_it, format, 2, room)?;
    let (state, device, again) = (state.clone(), device.clone(), item.clone());
    // On a thread of Windows.
    let arrived = move |pool: Ref<Direct3D11CaptureFramePool>, _: Ref<_>| {
        while let Ok(frame) = pool.ok()?.TryGetNextFrame() {
            let Some(state) = state.upgrade() else {
                break;
            };
            let size = frame.ContentSize()?;
            let all = (size.Width.min(room.Width), size.Height.min(room.Height));
            let mut now = state.lock().unwrap();
            let before = now.newest.as_ref().map_or(all, |p| p.size);
            now.newest = Some(Picture {
                frame,
                size: all,
                filled: (all.0.min(before.0), all.1.min(before.1)),
            });
            let tell = now.tell.clone();
            drop(now);
            tell();
            if self::room(size) != room {
                // The picture may be only a part of the window. If that stays as it is, there would be no
                // other one, not even after `Recreate`.
                let new = start(&Arc::downgrade(&state), &device, &again, size, every)?;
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
