//! An HLSL file of the user's, through which the picture of a window goes before it is shown.
use crate::capture::{Capture, EVERY_FRAME, Picture};
use crate::contents::Lent;
use crate::desktop::{self, Window};
use crate::events::{CHANGED, Signal};
use crate::look::Act;
use crate::overlay::size;
use crate::{complain, wait_for_frame};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::*;

/// In front of every file but one that declares a `cbuffer` itself. The slots and the first four fields are those
/// of the pixel shaders of Windows Terminal, whose files can be used as they are.
const DECLARATIONS: &str = "
Texture2D Picture : register(t0);
SamplerState Smooth : register(s0);
cbuffer Window : register(b0) { float Time; float Scale; float2 Size; float4 Black; float Active; float Dark; };
#line 1
";

/// For windows that go through a shader only to be drawn at all.
const PLAIN: &str = "float4 main(float4 at : SV_Position) : SV_Target { return Picture[at.xy]; }";

/// One triangle that covers everything.
pub const CORNERS: &str = "
void main(uint i : SV_VertexID, out float4 at : SV_Position, out float2 uv : TEXCOORD)
{
    uv = float2((i << 1) & 2, i & 2);
    at = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}";

/// As many as any file is given at most, and four more make a row.
const NUMBERS: usize = 64;
/// How long a window is held back until its first picture has gone through the shader.
const PATIENCE: Duration = Duration::from_millis(500);
/// How often to see whether the file has changed.
pub const LOOK_AT_FILE: Duration = Duration::from_millis(250);
/// How long to wait for a picture of a window that has grown in which all of it is filled.
const FILL: Duration = Duration::from_millis(40);

/// One file, and the windows that go through it. It has a thread and a graphics device of its own, so that the worst
/// that a shader can do is to lose them.
pub struct Shader(Arc<Shared>);

struct Shared {
    /// Something is new for the thread.
    wake: Signal,
    /// Those that it has not taken over yet.
    new: Mutex<Vec<Weak<Shaded>>>,
    /// The windows are to be drawn as without it.
    broken: AtomicBool,
    /// Somebody else draws with what comes out.
    lends: AtomicBool,
    over: AtomicBool,
}

/// A window that goes through a shader, as long as somebody has it.
pub struct Shaded {
    hwnd: isize,
    since: Instant,
    shader: Arc<Shared>,
    /// Windows gives no pictures of it.
    failed: AtomicBool,
    /// Nothing is drawn of one that is out of sight.
    seen: AtomicBool,
    values: Mutex<Values>,
    output: Mutex<Option<Output>>,
}

/// What a shader is told about a window besides its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Values {
    pub scale: f32,
    /// From 0 to 1, for it goes slowly from one to the other.
    pub active: f32,
    pub dark: bool,
}

/// What came out of the shader. Another size has another one, which already shows its first picture. So whoever puts
/// it on the stage can change all that goes by the size at the same time.
#[derive(Clone)]
pub struct Output {
    pub chain: IDXGISwapChain1,
    pub size: (i32, i32),
    /// Never the same for two of them, and never 0.
    pub number: u32,
    /// What is seen in it, if somebody draws with that.
    pub lent: Option<Arc<Lent>>,
}

/// All files, and the windows on the desktop that go through one.
pub struct Shaders {
    all: Vec<(&'static Path, Shader)>,
    /// There as long as every window has to go through a shader.
    plain: Option<Shader>,
    /// Goes through that one.
    wallpaper: Option<Arc<Shaded>>,
    windows: HashMap<(isize, u32), Shown>,
    /// Those that went through one until now.
    left: Vec<Arc<Shaded>>,
    lends: bool,
}

struct Shown {
    window: Arc<Shaded>,
    /// What it is to go through instead, as soon as something has come out of that.
    next: Option<Arc<Shaded>>,
    /// What was chosen for the present look of the desktop. There may be a newer one by now.
    output: Option<Output>,
    /// From how active to how active it is on its way, and since when.
    from: f32,
    to: f32,
    begin: Instant,
    /// The real frame, and whether its right and its lower side stayed where they were when it last got another size.
    frame: RECT,
    rests: (bool, bool),
}

impl Shaders {
    /// See `load`.
    pub fn new(files: impl Iterator<Item = &'static Path>, lends: bool) -> Self {
        let mut new = Self {
            all: vec![],
            plain: None,
            wallpaper: None,
            windows: HashMap::new(),
            left: vec![],
            lends,
        };
        new.load(files, lends);
        new
    }

    /// Loads those of `files` that are new, and lets go of all others. If it `lends`, others can draw with what comes out.
    pub fn load(&mut self, files: impl Iterator<Item = &'static Path>, lends: bool) {
        let mut before = std::mem::take(&mut self.all);
        for file in files {
            if self.all.iter().any(|(f, _)| *f == file) {
                continue;
            }
            let known = before.iter().position(|(f, _)| *f == file);
            self.all.push(match known {
                Some(at) => before.swap_remove(at),
                None => (file, Shader::new(Some(file.into()))),
            });
        }
        self.lends = lends;
        for shader in self.all.iter().map(|(_, s)| s).chain(&self.plain) {
            shader.lend(lends);
        }
    }

    /// Decides which output each of `windows` is shown with. Leaves out those that still have to wait for their first
    /// one, and returns them. Those that are drawn in another way until then need not wait: `was_active` knows whether they
    /// were active in the last frame. With `every`, those without a file go through a shader that changes nothing, and
    /// otherwise an active window goes through none that is only for the others: there would be a frame between what is typed
    /// and what is seen.
    pub fn choose(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: &RECT,
        every: bool,
        was_active: impl Fn(&Window) -> Option<bool>,
    ) -> Vec<HWND> {
        let mut waiting = vec![];
        self.left.clear();
        if !every {
            (self.plain, self.wallpaper) = (None, None);
        } else if self.plain.is_none() {
            self.plain.insert(Shader::new(None)).lend(self.lends);
        }
        if self.all.is_empty() && !every {
            self.windows.clear();
            return waiting;
        }
        let id = |w: &Window| (w.hwnd.0 as isize, w.thread);
        // One that is only out of sight is there at once when it comes back.
        self.windows.retain(|known, shown| {
            let now = windows.iter().find(|w| id(w) == *known);
            shown.window.see(now.is_some_and(|w| w.is_on(monitor)));
            now.is_some() || desktop::is_the_same(HWND(known.0 as _), known.1)
        });
        windows.retain_mut(|window| {
            let [always, focus] = window.state.map_or([None; 2], |s| s.choice.look.shaders());
            let is_for_focus = always.is_none() && focus.is_some();
            let is_active = window.state.is_some_and(|s| s.active);
            let to = is_active as u8 as f32;
            let has_got_there = |s: &Shown| s.to == to && s.active(window) == to;
            let known = self.windows.get(&id(window));
            let is_done = is_active && known.is_none_or(has_got_there);
            let file = always.or(focus.filter(|_| every || !is_done));
            let own = self.all.iter().find(|(f, _)| Some(*f) == file);
            let Some(shader) = own.map(|(_, s)| s).or(self.plain.as_ref()) else {
                let left = self.windows.remove(&id(window));
                self.left.extend(left.map(|shown| shown.window));
                return true;
            };
            // The capture of a window with such a frame is cut off on its left.
            let is_cut = window.state.is_none() && desktop::draws_its_own_frame(window.hwnd);
            if is_cut || desktop::is_secret(window.hwnd) {
                self.windows.remove(&id(window));
                return true;
            }
            let drawn = was_active(window);
            // One that was active until now begins as that, when there is something to be seen of it.
            let first = if is_for_focus && drawn == Some(true) {
                1.0
            } else {
                to
            };
            let mut values = Values {
                scale: window.state.map_or(1.0, |s| s.scale()),
                active: known.map_or(first, |s| s.active(window)),
                dark: window.state.is_some_and(|s| s.dark),
            };
            let shown = self.windows.entry(id(window)).or_insert_with(|| Shown {
                window: shader.window(window.hwnd, values),
                next: None,
                output: None,
                from: values.active,
                to: values.active,
                begin: Instant::now(),
                frame: window.frame,
                rests: (false, false),
            });
            if shown.to != to && shown.output.is_some() {
                (shown.from, shown.to, shown.begin) = (values.active, to, Instant::now());
            }
            values.active = shown.active(window);
            let is_its = |shaded: &Arc<Shaded>| Arc::ptr_eq(&shaded.shader, &shader.0);
            let next = shown.next.take().filter(is_its);
            if !is_its(&shown.window) {
                let next = next.unwrap_or_else(|| shader.window(window.hwnd, values));
                if next.output().is_none() && next.is_coming() {
                    next.tell(values);
                    shown.next = Some(next);
                } else {
                    shown.window = next;
                }
            }
            shown.window.tell(values);
            let (old, new) = (shown.frame, window.frame);
            let (before, now) = (size(&old), size(&new));
            if before.0 != now.0 {
                shown.rests.0 = old.right == new.right;
            }
            if before.1 != now.1 {
                shown.rests.1 = old.bottom == new.bottom;
            }
            shown.frame = new;
            shown.output = shown.window.output();
            if shown.output.is_some() && values.active != to {
                CHANGED.set(); // Comes round with every frame.
            }
            window.output = shown.output.as_ref().map_or(0, |o| o.number);
            let is_coming = shown.output.is_none() && shown.window.is_coming();
            window.files[Act::Focus as usize] =
                is_for_focus && (is_coming || shown.output.is_some());
            let waits = is_coming && drawn.is_none();
            if waits {
                waiting.push(window.hwnd);
            }
            !waits
        });
        waiting
    }

    /// The window with the wallpaper, as long as every window goes through a shader.
    pub fn wallpaper(&mut self, progman: HWND) -> Option<&Shaded> {
        let plain = self.plain.as_ref()?;
        let known = self.wallpaper.take();
        let known = known.filter(|w| w.hwnd == progman.0 as isize);
        let values = Values {
            scale: 1.0,
            active: 0.0,
            dark: false,
        };
        let shown = known.unwrap_or_else(|| plain.window(progman, values));
        Some(self.wallpaper.insert(shown))
    }

    /// The one that was chosen.
    pub fn output(&self, window: &Window) -> Option<&Output> {
        self.shown(window)?.output.as_ref()
    }

    /// If the window went through a shader until now, it still does for whoever has this.
    pub fn left(&self, window: &Window) -> Option<Arc<Shaded>> {
        let mut all = self.left.iter();
        all.find(|s| s.hwnd == window.hwnd.0 as isize).cloned()
    }

    /// See `Window::fit`.
    pub fn rests(&self, window: &Window) -> (bool, bool) {
        self.shown(window).map_or((false, false), |s| s.rests)
    }

    fn shown(&self, window: &Window) -> Option<&Shown> {
        self.windows.get(&(window.hwnd.0 as isize, window.thread))
    }

    /// Nothing more is drawn of a window. What came out last stays as long as somebody has it.
    pub fn end(&mut self, window: &Window) {
        self.windows
            .remove(&(window.hwnd.0 as isize, window.thread));
    }

    pub fn end_all(&mut self) {
        self.windows.clear();
        self.wallpaper = None;
    }
}

impl Shown {
    fn active(&self, window: &Window) -> f32 {
        let done = &window.chosen().focus;
        let done = done.faded(self.begin.elapsed().as_secs_f32());
        self.from + (self.to - self.from) * done
    }
}

impl Shader {
    pub fn new(file: Option<PathBuf>) -> Self {
        let shared = Arc::new(Shared {
            wake: Signal::new(true),
            new: Mutex::default(),
            broken: AtomicBool::new(false),
            lends: AtomicBool::new(false),
            over: AtomicBool::new(false),
        });
        let worker = Worker {
            shared: shared.clone(),
            source: Source::new(file, DECLARATIONS),
            gpu: None,
            jobs: vec![],
        };
        std::thread::spawn(move || worker.run());
        Self(shared)
    }

    fn lend(&self, lends: bool) {
        self.0.lends.store(lends, SeqCst);
    }

    pub fn window(&self, hwnd: HWND, values: Values) -> Arc<Shaded> {
        let new = Arc::new(Shaded {
            hwnd: hwnd.0 as isize,
            since: Instant::now(),
            shader: self.0.clone(),
            failed: AtomicBool::new(false),
            seen: AtomicBool::new(true),
            values: Mutex::new(values),
            output: Mutex::default(),
        });
        self.0.new.lock().unwrap().push(Arc::downgrade(&new));
        self.0.wake.set();
        new
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        self.0.over.store(true, SeqCst);
        self.0.wake.set();
    }
}

impl Shaded {
    pub fn output(&self) -> Option<Output> {
        self.output.lock().unwrap().clone()
    }

    /// Is it worth waiting for the first output?
    pub fn is_coming(&self) -> bool {
        let hopeless = self.failed.load(SeqCst) || self.shader.broken.load(SeqCst);
        !hopeless && self.since.elapsed() < PATIENCE
    }

    pub fn see(&self, seen: bool) {
        if self.seen.swap(seen, SeqCst) != seen {
            self.shader.wake.set();
        }
    }

    pub fn tell(&self, values: Values) {
        if std::mem::replace(&mut *self.values.lock().unwrap(), values) != values {
            self.shader.wake.set();
        }
    }

    fn put(&self, output: Option<Output>) {
        *self.output.lock().unwrap() = output;
        CHANGED.set();
    }
}

/// Lives on the thread of a shader, with all that belongs to its device.
struct Worker {
    shared: Arc<Shared>,
    source: Source,
    gpu: Option<Gpu>,
    jobs: Vec<Job>,
}

/// An HLSL file, to be read again when it has changed.
pub struct Source {
    /// None for `PLAIN`.
    file: Option<PathBuf>,
    /// What it need not declare itself.
    declarations: &'static str,
    /// When it had been changed that was read last.
    stamp: Option<SystemTime>,
    said: String,
}

struct Job {
    window: Weak<Shaded>,
    /// This and all below is of the present device.
    capture: Option<Capture>,
    canvas: Option<Canvas>,
    /// With its size, which is not always that of the picture.
    drawn: Option<(Picture, Values, (i32, i32))>,
    /// When the picture came.
    since: Instant,
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    values: Option<ID3D11Buffer>,
    shader: ID3D11PixelShader,
    uses_time: bool,
    loaded: Instant,
}

/// For pictures of one size.
struct Canvas {
    output: Output,
    /// The captured one is larger than what is in use of it.
    picture: ID3D11Texture2D,
    from: Option<ID3D11ShaderResourceView>,
    to: Option<ID3D11RenderTargetView>,
    /// That is the same.
    back: ID3D11Texture2D,
}

impl Worker {
    fn run(mut self) {
        loop {
            let uses_time = self.gpu.as_ref().is_some_and(|gpu| gpu.uses_time);
            // A new picture never waits for the next frame.
            let frame = if uses_time && !self.jobs.is_empty() {
                wait_for_frame(&self.shared.wake)
            } else {
                let part = |job: &Job| job.drawn.as_ref().is_some_and(|d| d.0.size != d.2);
                let any = self.jobs.iter().any(part);
                let time = if any { FILL } else { LOOK_AT_FILE };
                let time = time.as_millis() as u32;
                unsafe { WaitForSingleObject(self.shared.wake.event(), time) };
                false
            };
            self.shared.wake.clear();
            if self.shared.over.load(SeqCst) {
                return;
            }
            let again = self.load() || frame;
            let new = std::mem::take(&mut *self.shared.new.lock().unwrap());
            self.jobs.extend(new.into_iter().map(|window| Job {
                window,
                capture: None,
                canvas: None,
                drawn: None,
                since: Instant::now(),
            }));
            self.jobs.retain(|job| job.window.strong_count() > 0);
            if let Err(e) = self.draw(again) {
                let name = self.source.name();
                self.source.complain(format!("{name}: {e}"));
                self.gpu = None;
                self.give_up();
            }
        }
    }

    /// Fails when nothing can be drawn any more.
    fn draw(&mut self, again: bool) -> Result<()> {
        let Some(gpu) = &self.gpu else {
            return Ok(());
        };
        let mut said = None;
        for job in &mut self.jobs {
            if let Err(e) = job.draw(gpu, &self.shared, again) {
                unsafe { gpu.device.GetDeviceRemovedReason()? };
                job.forget();
                said = Some(e);
            }
        }
        if let Some(e) = said {
            let what = format!("cannot draw a window through a shader: {e}");
            self.source.complain(what);
        }
        Ok(())
    }

    /// Reads the file if it has changed. If the new one is no good, the last good one stays. True when there is
    /// another one.
    fn load(&mut self) -> bool {
        let Some(new) = self.source.read() else {
            return false;
        };
        let new = new.and_then(|compiled| {
            let gpu = Gpu::new(&compiled, self.gpu.as_ref());
            gpu.map_err(|e| format!("{}: {e}", self.source.name()))
        });
        let error = match new {
            Ok(gpu) => {
                self.gpu = Some(gpu);
                self.shared.broken.store(false, SeqCst);
                return true;
            }
            Err(e) => e,
        };
        self.source.complain(error);
        if self.gpu.is_none() {
            self.give_up();
        }
        false
    }

    /// Until there is another file.
    fn give_up(&mut self) {
        self.jobs.iter_mut().for_each(Job::forget);
        self.shared.broken.store(true, SeqCst);
        CHANGED.set();
    }
}

impl Source {
    pub fn new(file: Option<PathBuf>, declarations: &'static str) -> Self {
        Self {
            file,
            declarations,
            stamp: None,
            said: String::new(),
        }
    }

    pub fn name(&self) -> String {
        let name = |file: &PathBuf| file.display().to_string();
        self.file.as_ref().map_or("without a shader".into(), name)
    }

    /// When the file that was read last had been changed.
    pub fn stamp(&self) -> Option<SystemTime> {
        self.stamp
    }

    /// None if it is as it was the last time.
    pub fn read(&mut self) -> Option<std::result::Result<Compiled, String>> {
        let stamp = match &self.file {
            Some(file) => std::fs::metadata(file).and_then(|m| m.modified()).ok(),
            None => Some(SystemTime::UNIX_EPOCH),
        };
        // One that is just being replaced may be missing for a moment.
        if self.stamp.is_some() && (stamp == self.stamp || stamp.is_none()) {
            return None;
        }
        let name = self.name();
        let source = self.file.as_ref();
        let source = source.map_or(Ok(PLAIN.into()), std::fs::read);
        let new = source.map_err(|e| format!("{name}: {e}"));
        let new = new.and_then(|source| {
            self.stamp = stamp;
            Compiled::new(&source, &name, self.declarations)
        });
        if new.is_ok() {
            self.said.clear();
        }
        Some(new)
    }

    /// The same only once.
    pub fn complain(&mut self, text: String) {
        if text != self.said {
            complain(&text);
            self.said = text;
        }
    }
}

impl Job {
    fn draw(&mut self, gpu: &Gpu, shared: &Arc<Shared>, again: bool) -> Result<()> {
        let Some(window) = self.window.upgrade() else {
            return Ok(());
        };
        let capture = self.capture.get_or_insert_with(|| {
            let (shared, hwnd) = (shared.clone(), HWND(window.hwnd as _));
            Capture::new(&gpu.device, hwnd, EVERY_FRAME, false, move || {
                shared.wake.set()
            })
        });
        let Some(picture) = capture.newest() else {
            if capture.has_failed() && !window.failed.swap(true, SeqCst) {
                CHANGED.set();
            }
            return Ok(());
        };
        if self.drawn.as_ref().is_none_or(|d| d.0 != picture) {
            self.since = Instant::now();
        }
        let size = if self.since.elapsed() < FILL {
            picture.filled
        } else {
            picture.size
        };
        let now = (picture, *window.values.lock().unwrap(), size);
        let is_out = !window.seen.load(SeqCst) && self.drawn.is_some();
        if is_out || !again && self.drawn.as_ref() == Some(&now) {
            return Ok(());
        }
        let lends = shared.lends.load(SeqCst);
        let is_same = |c: &Canvas| c.output.size == size && c.output.lent.is_some() == lends;
        if self.canvas.as_ref().is_some_and(is_same)
            && let Some(canvas) = &self.canvas
        {
            // One that has jumped to a larger size may have its new contents already. Until it is drawn in that size,
            // the old ones are to be seen.
            if now.0.all == size {
                gpu.draw(canvas, &now.0, now.1)?;
            }
        } else {
            let canvas = self.canvas.insert(Canvas::new(&gpu.device, size, lends)?);
            gpu.draw(canvas, &now.0, now.1)?;
            window.put(Some(canvas.output.clone()));
        }
        self.drawn = Some(now);
        Ok(())
    }

    /// The window is drawn as without a shader.
    fn forget(&mut self) {
        (self.capture, self.canvas, self.drawn) = (None, None, None);
        if let Some(window) = self.window.upgrade() {
            window.put(None);
        }
    }
}

impl Gpu {
    /// On the device of the one before, if there is one.
    fn new(compiled: &Compiled, before: Option<&Self>) -> Result<Self> {
        unsafe {
            let (device, context, values) = match before {
                Some(b) => (b.device.clone(), b.context.clone(), b.values.clone()),
                None => begin()?,
            };
            let shader = compiled.shader(&device)?;
            Ok(Self {
                device,
                context,
                values,
                shader,
                uses_time: compiled.uses_time,
                loaded: Instant::now(),
            })
        }
    }

    fn draw(&self, canvas: &Canvas, picture: &Picture, values: Values) -> Result<()> {
        let (w, h) = canvas.output.size;
        let numbers = [
            self.loaded.elapsed().as_secs_f32(),
            values.scale,
            w as f32,
            h as f32,
            // The background in Windows Terminal: black.
            0.0,
            0.0,
            0.0,
            1.0,
            values.active,
            values.dark as u8 as f32,
        ];
        let part = D3D11_BOX {
            right: w as u32,
            bottom: h as u32,
            back: 1,
            ..Default::default()
        };
        let all = D3D11_VIEWPORT {
            Width: w as f32,
            Height: h as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let context = &self.context;
        unsafe {
            let from = picture.texture()?;
            context.CopySubresourceRegion(&canvas.picture, 0, 0, 0, 0, &from, 0, Some(&part));
            fill(context, &self.values, &numbers);
            // It has to be bound again after each `Present`.
            context.OMSetRenderTargets(Some(std::slice::from_ref(&canvas.to)), None);
            context.RSSetViewports(Some(&[all]));
            context.PSSetShader(&self.shader, None);
            context.PSSetShaderResources(0, Some(std::slice::from_ref(&canvas.from)));
            context.Draw(3, 0);
            if let Some(lent) = &canvas.output.lent {
                lent.put(context, &canvas.back)?;
            }
            canvas.output.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}

/// A device, all set for drawing but for the shader, and the buffer for `Window`.
unsafe fn begin() -> Result<(ID3D11Device, ID3D11DeviceContext, Option<ID3D11Buffer>)> {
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
        let device: ID3D11Device = device.ok_or(Error::empty())?;
        let context: ID3D11DeviceContext = context.ok_or(Error::empty())?;
        // The capture uses it as well, on threads of Windows.
        let _ = context
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        let fixed = Fixed::new(&device, CORNERS)?;
        fixed.fill(&context, &[]);
        Ok((device, context, fixed.values))
    }
}

/// What is the same for all shaders.
pub struct Fixed {
    corners: Option<ID3D11VertexShader>,
    smooth: Option<ID3D11SamplerState>,
    values: Option<ID3D11Buffer>,
}

impl Fixed {
    /// `corners` is a vertex shader for one triangle that covers everything.
    pub fn new(device: &ID3D11Device, corners: &str) -> Result<Self> {
        let code = compile(corners, "corners", s!("vs_5_0"));
        let code = code.map_err(|e| Error::new(E_FAIL, e))?;
        let (mut corners, mut smooth, mut values) = (None, None, None);
        let sampler = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let buffer = D3D11_BUFFER_DESC {
            ByteWidth: 4 * NUMBERS as u32,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        unsafe {
            device.CreateVertexShader(bytes(&code), None, Some(&mut corners))?;
            device.CreateSamplerState(&sampler, Some(&mut smooth))?;
            device.CreateBuffer(&buffer, None, Some(&mut values))?;
        }
        Ok(Self {
            corners,
            smooth,
            values,
        })
    }

    /// Makes a context ready for drawing with these numbers in the buffer.
    pub fn fill(&self, context: &ID3D11DeviceContext, numbers: &[f32]) {
        fill(context, &self.values, numbers);
        unsafe {
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(self.corners.as_ref(), None);
            context.PSSetSamplers(0, Some(std::slice::from_ref(&self.smooth)));
            let values = Some(std::slice::from_ref(&self.values));
            context.VSSetConstantBuffers(0, values);
            context.PSSetConstantBuffers(0, values);
        }
    }
}

/// What is not mentioned becomes 0.
fn fill(context: &ID3D11DeviceContext, buffer: &Option<ID3D11Buffer>, numbers: &[f32]) {
    let mut all = [0.0f32; NUMBERS];
    all[..numbers.len()].copy_from_slice(numbers);
    if let Some(buffer) = buffer {
        unsafe { context.UpdateSubresource(buffer, 0, None, all.as_ptr().cast(), 0, 0) };
    }
}

impl Canvas {
    fn new(device: &ID3D11Device, size: (i32, i32), lends: bool) -> Result<Self> {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let (w, h) = (size.0 as u32, size.1 as u32);
        let one = DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        };
        let format = DXGI_FORMAT_B8G8R8A8_UNORM;
        let chain = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: format,
            SampleDesc: one,
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let texture = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: one,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let (mut picture, mut from, mut to) = (None, None, None);
        unsafe {
            let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(device, &chain, None)?;
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            device.CreateRenderTargetView(&back, None, Some(&mut to))?;
            device.CreateTexture2D(&texture, None, Some(&mut picture))?;
            let picture = picture.ok_or(Error::empty())?;
            device.CreateShaderResourceView(&picture, None, Some(&mut from))?;
            let number = LAST.fetch_add(1, SeqCst) + 1;
            let lent = lends.then(|| Lent::new(device, &back)).transpose()?;
            Ok(Self {
                output: Output {
                    chain,
                    size,
                    number,
                    lent: lent.map(Arc::new),
                },
                picture,
                from,
                to,
                back,
            })
        }
    }
}

/// Compiled from a file, for any device.
pub struct Compiled {
    code: ID3DBlob,
    /// Whether the picture changes by itself.
    uses_time: bool,
}

impl Compiled {
    /// The error says where in the file, and what.
    pub fn new(source: &[u8], name: &str, declarations: &str) -> std::result::Result<Self, String> {
        let source = String::from_utf8_lossy(source);
        let source = source.trim_start_matches('\u{feff}');
        let before = if source.contains("cbuffer") {
            ""
        } else {
            declarations
        };
        let code = compile(&format!("{before}{source}"), name, s!("ps_5_0"))?;
        let uses_time = uses_time(&code).map_err(|e| format!("{name}: {e}"))?;
        Ok(Self { code, uses_time })
    }

    pub fn shader(&self, device: &ID3D11Device) -> Result<ID3D11PixelShader> {
        let mut shader = None;
        unsafe { device.CreatePixelShader(bytes(&self.code), None, Some(&mut shader))? };
        shader.ok_or(Error::empty())
    }
}

fn compile(source: &str, name: &str, target: PCSTR) -> std::result::Result<ID3DBlob, String> {
    let name = format!("{name}\0");
    let (mut code, mut errors) = (None, None);
    let done = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR(name.as_ptr()),
            None,
            None,
            s!("main"),
            target,
            0,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    done.map_err(|e| match errors {
        Some(errors) => {
            let text = String::from_utf8_lossy(bytes(&errors));
            text.trim_end_matches(['\0', '\n']).to_string()
        }
        None => e.to_string(),
    })?;
    code.ok_or("no code".into())
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

/// `Time`, whatever the file calls it, is what the first buffer begins with.
fn uses_time(code: &ID3DBlob) -> Result<bool> {
    let code = bytes(code);
    let (mut shader, iid) = (None::<ID3D11ShaderReflection>, ID3D11ShaderReflection::IID);
    unsafe {
        D3DReflect(
            code.as_ptr().cast(),
            code.len(),
            &iid,
            (&raw mut shader).cast(),
        )?;
        let shader = shader.ok_or(Error::empty())?;
        let mut desc = D3D11_SHADER_DESC::default();
        shader.GetDesc(&mut desc)?;
        if desc.ConstantBuffers == 0 {
            return Ok(false);
        }
        let first = shader.GetConstantBufferByIndex(0).ok_or(Error::empty())?;
        let first = first.GetVariableByIndex(0).ok_or(Error::empty())?;
        let mut time = D3D11_SHADER_VARIABLE_DESC::default();
        first.GetDesc(&mut time)?;
        Ok(time.uFlags & D3D_SVF_USED.0 as u32 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str, source: &str) -> std::result::Result<Compiled, String> {
        Compiled::new(source.as_bytes(), &format!("{name}.hlsl"), DECLARATIONS)
    }

    fn body(text: &str) -> String {
        format!(
            "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target\n{{\n{text}\n}}\n"
        )
    }

    #[test]
    fn knows_which_shaders_change_by_themselves() {
        for (text, wanted) in [
            ("return Picture.Sample(Smooth, uv);", false),
            (
                "return Picture[at.xy] * Active * Dark * Scale / Size.x;",
                false,
            ),
            ("return Picture.Sample(Smooth, uv) * sin(Time);", true),
            ("float unused = Time; return Active;", false),
        ] {
            let read = read("time", &body(text)).map_err(|e| format!("{text}: {e}"));
            assert_eq!(read.unwrap().uses_time, wanted, "{text}");
        }
        assert!(read("mark", &format!("\u{feff}{}", body("return 1;"))).is_ok());
    }

    #[test]
    fn the_examples_are_good() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");
        let mut moving = vec![];
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap();
            if file.file_type().unwrap().is_dir() {
                continue;
            }
            let name = file.file_name().into_string().unwrap();
            let source = std::fs::read(file.path()).unwrap();
            if Compiled::new(&source, &name, DECLARATIONS)
                .unwrap()
                .uses_time
            {
                moving.push(name);
            }
        }
        assert_eq!(moving, ["waves.hlsl"]);
        let dim = include_bytes!("../shaders/focus/dim.hlsl");
        assert!(Compiled::new(dim, "dim.hlsl", DECLARATIONS).is_ok());
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (name, text, wanted) in [
            ("name", body("return Pictures[at.xy];"), "name.hlsl(3,8"),
            (
                "main",
                "float4 other() : SV_Target { return 1; }".into(),
                "main",
            ),
            ("empty", String::new(), "main"),
        ] {
            let error = read(name, &text).err().unwrap();
            assert!(
                error.contains("error X") && error.contains(wanted),
                "{error}"
            );
        }
    }

    /// In the form of those of Windows Terminal, which bring their own declarations.
    #[test]
    fn takes_shaders_of_windows_terminal() {
        let declarations = "
            Texture2D shaderTexture;
            SamplerState samplerState;
            cbuffer PixelShaderSettings {
                float  Time;
                float  Scale;
                float2 Resolution;
                float4 Background;
            };
            float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET
            {
                float4 color = shaderTexture.Sample(samplerState, tex);";
        for (text, wanted) in [
            ("color.rgb *= 0.9 + 0.1 * sin(pos.y / Scale);", false),
            (
                "color.rgb *= 0.9 + 0.1 * sin(tex.y * Resolution.y + Time);",
                true,
            ),
        ] {
            let read = read(
                "terminal",
                &format!("{declarations}{text} return color; }}"),
            );
            assert_eq!(read.unwrap().uses_time, wanted, "{text}");
        }
    }
}
