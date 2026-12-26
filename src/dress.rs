//! What the look puts around DWM's picture of a window: corners cut along a curve, a
//! border along the same curve, and less colour while it is not active.
use crate::corner::{Shape, Shapes, coverage};
use crate::fade::{Fade, Pair};
use crate::look::{Color, Look, State};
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
    /// Of large windows, whatever their colours are.
    shapes: HashMap<State, Shapes>,
    /// By their colours: one column from top to bottom, to be stretched.
    borders: HashMap<[Color; 2], IDCompositionSurface>,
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
            shapes: HashMap::new(),
            borders: HashMap::new(),
            corners: HashMap::new(),
            fades: true,
        }
    }

    /// Lets go of what windows may no longer look like.
    pub fn forget(&mut self) {
        self.shapes.clear();
        self.borders.clear();
        self.corners.clear();
    }

    pub fn dress(&self) -> Result<Dress> {
        let picture = self.cut()?;
        unsafe {
            let all: IDCompositionVisual = self.dcomp.CreateVisual()?.cast()?;
            all.AddVisual(picture.outer(), true, None)?;
            let border = || {
                let border: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
                all.AddVisual(&border, false, picture.outer())?;
                let piece = || {
                    let piece = self.dcomp.CreateVisual()?;
                    piece.SetBitmapInterpolationMode(
                        DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    )?;
                    // Soft edges of something stretched this much would reach far into it.
                    piece.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                    border.AddVisual(&piece, true, None)?;
                    piece.cast()
                };
                Ok::<_, Error>(Border {
                    sides: [piece()?, piece()?, piece()?, piece()?],
                    corners: [piece()?, piece()?, piece()?, piece()?],
                    all: border.clone(),
                })
            };
            let borders: [Border; 2] = [border()?, border()?];
            Ok(Dress {
                turn: Pair::new([borders[0].all.clone(), borders[1].all.clone()]),
                borders,
                all,
                picture,
                fade: None,
                fitted: None,
            })
        }
    }

    /// `frame` is where the window's frame is, in the coordinates of the parent of `all`. If it `keeps` its colour, it does
    /// so even if it is not active. For `layered`, see `takes_path`.
    pub fn fit(
        &mut self,
        dress: &mut Dress,
        frame: RECT,
        state: State,
        keeps: bool,
        layered: bool,
    ) -> Result<()> {
        if dress.fitted == Some((frame, state, keeps, layered)) {
            return Ok(());
        }
        let (w, h) = size(&frame);
        let (w, h) = (w as f32, h as f32);
        let (shapes, wide) = (self.shapes(state, w, h), state.border());
        let (left, top) = (frame.left as f32, frame.top as f32);
        place(&dress.all, left, top)?;
        place(dress.picture.outer(), wide, wide)?;
        let (inner_w, inner_h) = (w - 2.0 * wide, h - 2.0 * wide);
        let (cut, shape) = (&dress.picture, &shapes.inner);
        self.shape(cut, inner_w, inner_h, shape, state.look, layered)?;
        let on = State {
            active: true,
            ..state
        };
        let [top, bottom] = on.colors().map(|color| color[3] as f32 / 255.0);
        dress.turn.turn(&self.dcomp, state, (top + bottom) / 2.0)?;
        for (active, is_seen) in [false, true].into_iter().zip(dress.turn.seen()) {
            if is_seen {
                let border = &dress.borders[active as usize];
                self.surround(border, (w, h), &shapes, State { active, ..state })?;
            }
        }
        if self.fades
            && let Err(e) = self.fade(dress, state, keeps)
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
        dress.fitted = Some((frame, state, keeps, layered));
        Ok(())
    }

    /// Those of a window of this size.
    fn shapes(&mut self, state: State, w: f32, h: f32) -> Shapes {
        let any = State {
            dark: false,
            active: false,
            ..state
        };
        let (shapes, paths) = (self.shapes.entry(any), self.paths.is_some());
        let shapes = shapes.or_insert_with(|| Shapes::new(any, paths));
        shapes.fitting(w, h)
    }

    /// Draws the border from pieces, because a path as large as the window costs DWM more than all
    /// the rest of the look when it has to draw the window in every frame.
    fn surround(
        &mut self,
        border: &Border,
        (w, h): (f32, f32),
        shapes: &Shapes,
        state: State,
    ) -> Result<()> {
        if state.look.border == 0.0 {
            for piece in border.sides.iter().chain(&border.corners) {
                unsafe { piece.SetContent(None)? };
            }
            return Ok(());
        }
        let wide = state.border();
        let (w, h) = (w.max(1.0), h.max(1.0));
        // Whole pixels. In a window too small for four whole corners each gets half of it. The straight pieces of a
        // curve meet the side at a small angle, which brings the inner one a hundredth of a pixel further.
        let corner = (shapes.reach() - 0.05).ceil();
        let (x, y) = (corner.min((w / 2.0).floor()), corner.min((h / 2.0).floor()));
        let colors = state.colors();
        let shades = self.border(colors)?;
        let step = h / SHADES as f32;
        let strips = [
            (x, 0.0, w - x, wide),
            (x, h - wide, w - x, h),
            (0.0, y, wide, h - y),
            (w - wide, y, w, h - y),
        ];
        for (side, (left, top, right, bottom)) in border.sides.iter().zip(strips) {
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
        let shades = |from: f32, to: f32| {
            let at = |down: f32| shade(colors, down / h).map(|v| v.round() as u8);
            let ends = [at(from), at(to)];
            let far = |i: usize| ends[0][i].abs_diff(ends[1][i]) > 2;
            if (0..4).any(far) {
                ends
            } else {
                [at((from + to) / 2.0); 2]
            }
        };
        let kind = Corners {
            look: state.look,
            dpi: state.dpi,
            wide: wide as u32,
            part: shapes.part.to_bits(),
            shades: [shades(0.0, y), shades(h - y, h)],
        };
        let all = 2.0 * corner;
        let surface = self.corner(kind, shapes, all as usize)?;
        for (piece, (is_right, is_lower)) in
            border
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

    /// How much of each pixel in the corners of a window belongs to its contents and to all of it, in the colours that
    /// `act::Suit` wants, and how large each corner is.
    pub fn corners(&mut self, state: State, (w, h): (i32, i32)) -> (Vec<u8>, i32) {
        let shapes = self.shapes(state, w as f32, h as f32);
        let wide = state.border();
        let cut = shapes.reach().ceil().max(wide + 1.0) as i32;
        let [window, contents] = covers(&shapes, wide, 2 * cut as usize);
        let pixels = window.into_iter().zip(contents);
        let pixels = pixels.flat_map(|(window, contents)| {
            let [window, contents] = [window, contents].map(|v| (255.0 * v).round() as u8);
            [0, window, contents, 255]
        });
        (pixels.collect(), cut)
    }

    fn corner(
        &mut self,
        kind: Corners,
        shapes: &Shapes,
        across: usize,
    ) -> Result<&IDCompositionSurface> {
        if !self.corners.contains_key(&kind) {
            // With strong colours there is one for each height of a window.
            if self.corners.len() >= 64 {
                self.corners.clear();
            }
            let [window, picture] = covers(shapes, kind.wide as f32, across);
            let pixel = |i: usize| {
                let (window, picture) = (window[i], picture[i]);
                if picture == 1.0 {
                    return [0; 4];
                }
                // As much as shows beside the picture, although that lies over all of the pixel.
                let part = ((window - picture) / (1.0 - picture)).max(0.0);
                let row = i / across;
                let [from, to] = kind.shades[row * 2 / across];
                let down = (row % (across / 2)) as f32 + 0.5;
                let down = down / (across / 2) as f32;
                let [r, g, b, a] = std::array::from_fn(|i| {
                    let [from, to] = [from[i], to[i]].map(f32::from);
                    (part * (from + (to - from) * down)).round() as u8
                });
                [b, g, r, a]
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

    fn fade(&self, dress: &mut Dress, state: State, keeps: bool) -> Result<()> {
        let picture = dress.picture.outer();
        match &mut dress.fade {
            Some(fade) => fade.turn(&self.dcomp, picture, state, keeps)?,
            none => *none = Some(Fade::new(&self.dcomp, picture, state, keeps)?),
        }
        Ok(())
    }

    fn border(&mut self, colors: [Color; 2]) -> Result<&IDCompositionSurface> {
        if !self.borders.contains_key(&colors) {
            let pixel = |row: usize| {
                let shade = shade(colors, (row as f32 + 0.5) / SHADES as f32);
                let [r, g, b, a] = shade.map(|v| v.round() as u8);
                [b, g, r, a]
            };
            let column: Vec<u8> = (0..SHADES).flat_map(pixel).collect();
            let surface = self.surface([1, SHADES], &column)?;
            self.borders.insert(colors, surface);
        }
        Ok(&self.borders[&colors])
    }

    fn cut(&self) -> Result<Cut> {
        let visual = || unsafe {
            let visual = self.dcomp.CreateVisual()?;
            visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            visual.cast::<IDCompositionVisual>()
        };
        let nested = [visual()?, visual()?, visual()?, visual()?];
        for both in nested.windows(2) {
            unsafe { both[0].AddVisual(&both[1], true, None)? };
        }
        Ok(Cut(nested))
    }

    /// Whether a window with this look is cut along a path, which costs DWM more than all the rest of it. Its own corners
    /// cost next to nothing, but cut each thing in the window by itself. If the window is `layered`, several of them have
    /// their edges in the same place, and all of these would be seen.
    pub fn takes_path(&self, look: &Look, layered: bool) -> bool {
        self.paths.is_some() && (layered || !look.is_elliptical())
    }

    /// What the picture of a window of this size is cut to, which takes the InteropCompositor.
    pub fn clip(&mut self, w: f32, h: f32, state: State) -> Result<CompositionGeometricClip> {
        let (shapes, wide) = (self.shapes(state, w, h), state.border());
        self.path(&shapes.inner, w - 2.0 * wide, h - 2.0 * wide)
    }

    fn path(&self, shape: &Shape, w: f32, h: f32) -> Result<CompositionGeometricClip> {
        let (compositor, d2d) = self.paths.as_ref().ok_or(Error::from(E_NOTIMPL))?;
        let outline = shape.around(w.max(0.0), h.max(0.0));
        clip(compositor, polygon(d2d, &outline)?)
    }

    /// Cuts all that is in `cut` to a rectangle with such corners.
    fn shape(
        &self,
        cut: &Cut,
        w: f32,
        h: f32,
        shape: &Shape,
        look: &Look,
        layered: bool,
    ) -> Result<()> {
        let (w, h) = (w.max(0.0), h.max(0.0));
        let (nothing, [outer, nested @ ..]) = (None::<&IDCompositionClip>, &cut.0);
        if self.takes_path(look, layered) && shape.reach() > 0.0 {
            for visual in nested {
                unsafe { visual.SetClip(nothing)? };
            }
            return outer.cast::<Visual>()?.SetClip(&self.path(shape, w, h)?);
        }
        unsafe { outer.SetClip(nothing)? };
        let ellipses = shape.ellipses(&look.corner);
        let all = D2D_RECT_F {
            right: w,
            bottom: h,
            ..Default::default()
        };
        for (i, visual) in nested.iter().enumerate() {
            self.round(visual, all, ellipses.map(|all| all[i]))?;
        }
        Ok(())
    }

    /// Cuts a visual to a rectangle with elliptical corners, which takes no InteropCompositor.
    pub fn round(
        &self,
        visual: &IDCompositionVisual,
        part: D2D_RECT_F,
        corners: [(f32, f32); 4],
    ) -> Result<()> {
        // DWM makes each a polygon of a few sides, whose ends are on the ellipse. With this much less, it cuts off no more
        // than that would, whatever the size.
        let [a, b, c, d] = corners.map(|(x, y)| ((x - 0.5).max(0.0), (y - 0.5).max(0.0)));
        unsafe {
            let clip = self.dcomp.CreateRectangleClip()?;
            clip.SetLeft2(part.left)?;
            clip.SetTop2(part.top)?;
            clip.SetRight2(part.right)?;
            clip.SetBottom2(part.bottom)?;
            clip.SetTopLeftRadiusX2(a.0)?;
            clip.SetTopLeftRadiusY2(a.1)?;
            clip.SetTopRightRadiusX2(b.0)?;
            clip.SetTopRightRadiusY2(b.1)?;
            clip.SetBottomRightRadiusX2(c.0)?;
            clip.SetBottomRightRadiusY2(c.1)?;
            clip.SetBottomLeftRadiusX2(d.0)?;
            clip.SetBottomLeftRadiusY2(d.1)?;
            visual.SetClip(&clip)
        }
    }
}

/// What one window wears.
pub struct Dress {
    /// All the rest is in here.
    pub all: IDCompositionVisual,
    /// Of a window that is not active, and of one that is.
    borders: [Border; 2],
    turn: Pair,
    /// For DWM's picture of the window, cut to what is inside the border, which also cuts off the
    /// line that DWM draws there.
    pub picture: Cut,
    pub fade: Option<Fade>,
    /// See `Dresser::fit`.
    fitted: Option<(RECT, State, bool, bool)>,
}

/// Leaves out what is below the picture: that may let something through.
struct Border {
    all: IDCompositionVisual3,
    sides: [IDCompositionVisual; 4],
    corners: [IDCompositionVisual; 4],
}

impl Dress {
    /// Goes on with the change that the border of another one was in. It has to be fitted again then, which is true.
    pub fn go_on(&mut self, dcomp: &IDCompositionDesktopDevice, other: &Self) -> Result<bool> {
        let goes = self.turn.go_on(dcomp, &other.turn)?;
        if goes {
            self.fitted = None;
        }
        Ok(goes)
    }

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
    dpi: u32,
    wide: u32,
    /// Its bits. Less than 1 only in tiny windows.
    part: u32,
    /// Where the upper two begin and end, and the lower two. One shade is enough where no one sees the difference,
    /// and with that most windows have the same corners.
    shades: [[Color; 2]; 2],
}

/// Visuals one in the other that together cut what is in the innermost. Effects and paths belong to the outermost, for
/// each visual with one of them costs a surface, and so do DWM's own corners on a visual with an effect.
pub struct Cut([IDCompositionVisual; 4]);

impl Cut {
    pub fn outer(&self) -> &IDCompositionVisual {
        &self.0[0]
    }

    pub fn inner(&self) -> &IDCompositionVisual {
        &self.0[3]
    }

    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        let outer: IDCompositionVisual3 = self.outer().cast()?;
        unsafe { outer.SetOpacity2(opacity) }
    }
}

/// How much of each pixel belongs to a window of this size, and how much to its contents inside the border.
fn covers(shapes: &Shapes, wide: f32, across: usize) -> [Vec<f32>; 2] {
    [(&shapes.outer, 0.0), (&shapes.inner, wide)].map(|(shape, inside)| {
        let length = across as f32 - 2.0 * inside;
        let outline = shape.around(length, length);
        coverage(&outline, Vector2::new(inside, inside), [across; 2])
    })
}

/// The border's colour this part of the way down, from 0 to 255 and premultiplied.
pub fn shade(colors: [Color; 2], down: f32) -> [f32; 4] {
    let [top, bottom] = colors.map(|color| {
        let [r, g, b, a] = color.map(f32::from);
        [r, g, b, 255.0].map(|v| v / 255.0 * a)
    });
    std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * down)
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

fn polygon(d2d: &ID2D1Factory1, points: &[Vector2]) -> Result<ID2D1Geometry> {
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
