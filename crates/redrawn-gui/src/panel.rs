use crate::log::note;
use crate::theme::{Theme, dip, ui_font};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, WindowControlArea, div,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState, Redo, Undo};
use gpui_base::slider::{SliderEvent, SliderState, SliderValue};
use gpui_base::{
    Button, NumberInput, Slider, SliderIndicator, SliderThumb, SliderTrack, UndoHistory,
};

const RADIUS: f32 = 13.;
const MOST: f32 = 64.;

pub fn bind_keys(cx: &mut App) {
    // The text fields have the same keys. They pass on what they have no step for.
    cx.bind_keys([
        KeyBinding::new("ctrl-z", Undo, None),
        KeyBinding::new("ctrl-y", Redo, None),
        KeyBinding::new("ctrl-shift-z", Redo, None),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    from: f32,
    to: f32,
}

pub struct Panel {
    radius: f32,
    /// What it was before the change that is going on now.
    before: f32,
    steps: UndoHistory<Step>,
    slider: Entity<SliderState>,
    slider_focus: FocusHandle,
    fold_focus: FocusHandle,
    number: Entity<InputState>,
    name: Entity<InputState>,
    more: bool,
    sweep: bool,
    /// What the log has said last.
    noted: (&'static str, f32, Option<Theme>, String, bool),
    _subscriptions: [Subscription; 3],
}

impl Panel {
    pub fn new(sweep: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let slider = cx.new(|_| SliderState::new().max(MOST).step(1.).default_value(RADIUS));
        let number = cx.new(|cx| {
            let new = InputState::new(window, cx)
                .min(0.)
                .max(MOST as f64)
                .step(1.);
            new.default_value(RADIUS.to_string())
        });
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("例如：晚上"));
        for (field, label) in [(&number, "圓角大小"), (&name, "名稱")] {
            let named =
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into()));
            field.update(cx, |field, _| field.set_accessibility(named));
        }
        let slider_focus = cx.focus_handle().tab_stop(true);
        window.focus(&slider_focus, cx);
        let subscriptions = [
            cx.subscribe_in(&slider, window, |this, _, event, window, cx| match event {
                SliderEvent::Change(value) => this.change(value.end(), window, cx),
                SliderEvent::Release(_) => this.settle(cx),
            }),
            cx.subscribe_in(
                &number,
                window,
                |this, number, event, window, cx| match event {
                    InputEvent::Change => {
                        if let Ok(value) = number.read(cx).value().parse::<f32>()
                            && (0. ..=MOST).contains(&value)
                        {
                            this.change(value, window, cx);
                        }
                    }
                    InputEvent::Blur | InputEvent::PressEnter { .. } => {
                        this.settle(cx);
                        this.write_number(window, cx);
                    }
                    InputEvent::Focus => {}
                },
            ),
            cx.observe_global::<Theme>(|_, cx| cx.notify()),
        ];
        Self {
            radius: RADIUS,
            before: RADIUS,
            steps: UndoHistory::new(),
            slider,
            slider_focus,
            fold_focus: cx.focus_handle(),
            number,
            name,
            more: false,
            sweep,
            noted: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Takes effect at once. All changes until `settle` are one step to undo.
    fn change(&mut self, to: f32, window: &mut Window, cx: &mut Context<Self>) {
        if to == self.radius {
            return;
        }
        self.radius = to;
        if self.slider.read(cx).value() != SliderValue::Single(to) {
            self.slider
                .update(cx, |slider, cx| slider.set_value(to, window, cx));
        }
        // Not under the user's hands.
        if !self.number.focus_handle(cx).is_focused(window) {
            self.write_number(window, cx);
        }
        cx.notify();
    }

    fn settle(&mut self, cx: &mut App) {
        if self.before != self.radius {
            let (from, to) = (self.before, self.radius);
            self.steps.push(Step { from, to });
            self.before = to;
            note(|| format!("step {from} -> {to}"), cx);
        }
    }

    fn write_number(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.radius.to_string();
        if self.number.read(cx).value() != text {
            self.number
                .update(cx, |number, cx| number.set_value(text, window, cx));
        }
    }

    fn go_back(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        if let Some(step) = self.steps.undo().and_then(|steps| steps.last().copied()) {
            self.jump(step.from, window, cx);
        }
    }

    fn go_forth(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = self.steps.redo().and_then(|steps| steps.last().copied()) {
            self.jump(step.to, window, cx);
        }
    }

    fn jump(&mut self, to: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.change(to, window, cx);
        self.write_number(window, cx);
        self.before = to;
        note(|| format!("undo or redo -> {to}"), cx);
    }

    /// Focus, scale, colours and what is in the text field, when they have changed.
    fn note_changes(&mut self, theme: Theme, window: &Window, cx: &mut App) {
        let focus = [
            ("slider", self.slider_focus.clone()),
            ("number", self.number.focus_handle(cx)),
            ("name", self.name.focus_handle(cx)),
            ("fold", self.fold_focus.clone()),
        ]
        .into_iter()
        .find(|(_, handle)| handle.is_focused(window))
        .map_or("nothing", |(name, _)| name);
        let name = self.name.read(cx);
        let (text, composing) = (name.value().to_string(), name.is_composing());
        let now = (focus, window.scale_factor(), Some(theme), text, composing);
        if now != self.noted {
            let (focus, scale, _, text, composing) = &now;
            let ground = theme.ground.l;
            let line = format!(
                "focus {focus}, scale {scale}, ground {ground:.2}, name {text:?}, composing {composing}"
            );
            self.noted = now;
            note(|| line, cx);
        }
    }

    fn title_bar(&self, theme: Theme) -> impl IntoElement {
        let close = div()
            .id("close")
            .window_control_area(WindowControlArea::Close)
            .role(Role::Button)
            .aria_label("關閉")
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h_full()
            .hover(|style| style.bg(gpui::rgb(0xc42b1c)).text_color(gpui::white()))
            .child("✕");
        div()
            .flex()
            .items_center()
            .h(px(36.))
            .text_color(theme.dim)
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .pl_4()
                    .child("redrawn"),
            )
            .child(close)
    }

    fn radius_row(&self, theme: Theme, window: &Window, cx: &App) -> impl IntoElement {
        let at = relative(self.radius / MOST);
        let thumb = SliderThumb::new(&self.slider)
            .absolute()
            .left(at)
            .top(px(-7.))
            .ml(px(-9.))
            .size(px(18.))
            .rounded_full()
            .bg(theme.accent)
            .border_4()
            .border_color(theme.card)
            .shadow_sm();
        let bar = SliderIndicator::new(&self.slider)
            .relative()
            .w_full()
            .h(px(4.))
            .rounded_full()
            .bg(theme.outline)
            .child(div().h_full().w(at).rounded_full().bg(theme.accent))
            .child(thumb);
        let by_key = window.last_input_was_keyboard();
        let ringed = by_key && self.slider_focus.is_focused(window);
        let slider = Slider::new(&self.slider)
            .track_focus(&self.slider_focus)
            .accessibility_label("圓角大小")
            .flex_1()
            .px_3()
            .rounded_md()
            .border_2()
            .border_color(if ringed { theme.text } else { theme.card })
            .child(
                SliderTrack::new(&self.slider)
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .child(bar),
            );
        row("大小").child(slider).child(
            NumberInput::new(&self.number)
                .stepper(false)
                .accessibility_label("圓角大小")
                .input(Input::new(&self.number))
                .map(|field| framed(field, self.is_in(&self.number, window, cx), theme))
                .w(dip(56.)),
        )
    }

    fn name_row(&self, theme: Theme, window: &Window, cx: &App) -> impl IntoElement {
        let field = div().flex().items_center().child(Input::new(&self.name));
        let focused = self.is_in(&self.name, window, cx);
        row("名稱").child(framed(field, focused, theme).flex_1().min_w_0())
    }

    fn is_in(&self, field: &Entity<InputState>, window: &Window, cx: &App) -> bool {
        field.focus_handle(cx).is_focused(window)
    }

    fn fold(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        Button::new("more")
            .track_focus(&self.fold_focus)
            .accessibility_label("進階")
            .aria_expanded(self.more)
            .justify_start()
            .gap_2()
            .min_h(px(28.))
            .px_2()
            .rounded_md()
            .border_2()
            .border_color(theme.card)
            .focus_visible(|style| style.border_color(theme.text))
            .hover(|style| style.bg(theme.ground))
            .child(if self.more { "▾" } else { "▸" })
            .child("進階")
            .on_click(cx.listener(|this, _, _, cx| {
                this.more = !this.more;
                cx.notify();
            }))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        window.set_rem_size(px(16. * theme.text_scale));
        self.note_changes(theme, window, cx);
        if self.sweep {
            cx.on_next_frame(window, |this, window, cx| {
                let to = if this.radius >= MOST {
                    0.
                } else {
                    this.radius + 0.25
                };
                this.change(to, window, cx);
            });
        }
        let card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(theme.card)
            .child(self.radius_row(theme, window, cx))
            .child(self.name_row(theme, window, cx))
            .child(self.fold(theme, cx))
            .when(self.more, |card| {
                card.child(
                    div()
                        .pl_6()
                        .text_color(theme.dim)
                        .child("這裡之後會有曲線、SVG 路徑和 HLSL 檔。"),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .font(ui_font())
            .text_size(dip(14.))
            .line_height(dip(20.))
            .bg(theme.ground)
            .text_color(theme.text)
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forth))
            .child(self.title_bar(theme))
            .child(
                div()
                    .id("contents")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_2()
                    .p_4()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_size(dip(20.))
                            .line_height(dip(28.))
                            .child("所有視窗"),
                    )
                    .child(card)
                    .child(
                        div()
                            .text_size(dip(12.))
                            .text_color(theme.dim)
                            .child("Corner radius 圓角：視窗四角的大小，單位是 DIP。"),
                    ),
            )
    }
}

fn row(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(32.))
        .child(div().w(dip(48.)).flex_none().child(label.into()))
}

/// The look of a text field.
fn framed<T: gpui::Styled>(field: T, focused: bool, theme: Theme) -> T {
    field
        .h(dip(32.))
        .px_2()
        .rounded_md()
        .bg(theme.ground)
        .border_2()
        .border_color(if focused { theme.accent } else { theme.outline })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::System;
    use crate::theme;
    use gpui::{
        EntityInputHandler as _, Modifiers, MouseButton, TestAppContext, VisualTestContext, point,
    };
    use gpui_base::Root;

    fn open(cx: &mut TestAppContext) -> (Entity<Panel>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_base::init(cx);
            bind_keys(cx);
            let system = System {
                dark: true,
                accent: gpui::blue(),
                text_scale: 1.,
            };
            theme::set(Theme::new(system), cx);
        });
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let new = cx.new(|cx| Panel::new(false, window, cx));
            panel = Some(new.clone());
            Root::new(new, window, cx)
        });
        cx.run_until_parked();
        (panel.unwrap(), cx)
    }

    fn radius(panel: &Entity<Panel>, cx: &mut VisualTestContext) -> f32 {
        panel.read_with(cx, |panel, _| panel.radius)
    }

    #[gpui::test]
    fn a_drag_is_one_step(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        let bar = panel.read_with(cx, |panel, cx| panel.slider.read(cx).bounds());
        let at = |part: f32| point(bar.left() + bar.size.width * part, bar.center().y);
        cx.simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::default());
        for n in 50..75 {
            cx.simulate_mouse_move(at(n as f32 / 100.), MouseButton::Left, Modifiers::default());
        }
        cx.simulate_mouse_move(at(0.75), MouseButton::Left, Modifiers::default());
        assert_eq!(radius(&panel, cx), 48.);
        cx.simulate_mouse_up(at(0.75), MouseButton::Left, Modifiers::default());
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(radius(&panel, cx), RADIUS);
        cx.simulate_keystrokes("ctrl-y");
        assert_eq!(radius(&panel, cx), 48.);
    }

    #[gpui::test]
    fn keys_reach_everything(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        cx.simulate_keystrokes("right right left");
        assert_eq!(radius(&panel, cx), 14.);
        cx.simulate_keystrokes("tab ctrl-a 3 0 up");
        assert_eq!(radius(&panel, cx), 31.);
        cx.simulate_keystrokes("tab a b tab enter");
        // A button waits for the key to come up, which keystrokes never do.
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        panel.read_with(cx, |panel, cx| {
            assert_eq!(panel.name.read(cx).value(), "ab");
            assert!(panel.more);
        });
        // The typed number was one step, each of the arrows another.
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(radius(&panel, cx), 14.);
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(radius(&panel, cx), 15.);
    }

    #[gpui::test]
    fn an_input_method_composes_in_the_field(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        cx.simulate_keystrokes("tab tab");
        let name = panel.read_with(cx, |panel, _| panel.name.clone());
        let place = |name: &mut InputState, window: &mut Window, cx: &mut Context<InputState>| {
            let caret = name.selected_text_range(false, window, cx).unwrap().range;
            let field = name.input_bounds();
            name.bounds_for_range(caret, field, window, cx).unwrap()
        };
        let before = name.update_in(cx, place);
        for typed in ["ㄨ", "ㄨㄢ", "晚"] {
            name.update_in(cx, |name, window, cx| {
                name.replace_and_mark_text_in_range(None, typed, Some(1..1), window, cx);
                assert!(name.is_composing());
            });
            cx.run_until_parked();
        }
        // The list of candidates goes to the caret.
        assert!(name.update_in(cx, place).left() > before.left());
        name.update_in(cx, |name, window, cx| {
            name.replace_text_in_range(None, "晚上", window, cx);
            assert!(!name.is_composing());
            assert_eq!(name.value(), "晚上");
        });
        cx.simulate_keystrokes("ctrl-z");
        name.read_with(cx, |name, _| assert_eq!(name.value(), ""));
    }
}
