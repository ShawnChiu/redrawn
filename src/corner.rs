//! The outlines of windows: rectangles with a curve in each corner.
use crate::look::{Corner, LOOK, Line, State};
use windows_numerics::Vector2;

/// How many pieces a curve is made of. The longer they are, the more uneven DWM draws its edge.
const STEPS: usize = 256;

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
    /// Without `paths`, pictures cannot be cut along any curve. Then a circle has to do for most.
    pub fn new(state: State, paths: bool) -> Self {
        let look = state.look;
        let outer = Shape::new(std::array::from_fn(|i| {
            let corner = match &look.corner[i] {
                corner if paths || *corner == LOOK.corner[i] => corner,
                Corner::Power(f32::INFINITY) => &Corner::Power(f32::INFINITY),
                _ => &Corner::Power(2.0),
            };
            (look.radius[i] * state.scale(), corner)
        }));
        Self {
            inner: outer.inside(state.border()),
            outer,
            part: 1.0,
            border: state.border(),
        }
    }

    /// How far the corners of both reach into the window.
    pub fn reach(&self) -> f32 {
        self.outer.reach().max(self.border + self.inner.reach())
    }

    /// Those of a window of this size.
    pub fn fitting(&self, w: f32, h: f32) -> Self {
        // No corner gets more than half of a side.
        let room = |shape: &Shape, border: f32| {
            let half = (w.min(h) / 2.0 - border).max(0.0);
            if shape.reach() > half {
                half / shape.reach()
            } else {
                1.0
            }
        };
        let part = room(&self.outer, 0.0);
        if part == 1.0 && room(&self.inner, self.border) == 1.0 {
            return self.clone();
        }
        let outer = self.outer.scaled(part);
        let inner = outer.inside(self.border);
        Self {
            inner: inner.scaled(room(&inner, self.border)),
            outer,
            part,
            border: self.border,
        }
    }
}

impl Shape {
    /// From the radius of each corner and what it is cut along.
    pub fn new(corners: [(f32, &Corner); 4]) -> Self {
        Self(corners.map(|(radius, corner)| {
            let mut points = match *corner {
                Corner::Power(exponent) => points(Line::Power(exponent)),
                Corner::Drawn(line) => points(Line::Drawn(line)),
                Corner::Between(lines) => mixed(&lines),
            };
            points.iter_mut().for_each(|p| *p = *p * radius);
            tidied(points)
        }))
    }

    fn scaled(&self, by: f32) -> Self {
        let corners = self.0.each_ref();
        Self(corners.map(|corner| corner.iter().map(|p| p * by).collect()))
    }

    /// What is left of it `wide` away from its edge.
    fn inside(&self, wide: f32) -> Self {
        let corners = self.0.each_ref();
        // Most windows have four of the same.
        let first = inside(corners[0], wide);
        Self(corners.map(|corner| {
            if corner == corners[0] {
                first.clone()
            } else {
                inside(corner, wide)
            }
        }))
    }

    /// How far the corners reach into the window.
    pub fn reach(&self) -> f32 {
        self.0
            .iter()
            .map(|corner| reach(corner))
            .fold(0.0, f32::max)
    }

    /// For each corner the radii of three elliptical ones that together cut off the same, if it is one of those of
    /// `Look::is_elliptical`. For want of the InteropCompositor, a circle has to do for any other.
    pub fn ellipses(&self, corners: &[Corner; 4]) -> [[(f32, f32); 3]; 4] {
        // As parts of the radius. Their overlap is at most 0.2 % of it off the superellipse.
        const BUILT_IN: [(f32, f32); 3] = [(0.6469, 0.8984), (0.8984, 0.6469), (0.7984, 0.7984)];
        const CIRCLE: [(f32, f32); 3] = [(1.0, 1.0), (0.0, 0.0), (0.0, 0.0)];
        std::array::from_fn(|i| {
            let (parts, exponent) = match corners[i] {
                Corner::Power(n) if corners[i] == LOOK.corner[i] => (BUILT_IN, n),
                _ => (CIRCLE, 2.0),
            };
            // By how much the curve takes from the corner, for inside a border it is a little flatter.
            let radius = depth(&self.0[i]) / (1.0 - 0.5f32.powf(1.0 / exponent));
            parts.map(|(x, y)| (x * radius, y * radius))
        })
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

fn points(line: Line) -> Vec<Vector2> {
    match line {
        Line::Power(exponent) => curve(exponent),
        Line::Drawn(points) => points.iter().map(|&[x, y]| Vector2::new(x, y)).collect(),
    }
}

/// So much of each of these lines, point by point.
fn mixed(lines: &[(Line, f32)]) -> Vec<Vector2> {
    let mut all = vec![Vector2::zero(); STEPS + 1];
    for &(line, part) in lines.iter().filter(|(_, part)| *part > 0.0) {
        let points = even(&points(line));
        all.iter_mut()
            .zip(points)
            .for_each(|(all, p)| *all = *all + p * part);
    }
    all
}

/// The same line as points that are all as far from each other along it.
fn even(line: &[Vector2]) -> Vec<Vector2> {
    let mut all = 0.0;
    let far = line.windows(2).map(|ends| {
        all += ends[0].distance(&ends[1]);
        all
    });
    let far: Vec<f32> = [0.0].into_iter().chain(far).collect();
    let at = |step: usize| {
        let at = all * step as f32 / STEPS as f32;
        let next = far.partition_point(|far| *far <= at);
        let next = next.min(line.len() - 1);
        let last = next.saturating_sub(1);
        let part = (at - far[last]) / (far[next] - far[last]).max(f32::EPSILON);
        line[last] + (line[next] - line[last]) * part.min(1.0)
    };
    (0..=STEPS).map(at).collect()
}

/// Along the superellipse |x|^n + |y|^n = 1. Below 1 it goes inwards: along the mirror image of that with 1/n.
fn curve(exponent: f32) -> Vec<Vector2> {
    let between = (1..STEPS).map(|i| {
        let (sin, cos) = (std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32).sin_cos();
        let [x, y] = if exponent < 1.0 {
            [sin, cos].map(|v| v.powf(2.0 * exponent))
        } else {
            [cos, sin].map(|v| 1.0 - v.powf(2.0 / exponent))
        };
        Vector2::new(x, y)
    });
    let ends = [Vector2::unit_y(), Vector2::unit_x()];
    let [first, last] = ends.map(std::iter::once);
    first.chain(between).chain(last).collect()
}

/// Without what lies on the sides of the window, and without the points in the middle of a straight line, whose edge
/// DWM draws unevenly when it is made of many pieces.
fn tidied(mut curve: Vec<Vector2>) -> Vec<Vector2> {
    // What is almost on a side belongs on it, or that would slant.
    let to_side = |v: f32| if v < 1e-4 { 0.0 } else { v };
    for p in &mut curve {
        *p = Vector2::new(to_side(p.X), to_side(p.Y));
    }
    curve.dedup_by(|b, a| a.distance(b) < 1e-4);
    let upright = curve.iter().take_while(|p| p.X == 0.0).count();
    curve.drain(..upright.saturating_sub(1));
    let level = curve.iter().rev().take_while(|p| p.Y == 0.0).count();
    curve.truncate(curve.len() - level.saturating_sub(1));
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
    if wide <= 0.0 {
        return curve.to_vec();
    }
    // With as much of both sides as it may come near to.
    let far = reach(curve) + 2.0 * wide;
    let mut line = vec![Vector2::new(0.0, far)];
    line.extend(curve);
    line.push(Vector2::new(far, 0.0));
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
    for (i, sides) in across.windows(2).enumerate() {
        // Where the lines beside both pieces meet, if that is not too far from the end of either.
        let both = 1.0 + sides[0].dot(&sides[1]);
        let turn = area(sides[0], sides[1]);
        let short = line[i].distance(&line[i + 1]);
        let short = short.min(line[i + 1].distance(&line[i + 2]));
        if both > 0.5 && turn * wide <= both * short / 2.0 {
            moved.push(line[i + 1] + (sides[0] + sides[1]) * (wide / both));
        } else {
            // Straight on to the next line, or around a point that sticks into the window.
            let angle = turn.abs().atan2(both - 1.0);
            let (angle, steps) = if turn > 0.0 { (angle, 1) } else { (-angle, 32) };
            moved.extend((0..=steps).map(|step| {
                let (sin, cos) = (angle * step as f32 / steps as f32).sin_cos();
                let (x, y) = (sides[0].X, sides[0].Y);
                line[i + 1] + Vector2::new(x * cos - y * sin, x * sin + y * cos) * wide
            }));
        }
    }
    moved.push(line[line.len() - 1] + across[across.len() - 1] * wide);
    // Where the curve has no room for that, it crosses itself and runs too near to another piece, or beyond a thin one
    // out of the window.
    let window = pieces(&[&line[..], &[Vector2::new(far, far)]].concat());
    let is_free = |at: Vector2| {
        let mut spans = spans(&window, at.Y).into_iter();
        let is_far = |ends: &[Vector2]| distance(&at, ends[0], ends[1]) > wide - 0.002;
        spans.any(|[from, to]| from < at.X && at.X < to) && line.windows(2).all(is_far)
    };
    let corner = Vector2::new(wide, wide);
    let mut found = vec![];
    for ends in moved.windows(2) {
        let others = moved.windows(2);
        let mut cuts: Vec<f32> = others.filter_map(|other| crossing(ends, other)).collect();
        cuts.extend([0.0, 1.0]);
        cuts.sort_by(f32::total_cmp);
        let at = |part: f32| ends[0] + (ends[1] - ends[0]) * part;
        for part in cuts.windows(2) {
            if is_free(at((part[0] + part[1]) / 2.0)) {
                found.extend([part[0], part[1]].map(|part| at(part) - corner));
            }
        }
    }
    tidied(found)
}

/// How far a curve goes along the sides.
fn reach(curve: &[Vector2]) -> f32 {
    curve.iter().fold(0.0, |far, p| far.max(p.X).max(p.Y))
}

/// How far from both sides it is where that is the same.
fn depth(curve: &[Vector2]) -> f32 {
    let ends = curve.windows(2).find(|ends| ends[1].X >= ends[1].Y);
    ends.map_or(0.0, |ends| {
        let [before, after] = [ends[0], ends[1]].map(|p| p.X - p.Y);
        let at = ends[0] + (ends[1] - ends[0]) * (before / (before - after));
        at.X
    })
}

/// From a point to a piece of a line.
fn distance(at: &Vector2, from: Vector2, to: Vector2) -> f32 {
    let (along, off) = (to - from, at - from);
    let part = off.dot(&along) / along.length_squared();
    off.distance(&(along * part.clamp(0.0, 1.0)))
}

/// How far along the first piece of a line another one crosses it, as a part of its length.
pub fn crossing(piece: &[Vector2], other: &[Vector2]) -> Option<f32> {
    let (along, across) = (piece[1] - piece[0], other[1] - other[0]);
    let between = other[0] - piece[0];
    let all = area(along, across);
    let parts = [area(between, across) / all, area(between, along) / all];
    let is_on = |part: &f32| (0.0..=1.0).contains(part);
    parts.iter().all(is_on).then_some(parts[0])
}

/// Of the parallelogram between them. Below 0 when the second one is on the other side of the first.
fn area(a: Vector2, b: Vector2) -> f32 {
    a.X * b.Y - a.Y * b.X
}

/// All the way around an outline.
pub fn pieces(outline: &[Vector2]) -> Vec<[Vector2; 2]> {
    let next = outline.iter().cycle().skip(1);
    let both = outline.iter().zip(next);
    both.map(|(from, to)| [*from, *to]).collect()
}

/// Where a level line runs inside an outline with these pieces.
pub fn spans(pieces: &[[Vector2; 2]], y: f32) -> Vec<[f32; 2]> {
    let crossed = pieces.iter().filter(|[a, b]| (a.Y <= y) != (b.Y <= y));
    let at = crossed.map(|[a, b]| a.X + (b.X - a.X) * (y - a.Y) / (b.Y - a.Y));
    let mut at: Vec<f32> = at.collect();
    at.sort_by(f32::total_cmp);
    at.as_chunks().0.to_vec()
}

/// How much of each pixel lies in an outline that begins at `from`, row by row. All of it only when that is exactly so.
pub fn coverage(outline: &[Vector2], from: Vector2, [w, h]: [usize; 2]) -> Vec<f32> {
    const FINE: usize = 16;
    let pieces = pieces(outline);
    let mut all = vec![0.0; w * h];
    for i in 0..h {
        let row = &mut all[i * w..][..w];
        let top = i as f32 - from.Y;
        // A row has few of them.
        let is_near = |[a, b]: &&[Vector2; 2]| a.Y.min(b.Y) <= top + 1.0 && a.Y.max(b.Y) >= top;
        let near: Vec<_> = pieces.iter().filter(is_near).copied().collect();
        for line in 0..=FINE {
            // The first and the last are the edges of the pixel, and count half.
            let part = if line % FINE == 0 { 0.5 } else { 1.0 } / FINE as f32;
            let down = top + (line as f32 / FINE as f32).clamp(0.001, 0.999);
            for span in spans(&near, down) {
                let [left, right] = span.map(|x| x + from.X);
                let pixels = row.iter_mut().enumerate().take(right.ceil() as usize);
                for (x, pixel) in pixels.skip(left as usize) {
                    let x = x as f32;
                    *pixel += part * (right.min(x + 1.0) - left.max(x));
                }
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{Look, SETTINGS};

    /// With four of the same.
    fn even(radius: f32, exponent: f32) -> Shape {
        Shape::new([(radius, &Corner::Power(exponent)); 4])
    }

    #[test]
    fn a_pixel_is_whole_only_when_nothing_is_missing() {
        let shape = even(8.0, 2.0);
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

    /// All corners are drawn as the upper left one.
    #[test]
    fn the_other_corners_are_mirror_images() {
        let line = Corner::Drawn(&[[0.0, 1.0], [0.2, 0.3], [0.5, 0.0]]);
        let shape = Shape::new([(10.0, &line); 4]);
        let wanted = [
            [(0.0, 10.0), (2.0, 3.0), (5.0, 0.0)],
            [(95.0, 0.0), (98.0, 3.0), (100.0, 10.0)],
            [(100.0, 40.0), (98.0, 47.0), (95.0, 50.0)],
            [(5.0, 50.0), (2.0, 47.0), (0.0, 40.0)],
        ];
        let found = shape.around(100.0, 50.0);
        assert_eq!(found.len(), 12);
        for (found, &(x, y)) in found.iter().zip(wanted.as_flattened()) {
            assert!(
                found.distance(&Vector2::new(x, y)) < 1e-4,
                "{found:?} instead of {x},{y}"
            );
        }
    }

    #[test]
    fn the_ellipses_overlap_in_the_superellipse() {
        let Corner::Power(n) = LOOK.corner[0] else {
            panic!("{:?}", LOOK.corner);
        };
        let [ellipses, ..] = even(100.0, n).ellipses(&LOOK.corner);
        let ellipses = ellipses.map(|(x, y)| (x / 100.0, y / 100.0));
        // From the inner end of the corner outwards, in every direction.
        for degrees in 1..90 {
            let (sin, cos) = (degrees as f32).to_radians().sin_cos();
            let wanted = (sin.powf(n) + cos.powf(n)).powf(-1.0 / n);
            let is_inside = |far: f32| {
                let (x, y) = (1.0 - far * cos, 1.0 - far * sin);
                let mut all = ellipses.iter();
                let into = |at: f32, radius: f32| (1.0 - at / radius).max(0.0).powi(2);
                x > 0.0
                    && y > 0.0
                    && all.all(|&(a, b)| x > a || y > b || into(x, a) + into(y, b) < 1.0)
            };
            let steps = (0..3000).map(|i| i as f32 / 2000.0);
            let found = steps.take_while(|&far| is_inside(far)).last().unwrap();
            assert!(
                (found - wanted).abs() < 0.003,
                "{degrees}: {found} instead of {wanted}"
            );
        }
    }

    #[test]
    fn a_circle_is_one_ellipse_and_a_right_angle_none() {
        let corners = [2.0, 2.0, f32::INFINITY, 2.0];
        let corners = corners.map(Corner::Power);
        let [a, b, c, d] = &corners;
        let shape = Shape::new([(20.0, a), (9.0, b), (20.0, c), (0.0, d)]);
        // Inside a border the circle is smaller by as much as that is wide.
        for (shape, wanted) in [
            (shape.clone(), [20.0, 9.0, 0.0, 0.0]),
            (shape.inside(3.0), [17.0, 6.0, 0.0, 0.0]),
        ] {
            for (found, wanted) in shape.ellipses(&corners).iter().zip(wanted) {
                let [(x, y), others @ ..] = *found;
                assert!((x - wanted).abs() < 0.01 && x == y, "{x} and {y}");
                assert_eq!(others, [(0.0, 0.0); 2]);
            }
        }
    }

    #[test]
    fn corners_shrink_with_the_window() {
        let [a, b, c, d] = &[2.618, 1.0, 2.0, 0.5].map(Corner::Power);
        let outer = Shape::new([(20.0, a), (8.0, b), (0.0, c), (20.0, d)]);
        let shapes = Shapes {
            inner: outer.inside(2.0),
            outer,
            part: 1.0,
            border: 2.0,
        };
        let whole = shapes.fitting(44.0, 45.0);
        assert_eq!((whole.part, whole.outer.reach()), (1.0, 20.0));
        let small = shapes.fitting(100.0, 10.0);
        assert_eq!((small.part, small.outer.reach()), (0.25, 5.0));
        assert_eq!(reach(&small.outer.0[1]), 2.0);
        assert!((small.inner.reach() - 3.0).abs() < 0.01);
        assert_eq!(shapes.fitting(0.0, 10.0).outer.reach(), 0.0);
    }

    /// Nothing that is nearer to the edge of the window than the border is wide lies inside that, and everything does
    /// that is further away, but for what is within `limit` times that of a point that sticks into the window.
    fn expect_even(outer: &Shape, limit: f32) -> u32 {
        let mut edge = vec![Vector2::new(0.0, 200.0)];
        edge.extend(&outer.0[0]);
        edge.push(Vector2::new(200.0, 0.0));
        let within = |outline: &[[Vector2; 2]], at: Vector2| {
            let spans = spans(outline, at.Y);
            spans.iter().any(|&[from, to]| from <= at.X && at.X < to)
        };
        let window = pieces(&outer.around(500.0, 500.0));
        let mut all = 0;
        for wide in [1.0, 3.0, 15.0] {
            let inner = pieces(&outer.inside(wide).around(500.0, 500.0));
            let far = (outer.reach() + 2.0 * wide) as i32 + 3;
            for (x, y) in (0..far * far).map(|i| (i % far, i / far)) {
                let at = Vector2::new(x as f32 + 0.37, y as f32 + 0.41);
                let sides = edge.windows(2).filter(|ends| ends[0] != ends[1]);
                let away = sides.map(|ends| distance(&at, ends[0], ends[1]));
                let away = away.fold(f32::MAX, f32::min);
                let is_out = !within(&window, at);
                if is_out || away < wide - 0.02 || away > wide * limit + 0.02 {
                    all += 1;
                    assert_eq!(
                        within(&inner, at - Vector2::new(wide, wide)),
                        !is_out && away > wide,
                        "{wide}: {away} from {at:?} in {outer:?}"
                    );
                }
            }
        }
        all
    }

    #[test]
    fn a_border_is_as_wide_in_the_corners() {
        let mut all = 0;
        for exponent in [0.3, 0.5, 0.8, 1.0, 1.5, 2.0, 2.618, 4.0, 20.0] {
            for radius in [0.0, 2.0, 16.25, 60.0] {
                all += expect_even(&even(radius, exponent), 1.0);
            }
        }
        assert!(all > 100_000, "{all}");
        // With points that stick out or into the window, touching its side again, going back the way it has come, along
        // a hair, and around a room with a door that is too narrow for some borders.
        for points in [
            "0,40 30,35 10,25 30,10 22,12 25,0",
            "0,10 10,35 35,10 10,0",
            "0,40 12,30 0,20 15,15 20,0",
            "0,20 15,15 30,30 15,15 20,0",
            "0,20 10,45 10,10 10.001,11 10.05,45 25,20 25,0",
            "0,40 25,26 4,24 4,4 24,4 25,22 40,0",
        ] {
            let number = |v: &str| v.parse().unwrap();
            let point = |p: &str| p.split_once(',').map(|(x, y)| (number(x), number(y)));
            let points = points.split(' ').map(|p| point(p).unwrap());
            let corner: Vec<_> = points.map(|(x, y)| Vector2::new(x, y)).collect();
            expect_even(&Shape(std::array::from_fn(|_| corner.clone())), 2.0);
        }
    }

    #[test]
    fn a_corner_on_its_way_is_between_both() {
        const LINE: Corner = Corner::Drawn(&[[0.0, 1.0], [1.0, 0.0]]);
        const NOTCH: Corner = Corner::Drawn(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        let shape = |line: Line, part| {
            let corner = Corner::Between([
                (line, part),
                (Line::Drawn(&[[0.0, 1.0], [1.0, 0.0]]), 1.0 - part),
                (Line::Power(0.0), 0.0),
                (Line::Power(0.0), 0.0),
            ]);
            Shape::new([(100.0, &corner); 4])
        };
        // The notch moves its inner corner along the diagonal, with straight lines on both sides of it.
        let notch = Line::Drawn(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        let half = shape(notch, 0.5);
        let wanted = [(0.0, 100.0), (75.0, 75.0), (100.0, 0.0)];
        assert_eq!(half.0[0].len(), 3, "{half:?}");
        for (found, (x, y)) in half.0[0].iter().zip(wanted) {
            assert!(found.distance(&Vector2::new(x, y)) < 1e-3, "{half:?}");
        }
        // Nearly all of one is nearly the same as that, so nothing jumps at either end.
        for (line, corner) in [
            (notch, NOTCH),
            (Line::Power(2.0), Corner::Power(2.0)),
            (Line::Power(0.5), Corner::Power(0.5)),
            (Line::Power(f32::INFINITY), Corner::Power(f32::INFINITY)),
        ] {
            for (part, corner) in [(0.9999, corner), (0.0001, LINE)] {
                let near = shape(line, part);
                // With the sides of the window beside it.
                let mut there = Shape::new([(100.0, &corner); 4]).0[0].clone();
                there.insert(0, Vector2::new(0.0, 101.0));
                there.push(Vector2::new(101.0, 0.0));
                let off = near.0[0].iter().map(|p| {
                    let sides = there.windows(2);
                    let sides = sides.map(|ends| distance(p, ends[0], ends[1]));
                    sides.fold(f32::MAX, f32::min)
                });
                let off = off.fold(0.0, f32::max);
                assert!(off < 0.3, "{off} from {corner:?}");
            }
            // And a border can go along it.
            expect_even(&shape(line, 0.5), 2.0);
        }
    }

    #[test]
    fn a_superellipse_crosses_the_diagonal_where_the_way_between_two_is_measured() {
        let at = |corner: Corner| depth(&Shape::new([(1.0, &corner); 4]).0[0]);
        let look = |corner| Look {
            corner: [corner; 4],
            ..LOOK.clone()
        };
        let corner = SETTINGS.iter().find(|s| s.name == "corner").unwrap();
        for (a, b) in [(0.0, 0.5), (0.3, 4.0), (2.0, f32::INFINITY), (1.0, 2.618)] {
            let [a, b] = [a, b].map(Corner::Power);
            let mut now = LOOK.numbers();
            (corner.go)(&mut now, &look(a).numbers(), &look(b).numbers(), 0.25);
            let wanted = at(a) * 0.75 + at(b) * 0.25;
            assert!((at(now.corner[0]) - wanted).abs() < 1e-3, "{a:?} to {b:?}");
        }
    }

    #[test]
    fn a_notch_has_right_angles_on_both_sides_of_the_border() {
        let notch = |radius: f32| {
            let corner = [[0.0, radius], [radius, radius], [radius, 0.0]];
            corner.map(|[x, y]| Vector2::new(x, y)).to_vec()
        };
        let outer = even(20.0, 0.0);
        assert_eq!(outer.0[0], notch(20.0));
        assert_eq!(outer.inside(3.0).0[0], notch(20.0));
    }

    #[test]
    fn a_curve_may_leave_nothing_or_be_none() {
        for (radius, wide) in [(4.0, 12.0), (6.0, 18.0), (8.0, 24.0), (13.0, 60.0)] {
            for exponent in [1.0, 2.0, 2.618, 6.0] {
                let left = even(radius, exponent).inside(wide).reach();
                assert_eq!(left, 0.0, "{radius}, {exponent} and {wide}");
            }
        }
        let none = even(0.0, 2.618);
        assert_eq!(none.0[0], [Vector2::zero()]);
        assert_eq!(none.inside(0.0), none);
        assert_eq!(none.inside(3.0), none);
        let round = even(10.0, 2.0);
        assert_eq!(round.inside(0.0), round);
    }
}
