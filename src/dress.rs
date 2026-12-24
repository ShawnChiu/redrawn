//! What the look puts around DWM's picture of a window: corners cut along a superellipse.
use crate::look::{LOOK, State};
use crate::overlay::size;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::UI::Composition::{CompositionPath, Compositor, Visual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;
use windows_numerics::Vector2;

/// Makes and fits what windows wear.
pub struct Dresser {
    dcomp: IDCompositionDesktopDevice,
    /// What it takes to cut along a path. None without the InteropCompositor.
    pub paths: Option<(Compositor, ID2D1Factory1)>,
}

impl Dresser {
    pub fn new(dcomp: IDCompositionDesktopDevice, d2d: ID2D1Factory1) -> Self {
        let paths = dcomp.cast().ok().map(|compositor| (compositor, d2d));
        Self { dcomp, paths }
    }

    pub fn dress(&self) -> Result<Dress> {
        Ok(Dress {
            shape: self.cut()?,
            fitted: None,
        })
    }

    /// `frame` is where the window's frame is, in the coordinates of the parent of `shape`.
    /// `content` is DWM's picture of the window, which begins at that parent's origin.
    pub fn fit(
        &self,
        dress: &mut Dress,
        content: &IDCompositionVisual,
        frame: RECT,
        state: State,
    ) -> Result<()> {
        if dress.fitted == Some((frame, state)) {
            return Ok(());
        }
        let (w, h) = size(&frame);
        let radius = LOOK.radius * state.scale();
        dress.shape.place(frame.left, frame.top)?;
        self.shape(&dress.shape, w as f32, h as f32, radius)?;
        unsafe {
            content.SetOffsetX2(-frame.left as f32)?;
            content.SetOffsetY2(-frame.top as f32)?;
        }
        dress.fitted = Some((frame, state));
        Ok(())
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

    /// Cuts all that is in `cut` to a rectangle whose corners are superellipses.
    fn shape(&self, cut: &Cut, w: f32, h: f32, radius: f32) -> Result<()> {
        let radius = radius.min(w / 2.0).min(h / 2.0);
        if let Some((compositor, d2d)) = &self.paths {
            let source: IGeometrySource2D = Geometry(superellipse(d2d, w, h, radius)?).into();
            let path = CompositionPath::Create(&source)?;
            let path = compositor.CreatePathGeometryWithPath(&path)?;
            let clip = compositor.CreateGeometricClipWithGeometry(&path)?;
            return cut.outer().cast::<Visual>()?.SetClip(&clip);
        }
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
    /// Cut to the window's shape. Its picture goes in here.
    pub shape: Cut,
    /// The frame and state that all of it was made for.
    fitted: Option<(RECT, State)>,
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

    fn place(&self, x: i32, y: i32) -> Result<()> {
        unsafe {
            self.outer().SetOffsetX2(x as f32)?;
            self.outer().SetOffsetY2(y as f32)
        }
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
