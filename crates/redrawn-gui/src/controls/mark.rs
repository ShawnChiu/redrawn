//! The bar beside what is chosen in a list, and how it gets to something else. As the one of NavigationView in WinUI.
use super::way;
use crate::theme::theme;
use gpui::{App, Bounds, ElementId, IntoElement, Pixels, ScrollHandle, Styled as _, Window};
use gpui::{canvas, fill, point, px};
use gpui_base::animation::cubic_bezier;
use gpui_base::motion::Presence;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct Mark(Rc<Cell<Ends>>);

/// Its upper and its lower end, within the list and as if that was not scrolled.
type Span = [Pixels; 2];

#[derive(Clone, Copy, Default)]
struct Ends {
    /// What is chosen, as soon as that has its place in this frame.
    item: Option<Bounds<Pixels>>,
    /// Where it was in the last frame.
    last: Option<Span>,
    /// Where it comes from.
    from: Option<Span>,
    moves: u64,
}

impl Mark {
    /// Something else is chosen from now on.
    pub fn go_on(&self, moves: bool) {
        let ends = self.0.get();
        self.0.set(Ends {
            from: ends.last.filter(|_| moves),
            moves: ends.moves + 1,
            ..ends
        });
    }

    /// To be put into what is chosen, which has to be `relative`.
    pub fn target(&self) -> impl IntoElement + use<> {
        let ends = self.0.clone();
        canvas(
            move |item, _, _| {
                let item = Some(item);
                ends.set(Ends { item, ..ends.get() });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// To be put into the list after everything else, so that it is above that on its way.
    pub fn draw(
        &self,
        list: &ScrollHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let (ends, list) = (self.0.clone(), list.clone());
        let Ends { from, moves, .. } = ends.get();
        let part = from.map_or(1., |_| {
            let id = ElementId::from(("mark", moves));
            let way = way(600, [0., 0., 1., 1.]);
            let way = Presence::new(id, true).transition(way);
            way.sample(window, cx).progress
        });
        let color = theme(cx).accent;
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let now = ends.get();
                let (item, from) = (now.item, now.from);
                let last = item.map(|item| {
                    let above = list.bounds().top() + list.offset().y;
                    let to = [item.top() + px(14.), item.bottom() - px(14.)];
                    let to = to.map(|end| end - above);
                    let span = on_its_way(from.unwrap_or(to), to, part);
                    let [top, bottom] = span.map(|end| end + above);
                    let (from, to) = (item.left(), item.left() + px(3.));
                    let bar = Bounds::from_corners(point(from, top), point(to, bottom));
                    let bar = window.pixel_snap_bounds(bar);
                    window.paint_quad(fill(bar, color).corner_radii(px(2.)));
                    span
                });
                let item = None;
                ends.set(Ends { item, last, ..now });
            },
        )
        .absolute()
        .size_0()
    }
}

/// The end in front gets there in the first third of the time, and only then the other one follows.
fn on_its_way(from: Span, to: Span, part: f32) -> Span {
    let front = cubic_bezier(0.9, 0.1, 1., 0.2)((part * 3.).min(1.));
    let back = cubic_bezier(0.1, 0.9, 0.2, 1.)(((part * 3. - 1.) / 2.).max(0.));
    let parts = match to[0] > from[0] {
        true => [back, front],
        false => [front, back],
    };
    [0, 1].map(|end| from[end] + (to[end] - from[end]) * parts[end])
}
