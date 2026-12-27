//! A line that somebody draws: that of a corner, or how an animation goes on. Points with a handle on either side, and what
//! can be done to them. Nothing here draws or knows a window.
pub mod svg;

use crate::model::{Leaf, Value, look_of};
use kurbo::{
    BezPath, CubicBez, ParamCurve as _, ParamCurveNearest as _, PathEl, PathSeg, Shape as _,
};
use kurbo::{Line as Straight, Point as At, simplify};
use redrawn_config::curve::Curve;

pub type Place = [f64; 2];

/// redrawn takes less than 20 curves.
const MOST: usize = 19;
/// The points of an animation stay so far from each other in time.
const GAP: f64 = 0.01;
/// How far a line may be off when it is made simpler.
const NEAR: f64 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// From the left side of a window, at 0,1, to its top, at 1,0.
    Corner,
    /// From 0,0 to 1,1: the time, and what is done by then.
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub at: Place,
    /// The handles, which pull the line on either side of it.
    pub before: Place,
    pub after: Place,
    /// Whether both handles are on one straight line through it, and stay so.
    pub is_smooth: bool,
}

/// What of a line can be dragged. The numbers are those of the points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Point(usize),
    Before(usize),
    After(usize),
}

impl Part {
    pub fn point(self) -> usize {
        match self {
            Part::Point(i) | Part::Before(i) | Part::After(i) => i,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub points: Vec<Point>,
}

fn mix(a: Place, b: Place, part: f64) -> Place {
    [0, 1].map(|i| a[i] + (b[i] - a[i]) * part)
}

fn minus(a: Place, b: Place) -> Place {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(a: Place) -> f64 {
    a[0].hypot(a[1])
}

/// In a mirror along the diagonal.
fn swapped([x, y]: Place) -> Place {
    [y, x]
}

fn place(at: At) -> Place {
    [at.x, at.y]
}

fn at([x, y]: Place) -> At {
    At::new(x, y)
}

fn bezier(places: [Place; 4]) -> CubicBez {
    let [a, b, c, d] = places.map(at);
    CubicBez::new(a, b, c, d)
}

/// Whether two directions are the same, but for what is lost when numbers are written.
fn is_opposite(a: Place, b: Place) -> bool {
    let (long, short) = (length(a) * length(b), 1e-3);
    let turn = a[0] * b[1] - a[1] * b[0];
    long > short * short && a[0] * b[0] + a[1] * b[1] < 0. && turn.abs() / long < 0.03
}

impl Point {
    fn mirrored(self) -> Self {
        Self {
            at: swapped(self.at),
            before: swapped(self.after),
            after: swapped(self.before),
            is_smooth: self.is_smooth,
        }
    }
}

impl Line {
    fn of(kind: Kind, curves: &[[Place; 4]]) -> Self {
        let first = curves[0][0];
        let mut points = vec![Point {
            at: first,
            before: first,
            after: curves[0][1],
            is_smooth: false,
        }];
        for (i, [_, _, before, at]) in curves.iter().copied().enumerate() {
            let after = curves.get(i + 1).map(|next| next[1]);
            points.push(Point {
                at,
                before,
                after: after.unwrap_or(at),
                is_smooth: after
                    .is_some_and(|after| is_opposite(minus(before, at), minus(after, at))),
            });
        }
        Self { kind, points }
    }

    fn straight(kind: Kind, places: &[Place]) -> Self {
        let curve = |ends: &[Place]| straight(ends[0], ends[1]);
        Self::of(kind, &places.windows(2).map(curve).collect::<Vec<_>>())
    }

    /// The corner with this number, as redrawn has it.
    pub fn superellipse(n: f64) -> Self {
        let corner = |middle: Place| Self::straight(Kind::Corner, &[[0., 1.], middle, [1., 0.]]);
        match n {
            _ if n > 60. => corner([0., 0.]),
            _ if n < 1. / 60. => corner([1., 1.]),
            _ if (n - 1.).abs() < 1e-6 => Self::straight(Kind::Corner, &[[0., 1.], [1., 0.]]),
            // Below 1 it is the mirror image of the one with 1/n, along the straight line between both ends.
            _ if n < 1. => {
                let mut line = Self::superellipse(1. / n);
                let turned = |[x, y]: Place| [1. - y, 1. - x];
                for point in &mut line.points {
                    point.at = turned(point.at);
                    point.before = turned(point.before);
                    point.after = turned(point.after);
                }
                line
            }
            2. => {
                let k = 1. - 0.5523;
                Self::of(Kind::Corner, &[[[0., 1.], [0., k], [k, 0.], [1., 0.]]])
            }
            _ => {
                let middle = 1. - 0.5_f64.powf(1. / n);
                let half = fitted(n, middle);
                let [a, b, c, d] = half.map(swapped);
                Self::of(Kind::Corner, &[half, [d, c, b, a]])
            }
        }
    }

    /// The two inner points of a curve, as `curve` in the settings has them.
    fn bent([x1, y1, x2, y2]: [f64; 4]) -> Self {
        Self::of(Kind::Motion, &[[[0., 0.], [x1, y1], [x2, y2], [1., 1.]]])
    }

    /// Like a ball that falls to the ground and up again three times, as redrawn has it.
    fn bounce() -> Self {
        let done = |t: f64, (middle, top): (f64, f64)| 7.5625 * (t - middle / 2.75).powi(2) + top;
        let leaps = [
            (0., 1., (0., 0.)),
            (1., 2., (1.5, 0.75)),
            (2., 2.5, (2.25, 0.9375)),
            (2.5, 2.75, (2.625, 0.984375)),
        ];
        let curve = leaps.map(|(from, to, leap)| {
            let (from, to) = (from / 2.75, to / 2.75);
            let ends = [from, to].map(|t| [t, done(t, leap)]);
            // Where the straight lines along both ends meet.
            let pull = (from + to) / 2.;
            let slope = 2. * 7.5625 * (from - leap.0 / 2.75);
            let by = [pull, ends[0][1] + slope * (pull - from)];
            cubic(ends[0], by, ends[1])
        });
        Self::of(Kind::Motion, &curve)
    }

    /// What a setting says, to go on from. None for a list of corners and for a spring with numbers of its own.
    pub fn read(kind: Kind, value: &Value) -> Option<Self> {
        match (kind, value) {
            (Kind::Corner, Value::Number(n)) => Some(Self::superellipse(*n)),
            (Kind::Corner, Value::Text(name)) => Some(match name.as_str() {
                "round" => Self::superellipse(2.),
                "squircle" => Self::superellipse(4.),
                "square" => Self::superellipse(f64::INFINITY),
                "bevel" => Self::superellipse(1.),
                "scoop" => Self::superellipse(0.5),
                "notch" => Self::superellipse(0.),
                path => return Self::drawn(kind, &BezPath::from_svg(path).ok()?),
            }),
            (Kind::Motion, Value::List(all)) => {
                let number = |value: &Value| match value {
                    Value::Number(n) => Some(*n),
                    _ => None,
                };
                let all: Vec<f64> = all.iter().filter_map(number).collect();
                Some(Self::bent(all.try_into().ok()?))
            }
            (Kind::Motion, Value::Text(name)) => match name.as_str() {
                "bounce" => Some(Self::bounce()),
                "spring" => None,
                name => match Curve::named(name) {
                    Some(curve) => Some(Self::bent(curve.handles()?.map(f64::from).map(rounded))),
                    None => Self::drawn(kind, &BezPath::from_svg(name).ok()?),
                },
            },
            _ => None,
        }
    }

    /// One open line of a drawing, wherever it is in there. None if redrawn could do nothing with it.
    pub fn drawn(kind: Kind, path: &BezPath) -> Option<Self> {
        let mut curves = curves(path);
        if curves.len() > MOST {
            curves = simpler(&curves);
        }
        let ends = |curves: &[[Place; 4]]| Some([curves.first()?[0], curves.last()?[3]]);
        let [first, last] = ends(&curves)?;
        let is_backwards = match kind {
            Kind::Corner => first[1] < last[1],
            Kind::Motion => first[0] > last[0],
        };
        if is_backwards {
            curves.reverse();
            curves.iter_mut().for_each(|curve| curve.reverse());
        }
        let [first, last] = ends(&curves)?;
        // In a drawing, down is what grows.
        let (origin, size) = match kind {
            Kind::Corner => ([first[0], last[1]], [1.; 2]),
            Kind::Motion => (first, minus(last, first)),
        };
        if curves.len() > MOST || size.contains(&0.) {
            return None;
        }
        for place in curves.iter_mut().flatten() {
            *place = [0, 1].map(|i| (place[i] - origin[i]) / size[i]);
        }
        let mut line = Self::of(kind, &curves);
        line.settle();
        line.is_good().then_some(line)
    }

    fn curves(&self) -> Vec<[Place; 4]> {
        let curve = |ends: &[Point]| [ends[0].at, ends[0].after, ends[1].before, ends[1].at];
        self.points.windows(2).map(curve).collect()
    }

    pub fn beziers(&self) -> Vec<CubicBez> {
        self.curves().into_iter().map(bezier).collect()
    }

    fn path(&self) -> BezPath {
        BezPath::from_path_segments(self.beziers().into_iter().map(PathSeg::Cubic))
    }

    /// As many pictures have it: down is what grows.
    fn svg(&self, size: f64) -> String {
        let written = |[x, y]: Place| {
            let y = if self.kind == Kind::Motion { 1. - y } else { y };
            let [x, y] = [x, y].map(|v| (v * size * 1000.).round() / 1000. + 0.);
            format!("{x},{y}")
        };
        let mut text = format!("M{}", written(self.points[0].at));
        for [from, a, b, to] in self.curves() {
            text += &match is_straight([from, a, b, to]) {
                true => format!(" L{}", written(to)),
                false => format!(" C{} {} {}", written(a), written(b), written(to)),
            };
        }
        text
    }

    /// As it stands in the settings.
    pub fn value(&self) -> Value {
        match (self.kind, &self.curves()[..]) {
            (Kind::Motion, [[_, a, b, _]]) => {
                let all = [a[0], a[1], b[0], b[1]].map(rounded);
                Value::List(all.map(Value::Number).into())
            }
            _ => Value::Text(self.svg(1.)),
        }
    }

    /// Whether redrawn takes it.
    pub fn is_good(&self) -> bool {
        let leaf = match self.kind {
            Kind::Corner => "corner",
            Kind::Motion => "curve",
        };
        look_of(Leaf::of(leaf), &self.value()).is_some()
    }

    /// The farthest point of a corner is 1 away for redrawn, wherever it was drawn.
    pub fn settle(&mut self) {
        let all = self.path().bounding_box();
        let far = all.x1.max(all.y1);
        if self.kind == Kind::Motion || far < 1e-6 {
            return;
        }
        for point in &mut self.points {
            for place in [&mut point.at, &mut point.before, &mut point.after] {
                *place = place.map(|v| v / far);
            }
        }
    }

    /// How far up and down there is something to see and to drag, for a line that is an animation.
    pub fn reach(&self) -> [f64; 2] {
        if self.kind == Kind::Corner {
            return [0., 1.];
        }
        let all = self.points.iter().flat_map(|p| [p.at, p.before, p.after]);
        all.fold([-0.45, 1.45], |[low, high], [_, y]| {
            [low.min(y), high.max(y)]
        })
    }

    fn is_end(&self, i: usize) -> bool {
        i == 0 || i + 1 == self.points.len()
    }

    /// Whether it is there, and can be moved.
    pub fn has(&self, part: Part, is_mirrored: bool) -> bool {
        let last = self.points.len() - 1;
        match part {
            Part::Point(i) if self.is_end(i) => {
                i <= last && self.kind == Kind::Corner && !is_mirrored
            }
            Part::Point(i) => i < last,
            Part::Before(i) => (1..=last).contains(&i),
            Part::After(i) => i < last,
        }
    }

    pub fn place(&self, part: Part) -> Place {
        let point = &self.points[part.point()];
        match part {
            Part::Point(_) => point.at,
            Part::Before(_) => point.before,
            Part::After(_) => point.after,
        }
    }

    /// Where something may be. For an animation, the time never goes back that way.
    fn held(&self, part: Part, [x, y]: Place) -> Place {
        let [low, high] = self.reach();
        let y = y.clamp(low, high);
        let i = part.point();
        if self.kind == Kind::Corner {
            let x = x.clamp(0., 1.);
            return match part {
                // The ends stay on the sides of the window, and leave some corner.
                Part::Point(0) => [0., y.max(0.05)],
                Part::Point(i) if self.is_end(i) => [x.max(0.05), 0.],
                _ => [x, y],
            };
        }
        let time = |i: usize| self.points[i].at[0];
        let (from, to) = match part {
            Part::Point(i) => (time(i - 1) + GAP, time(i + 1) - GAP),
            Part::Before(_) => (time(i - 1), time(i)),
            Part::After(_) => (time(i), time(i + 1)),
        };
        // In a line from elsewhere there may be no room to move in.
        let x = if from <= to {
            x.clamp(from, to)
        } else {
            time(i)
        };
        [x, y]
    }

    /// Moves something there, or as near as it may be. With a mirror, the other half does the same.
    pub fn drag(&mut self, part: Part, to: Place, is_mirrored: bool) {
        let to = self.held(part, to);
        let i = part.point();
        let point = &mut self.points[i];
        match part {
            Part::Point(_) => {
                let by = minus(to, point.at);
                point.at = to;
                for handle in [&mut point.before, &mut point.after] {
                    *handle = [0, 1].map(|i| handle[i] + by[i]);
                }
            }
            Part::Before(_) => {
                point.before = to;
                point.after = follow(point, to, point.after);
            }
            Part::After(_) => {
                point.after = to;
                point.before = follow(point, to, point.before);
            }
        }
        self.hold();
        if is_mirrored {
            self.mirror(part);
        }
    }

    /// Brings all handles to where they may be. They keep their direction as far as that goes.
    fn hold(&mut self) {
        for i in 0..self.points.len() {
            let Point {
                at, before, after, ..
            } = self.points[i];
            for (part, handle) in [(Part::Before(i), before), (Part::After(i), after)] {
                if !self.has(part, true) {
                    continue;
                }
                // The largest part of it that is within.
                let held = self.held(part, handle);
                let far = minus(handle, at);
                let near = minus(held, at);
                let part_of = |i: usize| match far[i].abs() < 1e-9 {
                    true => 1.,
                    false => (near[i] / far[i]).clamp(0., 1.),
                };
                let handle = mix(at, handle, part_of(0).min(part_of(1)));
                match part {
                    Part::Before(_) => self.points[i].before = handle,
                    _ => self.points[i].after = handle,
                }
            }
        }
    }

    /// The half with this part becomes that of both.
    fn mirror(&mut self, part: Part) {
        let last = self.points.len() - 1;
        let i = part.point();
        let is_later = 2 * i > last || (2 * i == last && matches!(part, Part::After(_)));
        for i in 0..=last / 2 {
            let (from, to) = if is_later {
                (last - i, i)
            } else {
                (i, last - i)
            };
            if from != to {
                self.points[to] = self.points[from].mirrored();
                continue;
            }
            let point = &mut self.points[i];
            let half = (point.at[0] + point.at[1]) / 2.;
            let by = minus([half; 2], point.at);
            let handle = if is_later { point.after } else { point.before };
            let mut handle = [0, 1].map(|i| handle[i] + by[i]);
            if point.is_smooth {
                // Across the diagonal.
                let off = ((handle[0] - half) - (handle[1] - half)) / 2.;
                handle = [half + off, half - off];
            }
            let other = swapped(handle);
            point.at = [half; 2];
            (point.before, point.after) = match is_later {
                true => (other, handle),
                false => (handle, other),
            };
        }
    }

    pub fn is_symmetrical(&self) -> bool {
        let near = |a: Place, b: Place| length(minus(a, b)) < 0.004;
        let others = self.points.iter().rev().map(|p| p.mirrored());
        self.kind == Kind::Corner
            && self.points.iter().zip(others).all(|(a, b)| {
                near(a.at, b.at) && near(a.before, b.before) && near(a.after, b.after)
            })
    }

    /// Makes both halves the same, as it is before it comes to the diagonal.
    pub fn make_symmetrical(&mut self) {
        // The other end is as far away then.
        let far = self.points[0].at[1];
        if far < 1e-6 {
            // A flat line along the top edge (`M0,0 L1,0`) is a square corner.
            *self = Self::superellipse(f64::INFINITY);
            return;
        }
        for point in &mut self.points {
            for place in [&mut point.at, &mut point.before, &mut point.after] {
                *place = place.map(|v| v / far);
            }
        }
        let beyond = |curve: &CubicBez, t: f64| {
            let at = curve.eval(t);
            at.x >= at.y
        };
        let curves = self.beziers();
        let Some(i) = curves.iter().position(|curve| beyond(curve, 1.)) else {
            return;
        };
        let (mut low, mut high) = (0., 1.);
        for _ in 0..30 {
            let t = (low + high) / 2.;
            if beyond(&curves[i], t) {
                high = t
            } else {
                low = t
            }
        }
        if low < 0.999 {
            self.split(i, high);
        }
        // Only that half counts now.
        self.points.truncate(i + 2);
        let half = self.points[..=i].iter().rev().map(|p| p.mirrored());
        self.points.extend(half.collect::<Vec<_>>());
        self.mirror(Part::Before(i + 1));
    }

    fn split(&mut self, i: usize, t: f64) {
        let curve = self.beziers()[i];
        let (a, b) = (curve.subsegment(0.0..t), curve.subsegment(t..1.0));
        self.points[i].after = place(a.p1);
        self.points[i + 1].before = place(b.p2);
        let new = Point {
            at: place(a.p3),
            before: place(a.p2),
            after: place(b.p1),
            is_smooth: true,
        };
        self.points.insert(i + 1, new);
    }

    pub fn has_room(&self, is_mirrored: bool) -> bool {
        self.points.len() - 1 + (is_mirrored as usize) < MOST
    }

    /// Where that is on one of its curves.
    pub fn along(&self, i: usize, t: f64) -> Place {
        place(self.beziers()[i].eval(t))
    }

    /// The nearest place on the line: how far it is, on which of its curves and where on that.
    pub fn nearest(&self, to: Place) -> (f64, usize, f64) {
        let near = |(i, curve): (usize, CubicBez)| {
            let nearest = curve.nearest(at(to), 1e-6);
            (nearest.distance_sq.sqrt(), i, nearest.t)
        };
        let all = self.beziers().into_iter().enumerate().map(near);
        all.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default()
    }

    /// Adds a point without changing the shape, and says which one it is. Nothing at the very end of a curve, for there is
    /// one already.
    pub fn add(&mut self, i: usize, t: f64, is_mirrored: bool) -> Option<usize> {
        if !self.has_room(is_mirrored) || !(0.02..=0.98).contains(&t) {
            return None;
        }
        let last = self.points.len() - 2;
        let [from, to] = [i, i + 1].map(|i| self.points[i].at[0]);
        if self.kind == Kind::Motion && to - from < 3. * GAP {
            return None;
        }
        if !is_mirrored {
            self.split(i, t);
            return Some(i + 1);
        }
        let (other, back) = (last - i, 1. - t);
        if i == other && (t - 0.5).abs() < 0.1 {
            self.split(i, 0.5);
            return Some(i + 1);
        }
        // The later one first, so that the other keeps its place.
        let is_first = (i, t) < (other, back);
        let ((i, t), (j, u)) = match is_first {
            true => ((i, t), (other, back)),
            false => ((other, back), (i, t)),
        };
        self.split(j, u);
        // On the same curve, this one is shorter now.
        self.split(i, if i == j { t / u } else { t });
        Some(if is_first { i + 1 } else { j + 2 })
    }

    /// In the middle of the longest curve, for whoever has no mouse. Next to a point, if there is one.
    pub fn add_somewhere(&mut self, near: Option<usize>, is_mirrored: bool) -> Option<usize> {
        let curves = self.curves();
        let is_near = |i: &usize| near.is_none_or(|near| *i == near || *i + 1 == near);
        let long = |i: &usize| length(minus(curves[*i][3], curves[*i][0]));
        let all = (0..curves.len()).filter(is_near);
        let i = all.max_by(|a, b| long(a).total_cmp(&long(b)))?;
        self.add(i, 0.5, is_mirrored)
    }

    pub fn can_remove(&self, i: usize) -> bool {
        !self.is_end(i)
    }

    /// The line goes on as well as it can without that point.
    pub fn remove(&mut self, i: usize, is_mirrored: bool) {
        let other = self.points.len() - 1 - i;
        self.take(i.max(other).min(if is_mirrored { usize::MAX } else { i }));
        if is_mirrored && other != i {
            self.take(i.min(other));
        }
        self.hold();
    }

    fn take(&mut self, i: usize) {
        let gone = self.points.remove(i);
        let [from, to] = [i - 1, i].map(|i| self.points[i].at);
        let [a, b] = [from, to].map(|end| length(minus(end, gone.at)).max(1e-6));
        // As long as they were if that point had been added to one curve.
        let (before, after) = (&self.points[i - 1], &self.points[i]);
        let new = [
            mix(before.at, before.after, (a + b) / a),
            mix(after.at, after.before, (a + b) / b),
        ];
        (self.points[i - 1].after, self.points[i].before) = (new[0], new[1]);
    }

    /// With handles along the way from one neighbour to the other.
    fn smooth(&mut self, i: usize) {
        let [last, at, next] = [i - 1, i, i + 1].map(|i| self.points[i].at);
        let along = minus(next, last);
        let all = length(along).max(1e-9);
        let away = |other: Place, by: f64| {
            let far = length(minus(other, at)) / 3. * by / all;
            [0, 1].map(|i| at[i] + along[i] * far)
        };
        self.points[i] = Point {
            at,
            before: away(last, -1.),
            after: away(next, 1.),
            is_smooth: true,
        };
    }

    /// A smooth point becomes a sharp one, with a handle straight to each of its neighbours, or the other way round.
    pub fn set_smooth(&mut self, i: usize, is_smooth: bool, is_mirrored: bool) {
        let [last, at, next] = [i - 1, i, i + 1].map(|i| self.points[i].at);
        if is_smooth {
            self.smooth(i);
        } else {
            let point = &mut self.points[i];
            (point.before, point.after) = (mix(at, last, 1. / 3.), mix(at, next, 1. / 3.));
            point.is_smooth = false;
        }
        self.hold();
        if is_mirrored {
            self.mirror(Part::Point(i));
        }
    }
}

/// Where the other handle of a point goes when this one is moved.
fn follow(point: &Point, to: Place, other: Place) -> Place {
    let (away, long) = (minus(to, point.at), length(minus(other, point.at)));
    let far = length(away);
    if !point.is_smooth || far < 1e-6 {
        return other;
    }
    [0, 1].map(|i| point.at[i] - away[i] / far * long)
}

fn straight(from: Place, to: Place) -> [Place; 4] {
    [from, mix(from, to, 1. / 3.), mix(from, to, 2. / 3.), to]
}

/// The same curve as with only one inner point.
fn cubic(from: Place, by: Place, to: Place) -> [Place; 4] {
    [from, mix(from, by, 2. / 3.), mix(to, by, 2. / 3.), to]
}

/// Whether both handles are on the way from one end to the other.
fn is_straight([from, a, b, to]: [Place; 4]) -> bool {
    let line = Straight::new(at(from), at(to));
    let is_on = |a: Place| line.nearest(at(a), 1e-9).distance_sq < 1e-7;
    is_on(a) && is_on(b)
}

fn rounded(v: f64) -> f64 {
    (v * 1000.).round() / 1000.
}

/// Of a path, whose lines become curves as well.
fn curves(path: &BezPath) -> Vec<[Place; 4]> {
    let all = path.segments().map(|part| match part {
        PathSeg::Line(line) => straight(place(line.p0), place(line.p1)),
        PathSeg::Quad(quad) => cubic(place(quad.p0), place(quad.p1), place(quad.p2)),
        PathSeg::Cubic(c) => [c.p0, c.p1, c.p2, c.p3].map(place),
    });
    // Those that go nowhere have no direction either.
    all.filter(|curve| curve.iter().any(|at| length(minus(*at, curve[0])) > 1e-9))
        .collect()
}

/// The same line of as few curves as it takes. Something drawn by hand has many points, and turns a little at each.
fn simpler(curves: &[[Place; 4]]) -> Vec<[Place; 4]> {
    let mut line = Line::of(Kind::Corner, curves);
    let is_bend = |pair: &[[Place; 4]]| {
        let [a, b] = [pair[0], pair[1]].map(|curve| minus(curve[3], curve[0]));
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        turn.abs() < 0.4 && pair.iter().all(|curve| is_straight(*curve))
    };
    for (i, pair) in curves.windows(2).enumerate() {
        if is_bend(pair) {
            line.smooth(i + 1);
        }
    }
    let path = line.path();
    let near = path.bounding_box().size().max_side() * NEAR;
    let options = simplify::SimplifyOptions::default().angle_thresh(0.05);
    self::curves(&simplify::simplify_bezpath(path, near, &options))
}

/// The open lines of a path. A closed one has no ends.
pub fn open_lines(path: &BezPath) -> Vec<BezPath> {
    let is_open = |part: &&[PathEl]| part.last() != Some(&PathEl::ClosePath) && part.len() > 1;
    let parts = path.subpaths().filter(is_open);
    parts.map(|part| BezPath::from_vec(part.to_vec())).collect()
}

/// The first half of a superellipse, up to the diagonal, as one curve: straight up at first, and across the diagonal at
/// its end. How long both handles are is found by trying.
fn fitted(n: f64, middle: f64) -> [Place; 4] {
    let curve = |[a, b]: [f64; 2]| {
        let across = [middle - b, middle + b];
        [[0., 1.], [0., 1. - a], across, [middle; 2]]
    };
    let off = |lengths: [f64; 2]| -> f64 {
        let curve = bezier(curve(lengths));
        let at = |i: i32| curve.eval(f64::from(i) / 24.);
        let away = |p: At| ((1. - p.x).abs().powf(n) + (1. - p.y).abs().powf(n)).powf(1. / n) - 1.;
        (1..24).map(|i| away(at(i)).powi(2)).sum()
    };
    let (mut best, mut step) = ([0.5, middle / 2.], 0.1);
    while step > 1e-5 {
        let around = [[step, 0.], [-step, 0.], [0., step], [0., -step]];
        let tries = around.map(|[a, b]| [best[0] + a, best[1] + b]);
        let is_fit = |[a, b]: &[f64; 2]| (0.0..=1.0).contains(a) && (0.0..=middle).contains(b);
        let next = tries.into_iter().filter(is_fit);
        match next.min_by(|a, b| off(*a).total_cmp(&off(*b))) {
            Some(next) if off(next) < off(best) => best = next,
            _ => step /= 2.,
        }
    }
    curve(best)
}

#[cfg(test)]
mod tests;
