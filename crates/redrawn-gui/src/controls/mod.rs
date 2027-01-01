//! The pieces that pages are made of. What a control is about, and its name, source and notes, is in `row`.
pub mod choice;
pub mod colour;
pub mod drawing;
pub mod field;
pub mod file;
pub mod number;
pub mod row;
pub mod segments;
pub mod switch;

use crate::picture::{Icon, icon};
use crate::theme::{Theme, TypeRamp as _, code_font, dip, ring, shadow, theme};
use crate::words::{W, t};
use gpui::{Anchor, App, Bounds, Div, ElementId, Hsla, IntoElement, Pixels};
use gpui::{BorderStyle, Edges, InteractiveElement, ParentElement, transparent_black};
use gpui::{FocusHandle, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _};
use gpui::{Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px, quad};
use gpui_base::Button;
use std::cell::Cell;
use std::rc::Rc;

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

/// The same while it is held down. The mouse on it changes nothing: on the grey of that, its text could not be read.
pub fn held_button(id: impl Into<ElementId>, text: SharedString, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    let button = bare(id, on, cx)
        .rounded(ROUND)
        .bg(theme.accent)
        .text_color(theme.on_accent)
        .when(theme.contrast, |button| {
            button.border_1().border_color(theme.accent)
        });
    worded(button, text)
}

/// Of a button, a menu and a field, in DIP, as in WinUI.
pub const HEIGHT: f32 = 32.;

fn worded(button: Button, text: SharedString) -> Button {
    button
        .min_h(dip(HEIGHT))
        .px(px(13.))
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

/// Within a text or below one. It has no ground of its own, so with the focus all of it is painted in `on`.
pub fn link(id: impl Into<ElementId>, text: SharedString, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    Button::new(id)
        .flex_none()
        .underline()
        .rounded(px(2.))
        .line_height(dip(16.))
        .focus_visible(move |style| style.shadow(ring(on, theme)))
        .hover(move |style| style.text_color(theme.accent))
        .accessibility_label(text.clone())
        .child(div().min_w_0().child(text))
}

/// Opens and closes what is less often needed.
pub fn fold(id: impl Into<ElementId>, name: W, open: bool, on: Hsla, cx: &App) -> Button {
    let theme = theme(cx);
    let picture = if open { Icon::Down } else { Icon::Right };
    plain(id, on, cx)
        .self_start()
        .justify_start()
        .gap(px(6.))
        .min_h(dip(32.))
        .pl(px(6.))
        .pr(px(8.))
        .aria_expanded(open)
        .accessibility_label(t(name, cx))
        .child(icon(picture, theme.text))
        .child(t(name, cx))
}

/// So far is it from the edge of a card to what is in it, with the edge itself.
const INSIDE: f32 = 16.;

pub fn card(cx: &App) -> Div {
    empty_card(theme(cx))
        .gap(px(12.))
        .pt(px(10.))
        .px(px(INSIDE - 1.))
        .pb(px(12.))
}

fn empty_card(theme: Theme) -> Div {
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
