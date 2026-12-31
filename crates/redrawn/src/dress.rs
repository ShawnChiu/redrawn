//! What the look puts around DWM's picture of a window: corners cut along a curve, a
//! border along the same curve, and other colours.
use crate::corner::{Shape, Shapes, coverage};
use crate::look::{Color, Colors, Form, State};
use crate::overlay::size;
use crate::patch::{Round, Taken};
use crate::shadow::upload;
use redrawn_config::mixture::Mixture;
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
    /// By their colours, in the bits of these: one column from top to bottom, to be stretched.
    borders: HashMap<[[u32; 4]; 2], IDCompositionSurface>,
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
            let piece = || {
                let piece = self.dcomp.CreateVisual()?;
                piece.SetBitmapInterpolationMode(
                    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                )?;
                // Soft edges of something stretched this much would reach far into it.
                piece.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                all.AddVisual(&piece, false, None)?;
                piece.cast()
            };
            let sides = [piece()?, piece()?, piece()?, piece()?];
            let corners = [piece()?, piece()?, piece()?, piece()?];
            if self.paths.is_none() {
                all.AddVisual(picture.outer(), false, None)?; // Above them.
            }
            Ok(Dress {
                sides,
                corners,
                all,
                picture,
                tint: Tint::default(),
                fitted: None,
            })
        }
    }

    /// `frame` is where the window's frame is, in the coordinates of the parent of `all`.
    pub fn fit(&mut self, dress: &mut Dress, frame: RECT, state: &State) -> Result<()> {
        let now = Fitted {
            frame,
            form: state.form(),
            colors: state.border_color(),
        };
        // None after a failure, so that all of it is done again.
        let before = dress.fitted.take();
        if before.as_ref() == Some(&now) {
            dress.fitted = before;
            return Ok(());
        }
        let (w, h) = size(&frame);
        let has_form = before.filter(|b| size(&b.frame) == (w, h) && b.form == now.form);
        let (w, h) = (w as f32, h as f32);
        let (shapes, wide) = (self.shapes(state, w, h), now.form.border);
        place(&dress.all, frame.left as f32, frame.top as f32)?;
        if has_form.is_none() {
            place(dress.picture.outer(), wide, wide)?;
        }
        if has_form.is_none() && self.paths.is_none() {
            let (inner_w, inner_h) = (w - 2.0 * wide, h - 2.0 * wide);
            let (cut, shape) = (&dress.picture, &shapes.inner);
            self.shape(cut, inner_w, inner_h, shape, &now.form)?;
        }
        if has_form.is_none_or(|before| before.colors != now.colors) {
            self.surround(dress, (w, h), &shapes, &now)?;
        }
        dress.fitted = Some(now);
        Ok(())
    }

    /// Those of a window of this size.
    fn shapes(&mut self, state: &State, w: f32, h: f32) -> Shapes {
        let (form, paths) = (state.form(), self.paths.is_some());
        if !self.shapes.contains_key(&form) {
            make_room(&mut self.shapes);
            self.shapes.insert(form.clone(), Shapes::new(&form, paths));
        }
        self.shapes[&form].fitting(w, h)
    }

    /// Draws the border from pieces, because a path as large as the window costs DWM more than all
    /// the rest of the look when it has to draw the window in every frame.
    fn surround(
        &mut self,
        dress: &Dress,
        (w, h): (f32, f32),
        shapes: &Shapes,
        Fitted { form, colors, .. }: &Fitted,
    ) -> Result<()> {
        let colors = *colors;
        if colors == [[0.0; 4]; 2] {
            for piece in dress.sides.iter().chain(&dress.corners) {
                unsafe { piece.SetContent(None)? };
            }
            return Ok(());
        }
        let wide = form.border;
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
        let shades = |from: f32, to: f32| {
            let at = |down: f32| shade(colors, down / h);
            let ends = [at(from), at(to)];
            let far = |i: usize| ends[0][i].abs_diff(ends[1][i]) > 2;
            if (0..4).any(far) {
                ends
            } else {
                [at((from + to) / 2.0); 2]
            }
        };
        let kind = Corners {
            form: form.clone(),
            part: shapes.part.to_bits(),
            shades: [shades(0.0, y), shades(h - y, h)],
        };
        let all = 2.0 * corner;
        let surface = self.corner(kind, shapes, all as usize)?;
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

    /// How much of each pixel in the corners of a window belongs to its contents and to all of it, in the colours that
    /// `act::Suit` wants, and how large each corner is.
    pub fn corners(&mut self, state: &State, (w, h): (i32, i32)) -> (Vec<u8>, i32) {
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

    /// Where the contents of a window are that is as large as that. Without what is to be filled if DWM has cut it `round`.
    pub fn mask(&mut self, state: &State, [w, h]: [i32; 2], round: Option<Round>) -> Mask {
        Mask::new(
            &self.shapes(state, w as f32, h as f32),
            state.border(),
            [w, h],
            round,
        )
    }

    /// How DWM has cut a window of this size, if that is to be filled.
    pub fn gaps(&mut self, state: &State, (w, h): (i32, i32)) -> Option<Round> {
        let (round, shapes) = (Round::of(state), self.shapes(state, w as f32, h as f32));
        round.leaves_gaps(&shapes, (w, h)).then_some(round)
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
            let [window, picture] = covers(shapes, kind.form.border, across);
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
            self.corners.insert(kind.clone(), surface);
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

    fn border(&mut self, colors: Colors) -> Result<&IDCompositionSurface> {
        let key = colors.map(|color| color.map(f32::to_bits));
        if !self.borders.contains_key(&key) {
            let pixel = |row: usize| {
                let [r, g, b, a] = shade(colors, (row as f32 + 0.5) / SHADES as f32);
                [b, g, r, a]
            };
            let column: Vec<u8> = (0..SHADES).flat_map(pixel).collect();
            let surface = self.surface([1, SHADES], &column)?;
            make_room(&mut self.borders);
            self.borders.insert(key, surface);
        }
        Ok(&self.borders[&key])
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
    pub fn clip(&mut self, w: f32, h: f32, state: &State) -> Result<CompositionGeometricClip> {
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
    /// Those of the border, which leaves out what is below the picture: that may let something through.
    sides: [IDCompositionVisual; 4],
    corners: [IDCompositionVisual; 4],
    /// For DWM's picture of the window, cut to what is inside the border, which also cuts off the
    /// line that DWM draws there.
    pub picture: Cut,
    /// Of `picture`.
    pub tint: Tint,
    fitted: Option<Fitted>,
}

/// All that `Dresser::fit` goes by.
#[derive(Clone, PartialEq)]
struct Fitted {
    frame: RECT,
    form: Form,
    colors: Colors,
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
                // Colours come times their opacity and are to stay so, see `matrix`.
                effect.SetAlphaMode(D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT)?;
                effect.SetClampOutput(true)?;
                visual.SetEffect(&effect)?;
                effect
            },
        };
        unsafe { effect.SetMatrix(&matrix(&to))? };
        self.0 = Some((effect, to));
        Ok(())
    }
}

/// A mixture for Direct2D, for colours that are already times their opacity.
fn matrix(mixture: &Mixture) -> D2D_MATRIX_5X4_F {
    let mut matrix = D2D_MATRIX_5X4_F::default();
    // Opacity stays as it is, and is what the fourth number has to be times.
    let rows = mixture.0.iter().chain([&[0.0, 0.0, 0.0, 1.0]]);
    for (to, row) in rows.enumerate() {
        for (from, value) in row.iter().enumerate() {
            unsafe { matrix.Anonymous.m[4 * from + to] = *value };
        }
    }
    matrix
}

/// What the corners of a border depend on.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Corners {
    form: Form,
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
    /// What has been taken out of it.
    pub taken: Option<Taken>,
}

impl Mask {
    fn new(shapes: &Shapes, wide: f32, sides: [i32; 2], round: Option<Round>) -> Self {
        let corner = shapes.reach().max(wide).ceil() as i32;
        let corner = corner.max(round.map_or(0, |round| round.reach()));
        // Two pixels between the corners are enough. If there is no room for them, it is as long as the window.
        let least = 2 * corner + 2;
        let [w, h] = sides.map(|side| side.clamp(1, least));
        let insets = sides.map(|side| if side < least { 0 } else { corner });
        let inside = |side: i32| (side as f32 - 2.0 * wide).max(0.0);
        let outline = shapes.inner.around(inside(w), inside(h));
        let mut all = coverage(&outline, Vector2::new(wide, wide), [w as usize, h as usize]);
        let taken = round.map(|round| round.take(&mut all, (w, h), shapes));
        Self {
            size: (w, h),
            insets,
            pixels: grey(&all),
            taken,
        }
    }
}

/// So much of all four colours.
pub fn grey(all: &[f32]) -> Vec<u8> {
    let pixels = all.iter().flat_map(|v| [(255.0 * v).round() as u8; 4]);
    pixels.collect()
}

/// How much of each pixel belongs to a window of this size, and how much to its contents inside the border.
fn covers(shapes: &Shapes, wide: f32, across: usize) -> [Vec<f32>; 2] {
    [(&shapes.outer, 0.0), (&shapes.inner, wide)].map(|(shape, inside)| {
        let length = across as f32 - 2.0 * inside;
        let outline = shape.around(length, length);
        coverage(&outline, Vector2::new(inside, inside), [across; 2])
    })
}

/// The border's colour this part of the way down, for a picture.
fn shade([top, bottom]: Colors, down: f32) -> Color {
    std::array::from_fn(|i| (255.0 * (top[i] + (bottom[i] - top[i]) * down)).round() as u8)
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

    const COLORS: [[f32; 3]; 5] = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.2, 0.4, 0.8],
    ];

    fn close(a: [f32; 3], b: [f32; 3]) {
        let near = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(near, "{a:?} is not {b:?}");
    }

    #[test]
    fn a_matrix_is_for_colours_times_their_opacity() {
        let invert = Mixture::named("invert").unwrap();
        for mixture in [invert, invert.then(Mixture::saturation(0.3))] {
            let matrix = unsafe { matrix(&mixture).Anonymous.m };
            for (color, opacity) in COLORS.into_iter().zip([1.0, 0.5, 0.0, 0.3, 0.9]) {
                let [r, g, b] = color.map(|v| v * opacity);
                let from = [r, g, b, opacity, 1.0];
                let to = |i| (0..5).map(|j| from[j] * matrix[4 * j + i]).sum::<f32>();
                close(
                    [to(0), to(1), to(2)],
                    mixture.of(color).map(|v| v * opacity),
                );
                assert_eq!(to(3), opacity);
            }
        }
    }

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
                    let shapes = Shapes::new(&state.form(), true).fitting(w, h);
                    let wide = state.border();
                    // With the corners as they are, and without what is to be filled there.
                    let round = Round::of(&state);
                    let gaps = round.leaves_gaps(&shapes, sides.into());
                    for round in [None, gaps.then_some(round)] {
                        let mask = Mask::new(&shapes, wide, sides, round);
                        let (w, h) = mask.size;
                        let at = |x: i32, y: i32| mask.pixels[(4 * (y * w + x)) as usize];
                        let [x, y] = mask.insets;
                        let of = format!("{text}, {dpi} dpi, {sides:?}, {round:?}");
                        assert!(x > 0 || w == sides[0], "{of}");
                        assert!(y > 0 || h == sides[1], "{of}");
                        let is_in =
                            |at: i32, side: i32| at >= wide as i32 && at < side - wide as i32;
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
}
