//! How a change goes on: which part of it is done after which part of its time.
use crate::path;

/// How many cubic pieces a Bezier curve is made of, and how many straight ones any other.
const PIECES: usize = 8;
const LINES: usize = 64;
/// What is left of the way when a weight on a spring counts as resting. Half a pixel of a large screen.
const REST: f32 = 0.0002;
/// No spring takes longer than this, in seconds.
const LONGEST: f32 = 10.0;

/// From 0 at the beginning to 1 at the end. In between, it may go beyond both.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    shape: Shape,
    /// How long it takes, in seconds, if that is not for others to say.
    pub time: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
enum Shape {
    /// The two inner points of a Bezier curve.
    Bezier([f32; 4]),
    /// The time and what is done by then, with straight lines from one to the next.
    Points(Vec<[f32; 2]>),
}

/// What is done `t` after `begin` is `of[0] + of[1] * t + of[2] * t² + of[3] * t³`.
pub struct Piece {
    pub begin: f32,
    pub of: [f32; 4],
}

impl Curve {
    /// As cubic-bezier() on web pages.
    pub const fn bezier(inner: [f32; 4]) -> Self {
        Self {
            shape: Shape::Bezier(inner),
            time: None,
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "smooth" => Self::bezier([0.17, 0.0, 0.11, 1.0]),
            "linear" => Self::bezier([0.0, 0.0, 1.0, 1.0]),
            // As on web pages.
            "ease" => Self::bezier([0.25, 0.1, 0.25, 1.0]),
            "ease-in" => Self::bezier([0.42, 0.0, 1.0, 1.0]),
            "ease-out" => Self::bezier([0.0, 0.0, 0.58, 1.0]),
            "ease-in-out" => Self::bezier([0.42, 0.0, 0.58, 1.0]),
            "overshoot" => Self::bezier([0.34, 1.56, 0.64, 1.0]),
            "bounce" => Self::of(256, bounced),
            // Of any stiffness, for the time is for others to say.
            "spring" => {
                let time = rest_of(0.5, 1.0, 10.0 * REST);
                Self::of(256, |t| swung(0.5, 1.0, t * time))
            }
            _ => return None,
        })
    }

    /// The path of an SVG picture, or what it has to be instead.
    pub fn drawn(path: &str) -> Result<Self, &'static str> {
        Ok(Self {
            shape: Shape::Points(path::curve(path)?),
            time: None,
        })
    }

    /// Of a weight on a spring, as in niri: with a damping of 1 it just does not swing, and the stiffer the spring is, the
    /// sooner it rests.
    pub fn spring(damping: f32, stiffness: f32) -> Self {
        let time = rest_of(damping, stiffness, REST).min(LONGEST);
        let count = (time * 240.0).max(64.0) as usize;
        let shape = Self::of(count, |t| swung(damping, stiffness, t * time)).shape;
        Self {
            shape,
            time: Some(time),
        }
    }

    fn of(count: usize, done: impl Fn(f32) -> f32) -> Self {
        let at = (0..count).map(|i| i as f32 / count as f32);
        let points = at.map(|t| [t, done(t)]).chain([[1.0, 1.0]]);
        Self {
            shape: Shape::Points(points.collect()),
            time: None,
        }
    }

    /// How much is done after this part of the time.
    pub fn at(&self, t: f32) -> f32 {
        if t <= 0.0 || t >= 1.0 {
            return (t >= 1.0) as u8 as f32;
        }
        match &self.shape {
            Shape::Bezier(inner) => {
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..20 {
                    let middle = (low + high) / 2.0;
                    if bezier(*inner, middle).0 < t {
                        low = middle
                    } else {
                        high = middle
                    }
                }
                bezier(*inner, low).1
            }
            Shape::Points(points) => {
                let next = points.partition_point(|p| p[0] <= t).max(1);
                let [from, to] = [points[next - 1], points[next.min(points.len() - 1)]];
                let part = (t - from[0]) / (to[0] - from[0]).max(f32::EPSILON);
                from[1] + (to[1] - from[1]) * part.min(1.0)
            }
        }
    }

    /// The same for what may neither go beyond its end nor back, or it would flicker: how much can be seen of something.
    pub fn faded(&self, t: f32) -> f32 {
        if t <= 0.0 || t >= 1.0 || self.only_rises() {
            return self.at(t);
        }
        let most = self.most();
        let at = t * LINES as f32;
        let (from, to) = (most[at as usize], most[at as usize + 1]);
        from + (to - from) * at.fract()
    }

    /// The most that was done until each of some moments.
    fn most(&self) -> [f32; LINES + 1] {
        let mut most = 0.0f32;
        std::array::from_fn(|i| {
            most = most.max(self.at(i as f32 / LINES as f32)).min(1.0);
            most
        })
    }

    /// How much is left after this part of the time of what may only become less.
    pub fn left(&self, t: f32) -> f32 {
        1.0 - if self.only_rises() {
            self.at(t)
        } else {
            t.clamp(0.0, 1.0)
        }
    }

    fn only_rises(&self) -> bool {
        let is_inside = |y: f32| (0.0..=1.0).contains(&y);
        matches!(self.shape, Shape::Bezier([_, y1, _, y2]) if is_inside(y1) && is_inside(y2))
    }

    /// The same as `faded` in pieces, one after the other.
    pub fn pieces(&self) -> Vec<Piece> {
        let inner = match self.shape {
            Shape::Bezier(inner) if self.only_rises() => inner,
            _ => {
                let most = self.most();
                let line = |i: usize| Piece {
                    begin: i as f32 / LINES as f32,
                    of: [most[i], (most[i + 1] - most[i]) * LINES as f32, 0.0, 0.0],
                };
                return (0..LINES).map(line).collect();
            }
        };
        let knot = |i: usize| bezier(inner, i as f32 / PIECES as f32);
        let piece = |i: usize| {
            let ((t0, y0, slope0), (t1, y1, slope1)) = (knot(i), knot(i + 1));
            // The cubic through both ends with the right slope at each.
            let part = t1 - t0;
            let rise = (y1 - y0) / part;
            // Where the curve is upright, it would swing.
            let [slope0, slope1] = [slope0, slope1].map(|slope| slope.min(3.0 * rise));
            let square = (3.0 * rise - 2.0 * slope0 - slope1) / part;
            let cube = (slope0 + slope1 - 2.0 * rise) / (part * part);
            Piece {
                begin: t0,
                of: [y0, slope0, square, cube],
            }
        };
        (0..PIECES).map(piece).collect()
    }
}

/// A point of the Bezier curve with these two inner points: how much of the time has passed, how much of the change is
/// done, and how steep it is there.
fn bezier([x1, y1, x2, y2]: [f32; 4], s: f32) -> (f32, f32, f32) {
    let r = 1.0 - s;
    let at = |a: f32, b: f32| 3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s;
    let slope = |a: f32, b: f32| 3.0 * r * r * a + 6.0 * r * s * (b - a) + 3.0 * s * s * (1.0 - b);
    (at(x1, x2), at(y1, y2), slope(y1, y2) / slope(x1, x2))
}

/// Like a ball that falls to the ground, and up again three times.
fn bounced(t: f32) -> f32 {
    let leaps = [(0.0, 0.0), (1.5, 0.75), (2.25, 0.9375), (2.625, 0.984375)];
    let leap = |(middle, top): (f32, f32)| 7.5625 * (t - middle / 2.75).powi(2) + top;
    // At any time, it is in the one that is the lowest then.
    leaps.map(leap).into_iter().fold(1.0, f32::min)
}

/// How far a weight on a spring has got after so many seconds.
fn swung(damping: f32, stiffness: f32, time: f32) -> f32 {
    let speed = stiffness.sqrt();
    let brake = damping * speed;
    let turn = (speed * speed - brake * brake).abs().sqrt();
    let left = if (damping - 1.0).abs() < 1e-3 {
        (-brake * time).exp() * (1.0 + brake * time)
    } else if damping < 1.0 {
        let (sin, cos) = (turn * time).sin_cos();
        (-brake * time).exp() * (cos + brake / turn * sin)
    } else {
        let part = |turn: f32| (1.0 + brake / turn) / 2.0 * ((turn - brake) * time).exp();
        part(turn) + part(-turn)
    };
    1.0 - left
}

/// When there never is more than `rest` left again, in seconds.
fn rest_of(damping: f32, stiffness: f32, rest: f32) -> f32 {
    let is_over = |time: f32| {
        if damping < 1.0 - 1e-3 {
            // How far it swings at most by then.
            let far = (-damping * stiffness.sqrt() * time).exp();
            far / (1.0 - damping * damping).sqrt() <= rest
        } else {
            1.0 - swung(damping, stiffness, time) <= rest
        }
    };
    let (mut low, mut high) = (0.0, 1000.0);
    for _ in 0..40 {
        let middle = (low + high) / 2.0;
        if is_over(middle) {
            high = middle
        } else {
            low = middle
        }
    }
    high
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.002
    }

    #[test]
    fn names_are_the_curves_that_others_have_for_them() {
        // Calculated elsewhere: at a fifth, half and four fifths of the time.
        for (name, wanted) in [
            ("smooth", [0.4318, 0.8497, 0.981]),
            ("linear", [0.2, 0.5, 0.8]),
            ("ease", [0.2952, 0.8024, 0.9756]),
            ("ease-in", [0.0623, 0.3154, 0.6916]),
            ("ease-out", [0.3084, 0.6846, 0.9377]),
            ("ease-in-out", [0.0817, 0.5, 0.9183]),
            ("overshoot", [0.703, 1.0874, 1.0425]),
            ("bounce", [0.3025, 0.7656, 0.94]),
        ] {
            let curve = Curve::named(name).unwrap();
            for (t, wanted) in [0.2, 0.5, 0.8].into_iter().zip(wanted) {
                let at = curve.at(t);
                assert!(near(at, wanted), "{name} at {t}: {at}, not {wanted}");
            }
            assert_eq!([0.0, 1.0, 7.0].map(|t| curve.at(t)), [0.0, 1.0, 1.0]);
            assert_eq!(curve.time, None);
        }
        assert_eq!(Curve::named("swing"), None);
    }

    #[test]
    fn a_spring_swings_and_rests() {
        // It goes beyond by as much as its damping says, back, and is as good as there in the end.
        let spring = Curve::named("spring").unwrap();
        let all: Vec<f32> = (0..=1000).map(|i| spring.at(i as f32 / 1000.0)).collect();
        let most = all.iter().copied().fold(0.0, f32::max);
        assert!(near(most, 1.163), "{most}");
        let after = all.iter().rposition(|v| *v == most).unwrap();
        assert!(all[after..].iter().any(|v| *v < 0.98));
        assert!(all[999] > 0.99 && all[999] < 1.01);
        // As niri has them. The time is when the last of it is left.
        let spring = Curve::spring(1.0, 800.0);
        let time = spring.time.unwrap();
        assert!((time - 0.389).abs() < 0.01, "{time}");
        for (seconds, wanted) in [(0.05, 0.4131), (0.1, 0.7737), (0.2, 0.9767)] {
            let at = spring.at(seconds / time);
            assert!(near(at, wanted), "after {seconds} s: {at}, not {wanted}");
        }
        let [soft, stiff] = [100.0, 1600.0].map(|s| Curve::spring(1.0, s).time.unwrap());
        assert!((soft / stiff - 4.0).abs() < 0.01);
        // Much more than it takes, and next to nothing.
        let slow = Curve::spring(5.0, 800.0);
        assert!(slow.time.unwrap() > 1.0 && slow.at(0.5) < 1.0 && slow.at(0.5) > 0.9);
        assert_eq!(Curve::spring(0.1, 1.0).time, Some(10.0));
        assert_eq!(Curve::spring(0.1, 1.0).at(1.0), 1.0);
    }

    #[test]
    fn a_drawn_curve_goes_through_its_points() {
        let curve = Curve::drawn("M10,50 L20,30 L30,60 V10 H50").unwrap();
        for (t, wanted) in [
            (0.0, 0.0),
            (0.125, 0.25),
            (0.25, 0.5),
            (0.375, 0.125),
            (0.49, -0.22),
            (0.51, 1.0),
            (1.0, 1.0),
        ] {
            assert!(near(curve.at(t), wanted), "{} at {t}", curve.at(t));
        }
        let [drawn, same] = [
            Curve::drawn("M0,1 C0.17,1 0.11,0 1,0"),
            Ok(Curve::bezier([0.17, 0.0, 0.11, 1.0])),
        ]
        .map(Result::unwrap);
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            assert!(near(drawn.at(t), same.at(t)), "{t}");
        }
    }

    #[test]
    fn what_fades_never_goes_back() {
        for name in ["smooth", "ease", "overshoot", "bounce", "spring"] {
            let curve = Curve::named(name).unwrap();
            let all: Vec<f32> = (0..=100).map(|i| curve.faded(i as f32 / 100.0)).collect();
            assert!(
                all.is_sorted() && all[0] == 0.0 && all[100] == 1.0,
                "{name}: {all:?}"
            );
        }
        let bounce = Curve::named("bounce").unwrap();
        assert!(bounce.faded(0.3) < 0.7 && bounce.faded(0.4) > 0.97);
    }

    #[test]
    fn pieces_are_the_same_curve() {
        for name in [
            "smooth",
            "linear",
            "ease-in",
            "overshoot",
            "bounce",
            "spring",
        ] {
            let curve = Curve::named(name).unwrap();
            let pieces = curve.pieces();
            for i in 0..=100 {
                let t = i as f32 / 100.0;
                let piece = pieces.iter().rfind(|p| p.begin <= t).unwrap();
                let after = t - piece.begin;
                let at = piece.of.iter().rev().fold(0.0, |sum, v| sum * after + v);
                let wanted = curve.faded(t);
                assert!(
                    (at - wanted).abs() < 0.03,
                    "{name} at {t}: {at}, not {wanted}"
                );
            }
        }
    }
}
