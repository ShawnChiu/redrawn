//! How a page comes in, as the NavigationTransitionInfos of WinUI have it. Without the part before it, in which the old
//! page leaves: its values are gone by then, and so the new one is there at once.
use super::{Reveal, readable, way};
use crate::state::Came;
use gpui::{AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId};
use gpui::{InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, Point};
use gpui::{Styled as _, Window, div, point, px, size};
use gpui_base::motion::{Presence, Transition};

/// Where a page is on its way in, and how much of it is seen.
#[derive(Clone, Copy)]
pub struct Arrival {
    by: Point<Pixels>,
    seen: f32,
}

impl Default for Arrival {
    fn default() -> Self {
        Self {
            by: Point::default(),
            seen: 1.,
        }
    }
}

impl Arrival {
    /// To be asked in every frame, because it also goes on with it.
    pub fn sample(came: Option<(u64, Came)>, window: &mut Window, cx: &mut App) -> Self {
        let Some((seq, came)) = came else {
            return Self::default();
        };
        let mut part = |what: &'static str, way: Transition| {
            let id = ElementId::from((what, seq));
            Presence::new(id, true)
                .transition(way)
                .sample(window, cx)
                .progress
        };
        let along = part("along", way(300, [0.1, 0.9, 0.2, 1.]));
        // ControlFasterAnimationDuration, so that nothing is there all of a sudden.
        let seen = part("seen", way(83, [0., 0., 1., 1.]));
        let (slide, rise, none) = (px(200.), px(140.), px(0.));
        let (from, seen) = match came {
            Came::FromLeft => (point(-slide, none), seen),
            Came::FromRight => (point(slide, none), seen),
            Came::FromBelow => (point(none, rise), seen),
            Came::Back => (Point::default(), along),
        };
        Self {
            by: from * (1. - along),
            seen,
        }
    }

    /// That of what stays while the pages below it slide to the side.
    pub fn without_slide(self) -> Self {
        match self.by.x == px(0.) {
            true => self,
            false => Self::default(),
        }
    }

    /// `reveal` is that of the page, which has to know where things will be.
    pub fn draw(self, page: impl IntoElement, reveal: Option<&Reveal>) -> impl IntoElement {
        if let Some(reveal) = reveal {
            reveal.put_off(self.by.y);
        }
        let page = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .child(readable(page));
        Arriving {
            by: self.by,
            page: page.opacity(self.seen).into_any_element(),
        }
    }
}

/// Is laid out where it belongs, and painted somewhere else.
struct Arriving {
    by: Point<Pixels>,
    page: AnyElement,
}

impl Arriving {
    /// Not over what is beside it. What is above and below it moves with it.
    fn mask(&self, bounds: Bounds<Pixels>, window: &Window) -> Option<ContentMask<Pixels>> {
        let high = window.viewport_size().height;
        let bounds = Bounds::new(point(bounds.left(), px(0.)), size(bounds.size.width, high));
        (self.by.x != px(0.)).then_some(ContentMask { bounds })
    }
}

impl Element for Arriving {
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
        (self.page.request_layout(window, cx), ())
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
        let mask = self.mask(bounds, window);
        window.with_content_mask(mask, |window| {
            window.with_element_offset(self.by, |window| self.page.prepaint(window, cx));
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
        let mask = self.mask(bounds, window);
        window.with_content_mask(mask, |window| self.page.paint(window, cx));
    }
}
