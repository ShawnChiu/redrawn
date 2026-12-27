//! The path of an SVG picture, as drawing programs write it, for a corner or for the curve of an animation that
//! somebody has drawn.
use windows_numerics::Vector2;

/// How many pieces a curve becomes. DWM draws the edge of longer ones unevenly.
const STEPS: usize = 128;
/// Many times what either takes. More would only take longer.
const MOST: usize = 20 * STEPS;
const TOO_MANY: &str = "a path with less than 20 curves";

/// The points of a line between the left side of the window and its top, seen from its upper left corner and in parts
/// of how far it goes along the sides. Or what it has to be instead.
pub(crate) fn corner(path: &str) -> Result<Vec<[f32; 2]>, &'static str> {
    let mut points = points(path)?;
    if points.len() > MOST {
        return Err(TOO_MANY);
    }
    let pieces: Vec<_> = points.windows(2).collect();
    let mut others = (0..pieces.len()).map(|i| (pieces[i], pieces.iter().skip(i + 2)));
    if others.any(|(piece, mut others)| others.any(|other| crossing(piece, other).is_some())) {
        return Err("a path that does not cross itself");
    }
    let wrong = "a path from the left side of a window up to its top, as in the upper left corner";
    let [mut first, mut last] = [points[0], points[points.len() - 1]];
    if first.Y < last.Y {
        points.reverse();
        (first, last) = (last, first);
    }
    if first.X > last.X {
        return Err(wrong);
    }
    // Wherever those are.
    let points = points.iter().map(|p| [p.X - first.X, p.Y - last.Y]);
    let points = cut(&cut(&points.collect::<Vec<_>>(), 0), 1);
    let far = points.as_flattened().iter().copied().fold(0.0, f32::max);
    let back: Vec<_> = points.iter().rev().copied().collect();
    if far < 1e-3 || returns(&points, 0) || returns(&back, 1) {
        return Err(wrong);
    }
    Ok(points.iter().map(|p| p.map(|v| v / far)).collect())
}

/// The points of a line that never goes back to the left: the time, and what is done by then. Wherever it begins and ends,
/// that is from 0 to 1 for both.
pub(crate) fn curve(path: &str) -> Result<Vec<[f32; 2]>, &'static str> {
    let mut points = points(path)?;
    if points.len() > MOST {
        return Err(TOO_MANY);
    }
    let wrong = "a path from the lower left to the upper right that never goes back to the left";
    if points[0].X > points[points.len() - 1].X {
        points.reverse();
    }
    let (first, all) = (points[0], points[points.len() - 1] - points[0]);
    if all.X < 1e-3 || all.Y.abs() < 1e-3 {
        return Err(wrong);
    }
    let points = points.iter().map(|p| *p - first);
    let mut points: Vec<_> = points.map(|p| [p.X / all.X, p.Y / all.Y]).collect();
    let mut last = 0.0;
    for [time, done] in &mut points {
        // It may only seem to do so, for a number has no more than seven digits.
        if *time < last - 1e-4 || done.abs() > 10.0 {
            return Err(wrong);
        }
        *time = time.clamp(last, 1.0);
        last = *time;
    }
    Ok(points)
}

/// Leaves nothing beyond a side of the window. What goes there runs along that side instead.
fn cut(points: &[[f32; 2]], side: usize) -> Vec<[f32; 2]> {
    let mut all = vec![points[0]];
    for ends in points.windows(2) {
        let [from, to] = [ends[0], ends[1]];
        if (from[side] < 0.0) != (to[side] < 0.0) {
            let part = from[side] / (from[side] - to[side]);
            let mut at = [0, 1].map(|i| from[i] + (to[i] - from[i]) * part);
            at[side] = 0.0;
            all.push(at);
        }
        all.push(to);
    }
    all.iter_mut().for_each(|p| p[side] = p[side].max(0.0));
    all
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
pub fn area(a: Vector2, b: Vector2) -> f32 {
    a.X * b.Y - a.Y * b.X
}

/// Whether it comes back to the side of the window where it begins, and that outside of the corner.
fn returns(points: &[[f32; 2]], side: usize) -> bool {
    let begin = points.iter().take_while(|p| p[side] == 0.0).count();
    let (along, others) = points.split_at(begin);
    let end = along.last().map_or(0.0, |p| p[1 - side]);
    let mut others = others.iter();
    others.any(|p| p[side] == 0.0 && p[1 - side] >= end)
}

/// Every command has its letter, and small ones count from where the last one has ended.
fn points(path: &str) -> Result<Vec<Vector2>, &'static str> {
    let mut rest = Rest(path);
    let mut points = vec![];
    let mut command = None;
    // Where the last curve came from, for one that goes on smoothly, and whether it had two such points.
    let mut before: Option<(Vector2, bool)> = None;
    loop {
        if let Some(letter) = rest.letter() {
            command = Some(letter);
        } else if rest.is_empty() && !points.is_empty() {
            return Ok(points);
        }
        let wrong = r#"a path such as "M0,1 C0,0.3 0.3,0 1,0""#;
        let letter = command.ok_or(wrong)?;
        let is_first = points.is_empty();
        let from = points.last().copied().unwrap_or_default();
        let base = if letter.is_ascii_lowercase() {
            from
        } else {
            Vector2::zero()
        };
        // Straight on from the last curve, if that was of the same kind.
        let smooth = |two: bool| match before {
            Some((at, had_two)) if had_two == two => from * 2.0 - at,
            _ => from,
        };
        let mut last = None;
        let mut read = || {
            Some(match letter.to_ascii_uppercase() {
                'M' if is_first => vec![rest.point(base)?],
                _ if is_first => return None,
                'L' => vec![rest.point(base)?],
                'H' => vec![Vector2::new(base.X + rest.number()?, from.Y)],
                'V' => vec![Vector2::new(from.X, base.Y + rest.number()?)],
                kind @ ('C' | 'S') => {
                    let a = match kind {
                        'S' => smooth(true),
                        _ => rest.point(base)?,
                    };
                    let (b, to) = (rest.point(base)?, rest.point(base)?);
                    last = Some((b, true));
                    bezier([from, a, b, to])
                }
                kind @ ('Q' | 'T') => {
                    let by = match kind {
                        'T' => smooth(false),
                        _ => rest.point(base)?,
                    };
                    let to = rest.point(base)?;
                    last = Some((by, false));
                    let [a, b] = [from, to].map(|end| end + (by - end) * (2.0 / 3.0));
                    bezier([from, a, b, to])
                }
                'A' => {
                    let (radii, turned) = (rest.point(Vector2::zero())?, rest.number()?);
                    let (large, clockwise) = (rest.flag()?, rest.flag()?);
                    let to = rest.point(base)?;
                    arc(from, radii, turned, large != clockwise, clockwise, to)
                }
                _ => return None,
            })
        };
        let new = read().ok_or(match letter {
            'M' | 'm' | 'Z' | 'z' if !is_first => {
                "a path of one open line, without Z and with only one M"
            }
            _ => wrong,
        })?;
        // Nor if it is no number at all.
        if !new.iter().all(|p| p.X.abs() < 1e6 && p.Y.abs() < 1e6) {
            return Err(wrong);
        }
        points.extend(new);
        // More of them are lines.
        command = Some(match letter {
            'M' => 'L',
            'm' => 'l',
            other => other,
        });
        before = last;
    }
}

/// What is still to be read.
struct Rest<'a>(&'a str);

impl Rest<'_> {
    fn is_empty(&mut self) -> bool {
        self.0 = self.0.trim_start_matches([' ', ',', '\t', '\r', '\n']);
        self.0.is_empty()
    }

    fn letter(&mut self) -> Option<char> {
        self.is_empty();
        let letter = self.0.chars().next().filter(char::is_ascii_alphabetic)?;
        self.0 = &self.0[1..];
        Some(letter)
    }

    /// As long as it can be, for there may be nothing between two of them: ".5.5-1" are three.
    fn number(&mut self) -> Option<f32> {
        self.is_empty();
        let is_part = |c: char| c.is_ascii_digit() || "+-.eE".contains(c);
        let end = self.0.find(|c| !is_part(c)).unwrap_or(self.0.len());
        let mut ends = (1..=end.min(40)).rev();
        let (number, end) = ends.find_map(|end| Some((self.0[..end].parse().ok()?, end)))?;
        self.0 = &self.0[end..];
        Some(number)
    }

    fn point(&mut self, base: Vector2) -> Option<Vector2> {
        Some(base + Vector2::new(self.number()?, self.number()?))
    }

    /// A single digit, whatever follows.
    fn flag(&mut self) -> Option<bool> {
        self.is_empty();
        let digit = self.0.chars().next().filter(|c| "01".contains(*c))?;
        self.0 = &self.0[1..];
        Some(digit == '1')
    }
}

/// A Bezier curve without its first point.
fn bezier([a, b, c, d]: [Vector2; 4]) -> Vec<Vector2> {
    let points = (1..=STEPS).map(|i| {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t)
    });
    points.collect()
}

/// Along an ellipse that is turned by so many degrees, without the first point. `left` is on which side of the straight
/// line between both ends its middle lies.
fn arc(
    from: Vector2,
    radii: Vector2,
    turned: f32,
    left: bool,
    clockwise: bool,
    to: Vector2,
) -> Vec<Vector2> {
    let (sin, cos) = turned.to_radians().sin_cos();
    let [rx, ry] = [radii.X, radii.Y].map(f32::abs);
    // Where the ellipse is a circle with a radius of 1.
    let [a, b] = [from, to].map(|p| {
        let (x, y) = (cos * p.X + sin * p.Y, cos * p.Y - sin * p.X);
        Vector2::new(x / rx, y / ry)
    });
    let half = a.distance(&b) / 2.0;
    if !half.is_finite() || half == 0.0 {
        return vec![to];
    }
    // One that is too small grows until it reaches both ends.
    let radius = half.max(1.0);
    let off = (1.0 - half * half).max(0.0).sqrt() / (2.0 * half);
    let across = Vector2::new(a.Y - b.Y, b.X - a.X) * if left { off } else { -off };
    let middle = (a + b) * 0.5 + across;
    let [begin, end] = [a, b].map(|p| (p.Y - middle.Y).atan2(p.X - middle.X));
    let around = std::f32::consts::TAU;
    let angle = match clockwise {
        true => (end - begin).rem_euclid(around),
        false => (end - begin).rem_euclid(around) - around,
    };
    let point = |i: usize| {
        let (y, x) = (begin + angle * i as f32 / STEPS as f32).sin_cos();
        let (x, y) = (middle.X + x * radius, middle.Y + y * radius);
        let (x, y) = (x * rx, y * ry);
        Vector2::new(cos * x - sin * y, cos * y + sin * x)
    };
    // The last one is known exactly.
    (1..STEPS).map(point).chain([to]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_command() {
        // All ways to say the same, and where that is at each of its ends and in its middle.
        for (path, wanted) in [
            ("M0,4 L3,2 2,0", [[0.0, 4.0], [3.0, 2.0], [2.0, 0.0]]),
            ("m 0 4 l 3 -2 l -1 -2", [[0.0, 4.0], [3.0, 2.0], [2.0, 0.0]]),
            ("M0,4H3V0", [[0.0, 4.0], [3.0, 4.0], [3.0, 0.0]]),
            ("m0,4h3v-4", [[0.0, 4.0], [3.0, 4.0], [3.0, 0.0]]),
            ("M0,4L1.5.5.5-1", [[0.0, 4.0], [1.5, 0.5], [0.5, -1.0]]),
            (
                "M0,4e0L15e-1,+.5,.5-1",
                [[0.0, 4.0], [1.5, 0.5], [0.5, -1.0]],
            ),
        ] {
            let wanted = wanted.map(|[x, y]| Vector2::new(x, y));
            assert_eq!(points(path).unwrap(), wanted, "{path}");
        }
        let near = |path: &str, at: usize, x: f32, y: f32| {
            let found = points(path).unwrap()[at];
            let off = found.distance(&Vector2::new(x, y));
            assert!(off < 1e-4, "{path}: {found:?} instead of {x},{y}");
        };
        let (half, end) = (STEPS / 2, STEPS);
        for cubic in ["M0,8 C0,4 4,0 8,0", "m0,8 c0-4 4-8 8-8", "M0,8 S4,0 8,0"] {
            near(cubic, end, 8.0, 0.0);
        }
        near("M0,8 C0,4 4,0 8,0", half, 2.5, 2.5);
        // As if there were a point at the beginning.
        near("M0,8 S4,0 8,0", half, 2.5, 4.0);
        // Straight on from 4,0 through 8,0, which makes 12,0 the next one.
        let long = "M0,8 C0,4 4,0 8,0 C12,0 16,4 16,8";
        for smooth in ["M0,8 C0,4 4,0 8,0 S16,4 16,8", "m0,8 c0-4 4-8 8-8 s8,4 8,8"] {
            for at in 0..=2 * end {
                let wanted = points(long).unwrap()[at];
                near(smooth, at, wanted.X, wanted.Y);
            }
        }
        near("M0,8 Q0,0 8,0", half, 2.0, 2.0);
        near("m0,8 q0-8 8-8", half, 2.0, 2.0);
        near("M0,8 Q0,0 8,0 T16,8", end + half, 14.0, 2.0);
        near("M0,8 Q0,0 8,0 t8,8", 2 * end, 16.0, 8.0);
        // After another kind of curve or none it is a straight line.
        near("M0,8 C0,4 4,0 8,0 T16,8", end + half, 10.0, 2.0);
        near("M0,8 T8,0", half, 2.0, 6.0);
    }

    #[test]
    fn arcs_go_the_way_that_is_asked_for() {
        let part = 8.0 - 8.0 * 0.5f32.sqrt();
        let half = STEPS / 2;
        for (path, wanted) in [
            // Around 8,8, around 0,0, and the long ways around both.
            ("M0,8 A8,8 0 0 1 8,0", [part, part]),
            ("M0,8 A8,8 0 0 0 8,0", [8.0 - part, 8.0 - part]),
            ("M0,8 A8,8 0 1 0 8,0", [16.0 - part, 16.0 - part]),
            ("M0,8 A8,8 0 1 1 8,0", [part - 8.0, part - 8.0]),
            ("m0,8a8 8 0 018-8", [part, part]),
            // Turning a circle makes no difference, and one that is too small grows.
            ("M0,8 A8,8 30 0 1 8,0", [part, part]),
            ("M0,8 A1,1 0 0 1 8,0", [0.0, 0.0]),
            ("M0,8 A1e-3,1e-3 0 0 1 8,0", [0.0, 0.0]),
            // Without a radius it is a line, of which there is only the end.
            ("M0,8 A0,8 0 0 1 8,0 L8,0", [8.0, 0.0]),
        ] {
            let all = points(path).unwrap();
            let found = all[half.min(all.len() - 1)];
            let [x, y] = wanted;
            assert!(
                found.distance(&Vector2::new(x, y)) < 1e-4,
                "{path}: {found:?}"
            );
            assert_eq!(all[all.len() - 1], Vector2::new(8.0, 0.0), "{path}");
        }
        // Twice as wide as high, and the same turned by a right angle.
        for path in ["M0,4 A8,4 0 0 1 8,0", "M0,4 A4,8 90 0 1 8,0"] {
            let found = points(path).unwrap()[half];
            assert!(
                found.distance(&Vector2::new(part, part / 2.0)) < 1e-4,
                "{path}: {found:?}"
            );
        }
    }

    #[test]
    fn a_corner_is_where_the_path_begins_and_ends() {
        let line = Ok(vec![[0.0, 0.5], [0.1, 0.25], [1.0, 0.0]]);
        for path in [
            "M0,20 L4,10 40,0",
            "M0,2 L.4,1 4,0",
            "M107,-80 l4,-10 l36,-10",
            "M147,-100 l-36,10 l-4,10",
        ] {
            assert_eq!(corner(path), line, "{path}");
        }
        assert_eq!(
            corner("M0,1 H1 V0"),
            Ok(vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]])
        );
        // What is outside of the window does not count.
        let cut = corner("M0,4 L-1,3 1,2 4,-2 2,0").unwrap();
        let others = cut.iter().filter(|p| p[0] > 0.0 && p[1] > 0.0);
        assert!(others.eq(&[[0.25, 0.5]]) && cut.contains(&[0.0, 0.625]));
        assert!(cut.contains(&[0.625, 0.0]));
    }

    #[test]
    fn says_what_a_corner_has_to_be() {
        for (path, wanted) in [
            ("M", "a path such as"),
            ("M0", "a path such as"),
            ("M0,1 L1", "a path such as"),
            ("M0,1 C0,0.3 0.3,0", "a path such as"),
            ("M0,1 X1,0", "a path such as"),
            ("M0,1 A1,1 0 2 1 1,0", "a path such as"),
            ("L0,1 1,0", "a path such as"),
            ("M0,1 L1;0", "a path such as"),
            ("M0,1 é", "a path such as"),
            ("M0,1 L1,0 Z", "a path of one open line"),
            ("M0,1 L1,0 M0,2 L2,0", "a path of one open line"),
            ("M0,0", "a path from the left side"),
            ("M0,0 L1,1", "a path from the left side"),
            ("M0,1 L-1,0", "a path from the left side"),
            ("M0,1e99 L1,0", "a path such as"),
            ("M0,1 L1e99,1 0.5,0", "a path such as"),
            ("M0,1 Q1,1 1,1e99 L1,0", "a path such as"),
            ("M0,3e38 L1,-3e38", "a path such as"),
            ("M0,1e-9 L1e-9,0", "a path from the left side"),
            // Around its own beginning, and beyond its end between two points of a curve.
            ("M5,9 L9,3 9,15 0,15 0,0 6,0", "a path from the left side"),
            ("M0,9 C12,-9 12,4 10,0", "a path from the left side"),
            ("M0,1 L2,1 1,2 1,0", "a path that does not cross itself"),
            ("M0,1 C4,0 0,4 1,0", "a path that does not cross itself"),
            (
                &format!("M0,1 {}", "S0,1 0,1".repeat(20)),
                "a path with less than",
            ),
        ] {
            let said = corner(path).unwrap_err();
            assert!(said.starts_with(wanted), "{path}: {said}");
        }
    }

    #[test]
    fn a_curve_goes_from_its_beginning_to_its_end() {
        let line = Ok(vec![[0.0, 0.0], [0.1, 1.5], [0.1, 0.5], [1.0, 1.0]]);
        // In any place and size, with either side up, and from either end.
        for path in [
            "M0,0 L1,3 V1 L10,2",
            "M10,20 l1,-3 v2 l9,-1",
            "M0,40 L4,-20 4,20 40,0",
            "M40,0 L4,20 4,-20 0,40",
        ] {
            assert_eq!(curve(path), line, "{path}");
        }
        let smooth = curve("M0,0 C5,0 5,1 10,1").unwrap();
        assert_eq!((smooth.len(), smooth[STEPS / 2]), (STEPS + 1, [0.5, 0.5]));
        let back = "a path from the lower left to the upper right";
        for (path, wanted) in [
            ("M0,0 L5,5 4,6 10,10", back),
            ("M0,0 C20,0 -10,10 10,10", back),
            ("M0,0 L10,0", back),
            ("M0,0 V10", back),
            ("M0,0", back),
            ("M0,0 L5,101 10,10", back),
            ("M0,0 L10", "a path such as"),
            ("M0,0 L10,10 Z", "a path of one open line"),
            (
                &format!("M0,0 {}", "S9,9 9,9".repeat(20)),
                "a path with less than",
            ),
        ] {
            let said = curve(path).unwrap_err();
            assert!(said.starts_with(wanted), "{path}: {said}");
        }
    }
}
