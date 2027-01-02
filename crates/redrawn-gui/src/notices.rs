//! What is to be known about the panel as a whole, above everything else.
use crate::controls::{button, code, icon_button, link, readable};
use crate::link::Why;
use crate::model;
use crate::picture::{Icon, icon};
use crate::state::{Redrawn, State, Trouble, Unstarted, shorten_middle};
use crate::theme::{Theme, TypeRamp as _, dip, theme};
use crate::words::{W, locale, say, t};
use gpui::{AnyElement, App, Context, Entity, FontWeight, Hsla, InteractiveElement as _};
use gpui::{IntoElement, prelude::FluentBuilder as _};
use gpui::{ParentElement as _, Render, Role, SharedString, Styled as _, Window, div};
use gpui::{StatefulInteractiveElement as _, px};
use std::path::Path;

/// Longest file path shown in a notice before it is shortened in the middle.
const MAX_PATH: usize = 46;

pub struct Notices {
    state: Entity<State>,
}

impl Notices {
    pub fn new(state: &Entity<State>) -> Self {
        Self {
            state: state.clone(),
        }
    }

    fn all(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.state.read(cx);
        let mut all = vec![];
        if let Some(mistake) = state.model().broken() {
            let line = mistake.line.to_string();
            let (title, why) = match &mistake.why {
                model::Why::Unreadable(why) => (t(W::FileUnreadable, cx), why.clone().into()),
                model::Why::NotUtf8 => {
                    (say(W::FileWrong, &[("line", &line)], cx), t(W::NotUtf8, cx))
                }
                model::Why::Says(why) => (
                    say(W::FileWrong, &[("line", &line)], cx),
                    why.clone().into(),
                ),
            };
            let text = (!mistake.text.is_empty()).then(|| {
                let text = code(div());
                text.child(mistake.text.clone())
            });
            let bar = Bar::new(Kind::Bad, title).more(text).more([why]);
            all.push(bar.more([t(W::FileWrongMore, cx)]).draw(cx));
        }
        match state.trouble() {
            Some(Trouble::NotSaved) => {
                all.push(Bar::new(Kind::Bad, t(W::NotSaved, cx)).draw(cx));
            }
            Some(Trouble::Lost) => all.push(Bar::new(Kind::Bad, t(W::Lost, cx)).draw(cx)),
            None => {}
        }
        if state.rule_form_refused() {
            let bar = Bar::new(Kind::Caution, t(W::RulesAreArray, cx));
            all.push(bar.selector("rule form").draw(cx));
        }
        if let Some((redrawn_file, panel_file)) = state.other_file() {
            all.push(self.other_file(redrawn_file, panel_file, cx));
        }
        match state.redrawn() {
            Redrawn::Unknown => {}
            Redrawn::Here(status) if status.on => {
                let program = status.blocked.as_deref();
                all.extend(program.map(|program| blocked(program, cx)));
            }
            Redrawn::Here(_) => all.push(self.paused(cx)),
            Redrawn::Gone(why) => all.push(self.gone(*why, cx)),
        }
        all
    }

    fn gone(&self, why: Why, cx: &App) -> AnyElement {
        let (kind, title) = match why {
            Why::NotRunning if self.state.read(cx).is_starting() => (Kind::Info, W::Starting),
            Why::NotRunning => return self.stopped(cx),
            Why::OtherVersion => (Kind::Caution, W::OtherVersion),
            Why::Busy => (Kind::Caution, W::Busy),
            Why::Stranger => (Kind::Caution, W::Stranger),
            Why::Unreachable => (Kind::Caution, W::Unreachable),
        };
        Bar::new(kind, t(title, cx)).draw(cx)
    }

    fn paused(&self, cx: &App) -> AnyElement {
        let state = self.state.clone();
        let fill = Kind::Info.fill(theme(cx));
        let resume = button("resume", t(W::Resume, cx), fill, cx)
            .debug_selector(|| "resume".into())
            .max_w_full()
            .on_click(move |_, _, cx| state.read(cx).power(true));
        Bar::new(Kind::Info, t(W::Paused, cx)).act(resume).draw(cx)
    }

    fn stopped(&self, cx: &App) -> AnyElement {
        let state = self.state.clone();
        let unstarted = state.read(cx).unstarted();
        let kind = match unstarted {
            Some(_) => Kind::Bad,
            None => Kind::Info,
        };
        let fill = kind.fill(theme(cx));
        // Without having run, it has written nothing.
        let has_run = matches!(unstarted, Some(Unstarted::Silent | Unstarted::Ended));
        let has_log = has_run && state.read(cx).reach.written_log().is_some();
        let its = state.clone();
        let see_log = has_log.then(|| {
            link("see log", t(W::SeeLog, cx), fill, cx)
                .debug_selector(|| "see log".into())
                .on_click(move |_, _, cx| its.read(cx).reach.open_log(cx))
        });
        let why = unstarted.map(|why| match why {
            Unstarted::Missing => t(W::StartMissing, cx),
            Unstarted::Failed(why) => say(W::StartFailed, &[("error", why)], cx),
            Unstarted::Silent => t(W::StartSilent, cx),
            Unstarted::Ended => t(W::StartEnded, cx),
        });
        let why = why.map(|why| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(12.))
                .child(div().max_w_full().child(why))
                .children(see_log)
        });
        let start = button("start", t(W::Start, cx), fill, cx)
            .debug_selector(|| "start".into())
            .max_w_full()
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.start(cx)));
        Bar::new(kind, t(W::Stopped, cx))
            .more([t(W::StoppedMore, cx)])
            .more(why)
            .act(start)
            .draw(cx)
    }

    fn other_file(&self, redrawn_file: &str, panel_file: &Path, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let state = self.state.clone();
        let redrawn = shorten_middle(redrawn_file, MAX_PATH);
        let panel = shorten_middle(&panel_file.to_string_lossy(), MAX_PATH);
        let dismiss = icon_button(
            "dismiss-other-file",
            Icon::Close,
            t(W::DismissNotice, cx),
            Kind::Caution.fill(theme),
            cx,
        )
        .debug_selector(|| "dismiss other file".into())
        .on_click(move |_, _, cx| state.update(cx, |state, cx| state.dismiss_other_file(cx)));
        let line = |text: SharedString| div().caption().text_color(theme.dim).child(text);
        Bar::new(Kind::Caution, t(W::OtherFile, cx))
            .selector("other file")
            .more([
                line(say(W::OtherFileRedrawn, &[("path", &redrawn)], cx)),
                line(say(W::OtherFilePanel, &[("path", &panel)], cx)),
            ])
            .dismiss(dismiss)
            .draw(cx)
    }
}

/// What redrawn steps aside for. `program` is empty if its name is not known.
fn blocked(program: &str, cx: &App) -> AnyElement {
    // The same as in the notification.
    let words = locale(cx).tray();
    let title = words.steps_aside_for(program).into();
    Bar::new(Kind::Info, title)
        .selector("blocked")
        .more([words.steps_aside_more])
        .draw(cx)
}

/// What a notice is about, which are the severities of the InfoBar in WinUI.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Info,
    Caution,
    Bad,
}

impl Kind {
    pub fn fill(self, theme: Theme) -> Hsla {
        match self {
            Kind::Info => theme.info_fill,
            Kind::Caution => theme.caution_fill,
            Kind::Bad => theme.bad_fill,
        }
    }

    /// A dot with a sign in it.
    fn sign(self, theme: Theme) -> impl IntoElement {
        let (sign, color) = match self {
            Kind::Info => (Icon::Tell, theme.accent),
            Kind::Caution => (Icon::Warn, theme.caution),
            Kind::Bad => (Icon::Close, theme.bad),
        };
        let on = match self {
            Kind::Info => theme.on_accent,
            _ => theme.ground,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(dip(16.))
            .mt(dip(2.))
            .rounded_full()
            .bg(color)
            .child(icon(sign, on).size(dip(10.)))
    }
}

/// A notice as the InfoBar of WinUI: a sign, what it is about with more below that, and at the right what can be done,
/// which goes below the text if there is no room.
pub struct Bar {
    kind: Kind,
    title: SharedString,
    selector: &'static str,
    more: Vec<AnyElement>,
    act: Option<AnyElement>,
    dismiss: Option<AnyElement>,
}

impl Bar {
    pub fn new(kind: Kind, title: SharedString) -> Self {
        Self {
            kind,
            title,
            selector: "notice",
            more: vec![],
            act: None,
            dismiss: None,
        }
    }

    /// For tests.
    fn selector(self, selector: &'static str) -> Self {
        Self { selector, ..self }
    }

    fn more<E: IntoElement>(mut self, lines: impl IntoIterator<Item = E>) -> Self {
        let line = |line| div().flex_none().child(line).into_any_element();
        self.more.extend(lines.into_iter().map(line));
        self
    }

    pub fn act(self, act: impl IntoElement) -> Self {
        Self {
            act: Some(act.into_any_element()),
            ..self
        }
    }

    fn dismiss(self, dismiss: impl IntoElement) -> Self {
        Self {
            dismiss: Some(dismiss.into_any_element()),
            ..self
        }
    }

    pub fn draw(self, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let (kind, selector) = (self.kind, self.selector);
        let (role, live) = match kind {
            Kind::Bad => (Role::Alert, gpui::accesskit::Live::Assertive),
            _ => (Role::Status, gpui::accesskit::Live::Polite),
        };
        let title = div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.title.clone());
        let text = div()
            .debug_selector(|| "notice text".into())
            .flex()
            .flex_col()
            .flex_1()
            .flex_basis(dip(180.))
            .min_w_0()
            .gap(px(2.))
            .child(title)
            .children(self.more);
        // A button is higher than a line of text, and the bar is not to grow because of it.
        let beside = |what: AnyElement, by: f32| div().my(px(-by)).max_w_full().child(what);
        div()
            .id(self.title.clone())
            .debug_selector(move || selector.into())
            .role(role)
            .aria_label(self.title)
            .a11y_synthetic_children(move |builder| {
                builder.parent_node().set_live(live);
            })
            .flex()
            .flex_none()
            .gap(px(14.))
            .px(px(15.))
            .py(px(13.))
            .rounded(crate::controls::ROUND)
            .border_1()
            .border_color(theme.edge)
            .bg(kind.fill(theme))
            .child(kind.sign(theme))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_wrap()
                    .min_w_0()
                    .items_center()
                    .gap_x(px(16.))
                    .gap_y(px(16.))
                    .child(text)
                    .children(self.act.map(|act| beside(act, 6.))),
            )
            .children(self.dismiss.map(|it| beside(it, 4.).mr(px(-6.))))
            .into_any_element()
    }
}

impl Render for Notices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.all(cx);
        let is_empty = all.is_empty();
        // As far from the sides as the cards of a page.
        let all = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .children(all);
        readable(all.when(!is_empty, |all| {
            all.pt(px(4.)).pl(px(14.)).pr(px(12.)).pb(px(8.))
        }))
    }
}
