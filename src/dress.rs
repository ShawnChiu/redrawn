//! What the look puts around DWM's picture of a window: corners cut along a superellipse, a
//! border along the same curve, and less colour while it is not active.
use crate::fade::Fade;
use crate::look::{Border, LOOK, Look, State};
use crate::overlay::size;
use crate::shadow::{covered, upload};
use std::collections::HashMap;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::UI::Composition::{CompositionGeometricClip, CompositionPath, Compositor, Visual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

/// Rows of a border's surface, enough for each shade of it.
const SHADES: usize = 256;

/// Makes and fits what windows wear.
pub struct Dresser {
    dcomp: IDCompositionDesktopDevice,
    /// What it takes to cut along a path. None without the InteropCompositor.
    pub paths: Option<(Compositor, ID2D1Factory1)>,
    /// For dark or light windows, active or not: one column from top to bottom, to be stretched.
    borders: HashMap<(&'static Look, bool, bool), IDCompositionSurface>,
    /// The border's four corners, side by side as in a tiny window.
    corners: HashMap<Corners, IDCompositionSurface>,
    /// Off once that has failed. Windows then keep their colour.
    pub fades: bool,
}

impl Dresser {
    pub fn new(dcomp: IDCompositionDesktopDevice, d2d: ID2D1Factory1) -> Self {
        let paths = dcomp.cast().ok().map(|compositor| (compositor, d2d));
        Self {
            dcomp,
            paths,
            borders: HashMap::new(),
            corners: HashMap::new(),
            fades: true,
        }
    }

    pub fn dress(&self) -> Result<Dress> {
        let picture = self.cut()?;
        unsafe {
            let all: IDCompositionVisual = self.dcomp.CreateVisual()?.cast()?;
            all.AddVisual(picture.outer(), true, None)?;
            let piece = || {
                let piece = self.dcomp.CreateVisual()?;
                piece.SetBitmapInterpolationMode(
                    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                )?;
                // Soft edges of something stretched this much would reach far into it.
                piece.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                all.AddVisual(&piece, false, picture.outer())?;
                piece.cast()
            };
            Ok(Dress {
                sides: [piece()?, piece()?, piece()?, piece()?],
                corners: [piece()?, piece()?, piece()?, piece()?],
                all,
                picture,
                fade: None,
                fitted: None,
            })
        }
    }

    /// `frame` is where the window's frame is, in the coordinates of the parent of `all`.
    pub fn fit(&mut self, dress: &mut Dress, frame: RECT, state: State) -> Result<()> {
        if dress.fitted == Some((frame, state)) {
            return Ok(());
        }
        let (w, h) = size(&frame);
        let (w, h) = (w as f32, h as f32);
        let (radius, wide) = (state.look.radius * state.scale(), state.border());
        let (left, top) = (frame.left as f32, frame.top as f32);
        place(&dress.all, left, top)?;
        place(dress.picture.outer(), wide, wide)?;
        let (inner_w, inner_h) = (w - 2.0 * wide, h - 2.0 * wide);
        self.shape(&dress.picture, inner_w, inner_h, radius - wide, state.look)?;
        self.surround(dress, (w, h), radius, state)?;
        if self.fades
            && let Err(e) = self.fade(dress, state)
        {
            crate::complain(&format!("cannot change colours: {e}"));
            self.fades = false;
        }
        if !self.fades {
            // Or a window that was grey then would stay so.
            dress.fade = None;
            unsafe {
                dress
                    .picture
                    .outer()
                    .SetEffect(None::<&IDCompositionEffect>)?
            };
        }
        dress.fitted = Some((frame, state));
        Ok(())
    }

    /// Draws the border from pieces, because a clip as large as the window costs DWM more than all
    /// the rest of the look when it has to draw the window in every frame.
    fn surround(
        &mut self,
        dress: &Dress,
        (w, h): (f32, f32),
        radius: f32,
        state: State,
    ) -> Result<()> {
        let wide = state.border();
        let (w, h, radius) = fitting(w.max(1.0), h.max(1.0), radius);
        // Whole pixels. In a window too small for four whole corners each gets half of it.
        let corner = radius.ceil();
        let (x, y) = (corner.min((w / 2.0).floor()), corner.min((h / 2.0).floor()));
        let shades = self.border(state)?;
        let step = h / SHADES as f32;
        let strips = [
            (x, 0.0, w - x, wide),
            (x, h - wide, w - x, h),
            (0.0, y, wide, h - y),
            (w - wide, y, w, h - y),
        ];
        for (side, (left, top, right, bottom)) in dress.sides.iter().zip(strips) {
            let part = D2D_RECT_F {
                left: left / w,
                top: top / step,
                right: right / w,
                bottom: bottom / step,
            };
            unsafe {
                side.SetContent(shades)?;
                side.SetTransform2(&Matrix3x2::scale(w, step))?;
                side.SetClip2(&part)?;
            }
        }
        let kind = Corners {
            look: state.look,
            dark: state.dark,
            wide: wide as u32,
            radius: radius.to_bits(),
            shades: [y / 2.0, h - y / 2.0].map(|at| shade(state, at / h).round() as u8),
        };
        let surface = self.corner(kind)?;
        let all = 2.0 * corner;
        for (piece, (is_right, is_lower)) in
            dress
                .corners
                .iter()
                .zip([(false, false), (true, false), (false, true), (true, true)])
        {
            let along = |is_far: bool, window: f32, part: f32| {
                if is_far {
                    (all - part, all, window - all)
                } else {
                    (0.0, part, 0.0)
                }
            };
            let (left, right, to_x) = along(is_right, w, x);
            let (top, bottom, to_y) = along(is_lower, h, y);
            let part = D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            };
            place(piece, to_x, to_y)?;
            unsafe {
                piece.SetContent(surface)?;
                piece.SetClip2(&part)?;
            }
        }
        Ok(())
    }

    fn corner(&mut self, kind: Corners) -> Result<&IDCompositionSurface> {
        if !self.corners.contains_key(&kind) {
            let (radius, wide) = (f32::from_bits(kind.radius), kind.wide as f32);
            let across = 2 * radius.ceil() as usize;
            let color = border_of(kind.look, kind.dark).color;
            let pixel = |i: usize| {
                let into = |at: usize| at.min(across - 1 - at) as f32;
                let (x, y) = (into(i % across), into(i / across));
                let shape = covered((x, y), radius, kind.look.exponent);
                let picture = covered((x - wide, y - wide), radius - wide, kind.look.exponent);
                if picture == 1.0 {
                    return [0; 4];
                }
                // As much as shows beside the picture, although that lies over all of the pixel.
                let part = ((shape - picture) / (1.0 - picture)).max(0.0);
                let alpha = part * kind.shades[i / across * 2 / across] as f32;
                let [r, g, b] = color.map(|c| (c as f32 / 255.0 * alpha).round() as u8);
                [b, g, r, alpha.round() as u8]
            };
            let pixels: Vec<u8> = (0..across * across).flat_map(pixel).collect();
            let surface = self.surface([across, across], &pixels)?;
            self.corners.insert(kind, surface);
        }
        Ok(&self.corners[&kind])
    }

    fn surface(&self, size: [usize; 2], bgra: &[u8]) -> Result<IDCompositionSurface> {
        let [w, h] = size.map(|v| v as u32);
        let format = DXGI_FORMAT_B8G8R8A8_UNORM;
        let alpha = DXGI_ALPHA_MODE_PREMULTIPLIED;
        let surface = unsafe { self.dcomp.CreateSurface(w, h, format, alpha)? };
        upload(&surface, size, bgra)?;
        Ok(surface)
    }

    fn fade(&self, dress: &mut Dress, state: State) -> Result<()> {
        let picture = dress.picture.outer();
        match &mut dress.fade {
            Some(fade) => fade.turn(&self.dcomp, picture, state)?,
            none => *none = Some(Fade::new(&self.dcomp, picture, state)?),
        }
        Ok(())
    }

    fn border(&mut self, state: State) -> Result<&IDCompositionSurface> {
        let kind = (state.look, state.dark, state.active);
        if !self.borders.contains_key(&kind) {
            let color = border_of(state.look, state.dark).color;
            let pixel = |row: usize| {
                let alpha = shade(state, (row as f32 + 0.5) / SHADES as f32);
                let [r, g, b] = color.map(|c| (c as f32 / 255.0 * alpha).round() as u8);
                [b, g, r, alpha.round() as u8]
            };
            let column: Vec<u8> = (0..SHADES).flat_map(pixel).collect();
            let surface = self.surface([1, SHADES], &column)?;
            self.borders.insert(kind, surface);
        }
        Ok(&self.borders[&kind])
    }

    fn cut(&self) -> Result<Cut> {
        let count = if self.paths.is_some() {
            1
        } else {
            LOOK.ellipses.len()
        };
        let mut nested: Vec<IDCompositionVisual> = vec![];
        for _ in 0..count {
            unsafe {
                let visual = self.dcomp.CreateVisual()?;
                visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
                if let Some(outer) = nested.last() {
                    outer.AddVisual(&visual, true, None)?;
                }
                nested.push(visual.cast()?);
            }
        }
        Ok(Cut(nested))
    }

    /// The shape of a window as a clip, which takes the InteropCompositor.
    pub fn clip(
        &self,
        w: f32,
        h: f32,
        radius: f32,
        look: &Look,
    ) -> Result<CompositionGeometricClip> {
        let (compositor, d2d) = self.paths.as_ref().ok_or(Error::from(E_NOTIMPL))?;
        clip(compositor, superellipse(d2d, w, h, radius, look.exponent)?)
    }

    /// Cuts all that is in `cut` to a rectangle whose corners are superellipses.
    fn shape(&self, cut: &Cut, w: f32, h: f32, radius: f32, look: &Look) -> Result<()> {
        if self.paths.is_some() {
            let clip = self.clip(w, h, radius, look)?;
            return cut.outer().cast::<Visual>()?.SetClip(&clip);
        }
        let (w, h, radius) = fitting(w, h, radius);
        for (visual, (x, y)) in cut.0.iter().zip(look.ellipses) {
            let (x, y) = (x * radius, y * radius);
            unsafe {
                let clip = self.dcomp.CreateRectangleClip()?;
                clip.SetLeft2(0.0)?;
                clip.SetTop2(0.0)?;
                clip.SetRight2(w)?;
                clip.SetBottom2(h)?;
                clip.SetTopLeftRadiusX2(x)?;
                clip.SetTopLeftRadiusY2(y)?;
                clip.SetTopRightRadiusX2(x)?;
                clip.SetTopRightRadiusY2(y)?;
                clip.SetBottomLeftRadiusX2(x)?;
                clip.SetBottomLeftRadiusY2(y)?;
                clip.SetBottomRightRadiusX2(x)?;
                clip.SetBottomRightRadiusY2(y)?;
                visual.SetClip(&clip)?;
            }
        }
        Ok(())
    }
}

/// What one window wears.
pub struct Dress {
    /// All the rest is in here.
    pub all: IDCompositionVisual,
    /// The border, which leaves out what is below the picture: that may let something through.
    sides: [IDCompositionVisual; 4],
    corners: [IDCompositionVisual; 4],
    /// For DWM's picture of the window, cut to what is inside the border, which also cuts off the
    /// line that DWM draws there.
    pub picture: Cut,
    pub fade: Option<Fade>,
    /// The frame and state that all of it was made for.
    fitted: Option<(RECT, State)>,
}

impl Dress {
    /// Takes off what is no longer needed. True when that changed anything.
    pub fn settle(&mut self) -> Result<bool> {
        let Some(fade) = &mut self.fade else {
            return Ok(false);
        };
        fade.settle(self.picture.outer())
    }
}

/// What the corners of a border depend on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Corners {
    look: &'static Look,
    dark: bool,
    wide: u32,
    /// Its bits. Smaller than usual only in tiny windows.
    radius: u32,
    /// One for the upper two and one for the lower two. In all but low windows the same.
    shades: [u8; 2],
}

/// Visuals one in the other that together cut what is in the innermost.
pub struct Cut(Vec<IDCompositionVisual>);

impl Cut {
    pub fn outer(&self) -> &IDCompositionVisual {
        &self.0[0]
    }

    pub fn inner(&self) -> &IDCompositionVisual {
        &self.0[self.0.len() - 1]
    }

    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        let outer: IDCompositionVisual3 = self.outer().cast()?;
        unsafe { outer.SetOpacity2(opacity) }
    }
}

fn border_of(look: &Look, dark: bool) -> &Border {
    if dark { &look.dark } else { &look.light }
}

/// The border's opacity, from 0 to 255, this part of the way down.
fn shade(state: State, down: f32) -> f32 {
    let border = border_of(state.look, state.dark);
    let shades = if state.active {
        border.active
    } else {
        border.inactive
    };
    let [top, bottom] = shades.map(f32::from);
    top + (bottom - top) * down
}

/// With sides that are not negative, and a radius that fits into them.
fn fitting(w: f32, h: f32, radius: f32) -> (f32, f32, f32) {
    let (w, h) = (w.max(0.0), h.max(0.0));
    (w, h, radius.min(w / 2.0).min(h / 2.0).max(0.0))
}

fn clip(compositor: &Compositor, shape: ID2D1Geometry) -> Result<CompositionGeometricClip> {
    let source: IGeometrySource2D = Geometry(shape).into();
    let path = CompositionPath::Create(&source)?;
    let path = compositor.CreatePathGeometryWithPath(&path)?;
    compositor.CreateGeometricClipWithGeometry(&path)
}

fn place(visual: &IDCompositionVisual, x: f32, y: f32) -> Result<()> {
    unsafe {
        visual.SetOffsetX2(x)?;
        visual.SetOffsetY2(y)
    }
}

/// How Windows.UI.Composition takes a path from Direct2D.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Geometry(ID2D1Geometry);

impl IGeometrySource2D_Impl for Geometry_Impl {}

impl IGeometrySource2DInterop_Impl for Geometry_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }

    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

/// A rectangle whose corners follow |x|^n + |y|^n = radius^n.
fn superellipse(
    d2d: &ID2D1Factory1,
    w: f32,
    h: f32,
    radius: f32,
    exponent: f32,
) -> Result<ID2D1Geometry> {
    const STEPS: usize = 64;
    let (w, h, radius) = fitting(w, h, radius);
    // From the middle of a side towards the next one, seen from the corner's centre.
    let corner = |i: usize| {
        let (sin, cos) = (std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32).sin_cos();
        let along = |v: f32| radius * v.max(0.0).powf(2.0 / exponent);
        (along(sin), along(cos))
    };
    let (left, top, right, bottom) = (radius, radius, w - radius, h - radius);
    let mut points = Vec::with_capacity(4 * (STEPS + 1));
    for quarter in 0..4 {
        for (a, b) in (0..=STEPS).map(corner) {
            points.push(match quarter {
                0 => Vector2::new(right + a, top - b),
                1 => Vector2::new(right + b, bottom + a),
                2 => Vector2::new(left - a, bottom + b),
                _ => Vector2::new(left - b, top - a),
            });
        }
    }
    unsafe {
        let path = d2d.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&points[1..]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        path.cast()
    }
}
