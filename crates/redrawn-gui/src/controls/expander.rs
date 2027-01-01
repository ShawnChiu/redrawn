//! What opens a card for more settings, and how it moves. As SettingsExpander of the Windows Community Toolkit.
use super::way;
use gpui::{AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId};
use gpui::{GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window};
use gpui::{ParentElement as _, Styled as _, div, point, px, relative, size};
use gpui_base::motion::{Transition, TransitionState};
use std::time::Duration;

/// How far a card is open.
#[derive(Default)]
pub struct Expander {
    /// Only when the user opens it. Otherwise something in it is to be seen, and that at once.
    pub moves: bool,
    height: TransitionState<f32>,
    arrow: TransitionState<f32>,
}

/// From 0 to 1, as it is now.
pub struct Opened {
    pub height: f32,
    pub arrow: f32,
}

impl Expander {
    /// To be asked in every frame, because it also goes on with it.
    pub fn sample(&self, is_open: bool, window: &mut Window, cx: &mut App) -> Opened {
        let to = if is_open { 1. } else { 0. };
        // ExpandDown and CollapseUp.
        let height = match is_open {
            true => way(333, [0., 0., 0., 1.]),
            false => way(167, [1., 1., 0., 1.]),
        };
        // From AnimatedChevronUpDownSmall, without the little push before it.
        let arrow = way(167, [0.167, 0.167, 0., 1.]);
        let [height, arrow] = [(&self.height, height), (&self.arrow, arrow)].map(|(its, way)| {
            let way = match self.moves {
                true => way,
                false => Transition::new(Duration::ZERO),
            };
            its.sample(to, way, window, cx).value
        });
        Opened { height, arrow }
    }
}

/// Something that slides down from below what is above it. `part` is how much of it is seen, from 0 to 1.
pub struct Sliding {
    id: ElementId,
    part: f32,
    child: AnyElement,
}

impl Sliding {
    pub fn new(id: impl Into<ElementId>, part: f32, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            part: part.clamp(0., 1.),
            // While it moves it is laid out by itself, and then it would be only as wide as it has to be.
            child: div().w_full().child(child).into_any_element(),
        }
    }
}

/// How high it is when all of it is seen, as soon as that is known.
type Height = Option<Pixels>;

impl Element for Sliding {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.flex_shrink = 0.;
        if self.part == 1. {
            let child = self.child.request_layout(window, cx);
            return (window.request_layout(style, [child], cx), ());
        }
        let id = id.expect("it has an id");
        let height = window.with_element_state(id, |height: Option<Height>, _| {
            let height = height.flatten();
            (height, height)
        });
        style.size.height = (height.unwrap_or_default() * self.part).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = match self.part == 1. {
            true => bounds.size.height,
            false => {
                let room = AvailableSpace::Definite(bounds.size.width);
                let room = size(room, AvailableSpace::MinContent);
                self.child.layout_as_root(room, window, cx).height
            }
        };
        let id = id.expect("it has an id");
        window.with_element_state(id, |_: Option<Height>, _| ((), Some(height)));
        if self.part == 1. {
            self.child.prepaint(window, cx);
        } else if self.part > 0. {
            let up = bounds.size.height - height;
            let at = bounds.origin + point(px(0.), up);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                self.child.prepaint_at(at, window, cx);
            });
        }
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
        if self.part == 1. {
            self.child.paint(window, cx);
        } else if self.part > 0. {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                self.child.paint(window, cx);
            });
        }
    }
}
