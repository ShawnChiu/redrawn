//! An HLSL file of the user's that draws a whole window, with its corners, its border and its shadow and anywhere on the
//! screen, while it opens, closes or goes to another place.
use crate::contents::Contents;
use crate::files::{Sheet, Sort, Tools, seed, surface};
use crate::look::{Act, Colors, Form, State};
use crate::overlay::size;
use crate::shadow;
use crate::turn::Id;
use redrawn_config::mixture::Mixture;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use windows::UI::Composition::CompositionDrawingSurface;
use windows::Win32::Foundation::{E_FAIL, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::DirectComposition::*;
use windows::core::{Error, Interface, Result};

/// What a file is told about a window that is on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doing {
    pub act: Act,
    /// How much of the way is done. Of a window that opens or closes, how far it is open.
    pub progress: f32,
    /// In seconds, since it began.
    pub time: f32,
    /// Where it was then, and where it really is.
    pub from: RECT,
    pub to: RECT,
}

pub const SORT: Sort = Sort {
    declarations: DECLARATIONS,
    corners: CORNERS,
    before: DRESS,
};

macro_rules! numbers {
    () => {
        "
cbuffer _redrawn_cbuffer : register(b0)
{
    float redrawn_progress; float redrawn_elapsed; float redrawn_closing; float redrawn_scale;
    float2 redrawn_size; float2 redrawn_screen;
    float4 redrawn_from; float4 redrawn_to;
    float redrawn_active; float redrawn_dark; float redrawn_radius; float _redrawn_opacity;
    float2 _redrawn_place; float2 _redrawn_full;
    float4 _redrawn_edges;
    float2 _redrawn_bare_size; float redrawn_seed;
    float4 _redrawn_colours[3];
};
"
    };
}

/// What DWM does with a colour matrix, see `Mixture::matrix`.
macro_rules! coloured {
    () => {
        "
float4 _redrawn_coloured(float4 color)
{
    float3 to = float3(dot(_redrawn_colours[0], color), dot(_redrawn_colours[1], color), dot(_redrawn_colours[2], color));
    return float4(saturate(to), color.a);
}
"
    };
}

/// `_redrawn_full` is how large the window is in `_redrawn_dressed`, and `_redrawn_edges` is how far its shadow goes
/// beyond it.
const DECLARATIONS: &str = concat!(
    "
Texture2D _redrawn_dressed : register(t0);
Texture2D _redrawn_bare : register(t1);
SamplerState _redrawn_smooth : register(s0);",
    numbers!(),
    coloured!(),
    "
float4 _redrawn_take(Texture2D from, float2 size, float2 at)
{
    // No number is exact to its last digit, and a pixel is to stay what it is.
    float2 middle = floor(at) + 0.5;
    at = abs(at - middle) < 0.01 ? middle : at;
    return from.SampleLevel(_redrawn_smooth, at / size, 0);
}
float4 redrawn_window(float2 uv)
{
    float2 at = uv * _redrawn_full + _redrawn_edges.xy;
    float2 size = _redrawn_full + _redrawn_edges.xy + _redrawn_edges.zw;
    return any(at <= 0) || any(at >= size) ? 0 : _redrawn_take(_redrawn_dressed, size, at);
}
float4 redrawn_contents(float2 uv)
{
    if (any(uv <= 0) || any(uv >= 1))
        return 0;
    float2 at = min(uv * _redrawn_full, _redrawn_bare_size - 0.5);
    return _redrawn_coloured(_redrawn_take(_redrawn_bare, _redrawn_bare_size, at)) * _redrawn_opacity;
}
#line 1
"
);

/// One triangle that covers the screen, in which `uv` is seen from the place of the window.
const CORNERS: &str = concat!(
    numbers!(),
    "
void main(uint i : SV_VertexID, out float4 at : SV_Position, out float2 uv : TEXCOORD)
{
    float2 corner = float2((i << 1) & 2, i & 2);
    at = float4(corner * float2(2, -2) + float2(-1, 1), 0, 1);
    uv = (corner * redrawn_screen - _redrawn_place) / redrawn_size;
}"
);

/// Puts all that a window wears around its contents. `Corners` and `Shadow` are those of a small one. `Cut` pixels at each
/// end of it are as they are, and what is between them goes on as far as it takes.
const DRESS: &str = concat!(
    "
Texture2D Bare : register(t0);
Texture2D Corners : register(t1);
Texture2D Shadow : register(t2);
SamplerState Smooth : register(s0);
cbuffer Numbers : register(b0)
{
    float2 Size; float2 BareSize;
    float4 Edges;
    float4 Top; float4 Bottom;
    float2 ShadowSize; float ShadowCut; float Cut;
    float4 _redrawn_colours[3];
    float Opacity;
};",
    coloured!(),
    "
float4 main(float4 all : SV_Position) : SV_Target
{
    float2 at = all.xy - Edges.xy;
    float2 near = Edges.xy + min(ShadowCut, floor(Size / 2)), far = Edges.zw + min(ShadowCut, floor(Size / 2));
    float2 end = Size + Edges.xy + Edges.zw;
    float2 between = near + (all.xy - near) * (ShadowSize - near - far) / max(end - near - far, 1);
    float2 from = all.xy < near ? all.xy : all.xy >= end - far ? ShadowSize - (end - all.xy) : between;
    float4 color = Shadow.SampleLevel(Smooth, from / ShadowSize, 0);
    if (any(at < 0) || any(at >= Size))
        return color;

    float2 half_ = min(Cut, floor(Size / 2));
    float2 corner = at < half_ ? at : at >= Size - half_ ? 2 * Cut - (Size - at) : Cut - 1;
    // How much of the pixel belongs to the contents, and how much to the whole window.
    float2 parts = Corners[corner].rg;
    float4 border = lerp(Top, Bottom, at.y / Size.y);
    border *= parts.x < 1 ? max(parts.y - parts.x, 0) / (1 - parts.x) : 0;
    color = border + color * (1 - border.a);

    float4 inside = _redrawn_coloured(Bare[min(at, BareSize - 1)]) * Opacity * parts.x;
    return inside + color * (1 - inside.a);
}"
);

/// All that a window wears, for any size of it.
pub struct Suit {
    /// How much of each pixel belongs to its contents (red) and to all of it (green), as in a tiny window. That is as large
    /// as two of `cut`.
    corners: Sheet,
    cut: i32,
    /// Those of its border.
    colors: Colors,
    /// That goes so far beyond the window, and so far into it before it can be stretched.
    shadow: Sheet,
    edges: [f32; 4],
    shadow_cut: f32,
}

impl Suit {
    pub fn new(
        device: &ID3D11Device,
        (corners, cut): &(Vec<u8>, i32),
        colors: Colors,
        shadow: Option<&shadow::Picture>,
    ) -> Result<Self> {
        let shadow_size = shadow.map_or((1, 1), |s| (s.size[0] as i32, s.size[1] as i32));
        Ok(Self {
            corners: Sheet::of(device, (2 * cut, 2 * cut), corners)?,
            cut: *cut,
            colors,
            shadow: Sheet::of(device, shadow_size, shadow.map_or(&[0; 4], |s| &s.bgra))?,
            edges: shadow.map_or([0.0; 4], |s| s.margin),
            shadow_cut: shadow.map_or(0.0, |s| s.cut),
        })
    }
}

/// How a window is drawn in one frame.
pub struct Scene {
    pub doing: Doing,
    /// Where it is seen, but for what the file does.
    pub place: RECT,
    pub monitor: RECT,
    pub state: Option<State>,
    /// What becomes of the colours of its contents, and how opaque they are.
    pub colours: Mixture,
    pub opacity: f32,
}

/// A window that a file draws.
pub struct Acting {
    tools: Arc<Tools>,
    seed: Rc<f32>,
    screen: (i32, i32),
    /// Its contents, with what Windows had cut off or drawn there filled in, and when that picture came. None for the last
    /// one.
    bare: Option<(Sheet, Option<Instant>)>,
    worn: Option<Worn>,
    window: Option<Layer>,
    glass: Option<Mask>,
    surface: IDCompositionSurface,
    pub visual: IDCompositionVisual,
}

/// The same with nothing but white in the place of the contents, to tell where what is behind them shows through.
struct Mask {
    white: Sheet,
    layer: Layer,
    surface: CompositionDrawingSurface,
}

/// One picture that a file draws.
struct Layer {
    suit: Suit,
    /// With all of that on, and out of what that was made.
    dressed: Option<(Made, Sheet)>,
    /// As large as the screen.
    drawn: Sheet,
}

/// Its outline and the colours of its border, its shadow, whether it lets something through, and how long its shorter side is, as far as that makes a
/// difference to its corners.
pub type Worn = (Option<(Form, Colors)>, Option<shadow::Source>, bool, i32);
/// Its size, its colours, how opaque it is, and when its contents came.
type Made = ((i32, i32), Mixture, f32, Option<Instant>);

impl Acting {
    pub fn new(
        window: Id,
        tools: Arc<Tools>,
        dcomp: &IDCompositionDesktopDevice,
        screen: (i32, i32),
    ) -> Result<Self> {
        let surface = surface(dcomp, screen)?;
        let visual = unsafe { dcomp.CreateVisual()? };
        unsafe { visual.SetContent(&surface)? };
        Ok(Self {
            tools,
            seed: seed((window, 0)),
            screen,
            bare: None,
            worn: None,
            window: None,
            glass: None,
            surface,
            visual: visual.cast()?,
        })
    }

    /// Goes on with another file, or on a screen of another size.
    pub fn go_on(
        &mut self,
        tools: Arc<Tools>,
        dcomp: &IDCompositionDesktopDevice,
        screen: (i32, i32),
    ) -> Result<()> {
        self.tools = tools;
        if screen != self.screen {
            let surface = surface(dcomp, screen)?;
            unsafe { self.visual.SetContent(&surface)? };
            (self.surface, self.screen) = (surface, screen);
            (self.worn, self.window, self.glass) = (None, None, None);
        }
        Ok(())
    }

    /// There will be no newer contents than these.
    pub fn hold(&mut self, last: Sheet) {
        self.bare = Some((last, None));
        if let Some(window) = &mut self.window {
            window.dressed = None;
        }
    }

    /// Takes over newer contents. If they cannot be had right now, older ones will do. For `cut`, see `Picture::copy`.
    pub fn take(&mut self, new: &Contents, cut: (i32, i32)) -> Result<()> {
        let (size, at) = (new.size(), Some(new.at()));
        if self.bare.as_ref().is_some_and(|b| b.1 == at) {
            return Ok(());
        }
        let known = self.bare.as_ref().map(|(sheet, _)| sheet);
        let sheet = match known.filter(|sheet| sheet.size == size) {
            Some(sheet) => sheet.clone(),
            None => Sheet::new(&self.tools.device, size)?,
        };
        let done = new.copy(&self.tools.context, &sheet, cut);
        if done.is_ok() {
            self.bare = Some((sheet, at));
        }
        done.or(self.bare.as_ref().map(|_| ()).ok_or(E_FAIL.into()))
    }

    /// Does it wear something else than that?
    pub fn needs(&self, worn: &Worn) -> bool {
        self.worn.as_ref() != Some(worn)
    }

    /// `glass` is the same for where something shows through, if it does, and somewhere to show that.
    pub fn wear(
        &mut self,
        worn: Worn,
        suit: Suit,
        glass: Option<(Suit, CompositionDrawingSurface)>,
    ) -> Result<()> {
        let device = &self.tools.device;
        // None after a failure.
        self.worn = None;
        let (window, mask) = (self.window.take(), self.glass.take());
        self.window = Some(Layer::new(device, self.screen, suit, window)?);
        self.glass = match glass {
            Some((suit, surface)) => Some(Mask {
                white: Sheet::of(device, (1, 1), &[255; 4])?,
                layer: Layer::new(device, self.screen, suit, mask.map(|mask| mask.layer))?,
                surface,
            }),
            None => None,
        };
        self.worn = Some(worn);
        Ok(())
    }

    /// Where something shows through, by the opacity of each pixel.
    pub fn mask(&self) -> Option<&CompositionDrawingSurface> {
        self.glass.as_ref().map(|mask| &mask.surface)
    }

    /// Has the file draw it. Fails as long as there is nothing to be drawn.
    pub fn draw(&mut self, scene: &Scene) -> Result<()> {
        let (Some((bare, at)), Some(window)) = (&self.bare, &mut self.window) else {
            return Err(Error::new(E_FAIL, "there is no picture of it yet"));
        };
        let (tools, context, seed) = (&self.tools, &self.tools.context, *self.seed);
        let drawn = window.draw(tools, seed, (bare, *at), scene)?;
        drawn.show(context, &self.surface)?;
        if let Some(mask) = &mut self.glass {
            let scene = Scene {
                colours: Mixture::SAME,
                opacity: 1.0,
                doing: scene.doing,
                place: scene.place,
                monitor: scene.monitor,
                state: scene.state.clone(),
            };
            let drawn = mask.layer.draw(tools, seed, (&mask.white, None), &scene)?;
            drawn.show_in_brush(context, &mask.surface)?;
        }
        Ok(())
    }
}

impl Layer {
    /// `before` is one for the same screen in another suit. Windows on their way have a new one in every frame.
    fn new(
        device: &ID3D11Device,
        screen: (i32, i32),
        suit: Suit,
        before: Option<Self>,
    ) -> Result<Self> {
        let drawn = before.map_or_else(|| Sheet::new(device, screen), |before| Ok(before.drawn))?;
        Ok(Self {
            suit,
            dressed: None,
            drawn,
        })
    }

    fn draw(
        &mut self,
        tools: &Tools,
        seed: f32,
        (bare, at): (&Sheet, Option<Instant>),
        scene: &Scene,
    ) -> Result<&Sheet> {
        let full = size(&scene.doing.to);
        let made = (full, scene.colours, scene.opacity, at);
        let known = self.dressed.take();
        let dressed = match known {
            Some((of, sheet)) if of == made => sheet,
            known => self.dress(tools, bare, full, scene, known.map(|(_, sheet)| sheet))?,
        };
        let mut numbers = numbers(scene, bare.size, self.suit.edges, self.drawn.size);
        numbers[7][2] = seed;
        let from = [dressed.from.clone(), bare.from.clone()];
        let to = (&self.drawn, self.drawn.size);
        self.dressed = Some((made, dressed));
        tools.draw(&tools.shader, &from, to, numbers.as_flattened())?;
        Ok(&self.drawn)
    }

    /// Puts all of it around the contents of a window that is as large as `full`.
    fn dress(
        &self,
        tools: &Tools,
        bare: &Sheet,
        full: (i32, i32),
        scene: &Scene,
        known: Option<Sheet>,
    ) -> Result<Sheet> {
        let suit = &self.suit;
        let [left, top, right, bottom] = suit.edges.map(|edge| edge as i32);
        let all = (full.0 + left + right, full.1 + top + bottom);
        let sheet = match known.filter(|sheet| sheet.size == all) {
            Some(sheet) => sheet,
            None => Sheet::new(&tools.device, all)?,
        };
        let pair = |(a, b): (i32, i32)| [a as f32, b as f32];
        let ([w, h], [bare_w, bare_h]) = (pair(full), pair(bare.size));
        let [shadow_w, shadow_h] = pair(suit.shadow.size);
        let [red, green, blue] = scene.colours.0;
        let numbers = [
            [w, h, bare_w, bare_h],
            suit.edges,
            suit.colors[0],
            suit.colors[1],
            [shadow_w, shadow_h, suit.shadow_cut, suit.cut as f32],
            red,
            green,
            blue,
            [scene.opacity, 0.0, 0.0, 0.0],
        ];
        let from = [bare, &suit.corners, &suit.shadow].map(|sheet| sheet.from.clone());
        tools.draw(&tools.before, &from, (&sheet, all), numbers.as_flattened())?;
        Ok(sheet)
    }
}

/// What the file is told, in the order of its declarations.
fn numbers(scene: &Scene, bare: (i32, i32), edges: [f32; 4], screen: (i32, i32)) -> [[f32; 4]; 11] {
    let (doing, state) = (&scene.doing, scene.state.as_ref());
    let is = |yes: bool| yes as u8 as f32;
    let place = |r: &RECT| {
        let (w, h) = size(r);
        let (x, y) = (r.left - scene.monitor.left, r.top - scene.monitor.top);
        [x, y, w, h].map(|v| v as f32)
    };
    let [x, y, w, h] = place(&scene.place);
    let [.., full_w, full_h] = place(&doing.to);
    let scale = state.map_or(1.0, |s| s.scale());
    let [red, green, blue] = scene.colours.0;
    let closing = is(doing.act == Act::Close);
    [
        [doing.progress, doing.time, closing, scale],
        [w, h, screen.0 as f32, screen.1 as f32],
        place(&doing.from),
        place(&doing.to),
        [
            is(state.is_some_and(|s| s.active)),
            is(state.is_some_and(|s| s.dark)),
            state.map_or(0.0, |s| s.form().radius[0]),
            scene.opacity,
        ],
        [x, y, full_w, full_h],
        edges,
        [bare.0 as f32, bare.1 as f32, 0.0, 0.0],
        red,
        green,
        blue,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shader::Compiled;

    #[test]
    fn the_examples_are_good() {
        let mut names = vec![];
        for of in ["open", "move"] {
            let folder = format!(
                "{}/../../docs/examples/shaders/{of}",
                env!("CARGO_MANIFEST_DIR")
            );
            for file in std::fs::read_dir(folder).unwrap() {
                let file = file.unwrap();
                let name = format!("{of}/{}", file.file_name().into_string().unwrap());
                let source = std::fs::read(file.path()).unwrap();
                if let Err(e) = Compiled::new(&source, &name, DECLARATIONS) {
                    panic!("{e}");
                }
                names.push(name);
            }
        }
        names.sort();
        let [glide, jelly, fade] = ["glide", "jelly", "fade"].map(|n| format!("move/{n}.hlsl"));
        let [zoom, burn, aperture] = ["zoom", "burn", "aperture"].map(|n| format!("open/{n}.hlsl"));
        assert_eq!(names, [fade, glide, jelly, aperture, burn, zoom]);
        assert!(Compiled::new(DRESS.as_bytes(), "dress", "").is_ok());
    }
}
