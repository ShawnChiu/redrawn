//! The outlines of windows: rectangles with a curve in each corner.
use crate::look::State;
use windows_numerics::Vector2;

/// The curves of the corners, clockwise from the upper left one. Each goes from the upright side of the window to the
/// level one, seen from where both meet, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape([Vec<Vector2>; 4]);

/// The outline of a window, and that of the picture inside its border.
#[derive(Clone)]
pub struct Shapes {
    pub outer: Shape,
    pub inner: Shape,
    /// How large the corners are in a window that has no room for whole ones, or else 1.
    pub part: f32,
    pub border: f32,
    radius: f32,
    exponent: f32,
}

impl Shapes {
    pub fn new(state: State) -> Self {
        let radius = state.look.radius * state.scale();
        Self::with(radius, state.look.exponent, state.border())
    }

    pub fn with(radius: f32, exponent: f32, border: f32) -> Self {
        Self {
            outer: Shape::new(radius, exponent),
            inner: Shape::new(radius - border, exponent),
            part: 1.0,
            border,
            radius,
            exponent,
        }
    }

    /// Those of a window of this size.
    pub fn fitting(&self, w: f32, h: f32) -> Self {
        let part = self.outer.room(w, h);
        if part == 1.0 {
            return self.clone();
        }
        Self {
            part,
            ..Self::with(self.radius * part, self.exponent, self.border)
        }
    }
}

impl Shape {
    pub fn new(radius: f32, exponent: f32) -> Self {
        let mut corner = vec![Vector2::zero()];
        if radius > 0.0 {
            corner = curve(exponent);
            corner.iter_mut().for_each(|p| *p = *p * radius);
        }
        Self(std::array::from_fn(|_| corner.clone()))
    }

    /// How far the corners reach into the window.
    pub fn reach(&self) -> f32 {
        let all = self.0.iter().flatten();
        all.fold(0.0, |far, p| far.max(p.X).max(p.Y))
    }

    /// How much of the corners a rectangle of this size has room for.
    fn room(&self, w: f32, h: f32) -> f32 {
        let [a, b, c, d] = self.0.each_ref().map(|corner| {
            let far = |of: fn(&Vector2) -> f32| corner.iter().map(of).fold(0.0, f32::max);
            [far(|p| p.X), far(|p| p.Y)]
        });
        let sides = [
            (w, a[0] + b[0]),
            (h, b[1] + c[1]),
            (w, c[0] + d[0]),
            (h, d[1] + a[1]),
        ];
        let sides = sides.into_iter().filter(|(side, both)| both > side);
        let room = sides.map(|(side, both)| side.max(0.0) / both);
        room.fold(1.0, f32::min)
    }

    /// The outline of a rectangle of this size.
    pub fn around(&self, w: f32, h: f32) -> Vec<Vector2> {
        let [a, b, c, d] = &self.0;
        let a = a.iter().copied();
        let b = b.iter().rev().map(|p| Vector2::new(w - p.X, p.Y));
        let c = c.iter().map(|p| Vector2::new(w - p.X, h - p.Y));
        let d = d.iter().rev().map(|p| Vector2::new(p.X, h - p.Y));
        a.chain(b).chain(c).chain(d).collect()
    }
}

/// A quarter of the superellipse |x|^n + |y|^n = 1.
fn curve(exponent: f32) -> Vec<Vector2> {
    const STEPS: usize = 64;
    let between = (1..STEPS).map(|i| {
        let (sin, cos) = (std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32).sin_cos();
        let [x, y] = [cos, sin].map(|v| 1.0 - v.powf(2.0 / exponent));
        Vector2::new(x, y)
    });
    let ends = [Vector2::unit_y(), Vector2::unit_x()];
    let [first, last] = ends.map(std::iter::once);
    first.chain(between).chain(last).collect()
}

/// Where a level line runs inside an outline.
pub fn spans(outline: &[Vector2], y: f32) -> Vec<[f32; 2]> {
    let next = outline.iter().cycle().skip(1);
    let crossed = outline.iter().zip(next);
    let crossed = crossed.filter(|(a, b)| (a.Y <= y) != (b.Y <= y));
    let at = crossed.map(|(a, b)| a.X + (b.X - a.X) * (y - a.Y) / (b.Y - a.Y));
    let mut at: Vec<f32> = at.collect();
    at.sort_by(f32::total_cmp);
    at.as_chunks().0.to_vec()
}

/// How much of each pixel lies in an outline that begins at `from`, row by row. All of it only when that is exactly so.
pub fn coverage(outline: &[Vector2], from: Vector2, [w, h]: [usize; 2]) -> Vec<f32> {
    const FINE: usize = 16;
    let mut all = vec![0.0; w * h];
    for (i, line) in (0..h).flat_map(|y| (0..=FINE).map(move |i| (y, i))) {
        // The first and the last are the edges of the pixel, and count half.
        let part = if line % FINE == 0 { 0.5 } else { 1.0 } / FINE as f32;
        let down = i as f32 + (line as f32 / FINE as f32).clamp(0.001, 0.999);
        let row = &mut all[i * w..][..w];
        for span in spans(outline, down - from.Y) {
            let [left, right] = span.map(|x| x + from.X);
            let pixels = row.iter_mut().enumerate().take(right.ceil() as usize);
            for (x, pixel) in pixels.skip(left as usize) {
                let x = x as f32;
                *pixel += part * (right.min(x + 1.0) - left.max(x));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_is_whole_only_when_nothing_is_missing() {
        let shape = Shape::new(8.0, 2.0);
        let (w, h) = (30, 20);
        let all = coverage(&shape.around(26.0, 17.0), Vector2::new(3.0, 1.0), [w, h]);
        let area: f32 = all.iter().sum();
        let wanted = 26.0 * 17.0 - (4.0 - std::f32::consts::PI) * 64.0;
        assert!((area - wanted).abs() < 0.1, "{area} instead of {wanted}");
        for (i, &seen) in all.iter().enumerate() {
            // From the middle of the nearest corner's circle to the outermost point of the pixel.
            let out = |at: usize, from: f32, length: f32| {
                let into = (at as f32 - from).min(from + length - 1.0 - at as f32);
                (8.0 - into, into < 0.0)
            };
            let (x, y) = (out(i % w, 3.0, 26.0), out(i / w, 1.0, 17.0));
            let far = x.0.max(0.0).hypot(y.0.max(0.0));
            if x.1 || y.1 {
                assert_eq!(seen, 0.0, "at {i}");
            } else if (far - 8.0).abs() > 0.01 {
                assert_eq!(seen == 1.0, far < 8.0, "{seen} at {i}");
            }
        }
    }

    #[test]
    fn corners_shrink_with_the_window() {
        let shapes = Shapes::with(20.0, 2.618, 2.0);
        let whole = shapes.fitting(40.0, 41.0);
        assert_eq!((whole.part, whole.outer.reach()), (1.0, 20.0));
        let small = shapes.fitting(100.0, 10.0);
        assert_eq!((small.outer.reach(), small.inner.reach()), (5.0, 3.0));
        assert_eq!(shapes.fitting(0.0, 10.0).outer.reach(), 0.0);
    }
}
