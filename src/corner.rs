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
}

impl Shapes {
    pub fn new(state: State) -> Self {
        let radius = state.look.radius * state.scale();
        let outer = Shape::new(radius, state.look.exponent);
        Self {
            inner: outer.inside(state.border()),
            outer,
            part: 1.0,
            border: state.border(),
        }
    }

    /// Those of a window of this size.
    pub fn fitting(&self, w: f32, h: f32) -> Self {
        let part = self.outer.room(w, h);
        if part == 1.0 {
            return self.clone();
        }
        let outer = self.outer.scaled(part);
        let inner = outer.inside(self.border);
        let [w, h] = [w, h].map(|length| length - 2.0 * self.border);
        Self {
            inner: inner.scaled(inner.room(w, h)),
            outer,
            part,
            border: self.border,
        }
    }
}

impl Shape {
    pub fn new(radius: f32, exponent: f32) -> Self {
        let mut corner = vec![Vector2::zero()];
        if radius > 0.0 {
            corner = curve(exponent);
            corner.iter_mut().for_each(|p| *p = *p * radius);
            corner = thinned(&corner);
        }
        Self(std::array::from_fn(|_| corner.clone()))
    }

    fn scaled(&self, by: f32) -> Self {
        let corners = self.0.each_ref();
        Self(corners.map(|corner| corner.iter().map(|p| p * by).collect()))
    }

    /// What is left of it `wide` away from its edge.
    fn inside(&self, wide: f32) -> Self {
        Self(self.0.each_ref().map(|corner| inside(corner, wide)))
    }

    /// How far the corners reach into the window.
    pub fn reach(&self) -> f32 {
        let all = self.0.iter().flatten();
        all.fold(0.0, |far, p| far.max(p.X).max(p.Y))
    }

    /// How far from both sides the curve of the upper left corner is where that is the same.
    pub fn depth(&self) -> f32 {
        let ends = self.0[0].windows(2).find(|ends| ends[1].X >= ends[1].Y);
        ends.map_or(0.0, |ends| {
            let [before, after] = [ends[0], ends[1]].map(|p| p.X - p.Y);
            let at = ends[0] + (ends[1] - ends[0]) * (before / (before - after));
            at.X
        })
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

/// Without the points in the middle of a straight line, whose edge DWM draws unevenly when it is made of many pieces.
fn thinned(curve: &[Vector2]) -> Vec<Vector2> {
    let mut thin = vec![curve[0]];
    let mut at = 0;
    while at + 1 < curve.len() {
        let is_straight = |next: &usize| {
            let mut between = curve[at + 1..*next].iter();
            between.all(|p| distance(p, curve[at], curve[*next]) < 0.001)
        };
        let far = (at + 1..curve.len()).take_while(is_straight).last();
        at = far.unwrap_or(at + 1);
        thin.push(curve[at]);
    }
    thin
}

/// The curve that runs `wide` away from another one, seen from where the sides meet that do so as well.
fn inside(curve: &[Vector2], wide: f32) -> Vec<Vector2> {
    // With as much of both sides as the curve may cut off.
    let (first, last) = (curve[0], curve[curve.len() - 1]);
    let far = 4.0 * wide;
    let mut line = vec![Vector2::new(0.0, first.Y + far)];
    line.extend(curve);
    line.push(Vector2::new(last.X + far, 0.0));
    line.dedup_by(|b, a| a.distance(b) < 1e-4);
    // Inwards from each piece of it.
    let across: Vec<Vector2> = line
        .windows(2)
        .map(|ends| {
            let along = (ends[1] - ends[0]).normalize();
            Vector2::new(-along.Y, along.X)
        })
        .collect();
    let mut moved = vec![line[0] + across[0] * wide];
    for (at, sides) in line[1..].iter().zip(across.windows(2)) {
        // Where the lines beside both pieces meet, but not too far from a sharp point.
        let both = 1.0 + sides[0].dot(&sides[1]);
        if both > 0.5 {
            moved.push(at + (sides[0] + sides[1]) * (wide / both));
        } else {
            moved.extend([sides[0], sides[1]].map(|side| at + side * wide));
        }
    }
    moved.push(line[line.len() - 1] + across[across.len() - 1] * wide);
    // Where the curve turns more sharply than that, it runs back and forth too near to it.
    let is_near = |at: &Vector2| {
        let mut pieces = line.windows(2);
        pieces.any(|ends| distance(at, ends[0], ends[1]) < wide - 0.005)
    };
    let mut kept: Vec<usize> = (0..moved.len()).collect();
    kept.retain(|&i| !is_near(&moved[i]));
    let corner = Vector2::new(wide, wide);
    let mut found = vec![];
    for (i, &at) in kept.iter().enumerate() {
        found.push(moved[at] - corner);
        if let Some(&next) = kept.get(i + 1).filter(|&&next| next > at + 1) {
            let ends = [moved[at], moved[at + 1], moved[next - 1], moved[next]];
            found.extend(crossing(ends).map(|at| at - corner));
        }
    }
    // The sides are no part of it.
    let begin = found.iter().rposition(|p| p.X < 1e-4).unwrap_or(0);
    found.drain(..begin);
    let end = found.iter().position(|p| p.Y < 1e-4);
    found.truncate(end.map_or(found.len(), |end| end + 1));
    found
}

/// From a point to a piece of a line.
fn distance(at: &Vector2, from: Vector2, to: Vector2) -> f32 {
    let (along, off) = (to - from, at - from);
    let part = off.dot(&along) / along.length_squared();
    off.distance(&(along * part.clamp(0.0, 1.0)))
}

/// Where the first two of these points and the last two are the ends of lines that cross.
fn crossing([a, b, c, d]: [Vector2; 4]) -> Option<Vector2> {
    let area = |u: Vector2, v: Vector2| u.X * v.Y - u.Y * v.X;
    let all = area(b - a, d - c);
    let (one, other) = (area(c - a, d - c) / all, area(c - a, b - a) / all);
    let is_on = |part: f32| (-0.001..=1.001).contains(&part);
    (is_on(one) && is_on(other)).then(|| a + (b - a) * one)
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
        let outer = Shape::new(20.0, 2.618);
        let shapes = Shapes {
            inner: outer.inside(2.0),
            outer,
            part: 1.0,
            border: 2.0,
        };
        let whole = shapes.fitting(40.0, 41.0);
        assert_eq!((whole.part, whole.outer.reach()), (1.0, 20.0));
        let small = shapes.fitting(100.0, 10.0);
        assert_eq!((small.part, small.outer.reach()), (0.25, 5.0));
        assert!((small.inner.reach() - 3.0).abs() < 0.01);
        assert_eq!(shapes.fitting(0.0, 10.0).outer.reach(), 0.0);
    }

    /// Everything that is further than the border is wide from the edge of the window, and nothing else.
    #[test]
    fn a_border_is_as_wide_in_the_corners() {
        let mut all = 0;
        for exponent in [1.0, 1.5, 2.0, 2.618, 4.0, 20.0] {
            for radius in [0.0, 2.0, 16.25, 60.0] {
                let outer = Shape::new(radius, exponent);
                let mut edge = vec![Vector2::new(0.0, 200.0)];
                edge.extend(&outer.0[0]);
                edge.push(Vector2::new(200.0, 0.0));
                for wide in [1.0, 3.0, 15.0] {
                    let inner = outer.inside(wide).around(500.0, 500.0);
                    let far = (radius + wide) as i32 + 3;
                    for (x, y) in (0..far * far).map(|i| (i % far, i / far)) {
                        let at = Vector2::new(x as f32 + 0.37, y as f32 + 0.41);
                        // Outside, the wrong side of the edge may be as far away.
                        let within = |outline: &[Vector2], at: Vector2| {
                            let spans = spans(outline, at.Y);
                            spans.iter().any(|&[from, to]| from <= at.X && at.X < to)
                        };
                        if !within(&outer.around(500.0, 500.0), at) {
                            continue;
                        }
                        let pieces = edge.windows(2).filter(|ends| ends[0] != ends[1]);
                        let away = pieces.map(|ends| distance(&at, ends[0], ends[1]));
                        let away = away.fold(f32::MAX, f32::min);
                        if (away - wide).abs() > 0.02 {
                            all += 1;
                            assert_eq!(
                                within(&inner, at - Vector2::new(wide, wide)),
                                away > wide,
                                "{exponent}, {radius} and {wide}: {away} from {at:?}"
                            );
                        }
                    }
                }
            }
        }
        assert!(all > 50_000, "{all}");
    }

    #[test]
    fn a_wide_border_leaves_no_curve() {
        let inner = Shape::new(4.0, 2.618).inside(12.0);
        assert_eq!(inner.reach(), 0.0);
    }
}
