//! What the look puts around DWM's picture of a window: corners cut along a curve, a
//! border along the same curve, and other colours.
use crate::corner::{Shape, Shapes, coverage};
use crate::fade::Pair;
use crate::look::{Color, Form, State};
use crate::mixture::Mixture;
use crate::overlay::size;
use crate::shadow::upload;
use std::collections::HashMap;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::UI::Composition::{CompositionGeometricClip, CompositionPath, Compositor};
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

/// Lets go of all that is kept if there is too much of it for one more. Most of what windows wear on their way from one look
/// to another is never needed again.
pub fn make_room<K, V>(kept: &mut HashMap<K, V>) {
    if kept.len() >= 64 {
        kept.clear();
    }
}

/// Makes and fits what windows wear.
pub struct Dresser {
    dcomp: IDCompositionDesktopDevice,
    /// What it takes to cut along a path. None without the InteropCompositor.
    paths: Option<(Compositor, ID2D1Factory1)>,
    /// Of large windows, whatever their colours are.
    shapes: HashMap<Form, Shapes>,
    /// By their colours: one column from top to bottom, to be stretched.
    borders: HashMap<[Color; 2], IDCompositionSurface>,
    /// The border's four corners, side by side as in a tiny window.
    corners: HashMap<Corners, IDCompositionSurface>,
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
            let border = || {
                let border: IDCompositionVisual3 = self.dcomp.CreateVisual()?.cast()?;
                all.AddVisual(&border, false, None)?;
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
            if self.paths.is_none() {
                all.AddVisual(picture.outer(), false, None)?; // Above them.
            }
            Ok(Dress {
                turn: Pair::new([borders[0].all.clone(), borders[1].all.clone()]),
                borders,
                all,
                picture,
                tint: Tint::default(),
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
        let (shapes, wide) = (self.shapes(state, w, h), state.border());
        let (left, top) = (frame.left as f32, frame.top as f32);
        place(&dress.all, left, top)?;
        place(dress.picture.outer(), wide, wide)?;
        if self.paths.is_none() {
            let (inner_w, inner_h) = (w - 2.0 * wide, h - 2.0 * wide);
            self.shape(
                &dress.picture,
                inner_w,
                inner_h,
                &shapes.inner,
                &state.form(),
            )?;
        }
        let colors = |active| state.with_focus(active).border_color;
        let [top, bottom] = colors(true).map(|color| color[3] as f32 / 255.0);
        dress.turn.turn(&self.dcomp, state, (top + bottom) / 2.0)?;
        // The one that goes has only its colours from before, for the window has another shape already.
        for (active, is_seen) in [false, true].into_iter().zip(dress.turn.seen()) {
            if is_seen {
                let border = &dress.borders[active as usize];
                self.surround(border, (w, h), &shapes, state, colors(active))?;
            }
        }
        dress.fitted = Some((frame, state));
        Ok(())
    }

    /// Those of a window of this size.
    fn shapes(&mut self, state: State, w: f32, h: f32) -> Shapes {
        let (form, paths) = (state.form(), self.paths.is_some());
        if !self.shapes.contains_key(&form) {
            make_room(&mut self.shapes);
            self.shapes.insert(form, Shapes::new(form, paths));
        }
        self.shapes[&form].fitting(w, h)
    }

    /// Draws the border from pieces, because a path as large as the window costs DWM more than all
    /// the rest of the look when it has to draw the window in every frame.
    fn surround(
        &mut self,
        border: &Border,
        (w, h): (f32, f32),
        shapes: &Shapes,
        state: State,
        colors: [Color; 2],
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
            form: state.form(),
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

    /// Where the contents of a window are that is as large as that.
    pub fn mask(&mut self, state: State, [w, h]: [i32; 2]) -> Mask {
        Mask::new(
            &self.shapes(state, w as f32, h as f32),
            state.border(),
            [w, h],
        )
    }

    fn corner(
        &mut self,
        kind: Corners,
        shapes: &Shapes,
        across: usize,
    ) -> Result<&IDCompositionSurface> {
        if !self.corners.contains_key(&kind) {
            // With strong colours there is one for each height of a window.
            make_room(&mut self.corners);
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

    fn border(&mut self, colors: [Color; 2]) -> Result<&IDCompositionSurface> {
        if !self.borders.contains_key(&colors) {
            let pixel = |row: usize| {
                let shade = shade(colors, (row as f32 + 0.5) / SHADES as f32);
                let [r, g, b, a] = shade.map(|v| v.round() as u8);
                [b, g, r, a]
            };
            let column: Vec<u8> = (0..SHADES).flat_map(pixel).collect();
            let surface = self.surface([1, SHADES], &column)?;
            make_room(&mut self.borders);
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
        if self.paths.is_some() {
            return Ok(Cut(vec![visual()?])); // `glass::Front` has a mask for all of it.
        }
        let nested = vec![visual()?, visual()?, visual()?, visual()?];
        for both in nested.windows(2) {
            unsafe { both[0].AddVisual(&both[1], true, None)? };
        }
        Ok(Cut(nested))
    }

    /// What the picture of a window of this size is cut to, which takes the InteropCompositor, and costs DWM much more than
    /// a mask.
    pub fn clip(&mut self, w: f32, h: f32, state: State) -> Result<CompositionGeometricClip> {
        let (shapes, wide) = (self.shapes(state, w, h), state.border());
        let (compositor, d2d) = self.paths.as_ref().ok_or(Error::from(E_NOTIMPL))?;
        let (w, h) = ((w - 2.0 * wide).max(0.0), (h - 2.0 * wide).max(0.0));
        clip(compositor, polygon(d2d, &shapes.inner.around(w, h))?)
    }

    /// Cuts all that is in `cut` to a rectangle with such corners, for want of the InteropCompositor. DWM does so with each
    /// thing in it by itself.
    fn shape(&self, cut: &Cut, w: f32, h: f32, shape: &Shape, form: &Form) -> Result<()> {
        let ellipses = shape.ellipses(&form.corner);
        let all = D2D_RECT_F {
            right: w.max(0.0),
            bottom: h.max(0.0),
            ..Default::default()
        };
        for (i, visual) in cut.0[1..].iter().enumerate() {
            self.round(visual, all, ellipses.map(|all| all[i]))?;
        }
        Ok(())
    }

    /// Cuts a visual to a rectangle with elliptical corners.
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
    /// Of `picture`.
    pub tint: Tint,
    /// See `Dresser::fit`.
    fitted: Option<(RECT, State)>,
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
}

/// What DWM makes of all colours in a visual. None while they stay as they are, for an effect costs GPU time even when it
/// does nothing.
#[derive(Default)]
pub struct Tint(Option<(IDCompositionColorMatrixEffect, Mixture)>);

impl Tint {
    pub fn set(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        visual: &IDCompositionVisual,
        to: Mixture,
    ) -> Result<()> {
        if self.0.as_ref().map_or(Mixture::SAME, |known| known.1) == to {
            return Ok(());
        }
        let done = self.change(dcomp, visual, to);
        // Rather no other colours than wrong ones.
        if to == Mixture::SAME || done.is_err() {
            self.0 = None;
            unsafe { visual.SetEffect(None::<&IDCompositionEffect>)? };
        }
        done
    }

    fn change(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        visual: &IDCompositionVisual,
        to: Mixture,
    ) -> Result<()> {
        if to == Mixture::SAME {
            return Ok(());
        }
        let effect = match &self.0 {
            Some((effect, _)) => effect.clone(),
            None => unsafe {
                let dcomp: IDCompositionDevice3 = dcomp.cast()?;
                let effect = dcomp.CreateColorMatrixEffect()?;
                // Colours come times their opacity and are to stay so, see `Mixture::matrix`.
                effect.SetAlphaMode(D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT)?;
                effect.SetClampOutput(true)?;
                visual.SetEffect(&effect)?;
                effect
            },
        };
        unsafe { effect.SetMatrix(&to.matrix())? };
        self.0 = Some((effect, to));
        Ok(())
    }

    #[cfg(test)]
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }
}

/// What the corners of a border depend on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Corners {
    form: Form,
    wide: u32,
    /// Its bits. Less than 1 only in tiny windows.
    part: u32,
    /// Where the upper two begin and end, and the lower two. One shade is enough where no one sees the difference,
    /// and with that most windows have the same corners.
    shades: [[Color; 2]; 2],
}

/// Visuals one in the other that together cut what is in the innermost, or a single one that cuts nothing. The outermost
/// never does. An effect belongs there: together with DWM's own corners on one visual, it makes these much more expensive.
pub struct Cut(Vec<IDCompositionVisual>);

impl Cut {
    pub fn outer(&self) -> &IDCompositionVisual {
        &self.0[0]
    }

    pub fn inner(&self) -> &IDCompositionVisual {
        &self.0[self.0.len() - 1]
    }
}

/// Opaque where the contents of a window are.
pub struct Mask {
    pub size: (i32, i32),
    /// How much at each end of each direction may not be stretched. The rest is the same all along.
    pub insets: [i32; 2],
    /// All four colours are the same.
    pub pixels: Vec<u8>,
}

impl Mask {
    fn new(shapes: &Shapes, wide: f32, sides: [i32; 2]) -> Self {
        let corner = shapes.reach().max(wide).ceil() as i32;
        // Two pixels between the corners are enough. If there is no room for them, it is as long as the window.
        let least = 2 * corner + 2;
        let [w, h] = sides.map(|side| side.clamp(1, least));
        let insets = sides.map(|side| if side < least { 0 } else { corner });
        let inside = |side: i32| (side as f32 - 2.0 * wide).max(0.0);
        let outline = shapes.inner.around(inside(w), inside(h));
        let all = coverage(&outline, Vector2::new(wide, wide), [w as usize, h as usize]);
        let pixels = all.iter().flat_map(|v| [(255.0 * v).round() as u8; 4]);
        Self {
            size: (w, h),
            insets,
            pixels: pixels.collect(),
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn only_what_is_the_same_all_along_is_stretched_in_a_mask() {
        for corner in ["2", "2.618", "'squircle'", "'bevel'", "'scoop'", "'notch'"] {
            for (radius, border) in [(0, 0), (0, 3), (13, 1), (30, 1), (30, 4), (9, 20)] {
                let text =
                    format!("[look]\ncorner = {corner}\nradius = {radius}\nborder = {border}");
                let look = Settings::of(&text).choice(&Default::default()).look.clone();
                for (dpi, sides) in [
                    (96, [999, 999]),
                    (144, [999, 999]),
                    (144, [999, 41]),
                    (144, [33, 999]),
                    (120, [51, 47]),
                ] {
                    let state = State {
                        dpi,
                        ..State::of(look.clone())
                    };
                    let [w, h] = sides.map(|side| side as f32);
                    let shapes = Shapes::new(state.form(), true).fitting(w, h);
                    let wide = state.border();
                    let mask = Mask::new(&shapes, wide, sides);
                    let (w, h) = mask.size;
                    let at = |x: i32, y: i32| mask.pixels[(4 * (y * w + x)) as usize];
                    let [x, y] = mask.insets;
                    let of = format!("{text}, {dpi} dpi, {sides:?}");
                    assert!(x > 0 || w == sides[0], "{of}");
                    assert!(y > 0 || h == sides[1], "{of}");
                    let is_in = |at: i32, side: i32| at >= wide as i32 && at < side - wide as i32;
                    for (x, down) in (x..w - x)
                        .filter(|_| x > 0)
                        .flat_map(|x| (0..h).map(move |y| (x, y)))
                    {
                        assert_eq!(at(x, down), 255 * is_in(down, h) as u8, "{of}, {x},{down}");
                    }
                    for (along, y) in (y..h - y)
                        .filter(|_| y > 0)
                        .flat_map(|y| (0..w).map(move |x| (x, y)))
                    {
                        assert_eq!(
                            at(along, y),
                            255 * is_in(along, w) as u8,
                            "{of}, {along},{y}"
                        );
                    }
                }
            }
        }
    }
}
