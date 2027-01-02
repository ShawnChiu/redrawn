//! Small pictures: a window with its look, the shape of a corner, and icons.
use crate::system::Shades;
use crate::theme::dip;
use crate::window::LOGO;
use gpui::{App, Image, ImageFormat, RenderImage};
use gpui::{Background, Bounds, Hsla, IntoElement, Path, PathBuilder, Pixels, Point, Rgba, Window};
use gpui::{BoxShadow, Corners, Styled as _, Svg, black, canvas, fill, point, px, rgb, size, svg};
use gpui::{ContentMask, ParentElement as _, div, linear_color_stop, linear_gradient, rgba, white};
use redrawn_config::curve::Curve;
use redrawn_config::look::{Corner, Look};
use redrawn_config::mixture::Mixture;
use std::sync::Arc;

/// In all the sizes that it was drawn for, the smallest first.
const ICON: &[u8] = include_bytes!("../../../assets/redrawn.ico");

/// The icon of redrawn. Made smaller or larger it would be blurred, so it is taken from the file in the size of the
/// screen that the panel is on.
#[derive(Default)]
pub struct Logo(Option<(f32, Arc<RenderImage>)>);

impl Logo {
    pub fn at(&mut self, scale: f32, cx: &App) -> Arc<RenderImage> {
        match &self.0 {
            Some((of, image)) if *of == scale => image.clone(),
            _ => {
                let one = Image::from_bytes(ImageFormat::Ico, one_size(ICON, LOGO * scale));
                let image = one.to_image_data(cx.svg_renderer());
                let image = image.expect("the icon is part of the program");
                self.0 = Some((scale, image.clone()));
                image
            }
        }
    }
}

/// An icon file with only the first picture of `file` that is at least so many pixels wide, or else its last.
fn one_size(file: &[u8], wide: f32) -> Vec<u8> {
    let count = u16::from_le_bytes([file[4], file[5]]) as usize;
    let mut entries = file[6..].as_chunks::<16>().0.iter().take(count);
    // 0 stands for 256.
    let is_enough = |entry: &&[u8; 16]| entry[0] == 0 || entry[0] as f32 >= wide;
    let last = entries.clone().next_back();
    let entry = entries.find(is_enough).or(last).expect("it has a picture");
    let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
    let (long, from) = (number(8), number(12));
    let mut one = vec![0, 0, 1, 0, 1, 0];
    one.extend(&entry[..12]);
    one.extend(22u32.to_le_bytes());
    one.extend(&file[from..from + long]);
    one
}

/// Points along the curve of a corner.
const POINTS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Undo,
    Redo,
    Reset,
    Close,
    Down,
    Right,
    Alert,
    /// The letter and the sign in the dot of a notice.
    Tell,
    Warn,
    Check,
    More,
    Play,
    Gear,
    Left,
    Plus,
    Window,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Icon::Undo => "M4 7h7.5a4 4 0 0 1 0 8H7M7 3.5 3.5 7 7 10.5",
            Icon::Redo => "M14 7H6.5a4 4 0 0 0 0 8H11M11 3.5 14.5 7 11 10.5",
            Icon::Reset => "M4.2 6.2A6 6 0 1 1 3 9.8M3.6 2.8v3.8h3.8",
            Icon::Close => "M4 4l10 10M14 4 4 14",
            Icon::Down => "M4.5 7 9 11.5 13.5 7",
            Icon::Right => "M7 4.5 11.5 9 7 13.5",
            Icon::Alert => "M9 2.5 16.5 15.5H1.5zM9 7v4M9 13.2v.1",
            Icon::Tell => "M9 8v6.5M9 3.6v.1",
            Icon::Warn => "M9 3.5V10M9 14.4v.1",
            Icon::Check => "M3.5 9.5 7 13l7.5-8",
            Icon::More => "M4 9h.01M9 9h.01M14 9h.01",
            Icon::Play => "M6 4v10l8-5z",
            Icon::Gear => {
                "M7.6 2h2.8l.4 2 1.5.9 2-.7 1.4 2.4-1.6 1.4v2l1.6 1.4-1.4 2.4-2-.7-1.5.9-.4 2H7.6l-.4-2-1.5-.9-2 .7-1.4-2.4L3.9 10V8L2.3 6.6l1.4-2.4 2 .7 1.5-.9zM11.3 9a2.3 2.3 0 1 1-4.6 0 2.3 2.3 0 0 1 4.6 0"
            }
            Icon::Left => "M11 4.5 6.5 9l4.5 4.5",
            Icon::Plus => "M9 3.5v11M3.5 9h11",
            Icon::Window => {
                "M4 4h10a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM3 7.5h12"
            }
        }
    }

    fn width(self) -> f32 {
        match self {
            Icon::More | Icon::Tell | Icon::Warn => 2.6,
            _ => 1.5,
        }
    }
}

pub fn icon(icon: Icon, color: Hsla) -> Svg {
    let fill = if icon == Icon::Play { "black" } else { "none" };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><path d="{}" fill="{fill}" stroke="black" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
        icon.path(),
        icon.width()
    );
    svg()
        .data(data.as_bytes())
        .size(dip(18.))
        .flex_none()
        .text_color(color)
}

/// From the left side to the top, in parts of the size of the corner.
fn points(corner: &Corner) -> Vec<[f32; 2]> {
    let n = match corner {
        Corner::Drawn(points) => return points.to_vec(),
        Corner::Power(n) => *n,
        Corner::Between(..) => 2.,
    };
    let at = |i: usize| match i {
        0 => [0., 1.],
        POINTS => [1., 0.],
        _ => {
            let angle = i as f32 / POINTS as f32 * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = angle.sin_cos();
            // Below 1, redrawn takes the mirror image of the one with 1/n.
            match n < 1. {
                true => [sin, cos].map(|part| part.powf(2. * n)),
                false => [cos, sin].map(|part| 1. - part.powf(2. / n)),
            }
        }
    };
    (0..=POINTS).map(at).collect()
}

/// The shape of a corner, for menus. So many DIP large.
pub fn corner(corner: Corner, color: Hsla, large: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = bounds.size.width / 20.;
            let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
            let mut line = PathBuilder::stroke(unit * 1.6);
            line.move_to(at(3., 18.));
            for [x, y] in points(&corner) {
                line.line_to(at(3. + x * 11., 3. + y * 11.));
            }
            line.line_to(at(18., 3.));
            paint(line, color, window);
        },
    )
    .size(dip(large))
    .flex_none()
}

/// How something goes on, from the lower left to the upper right.
pub fn curve(curve: Curve, color: Hsla, large: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = bounds.size.width / 20.;
            let mut line = PathBuilder::stroke(unit * 1.6);
            for i in 0..=POINTS {
                let part = i as f32 / POINTS as f32;
                let (x, y) = (2. + part * 16., 16. - curve.at(part) * 11.);
                let at = bounds.origin + point(unit * x, unit * y);
                match i {
                    0 => line.move_to(at),
                    _ => line.line_to(at),
                }
            }
            paint(line, color, window);
        },
    )
    .size(dip(large))
    .flex_none()
}

/// What becomes of three colours.
pub fn tint(colours: Mixture) -> impl IntoElement {
    let stripe = |color| div().flex_1().h_full().bg(mixed(&colours, rgb(color)));
    let stripes = [0xed544f, 0xfaedcc, 0x3373cc].map(stripe);
    let all = div().flex().w(dip(16.)).h(dip(12.)).children(stripes);
    // As high as a line, so that it is in the middle of one.
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(dip(20.))
        .child(all)
}

/// Reference colours for the advanced tint preview: neutrals and five hues so tone shifts, bias,
/// inversion, and channel mixes all show up at a glance.
const SWATCHES: [u32; 8] = [
    0x000000, 0x808080, 0xffffff, 0xed4c47, 0xf2bf38, 0x38bf5c, 0x2f7cf6, 0xa855d8,
];

/// Original colours on top and the result of `colours` below, edge to edge for direct comparison.
pub fn tint_preview(colours: Mixture, border: Hsla) -> impl IntoElement {
    let row = |paint: fn(&Mixture, Rgba) -> Hsla, height| {
        let cells = SWATCHES
            .into_iter()
            .map(|color| div().flex_1().h_full().bg(paint(&colours, rgb(color))));
        div().flex().w_full().h(height).children(cells)
    };
    let original = |_: &Mixture, color: Rgba| -> Hsla { color.into() };
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(5.))
        .overflow_hidden()
        .border_1()
        .border_color(border)
        .child(row(original, px(8.)))
        .child(row(mixed, px(24.)))
}

/// The upper left corner of a window on a wallpaper, in real size with the real look.
pub fn window(look: Look, dark: bool, shades: Shades) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mask = Some(ContentMask { bounds });
            window.with_content_mask(mask, |window| {
                paint_window(&look, dark, shades, bounds, window)
            });
        },
    )
    .size(px(SIZE))
    .flex_none()
}

const SIZE: f32 = 34.;
/// Of the picture itself.
const ROUND: f32 = 4.;
/// Where the window begins.
const INSET: f32 = 7.;

fn paint_window(
    look: &Look,
    dark: bool,
    shades: Shades,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
    let wall = linear_gradient(
        180.,
        linear_color_stop(shades.dark_1, 0.),
        linear_color_stop(shades.light_1, 1.),
    );
    window.paint_quad(fill(bounds, wall).corner_radii(px(ROUND)));

    let radius = look.radius[0].min(19.);
    // A large corner is shown smaller, or nothing else would be seen.
    if look.shadow {
        let shadow = BoxShadow {
            color: black().opacity(look.shadow_opacity * 0.8),
            offset: point(px(0.), px((look.shadow_y * 0.3).min(3.))),
            blur_radius: px((look.shadow_size * 0.6).min(8.)),
            spread_radius: px(0.),
            inset: false,
        };
        let there = Bounds::new(at(INSET, INSET), size(px(60.), px(60.)));
        window.paint_drop_shadows(there, Corners::all(px(radius)), &[shadow]);
        // Below glass there is no shadow.
        let mut below = PathBuilder::fill();
        outline(&mut below, &look.corner[0], radius, 0., &at);
        paint(below, shades.accent, window);
    }
    let colours = look.numbers().colours();
    let through =
        |color: Hsla, part: f32| mixed(&colours, color.into()).opacity(look.opacity * part);
    // SolidBackgroundFillColorBase, AccentFillColorDefault and TextFillColorPrimary.
    let (ground, dot, text) = match dark {
        true => (rgb(0x202020), shades.light_2, white()),
        false => (rgb(0xf3f3f3), shades.dark_1, rgba(0x000000e4).into()),
    };
    let ground = Hsla::from(ground);
    let text = ground.blend(text);
    let mut shape = PathBuilder::fill();
    outline(&mut shape, &look.corner[0], radius, 0., &at);
    paint(shape, through(ground, 1.), window);
    let center = at(INSET + 9. + radius * 0.1, INSET + 10.);
    let r = px(3.2);
    let circle = Bounds::new(center - point(r, r), size(r * 2., r * 2.));
    window.paint_quad(fill(circle, through(dot, 1.)).corner_radii(r));
    for (x, y) in [(16., 9.), (7., 18.)] {
        let line = Bounds::from_corners(at(INSET + x, INSET + y), at(SIZE, INSET + y + 2.));
        window.paint_quad(fill(line, through(text, 0.5)));
    }
    if look.border > 0. {
        let [top, bottom] = look.border_color.map(|[r, g, b, a]| {
            let [r, g, b, a] = [r, g, b, a].map(|part| part as f32 / 255.);
            Hsla::from(Rgba { r, g, b, a })
        });
        let mut line = PathBuilder::stroke(px(look.border));
        let half = look.border / 2.;
        outline(&mut line, &look.corner[0], radius, half, &at);
        // Only the upper part of the window is seen, and so of the way between the two colours.
        let seen = linear_color_stop(top.blend(bottom.opacity(0.45)), 1.);
        paint(
            line,
            linear_gradient(180., linear_color_stop(top, 0.), seen),
            window,
        );
    }
}

/// Of a window that goes on to the right and below the picture. `inside` is how far from its edge.
fn outline(
    path: &mut PathBuilder,
    corner: &Corner,
    radius: f32,
    inside: f32,
    at: &impl Fn(f32, f32) -> Point<Pixels>,
) {
    let (start, radius) = (INSET + inside, (radius - inside).max(0.));
    // Beyond the picture for a border, which has none on those sides.
    let end = if inside > 0. { SIZE + 20. } else { SIZE };
    let round = if inside > 0. { 0. } else { ROUND };
    path.move_to(at(start, end));
    for [x, y] in points(corner) {
        path.line_to(at(start + x * radius, start + y * radius));
    }
    path.line_to(at(end, start));
    path.line_to(at(end, end - round));
    path.curve_to(at(end - round, end), at(end, end));
    path.close();
}

fn mixed(colours: &Mixture, color: Rgba) -> Hsla {
    let Rgba { r, g, b, .. } = color;
    let [r, g, b] = colours.of([r, g, b]).map(|part| part.clamp(0., 1.));
    Rgba { r, g, b, a: 1. }.into()
}

pub fn paint(path: PathBuilder, color: impl Into<Background>, window: &mut Window) {
    // Nothing is what is left of a path without any size.
    let path: Option<Path> = path.build().ok();
    if let Some(path) = path {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_taken_in_the_size_that_it_is_shown_in() {
        let wide = |scale| one_size(ICON, LOGO * scale)[6];
        assert_eq!([1., 1.25, 1.5, 1.75, 2.].map(wide), [16, 20, 24, 32, 32]);
        // 0 stands for 256, the last.
        assert_eq!(wide(100.), 0);
    }

    #[test]
    fn corners_go_from_the_left_side_to_the_top() {
        for n in [0., 0.5, 1., 2., 4., f32::INFINITY] {
            let all = points(&Corner::Power(n));
            assert_eq!((all[0], all[POINTS]), ([0., 1.], [1., 0.]));
            let [x, y] = all[POINTS / 2];
            assert!((x - y).abs() < 1e-3, "{n}: {x} {y}");
            // Sharper with a larger number.
            let wanted = match n < 1. {
                true => 0.5_f32.powf(n),
                false => 1. - 0.5_f32.powf(1. / n),
            };
            assert!((x - wanted).abs() < 1e-3, "{n}: {x}");
        }
    }
}
