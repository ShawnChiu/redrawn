//! What the stage has to show of a program window, calculated from the description of the look.
use super::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;

/// The description of the look, written down a second time.
pub const RADIUS: f32 = 13.0;
pub const CORNER: f32 = 2.618;

/// What a file of settings can change of it.
#[derive(Clone, Copy)]
pub struct Numbers {
    pub radius: f32,
    /// The n of a superellipse. Below 1 it is the mirror image of the one with 1/n.
    pub corner: f32,
    /// Both for each corner, clockwise from the upper left one, if they are not all the same.
    pub corners: Option<[(f32, f32); 4]>,
    /// 0 for one that is not drawn, in whose place there is the shadow.
    pub border: f32,
    /// At the top and at the bottom, if they are not those of `border`.
    pub colors: Option<[(Rgb, u8); 2]>,
    /// Its size, how far down it is, and how dark, if they are not those of `shadow`.
    pub shadow: Option<(f32, f32, f32)>,
    pub inactive_colour: f32,
}

pub const BUILT_IN: Numbers = Numbers {
    radius: RADIUS,
    corner: CORNER,
    corners: None,
    border: 1.0,
    colors: None,
    shadow: None,
    inactive_colour: INACTIVE_COLOUR,
};

/// The border's colour and its opacity at the top and at the bottom.
pub fn border((dark, active): State) -> (f32, f32, f32) {
    match (dark, active) {
        (true, true) => (255.0, 37.0, 14.0),
        (true, false) => (255.0, 23.0, 5.0),
        (false, true) => (0.0, 51.0, 26.0),
        (false, false) => (0.0, 20.0, 8.0),
    }
}

/// The size of the shadow, how far down it is, and how dark.
fn shadow((_, active): State) -> (f32, f32, f32) {
    if active {
        (11.3, 3.3, 0.62)
    } else {
        (5.7, 1.7, 0.62)
    }
}

/// How much colour the picture of a window that is not active keeps.
pub const INACTIVE_COLOUR: f32 = 0.5;

/// Dark, and active.
pub type State = (bool, bool);
pub const LIGHT: State = (false, false);
pub const STATES: [State; 4] = [LIGHT, (false, true), (true, true), (true, false)];

pub const AT: Place = (300, 200, 400, 300);
pub const SIZE: (i32, i32) = (400, 300);
pub const NO_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

/// The usual way and the fallback for corners, with how far a pixel on their edge may be off. In the fallback, DWM makes
/// most of them of up to three polygons with a few sides, one on top of the other.
pub const WAYS: [(&[&str], Soft); 2] = [(&[], (0.09, 1.5)), (&["--no-interop"], (0.22, 2.6))];

/// How far off a pixel on a smooth edge may be, and how far all of a corner together.
pub type Soft = (f32, f32);

pub fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// How many pixels wide the line is that DWM draws around windows.
pub fn dwms_line() -> i32 {
    scale().round() as i32
}

/// How many pixels a border takes: even one that is not drawn takes the place of DWM's line.
fn width_of(border: f32) -> i32 {
    ((border * scale()).round() as i32).max(dwms_line())
}

/// The same for that of the built-in look.
pub fn border_width() -> i32 {
    width_of(BUILT_IN.border)
}

/// A rectangle at 0,0 whose corners are parts of superellipses.
pub struct Outline {
    size: (i32, i32),
    /// Clockwise from the upper left one.
    corners: [Curve; 4],
}

struct Curve {
    radius: f32,
    corner: f32,
    /// Points along it, from both of its sides.
    points: Vec<(f32, f32)>,
}

impl Outline {
    /// Each corner has a radius and the n of a superellipse.
    pub fn new(size: (i32, i32), corners: [(f32, f32); 4]) -> Self {
        let far = corners.iter().map(|corner| corner.0).fold(1.0, f32::max);
        let part = (size.0.min(size.1) as f32 / 2.0 / far).min(1.0);
        let corners = corners.map(|(radius, corner)| {
            let radius = if corner.is_infinite() {
                0.0
            } else {
                radius * part
            };
            let points = (0..=300).map(|i| {
                let (sin, cos) = (i as f32 * 0.3).to_radians().sin_cos();
                let from_side = |v: f32| match corner < 1.0 {
                    true => radius * v.max(0.0).powf(2.0 * corner),
                    false => radius * (1.0 - v.max(0.0).powf(2.0 / corner)),
                };
                (from_side(sin), from_side(cos))
            });
            Curve {
                radius,
                corner,
                points: points.collect(),
            }
        });
        Self { size, corners }
    }

    /// How much of a pixel lies in it and at least `wide` away from its edge. All or nothing only when that is exactly so.
    pub fn covered(&self, wide: f32, (x, y): (i32, i32)) -> f32 {
        let (w, h) = self.size;
        let corner = match (2 * x < w, 2 * y < h) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        };
        let Curve {
            radius,
            corner,
            ref points,
        } = self.corners[corner];
        let (x, y) = (x.min(w - 1 - x) as f32, y.min(h - 1 - y) as f32);
        if x < wide || y < wide {
            return 0.0;
        }
        if radius <= 0.0 || x > radius + wide || y > radius + wide {
            return 1.0;
        }
        // Of an upright end of the curve, the sum may be rounded to 1.
        let is_in = |x: f32, y: f32| match corner {
            _ if x >= radius || y >= radius => true,
            n if n < 1.0 => (x / radius).powf(1.0 / n) + (y / radius).powf(1.0 / n) > 1.0,
            n => (1.0 - x / radius).powf(n) + (1.0 - y / radius).powf(n) < 1.0,
        };
        let is_away = |x: f32, y: f32| {
            if corner == 0.0 {
                // With a right angle on the inside as well.
                return x >= radius + wide || y >= radius + wide;
            }
            let apart = |ends: &[(f32, f32)]| {
                let ((a, b), (c, d)) = (ends[0], ends[1]);
                let (along, down) = (c - a, d - b);
                let part = (x - a) * along + (y - b) * down;
                let part = part / (along * along + down * down).max(1e-9);
                let part = part.clamp(0.0, 1.0);
                (a + along * part - x).hypot(b + down * part - y) >= wide
            };
            wide == 0.0 || points.windows(2).all(apart)
        };
        if is_in(x, y) && is_away(x, y) {
            return 1.0;
        }
        const FINE: i32 = 16;
        let part = |i: i32| (i as f32 + 0.5) / FINE as f32;
        let hits = (0..FINE * FINE).filter(|i| {
            let (x, y) = (x + part(i / FINE), y + part(i % FINE));
            is_in(x, y) && is_away(x, y)
        });
        let part = hits.count().min(255) as f32 / (FINE * FINE) as f32;
        // Often it is only the innermost tip of the pixel.
        let (x, y) = (x + 0.999, y + 0.999);
        part.max(if is_in(x, y) && is_away(x, y) {
            1e-6
        } else {
            0.0
        })
    }
}

/// With this much of its colour left, by Direct2D's definition.
pub fn with_colour((r, g, b): Rgb, left: f32) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| c as f32);
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    [r, g, b].map(|c| grey + (c - grey) * left)
}

/// What the stage has to show of a window of one colour, seen from the frame's top left corner.
pub struct Ideal {
    pub size: (i32, i32),
    /// BGRA, premultiplied, and whether a smooth edge goes through that pixel.
    pixels: Vec<([f32; 4], bool)>,
}

/// How much of what surrounds a window belongs to its picture. The shadow ends before.
pub const AROUND: i32 = 64;

impl Ideal {
    pub fn new(color: Rgb, size: (i32, i32), state: State) -> Self {
        Self::with(&BUILT_IN, color, size, state)
    }

    pub fn with(look: &Numbers, color: Rgb, size: (i32, i32), state: State) -> Self {
        Self::layered(look, color, size, state, 1)
    }

    /// The same if so many layers lie one on top of the other and each is cut by itself. Together they cover more of the
    /// pixels on a smooth edge.
    pub fn layered(
        look: &Numbers,
        color: Rgb,
        size: (i32, i32),
        state: State,
        layers: i32,
    ) -> Self {
        let (w, h) = size;
        let wide = width_of(look.border);
        let corners = look.corners.unwrap_or([(look.radius, look.corner); 4]);
        let corners = corners.map(|(radius, corner)| (radius * scale(), corner));
        let outline = Outline::new(size, corners);
        let covered = |wide, at| 1.0 - (1.0 - outline.covered(wide, at)).powi(layers);
        let (line, from, to) = border(state);
        let [from, to] = match look.colors {
            _ if look.border == 0.0 => [[0.0; 4]; 2],
            Some(colors) => colors.map(|((r, g, b), a)| {
                let a = a as f32 / 255.0;
                [b as f32 * a, g as f32 * a, r as f32 * a, 255.0 * a]
            }),
            None => [from, to].map(|a| [line, line, line, 255.0].map(|c| c * a / 255.0)),
        };
        let kept = if state.1 { 1.0 } else { look.inactive_colour };
        let [r, g, b] = with_colour(color, kept);
        let across = w + 2 * AROUND;
        let places =
            (0..across * (h + 2 * AROUND)).map(|i| (i % across - AROUND, i / across - AROUND));
        let shapes: Vec<f32> = places.clone().map(|at| covered(0.0, at)).collect();
        let (sigma, down, dark) = look.shadow.unwrap_or(shadow(state));
        let shadow = blurred(&shapes, across as usize, sigma * scale(), down * scale());
        let pixel = |((x, y), (shape, shadow)): ((i32, i32), (f32, f32))| {
            let picture = covered(wide as f32, (x, y));
            let part = (y as f32 + 0.5) / h as f32;
            let window = [b, g, r, 255.0];
            let [b, g, r, own] = std::array::from_fn(|i| {
                let line = from[i] + (to[i] - from[i]) * part;
                shape * (picture * window[i] + (1.0 - picture) * line)
            });
            // Not where the picture is, even if that lets something through.
            let below = if picture < 1.0 {
                dark * 255.0 * shadow
            } else {
                0.0
            };
            let smooth = |part: f32| part > 0.0 && part < 1.0;
            let edge = smooth(shape) || smooth(picture);
            ([b, g, r, own + (1.0 - own / 255.0) * below], edge)
        };
        let pixels = places
            .zip(shapes.iter().copied().zip(shadow))
            .map(pixel)
            .collect();
        Self { size, pixels }
    }

    pub fn at(&self, x: i32, y: i32) -> ([f32; 4], bool) {
        let (w, h) = self.size;
        let near = |v: i32, length: i32| (-AROUND..length + AROUND).contains(&v);
        if !near(x, w) || !near(y, h) {
            return ([0.0; 4], false);
        }
        self.pixels[((y + AROUND) * (w + 2 * AROUND) + x + AROUND) as usize]
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        let all = self.pixels.iter_mut().flat_map(|(pixel, _)| pixel);
        all.for_each(|v| *v *= opacity);
        self
    }
}

/// The shadow of a shape, given in rows, by the plain definition of a Gaussian blur.
fn blurred(shape: &[f32], width: usize, sigma: f32, down: f32) -> Vec<f32> {
    let reach = (3.5 * sigma) as i32 + 1;
    // One way and then the other: turns rows into columns each time.
    let blur = |from: &[f32], width: usize, shift: f32| {
        // All over the pixel.
        let weight = |d: i32| {
            let parts = (0..8).map(|i| d as f32 + (i as f32 - 3.5) / 8.0 - shift);
            let parts = parts.map(|d| (-d.powi(2) / (2.0 * sigma * sigma)).exp());
            parts.sum::<f32>()
        };
        let weights: Vec<f32> = (-reach..=reach).map(weight).collect();
        let all: f32 = weights.iter().sum();
        let height = from.len() / width;
        let mut to = vec![0.0; from.len()];
        for (y, row) in from.chunks(width).enumerate() {
            for x in 0..width {
                let near = weights.iter().zip(-reach..=reach);
                let sum: f32 = near
                    .filter_map(|(w, d)| Some(w * row.get(usize::try_from(x as i32 - d).ok()?)?))
                    .sum();
                to[x * height + y] = sum / all;
            }
        }
        to
    };
    let turned = blur(shape, width, 0.0);
    blur(&turned, shape.len() / width, down)
}

/// Waits until the stage shows this and nothing else.
pub fn expect_look(camera: &mut Camera, ideal: &Ideal, at: Place, soft: Soft) {
    expect_looks(camera, &[(ideal, at)], soft);
}

/// The same for several, given top to bottom.
pub fn expect_looks(camera: &mut Camera, scene: &[(&Ideal, Place)], soft: Soft) {
    wait_for(|| compare(camera.look().ok_or("no picture arrived")?, scene, soft));
    save(camera.look().unwrap());
}

pub fn compare(
    seen: &Picture,
    scene: &[(&Ideal, Place)],
    soft: Soft,
) -> std::result::Result<(), String> {
    compare_between(seen, scene, None, soft)
}

/// Lets each pixel be anywhere between two scenes, if there is a second one.
pub fn compare_between(
    seen: &Picture,
    scene: &[(&Ideal, Place)],
    other: Option<&[(&Ideal, Place)]>,
    (soft, corner): Soft,
) -> std::result::Result<(), String> {
    // The corners of a tiny window's shadow are those of a larger one, and so a little too dark.
    // The ellipses of the fallback cut a little further into it.
    let tiny = scene
        .iter()
        .any(|(i, _)| (i.size.0.min(i.size.1) as f32) < 64.0 * scale());
    // Each one is rounded, and a corner of a border has only one shade when that is nearly right.
    let flat = if tiny { 24.0 } else { 2.0 * scene.len() as f32 };
    let wanted_of = |scene: &[(&Ideal, Place)], x, y| {
        let mut all = ([0.0; 4], false);
        for (ideal, at) in scene {
            let (pixel, edge) = ideal.at(x - at.0, y - at.1);
            let through = 1.0 - all.0[3] / 255.0;
            all.1 |= edge && through > 0.0;
            all.0 = std::array::from_fn(|i| all.0[i] + through * pixel[i]);
        }
        all
    };
    let wanted = |x, y| wanted_of(scene, x, y);
    // How far off a pixel is, from 0 to 255.
    let off = |seen: &[u8; 4], one: [f32; 4], x, y| {
        let other = other.map_or(one, |other| wanted_of(other, x, y).0);
        let each = seen.iter().zip(one.into_iter().zip(other));
        let each = each.map(|(seen, (a, b))| {
            let seen = *seen as f32;
            (a.min(b) - seen).max(seen - a.max(b)).max(0.0)
        });
        each.fold(0.0, f32::max)
    };
    for (i, seen_) in seen.pixels.iter().enumerate() {
        let (x, y) = ((i % seen.width) as i32, (i / seen.width) as i32);
        let (color, edge) = wanted(x, y);
        // The soft edges of the fallback reach a little into the next pixel.
        let is_beside = || {
            let mut near = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter();
            soft > 0.4 && near.any(|(to_x, to_y)| wanted(x + to_x, y + to_y).1)
        };
        let off = off(seen_, color, x, y);
        let most = if edge { flat.max(soft * 255.0) } else { flat };
        if off > most && !(is_beside() && off <= 24.0) {
            return Err(format!("{seen_:?} instead of {color:?} at {x},{y}"));
        }
    }
    let r = (RADIUS * scale()).ceil() as i32;
    for (left, top, w, h) in scene.iter().map(|s| s.1).filter(|_| !tiny) {
        for (x, y) in [(0, 0), (w - r, 0), (0, h - r), (w - r, h - r)] {
            let all = (0..r * r).map(|i| (left + x + i % r, top + y + i / r));
            let off = all.map(|(x, y)| {
                let seen = seen.pixels[y as usize * seen.width + x as usize];
                off(&seen, wanted(x, y).0, x, y) / 255.0
            });
            // A larger corner has more pixels on its edge. The limits are those for 125 %.
            let off = off.sum::<f32>() * 1.25 / scale();
            if off > corner {
                return Err(format!("the corner at {x},{y} is off by {off} pixels"));
            }
        }
    }
    Ok(())
}

pub fn close(seen: &[u8; 4], wanted: [f32; 4], allowed: f32) -> bool {
    let mut both = seen.iter().zip(wanted);
    both.all(|(a, b)| (*a as f32 - b).abs() <= allowed)
}
