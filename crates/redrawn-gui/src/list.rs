//! The windows that can be adjusted: all, and those of each rule. In a narrow panel it is behind a button.
use crate::controls::choice::{Choices, Menu};
use crate::controls::field::finish_typing;
use crate::controls::mark::Mark;
use crate::controls::pop::{From, Popping, lid};
use crate::controls::switch::switch;
use crate::controls::{Reveal, code, has_ring, marked, raised, sheet, tip};
use crate::model::{Name, Scope};
use crate::picture::{self, Icon, icon};
use crate::state::{Redrawn, State, View};
use crate::theme::{TypeRamp as _, dip, ring, theme};
use crate::words::{W, say, t};
use crate::{names, words};
use gpui::{App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle, FontWeight, Hsla};
use gpui::{InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent};
use gpui::{MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, Role};
use gpui::{
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window,
};
use gpui::{canvas, div, point, prelude::FluentBuilder as _, px};
use gpui_base::Button;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

type Action = Box<dyn Fn(&mut Window, &mut App)>;

/// How far the mouse has to move before a rule starts dragging, so that a click still chooses it.
const DRAG_START: f32 = 4.;
/// Distance from the top or bottom edge of the list that starts scrolling while dragging.
const SCROLL_EDGE: f32 = 28.;
/// Scroll step per tick at the edge of the list, scaled by how deep the pointer is.
const SCROLL_STEP: f32 = 8.;
const SCROLL_TICK: Duration = Duration::from_millis(16);

/// By the row of a rule.
type Places = Rc<RefCell<Vec<Bounds<Pixels>>>>;

struct Drag {
    from: usize,
    start: Point<Pixels>,
    at: Point<Pixels>,
    active: bool,
    /// Where it would go, in `0..=rule_count`: above the row `slot`, or below the last one.
    slot: usize,
    /// Snapshot of rule expressions when the drag began; any change cancels it.
    rules: Vec<String>,
    scrolling: Option<Task<()>>,
}

/// The row of a rule, or the rule of a row. What wins is on top here, and comes last in the file.
fn turned(i: usize, count: usize) -> usize {
    count.saturating_sub(i + 1)
}

fn rule_expressions(model: &crate::model::Model) -> Vec<String> {
    (0..model.rule_count())
        .map(|i| model.expression(i))
        .collect()
}

/// The mouse on any part of a rule shows its button.
fn row_group(rule: usize) -> SharedString {
    format!("rule {rule}").into()
}

/// Remembers where the row is that this is put into.
fn measure(places: Places, row: usize) -> impl IntoElement {
    let keep = move |bounds, _: &mut Window, _: &mut App| {
        if let Some(place) = places.borrow_mut().get_mut(row) {
            *place = bounds;
        }
    };
    canvas(keep, |_, _, _, _| {}).absolute().inset_0()
}

pub struct List {
    state: Entity<State>,
    pub focus: FocusHandle,
    button: FocusHandle,
    add_focus: FocusHandle,
    pick_focus: FocusHandle,
    power: FocusHandle,
    pub gear: FocusHandle,
    sheet_focus: FocusHandle,
    on_add: Action,
    on_pick: Action,
    on_settings: Action,
    scroll: ScrollHandle,
    reveal: Reveal,
    /// What was brought into sight last.
    seen: Scope,
    /// How the user came to that.
    came: Option<u64>,
    mark: Mark,
    /// Whether it hides behind its button, and if so, whether that has opened it.
    pub is_narrow: bool,
    pub is_open: bool,
    /// Whether what is below the rules scrolls away with them, as there is too little room.
    pub scrolls_all: bool,
    /// Where the button is that it hides behind.
    button_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// What had the focus in the last frame.
    focused: Option<FocusHandle>,
    popping: Popping,
    drag: Option<Drag>,
    /// Ignores the click that follows a finished or cancelled drag on the same mouse release.
    suppress_click: bool,
    cancelled_drag: bool,
    rule_bounds: Places,
    /// Of the buttons at the right of rules.
    more_bounds: Places,
    /// What can be done with a rule.
    more: Entity<Menu>,
}

impl List {
    pub fn new(
        state: &Entity<State>,
        more: Choices,
        (on_add, on_pick, on_settings): (
            impl Fn(&mut Window, &mut App) + 'static,
            impl Fn(&mut Window, &mut App) + 'static,
            impl Fn(&mut Window, &mut App) + 'static,
        ),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let sheet_focus = cx.focus_handle();
        cx.on_focus_out(&sheet_focus, window, |this, _, _, cx| {
            if this.is_open {
                this.is_open = false;
                cx.notify();
            }
        })
        .detach();
        cx.observe(state, |this, state, cx| {
            let cancel = this.drag.as_ref().is_some_and(|drag| {
                let state = state.read(cx);
                state.is_locked() || rule_expressions(state.model()) != drag.rules
            });
            if cancel {
                this.cancel_drag(cx);
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_drag(cx);
            }
        })
        .detach();
        let menu = cx.new(|cx| Menu::new(more, window, cx).without_button(&focus));
        Self {
            state: state.clone(),
            focus,
            button: cx.focus_handle(),
            add_focus: cx.focus_handle(),
            pick_focus: cx.focus_handle(),
            power: cx.focus_handle(),
            gear: cx.focus_handle(),
            sheet_focus,
            on_add: Box::new(on_add),
            on_pick: Box::new(on_pick),
            on_settings: Box::new(on_settings),
            scroll: ScrollHandle::new(),
            reveal: Reveal::default(),
            seen: Scope::All,
            came: None,
            mark: Mark::default(),
            is_narrow: false,
            is_open: false,
            scrolls_all: false,
            button_bounds: Rc::default(),
            focused: None,
            popping: Popping::default(),
            drag: None,
            suppress_click: false,
            cancelled_drag: false,
            rule_bounds: Rc::default(),
            more_bounds: Rc::default(),
            more: menu,
        }
    }

    pub fn pick_focus_handle(&self) -> FocusHandle {
        if self.is_narrow {
            self.button.clone()
        } else {
            self.pick_focus.clone()
        }
    }

    pub fn gear_focus_handle(&self) -> FocusHandle {
        if self.is_narrow {
            self.button.clone()
        } else {
            self.gear.clone()
        }
    }

    pub fn scope_focus_handle(&self) -> FocusHandle {
        if self.is_narrow {
            self.button.clone()
        } else {
            self.focus.clone()
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.active)
    }

    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            if drag.active {
                self.cancelled_drag = true;
            }
            cx.notify();
        }
    }

    fn slot_at(&self, y: Pixels) -> usize {
        let boxes = self.rule_bounds.borrow();
        boxes
            .iter()
            .position(|bounds| y < bounds.center().y)
            .unwrap_or(boxes.len())
    }

    fn scroll_delta(&self, y: Pixels) -> Pixels {
        let view = self.scroll.bounds();
        let max = self.scroll.max_offset().y;
        if view.size.height <= px(0.) || max <= px(0.) {
            return px(0.);
        }
        let edge = px(SCROLL_EDGE);
        let current = self.scroll.offset().y;
        if y < view.top() + edge && current < px(0.) {
            let depth = ((view.top() + edge - y) / edge).clamp(0.25, 1.5);
            px(SCROLL_STEP * depth)
        } else if y > view.bottom() - edge && current > -max {
            let depth = ((y - (view.bottom() - edge)) / edge).clamp(0.25, 1.5);
            px(-SCROLL_STEP * depth)
        } else {
            px(0.)
        }
    }

    fn update_scroll(&mut self, cx: &mut Context<Self>) {
        let Some(y) = self.drag.as_ref().filter(|d| d.active).map(|d| d.at.y) else {
            return;
        };
        let wants = self.scroll_delta(y) != px(0.);
        let has = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.scrolling.is_some());
        match (wants, has) {
            (true, false) => {
                let task = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(SCROLL_TICK).await;
                        let more = this
                            .update(cx, |this, cx| this.step_scroll(cx))
                            .unwrap_or(false);
                        if !more {
                            break;
                        }
                    }
                });
                if let Some(drag) = &mut self.drag {
                    drag.scrolling = Some(task);
                }
            }
            (false, true) => {
                if let Some(drag) = &mut self.drag {
                    drag.scrolling = None;
                }
            }
            _ => {}
        }
    }

    fn step_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(y) = self.drag.as_ref().filter(|d| d.active).map(|d| d.at.y) else {
            return false;
        };
        let by = self.scroll_delta(y);
        if by == px(0.) {
            if let Some(drag) = &mut self.drag {
                drag.scrolling = None;
            }
            return false;
        }
        let old = self.scroll.offset().y;
        let max = self.scroll.max_offset().y;
        let to = (old + by).clamp(-max, px(0.));
        let actual = to - old;
        if actual == px(0.) {
            if let Some(drag) = &mut self.drag {
                drag.scrolling = None;
            }
            return false;
        }
        self.scroll.set_offset(point(px(0.), to));
        // Shift cached item boxes by the same amount so the drop line follows at once.
        for bounds in self.rule_bounds.borrow_mut().iter_mut() {
            bounds.origin.y += actual;
        }
        let slot = self.slot_at(y);
        if let Some(drag) = &mut self.drag {
            drag.slot = slot;
        }
        cx.notify();
        true
    }

    fn drag_start(&mut self, rule: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.suppress_click = false;
        self.cancelled_drag = false;
        let state = self.state.read(cx);
        if self.is_narrow || state.is_locked() || state.model().rule_count() <= 1 {
            return;
        }
        self.drag = Some(Drag {
            from: rule,
            start: event.position,
            at: event.position,
            active: false,
            slot: turned(rule, state.model().rule_count()),
            rules: rule_expressions(state.model()),
            scrolling: None,
        });
    }

    fn drag_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.cancel_drag(cx);
            return;
        }
        drag.at = event.position;
        if !drag.active {
            let moved = event.position - drag.start;
            if moved.x.as_f32().hypot(moved.y.as_f32()) < DRAG_START {
                return;
            }
            drag.active = true;
        }
        let slot = self.slot_at(event.position.y);
        if let Some(drag) = &mut self.drag {
            drag.slot = slot;
        }
        self.update_scroll(cx);
        cx.notify();
    }

    fn drag_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cancelled = std::mem::take(&mut self.cancelled_drag);
        let drag = self.drag.take();
        let active = drag.as_ref().is_some_and(|drag| drag.active);
        if active || cancelled {
            self.suppress_click = true;
            let this = cx.weak_entity();
            window.defer(cx, move |_, cx| {
                let _ = this.update(cx, |this, _| this.suppress_click = false);
            });
        }
        let Some(drag) = drag.filter(|drag| drag.active) else {
            return;
        };
        let count = self.state.read(cx).model().rule_count();
        let to = if drag.slot > turned(drag.from, count) {
            drag.slot - 1
        } else {
            drag.slot
        };
        let to = turned(to, count);
        if to != drag.from {
            finish_typing(cx);
            self.state
                .update(cx, |state, cx| state.move_rule(drag.from, to, cx));
        } else {
            self.select(Scope::Rule(drag.from), cx);
        }
        cx.notify();
    }

    fn drag_listener(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let its = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = its.update(cx, |this, cx| this.drag_move(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = this.update(cx, |this, cx| this.drag_end(window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn open(&mut self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = is_open;
        self.reveal.ask();
        let to = if is_open { &self.focus } else { &self.button };
        to.focus(window, cx);
        cx.notify();
    }

    fn select(&mut self, scope: Scope, cx: &mut Context<Self>) {
        // What is still being typed is for the windows that it was typed for.
        finish_typing(cx);
        self.state.update(cx, |state, cx| state.select(scope, cx));
    }

    /// Opens the menu of a rule, which is the same as that beside the name of what is chosen.
    fn act_on(
        &mut self,
        rule: usize,
        at: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_dragging() || self.state.read(cx).is_locked() {
            return;
        }
        self.select(Scope::Rule(rule), cx);
        self.more
            .update(cx, |menu, cx| menu.open_at(at, window, cx));
    }

    /// At the right of a rule, when the mouse is on it or it is chosen.
    fn more_button(&self, rule: usize, row: usize, is_chosen: bool, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let places = self.more_bounds.clone();
        let hover = theme.ground.blend(theme.hover).blend(theme.hover);
        let button = div()
            .id("more")
            .debug_selector(|| format!("more {}", rule + 1))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(dip(28.))
            .rounded(px(4.))
            .hover(move |style| marked(style.bg(hover), theme))
            .when(!is_chosen, |it| {
                it.invisible()
                    .group_hover(row_group(rule), |style| style.visible())
            })
            // It would cover the menu.
            .when(!self.more.read(cx).is_open(), |it| {
                it.tooltip(tip(t(W::More, cx)))
            })
            .child(measure(places.clone(), row))
            .child(icon(Icon::More, theme.text))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let at = places.borrow().get(row).copied();
                this.act_on(rule, at.unwrap_or_default(), window, cx);
            }));
        // The rule is neither chosen nor dragged by it.
        div()
            .flex_none()
            .mr(px(-4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(button)
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if key == "escape" && !mods.modified() && self.is_dragging() {
            cx.stop_propagation();
            self.cancel_drag(cx);
            return;
        }
        let alt_only = mods.alt && !mods.control && !mods.shift && !mods.platform && !mods.function;
        let shows_ring = self.state.read(cx).view() == View::Pages;
        if alt_only && matches!(key, "up" | "down") {
            cx.stop_propagation();
            if shows_ring && let Scope::Rule(i) = self.state.read(cx).scope() {
                let to = if key == "up" {
                    Some(i + 1)
                } else {
                    i.checked_sub(1)
                };
                if let Some(to) = to {
                    finish_typing(cx);
                    self.state
                        .update(cx, |state, cx| state.move_rule(i, to, cx));
                }
            }
            return;
        }
        let is_shift = mods.shift && !mods.alt && !mods.control && !mods.platform;
        if (key == "menu" && !mods.modified()) || (key == "f10" && is_shift) {
            if !self.is_narrow
                && shows_ring
                && let Scope::Rule(i) = self.state.read(cx).scope()
            {
                cx.stop_propagation();
                let row = turned(i, self.state.read(cx).model().rule_count());
                let at = self.more_bounds.borrow().get(row).copied();
                self.act_on(i, at.unwrap_or_default(), window, cx);
            }
            return;
        }
        if mods.modified() {
            return;
        }
        if key == "delete" {
            if shows_ring && let Scope::Rule(i) = self.state.read(cx).scope() {
                cx.stop_propagation();
                finish_typing(cx);
                self.state.update(cx, |state, cx| state.remove_rule(i, cx));
            }
            return;
        }
        let state = self.state.read(cx);
        let last = state.model().rule_count();
        let at = match state.scope() {
            Scope::All => 0,
            Scope::Rule(i) => turned(i, last) + 1,
        };
        let to = match key {
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" | "escape" if self.is_open => {
                cx.stop_propagation();
                return self.open(false, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        let rule = to.checked_sub(1).map(|row| turned(row, last));
        self.select(rule.map_or(Scope::All, Scope::Rule), cx);
    }

    /// The picture, the name and how many windows it is for.
    fn line(&self, scope: Scope, cx: &App) -> Div {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let (look, of) = state.model().picture(scope, state.desk(), theme.dark);
        let (name, is_text) = name(scope, state, cx);
        let count = match scope {
            Scope::All => None,
            Scope::Rule(i) => state.windows_of(i).map(|all| match all.len() {
                0 => t(W::NoWindow, cx),
                1 => t(W::OneWindow, cx),
                n => say(W::Windows, &[("count", &n.to_string())], cx),
            }),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .child(picture::window(look, of.dark, theme.shades))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .when(is_text, code)
                            .child(name),
                    )
                    .children(
                        count.map(|count| div().caption().text_color(theme.dim).child(count)),
                    ),
            )
    }

    fn item(
        &self,
        scope: Scope,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.read(cx);
        let count = state.model().rule_count();
        let is_chosen = state.scope() == scope && state.view() == View::Pages;
        let (name, _) = name(scope, state, cx);
        let rule_index = match scope {
            Scope::Rule(i) => Some(i),
            Scope::All => None,
        };
        let drag = self.drag.as_ref().filter(|drag| drag.active);
        let is_dragged = rule_index.is_some_and(|i| drag.is_some_and(|d| d.from == i));
        let row = rule_index.map(|i| turned(i, count));
        let drop_top = row.is_some_and(|row| drag.is_some_and(|d| d.slot == row));
        let drop_bottom =
            row.is_some_and(|row| drag.is_some_and(|d| d.slot == count && row + 1 == count));
        let drop_line = |is_top: bool| {
            div()
                .debug_selector(|| "drop line".into())
                .absolute()
                .left(px(4.))
                .right(px(4.))
                .when(is_top, |line| line.top(px(-2.)))
                .when(!is_top, |line| line.bottom(px(-2.)))
                .h(px(2.))
                .rounded(px(1.))
                .bg(theme.accent)
        };
        let in_list = rule_index.zip(row).filter(|_| !self.is_narrow);
        let measure = in_list.map(|(_, row)| measure(self.rule_bounds.clone(), row));
        let is_free = drag.is_none() && !state.is_locked();
        let more = in_list.filter(|_| is_free);
        let more = more.map(|(i, row)| self.more_button(i, row, is_chosen, cx));
        let id = rule_index.map_or(0, |i| i + 1);
        let on = if self.is_narrow {
            theme.flyout
        } else {
            theme.ground
        };
        let hover = on.blend(theme.hover);
        div()
            .id(id)
            .debug_selector(|| format!("scope {id}"))
            .role(Role::ListBoxOption)
            .aria_label(name)
            .aria_selected(is_chosen)
            .aria_position_in_set(row.map_or(1, |row| row + 2))
            .aria_size_of_set(count + 1)
            .relative()
            .flex_none()
            .px(px(8.))
            .py(px(6.))
            .min_h(px(48.))
            .flex()
            .items_center()
            .mb(px(2.))
            .rounded(px(4.))
            .hover(move |style| marked(style.bg(hover), theme))
            .when(is_chosen, |item| {
                let item = marked(item.bg(hover), theme);
                let item = item.aria_active_descendant().child(self.mark.target());
                item.when(!self.has_low_focus(window), |item| {
                    item.child(self.reveal.draw(&self.scroll))
                })
                .when(has_ring(&self.focus, window), |item| {
                    item.shadow(ring(theme.ground, theme)[..1].to_vec())
                })
            })
            .when(is_dragged, |item| {
                marked(item.bg(hover).opacity(0.6), theme)
            })
            .children(measure)
            .child(self.line(scope, cx).flex_1())
            .children(more)
            .when(drop_top, |item| item.child(drop_line(true)))
            .when(drop_bottom, |item| item.child(drop_line(false)))
            .when_some(in_list, |item, (i, _)| {
                item.group(row_group(i))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, _, cx| this.drag_start(i, event, cx)),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                            let at = Bounds::new(event.position, Default::default());
                            this.act_on(i, at, window, cx);
                        }),
                    )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if std::mem::take(&mut this.suppress_click) {
                    return;
                }
                this.select(scope, cx);
                if this.is_narrow {
                    this.open(false, window, cx);
                }
            }))
    }

    fn all(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let count = self.state.read(cx).model().rule_count();
        if !self.is_narrow {
            for places in [&self.rule_bounds, &self.more_bounds] {
                places.borrow_mut().resize(count, Bounds::default());
            }
        }
        let order = (count > 1).then(|| {
            div()
                .caption()
                .text_color(theme.dim)
                .child(t(W::HigherWin, cx))
        });
        let head = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .items_baseline()
            .gap_x(px(8.))
            .px(px(8.))
            .pt(px(14.))
            .pb(px(6.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(W::Rules, cx)),
            )
            .children(order);
        // With a mistake in the file, nobody knows whether it has some.
        let none = (count == 0 && !self.state.read(cx).is_locked()).then(|| {
            div()
                .debug_selector(|| "no rules".into())
                .flex_none()
                .px(px(8.))
                .text_color(theme.dim)
                .child(t(W::NoRules, cx))
        });
        let mark = self.mark.draw(&self.scroll, window, cx);
        let list_ring = self.state.read(cx).view() != View::Pages && has_ring(&self.focus, window);
        div()
            .id("list")
            .role(Role::ListBox)
            .aria_label(t(W::Scopes, cx))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .map(|list| match self.scrolls_all {
                true => list.flex_none(),
                false => list
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex_initial()
                    .min_h_0(),
            })
            .w_full()
            .rounded(px(4.))
            .when(list_ring, |list| {
                list.shadow(ring(theme.ground, theme)[..1].to_vec())
            })
            // Room for the frame of the focus.
            .p(px(4.))
            .child(self.item(Scope::All, window, cx))
            .child(head)
            .children(none)
            .children(
                (0..count)
                    .rev()
                    .map(|i| self.item(Scope::Rule(i), window, cx)),
            )
            .child(mark)
    }

    /// Both ways to a new rule: by saying what it is for, and by a window that is open.
    fn add_buttons(
        &self,
        on: Hsla,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_locked = self.state.read(cx).is_locked();
        let button = |id, name, picture| self.low_button(id, name, picture, is_locked, on, cx);
        let add = button("add rule", W::AddRule, Icon::Plus)
            .relative()
            .children(self.reveals(&self.add_focus, window));
        let pick = button("add from window", W::AddFromWindow, Icon::Window)
            .relative()
            .children(self.reveals(&self.pick_focus, window));
        div()
            .flex()
            .flex_col()
            .pt(px(4.))
            .child(
                add.track_focus(&self.add_focus)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close(cx);
                        (this.on_add)(window, cx);
                    })),
            )
            .child(pick.track_focus(&self.pick_focus).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close(cx);
                    (this.on_pick)(window, cx);
                },
            )))
    }

    /// Whether one of what is below the rules has the focus.
    fn has_low_focus(&self, window: &Window) -> bool {
        let all = [&self.add_focus, &self.pick_focus, &self.power, &self.gear];
        all.iter().any(|focus| focus.is_focused(window))
    }

    /// To be put into one of them, so that the keyboard brings it into sight.
    fn reveals(&self, focus: &FocusHandle, window: &Window) -> Option<impl IntoElement + use<>> {
        (self.scrolls_all && focus.is_focused(window)).then(|| self.reveal.draw(&self.scroll))
    }

    /// What is for the panel and redrawn as a whole, below everything else as the footer of NavigationView in WinUI.
    fn foot(
        &self,
        on: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let state = self.state.clone();
        let now = state.read(cx);
        let status = match now.redrawn() {
            Redrawn::Here(status) => Some(status.on),
            _ => None,
        };
        // It is on its way as soon as the user has asked for it.
        let is_on = status == Some(true) || now.is_starting();
        let is_off = status.is_none() && !now.can_start();
        let is_open = now.view() == View::Settings;
        let name = t(W::Power, cx);
        let power = switch(name.clone(), (is_on, is_off), on, &self.power, window, cx)
            .debug_selector(|| "power".into())
            .flex_none()
            .on_change(move |on, _, _, cx| match status {
                Some(_) => state.read(cx).power(on),
                None => state.update(cx, |state, cx| state.start(cx)),
            });
        // Below its name if there is no room beside that.
        let power = div()
            .relative()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(8.))
            .min_h(dip(36.))
            .px(px(8.))
            .py(px(6.))
            .child(
                div()
                    .debug_selector(|| "power name".into())
                    .max_w_full()
                    .child(name),
            )
            .child(power)
            .children(self.reveals(&self.power, window));
        let hover = on.blend(theme.hover);
        // As high as the one of NavigationView.
        let bar = is_open.then(|| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(div().w(px(3.)).h(px(16.)).rounded(px(2.)).bg(theme.accent))
        });
        let gear = self
            .low_button("gear", W::Settings, Icon::Gear, false, on, cx)
            .track_focus(&self.gear)
            .relative()
            .aria_selected(is_open)
            .when(is_open, |gear| marked(gear.bg(hover), theme))
            .children(bar)
            .children(self.reveals(&self.gear, window))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close(cx);
                (this.on_settings)(window, cx);
            }));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(4.))
            .child(power)
            .child(gear)
    }

    /// All that scrolls, and what stays below it.
    fn parts(
        &self,
        on: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let line = |part: Div| match self.is_narrow {
            true => part.border_t_1().border_color(theme(cx).line),
            false => part,
        };
        let (add, foot) = (line(div()), line(div()));
        let low = |part: Div| part.flex_none().px(px(4.)).pb(px(4.));
        let add = low(add).child(self.add_buttons(on, window, cx));
        let foot = low(foot).child(self.foot(on, window, cx));
        let all = div()
            .id("parts")
            .flex()
            .flex_col()
            .min_h_0()
            .when(!self.is_narrow, |all| all.flex_1())
            .when(self.scrolls_all, |all| {
                all.track_scroll(&self.scroll).overflow_y_scroll()
            });
        all.child(self.all(window, cx))
            .child(add)
            .when(!self.is_narrow, |all| all.child(div().flex_1()))
            .child(foot)
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.is_open = false;
        cx.notify();
    }

    fn low_button(
        &self,
        id: &'static str,
        name: W,
        picture: Icon,
        is_off: bool,
        on: Hsla,
        cx: &App,
    ) -> Button {
        let theme = theme(cx);
        let label = t(name, cx);
        Button::new(id)
            .debug_selector(move || id.into())
            .accessibility_label(label.clone())
            .disabled(is_off)
            .when(is_off, |button| button.opacity(0.45))
            .flex()
            .flex_none()
            .items_center()
            .justify_start()
            .gap(px(8.))
            .w_full()
            .min_h(dip(36.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(4.))
            .line_height(dip(20.))
            .hover(move |style| marked(style.bg(on.blend(theme.hover)), theme))
            .focus_visible(move |style| style.shadow(ring(on, theme)))
            .child(icon(picture, theme.text))
            .child(div().flex_1().min_w_0().text_left().child(label))
    }

    /// What stands for the list in a narrow panel.
    fn button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let scope = self.state.read(cx).scope();
        let (name, _) = name(scope, self.state.read(cx), cx);
        raised(Button::new("scope"), theme.ground, theme)
            .debug_selector(|| "scope".into())
            .track_focus(&self.button)
            .accessibility_label(say(
                W::Says,
                &[("label", &t(W::Scopes, cx)), ("value", &name)],
                cx,
            ))
            .aria_expanded(self.is_open)
            .relative()
            .w_full()
            .justify_between()
            .gap(px(8.))
            .min_h(px(48.))
            .pl(px(9.))
            .pr(px(11.))
            .py(px(7.))
            .line_height(dip(20.))
            .focus_visible(move |style| style.shadow(ring(theme.ground, theme)))
            .on_click(cx.listener(|this, _, window, cx| this.open(!this.is_open, window, cx)))
            .child(self.line(scope, cx).flex_1())
            .child(icon(Icon::Down, theme.text))
            .child({
                let place = self.button_bounds.clone();
                canvas(move |it, _, _| place.set(it), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
            })
    }
}

/// And whether it is a text as in the file.
pub fn name(scope: Scope, state: &State, cx: &App) -> (SharedString, bool) {
    let Scope::Rule(i) = scope else {
        return (words::t(W::All, cx), false);
    };
    match state.model().rules().get(i) {
        Some(rule) => {
            let is_text = matches!(rule.name, Name::Text(_));
            (names::rule(&rule.name, cx), is_text)
        }
        None => Default::default(),
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Also when an undo has changed it.
        let (scope, came, count, is_locked) = {
            let state = self.state.read(cx);
            let came = state.came().map(|(seq, _)| seq);
            let count = state.model().rule_count();
            (state.scope(), came, count, state.is_locked())
        };
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| self.is_narrow || is_locked || drag.from >= count)
        {
            self.drag = None;
        }
        if scope != self.seen {
            self.seen = scope;
            self.reveal.ask();
            // Not when a rule has only got another place, or after an undo.
            self.mark.go_on(came != self.came && !self.is_narrow);
        }
        self.came = came;
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if self.scrolls_all && self.has_low_focus(window) && window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        if !self.is_narrow {
            let ground = theme(cx).ground;
            return div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(184.))
                .h_full()
                .pl(px(4.))
                .pb(px(4.))
                .child(self.parts(ground, window, cx))
                .child(self.drag_listener(cx))
                .child(self.more.clone());
        }
        let is_open = self.is_open;
        let popped = self.popping.sample(is_open, From::Above, window, cx);
        // All that there is below the button, as more would be outside of the panel.
        let high = window.viewport_size().height;
        let room = (high - self.button_bounds.get().bottom() - px(12.)).max(high * 0.3);
        let list = popped.map(|popped| {
            let theme = theme(cx);
            let sheet = sheet("rules", cx)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        this.open(false, window, cx);
                    }
                }))
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    // Not while it goes away.
                    if this.is_open {
                        this.open(false, window, cx);
                    }
                }))
                .occlude()
                .max_h(room)
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(self.parts(theme.flyout, window, cx));
            let place = div().absolute().top_full().left_0().right_0().mt(px(4.));
            // It is not to be used while it goes away.
            let lid = (!is_open).then(|| div().absolute().inset_0().occlude());
            let place = place.child(popped.draw(sheet)).children(lid);
            gpui::deferred(place).with_priority(1)
        });
        div()
            .relative()
            .track_focus(&self.sheet_focus)
            .flex()
            .flex_col()
            .flex_none()
            .mx(px(12.))
            .mb(px(8.))
            .child(self.button(cx))
            .children(is_open.then(|| lid(window)))
            .children(list)
    }
}
