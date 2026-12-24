//! What the look puts around DWM's picture of a window: corners cut along a superellipse, a
//! border along the same curve, and less colour while it is not active.
use crate::fade::Fade;
use crate::look::{LOOK, State};
use crate::overlay::size;
use crate::shadow::upload;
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
    borders: HashMap<(bool, bool), IDCompositionSurface>,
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
            fades: true,
        }
    }

    pub fn dress(&self) -> Result<Dress> {
        let (shape, picture) = (self.cut()?, self.cut()?);
        unsafe {
            let border = self.dcomp.CreateVisual()?;
            border.SetBitmapInterpolationMode(
                DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            )?;
            // Soft edges of something stretched this much would reach far into it.
            border.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            let ring = self.dcomp.CreateVisual()?;
            ring.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            ring.AddVisual(&border, true, None)?;
            shape.inner().AddVisual(&ring, true, None)?;
            shape.inner().AddVisual(picture.outer(), true, &ring)?;
            Ok(Dress {
                shape,
                ring: ring.cast()?,
                border,
                picture,
                fade: None,
                fitted: None,
            })
        }
    }

    /// `frame` is where the window's frame is, in the coordinates of the parent of `shape`.
    /// `content` is DWM's picture of the window, which begins at that parent's origin.
    pub fn fit(
        &mut self,
        dress: &mut Dress,
        content: &IDCompositionVisual,
        frame: RECT,
        state: State,
    ) -> Result<()> {
        if dress.fitted == Some((frame, state)) {
            return Ok(());
        }
        let (w, h) = size(&frame);
        let (w, h) = (w as f32, h as f32);
        let (radius, wide) = (LOOK.radius * state.scale(), state.border());
        let (left, top) = (frame.left as f32, frame.top as f32);
        place(dress.shape.outer(), left, top)?;
        self.shape(&dress.shape, w, h, radius)?;
        place(dress.picture.outer(), wide, wide)?;
        let (inner_w, inner_h) = (w - 2.0 * wide, h - 2.0 * wide);
        self.shape(&dress.picture, inner_w, inner_h, radius - wide)?;
        if let Some((compositor, d2d)) = &self.paths {
            let hole = superellipse(d2d, inner_w, inner_h, radius - wide)?;
            place(&dress.ring, wide, wide)?;
            place(&dress.border, -wide, -wide)?;
            let clip = clip(compositor, around(d2d, hole, w, h, wide)?)?;
            dress.ring.cast::<Visual>()?.SetClip(&clip)?;
        }
        place(content, -left - wide, -top - wide)?;
        unsafe {
            dress.border.SetContent(self.border(state)?)?;
            let stretch = Matrix3x2::scale(w, h / SHADES as f32);
            dress.border.SetTransform2(&stretch)?;
        }
        if self.fades
            && let Err(e) = self.fade(dress, state.active)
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

    fn fade(&self, dress: &mut Dress, active: bool) -> Result<()> {
        let picture = dress.picture.outer();
        match &mut dress.fade {
            Some(fade) => fade.turn(&self.dcomp, picture, active)?,
            none => *none = Some(Fade::new(&self.dcomp, picture, active)?),
        }
        Ok(())
    }

    fn border(&mut self, state: State) -> Result<&IDCompositionSurface> {
        let kind = (state.dark, state.active);
        if !self.borders.contains_key(&kind) {
            let border = if state.dark { &LOOK.dark } else { &LOOK.light };
            let [top, bottom] = if state.active {
                border.active
            } else {
                border.inactive
            };
            let shade = |row: usize| {
                let down = (row as f32 + 0.5) / SHADES as f32;
                let alpha = top as f32 + (bottom as f32 - top as f32) * down;
                let [r, g, b] = border
                    .color
                    .map(|c| (c as f32 / 255.0 * alpha).round() as u8);
                [b, g, r, alpha.round() as u8]
            };
            let column: Vec<u8> = (0..SHADES).flat_map(shade).collect();
            let format = DXGI_FORMAT_B8G8R8A8_UNORM;
            let alpha = DXGI_ALPHA_MODE_PREMULTIPLIED;
            let surface = unsafe { self.dcomp.CreateSurface(1, SHADES as u32, format, alpha)? };
            upload(&surface, [1, SHADES], &column)?;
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
    pub fn clip(&self, w: f32, h: f32, radius: f32) -> Result<CompositionGeometricClip> {
        let (compositor, d2d) = self.paths.as_ref().ok_or(Error::from(E_NOTIMPL))?;
        clip(compositor, superellipse(d2d, w, h, radius)?)
    }

    /// Cuts all that is in `cut` to a rectangle whose corners are superellipses.
    fn shape(&self, cut: &Cut, w: f32, h: f32, radius: f32) -> Result<()> {
        if self.paths.is_some() {
            let clip = self.clip(w, h, radius)?;
            return cut.outer().cast::<Visual>()?.SetClip(&clip);
        }
        let (w, h, radius) = fitting(w, h, radius);
        for (visual, (x, y)) in cut.0.iter().zip(LOOK.ellipses) {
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
    /// Cut to the window's shape. All the rest is in here.
    pub shape: Cut,
    /// Cuts the border to what is around the picture, which may let through what is below it. The
    /// fallback cannot do that: there the border fills the whole shape.
    ring: IDCompositionVisual,
    border: IDCompositionVisual2,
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
fn superellipse(d2d: &ID2D1Factory1, w: f32, h: f32, radius: f32) -> Result<ID2D1Geometry> {
    const STEPS: usize = 64;
    let (w, h, radius) = fitting(w, h, radius);
    // From the middle of a side towards the next one, seen from the corner's centre.
    let corner = |i: usize| {
        let (sin, cos) = (std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32).sin_cos();
        let along = |v: f32| radius * v.max(0.0).powf(2.0 / LOOK.exponent);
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

/// A rectangle of w by h that begins this far left of and above the origin, without the hole.
fn around(
    d2d: &ID2D1Factory1,
    hole: ID2D1Geometry,
    w: f32,
    h: f32,
    before: f32,
) -> Result<ID2D1Geometry> {
    let all = D2D_RECT_F {
        left: -before,
        top: -before,
        right: w - before,
        bottom: h - before,
    };
    unsafe {
        let all = d2d.CreateRectangleGeometry(&all)?.cast()?;
        d2d.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &[Some(all), Some(hole)])?
            .cast()
    }
}
