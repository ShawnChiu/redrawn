//! The panel as a whole: its title bar, the list, and the tabs with their pages.
use crate::add::Add;
use crate::condition::Condition;
use crate::controls::arrival::Arrival;
use crate::controls::field::finish_typing;
use crate::controls::{press, silent_icon_button, tip_below};
use crate::head::{Head, PAGES, more};
use crate::list::List;
use crate::model::{Form, Match, Page};
use crate::notices::Notices;
use crate::pages::Sheet;
use crate::picture::{Icon, Logo};
use crate::settings::Settings;
use crate::state::{Came, State, View};
use crate::theme::{Theme, TypeRamp as _, dip, theme, ui_font};
use crate::window::{LOGO, LOGO_LEFT};
use crate::words::{ActiveLocale, W, say, t};
use crate::{names, window};
use gpui::{AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement};
use gpui::{ClickEvent, Hsla};
use gpui::{InteractiveElement as _, KeyBinding, KeyDownEvent, ParentElement as _, Render, Role};
use gpui::{SharedString, StatefulInteractiveElement as _, Styled as _, Window, WindowControlArea};
use gpui::{div, img, prelude::FluentBuilder as _, px};
use gpui_base::Button;
use gpui_base::input::{Redo, Undo};
use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE};

/// A panel that is not so wide has no room for the list.
const NARROW: f32 = 480.;
/// One that is not so high has little for what does not scroll.
const LOW: f32 = 500.;
/// The title bar, in DIP. That of WinUI is 32 high, or 48 with something in it to press.
const TITLE: f32 = 48.;
/// The buttons of every window. In the settings of Windows, too, they stay as high as in a low title bar.
const CAPTION: f32 = 32.;
/// Room for "redrawn" and what is between it and the icon. Without that, only the icon is there.
const NAME: f32 = 72.;
/// Kept free beside them, to take hold of the window: TitleBarMinDragRegionWidth.
const HOLD: f32 = 48.;
/// All of the title bar but the name: the icon and what is beside it, two buttons, what is kept free, and three of 46.
const BAR: f32 = LOGO_LEFT + LOGO + 8. + 2. * 44. + HOLD + 3. * 46.;
/// How much is seen of the title bar while another window has the focus: TitleBarDeactivatedOpacity.
const INACTIVE: f32 = 0.5;

/// How narrow the panel can be made, in DIP. Windows can put one that needs no more than this beside others in all of its
/// snap layouts.
pub const LEAST_WIDTH: f32 = 330.;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-z", Undo, None),
        KeyBinding::new("ctrl-y", Redo, None),
        KeyBinding::new("ctrl-shift-z", Redo, None),
    ]);
}

pub struct Panel {
    state: Entity<State>,
    list: Entity<List>,
    head: Entity<Head>,
    notices: Entity<Notices>,
    add: Entity<Add>,
    condition: Entity<Condition>,
    settings: Entity<Settings>,
    sheets: Vec<Entity<Sheet>>,
    /// Has the focus when nothing else has, so that keys are still heard.
    focus: FocusHandle,
    logo: Logo,
    /// The page that was shown last.
    seen: Page,
}

impl Panel {
    pub fn new(state: Entity<State>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let on_add = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |panel, cx| panel.add_rule(window, cx));
        };
        let weak = cx.weak_entity();
        let on_pick = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |panel, cx| panel.start_adding(window, cx));
        };
        let looks = PAGES.iter().filter(|(page, _)| *page != Page::Condition);
        let sheets = looks.map(|(page, _)| cx.new(|cx| Sheet::new(&state, *page, window, cx)));
        let sheets = sheets.collect();
        let focus = cx.focus_handle();
        let more = more(&state);
        let weak = cx.weak_entity();
        let on_settings = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |panel, cx| panel.open_settings(window, cx));
        };
        let ways = (on_add, on_pick, on_settings);
        let list = cx.new(|cx| List::new(&state, more, ways, window, cx));
        let head = cx.new(|cx| Head::new(&state, window, cx));
        let its = list.clone();
        let settings = cx.new(|cx| {
            let on_leave = move |window: &mut Window, cx: &mut App| {
                its.read(cx).gear_focus_handle().focus(window, cx);
            };
            Settings::new(&state, on_leave, window, cx)
        });
        let leave_list = list.clone();
        let added_list = list.clone();
        let add = cx.new(|cx| {
            Add::new(
                &state,
                move |window, cx| leave_list.read(cx).pick_focus_handle().focus(window, cx),
                move |window, cx| added_list.read(cx).scope_focus_handle().focus(window, cx),
                window,
                cx,
            )
        });
        let condition = cx.new(|cx| Condition::new(&state, window, cx));
        list.read(cx).focus.clone().focus(window, cx);
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        cx.observe_global::<ActiveLocale>(|_, cx| cx.notify())
            .detach();
        cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx))
            .detach();
        let (its, saves) = (state.clone(), state.clone());
        window.on_window_should_close(cx, move |_, cx| {
            finish_typing(cx);
            saves.update(cx, |state, cx| state.save_at_last(cx));
            true
        });
        Self {
            state,
            list,
            head,
            logo: Logo::default(),
            notices: cx.new(|_| Notices::new(&its)),
            add,
            condition,
            settings,
            sheets,
            focus,
            seen: Page::Shape,
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.travel(State::undo, cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.travel(State::redo, cx);
    }

    fn travel(&mut self, go: fn(&mut State, &mut Context<State>), cx: &mut Context<Self>) {
        // What is not a value yet is undone in its field.
        if finish_typing(cx) {
            cx.stop_propagation();
            self.state.update(cx, go);
        }
    }

    /// It is there at once, as all that is done here, and the user says next what it is for.
    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        let every = Match::Form(Form::default());
        if self.state.update(cx, |state, cx| state.add_rule(every, cx)) {
            self.state.update(cx, |state, cx| {
                state.turn_to(Page::Condition, cx);
                state.come(Came::FromBelow);
            });
            self.condition
                .update(cx, |condition, cx| condition.begin(window, cx));
        }
    }

    fn start_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        self.add.update(cx, |add, cx| add.enter(window, cx));
    }

    #[cfg(test)]
    pub fn list(&self) -> Entity<List> {
        self.list.clone()
    }

    #[cfg(test)]
    pub fn condition(&self) -> Entity<Condition> {
        self.condition.clone()
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        if self.state.read(cx).view() != View::Settings {
            self.settings
                .update(cx, |settings, cx| settings.enter(window, cx));
        }
    }

    fn title_bar(
        &mut self,
        has_name: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let seen = match window.is_window_active() {
            true => 1.,
            false => INACTIVE,
        };
        let logo = self.logo.at(window.scale_factor(), cx);
        let (larger, name, does) = match window.is_maximized() {
            true => ("\u{e923}", W::Restore, SC_RESTORE),
            false => ("\u{e922}", W::Maximise, SC_MAXIMIZE),
        };
        let caption = [
            (
                "minimise",
                "\u{e921}",
                W::Minimise,
                SC_MINIMIZE,
                WindowControlArea::Min,
            ),
            ("maximise", larger, name, does, WindowControlArea::Max),
            (
                "close",
                "\u{e8bb}",
                W::Close,
                SC_CLOSE,
                WindowControlArea::Close,
            ),
        ];
        let caption = caption.map(|(id, glyph, name, does, area)| {
            caption_button(id, glyph, t(name, cx), seen, theme)
                .window_control_area(area)
                // Windows has keys of its own for the others, such as Win+Up.
                .tab_stop(area == WindowControlArea::Close)
                // Only by a key. The mouse is Windows' own business there.
                .on_click(move |event, window, _| {
                    if let ClickEvent::Keyboard(_) = event {
                        window::command(window, does);
                    }
                })
                // A screen reader's press would otherwise come as a click of the mouse.
                .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, _| {
                    window::command(window, does);
                })
        });
        let hold = || div().window_control_area(WindowControlArea::Drag).min_w_0();
        let name = has_name.then(|| {
            div()
                .debug_selector(|| "title".into())
                .min_w_0()
                .truncate()
                .child(t(W::Redrawn, cx))
        });
        let all = div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .opacity(seen)
            .child(
                hold()
                    .flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .gap(px(16.))
                    .pl(px(LOGO_LEFT))
                    .caption()
                    .child(
                        img(logo)
                            .debug_selector(|| "logo".into())
                            .flex_none()
                            .size(px(LOGO)),
                    )
                    .children(name),
            )
            .child(hold().w(px(8.)).h_full())
            .child(self.step_button(true, cx))
            .child(self.step_button(false, cx))
            .child(hold().flex_1().min_w(px(HOLD)).h_full());
        div().flex().flex_none().h(dip(TITLE)).child(all).child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .h_full()
                .child(div().flex().children(caption))
                .child(hold().flex_1()),
        )
    }

    /// The list and the page. In a low panel, what is above a page scrolls away with it.
    fn body(
        &mut self,
        (is_narrow, is_low, scrolls_all): (bool, bool, bool),
        arrival: Arrival,
        notices: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = self.state.read(cx).view();
        let main = match view {
            View::Add => {
                let above: Vec<AnyView> = match scrolls_all {
                    true => vec![self.notices.clone().into(), self.list.clone().into()],
                    false => vec![],
                };
                self.add.update(cx, |add, _| {
                    (add.above, add.arrival) = (above, arrival);
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.add.clone())
            }
            View::Settings => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(self.settings.clone()),
            View::Pages => {
                let page = self.state.read(cx).page();
                let above: Vec<AnyView> = match (scrolls_all, is_low) {
                    (true, _) => vec![
                        self.notices.clone().into(),
                        self.list.clone().into(),
                        self.head.clone().into(),
                    ],
                    (false, true) => vec![self.head.clone().into()],
                    (false, false) => vec![],
                };
                let is_new = std::mem::replace(&mut self.seen, page) != page;
                let sheet = self.sheets.iter().find(|it| it.read(cx).page == page);
                let sheet: AnyView = match sheet.cloned() {
                    Some(sheet) => {
                        sheet.update(cx, |sheet, _| {
                            // The tab that was pressed stays where it is.
                            if is_new && (is_low || scrolls_all) {
                                sheet.to_top();
                            }
                            (sheet.above, sheet.arrival) = (above, arrival);
                        });
                        sheet.into()
                    }
                    None => {
                        self.condition.update(cx, |it, _| {
                            (it.above, it.arrival) = (above, arrival);
                        });
                        self.condition.clone().into()
                    }
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .when(!is_low && !scrolls_all, |main| {
                        main.child(self.head.clone())
                    })
                    .child(sheet)
            }
        };
        div()
            .flex()
            .when(is_narrow, |body| body.flex_col())
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(!scrolls_all, |body| body.child(self.list.clone()))
            .child(match notices {
                Some(notices) => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(notices)
                    .child(main),
                None => main,
            })
    }

    fn step_button(&self, is_undo: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.state.read(cx).model();
        let (picture, name, with) = match is_undo {
            true => (Icon::Undo, W::Undo, W::UndoWhat),
            false => (Icon::Redo, W::Redo, W::RedoWhat),
        };
        let next = if is_undo {
            model.undoes()
        } else {
            model.redoes()
        };
        let what = next.and_then(|at| names::what(at.what, cx));
        let label = match what {
            Some(what) => say(with, &[("action", &what)], cx),
            None => t(name, cx),
        };
        let id = if is_undo { "undo" } else { "redo" };
        title_button(id, picture, label, cx)
            .debug_selector(move || id.into())
            .disabled(next.is_none())
            .when(next.is_none(), |button| button.opacity(0.4))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.travel(if is_undo { State::undo } else { State::redo }, cx);
            }))
    }
}

/// One of those that every window has, with the signs and colours of Windows.
fn caption_button(
    id: &'static str,
    glyph: &'static str,
    name: SharedString,
    seen: f32,
    theme: Theme,
) -> Button {
    let (over, down, on) = match (id, theme.contrast) {
        (_, true) => (theme.accent, theme.accent, theme.on_accent),
        ("close", _) => {
            let red = Hsla::from(gpui::rgb(0xc42b1c));
            (red, red.opacity(0.9), gpui::white())
        }
        _ => (theme.hover, theme.hover_down, theme.text),
    };
    Button::new(id)
        .debug_selector(move || id.into())
        .accessibility_label(name)
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .w(px(46.))
        .h(dip(CAPTION))
        .hover(move |style| style.bg(over))
        .active(move |style| style.bg(down))
        .focus_visible(move |style| style.border_2().border_color(theme.focus))
        .child(
            div()
                .font_family("Segoe Fluent Icons")
                .text_size(dip(10.))
                .line_height(dip(10.))
                .text_color(theme.text.opacity(seen))
                .group_hover(id, move |style| style.text_color(on))
                .child(glyph),
        )
}

/// One of the buttons in the title bar, in the size of those in the one of WinUI: 40 wide, and as high as it but for 2 on
/// each side.
fn title_button(id: &'static str, picture: Icon, text: SharedString, cx: &App) -> press::Button {
    // Below the title bar, or it would cover what stands beside the button.
    let tip = tip_below(text.clone(), TITLE + 2.);
    silent_icon_button(id, picture, text, theme(cx).ground, cx)
        .w(px(40.))
        .h(dip(TITLE - 4.))
        .mx(px(2.))
        .tooltip(tip)
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        window.set_rem_size(px(16. * theme.text_scale));
        let size = window.viewport_size();
        let is_narrow = size.width < px(NARROW * (0.5 + 0.5 * theme.text_scale));
        let has_name = size.width >= px(BAR + NAME * theme.text_scale);
        let is_low = size.height < px(LOW * theme.text_scale);
        let arrival = Arrival::sample(self.state.read(cx).came(), window, cx);
        self.head.update(cx, |head, _| {
            head.is_narrow = is_narrow;
            head.arrival = arrival.without_slide();
        });
        // Never so much that nothing else has room.
        let notices = div()
            .id("notices")
            .flex_none()
            .max_h(size.height * 0.3)
            .overflow_y_scroll()
            .child(self.notices.clone())
            .into_any_element();
        let is_settings = self.state.read(cx).view() == View::Settings;
        // In a narrow panel with large text or little height, notices and the list scroll with the page rather than shrinking.
        let scrolls_all = is_narrow && (is_low || theme.text_scale > 1.);
        self.list.update(cx, |list, _| {
            list.is_narrow = is_narrow;
            // What is below the rules stays in sight as long as that leaves enough room for them.
            list.scrolls_all = scrolls_all || (is_low && theme.text_scale > 1.);
        });
        // Otherwise they are above the page, but not above the list beside it.
        let (above, beside) = match (scrolls_all, is_narrow) {
            (true, _) => (None, None),
            (false, true) => (Some(notices), None),
            (false, false) => (None, Some(notices)),
        };
        self.settings.update(cx, |settings, _| {
            settings.notices = scrolls_all.then(|| self.notices.clone());
            settings.arrival = arrival;
            settings.is_narrow = is_narrow;
        });
        let live = self.state.read(cx).announcement().map(|(seq, text)| {
            div()
                .id(("live", seq))
                .absolute()
                .size_0()
                .overflow_hidden()
                .role(Role::Status)
                .aria_label(text.clone())
                .a11y_synthetic_children(|builder| {
                    builder
                        .parent_node()
                        .set_live(gpui::accesskit::Live::Polite);
                })
        });
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .font(ui_font())
            .text_size(dip(14.))
            .line_height(dip(20.))
            .bg(theme.ground)
            .text_color(theme.text)
            .capture_action(cx.listener(Self::undo))
            .capture_action(cx.listener(Self::redo))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape"
                    && !event.keystroke.modifiers.modified()
                    && this.list.read(cx).is_dragging()
                {
                    this.list.update(cx, |list, cx| list.cancel_drag(cx));
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    match this.state.read(cx).view() {
                        View::Add => {
                            this.add.update(cx, |add, cx| add.leave(window, cx));
                            cx.stop_propagation();
                        }
                        View::Settings => {
                            this.settings
                                .update(cx, |settings, cx| settings.leave(window, cx));
                            cx.stop_propagation();
                        }
                        View::Pages => {}
                    }
                }
            }))
            .child(self.title_bar(has_name, window, cx))
            .children(above)
            .child(match is_settings && is_narrow {
                true => self.settings.clone().into_any_element(),
                false => self
                    .body((is_narrow, is_low, scrolls_all), arrival, beside, cx)
                    .into_any_element(),
            })
            .children(live)
    }
}
