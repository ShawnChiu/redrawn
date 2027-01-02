//! What pops up over the rest, and how it gets there and goes away, as in WinUI.
use super::way;
use crate::theme::{shadow, theme};
use gpui::{AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Element, ElementId};
use gpui::{GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement as _};
use gpui::{InteractiveElement as _, Pixels, Point, Styled as _, Window};
use gpui::{anchored, deferred, div, point, px, quad};
use gpui_base::animation::cubic_bezier;
use gpui_base::motion::{Presence, TransitionState};
use std::cell::Cell;

/// How a sheet gets to its full size.
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    /// Down from a button above it, or up from one below it. As MenuPopupThemeTransition.
    Above,
    Below,
    /// To both sides of `at`. As SplitOpenThemeAnimation and SplitCloseThemeAnimation. Both are from the top of the window.
    Chosen {
        at: Pixels,
        /// Of the sheet. It is laid out at a whole number of units, which may be a pixel beside this.
        top: Pixels,
    },
}

const STEADY: [f32; 4] = [0., 0., 1., 1.];

/// How far a sheet is there, for who draws it.
#[derive(Default)]
pub struct Popping {
    now: TransitionState<f32>,
    /// How far it was when it began to go away.
    most: Cell<f32>,
}

impl Popping {
    /// To be asked in every frame, because it also goes on with it. None if there is nothing to draw.
    pub fn sample(
        &self,
        is_open: bool,
        from: From,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Popped> {
        let is_split = matches!(from, From::Chosen { .. });
        let (to, way) = match is_open {
            true => (1., way(250, [0., 0., 0., 1.])),
            false => (0., way(if is_split { 167 } else { 83 }, STEADY)),
        };
        let now = self.now.sample(to, way, window, cx).value;
        let all = Popped {
            from,
            by: Point::default(),
            least: 0.5,
            part: now,
            seen: 1.,
        };
        if is_open {
            self.most.set(now);
            return Some(all);
        }
        let most = self.most.get();
        if now <= 0. || most <= 0. {
            return None;
        }
        let gone = 1. - (now / most).min(1.);
        Some(match is_split {
            true => Popped {
                least: 0.15,
                part: most * (1. - cubic_bezier(0., 0., 0., 1.)(gone)),
                seen: 1. - ((gone * 167. - 84.) / 83.).clamp(0., 1.),
                ..all
            },
            false => Popped {
                part: most,
                seen: 1. - gone,
                ..all
            },
        })
    }
}

/// A sheet on its way, or there.
#[derive(Clone, Copy)]
pub struct Popped {
    from: From,
    by: Point<Pixels>,
    /// The part of it that is seen at the very beginning.
    least: f32,
    part: f32,
    seen: f32,
}

impl Popped {
    /// What is more than a list comes in as a whole. As PopupThemeTransition, with what FlyoutBase tells it.
    pub fn whole(from: From, window: &mut Window, cx: &mut App) -> Self {
        let mut part = |what, way| {
            let it = Presence::new(what, true).transition(way);
            it.sample(window, cx).progress
        };
        let along = part("along", way(367, [0.1, 0.9, 0.2, 1.]));
        let wait = std::time::Duration::from_millis(83);
        let seen = part("seen", way(83, STEADY).delay(wait));
        let away = match from {
            From::Below => px(50.),
            _ => px(-50.),
        };
        Self {
            from,
            by: point(px(0.), away * (1. - along)),
            least: 1.,
            part: 1.,
            seen,
        }
    }

    /// Of something without a ground and an edge of its own, which both move apart from it.
    pub fn draw(self, sheet: impl IntoElement) -> impl IntoElement {
        let sheet = sheet.into_any_element();
        div().opacity(self.seen).child(Pop { how: self, sheet })
    }

    /// The part that is seen of a sheet with these bounds, and how far its content is moved.
    fn shown(&self, all: Bounds<Pixels>) -> (Bounds<Pixels>, Point<Pixels>) {
        let by = match self.from {
            From::Chosen { top, .. } => point(px(0.), top - all.top()),
            _ => self.by,
        };
        let all = all + by;
        let (high, least) = (all.size.height, self.least);
        if self.part == 1. || high <= px(0.) {
            return (all, by);
        }
        let hidden = high * (1. - least) * (1. - self.part);
        let (top, bottom, moved) = match self.from {
            From::Above => (all.top(), all.bottom() - hidden, -hidden),
            From::Below => (all.top() + hidden, all.bottom(), hidden),
            From::Chosen { at, .. } => {
                let off = ((at - all.center().y) / high).clamp(-0.5, 0.5);
                // So much is always seen, also if what is chosen is near an end.
                let first = least.max(2. * (off.abs() + least) - 1.);
                let last = 1. + 2. * off.abs();
                let half = high * ((first + (last - first) * self.part) / 2.);
                let at = all.center().y + high * off;
                let (top, bottom) = (all.top().max(at - half), all.bottom().min(at + half));
                (top, bottom, px(0.))
            }
        };
        let from = point(all.left(), top);
        let shown = Bounds::from_corners(from, point(all.right(), bottom));
        (shown, by + point(px(0.), moved))
    }

    /// Within the edge.
    fn mask(&self, shown: Bounds<Pixels>) -> Option<ContentMask<Pixels>> {
        let bounds = shown.inset(px(1.));
        (self.part != 1.).then_some(ContentMask { bounds })
    }
}

struct Pop {
    how: Popped,
    sheet: AnyElement,
}

impl Element for Pop {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.sheet.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (shown, moved) = self.how.shown(bounds);
        // `bounds` are at whole pixels already. Going on from where they would be without that could end a pixel beside it.
        let offset = window.pixel_snap_point(window.element_offset()) + moved;
        window.with_content_mask(self.how.mask(shown), |window| {
            window.with_absolute_element_offset(offset, |window| self.sheet.prepaint(window, cx));
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (shown, _) = self.how.shown(bounds);
        let theme = theme(cx);
        // 8 inside of the line.
        let corners = Corners::all(px(9.));
        let (ground, edge) = (theme.flyout, theme.flyout_edge);
        window.paint_drop_shadows(shown, corners, &shadow(theme));
        let solid = BorderStyle::Solid;
        window.paint_quad(quad(shown, corners, ground, px(1.), edge, solid));
        window.with_content_mask(self.how.mask(shown), |window| {
            self.sheet.paint(window, cx);
        });
    }
}

/// Lies over all of the panel, just below what has popped up. It takes the press that makes that go away, so that nothing
/// else is pressed by it, as in Windows. Nor is anything lit or scrolled down there.
pub fn lid(window: &Window) -> impl IntoElement + use<> {
    let all = window.viewport_size();
    let lid = div().w(all.width).h(all.height).occlude();
    deferred(anchored().position(Point::default()).child(lid))
}
