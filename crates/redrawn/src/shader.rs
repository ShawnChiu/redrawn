//! An HLSL file of the user's, through which the picture of a window goes before it is shown.
use crate::capture::{Capture, EVERY_FRAME, Picture, Wanted};
use crate::contents::Lent;
use crate::desktop::{self, Window};
use crate::events::{CHANGED, Signal};
use crate::files::Sheet;
use crate::overlay::size;
use crate::patch::Round;
use crate::refresh::{self, Refresh};
use crate::turn::{Recipe, Turns};
use crate::{complain, resize, wait_for_frame};
use redrawn_config::mixture::Mixture;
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
///
/// In front of files of every sort, all names for the user begin with `redrawn_` and all others with `_redrawn_`, so that
/// none that is added later clashes with one of the user's own.
const DECLARATIONS: &str = "
Texture2D redrawn_picture : register(t0);
SamplerState redrawn_smooth : register(s0);
cbuffer _redrawn_cbuffer : register(b0)
{
    float redrawn_time; float redrawn_scale; float2 redrawn_size;
    float4 _redrawn_black;
    float redrawn_active; float redrawn_dark; float redrawn_amount;
};
#line 1
";

/// For windows that go through a shader only to be drawn at all.
const PLAIN: &str =
    "float4 main(float4 at : SV_Position) : SV_Target { return redrawn_picture[at.xy]; }";

/// The time between two pictures of a window that is not on this monitor. There has to be one when it comes.
const RARELY: Duration = Duration::from_millis(250);

/// Times that are nearer to each other than this, in seconds, are of one refresh, for they are only known roughly.
const SOONEST: f64 = 0.001;

/// Where `redrawn_time` and `redrawn_amount` are in there, in bytes, whatever a file calls them.
const TIME: u32 = 0;
const AMOUNT: u32 = 40;

/// Changes the colours of a picture as a `Mixture` says.
const COLOURS: &str = "
Texture2D Picture : register(t0);
cbuffer Window : register(b0) { row_major float3x4 Rows; };
float4 main(float4 at : SV_Position) : SV_Target
{
    float4 color = Picture[at.xy];
    return float4(clamp(mul(Rows, color), 0, color.a), color.a);
}";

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

/// What a file is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Use {
    /// It belongs to the look of a window.
    Look,
    /// It draws how windows go from one look to another, out of what they were like and what they will be like.
    Change,
}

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
    pub dark: bool,
    pub recipe: Recipe,
    /// How DWM has cut its picture, if that is to be filled in there.
    pub round: Option<Round>,
}

/// What came out of the shader. Another size has another one, which already shows its first picture. So whoever puts
/// it on the stage can change all that goes by the size at the same time.
#[derive(Clone)]
pub struct Output {
    pub chain: IDXGISwapChain1,
    pub size: (i32, i32),
    /// Never the same for two of them, and never 0.
    pub number: u32,
    /// Whether its colours are changed already as the numbers of the look say.
    pub coloured: bool,
    /// What is seen in it, if somebody draws with that.
    pub lent: Option<Arc<Lent>>,
}

/// All files, and the windows on the desktop that go through one.
pub struct Shaders {
    all: Vec<((&'static Path, Use), Shader)>,
    /// There as long as every window has to go through a shader.
    plain: Option<Shader>,
    /// Goes through that one.
    wallpaper: Option<Arc<Shaded>>,
    windows: HashMap<(isize, u32), Shown>,
    /// Those that went through one until now.
    left: Vec<Arc<Shaded>>,
    lends: bool,
    refresh: Refresh,
}

struct Shown {
    window: Arc<Shaded>,
    /// What it is to go through instead, as soon as something has come out of that.
    next: Option<Arc<Shaded>>,
    /// What was chosen for the present look of the desktop. There may be a newer one by now.
    output: Option<Output>,
    /// The real frame, and whether its right and its lower side stayed where they were when it last got another size.
    frame: RECT,
    rests: (bool, bool),
}

impl Shaders {
    /// See `load`.
    pub fn new(
        files: impl Iterator<Item = (&'static Path, Use)>,
        lends: bool,
        refresh: &Refresh,
    ) -> Self {
        let mut new = Self {
            refresh: refresh.clone(),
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
    pub fn load(&mut self, files: impl Iterator<Item = (&'static Path, Use)>, lends: bool) {
        let mut before = std::mem::take(&mut self.all);
        for file in files {
            if self.all.iter().any(|(f, _)| *f == file) {
                continue;
            }
            let known = before.iter().position(|(f, _)| *f == file);
            self.all.push(match known {
                Some(at) => before.swap_remove(at),
                None => (
                    file,
                    Shader::new(Some(file.0.into()), file.1, &self.refresh),
                ),
            });
        }
        self.lends = lends;
        for shader in self.all.iter().map(|(_, s)| s).chain(&self.plain) {
            shader.lend(lends);
        }
    }

    /// Decides which output each of `windows` is shown with. Leaves out those that still have to wait for their first
    /// one, and returns them. Those that are `drawn` in another way until then need not wait, but what `turns` knows of
    /// their files does. With `every`, those without a file go through a shader that changes nothing, and otherwise an
    /// active window goes through none that is only for the others: there would be a frame between what is typed and what
    /// is seen. `gaps` tells whose corners are to be filled in their pictures.
    pub fn choose(
        &mut self,
        windows: &mut Vec<Window>,
        monitor: &RECT,
        every: bool,
        turns: &mut Turns,
        drawn: impl Fn(&Window) -> bool,
        mut gaps: impl FnMut(&Window) -> Option<Round>,
    ) -> Vec<HWND> {
        let mut waiting = vec![];
        self.left.clear();
        if !every {
            (self.plain, self.wallpaper) = (None, None);
        } else if self.plain.is_none() {
            let plain = Shader::new(None, Use::Look, &self.refresh);
            self.plain.insert(plain).lend(self.lends);
        }
        if self.all.is_empty() && !every {
            self.windows.clear();
            return waiting;
        }
        // One that is only out of sight is there at once when it comes back.
        self.windows.retain(|known, shown| {
            let now = windows.iter().find(|w| w.id() == *known);
            shown.window.see(now.is_some_and(|w| w.is_on(monitor)));
            now.is_some() || desktop::is_the_same(HWND(known.0 as _), known.1)
        });
        windows.retain_mut(|window| {
            let mut recipe = turns.recipe(window.id(), |numbers| window.colours(numbers));
            // Without a good file, it is as if there were none.
            let find = |file, is_for| {
                let mut all = self.all.iter();
                let found = all.find(|(known, _)| *known == (file, is_for));
                found.map(|(_, shader)| &shader.0).filter(|s| s.works())
            };
            let own = recipe.own.and_then(|own| find(own.file, Use::Change));
            let files = recipe.files.map(|file| find(file?, Use::Look));
            for (file, found) in recipe.files.iter_mut().zip(files) {
                *file = file.filter(|_| found.is_some());
            }
            recipe.own = recipe.own.filter(|_| own.is_some());
            let values = Values {
                scale: window.state.as_ref().map_or(1.0, |s| s.scale()),
                dark: window.state.as_ref().is_some_and(|s| s.dark),
                recipe,
                round: gaps(window),
            };
            let known = self.windows.get(&window.id());
            let last = known
                .map(|shown| &shown.window)
                .filter(|w| w.shader.works());
            // Who draws both already goes on with that, also on the way back.
            let both = last.filter(|w| recipe.part < 1.0 && w.has(recipe.files));
            let home = own.or(both.map(|w| &w.shader)).or(files[1]).or(files[0]);
            let home = home.or(self.plain.as_ref().map(|plain| &plain.0));
            // It leaves only with colours that Windows changes again: that begins with another picture.
            let is_coloured = |s: &&Shown| s.output.as_ref().is_some_and(|o| o.coloured);
            let stays = known.filter(is_coloured).and(last);
            let home = home.or(stays.map(|w| &w.shader));
            let Some(home) = home.cloned() else {
                let left = self.windows.remove(&window.id()).map(|shown| shown.window);
                left.iter().for_each(|window| window.tell(values));
                self.left.extend(left);
                return true;
            };
            // The capture of a window with such a frame is cut off on its left.
            let is_cut = window.state.is_none() && desktop::draws_its_own_frame(window.hwnd);
            if is_cut || desktop::is_secret(window.hwnd) {
                self.windows.remove(&window.id());
                return true;
            }
            let shown = self.windows.entry(window.id());
            let shown = shown.or_insert_with(|| Shown {
                window: home.window(window.hwnd, values),
                next: None,
                output: None,
                frame: window.frame,
                rests: (false, false),
            });
            let is_its = |shaded: &Arc<Shaded>| Arc::ptr_eq(&shaded.shader, &home);
            let next = shown.next.take().filter(is_its);
            if !is_its(&shown.window) {
                let next = next.unwrap_or_else(|| home.window(window.hwnd, values));
                if next.output().is_none() && next.is_coming() {
                    next.tell(values);
                    shown.next = Some(next);
                } else {
                    shown.window = next;
                }
            }
            if shown.next.is_none() || shown.window.has(recipe.files) {
                shown.window.tell(values);
            }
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
            window.output = shown.output.as_ref().map_or(0, |o| o.number);
            let is_coming = shown.output.is_none() && shown.window.is_coming();
            if is_coming || shown.next.is_some() {
                turns.hold(window.id());
            }
            let waits = is_coming && !drawn(window);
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
            dark: false,
            recipe: Recipe::NONE,
            round: None,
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

impl Shader {
    pub fn new(file: Option<PathBuf>, is_for: Use, refresh: &Refresh) -> Self {
        let shared = Arc::new(Shared {
            wake: Signal::new(true),
            new: Mutex::default(),
            broken: AtomicBool::new(false),
            lends: AtomicBool::new(false),
            over: AtomicBool::new(false),
        });
        let worker = Worker {
            shared: shared.clone(),
            files: Loaded::new(file, is_for),
            gpu: None,
            jobs: vec![],
            refresh: refresh.clone(),
            last: 0.0,
        };
        std::thread::spawn(move || worker.run());
        Self(shared)
    }

    fn lend(&self, lends: bool) {
        self.0.lends.store(lends, SeqCst);
    }

    pub fn window(&self, hwnd: HWND, values: Values) -> Arc<Shaded> {
        self.0.window(hwnd, values)
    }
}

impl Shared {
    /// False if nothing more will come out of it.
    fn works(&self) -> bool {
        !self.broken.load(SeqCst) && !self.over.load(SeqCst)
    }

    fn window(self: &Arc<Self>, hwnd: HWND, values: Values) -> Arc<Shaded> {
        let new = Arc::new(Shaded {
            hwnd: hwnd.0 as isize,
            since: Instant::now(),
            shader: self.clone(),
            failed: AtomicBool::new(false),
            seen: AtomicBool::new(true),
            values: Mutex::new(values),
            output: Mutex::default(),
        });
        self.new.lock().unwrap().push(Arc::downgrade(&new));
        self.wake.set();
        new
    }
}

/// Is it worth waiting for the first output of a window that has gone through its shader for so long?
fn is_waited_for(is_hopeless: bool, time: Duration) -> bool {
    !is_hopeless && time < PATIENCE
}

/// How much of a picture is drawn when it came so long ago. The rest is usually filled in the next one.
fn in_use(size: (i32, i32), filled: (i32, i32), time: Duration) -> (i32, i32) {
    if time < FILL { filled } else { size }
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
        let is_hopeless = self.failed.load(SeqCst) || self.shader.broken.load(SeqCst);
        is_waited_for(is_hopeless, self.since.elapsed())
    }

    pub fn see(&self, seen: bool) {
        if self.seen.swap(seen, SeqCst) != seen {
            self.shader.wake.set();
        }
    }

    /// Whether it goes through all of these already.
    fn has(&self, files: [Option<&Path>; 2]) -> bool {
        let own = self.values.lock().unwrap().recipe.files;
        files.iter().all(|f| f.is_none() || own.contains(f))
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
    files: Loaded,
    gpu: Option<Gpu>,
    jobs: Vec<Job>,
    refresh: Refresh,
    /// The time for which it has drawn last because that has gone on.
    last: f64,
}

/// The files that a worker draws with.
struct Loaded {
    /// Its own one.
    source: Source,
    is_for: Use,
    program: Option<Program>,
    /// Those that some window comes from or goes to. Whoever has one as his own says what is wrong with it.
    others: Vec<(&'static Path, Source, Option<Program>)>,
    /// What they are told now, in seconds.
    time: f32,
}

/// A file on the device of a worker.
struct Program {
    shader: ID3D11PixelShader,
    /// Whether what it draws changes by itself, and whether it does the change to and from windows without a file.
    uses_time: bool,
    uses_amount: bool,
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
    /// As they were told last.
    values: Values,
    /// This and all below is of the present device.
    capture: Option<Capture>,
    /// Are there only few pictures?
    rests: bool,
    canvas: Option<Canvas>,
    /// With its size, which is not always that of the picture.
    drawn: Option<(Picture, Values, (i32, i32))>,
    /// What it looked like when the change with this seed began, for the file that draws that.
    old: Option<(f32, Sheet)>,
    /// When the picture came.
    since: Instant,
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    values: Option<ID3D11Buffer>,
    /// Lets something of what was there before be seen.
    mixes: Option<ID3D11BlendState>,
    /// `COLOURS`, if it is needed.
    colours: Option<ID3D11PixelShader>,
}

/// For pictures of one size.
struct Canvas {
    output: Output,
    /// The captured one is larger than what is in use of it.
    picture: Sheet,
    /// What is shown next.
    back: Sheet,
    /// For a file that draws a change: what has not got its colours yet, and what the window will be like.
    between: Option<[Sheet; 2]>,
}

impl Worker {
    fn run(mut self) {
        loop {
            // A new picture never waits for the next frame.
            let is_next = if self.files.use_time() && self.jobs.iter().any(Job::is_seen) {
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
            let new = std::mem::take(&mut *self.shared.new.lock().unwrap());
            let new = new.iter().filter_map(Weak::upgrade);
            self.jobs.extend(new.map(|window| Job::new(&window)));
            // Only once for each round, so that every file is there that they name.
            self.jobs.retain_mut(|job| {
                let window = job.window.upgrade();
                let values = window.map(|w| *w.values.lock().unwrap());
                job.values = values.unwrap_or(job.values);
                values.is_some()
            });
            // When this will be seen: it is on the stage with the next frame. Drawn for the same time again, it would be the same.
            let time = self.refresh.shows(|period| refresh::now() + 3.0 * period);
            let time = time.unwrap_or_else(refresh::now);
            self.files.time = refresh::since_start(time);
            let goes_on = is_next && time > self.last + SOONEST;
            if goes_on {
                self.last = time;
            }
            let again = self.load() || goes_on;
            if let Err(e) = self.draw(again) {
                let source = &mut self.files.source;
                source.complain(format!("{}: {e}", source.name()));
                self.gpu = None;
                self.files.others.clear();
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
            if let Err(e) = job.draw(gpu, &self.files, &self.shared, again) {
                unsafe { gpu.device.GetDeviceRemovedReason()? };
                job.forget();
                said = Some(e);
            }
        }
        if let Some(e) = said {
            let what = format!("cannot draw a window through a shader: {e}");
            self.files.source.complain(what);
        }
        Ok(())
    }

    /// Reads its file if it has changed, and those that its windows need besides. If a new one is no good, the last good
    /// one stays. True when there is another one.
    fn load(&mut self) -> bool {
        let Some(new) = self.files.source.read() else {
            return self.load_others();
        };
        let new = new.and_then(|compiled| {
            self.take(&compiled)
                .map_err(|e| format!("{}: {e}", self.files.source.name()))
        });
        let error = match new {
            Ok(()) => {
                self.shared.broken.store(false, SeqCst);
                self.load_others();
                return true;
            }
            Err(e) => e,
        };
        self.files.source.complain(error);
        if self.gpu.is_none() {
            self.give_up();
        }
        self.load_others()
    }

    /// On the device that there is, if there is one.
    fn take(&mut self, own: &Compiled) -> Result<()> {
        let is_for = self.files.is_for;
        let gpu = self.gpu.take().map_or_else(|| Gpu::new(is_for), Ok)?;
        let program = Program::new(own, &gpu.device);
        self.gpu = Some(gpu);
        self.files.program = Some(program?);
        Ok(())
    }

    fn load_others(&mut self) -> bool {
        let Some(gpu) = &self.gpu else {
            return false;
        };
        let recipes = self.jobs.iter().map(|job| &job.values.recipe);
        let all = recipes.flat_map(|r| r.files.into_iter().chain([r.own.and_then(|o| o.old.0)]));
        let all: Vec<&Path> = all.flatten().filter(|f| !self.files.is_own(f)).collect();
        let others = &mut self.files.others;
        others.retain(|(file, ..)| all.contains(file));
        for file in all {
            if others.iter().all(|(known, ..)| *known != file) {
                others.push((file, Source::new(Some(file.into()), DECLARATIONS), None));
            }
        }
        let mut again = false;
        for (_, source, program) in others {
            if let Some(Ok(new)) = source.read()
                && let Ok(new) = Program::new(&new, &gpu.device)
            {
                (*program, again) = (Some(new), true);
            }
        }
        again
    }

    /// Until there is another file.
    fn give_up(&mut self) {
        self.jobs.iter_mut().for_each(Job::forget);
        self.shared.broken.store(true, SeqCst);
        CHANGED.set();
    }
}

impl Loaded {
    fn new(file: Option<PathBuf>, is_for: Use) -> Self {
        let declarations = match is_for {
            Use::Look => DECLARATIONS,
            Use::Change => resize::SORT.declarations,
        };
        Self {
            source: Source::new(file, declarations),
            is_for,
            program: None,
            others: vec![],
            time: 0.0,
        }
    }

    /// Is this the one for the look of windows that it is there for?
    fn is_own(&self, file: &Path) -> bool {
        self.is_for == Use::Look && self.source.file.as_deref() == Some(file)
    }

    fn find(&self, file: Option<&Path>) -> Option<&Program> {
        let file = file?;
        if self.is_own(file) {
            return self.program.as_ref();
        }
        let (.., program) = self.others.iter().find(|(known, ..)| *known == file)?;
        program.as_ref()
    }

    fn use_time(&self) -> bool {
        let own = self.program.iter().filter(|_| self.is_for == Use::Look);
        let mut all = own.chain(self.others.iter().filter_map(|(.., p)| p.as_ref()));
        all.any(|program| program.uses_time)
    }
}

impl Program {
    fn new(compiled: &Compiled, device: &ID3D11Device) -> Result<Self> {
        Ok(Self {
            shader: compiled.shader(device)?,
            uses_time: compiled.uses_time,
            uses_amount: compiled.uses_amount,
        })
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
    fn new(window: &Arc<Shaded>) -> Self {
        Self {
            window: Arc::downgrade(window),
            values: *window.values.lock().unwrap(),
            capture: None,
            rests: false,
            canvas: None,
            drawn: None,
            old: None,
            since: Instant::now(),
        }
    }

    /// Whether somebody still has it and it is in sight. `Shaded::see` wakes the thread when it comes back.
    fn is_seen(&self) -> bool {
        let window = self.window.upgrade();
        window.is_some_and(|window| window.seen.load(SeqCst))
    }

    fn draw(&mut self, gpu: &Gpu, files: &Loaded, shared: &Arc<Shared>, again: bool) -> Result<()> {
        let Some(window) = self.window.upgrade() else {
            return Ok(());
        };
        let capture = self.capture.get_or_insert_with(|| {
            let (shared, hwnd) = (shared.clone(), HWND(window.hwnd as _));
            Capture::new(&gpu.device, hwnd, EVERY_FRAME, Wanted::Nothing, move || {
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
        let size = in_use(picture.size, picture.filled, self.since.elapsed());
        let now = (picture, self.values, size);
        let is_out = !window.seen.load(SeqCst) && self.drawn.is_some();
        if self.rests != is_out {
            capture.set_every(if is_out { RARELY } else { EVERY_FRAME });
            self.rests = is_out;
        }
        // One that is out goes on with new contents, or it would come back with those of long ago, perhaps in another size.
        let has_these = |d: &(Picture, Values, _)| d.0 == now.0 && d.2 == now.2;
        let is_done = match is_out {
            true => self.drawn.as_ref().is_some_and(has_these),
            false => !again && self.drawn.as_ref() == Some(&now),
        };
        if is_done {
            return Ok(());
        }
        let lends = shared.lends.load(SeqCst);
        let own = self.values.recipe.own;
        let own = own.filter(|_| files.is_for == Use::Change);
        let is_same = |c: &Canvas| {
            let Output { lent, coloured, .. } = &c.output;
            c.output.size == size && lent.is_some() == lends && *coloured == own.is_some()
        };
        let known = self.canvas.take().filter(is_same);
        let is_new = known.is_none();
        let canvas = known.map_or_else(|| Canvas::new(&gpu.device, size, lends, own.is_some()), Ok);
        let canvas = self.canvas.insert(canvas?);
        // One that has jumped to a larger size may have its new contents already. Until it is drawn in that size, the
        // old ones are to be seen.
        if is_new || now.0.all == size {
            gpu.take(canvas, &now.0, now.1.round)?;
            self.old = match (own, self.old.take()) {
                (None, _) => None,
                (Some(own), Some(old)) if old.0 == own.seed => Some(old),
                (Some(own), _) => {
                    let old = Sheet::new(&gpu.device, size)?;
                    if is_new {
                        gpu.look(files, canvas, &now.1, own.old, &old)?;
                    } else {
                        gpu.keep(canvas, &old)?; // It is on the way from another one.
                    }
                    Some((own.seed, old))
                }
            };
            gpu.draw(files, canvas, &now.1, self.old.as_ref().map(|(_, old)| old))?;
            if is_new {
                window.put(Some(canvas.output.clone()));
            }
        }
        self.drawn = Some(now);
        Ok(())
    }

    /// The window is drawn as without a shader.
    fn forget(&mut self) {
        (self.capture, self.canvas, self.drawn, self.old) = (None, None, None, None);
        self.rests = false;
        if let Some(window) = self.window.upgrade() {
            window.put(None);
        }
    }
}

impl Gpu {
    fn new(is_for: Use) -> Result<Self> {
        let colours = || {
            let compiled = Compiled::new(COLOURS.as_bytes(), "colours", "");
            compiled.map_err(|e| Error::new(E_FAIL, e))
        };
        let mixes = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_BLEND_FACTOR,
            DestBlend: D3D11_BLEND_INV_BLEND_FACTOR,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_BLEND_FACTOR,
            DestBlendAlpha: D3D11_BLEND_INV_BLEND_FACTOR,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mixes = D3D11_BLEND_DESC {
            RenderTarget: [mixes; 8],
            ..Default::default()
        };
        let mut made = None;
        unsafe {
            let (device, context, values) = begin()?;
            device.CreateBlendState(&mixes, Some(&mut made))?;
            let colours = match is_for {
                Use::Look => None,
                Use::Change => Some(colours()?.shader(&device)?),
            };
            Ok(Self {
                device,
                context,
                values,
                mixes: made,
                colours,
            })
        }
    }

    /// Draws a window with the picture that its canvas has taken, and shows it. `old` is what it was like, for a file that
    /// draws a change.
    fn draw(
        &self,
        files: &Loaded,
        canvas: &Canvas,
        values: &Values,
        old: Option<&Sheet>,
    ) -> Result<()> {
        let recipe = &values.recipe;
        if let (Some(own), Some(old), Some([_, new]), Some(program)) =
            (recipe.own, old, &canvas.between, &files.program)
        {
            self.look(files, canvas, values, (recipe.files[1], own.colours), new)?;
            let numbers = resize::numbers(
                (own.progress, own.seed),
                (values.scale, recipe.active, values.dark),
                [canvas.back.size, old.size, new.size],
            );
            let from = [old.from.clone(), new.from.clone()];
            self.pass(&program.shader, &from, &canvas.back, &numbers, 1.0);
        } else {
            self.mix(files, canvas, values);
        }
        unsafe {
            if let Some(lent) = &canvas.output.lent {
                lent.put(&self.context, &canvas.back.texture)?;
            }
            canvas.output.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    /// What comes out of the files of a window, one over the other.
    fn mix(&self, files: &Loaded, canvas: &Canvas, values: &Values) {
        let Recipe {
            files: both, part, ..
        } = values.recipe;
        let (picture, back) = (&canvas.picture, &canvas.back);
        let (below, above, part) = match both.map(|file| files.find(file)) {
            [from, Some(to)] => (from, Some(to), part),
            [from, None] => (None, from, 1.0 - part),
        };
        let copy = || unsafe { self.context.CopyResource(&back.texture, &picture.texture) };
        let Some(above) = above else {
            return copy();
        };
        // It is seen as much as it says itself.
        let is_alone = below.is_none() && above.uses_amount;
        if part < 1.0 && !is_alone {
            match below {
                Some(below) => self.through(below, files.time, values, 1.0, (picture, back), 1.0),
                None => copy(),
            }
        }
        let (amount, much) = if is_alone { (part, 1.0) } else { (1.0, part) };
        self.through(above, files.time, values, amount, (picture, back), much);
    }

    /// Fills `to` with what the picture of a window looks like after a file and with other colours.
    fn look(
        &self,
        files: &Loaded,
        canvas: &Canvas,
        values: &Values,
        (file, colours): (Option<&Path>, Mixture),
        to: &Sheet,
    ) -> Result<()> {
        let (Some([between, _]), Some(shader)) = (&canvas.between, &self.colours) else {
            return Err(E_NOTIMPL.into());
        };
        let from = match files.find(file) {
            Some(program) => {
                self.through(
                    program,
                    files.time,
                    values,
                    1.0,
                    (&canvas.picture, between),
                    1.0,
                );
                between
            }
            None => &canvas.picture,
        };
        let from = [from.from.clone()];
        self.pass(shader, &from, to, colours.0.as_flattened(), 1.0);
        Ok(())
    }

    /// Draws with a file for the look of windows, of which `amount` is to be seen. For `much`, see `pass`.
    fn through(
        &self,
        program: &Program,
        time: f32,
        values: &Values,
        amount: f32,
        (from, to): (&Sheet, &Sheet),
        much: f32,
    ) {
        let numbers = [
            time,
            values.scale,
            to.size.0 as f32,
            to.size.1 as f32,
            // The background in Windows Terminal: black.
            0.0,
            0.0,
            0.0,
            1.0,
            values.recipe.active,
            values.dark as u8 as f32,
            amount,
        ];
        let from = [from.from.clone()];
        self.pass(&program.shader, &from, to, &numbers, much);
    }

    /// Lays so `much` of what a shader makes of the pictures `from` over what is in `to`. All of it is 1.
    fn pass(
        &self,
        shader: &ID3D11PixelShader,
        from: &[Option<ID3D11ShaderResourceView>],
        to: &Sheet,
        numbers: &[f32],
        much: f32,
    ) {
        let all = D3D11_VIEWPORT {
            Width: to.size.0 as f32,
            Height: to.size.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let context = &self.context;
        let mixes = self.mixes.as_ref().filter(|_| much < 1.0);
        fill(context, &self.values, numbers);
        unsafe {
            // It has to be bound again after each `Present`, and before what may have been drawn into until now.
            context.OMSetRenderTargets(Some(std::slice::from_ref(&to.to)), None);
            context.OMSetBlendState(mixes, Some(&[much; 4]), u32::MAX);
            context.RSSetViewports(Some(&[all]));
            context.PSSetShader(shader, None);
            context.PSSetShaderResources(0, Some(from));
            context.Draw(3, 0);
        }
    }

    /// Fills what is missing of it if Windows has cut it `round`.
    fn take(&self, canvas: &Canvas, picture: &Picture, round: Option<Round>) -> Result<()> {
        let size = canvas.output.size;
        let (from, to) = (picture.texture()?, &canvas.picture.texture);
        let copy = |(x, y): (i32, i32), (left, top): (i32, i32), (across, down): (i32, i32)| {
            let part = D3D11_BOX {
                left: left as u32,
                top: top as u32,
                front: 0,
                right: (left + across) as u32,
                bottom: (top + down) as u32,
                back: 1,
            };
            let (x, y) = (x as u32, y as u32);
            unsafe {
                self.context
                    .CopySubresourceRegion(to, 0, x, y, 0, &from, 0, Some(&part))
            };
        };
        copy((0, 0), (0, 0), size);
        let missing = round.map(|round| round.missing(size));
        for patch in missing.iter().flatten() {
            let ((x, y), (right, down)) = (patch.at, patch.from);
            copy(patch.at, (x + right, y + down), patch.size);
        }
        Ok(())
    }

    /// Copies what is shown now.
    fn keep(&self, canvas: &Canvas, to: &Sheet) -> Result<()> {
        unsafe {
            let shown: ID3D11Texture2D = canvas.output.chain.GetBuffer(1)?;
            self.context.CopyResource(&to.texture, &shown);
        }
        Ok(())
    }
}

/// A device, all set for drawing but for the shader, and the buffer for its numbers.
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
    fn new(device: &ID3D11Device, size: (i32, i32), lends: bool, coloured: bool) -> Result<Self> {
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
        let sheet = || Sheet::new(device, size);
        let between = coloured.then(|| Ok::<_, Error>([sheet()?, sheet()?]));
        let mut to = None;
        unsafe {
            let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(device, &chain, None)?;
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            device.CreateRenderTargetView(&back, None, Some(&mut to))?;
            let number = LAST.fetch_add(1, SeqCst) + 1;
            let lent = lends.then(|| Lent::new(device, &back)).transpose()?;
            Ok(Self {
                output: Output {
                    chain,
                    size,
                    number,
                    coloured,
                    lent: lent.map(Arc::new),
                },
                picture: sheet()?,
                back: Sheet {
                    texture: back,
                    from: None,
                    to,
                    size,
                },
                between: between.transpose()?,
            })
        }
    }
}

/// Compiled from a file, for any device.
pub struct Compiled {
    code: ID3DBlob,
    /// Of the numbers that files for the look of windows are given: whether the picture changes by itself, and whether it
    /// depends on how much of that is to be seen.
    uses_time: bool,
    uses_amount: bool,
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
        let buffers = buffers(&code).map_err(|e| format!("{name}: {e}"))?;
        // HLSL has buffers of its own, `$Globals` and `$Params`, for what is neither in one of the file nor `static`. They
        // can also take the place at b0, and then it is not the fault of the others that they are not there.
        let plain = buffers.iter().filter(|b| b.name.starts_with('$'));
        let plain: Vec<_> = plain.flat_map(|b| &b.used).map(|n| &*n.name).collect();
        if !plain.is_empty() {
            return Err(format!(
                "{name}: these only get their values with \"static const\" in front, outside of functions: {}",
                plain.join(", ")
            ));
        }
        let others = buffers.iter().filter(|b| !b.is_at_b0 && !b.used.is_empty());
        let others: Vec<_> = others.map(|b| &*b.name).collect();
        if !others.is_empty() {
            return Err(format!(
                "{name}: only the buffer at register(b0) gets values, but not {}",
                others.join(", ")
            ));
        }
        let uses = |at| buffers.iter().flat_map(|b| &b.used).any(|n| n.at == at);
        let (uses_time, uses_amount) = (uses(TIME), uses(AMOUNT));
        Ok(Self {
            code,
            uses_time,
            uses_amount,
        })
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

/// What a shader reads numbers from.
struct Buffer {
    name: String,
    /// It is the one that gets values.
    is_at_b0: bool,
    /// Those of its numbers that make a difference.
    used: Vec<Number>,
}

struct Number {
    name: String,
    /// In bytes, from the beginning of the buffer.
    at: u32,
}

fn buffers(code: &ID3DBlob) -> Result<Vec<Buffer>> {
    let code = bytes(code);
    let (mut shader, iid) = (None::<ID3D11ShaderReflection>, ID3D11ShaderReflection::IID);
    let text = |name: PCSTR| {
        let name = (!name.is_null()).then(|| unsafe { name.as_bytes() });
        String::from_utf8_lossy(name.unwrap_or_default()).into_owned()
    };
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
        // Pictures can have the same names as buffers, so these cannot be looked up by name.
        let mut first = None;
        for i in 0..desc.BoundResources {
            let mut known = D3D11_SHADER_INPUT_BIND_DESC::default();
            shader.GetResourceBindingDesc(i, &mut known)?;
            if known.Type == D3D_SIT_CBUFFER && known.BindPoint == 0 {
                first = Some(text(known.Name));
            }
        }
        let buffers = (0..desc.ConstantBuffers).map(|i| {
            let buffer = shader.GetConstantBufferByIndex(i).ok_or(Error::empty())?;
            let mut known = D3D11_SHADER_BUFFER_DESC::default();
            buffer.GetDesc(&mut known)?;
            let mut used = vec![];
            for i in 0..known.Variables {
                let number = buffer.GetVariableByIndex(i).ok_or(Error::empty())?;
                let mut known = D3D11_SHADER_VARIABLE_DESC::default();
                number.GetDesc(&mut known)?;
                if known.uFlags & D3D_SVF_USED.0 as u32 != 0 {
                    used.push(Number {
                        name: text(known.Name),
                        at: known.StartOffset,
                    });
                }
            }
            let name = text(known.Name);
            Ok(Buffer {
                is_at_b0: known.Type == D3D_CT_CBUFFER && first.as_ref() == Some(&name),
                name,
                used,
            })
        });
        buffers.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::act;

    fn read(name: &str, source: &str) -> std::result::Result<Compiled, String> {
        Compiled::new(source.as_bytes(), &format!("{name}.hlsl"), DECLARATIONS)
    }

    fn body(text: &str) -> String {
        format!(
            "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target\n{{\n{text}\n}}\n"
        )
    }

    #[test]
    fn waits_for_the_first_output_but_not_for_ever() {
        let waits = |ms| is_waited_for(false, Duration::from_millis(ms));
        assert!(waits(0) && waits(499) && !waits(500));
        assert!(!is_waited_for(true, Duration::ZERO));
    }

    #[test]
    fn only_a_window_in_sight_is_drawn_with_every_frame() {
        let shared = Arc::new(Shared {
            wake: Signal::new(true),
            new: Mutex::default(),
            broken: AtomicBool::new(false),
            lends: AtomicBool::new(false),
            over: AtomicBool::new(false),
        });
        let values = Values {
            scale: 1.0,
            dark: false,
            recipe: Recipe::NONE,
            round: None,
        };
        let window = shared.window(HWND::default(), values);
        let job = Job::new(&window);
        assert!(job.is_seen());
        shared.wake.clear();
        window.see(false);
        assert!(!job.is_seen());
        // It does not wait for the next look at the file when it comes back.
        shared.wake.clear();
        window.see(true);
        assert!(job.is_seen() && shared.wake.is_set());
        drop(window);
        assert!(!job.is_seen());
    }

    #[test]
    fn draws_a_picture_that_is_not_filled_if_there_is_no_other_one() {
        let (size, filled) = ((800, 600), (500, 600));
        let part = |ms| in_use(size, filled, Duration::from_millis(ms));
        assert_eq!([0, 39, 40, 500].map(part), [filled, filled, size, size]);
    }

    #[test]
    fn knows_which_shaders_change_by_themselves() {
        for (text, wanted) in [
            (
                "return redrawn_picture.Sample(redrawn_smooth, uv) * redrawn_amount;",
                false,
            ),
            (
                "return redrawn_picture[at.xy] * redrawn_active * redrawn_dark * redrawn_scale / redrawn_size.x;",
                false,
            ),
            (
                "return redrawn_picture.Sample(redrawn_smooth, uv) * sin(redrawn_time);",
                true,
            ),
            ("float unused = redrawn_time; return redrawn_active;", false),
        ] {
            let read = read("time", &body(text)).map_err(|e| format!("{text}: {e}"));
            let read = read.unwrap();
            assert_eq!(read.uses_time, wanted, "{text}");
            assert_eq!(read.uses_amount, text.contains("redrawn_amount"), "{text}");
        }
        assert!(read("mark", &format!("\u{feff}{}", body("return 1;"))).is_ok());
    }

    #[test]
    fn the_examples_are_good() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/examples/shaders");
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
        let dim = include_bytes!("../../../docs/examples/shaders/dim.hlsl");
        let dim = Compiled::new(dim, "dim.hlsl", DECLARATIONS);
        assert!(dim.unwrap().uses_amount);
        assert!(Compiled::new(COLOURS.as_bytes(), "colours", "").is_ok());
    }

    /// Otherwise they are only compiled when there is something to draw.
    #[test]
    fn the_corners_are_good() {
        for sort in [act::SORT, resize::SORT] {
            compile(sort.corners, "corners", s!("vs_5_0")).unwrap();
        }
    }

    /// What is in front of the files of each sort.
    const ALL: [(&str, &str); 3] = [
        ("shader", DECLARATIONS),
        ("act", act::SORT.declarations),
        ("resize", resize::SORT.declarations),
    ];

    /// Also those that were given to files before all of these began with `redrawn_`.
    #[test]
    fn files_can_use_any_other_name() {
        let names = "Picture Smooth Time Scale Size Black Active Dark Amount Window Numbers Progress Closing Screen From \
            To Radius Opacity Place Full Edges BareSize Seed Colours Dressed Bare Coloured Take Contents Old New OldSize \
            NewSize";
        let numbers = names
            .split_whitespace()
            .map(|name| format!("static const float {name} = 1;\n"));
        // Only the same parameters make these the same functions.
        let functions = "
            float4 Window(float2 uv) { return 1; }
            float4 Contents(float2 uv) { return 1; }
            float4 Coloured(float4 color) { return color; }
            float4 Take(Texture2D from, float2 size, float2 at) { return from[at / size]; }
            ";
        let numbers = (numbers.collect(), names.replace(' ', " + "));
        let functions = (functions.to_string(), "Window(uv) + Contents(uv)".into());
        for (sort, declarations) in ALL {
            for (own, used) in [&numbers, &functions] {
                let source = own.clone() + &body(&format!("return {used};"));
                if let Err(e) = Compiled::new(source.as_bytes(), sort, declarations) {
                    panic!("{e}");
                }
            }
        }
    }

    /// The names of all buffers, and what else a file cannot call something of its own because of these declarations, but
    /// for those with `redrawn_` or `_redrawn_` in front.
    fn taken(declarations: &str) -> Vec<&str> {
        let words = declarations.split(|c: char| !c.is_alphanumeric() && c != '_');
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        let is_buffer = |word: &str| words.windows(2).any(|pair| pair == ["cbuffer", word]);
        let can_be_used = |word: &str, declarations| {
            let source = format!("static const float {word} = 1;\n{}", body("return 1;"));
            Compiled::new(source.as_bytes(), "taken", declarations).is_ok()
        };
        let others = words.iter().copied();
        let others = others.filter(|w| !w.starts_with("redrawn_") && !w.starts_with("_redrawn_"));
        others
            .filter(|word| {
                is_buffer(word) || can_be_used(word, "") && !can_be_used(word, declarations)
            })
            .collect()
    }

    #[test]
    fn all_names_for_files_begin_with_redrawn() {
        let without = "
            Texture2D A : register(t0);
            SamplerState B;
            cbuffer C : register(b0) { float D; float2 E, F[3]; };
            static const float G = 1, __redrawn_two = 2, redrawn = 3, redrawn_good = 4, _redrawn_good = 5;
            float4 H(float2 no) { float neither = no.x; return neither; }
            ";
        assert_eq!(
            taken(without).join(" "),
            "A B C D E F G __redrawn_two redrawn H"
        );
        for (sort, declarations) in ALL {
            assert_eq!(taken(declarations), [""; 0], "{sort}");
        }
    }

    /// For HLSL their values come from outside, and nobody gives them any.
    #[test]
    fn says_which_numbers_do_not_get_their_values() {
        let own = "
            float Speed = 0.4;
            const float2 Strength = 2;
            uniform float3 Tint[2];
            float Unused = 1;
            static const float Good = 3;
            ";
        let used = "return Speed * Strength.y * Tint[1].x * Good";
        // HLSL puts the others in the place of this one, and `Time` gets no value, but that is not what is wrong.
        let terminal = ("cbuffer Settings { float Time; };", " * Time;");
        for (sort, declarations) in ALL {
            for (before, after) in [("", ";"), terminal] {
                let source = format!("{before}{own}{}", body(&format!("{used}{after}")));
                let error = Compiled::new(source.as_bytes(), sort, declarations).err();
                let error = error.unwrap_or_default();
                let is_good = error.starts_with(sort) && error.ends_with(": Speed, Strength, Tint");
                assert!(
                    is_good && error.contains("static const"),
                    "{sort}: {error:?}"
                );
            }
        }
        // Nothing is wrong with a picture that does not depend on them.
        let moves = read(
            "moves",
            &format!("{own}{}", body("return sin(redrawn_time);")),
        );
        assert!(moves.unwrap().uses_time);
    }

    #[test]
    fn only_the_buffer_at_b0_gets_values() {
        let settings = "cbuffer Settings { float Time; float Scale; };";
        let first = "cbuffer Settings : register(b0) { float Time; float Scale; };";
        let second = "cbuffer Settings : register(b1) { float Time; float Scale; };";
        // Written before the other one, and with the same name as a picture.
        let mine = "Texture2D Mine; cbuffer Mine : register(b1) { float No; float Speed = 0.4; };";
        let more = "cbuffer More { float Speed = 0.4; };";
        let many = "StructuredBuffer<float4> Many;";
        let moves = body("return sin(Time);");
        let speed = body("return sin(Time) * Speed;");
        let given = speed.replace("TEXCOORD", "TEXCOORD, uniform float Speed");
        for (source, wanted) in [
            (format!("{settings}{moves}"), None),
            (format!("{mine}{first}{moves}"), None),
            (
                format!("{mine}{first}{speed}"),
                Some("register(b0) gets values, but not Mine"),
            ),
            (format!("{settings}{more}{speed}"), Some("but not More")),
            (format!("{second}{moves}"), Some("but not Settings")),
            (
                format!("{settings}{many}{}", body("return Many[0] * Time;")),
                Some("but not Many"),
            ),
            (
                format!("{settings}{given}"),
                Some("outside of functions: Speed"),
            ),
            (
                format!("{first}{given}"),
                Some("outside of functions: Speed"),
            ),
        ] {
            match (read("mine", &source), wanted) {
                (Ok(read), None) => assert!(read.uses_time, "{source}"),
                (Err(e), Some(wanted)) => assert!(e.ends_with(wanted), "{source}: {e}"),
                (read, _) => panic!("{source}: {:?}", read.err()),
            }
        }
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (name, text, wanted) in [
            (
                "name",
                body("return redrawn_pictures[at.xy];"),
                "name.hlsl(3,8",
            ),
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
            let read = read.unwrap();
            assert_eq!(
                (read.uses_time, read.uses_amount),
                (wanted, false),
                "{text}"
            );
        }
    }
}
