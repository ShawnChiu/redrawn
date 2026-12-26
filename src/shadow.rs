//! Window shadows, drawn by us: DWM's, or that of the look. They go under the window's picture and leave out what that
//! covers. DWM's picture has what is between a rounded corner and the frame, so its shadow leaves out the whole frame;
//! that of the look leaves out only what is inside the border. Each kind is drawn
//! once into a surface of which every window shows eight pieces, so that a resize changes only properties.
use crate::corner::{Shape, Shapes, coverage, pieces, spans};
use crate::fade::Pair;
use crate::look::{self, Corner, Form, State};
use std::collections::HashMap;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

/// A blurred copy of the window's shape, shifted by x, y. Lengths are in DIPs.
#[derive(Clone, Copy)]
pub struct Layer {
    pub opacity: f32,
    pub sigma: f32, // of the Gaussian blur
    pub x: f32,
    pub y: f32,
}

/// How a shadow looks.
#[derive(Clone, Copy)]
pub struct Shadow {
    pub color: [u8; 3],
    pub layers: [Layer; 2], // opacity 0 leaves one out
    /// DWM blurs a window of this size and stretches the middle of the result to bigger and smaller ones. That begins
    /// so far inside the frame. Without it, it is where a side no longer feels the corners.
    pub model: Option<([f32; 2], f32)>,
    /// How opaque the picture is that covers the hole.
    pub cover: f32,
}

impl Shadow {
    fn of(source: Source) -> Self {
        match source {
            Source::Dwm(shadow) => Self::dwm(shadow),
            Source::Look(own) => Self::look(own),
        }
    }

    fn look(own: Own) -> Self {
        let look = own.look;
        let (size, down) = if own.active {
            (1.0, 1.0)
        } else {
            (5.7 / 11.3, 1.7 / 3.3)
        };
        let layer = Layer {
            opacity: look.shadow_opacity,
            sigma: look.shadow_size * size,
            x: 0.0,
            y: look.shadow_y * down,
        };
        Shadow {
            color: [0; 3],
            layers: [
                layer,
                Layer {
                    opacity: 0.0,
                    ..layer
                },
            ],
            model: None,
            cover: f32::from_bits(own.cover),
        }
    }

    /// What DWM draws, fitted to build 26300 at 125 %; other scales are assumed to scale linearly. The active ones
    /// were measured on a window that only looked active (WM_NCACTIVATE).
    fn dwm(kind: DwmShadow) -> Self {
        let layer = |opacity, sigma, y| Layer {
            opacity,
            sigma,
            x: 0.0,
            y,
        };
        if kind.small {
            return Shadow {
                color: [0; 3],
                layers: [layer(0.14, 16.0 / 3.0, 8.0), layer(0.0, 0.0, 0.0)],
                model: Some(([16.0, 16.0], 6.4)),
                cover: 1.0,
            };
        }
        let (near, far) = match (kind.dark, kind.active) {
            (false, false) => (0.15, 0.19),
            (false, true) => (0.22, 0.28),
            (true, false) => (0.37, 0.37),
            (true, true) => (0.55, 0.56),
        };
        let near = layer(near, if kind.active { 14.0 } else { 7.0 }, 2.0);
        Shadow {
            color: [0; 3],
            layers: [near, layer(far, 21.0, 32.0)],
            model: Some(([63.0, 65.0], 9.6)),
            cover: 1.0,
        }
    }

    /// How far it reaches out of the frame, in physical pixels: left, top, right, bottom.
    fn margin(&self, scale: f32) -> [f32; 4] {
        // Three sigmas out, the darkest layer possible is below half a step of 255.
        let reach = |x: f32, y: f32| {
            let layers = self.layers.iter().filter(|l| l.opacity > 0.0);
            let far = layers.map(|l| (3.0 * l.sigma + x * l.x + y * l.y) * scale);
            far.fold(0.0, f32::max).ceil()
        };
        [
            reach(-1.0, 0.0),
            reach(0.0, -1.0),
            reach(1.0, 0.0),
            reach(0.0, 1.0),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Dwm(DwmShadow),
    Look(State),
    /// The same under a picture that lets something through.
    Glass(State),
}

/// What a shadow is drawn from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    Dwm(DwmShadow),
    Look(Own),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Own {
    /// The shape that the window has now, and how opaque its picture is, in its bits.
    form: Form,
    cover: u32,
    /// Says how large the shadow is, how far down and how dark. While that fades out, the window has another look already.
    look: &'static look::Look,
    active: bool,
}

/// Which of DWM's shadows a window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DwmShadow {
    pub dark: bool,
    pub active: bool,
    /// Of windows with small corners. DWM draws it the same whether dark, light, active or not.
    pub small: bool,
    pub dpi: u32,
}

impl Kind {
    /// Those of a window that is not active and of one that is, and which of them it is now. DWM's is both.
    fn both(self) -> ([Source; 2], Option<State>) {
        let (state, cover) = match self {
            Kind::Dwm(shadow) => return ([Source::Dwm(shadow); 2], None),
            Kind::Look(state) => (state, 1.0f32),
            Kind::Glass(state) => (state, state.opacity()),
        };
        let both = [false, true].map(|active| {
            Source::Look(Own {
                form: Form(state),
                cover: cover.to_bits(),
                look: state.with_focus(active),
                active,
            })
        });
        (both, Some(state))
    }

    fn now(self) -> Source {
        let (both, state) = self.both();
        both[state.is_some_and(|state| state.active) as usize]
    }

    /// `frame` grown by as far as the shadow reaches.
    pub fn reach(self, frame: RECT) -> RECT {
        let now = self.now();
        let margin = Shadow::of(now).margin(now.scale());
        let [left, top, right, bottom] = margin.map(|m| m as i32);
        RECT {
            left: frame.left - left,
            top: frame.top - top,
            right: frame.right + right,
            bottom: frame.bottom + bottom,
        }
    }
}

impl Source {
    fn scale(self) -> f32 {
        match self {
            Source::Dwm(shadow) => shadow.dpi as f32 / 96.0,
            Source::Look(own) => own.form.0.scale(),
        }
    }

    /// The outline of the window, and that of the hole in which nothing is drawn.
    fn shapes(self, paths: bool) -> Shapes {
        match self {
            Source::Dwm(shadow) => {
                let radius = if shadow.small { 4.0 } else { 8.0 };
                Shapes {
                    outer: Shape::new([(radius * self.scale(), &Corner::Power(2.0)); 4]),
                    inner: Shape::new([(0.0, &Corner::Power(2.0)); 4]),
                    part: 1.0,
                    border: 0.0,
                }
            }
            Source::Look(own) => Shapes::new(own.form.0, paths),
        }
    }
}

/// The prepared surface of one look.
struct Look {
    surface: IDCompositionSurface,
    picture: Picture,
}

/// Makes shadows. All windows with the same kind share one look.
pub struct Shadows {
    dcomp: IDCompositionDesktopDevice,
    /// Whether windows are cut along any curve.
    paths: bool,
    looks: HashMap<Source, Look>,
}

impl Shadows {
    pub fn new(dcomp: IDCompositionDesktopDevice, paths: bool) -> Self {
        Self {
            dcomp,
            paths,
            looks: HashMap::new(),
        }
    }

    /// Lets go of what windows may no longer look like.
    pub fn forget(&mut self) {
        self.looks.clear();
    }

    /// A shadow for one window. It shows once it is dressed and placed.
    pub fn shadow(&self) -> Result<WindowShadow> {
        let visual: IDCompositionVisual = unsafe { self.dcomp.CreateVisual()?.cast()? };
        let both = [self.one()?, self.one()?];
        for one in &both {
            unsafe { visual.AddVisual(&one.visual, true, None)? };
        }
        let turn = Pair::new([both[0].visual.clone(), both[1].visual.clone()]);
        Ok(WindowShadow { visual, both, turn })
    }

    fn one(&self) -> Result<One> {
        let visual = unsafe { self.dcomp.CreateVisual()? };
        let mut pieces = Vec::with_capacity(8);
        for _ in 0..8 {
            unsafe {
                let piece = self.dcomp.CreateVisual()?;
                piece.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                piece.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                visual.AddVisual(&piece, false, None)?;
                pieces.push(piece);
            }
        }
        Ok(One {
            visual: visual.cast()?,
            pieces,
            source: None,
            size: [0.0; 2],
            margin: [0.0; 4],
            cut: 0.0,
        })
    }

    /// Gives a shadow the look of `kind`, which `place` then has to fit to the window.
    pub fn dress(&mut self, shadow: &mut WindowShadow, kind: Kind) -> Result<()> {
        let (sources, state) = kind.both();
        let Some(state) = state else {
            // Windows changes it at once.
            shadow.turn = Pair::new([0, 1].map(|i| shadow.both[i].visual.clone()));
            unsafe {
                shadow.both[0].visual.SetOpacity2(1.0)?;
                shadow.both[1].visual.SetOpacity2(0.0)?;
            }
            return self.dress_one(&mut shadow.both[0], sources[0]);
        };
        // It is less and less opaque from the window on.
        let opaque = state.with_focus(true).shadow_opacity / 2.0;
        shadow.turn.turn(&self.dcomp, state, opaque)?;
        let seen = shadow.turn.seen();
        for ((one, source), is_seen) in shadow.both.iter_mut().zip(sources).zip(seen) {
            if is_seen {
                self.dress_one(one, source)?;
            }
        }
        Ok(())
    }

    fn dress_one(&mut self, shadow: &mut One, source: Source) -> Result<()> {
        if shadow.source == Some(source) {
            return Ok(());
        }
        let Look { surface, picture } = self.look(source)?;
        for piece in &shadow.pieces {
            unsafe { piece.SetContent(surface)? };
        }
        shadow.size = picture.size.map(|v| v as f32);
        (shadow.margin, shadow.cut) = (picture.margin, picture.cut);
        shadow.source = Some(source);
        Ok(())
    }

    /// The same for whoever draws it himself.
    pub fn picture(&mut self, kind: Kind) -> Result<&Picture> {
        Ok(&self.look(kind.now())?.picture)
    }

    fn look(&mut self, source: Source) -> Result<&Look> {
        if !self.looks.contains_key(&source) {
            let look = self.draw(source)?;
            self.looks.insert(source, look);
        }
        Ok(&self.looks[&source])
    }

    fn draw(&self, source: Source) -> Result<Look> {
        let shapes = source.shapes(self.paths);
        let picture = render(&Shadow::of(source), &shapes, source.scale());
        let [width, height] = picture.size.map(|v| v as u32);
        let format = DXGI_FORMAT_B8G8R8A8_UNORM;
        let surface = unsafe {
            self.dcomp
                .CreateSurface(width, height, format, DXGI_ALPHA_MODE_PREMULTIPLIED)?
        };
        upload(&surface, picture.size, &picture.bgra)?;
        Ok(Look { surface, picture })
    }
}

/// The shadow of one window.
pub struct WindowShadow {
    /// Goes under the window's picture.
    pub visual: IDCompositionVisual,
    /// For when it is not active, and for when it is. Of DWM's, there is only the first.
    both: [One; 2],
    pub turn: Pair,
}

struct One {
    visual: IDCompositionVisual3,
    /// The corners and sides, each showing its part of the look's surface.
    pieces: Vec<IDCompositionVisual2>,
    source: Option<Source>,
    size: [f32; 2],
    margin: [f32; 4],
    cut: f32,
}

impl WindowShadow {
    /// `frame` is where the window's frame is, in the coordinates of the parent of `visual`.
    pub fn place(&self, frame: RECT) -> Result<()> {
        for one in self.both.iter().filter(|one| one.source.is_some()) {
            one.place(frame)?;
        }
        Ok(())
    }
}

impl One {
    fn place(&self, frame: RECT) -> Result<()> {
        let [left, top, right, bottom] = self.margin;
        // Where the surface and the window's shadow are cut in three along one axis. In a window too small for two
        // whole corner pieces, each gets half of it: the hole in the middle then stays where the window is.
        let split = |surface: f32, window: f32, before: f32, after: f32| {
            let cut = self.cut.min((window / 2.0).floor()).max(0.0);
            let (first, last) = (before + cut, after + cut);
            let all = before + window + after;
            (
                [0.0, first, surface - last, surface],
                [0.0, first, all - last, all],
            )
        };
        let width = (frame.right - frame.left) as f32;
        let height = (frame.bottom - frame.top) as f32;
        let (from_x, to_x) = split(self.size[0], width, left, right);
        let (from_y, to_y) = split(self.size[1], height, top, bottom);
        // All but the middle one, which lies behind the window.
        let parts = (0..9).filter(|&i| i != 4).map(|i| (i % 3, i / 3));
        for (piece, (x, y)) in self.pieces.iter().zip(parts) {
            let part = D2D_RECT_F {
                left: from_x[x],
                top: from_y[y],
                right: from_x[x + 1],
                bottom: from_y[y + 1],
            };
            let stretch = Matrix3x2::scale(
                (to_x[x + 1] - to_x[x]) / (part.right - part.left),
                (to_y[y + 1] - to_y[y]) / (part.bottom - part.top),
            );
            let at_origin = Matrix3x2::translation(-part.left, -part.top);
            let in_place = Matrix3x2::translation(to_x[x], to_y[y]);
            unsafe {
                piece.SetClip2(&part)?;
                piece.SetTransform2(&(at_origin * stretch * in_place))?;
            }
        }
        unsafe {
            self.visual.SetOffsetX2(frame.left as f32 - left)?;
            self.visual.SetOffsetY2(frame.top as f32 - top)
        }
    }
}

/// Drawn, with how far it goes beyond the window, and how much at each end of it is not to be stretched.
pub struct Picture {
    pub size: [usize; 2],
    pub bgra: Vec<u8>,
    pub margin: [f32; 4],
    pub cut: f32,
}

/// The shadow of a window just large enough to hold the four corner pieces and the model's middle between them.
fn render(shadow: &Shadow, shapes: &Shapes, scale: f32) -> Picture {
    let layers: Vec<Layer> = shadow
        .layers
        .iter()
        .filter(|l| l.opacity > 0.0)
        .map(|l| Layer {
            opacity: l.opacity,
            sigma: (l.sigma * scale).max(0.01),
            x: l.x * scale,
            y: l.y * scale,
        })
        .collect();
    let margin = shadow.margin(scale);
    let (model, cut) = match shadow.model {
        Some((model, inset)) => (model.map(|v| v * scale), (inset * scale).round()),
        None => {
            let far = shapes.reach() + margin.into_iter().fold(0.0, f32::max);
            let cut = far.max(1.0).ceil();
            ([2.0 * cut + 1.0; 2], cut)
        }
    };

    // Per axis: where each column or row of the surface is in the model window, and how long the window is in there.
    let axis = |model: f32, before: f32, after: f32| -> (Vec<f32>, f32) {
        let middle = (model - 2.0 * cut).round().max(1.0);
        let inner = 2.0 * cut + middle;
        let at = (0..(before + inner + after) as usize).map(|i| {
            let p = i as f32 + 0.5 - before;
            if p < cut {
                p
            } else if p < cut + middle {
                cut + (p - cut) * (model - 2.0 * cut) / middle
            } else {
                model - (inner - p)
            }
        });
        (at.collect(), inner)
    };
    let (us, w) = axis(model[0], margin[0], margin[2]);
    let (vs, h) = axis(model[1], margin[1], margin[3]);
    let size = [us.len(), vs.len()];
    let side = shapes.border;
    let hole = shapes.inner.around(w - 2.0 * side, h - 2.0 * side);
    let from = Vector2::new(margin[0] + side, margin[1] + side);
    let hole = coverage(&hole, from, size);

    let mut clear = vec![1.0f32; us.len() * vs.len()]; // what each layer lets through
    for layer in &layers {
        let coverage = blurred(&shapes.outer, model, layer, &us, &vs);
        clear
            .iter_mut()
            .zip(coverage)
            .for_each(|(c, a)| *c *= 1.0 - layer.opacity * a);
    }
    let mut bgra = vec![0; clear.len() * 4];
    for (i, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let covered = hole[i];
        if covered < 1.0 {
            // As much as shows beside the picture, although the picture lies over all of the pixel.
            let part = (1.0 - covered) / (1.0 - covered * shadow.cover);
            let a = (1.0 - clear[i]) * part;
            let [r, g, b] = shadow.color.map(|c| (c as f32 * a).round() as u8);
            *pixel = [b, g, r, (a * 255.0).round() as u8];
        }
    }
    Picture {
        size,
        bgra,
        margin,
        cut,
    }
}

/// How much of the Gaussian around each point (us[i], vs[j]) falls into the layer's copy of the window, row by row.
/// The window is taken as horizontal slices: thin ones where the corners are, one for the straight middle.
fn blurred(
    shape: &Shape,
    [width, height]: [f32; 2],
    layer: &Layer,
    us: &[f32],
    vs: &[f32],
) -> Vec<f32> {
    let (outline, reach) = (pieces(&shape.around(width, height)), shape.reach());
    let n = (2.0 * reach).ceil().max(1.0) as usize;
    let top = (0..=n).map(|i| reach * i as f32 / n as f32);
    let edges: Vec<f32> = top.clone().chain(top.map(|e| height - reach + e)).collect();
    let slices = edges.windows(2);
    let slices: Vec<_> = slices
        .map(|e| spans(&outline, (e[0] + e[1]) / 2.0))
        .collect();
    let between =
        |from: f32, to: f32, at: f32| phi((to - at) / layer.sigma) - phi((from - at) / layer.sigma);
    let across: Vec<Vec<f32>> = us
        .iter()
        .map(|u| {
            let part = |[from, to]: &[f32; 2]| between(*from, *to, u - layer.x);
            let slices = slices.iter();
            slices.map(|s| s.iter().map(part).sum()).collect()
        })
        .collect();
    let mut out = Vec::with_capacity(us.len() * vs.len());
    for v in vs {
        let down: Vec<f32> = edges
            .windows(2)
            .map(|e| between(e[0], e[1], v - layer.y))
            .collect();
        out.extend(
            across
                .iter()
                .map(|a| a.iter().zip(&down).map(|(a, d)| a * d).sum::<f32>()),
        );
    }
    out
}

/// The normal distribution's cumulative function (Abramowitz and Stegun 7.1.26, off by at most 1e-7).
fn phi(z: f32) -> f32 {
    let x = z.abs() / std::f32::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let tail = ((((1.0614054 * t - 1.4531521) * t + 1.4214138) * t - 0.28449672) * t + 0.2548296)
        * t
        * (-x * x).exp();
    if z < 0.0 {
        tail / 2.0
    } else {
        1.0 - tail / 2.0
    }
}

pub fn upload(surface: &IDCompositionSurface, size: [usize; 2], bgra: &[u8]) -> Result<()> {
    let [width, height] = size.map(|v| v as u32);
    unsafe {
        let mut at = POINT::default(); // the surface is a part of a larger atlas
        let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut at)?;
        let drawn = (|| {
            dc.SetDpi(96.0, 96.0);
            let properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let pixels = Some(bgra.as_ptr().cast());
            let size = D2D_SIZE_U { width, height };
            let bitmap = dc.CreateBitmap(size, pixels, width * 4, &properties)?;
            let (x, y) = (at.x as f32, at.y as f32);
            let all = D2D_RECT_F {
                left: x,
                top: y,
                right: x + width as f32,
                bottom: y + height as f32,
            };
            dc.PushAxisAlignedClip(&all, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.Clear(None);
            dc.DrawBitmap(
                &bitmap,
                Some(&all),
                1.0,
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
                None,
            );
            dc.PopAxisAlignedClip();
            Ok(())
        })();
        surface.EndDraw()?;
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LOOK;

    /// Of a pixel at the edge of the picture, only the part beside the picture may show the shadow, however much the
    /// picture lets through.
    #[test]
    fn does_not_shine_through_the_picture() {
        let state = State {
            look: &LOOK,
            other: &LOOK,
            dark: false,
            active: true,
            dpi: 120,
            line: 1,
        };
        let source = Kind::Look(state).now();
        let shapes = source.shapes(true);
        let opaque = render(&Shadow::of(source), &shapes, state.scale());
        let picture = pieces(&shapes.inner.around(500.0, 500.0));
        for cover in [LOOK.light_opacity, 0.5, 0.0] {
            let through = Shadow {
                cover,
                ..Shadow::of(source)
            };
            let through = render(&through, &shapes, state.scale());
            let [width, _] = through.size;
            // The picture's upper left corner, and a little of what is around it.
            let from = |margin: f32| (margin + state.border()) as usize;
            let (left, top) = (from(through.margin[0]), from(through.margin[1]));
            let mut smooth = 0;
            for (x, y) in (0..400).map(|i| (i % 20, i / 20)) {
                let at = x as f32 - 2.0;
                let part = |[from, to]: &[f32; 2]| (to.min(at + 1.0) - from.max(at)).max(0.0);
                let lines = (0..64).map(|i| y as f32 - 2.0 + (i as f32 + 0.5) / 64.0);
                let lines = lines.map(|line| spans(&picture, line).iter().map(part).sum::<f32>());
                let covered = lines.sum::<f32>() / 64.0;
                smooth += (covered > 0.0 && covered < 1.0) as u32;
                let at = 4 * ((y + top - 2) * width + x + left - 2) + 3;
                let [all, seen] = [&opaque, &through].map(|p| p.bgra[at] as f32);
                let seen = seen * (1.0 - covered * cover);
                let wanted = all * (1.0 - covered);
                assert!(
                    (seen - wanted).abs() < 2.0,
                    "{seen} instead of {wanted} at {x},{y}"
                );
            }
            assert!(smooth > 10);
        }
        let glass = Shadow::of(Kind::Glass(state).now());
        assert_eq!(glass.cover, LOOK.light_opacity);
    }
}
