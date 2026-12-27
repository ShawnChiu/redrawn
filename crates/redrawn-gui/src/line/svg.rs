//! Lines out of the pictures of drawing programs, and such a picture to begin with. The pictures are from strangers: nothing
//! outside of them is read, and whatever is in them, there is an answer.
use super::{Kind, Line, open_lines};
use kurbo::{Affine, BezPath};
use std::io::Read as _;
use std::path::Path;
use usvg::tiny_skia_path::PathSegment;

/// Much more than a line takes. In bytes.
const LARGEST: u64 = 2 << 20;
/// So many parts of a picture are looked at.
const MOST: usize = 2000;
/// So many lines are offered.
pub const OFFERED: usize = 12;
/// Whatever is in it, a picture must not take the panel with it.
const STACK: usize = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Useless {
    Unreadable,
    TooLarge,
    /// Nothing that a drawing program writes.
    NoPicture,
    /// None that has two ends.
    NoLine,
    /// None of them goes from where to where it has to.
    NoneFits,
}

/// The lines of a file that can be used. Takes a moment.
pub fn load(file: &Path, kind: Kind) -> Result<Vec<Line>, Useless> {
    let mut text = vec![];
    let file = std::fs::File::open(file).map_err(|_| Useless::Unreadable)?;
    let read = file.take(LARGEST + 1).read_to_end(&mut text);
    read.map_err(|_| Useless::Unreadable)?;
    if text.len() as u64 > LARGEST {
        return Err(Useless::TooLarge);
    }
    let text = String::from_utf8(text).map_err(|_| Useless::NoPicture)?;
    read_text(&text, kind)
}

/// The same for a text: a whole picture, or only the path of a line.
pub fn read_text(text: &str, kind: Kind) -> Result<Vec<Line>, Useless> {
    if text.len() as u64 > LARGEST {
        return Err(Useless::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}').trim().to_string();
    // With a stack of its own, for parts within parts. If it panics, there is no picture.
    let reading = std::thread::Builder::new().stack_size(STACK);
    let done = reading.spawn(move || lines(&text, kind));
    done.map_err(|_| Useless::Unreadable)?
        .join()
        .unwrap_or(Err(Useless::NoPicture))
}

fn lines(text: &str, kind: Kind) -> Result<Vec<Line>, Useless> {
    let paths = match text.starts_with(['M', 'm']) {
        true => vec![BezPath::from_svg(text).map_err(|_| Useless::NoPicture)?],
        false => drawn(text)?,
    };
    let open: Vec<_> = paths.iter().flat_map(open_lines).take(MOST).collect();
    if open.is_empty() {
        return Err(Useless::NoLine);
    }
    let mut good: Vec<Line> = vec![];
    let lines = open.iter().filter_map(|path| Line::drawn(kind, path));
    // redrawn takes one that only runs along a side as well, but there is no corner in it.
    let is_corner = |line: &Line| {
        let [first, .., last] = &line.points[..] else {
            return false;
        };
        kind == Kind::Motion || (first.at[1] > 0.01 && last.at[0] > 0.01)
    };
    for line in lines.filter(is_corner) {
        // The same one may be there with another colour or width.
        let is_new = good.iter().all(|other| other.value() != line.value());
        if is_new && good.len() < OFFERED {
            good.push(line);
        }
    }
    match good.is_empty() {
        true => Err(Useless::NoneFits),
        false => Ok(good),
    }
}

/// Every path in a picture, where it is seen.
fn drawn(text: &str) -> Result<Vec<BezPath>, Useless> {
    let options = usvg::Options {
        // Not even those that are in the text: there is no line in them.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(text, &options).map_err(|_| Useless::NoPicture)?;
    let mut all = vec![];
    let mut groups = vec![tree.root()];
    while let Some(group) = groups.pop() {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => groups.push(group),
                usvg::Node::Path(path) if path.is_visible() && all.len() < MOST => {
                    all.push(placed(path));
                }
                _ => {}
            }
        }
    }
    Ok(all)
}

fn placed(path: &usvg::Path) -> BezPath {
    let mut all = BezPath::new();
    let at = |p: usvg::tiny_skia_path::Point| (f64::from(p.x), f64::from(p.y));
    for part in path.data().segments() {
        match part {
            PathSegment::MoveTo(p) => all.move_to(at(p)),
            PathSegment::LineTo(p) => all.line_to(at(p)),
            PathSegment::QuadTo(a, p) => all.quad_to(at(a), at(p)),
            PathSegment::CubicTo(a, b, p) => all.curve_to(at(a), at(b), at(p)),
            PathSegment::Close => all.close_path(),
        }
    }
    let by = path.abs_transform();
    let by = [by.sx, by.ky, by.kx, by.sy, by.tx, by.ty].map(f64::from);
    all.apply_affine(Affine::new(by));
    all
}

/// A picture with this line, to go on with in a drawing program. `hint` is said in it.
pub fn template(line: &Line, hint: &str) -> String {
    // What is behind the line is closed, so that it is no line when the picture comes back.
    let behind = match line.kind {
        Kind::Corner => r##"<path fill="#e4e4e4" d="M0,0 H200 V200 H0 Z"/>"##,
        Kind::Motion => r##"<path fill="#e4e4e4" d="M0,0 H100 V100 H0 Z"/>"##,
    };
    let sides = match line.kind {
        Kind::Corner => "-20 -20 220 220",
        Kind::Motion => "-20 -70 140 240",
    };
    let hint = hint.replace('&', "&amp;").replace('<', "&lt;");
    let path = line.svg(100.);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="660" viewBox="{sides}">
  <title>{hint}</title>
  {behind}
  <path fill="none" stroke="#005fb8" stroke-width="2" d="{path}"/>
</svg>
"##
    )
}
