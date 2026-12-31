//! HLSL files of the user's that the stage itself draws with: the pictures of a window are at hand there, and what comes out
//! is shown in the same frame as all the rest.
use crate::shader::{Compiled, Fixed, LOOK_AT_FILE, Source};
use crate::turn::Id;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::UI::Composition::CompositionDrawingSurface;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::System::WinRT::Composition::ICompositionDrawingSurfaceInterop;
use windows::core::*;

/// How soon after a file was used the graphics device has to be lost for the file to be the reason. Windows waits two seconds
/// for a graphics card that is stuck.
const SOON: Duration = Duration::from_secs(10);

/// A file, and when it was changed.
type Version = (&'static Path, Option<SystemTime>);

/// The one that something was drawn with last.
static LAST: Mutex<Option<(Version, Instant)>> = Mutex::new(None);
/// Those that the graphics device was lost with. With such a file, the screen would freeze each time a window changes its
/// size.
static BAD: Mutex<Vec<Version>> = Mutex::new(vec![]);

/// The same path, but to keep. Each one that ever was in the settings stays once, however often they are read.
pub fn known(file: &Path) -> &'static Path {
    static ALL: Mutex<BTreeSet<&'static Path>> = Mutex::new(BTreeSet::new());
    let mut all = ALL.lock().unwrap();
    if let Some(known) = all.get(file) {
        return known;
    }
    let new: &'static Path = Box::leak(file.into());
    all.insert(new);
    new
}

/// A window, and what tells one of its changes from the one before. The same on every monitor.
pub type Change = (Id, u64);

/// From 0 to 1, and another one for every change of a window. Each monitor draws its part of that for itself, and may begin a
/// little later: as long as somebody has the one of a `change`, everybody else on this thread gets the same.
pub fn seed(change: Change) -> Rc<f32> {
    thread_local!(static ALL: RefCell<Vec<(Change, Weak<f32>)>> = const { RefCell::new(vec![]) });
    ALL.with_borrow_mut(|all| {
        all.retain(|(_, seed)| seed.strong_count() > 0);
        let known = all.iter().find(|(known, _)| *known == change);
        if let Some(known) = known.and_then(|(_, seed)| seed.upgrade()) {
            return known;
        }
        let new = (RandomState::new().hash_one(0) >> 32) as f32 / u32::MAX as f32;
        let new = Rc::new(new);
        all.push((change, Rc::downgrade(&new)));
        new
    })
}

/// What files are for. All of one sort are given the same.
pub struct Sort {
    /// In front of every file.
    pub declarations: &'static str,
    /// The vertex shader, which says what `uv` is.
    pub corners: &'static str,
    /// Another pixel shader, by which something is made ready for them.
    pub before: &'static str,
}

/// All files of one sort that some window has.
pub struct Files {
    sort: &'static Sort,
    device: ID3D11Device,
    all: Vec<(&'static Path, Arc<Shared>)>,
}

#[derive(Default)]
struct Shared {
    /// None as long as the file is no good.
    tools: Mutex<Option<Arc<Tools>>>,
    over: AtomicBool,
}

/// All that it takes to draw with one file.
pub struct Tools {
    version: Version,
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    fixed: Fixed,
    /// The file.
    pub shader: ID3D11PixelShader,
    /// The sort's own one.
    pub before: ID3D11PixelShader,
}

/// A picture that can be drawn from and into.
#[derive(Clone)]
pub struct Sheet {
    pub texture: ID3D11Texture2D,
    pub from: Option<ID3D11ShaderResourceView>,
    pub to: Option<ID3D11RenderTargetView>,
    pub size: (i32, i32),
}

impl Files {
    /// `device` has to be protected, as it is used on other threads, too.
    pub fn new(
        sort: &'static Sort,
        device: &ID3D11Device,
        files: impl Iterator<Item = &'static Path>,
    ) -> Self {
        let mut new = Self {
            sort,
            device: device.clone(),
            all: vec![],
        };
        new.load(files);
        new
    }

    /// Loads those of `files` that are new, and lets go of all others.
    pub fn load(&mut self, files: impl Iterator<Item = &'static Path>) {
        let mut before = std::mem::take(&mut self.all);
        for file in files {
            if self.all.iter().any(|(f, _)| *f == file) {
                continue;
            }
            let known = before.iter().position(|(f, _)| *f == file);
            self.all.push(match known {
                Some(at) => before.swap_remove(at),
                None => (file, watch(self.sort, file, &self.device)),
            });
        }
        end(before);
    }

    /// None as long as the file is no good.
    pub fn tools(&self, file: &Path) -> Option<Arc<Tools>> {
        let (_, shared) = self.all.iter().find(|(f, _)| *f == file)?;
        shared.tools.lock().unwrap().clone()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        if unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
            blame();
        }
        end(std::mem::take(&mut self.all));
    }
}

/// The graphics device is lost.
fn blame() {
    if let Some((version, at)) = LAST.lock().unwrap().take()
        && at.elapsed() < SOON
    {
        BAD.lock().unwrap().push(version);
    }
}

fn end(files: Vec<(&'static Path, Arc<Shared>)>) {
    for (_, shared) in files {
        shared.over.store(true, SeqCst);
    }
}

/// Has a file read by a thread of its own, for that may take long, and again when it changes. If a new one is no good, the
/// last good one stays.
fn watch(sort: &'static Sort, file: &'static Path, device: &ID3D11Device) -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    let mut source = Source::new(Some(file.into()), sort.declarations);
    let (device, for_it) = (device.clone(), shared.clone());
    std::thread::spawn(move || {
        while !for_it.over.load(SeqCst) {
            if let Some(new) = source.read() {
                let version = (file, source.stamp());
                let new = new.and_then(|compiled| {
                    if BAD.lock().unwrap().contains(&version) {
                        return Err(format!(
                            "{}: the graphics device was lost with it, so it is not used until it changes",
                            source.name()
                        ));
                    }
                    let new = Tools::new(sort, &device, &compiled, version);
                    new.map_err(|e| format!("{}: {e}", source.name()))
                });
                match new {
                    Ok(new) => *for_it.tools.lock().unwrap() = Some(Arc::new(new)),
                    Err(e) => source.complain(e),
                }
            }
            std::thread::sleep(LOOK_AT_FILE);
        }
    });
    shared
}

impl Tools {
    fn new(
        sort: &Sort,
        device: &ID3D11Device,
        compiled: &Compiled,
        version: Version,
    ) -> Result<Self> {
        let before = Compiled::new(sort.before.as_bytes(), "before", "");
        let before = before.map_err(|e| Error::new(E_FAIL, e))?;
        Ok(Self {
            version,
            device: device.clone(),
            context: unsafe { device.GetImmediateContext()? },
            fixed: Fixed::new(device, sort.corners)?,
            shader: compiled.shader(device)?,
            before: before.shader(device)?,
        })
    }

    /// Fills the upper left corner of `to`, as large as `size`, with what a shader makes of the pictures `from`.
    pub fn draw(
        &self,
        shader: &ID3D11PixelShader,
        from: &[Option<ID3D11ShaderResourceView>],
        (to, size): (&Sheet, (i32, i32)),
        numbers: &[f32],
    ) -> Result<()> {
        if *shader == self.shader {
            *LAST.lock().unwrap() = Some((self.version, Instant::now()));
        }
        let all = D3D11_VIEWPORT {
            Width: size.0 as f32,
            Height: size.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let context = &self.context;
        unsafe {
            // Others draw with it as well, some of them on other threads.
            let lock: ID3D11Multithread = context.cast()?;
            lock.Enter();
            context.ClearState();
            self.fixed.fill(context, numbers);
            context.OMSetRenderTargets(Some(std::slice::from_ref(&to.to)), None);
            context.RSSetViewports(Some(&[all]));
            context.PSSetShader(shader, None);
            context.PSSetShaderResources(0, Some(from));
            context.Draw(3, 0);
            context.ClearState();
            lock.Leave();
        }
        Ok(())
    }
}

impl Sheet {
    pub fn new(device: &ID3D11Device, size: (i32, i32)) -> Result<Self> {
        let texture = D3D11_TEXTURE2D_DESC {
            Width: size.0 as u32,
            Height: size.1 as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
            ..Default::default()
        };
        let (mut made, mut from, mut to) = (None, None, None);
        unsafe {
            device.CreateTexture2D(&texture, None, Some(&mut made))?;
            let texture = made.ok_or(Error::empty())?;
            device.CreateShaderResourceView(&texture, None, Some(&mut from))?;
            device.CreateRenderTargetView(&texture, None, Some(&mut to))?;
            Ok(Self {
                texture,
                from,
                to,
                size,
            })
        }
    }

    /// With these pixels, row by row.
    pub fn of(device: &ID3D11Device, size: (i32, i32), bgra: &[u8]) -> Result<Self> {
        let new = Self::new(device, size)?;
        unsafe {
            let context = device.GetImmediateContext()?;
            let row = 4 * size.0 as u32;
            context.UpdateSubresource(&new.texture, 0, None, bgra.as_ptr().cast(), row, 0);
        }
        Ok(new)
    }

    /// Copies it to a surface of the same size.
    pub fn show(&self, context: &ID3D11DeviceContext, to: &IDCompositionSurface) -> Result<()> {
        unsafe {
            let mut at = POINT::default();
            let target: IDXGISurface = to.BeginDraw(None, &mut at)?;
            self.copy(context, &target.cast()?, at);
            to.EndDraw()
        }
    }

    /// The same for one that a brush shows.
    pub fn show_in_brush(
        &self,
        context: &ID3D11DeviceContext,
        to: &CompositionDrawingSurface,
    ) -> Result<()> {
        let to: ICompositionDrawingSurfaceInterop = to.cast()?;
        unsafe {
            let mut at = POINT::default();
            let target: ID3D11Texture2D = to.BeginDraw(None, &mut at)?;
            self.copy(context, &target, at);
            to.EndDraw()
        }
    }

    unsafe fn copy(&self, context: &ID3D11DeviceContext, to: &ID3D11Texture2D, at: POINT) {
        let (x, y) = (at.x as u32, at.y as u32);
        unsafe { context.CopySubresourceRegion(to, 0, x, y, 0, &self.texture, 0, None) };
    }
}

/// What both fit into.
pub fn larger(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.max(b.0), a.1.max(b.1))
}

pub fn surface(
    dcomp: &IDCompositionDesktopDevice,
    (w, h): (i32, i32),
) -> Result<IDCompositionSurface> {
    let (format, alpha) = (DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED);
    unsafe { dcomp.CreateSurface(w as u32, h as u32, format, alpha) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_has_one_seed_until_nobody_draws_it_any_more() {
        let (window, other) = (((7, 1), 0), ((8, 1), 0));
        let first = seed(window);
        assert_eq!(first, seed(window));
        assert_ne!(first, seed(other));
        let before = *first;
        drop(first);
        assert_ne!(before, *seed(window));
    }

    /// On the processor, for no test may bring the graphics card to a halt.
    #[test]
    fn a_file_that_costs_the_device_is_not_used_again() {
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

        let mut device = None;
        unsafe {
            let (warp, none) = (D3D_DRIVER_TYPE_WARP, HMODULE::default());
            let (flags, version) = (D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION);
            let to = Some(&raw mut device);
            D3D11CreateDevice(None, warp, none, flags, None, version, to, None, None).unwrap();
        }
        let device = device.unwrap();
        let name = format!("redrawn-{}-costly.hlsl", std::process::id());
        let file: &'static Path = Box::leak(std::env::temp_dir().join(name).into_boxed_path());
        let write = |color: u32| {
            let text = format!("float4 main() : SV_Target {{ return {color}; }}");
            std::fs::write(file, text).unwrap();
        };
        // Those that are no good never come, however long one waits.
        let is_used = |files: &Files, seconds| {
            let begin = Instant::now();
            while files.tools(file).is_none() && begin.elapsed() < Duration::from_secs(seconds) {
                std::thread::sleep(Duration::from_millis(5));
            }
            files.tools(file).map(|tools| tools.version)
        };
        write(1);
        let load = || Files::new(&crate::resize::SORT, &device, [file].into_iter());
        let version = is_used(&load(), 10).unwrap();
        // It is too long ago, and then it is not.
        for (ago, is_good) in [(SOON * 2, true), (Duration::ZERO, false)] {
            *LAST.lock().unwrap() = Instant::now().checked_sub(ago).map(|at| (version, at));
            blame();
            let seconds = if is_good { 10 } else { 2 };
            assert_eq!(is_used(&load(), seconds).is_some(), is_good);
        }
        let files = load();
        assert!(is_used(&files, 2).is_none());
        std::thread::sleep(Duration::from_millis(20));
        write(0);
        assert!(is_used(&files, 10).is_some_and(|new| new != version));
        let _ = std::fs::remove_file(file);
    }
}
