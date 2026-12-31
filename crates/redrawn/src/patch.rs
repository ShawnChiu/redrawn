//! DWM cuts the corners of most windows round, in every picture that can be had of them. Where a look shows more of a corner
//! than that, it is filled with what is beside it along the edge, so that a line there goes on up to the corner.
use crate::corner::Shapes;
use crate::look::State;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// By how many pixels a look may show more than there is before that is filled. Up to then, it is only a paler edge.
const SEEN: f32 = 0.3;
/// So much of a pixel is as good as all of it.
const WHOLE: f32 = 0.999;

/// How DWM cuts the corners of a window, in pixels. While a window is shown larger than it is, these are larger as well, and
/// some of the gap is seen until that is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    radius: f32,
    /// How wide the line is that it draws along them.
    line: f32,
}

/// No number is ever NaN.
impl Eq for Round {}

impl Hash for Round {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.radius.to_bits(), self.line.to_bits()).hash(state);
    }
}

/// What is to be filled in a window.
pub struct Taken {
    /// How much of each pixel is seen there, as in a window that is only as large as its four corners.
    pub pixels: Vec<f32>,
    /// How long its sides are.
    pub side: i32,
    pub patches: Vec<Patch>,
}

/// A piece of a row or a column of pixels that shows what is somewhere else in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Where it is in `Taken`, or in a picture.
    pub at: (i32, i32),
    pub size: (i32, i32),
    /// How far from there what it shows is.
    pub from: (i32, i32),
}

impl Taken {
    /// Where a patch lies in a window of this size.
    pub fn place(&self, patch: &Patch, (w, h): (i32, i32)) -> (i32, i32) {
        let along = |at: i32, length: i32| {
            if 2 * at < self.side {
                at
            } else {
                length - self.side + at
            }
        };
        (along(patch.at.0, w), along(patch.at.1, h))
    }
}

impl Round {
    pub fn of(state: &State) -> Self {
        Self {
            radius: state.round * state.scale(),
            line: state.line as f32,
        }
    }

    /// Whether there is anything to be filled in a window of this size.
    pub fn leaves_gaps(&self, shapes: &Shapes, (w, h): (i32, i32)) -> bool {
        // What fills a corner may not lie in the next one.
        let has_room = w.min(h) >= 3 * self.reach();
        has_room && (0..4).any(|i| self.is_seen(shapes, i))
    }

    /// How many pixels along each side of a corner it can reach.
    pub fn reach(&self) -> i32 {
        self.radius.ceil() as i32
    }

    /// Whether the contents of a window go beyond it there.
    fn is_seen(&self, shapes: &Shapes, corner: usize) -> bool {
        shapes.inner.corner(corner).iter().any(|at| {
            let [x, y] = [at.X, at.Y].map(|at| self.radius - shapes.border - at);
            x > 0.0 && y > 0.0 && x.hypot(y) > self.radius - self.line + SEEN
        })
    }

    /// How much of each pixel it leaves of the contents, in the upper left corner. As large as `side` in both directions.
    fn left(&self, side: usize) -> Vec<f32> {
        const FINE: usize = 16;
        let mut all = vec![0.0; side * side];
        let inner = self.radius - self.line;
        // Each row of pixels in thin slices.
        for slice in 0..side * FINE {
            let down = (slice as f32 + 0.5) / FINE as f32;
            if down < self.line {
                continue;
            }
            let up = (self.radius - down).max(0.0);
            let begin = self.radius - (inner * inner - up * up).max(0.0).sqrt();
            for (x, pixel) in all[slice / FINE * side..][..side].iter_mut().enumerate() {
                *pixel += (x as f32 + 1.0 - begin).clamp(0.0, 1.0) / FINE as f32;
            }
        }
        all
    }

    /// What is missing beside the upper left corner. One half goes on along the level edge, and the other along the upright
    /// one. Each row by itself, for the further in it is, the nearer is what is left of it.
    fn runs(&self) -> Vec<Run> {
        let reach = self.reach();
        let left = self.left(reach as usize + 1);
        let is_whole = |(x, y): (i32, i32)| left[(y * (reach + 1) + x) as usize] >= WHOLE;
        let rows = |is_level| (0..reach).map(move |row| (is_level, row));
        let runs = rows(true).chain(rows(false)).filter_map(|(is_level, row)| {
            let begin = if is_level { row } else { row + 1 };
            let is_end = |&at: &i32| is_whole(turned(is_level, (at, row)));
            Some(Run {
                is_level,
                row,
                begin,
                end: (begin..=reach).find(is_end)?,
            })
        });
        runs.filter(|run| run.begin < run.end).collect()
    }

    /// All that is missing in a picture of the size `w`, `h`.
    pub fn missing(&self, (w, h): (i32, i32)) -> Vec<Patch> {
        if w.min(h) < 3 * self.reach() {
            return vec![];
        }
        let runs = self.runs();
        let of = |corner| runs.iter().map(move |run| (corner, run));
        let part = |(corner, run): (usize, &Run)| run.part(corner, run.begin..run.end, (w, h));
        (0..4).flat_map(of).map(part).collect()
    }

    /// Takes what is to be filled out of the `mask` of a window of the size `w`, `h`.
    pub fn take(&self, mask: &mut [f32], (w, h): (i32, i32), shapes: &Shapes) -> Taken {
        let (runs, side) = (self.runs(), 2 * self.reach());
        let mut taken = Taken {
            pixels: vec![0.0; (side * side) as usize],
            side,
            patches: vec![],
        };
        for corner in (0..4).filter(|i| self.is_seen(shapes, *i)) {
            for run in &runs {
                let index = |at: i32, all: (i32, i32)| {
                    let (x, y) = run.part(corner, at..at + 1, all).at;
                    (y * all.0 + x) as usize
                };
                // Some of it may be hidden by the look.
                let mut all = run.begin..run.end;
                let Some(first) = all.find(|&at| mask[index(at, (w, h))] > 0.0) else {
                    continue;
                };
                for at in first..run.end {
                    let seen = &mut mask[index(at, (w, h))];
                    taken.pixels[index(at, (side, side))] = std::mem::take(seen);
                }
                let patch = run.part(corner, first..run.end, (side, side));
                taken.patches.push(patch);
            }
        }
        taken
    }
}

/// From along and away from an edge to right and down.
fn turned(is_level: bool, (along, off): (i32, i32)) -> (i32, i32) {
    if is_level { (along, off) } else { (off, along) }
}

/// Pixels beside a corner that are missing: some of a row, or of a column if it is not `is_level`. The one at `end` is the
/// first that is there.
struct Run {
    is_level: bool,
    row: i32,
    begin: i32,
    end: i32,
}

impl Run {
    /// So much of it, beside one of the corners of something of the size `w`, `h`. They are counted as in `Shape`.
    fn part(&self, corner: usize, part: Range<i32>, (w, h): (i32, i32)) -> Patch {
        let (is_right, is_lower) = (corner == 1 || corner == 2, corner >= 2);
        let length = part.end - part.start;
        let (across, down) = turned(self.is_level, (length, 1));
        let (x, y) = turned(self.is_level, (part.start, self.row));
        let (far, low) = turned(self.is_level, (length, 0));
        Patch {
            at: (
                if is_right { w - x - across } else { x },
                if is_lower { h - y - down } else { y },
            ),
            size: (across, down),
            from: (
                if is_right { -far } else { far },
                if is_lower { -low } else { low },
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corner::{Shape, coverage};
    use crate::look::{Corner, LOOK, Look};
    use crate::settings::Settings;
    use windows_numerics::Vector2;

    const SIZE: (i32, i32) = (131, 97);

    /// A window with these settings, as DWM draws it at such a scale.
    fn window(settings: &str, dpi: u32) -> (State, Shapes) {
        let look = Settings::of(&format!("[look]\n{settings}"));
        shaped(look.choice(&Default::default()).look.clone(), dpi)
    }

    fn shaped(look: Look, dpi: u32) -> (State, Shapes) {
        let state = State {
            dpi,
            line: if dpi < 144 { 1 } else { 2 },
            ..State::of(look)
        };
        let shapes = Shapes::new(&state.form(), true).fitting(SIZE.0 as f32, SIZE.1 as f32);
        (state, shapes)
    }

    fn has_gaps((state, shapes): &(State, Shapes)) -> bool {
        Round::of(state).leaves_gaps(shapes, SIZE)
    }

    fn mask(shapes: &Shapes) -> Vec<f32> {
        let wide = shapes.border;
        let [w, h] = [SIZE.0, SIZE.1].map(|side| side as f32 - 2.0 * wide);
        let size = [SIZE.0 as usize, SIZE.1 as usize];
        coverage(&shapes.inner.around(w, h), Vector2::new(wide, wide), size)
    }

    #[test]
    fn what_is_as_round_as_dwm_makes_it_is_left_alone() {
        for dpi in [96, 120, 144, 168, 192] {
            assert!(!has_gaps(&shaped(LOOK.clone(), dpi)), "{dpi} dpi");
            for settings in ["radius = 8\ncorner = 2", "radius = 20\ncorner = 'notch'"] {
                assert!(!has_gaps(&window(settings, dpi)), "{settings}, {dpi} dpi");
            }
            for settings in ["radius = 0", "radius = 8\ncorner = 4", "radius = 4"] {
                assert!(has_gaps(&window(settings, dpi)), "{settings}, {dpi} dpi");
            }
        }
    }

    #[test]
    fn what_dwm_leaves_is_the_same_as_that_of_a_round_window() {
        for (dpi, line) in [(96, 1), (120, 1), (144, 2), (168, 2), (192, 2), (192, 0)] {
            let mut state = shaped(LOOK.clone(), dpi).0;
            state.line = line;
            let round = Round::of(&state);
            let circle = Shape::new([(round.radius, &Corner::Power(2.0)); 4]).inside(round.line);
            let outline = circle.around(200.0, 200.0);
            let from = Vector2::new(round.line, round.line);
            let side = 2 * round.reach() as usize;
            let pairs = round.left(side).into_iter();
            for (i, (a, b)) in pairs.zip(coverage(&outline, from, [side; 2])).enumerate() {
                let (x, y) = (i % side, i / side);
                // The other way is up to 0.02 off where the circle is almost level.
                assert!((a - b).abs() < 0.03, "{dpi} dpi, {x},{y}: {a} is not {b}");
            }
        }
    }

    #[test]
    fn a_picture_is_whole_when_what_is_missing_is_filled() {
        let (w, h) = SIZE;
        for dpi in [96, 120, 144, 168, 192] {
            let state = window("radius = 0", dpi).0;
            let (round, line) = (Round::of(&state), state.line as i32);
            let reach = round.reach();
            let left = round.left(reach as usize + 1);
            // Where DWM's line is, there always is a border.
            let is_there = |x: i32, y: i32| {
                let (x, y) = (x.min(w - 1 - x), y.min(h - 1 - y));
                let is_far = x > reach || y > reach;
                x < line || y < line || is_far || left[(y * (reach + 1) + x) as usize] >= WHOLE
            };
            let missing = round.missing(SIZE);
            for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                let covers = |patch: &&Patch| {
                    let (x, y) = (x - patch.at.0, y - patch.at.1);
                    (0..patch.size.0).contains(&x) && (0..patch.size.1).contains(&y)
                };
                let over: Vec<_> = missing.iter().filter(covers).collect();
                assert_eq!(over.len(), !is_there(x, y) as usize, "{dpi} dpi, {x},{y}");
                for patch in over {
                    let (x, y) = (x + patch.from.0, y + patch.from.1);
                    assert!((0..w).contains(&x) && (0..h).contains(&y));
                    assert!(is_there(x, y), "{dpi} dpi, from {x},{y}");
                }
            }
            assert!(round.missing((3 * reach - 1, h)).is_empty());
        }
    }

    /// Seen on the screen at 125 %: one of 2 leaves a pixel that is not whole, and one of 3 nothing.
    #[test]
    fn a_wide_border_hides_the_gaps() {
        for (border, wanted) in [(0, true), (1, true), (2, true), (3, false)] {
            let window = window(&format!("radius = 0\nborder = {border}"), 120);
            assert_eq!(has_gaps(&window), wanted, "{border}");
        }
    }

    #[test]
    fn there_are_gaps_only_where_dwm_cuts_and_where_there_is_room() {
        let (mut state, shapes) = window("radius = 0", 96);
        let round = Round::of(&state);
        assert!(round.leaves_gaps(&shapes, (24, 24)));
        assert!(!round.leaves_gaps(&shapes, (23, 500)) && !round.leaves_gaps(&shapes, (500, 23)));
        state.round = 0.0;
        assert!(!has_gaps(&(state, shapes)));
    }

    #[test]
    fn only_the_corners_with_a_gap_are_filled() {
        let (state, shapes) = window("radius = [13, 0, 13, 0]", 96);
        let taken = Round::of(&state).take(&mut mask(&shapes), SIZE, &shapes);
        let places = taken.patches.iter().map(|patch| {
            let (x, y) = taken.place(patch, SIZE);
            (
                (x, y),
                (SIZE.0 - x - patch.size.0, SIZE.1 - y - patch.size.1),
            )
        });
        let is_right_one = |((left, top), (right, below)): ((i32, i32), (i32, i32))| {
            right < 8 && top < 8 || left < 8 && below < 8
        };
        assert!(places.clone().count() > 2 && places.clone().all(is_right_one));
        // One is in the outermost row beside DWM's line, and goes on along the edge.
        let first = &taken.patches[0];
        assert_eq!((first.size.1, first.from.1), (1, 0));
        assert_eq!(taken.place(first, SIZE).1, 1);
        assert!(first.from.0 < 0);
    }

    /// A close button near the corner was seen in it.
    #[test]
    fn what_fills_a_row_is_not_further_away_than_it_has_to_be() {
        let (state, shapes) = window("radius = 0", 120);
        let taken = Round::of(&state).take(&mut mask(&shapes), SIZE, &shapes);
        let far = |patch: &Patch| patch.from.0.abs().max(patch.from.1.abs());
        // Of the upper left corner, along the upper edge.
        let level = taken.patches.iter().take_while(|patch| patch.from.1 == 0);
        let level: Vec<_> = level.map(far).collect();
        assert_eq!(level, [9, 4, 2]);
    }

    #[test]
    fn each_pixel_is_drawn_once_and_from_one_that_is_whole() {
        for dpi in [96, 120, 144, 168, 192] {
            for settings in [
                "radius = 0\nborder = 0",
                "radius = 0",
                "radius = 0\nborder = 2",
                "radius = 8\ncorner = 5",
                "radius = [0, 3, 6, 13]\ncorner = ['round', 'bevel', 3, 'square']",
            ] {
                let of = format!("{settings}, {dpi} dpi");
                let (state, shapes) = window(settings, dpi);
                let (round, before) = (Round::of(&state), mask(&shapes));
                let mut after = before.clone();
                let taken = round.take(&mut after, SIZE, &shapes);
                assert!(!taken.patches.is_empty(), "{of}");
                // What DWM leaves of the whole window, calculated in another way.
                let line = round.line;
                let circle = Shape::new([(round.radius, &Corner::Power(2.0)); 4]).inside(line);
                let [w, h] = [SIZE.0, SIZE.1].map(|side| side as f32 - 2.0 * line);
                let size = [SIZE.0 as usize, SIZE.1 as usize];
                let there = coverage(&circle.around(w, h), Vector2::new(line, line), size);
                let index = |x: i32, y: i32| (y * SIZE.0 + x) as usize;
                // Nothing that DWM has cut off is seen any more where there was a gap.
                for (i, part) in after.iter().enumerate() {
                    let (x, y) = (i as i32 % SIZE.0, i as i32 / SIZE.0);
                    let is_far = |at: i32, length: i32| 2 * at > length;
                    let corner = match (is_far(x, SIZE.0), is_far(y, SIZE.1)) {
                        (false, false) => 0,
                        (true, false) => 1,
                        (true, true) => 2,
                        (false, true) => 3,
                    };
                    let is_whole = there[i] > 0.99 || !round.is_seen(&shapes, corner);
                    assert!(*part == 0.0 || is_whole, "{of}, {x},{y} is left");
                }
                for patch in &taken.patches {
                    let ((left, top), (across, down)) = (taken.place(patch, SIZE), patch.size);
                    for (x, y) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
                        let own = (patch.at.1 + y) * taken.side + patch.at.0 + x;
                        let part = taken.pixels[own as usize];
                        let (x, y) = (left + x, top + y);
                        let of = format!("{of}, {x},{y}");
                        assert_eq!(after[index(x, y)], 0.0, "{of}");
                        after[index(x, y)] = part;
                        let from = index(x + patch.from.0, y + patch.from.1);
                        assert!(part == 0.0 || there[from] > 0.99, "{of}");
                    }
                }
                assert!(after == before, "{of}");
            }
        }
    }
}
