//! The settings of the panel itself, on a page of their own. They are about no windows, so there is no undo for them.
use crate::controls::arrival::Arrival;
use crate::controls::choice::{Choices, Item, Menu, Reading};
use crate::controls::row::{Side, line};
use crate::controls::switch::switch;
use crate::controls::{Reveal, button, cards, code, icon_button, wrong};
use crate::model::{self, Language, LocaleId};
use crate::notices::Notices;
use crate::picture::Icon;
use crate::start::Startup;
use crate::state::{State, View};
use crate::theme::{TypeRamp as _, theme};
use crate::window;
use crate::words::{self, W, say, t};
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _};
use gpui::{
    IntoElement, KeyDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    Styled as _, WeakEntity,
};
use gpui::{StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _, px};
use std::path::PathBuf;
use std::rc::Rc;

fn language_label(language: Language, cx: &App) -> SharedString {
    match language {
        Language::System => t(W::SystemLanguage, cx),
        Language::Locale(id) => SharedString::from(id.name()),
    }
}

fn all_languages() -> impl Iterator<Item = Language> {
    std::iter::once(Language::System).chain(LocaleId::all().map(Language::Locale))
}

type Action = Box<dyn Fn(&mut Window, &mut gpui::App)>;

pub struct Settings {
    state: Entity<State>,
    /// Where they are kept.
    file: PathBuf,
    language: Language,
    languages: Entity<Menu>,
    on_top: bool,
    keep_on_top: FocusHandle,
    back: FocusHandle,
    /// Gives the focus to what leads here.
    on_leave: Action,
    /// Whether it takes the place of the list, and so needs a way back.
    pub is_narrow: bool,
    is_unsaved: bool,
    on_top_unsaved: bool,
    startup: Startup,
    with_windows: FocusHandle,
    /// Why Windows could not be asked or told about that.
    refused: Option<String>,
    scroll: ScrollHandle,
    reveal: Reveal,
    focused: Option<FocusHandle>,
    rows: [FocusHandle; 5],
    /// What scrolls away with the page when the panel is narrow and tight.
    pub notices: Option<Entity<Notices>>,
    pub arrival: Arrival,
}

impl Settings {
    pub fn new(
        state: &Entity<State>,
        on_leave: impl Fn(&mut Window, &mut gpui::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let file = state.read(cx).model().path().with_file_name("panel.toml");
        let choices = languages(cx.weak_entity());
        let language = model::language(&file);
        let on_top = model::on_top(&file);
        Self {
            state: state.clone(),
            language,
            file,
            languages: cx.new(|cx| Menu::new(choices, window, cx)),
            on_top,
            keep_on_top: cx.focus_handle(),
            back: cx.focus_handle(),
            on_leave: Box::new(on_leave),
            is_narrow: false,
            is_unsaved: false,
            on_top_unsaved: false,
            startup: Startup::default(),
            with_windows: cx.focus_handle(),
            refused: None,
            scroll: ScrollHandle::new(),
            reveal: Reveal::default(),
            focused: None,
            rows: [(); 5].map(|_| cx.focus_handle()),
            notices: None,
            arrival: Arrival::default(),
        }
    }

    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look(cx);
        self.scroll.set_offset(Default::default());
        if self.is_narrow {
            self.back.focus(window, cx);
        }
        self.state
            .update(cx, |state, cx| state.go(View::Settings, cx));
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.on_leave)(window, cx);
        self.state.update(cx, |state, cx| state.go(View::Pages, cx));
    }

    /// At whether redrawn starts with Windows, which others may have changed.
    fn look(&mut self, cx: &mut Context<Self>) {
        let found = (self.state.read(cx).reach.startup)();
        self.refused = found.as_ref().err().map(|e| e.to_string());
        self.startup = found.unwrap_or_default();
        cx.notify();
    }

    fn start_with_windows(&mut self, on: bool, cx: &mut Context<Self>) {
        let done = (self.state.read(cx).reach.set_startup)(on);
        self.look(cx);
        if let Err(e) = done {
            self.refused = Some(e.to_string());
        }
    }

    fn speak(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        self.is_unsaved = model::set_language(&self.file, language).is_err();
        words::speak(language, cx);
        cx.notify();
    }

    fn set_on_top(&mut self, on: bool, window: &Window, cx: &mut Context<Self>) {
        self.on_top = on;
        window::set_on_top(window, on);
        self.on_top_unsaved = model::set_on_top(&self.file, on).is_err();
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.leave(window, cx);
        }
    }

    fn place(
        &self,
        what: impl IntoElement,
        focus: &FocusHandle,
        window: &Window,
        cx: &App,
    ) -> gpui::Div {
        let is_here = focus.contains_focused(window, cx);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .track_focus(focus)
            .child(what)
            .when(is_here, |all| all.child(self.reveal.draw(&self.scroll)))
    }
}

fn languages(settings: WeakEntity<Settings>) -> Choices {
    let its = settings.clone();
    let now = move |cx: &gpui::App| {
        let now = its.upgrade().map(|its| its.read(cx).language);
        now.unwrap_or_default()
    };
    let read = now.clone();
    Choices {
        name: Rc::new(|cx| t(W::Language, cx)),
        read: Rc::new(move |cx| Reading {
            name: language_label(read(cx), cx),
            picture: None,
            disabled: false,
        }),
        items: Rc::new(move |cx| {
            let current = now(cx);
            all_languages()
                .map(|language| Item {
                    name: language_label(language, cx),
                    picture: None,
                    is_chosen: language == current,
                    has_line: false,
                    disabled: false,
                })
                .collect()
        }),
        choose: Rc::new(move |i, _, cx| {
            if let Some(language) = all_languages().nth(i) {
                let _ = settings.update(cx, |settings, cx| settings.speak(language, cx));
            }
        }),
    }
}

impl Settings {
    fn on_top(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let name = t(W::OnTop, cx);
        let its = cx.weak_entity();
        let switch = switch(
            name.clone(),
            (self.on_top, false),
            theme.card,
            &self.keep_on_top,
            window,
            cx,
        )
        .on_change(move |on, _, window, cx| {
            let _ = its.update(cx, |this, cx| this.set_on_top(on, window, cx));
        });
        let unsaved = self
            .on_top_unsaved
            .then(|| wrong(t(W::PanelNotSaved, cx), cx));
        div()
            .id("on top")
            .debug_selector(|| "on top".into())
            .role(Role::Group)
            .aria_label(name.clone())
            .child(line(
                name,
                Side::Own(switch.into_any_element()),
                "on top control".into(),
            ))
            .children(unsaved)
    }

    fn with_windows(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Startup {
            on,
            elsewhere,
            off_in_windows,
        } = self.startup;
        let theme = theme(cx);
        let name = t(W::WithWindows, cx);
        let is_on = on && !off_in_windows;
        let its = cx.weak_entity();
        let switch = switch(
            name.clone(),
            (is_on, off_in_windows),
            theme.card,
            &self.with_windows,
            window,
            cx,
        )
        .on_change(move |on, _, _, cx| {
            let _ = its.update(cx, |this, cx| this.start_with_windows(on, cx));
        });
        let this_one = button("this one", t(W::StartThisOne, cx), theme.card, cx)
            .on_click(cx.listener(|this, _, _, cx| this.start_with_windows(true, cx)));
        let note = |text| {
            let note = div().max_w_full().caption().text_color(theme.dim);
            note.child(t(text, cx))
        };
        let note = match () {
            _ if off_in_windows => Some(note(W::OffInWindows)),
            _ if elsewhere => Some(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(12.))
                    .gap_y(px(4.))
                    .child(note(W::Elsewhere))
                    .child(this_one),
            ),
            _ => None,
        };
        let refused = self.refused.as_ref();
        let refused = refused.map(|why| wrong(say(W::NotChanged, &[("error", why)], cx), cx));
        div()
            .id("with windows")
            .debug_selector(|| "with windows".into())
            .role(Role::Group)
            .aria_label(name.clone())
            .child(line(
                name,
                Side::Own(switch.into_any_element()),
                "with windows control".into(),
            ))
            .children(note)
            .children(refused)
    }

    /// Where redrawn's log is. None if that is not known.
    fn log(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let reach = &self.state.read(cx).reach;
        reach.log.as_ref()?;
        let is_there = reach.written_log().is_some();
        let theme = theme(cx);
        let state = self.state.clone();
        let open = button("open log", t(W::LogOpen, cx), theme.card, cx)
            .disabled(!is_there)
            .when(!is_there, |button| button.opacity(0.45))
            .on_click(move |_, _, cx| state.read(cx).reach.open_log(cx));
        let name = t(W::Log, cx);
        let place = code(div().caption())
            .text_color(theme.dim)
            .child(redrawn_config::log::PLACE);
        let why = (!is_there).then(|| {
            let why = div().debug_selector(|| "no log".into());
            // A little away from the place, as notes below a setting are.
            why.pt(px(4.))
                .caption()
                .text_color(theme.dim)
                .child(t(W::NoLog, cx))
        });
        // As in Windows' settings, all that is said stands below the name, also if the button has to go below that.
        let about = div().child(name.clone()).child(place).children(why);
        let row = div()
            .id("log")
            .debug_selector(|| "log".into())
            .role(Role::Group)
            .aria_label(name)
            .child(line(
                about,
                Side::Own(open.into_any_element()),
                "log control".into(),
            ));
        Some(row)
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = window.focused(cx);
        if focused != self.focused {
            self.focused = focused;
            if window.last_input_was_keyboard() {
                self.reveal.ask();
            }
        }
        let theme = theme(cx);
        let back = self.is_narrow.then(|| {
            icon_button("back", Icon::Left, t(W::Back, cx), theme.ground, cx)
                .debug_selector(|| "back".into())
                .track_focus(&self.back)
                .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .when(self.is_narrow, |head| head.ml(px(-6.)))
            .children(back)
            .child(div().subtitle().child(t(W::Settings, cx)));
        let unsaved = self.is_unsaved.then(|| wrong(t(W::PanelNotSaved, cx), cx));
        let language = div()
            .id("language")
            .debug_selector(|| "language".into())
            .role(Role::Group)
            .aria_label(t(W::Language, cx))
            .child(line(
                t(W::Language, cx),
                Side::Menu(self.languages.clone().into_any_element()),
                "language control".into(),
            ))
            .children(unsaved);
        let on_top = self.on_top(window, cx);
        let with_windows = self.with_windows(window, cx);
        let log = self.log(cx);
        let page = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pl(px(14.))
            .pr(px(12.))
            .pb(px(16.))
            .child(self.place(head, &self.rows[0], window, cx))
            .child(cards(
                [
                    self.place(language, &self.rows[1], window, cx),
                    self.place(on_top, &self.rows[2], window, cx),
                    self.place(with_windows, &self.rows[3], window, cx),
                ]
                .into_iter()
                .chain(log.map(|log| self.place(log, &self.rows[4], window, cx))),
                cx,
            ));
        div()
            .id("settings")
            .role(Role::Region)
            .aria_label(t(W::Settings, cx))
            .track_scroll(&self.scroll)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(
                self.notices
                    .clone()
                    .map(|notices| div().flex().flex_col().flex_none().child(notices)),
            )
            .child(self.arrival.draw(page, Some(&self.reveal)))
    }
}
