//! What is to be known about the panel as a whole, above everything else.
use crate::controls::{button, code, icon_button};
use crate::link::Why;
use crate::model;
use crate::picture::{Icon, icon};
use crate::state::{Redrawn, State, Trouble, Unstarted, shorten_middle};
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, locale, say, t};
use gpui::{AnyElement, App, Context, Entity, FontWeight, InteractiveElement as _, IntoElement};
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
                let text = code(div()).text_size(dip(13.));
                text.child(mistake.text.clone())
            });
            all.push(notice(true, title, cx, |notice| {
                let notice = notice.children(text).child(why);
                notice.child(t(W::FileWrongMore, cx))
            }));
        }
        match state.trouble() {
            Some(Trouble::NotSaved) => all.push(notice(true, t(W::NotSaved, cx), cx, |n| n)),
            Some(Trouble::Lost) => all.push(notice(true, t(W::Lost, cx), cx, |n| n)),
            None => {}
        }
        if state.rule_form_refused() {
            let text = t(W::RulesAreArray, cx);
            all.push(notice(false, text, cx, |notice| {
                notice.debug_selector(|| "rule form".into())
            }));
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
            Redrawn::Here(_) => all.push(notice(false, t(W::Paused, cx), cx, |n| n)),
            Redrawn::Gone(why) => all.push(self.gone(*why, cx)),
        }
        all
    }

    fn gone(&self, why: Why, cx: &App) -> AnyElement {
        let title = match why {
            Why::NotRunning if self.state.read(cx).is_starting() => W::Starting,
            Why::NotRunning => return self.stopped(cx),
            Why::OtherVersion => W::OtherVersion,
            Why::Busy => W::Busy,
            Why::Stranger => W::Stranger,
            Why::Unreachable => W::Unreachable,
        };
        notice(false, t(title, cx), cx, |n| n)
    }

    fn stopped(&self, cx: &App) -> AnyElement {
        let state = self.state.clone();
        let why = state.read(cx).unstarted().map(|why| match why {
            Unstarted::Missing => t(W::StartMissing, cx),
            Unstarted::Failed(why) => say(W::StartFailed, &[("error", why)], cx),
            Unstarted::Silent => t(W::StartSilent, cx),
            Unstarted::Ended => t(W::StartEnded, cx),
        });
        let start = button("start", t(W::Start, cx), theme(cx).card, cx)
            .debug_selector(|| "start".into())
            .self_start()
            .max_w_full()
            .mt(px(8.))
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.start(cx)));
        notice(why.is_some(), t(W::Stopped, cx), cx, |notice| {
            let notice = notice.child(div().flex_none().child(t(W::StoppedMore, cx)));
            notice
                .children(why.map(|why| div().flex_none().child(why)))
                .child(start)
        })
    }

    fn other_file(&self, redrawn_file: &str, panel_file: &Path, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let state = self.state.clone();
        let redrawn = shorten_middle(redrawn_file, MAX_PATH);
        let panel = shorten_middle(&panel_file.to_string_lossy(), MAX_PATH);
        let title = t(W::OtherFile, cx);
        let dismiss = icon_button(
            "dismiss-other-file",
            Icon::Close,
            t(W::DismissNotice, cx),
            theme.card,
            cx,
        )
        .debug_selector(|| "dismiss other file".into())
        .mt(px(-4.))
        .mr(px(-4.))
        .on_click(move |_, _, cx| state.update(cx, |state, cx| state.dismiss_other_file(cx)));
        let line = |text: SharedString| {
            div()
                .flex_none()
                .min_w_0()
                .max_w_full()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(text)
        };
        div()
            .id(title.clone())
            .debug_selector(|| "other file".into())
            .role(Role::Status)
            .aria_label(title.clone())
            .a11y_synthetic_children(|builder| {
                builder
                    .parent_node()
                    .set_live(gpui::accesskit::Live::Polite);
            })
            .flex()
            .flex_none()
            .gap(px(10.))
            .mx(px(12.))
            .mb(px(8.))
            .p(px(12.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.line)
            .bg(theme.card)
            .child(icon(Icon::Alert, theme.text))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(line(say(W::OtherFileRedrawn, &[("path", &redrawn)], cx)))
                    .child(line(say(W::OtherFilePanel, &[("path", &panel)], cx))),
            )
            .child(dismiss)
            .into_any_element()
    }
}

/// What redrawn steps aside for. `program` is empty if its name is not known.
fn blocked(program: &str, cx: &App) -> AnyElement {
    // The same as in the notification.
    let words = locale(cx).tray();
    let title = words.steps_aside_for(program).into();
    notice(false, title, cx, |notice| {
        let notice = notice.debug_selector(|| "blocked".into());
        notice.child(div().flex_none().child(words.steps_aside_more))
    })
}

/// `more` puts in what there is to say below the title.
fn notice(
    is_bad: bool,
    title: SharedString,
    cx: &App,
    more: impl FnOnce(gpui::Div) -> gpui::Div,
) -> AnyElement {
    let theme = theme(cx);
    let color = if is_bad { theme.bad } else { theme.text };
    let body = div().flex().flex_col().flex_1().min_w_0();
    let live = if is_bad {
        gpui::accesskit::Live::Assertive
    } else {
        gpui::accesskit::Live::Polite
    };
    div()
        .id(title.clone())
        .debug_selector(|| "notice".into())
        .role(if is_bad { Role::Alert } else { Role::Status })
        .aria_label(title.clone())
        .a11y_synthetic_children(move |builder| {
            builder.parent_node().set_live(live);
        })
        .flex()
        .flex_none()
        .gap(px(10.))
        .mx(px(12.))
        .mb(px(8.))
        .p(px(12.))
        .rounded(px(6.))
        .border_1()
        .border_color(if is_bad { theme.bad } else { theme.line })
        .bg(theme.card)
        .child(icon(Icon::Alert, color))
        .child(more(
            body.child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            ),
        ))
        .into_any_element()
}

impl Render for Notices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().flex_none().children(self.all(cx))
    }
}
