//! A button whose ground gets to another colour bit by bit, as that of Button in WinUI, which has a BrushTransition. Lists,
//! menus and cards have none and change at once.
use super::touch::{Touch, Touched};
use super::way;
use gpui::{AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement};
use gpui::{Interactivity, IntoElement, ParentElement, RenderOnce, SharedString};
use gpui::{StatefulInteractiveElement, StyleRefinement, Styled, Window};
use gpui_base::motion::transition;

/// What lies below what is in it. None of them has to be seen through.
#[derive(Clone, Copy)]
pub struct Grounds {
    /// None if it is seen as a button only under the mouse.
    pub still: Option<Hsla>,
    pub over: Hsla,
    pub down: Hsla,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    base: gpui_base::Button,
    grounds: Grounds,
    is_off: bool,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, grounds: Grounds) -> Self {
        let id = id.into();
        Self {
            base: gpui_base::Button::new(id.clone()),
            id,
            grounds,
            is_off: false,
        }
    }

    fn with(self, change: impl FnOnce(gpui_base::Button) -> gpui_base::Button) -> Self {
        Self {
            base: change(self.base),
            ..self
        }
    }

    pub fn grounds(self, grounds: Grounds) -> Self {
        Self { grounds, ..self }
    }

    pub fn disabled(self, is_off: bool) -> Self {
        let new = self.with(|base| base.disabled(is_off));
        Self { is_off, ..new }
    }

    pub fn accessibility_label(self, label: impl Into<SharedString>) -> Self {
        self.with(|base| base.accessibility_label(label))
    }

    pub fn track_focus(self, focus: &FocusHandle) -> Self {
        self.with(|base| base.track_focus(focus))
    }

    pub fn on_click(self, act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.with(|base| base.on_click(act))
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }

    fn hover(self, change: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.with(|base| base.hover(change))
    }
}

impl StatefulInteractiveElement for Button {}

impl ParentElement for Button {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(children);
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let touched = Touched::new(self.id.clone(), window, cx);
        let touch = match self.is_off {
            true => Touch::None,
            false => touched.now(cx),
        };
        let mut lit = |what: &'static str, is_lit: bool| {
            let id = ElementId::from((self.id.clone(), what));
            let to = if is_lit { 1. } else { 0. };
            transition(id, to, way(83, [0., 0., 1., 1.]), window, cx)
        };
        let over = lit("over", touch != Touch::None);
        let down = lit("down", touch == Touch::Down);
        let Grounds {
            still,
            over: lighter,
            down: darker,
        } = self.grounds;
        // Without a ground of its own it comes and goes as a whole.
        let (ground, seen) = match still {
            Some(still) => (still.blend(lighter.opacity(over)), 1.),
            None => (lighter, over),
        };
        let ground = ground.blend(darker.opacity(down)).opacity(seen);
        self.base.relative().bg(ground).child(touched.feel())
    }
}
