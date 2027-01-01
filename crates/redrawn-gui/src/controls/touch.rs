//! Whether the mouse is on a control and holds it down, for what changes bit by bit then: `hover` of GPUI does so at once.
use gpui::{App, ElementId, Entity, InteractiveElement as _, IntoElement};
use gpui::{MouseButton, StatefulInteractiveElement as _, Styled as _, Window, div};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Touch {
    #[default]
    None,
    Over,
    Down,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Mouse {
    is_over: bool,
    is_down: bool,
}

/// What a control knows of the mouse from one frame to the next.
#[derive(Clone)]
pub struct Touched(Entity<Mouse>);

impl Touched {
    /// With a name of its own in what is being drawn. That of its focus will do.
    pub fn new(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Self {
        let id = ElementId::from((id.into(), "touch"));
        Self(window.use_keyed_state(id, cx, |_, _| Mouse::default()))
    }

    pub fn now(&self, cx: &App) -> Touch {
        match self.0.read(cx) {
            Mouse { is_over: false, .. } => Touch::None,
            Mouse { is_down: true, .. } => Touch::Down,
            _ => Touch::Over,
        }
    }

    fn change(&self, change: fn(&mut Mouse)) -> impl Fn(&mut App) + use<> {
        let mouse = self.0.clone();
        move |cx| {
            let old = *mouse.read(cx);
            let mut new = old;
            change(&mut new);
            if new != old {
                mouse.update(cx, |mouse, cx| {
                    *mouse = new;
                    cx.notify();
                });
            }
        }
    }

    /// Feels the mouse in all of what it is put into, which has to be `relative`. Also in what is off for now: without it
    /// nobody would see the mouse leave, and it would still be there later.
    pub fn feel(&self) -> impl IntoElement + use<> {
        let enter = self.change(|mouse| mouse.is_over = true);
        let leave = self.change(|mouse| mouse.is_over = false);
        let down = self.change(|mouse| mouse.is_down = true);
        let [up, up_out] = [(); 2].map(|_| self.change(|mouse| mouse.is_down = false));
        div()
            .id("feel")
            .absolute()
            .inset_0()
            .on_hover(move |is_over, _, cx| if *is_over { enter(cx) } else { leave(cx) })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
    }
}
