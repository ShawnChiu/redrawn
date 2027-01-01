//! The pieces that pages are made of. What a control is about, and its name, source and notes, is in `row`.
pub mod choice;
pub mod colour;
pub mod dot;
pub mod drawing;
pub mod expander;
pub mod few;
pub mod field;
pub mod file;
pub mod number;
pub mod row;
pub mod switch;

use crate::picture::{Icon, icon};
use crate::theme::{Theme, TypeRamp as _, code_font, dip, ring, shadow, theme};
use crate::words::{W, say};
use gpui::{Anchor, App, Bounds, Div, ElementId, Hsla, IntoElement, Pixels};
use gpui::{BorderStyle, Edges, InteractiveElement, ParentElement, transparent_black};
use gpui::{FocusHandle, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _};
use gpui::{Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px, quad};
use gpui_base::Button;
use gpui_base::motion::{Easing, Transition};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// To move something for so long, and with the two points of this curve.
pub fn way(ms: u64, [x1, y1, x2, y2]: [f32; 4]) -> Transition {
    let curve = Easing::cubic_bezier(x1, y1, x2, y2).expect("the curves here go forward in time");
    Transition::new(Duration::from_millis(ms)).easing(curve)
}

/// How a control gets to what it shows.
pub type Read<T> = Rc<dyn Fn(&App) -> T>;

/// Whether the focus is there and was brought by a key, so that it has to be seen.
pub fn has_ring(focus: &FocusHandle, window: &Window) -> bool {
    window.last_input_was_keyboard() && focus.is_focused(window)
}

/// A frame around what has the focus. `on` is what lies around it.
pub fn ringed<E: Styled>(element: E, is_seen: bool, on: Hsla, theme: Theme) -> E {
    match is_seen {
        true => element.shadow(ring(on, theme)),
        false => element,
    }
}

fn bare(id: impl Into<ElementId>, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    Button::new(id)
        .flex_none()
        .rounded(px(4.))
        .line_height(dip(20.))
        .focus_visible(move |style| style.shadow(ring(on, theme)))
}

/// One that is only seen as a button when the mouse is on it.
fn plain(id: impl Into<ElementId>, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    let hover = on.blend(theme.hover);
    bare(id, on, cx).hover(move |style| marked(style.bg(hover), theme))
}

/// The corners of what has a line around it. Those of Windows are 4 inside of the line, and as this in all: so they are
/// on the cards and buttons of its settings.
pub const ROUND: Pixels = px(5.);

/// What can be pressed or opened: a little lighter than `on`, which it lies on, with a faint line around it.
pub fn raised<E>(element: E, on: Hsla, theme: Theme) -> E
where
    E: Styled + InteractiveElement + ParentElement,
{
    let [fill, hover, rim, strong] =
        [theme.fill, theme.fill_hover, theme.rim, theme.rim_strong].map(|it| on.blend(it));
    let element = element
        .relative()
        .rounded(ROUND)
        .bg(fill)
        .hover(move |style| marked(style.bg(hover), theme));
    match (theme.contrast, theme.dark) {
        (true, _) => element.border_1().border_color(rim),
        (false, true) => element.child(frame(rim, strong, (rim, 1.))),
        (false, false) => element.child(frame(rim, rim, (strong, 1.))),
    }
}

/// A line around what this is put into, which has to be `relative`. It is painted because a border has only one colour,
/// and takes no room. The lower side comes with its width.
pub fn frame(sides: Hsla, upper: Hsla, (lower, width): (Hsla, f32)) -> impl IntoElement {
    let line = move |widths: Edges<Pixels>, color: Hsla, bounds: Bounds<Pixels>| {
        let style = BorderStyle::default();
        quad(bounds, ROUND, transparent_black(), widths, color, style)
    };
    let paint = move |bounds, _, window: &mut Window, _: &mut App| {
        let (none, thin) = (Edges::default(), px(1.));
        let top = Edges { top: thin, ..none };
        let bottom = px(width);
        window.paint_quad(line(Edges::all(thin), sides, bounds));
        window.paint_quad(line(top, upper, bounds));
        window.paint_quad(line(Edges { bottom, ..none }, lower, bounds));
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// What is under the mouse or chosen has no colour of its own in a contrast theme.
pub fn marked<E: Styled>(element: E, theme: Theme) -> E {
    match theme.contrast {
        true => element.border_1().border_color(theme.accent),
        false => element,
    }
}

/// One with words in it.
pub fn button(id: impl Into<ElementId>, text: SharedString, on: Hsla, cx: &App) -> Button {
    worded(raised(bare(id, on, cx), on, theme(cx)), text)
}

/// Of a button, a menu and a field, in DIP, as in WinUI.
pub const HEIGHT: f32 = 32.;

/// Beside the words of a button.
const BESIDE: f32 = 13.;

fn worded(button: Button, text: SharedString) -> Button {
    button
        .min_h(dip(HEIGHT))
        .px(px(BESIDE))
        .py(px(4.))
        .accessibility_label(text.clone())
        .child(div().min_w_0().child(text))
}

/// One with a picture instead of words, which are for screen readers and whoever waits with the mouse on it.
pub fn icon_button(
    id: impl Into<ElementId>,
    picture: Icon,
    text: SharedString,
    on: Hsla,
    cx: &App,
) -> Button {
    silent_icon_button(id, picture, text.clone(), on, cx).tooltip(tip(text))
}

/// The same, seen as a button also without the mouse.
pub fn raised_icon_button(
    id: impl Into<ElementId>,
    picture: Icon,
    text: SharedString,
    on: Hsla,
    cx: &App,
) -> Button {
    raised(bare(id, on, cx), on, theme(cx))
        .size(dip(HEIGHT))
        .accessibility_label(text.clone())
        .child(icon(picture, theme(cx).text))
        .tooltip(tip(text))
}

/// The same without its tooltip, for one that has it elsewhere: there can be only one.
pub fn silent_icon_button(
    id: impl Into<ElementId>,
    picture: Icon,
    text: SharedString,
    on: Hsla,
    cx: &App,
) -> Button {
    icon_button_in(theme(cx).text, id, picture, text, on, cx)
}

/// The same in another colour, for one that is not to stand out.
pub fn icon_button_in(
    color: Hsla,
    id: impl Into<ElementId>,
    picture: Icon,
    text: SharedString,
    on: Hsla,
    cx: &App,
) -> Button {
    plain(id, on, cx)
        .size(dip(28.))
        .accessibility_label(text)
        .child(icon(picture, color))
}

/// Leads somewhere else, as HyperlinkButton, and is for nothing else: what does something is a button. Windows has a
/// colour for links in a contrast theme, which is not known here, so they have a line below them there.
pub fn link(id: impl Into<ElementId>, text: SharedString, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    worded(plain(id, on, cx), text)
        .text_color(theme.accent_text)
        .when(theme.contrast, |link| link.underline())
        // So that its words begin where the text around it does.
        .ml(px(-BESIDE))
}

/// A card that leads to another page, as SettingsCard with IsClickEnabled.
pub fn leading(
    id: impl Into<ElementId>,
    name: SharedString,
    more: Option<SharedString>,
    cx: &App,
) -> Button {
    let theme = theme(cx);
    let on = |fill| theme.ground.blend(fill);
    let (hover, down) = (on(theme.fill_hover), on(theme.fill_down));
    let label = match &more {
        Some(more) => say(W::Part, &[("first", &name), ("second", more)], cx),
        None => name.clone(),
    };
    let more = more.map(|more| {
        let more = div().caption().text_color(theme.dim).child(more);
        more.line_clamp(2).text_ellipsis()
    });
    Button::new(id)
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .min_h(px(68.))
        .line_height(dip(20.))
        .py(px(INSIDE - 1.))
        .pl(px(INSIDE - 1.))
        .rounded(ROUND)
        .border_1()
        .border_color(theme.edge)
        .bg(theme.card)
        .hover(move |style| marked(style.bg(hover), theme))
        .active(move |style| style.bg(down))
        .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
        .accessibility_label(label)
        .child(div().flex_1().min_w_0().child(name).children(more))
        .child(at_end().child(icon(Icon::Right, theme.text).size(dip(16.))))
}

/// The place of the arrow at the end of a card, in DIP: how wide it is, and what is after and before it, as in
/// SettingsExpander. The arrow grows with the text and still has room there.
pub const ARROW: f32 = 32.;
pub const AFTER: f32 = 8.;
pub const BEFORE: f32 = 4.;

pub fn at_end() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ARROW))
        .ml(px(BEFORE))
        // With the edge of the card.
        .mr(px(AFTER - 1.))
}

/// So far is it from the edge of a card to what is in it, with the edge itself.
pub const INSIDE: f32 = 16.;

pub fn card(cx: &App) -> Div {
    empty_card(theme(cx))
        .gap(px(12.))
        .pt(px(10.))
        .px(px(INSIDE - 1.))
        .pb(px(12.))
}

pub fn empty_card(theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .rounded(ROUND)
        .border_1()
        .border_color(theme.edge)
        .bg(theme.card)
}

/// A card with settings below each other, and a line between them.
pub fn rows<E: IntoElement>(all: impl IntoIterator<Item = E>, cx: &App) -> Div {
    let theme = theme(cx);
    let all = all.into_iter().enumerate().map(move |(i, row)| {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(INSIDE - 1.))
            .py(px(8.))
            .when(i > 0, |row| row.border_t_1().border_color(theme.edge))
            .child(row)
    });
    empty_card(theme).children(all)
}

/// What pops up over the rest.
pub fn sheet(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    div()
        .id(id)
        // 8 inside of the line.
        .rounded(px(9.))
        .bg(theme.flyout)
        .text_color(theme.text)
        .border_1()
        .border_color(theme.flyout_edge)
        .shadow(shadow(theme))
        .overflow_y_scroll()
}

/// What is wrong with what was typed.
pub fn wrong(text: SharedString, cx: &App) -> impl IntoElement {
    let bad = theme(cx).bad;
    div()
        .id("wrong")
        .role(gpui::Role::Alert)
        .aria_label(text.clone())
        .a11y_synthetic_children(|builder| {
            builder
                .parent_node()
                .set_live(gpui::accesskit::Live::Assertive);
        })
        .flex()
        .gap(px(6.))
        .pt(px(4.))
        .caption()
        .text_color(bad)
        .child(icon(Icon::Alert, bad).size(dip(16.)))
        .child(div().flex_1().min_w_0().child(text))
}

/// The words for something that is only a picture.
pub fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |_, cx| {
        use gpui::AppContext as _;
        cx.new(|_| Tip {
            text: text.clone(),
            down: px(0.),
        })
        .into()
    }
}

/// The same, placed below a row of `below` DIP from the top of the window so nothing in that row is covered.
pub fn tip_below(
    text: SharedString,
    below: f32,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |window, cx| {
        use gpui::AppContext as _;
        let row = window.rem_size() * (below / 16.);
        let down = (row - window.mouse_position().y).max(px(0.));
        cx.new(|_| Tip {
            text: text.clone(),
            down,
        })
        .into()
    }
}

struct Tip {
    text: SharedString,
    down: Pixels,
}

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let tip = div()
            .debug_selector(|| "tip".into())
            .font(crate::theme::ui_font())
            .caption()
            .px(px(8.))
            .py(px(4.))
            .rounded(ROUND)
            .bg(theme.flyout)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.flyout_edge)
            .shadow(shadow(theme))
            .max_w(dip(320.))
            .child(self.text.clone());
        match self.down > px(0.) {
            true => div().pt(self.down).child(tip).into_any_element(),
            false => tip.into_any_element(),
        }
    }
}

/// Text as in a file.
pub fn code<E: Styled>(element: E) -> E {
    element.font(code_font())
}

/// The gap between a button and what pops up at it, and what is kept free at the edge of the window.
pub const AWAY: Pixels = px(12.);

/// Where something pops up at a button: below it, or above if only there is room for it. And how high it may be, so that
/// it never covers the button. `height` is about what it wants, in DIP at the usual size of text.
pub fn beside(button: Bounds<Pixels>, height: f32, window: &Window) -> (Anchor, Pixels) {
    let above = button.top() - AWAY;
    let below = window.viewport_size().height - button.bottom() - AWAY;
    let wanted = window.rem_size() * (height / 16.);
    match below < wanted && below < above {
        true => (Anchor::BottomLeft, above),
        false => (Anchor::TopLeft, below),
    }
}

/// Scrolls something into sight, by as little as is needed, and only when that is asked for: otherwise nobody could
/// scroll it away again.
#[derive(Clone, Default)]
pub struct Reveal(Rc<Cell<u8>>);

impl Reveal {
    pub fn ask(&self) {
        // What has just been opened has its place only in the next frame, and its size in the one after that.
        self.0.set(3);
    }

    /// To be put into what is to be seen, which has to be `relative`.
    pub fn draw(&self, list: &ScrollHandle) -> impl IntoElement + use<> {
        /// From what is above and below.
        const AWAY: f32 = 10.;
        let (list, left) = (list.clone(), self.0.clone());
        canvas(
            move |it, window, _| {
                let Some(less) = left.get().checked_sub(1) else {
                    return;
                };
                left.set(less);
                if less > 0 {
                    window.on_next_frame(|window, _| window.refresh());
                }
                let (seen, away) = (list.bounds(), px(AWAY));
                let above = seen.top() + away - it.top();
                let below = it.bottom() + away - seen.bottom();
                let by = match () {
                    _ if above > px(0.) => above,
                    _ if below > px(0.) => -below.min(-above),
                    _ => return,
                };
                let to = list.offset().y + by;
                list.set_offset(point(px(0.), to.clamp(-list.max_offset().y, px(0.))));
                window.on_next_frame(|window, _| window.refresh());
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}
