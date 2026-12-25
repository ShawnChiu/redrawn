//! An HLSL file of the user's that draws a window while its size changes.
use crate::capture::Picture;
use crate::look::State;
use crate::shader::{Compiled, Fixed, LOOK_AT_FILE, Source};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::core::*;

/// In front of every file. The numbers are named as in the files that windows go through all the time.
const DECLARATIONS: &str = "
Texture2D Old : register(t0);
Texture2D New : register(t1);
SamplerState Smooth : register(s0);
cbuffer Window : register(b0)
{
    float Progress; float Scale; float2 Size; float2 OldSize; float2 NewSize; float Active; float Dark;
};
#line 1
";

/// Fills a picture from one of another size. Beyond the last pixels of that, it is as they are.
const SPREAD: &str = "
float4 main(float4 at : SV_Position) : SV_Target { return Old[min(at.xy, OldSize - 1)]; }";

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

/// All files that some window has.
pub struct Resizers {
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
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    fixed: Fixed,
    shader: ID3D11PixelShader,
    spread: ID3D11PixelShader,
}

/// A window on its way to another size.
pub struct Resizing {
    tools: Arc<Tools>,
    old: Sheet,
    /// Until there are new contents, the old ones.
    new: Sheet,
    /// When the picture came that is in `new`.
    at: Option<Instant>,
    /// What is drawn, and where it is shown from. The window may be smaller.
    drawn: Sheet,
    pub surface: IDCompositionSurface,
    /// See `Picture::copy`.
    frame: (i32, i32),
}

struct Sheet {
    texture: ID3D11Texture2D,
    from: Option<ID3D11ShaderResourceView>,
    to: Option<ID3D11RenderTargetView>,
    size: (i32, i32),
}

impl Resizers {
    /// `device` has to be protected, as it is used on other threads, too.
    pub fn new(device: &ID3D11Device, files: impl Iterator<Item = &'static Path>) -> Self {
        let (device, all) = (device.clone(), vec![]);
        let mut new = Self { device, all };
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
                None => (file, watch(file, &self.device)),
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

impl Drop for Resizers {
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
fn watch(file: &'static Path, device: &ID3D11Device) -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    let mut source = Source::new(Some(file.into()), DECLARATIONS);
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
                    let new = Tools::new(&device, &compiled, version);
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
    fn new(device: &ID3D11Device, compiled: &Compiled, version: Version) -> Result<Self> {
        let spread = Compiled::new(SPREAD.as_bytes(), "spread", DECLARATIONS);
        let spread = spread.map_err(|e| Error::new(E_FAIL, e))?;
        Ok(Self {
            version,
            device: device.clone(),
            context: unsafe { device.GetImmediateContext()? },
            fixed: Fixed::new(device)?,
            shader: compiled.shader(device)?,
            spread: spread.shader(device)?,
        })
    }

    /// Fills the upper left corner of `to`, as large as `size`.
    fn draw(
        &self,
        shader: &ID3D11PixelShader,
        [old, new]: [&Sheet; 2],
        (to, size): (&Sheet, (i32, i32)),
        (progress, state): (f32, Option<State>),
    ) -> Result<()> {
        let is = |yes: bool| yes as u8 as f32;
        let numbers = [
            progress,
            state.map_or(1.0, |s| s.scale()),
            size.0 as f32,
            size.1 as f32,
            old.size.0 as f32,
            old.size.1 as f32,
            new.size.0 as f32,
            new.size.1 as f32,
            is(state.is_some_and(|s| s.active)),
            is(state.is_some_and(|s| s.dark)),
            0.0,
            0.0,
        ];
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
            self.fixed.fill(context, &numbers);
            context.OMSetRenderTargets(Some(std::slice::from_ref(&to.to)), None);
            context.RSSetViewports(Some(&[all]));
            context.PSSetShader(shader, None);
            context.PSSetShaderResources(0, Some(&[old.from.clone(), new.from.clone()]));
            context.Draw(3, 0);
            context.ClearState();
            lock.Leave();
        }
        Ok(())
    }

    /// The same contents in another size.
    fn spread(&self, from: &Sheet, size: (i32, i32)) -> Result<Sheet> {
        let to = Sheet::new(&self.device, size)?;
        self.draw(&self.spread, [from, from], (&to, size), (0.0, None))?;
        Ok(to)
    }
}

impl Resizing {
    /// From the size of its last picture to the size `to`.
    pub fn new(
        tools: Arc<Tools>,
        dcomp: &IDCompositionDesktopDevice,
        last: &Picture,
        to: (i32, i32),
        frame: (i32, i32),
    ) -> Result<Self> {
        let old = Sheet::new(&tools.device, last.size)?;
        last.copy(&tools.context, &old.texture, POINT::default(), frame)?;
        let room = larger(last.size, to);
        Ok(Self {
            new: tools.spread(&old, to)?,
            old,
            at: None,
            drawn: Sheet::new(&tools.device, room)?,
            surface: surface(dcomp, room)?,
            frame,
            tools,
        })
    }

    /// The window has got yet another size.
    pub fn go_to(&mut self, size: (i32, i32)) -> Result<()> {
        if size != self.new.size {
            self.new = self.tools.spread(&self.new, size)?;
        }
        Ok(())
    }

    /// The program has painted.
    pub fn take(&mut self, new: &Picture) -> Result<()> {
        if new.size == self.new.size && self.at != Some(new.at) {
            let (context, to) = (&self.tools.context, &self.new.texture);
            new.copy(context, to, POINT::default(), self.frame)?;
            self.at = Some(new.at);
        }
        Ok(())
    }

    /// True if there is another surface.
    pub fn draw(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        size: (i32, i32),
        progress: f32,
        state: Option<State>,
    ) -> Result<bool> {
        let context = &self.tools.context;
        let room = larger(self.drawn.size, size);
        let is_too_small = room != self.drawn.size;
        if is_too_small {
            self.drawn = Sheet::new(&self.tools.device, room)?;
            self.surface = surface(dcomp, room)?;
        }
        let from = [&self.old, &self.new];
        let to = (&self.drawn, size);
        *LAST.lock().unwrap() = Some((self.tools.version, Instant::now()));
        self.tools
            .draw(&self.tools.shader, from, to, (progress, state))?;
        unsafe {
            let mut at = POINT::default();
            let to: IDXGISurface = self.surface.BeginDraw(None, &mut at)?;
            let to: ID3D11Texture2D = to.cast()?;
            let (x, y) = (at.x as u32, at.y as u32);
            context.CopySubresourceRegion(&to, 0, x, y, 0, &self.drawn.texture, 0, None);
            self.surface.EndDraw()?;
        }
        Ok(is_too_small)
    }
}

impl Sheet {
    fn new(device: &ID3D11Device, size: (i32, i32)) -> Result<Self> {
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
}

/// What both fit into.
pub fn larger(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.max(b.0), a.1.max(b.1))
}

fn surface(dcomp: &IDCompositionDesktopDevice, (w, h): (i32, i32)) -> Result<IDCompositionSurface> {
    let (format, alpha) = (DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED);
    unsafe { dcomp.CreateSurface(w as u32, h as u32, format, alpha) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_are_good() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders/resize");
        let mut names = vec![];
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            let source = std::fs::read(file.path()).unwrap();
            if let Err(e) = Compiled::new(&source, &name, DECLARATIONS) {
                panic!("{e}");
            }
            names.push(name);
        }
        names.sort();
        assert_eq!(names, ["crop.hlsl", "wipe.hlsl"]);
        assert!(Compiled::new(SPREAD.as_bytes(), "spread", DECLARATIONS).is_ok());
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
        let name = format!("desktop-stage-{}-costly.hlsl", std::process::id());
        let file: &'static Path = Box::leak(std::env::temp_dir().join(name).into_boxed_path());
        let write = |color: u32| {
            let text = format!("float4 main() : SV_Target {{ return {color}; }}");
            std::fs::write(file, text).unwrap();
        };
        let is_used = |files: &Resizers| {
            let begin = Instant::now();
            while files.tools(file).is_none() && begin.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
            files.tools(file).map(|tools| tools.version)
        };
        write(1);
        let load = || Resizers::new(&device, [file].into_iter());
        let version = is_used(&load()).unwrap();
        // It is too long ago, and then it is not.
        for (ago, is_good) in [(SOON * 2, true), (Duration::ZERO, false)] {
            *LAST.lock().unwrap() = Instant::now().checked_sub(ago).map(|at| (version, at));
            blame();
            assert_eq!(is_used(&load()).is_some(), is_good);
        }
        let files = load();
        assert!(is_used(&files).is_none());
        std::thread::sleep(Duration::from_millis(20));
        write(0);
        assert!(is_used(&files).is_some_and(|new| new != version));
        let _ = std::fs::remove_file(file);
    }
}
