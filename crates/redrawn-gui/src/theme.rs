//! The colours and sizes of the panel, which follow Windows while it runs.
use crate::Args;
use crate::system::{Contrast, System, Watch};
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, BoxShadow, Font, FontFallbacks, Global, Hsla, Rems, Rgba, font, point};
use gpui::{black, px, rems, rgb, white};
use gpui_base::{
    ScrollbarMode, ScrollbarStyles, ScrollbarTheme, Theme as BaseTheme, apply_system_reduce_motion,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub ground: Hsla,
    pub card: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    /// Of controls.
    pub outline: Hsla,
    /// Between parts of the panel, which nobody has to see to use it.
    pub line: Hsla,
    pub hover: Hsla,
    pub chosen: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub bad: Hsla,
    /// Around what has the focus.
    pub focus: Hsla,
    pub text_scale: f32,
    /// Whether these are the colours of a contrast theme, where only lines tell one part from another.
    pub contrast: bool,
}

impl Global for Theme {}

impl Theme {
    pub fn new(system: System) -> Self {
        if let Some(colors) = system.contrast {
            return Self::contrast(colors, system.text_scale);
        }
        let [ground, card, text, dim, outline, line, hover, chosen, bad] = if system.dark {
            [
                0x202020, 0x2c2c2c, 0xf0f0f0, 0xb0b0b0, 0x8a8a8a, 0x3a3a3a, 0x353535, 0x3b3b3b,
                0xffa39b,
            ]
        } else {
            [
                0xf3f3f3, 0xffffff, 0x1c1c1c, 0x5a5a5a, 0x7a7a7a, 0xe2e2e2, 0xececec, 0xe4e4e4,
                0xb3261e,
            ]
        }
        .map(|color| rgb(color).into());
        // The user may have chosen one that cannot be seen on a card.
        let seen = system.accents.into_iter().find(|a| ratio(*a, card) >= 3.);
        let accent = seen.unwrap_or(text);
        let on_accent = match ratio(white(), accent) > ratio(black(), accent) {
            true => white(),
            false => black(),
        };
        Self {
            ground,
            card,
            text,
            dim,
            outline,
            line,
            hover,
            chosen,
            accent,
            on_accent,
            bad,
            focus: text,
            text_scale: system.text_scale,
            contrast: false,
        }
    }

    fn contrast(colors: Contrast, text_scale: f32) -> Self {
        let Contrast {
            ground,
            text,
            accent,
            on_accent,
        } = colors;
        Self {
            ground,
            card: ground,
            text,
            dim: text,
            outline: text,
            line: text,
            hover: ground,
            chosen: ground,
            accent,
            on_accent,
            bad: text,
            focus: accent,
            text_scale,
            contrast: true,
        }
    }
}

/// How well one colour is seen on the other, from 1 to 21, as WCAG has it.
fn ratio(a: Hsla, b: Hsla) -> f32 {
    let light = |color: Hsla| {
        let Rgba { r, g, b, .. } = color.into();
        let [r, g, b] = [r, g, b].map(|v| match v <= 0.04045 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// Keeps `Theme` as Windows wants it. What is given back is to be told of changes that only come to windows.
pub fn follow_system(args: &Args, cx: &mut App) -> Option<UnboundedSender<()>> {
    let (dark, contrast, text_scale) = (args.dark, args.contrast, args.text_scale);
    let mut watch = Watch::new().ok();
    let read = move |watch: &Option<Watch>| {
        let system = watch.as_ref().and_then(|watch| watch.read().ok());
        let fallback = |dark: bool| System {
            dark,
            accents: [rgb(if dark { 0x60cdff } else { 0x005fb8 }).into(); 3],
            text_scale: 1.,
            contrast: None,
        };
        let mut system = system.unwrap_or(fallback(false));
        if let Some(dark) = dark.filter(|dark| *dark != system.dark) {
            system = System {
                text_scale: system.text_scale,
                ..fallback(dark)
            };
        }
        if contrast {
            system.contrast = Some(Contrast {
                ground: black(),
                text: white(),
                accent: rgb(0x1aebff).into(),
                on_accent: black(),
            });
        }
        system.text_scale = text_scale.unwrap_or(system.text_scale);
        Theme::new(system)
    };
    set(read(&watch), cx);
    let teller = watch.as_ref().map(Watch::teller);
    cx.spawn(async move |cx| {
        while let Some(it) = &mut watch {
            it.changed().await;
            let theme = read(&watch);
            cx.update(|cx| {
                apply_system_reduce_motion(cx);
                set(theme, cx);
            });
        }
    })
    .detach();
    teller
}

pub fn set(theme: Theme, cx: &mut App) {
    let base = BaseTheme::global_mut(cx);
    // The text fields take their colours from here.
    let colors = &mut base.tokens.colors;
    colors.foreground = theme.text;
    colors.muted_foreground = theme.dim;
    colors.surface = theme.card;
    colors.border = theme.outline;
    colors.selection = theme.accent.opacity(0.4);
    let bar = theme.outline;
    let styles = ScrollbarStyles::default()
        .track(|track| track.width(px(10.)))
        .track_hover(|track| track.width(px(10.)))
        .track_active(|track| track.width(px(10.)))
        .thumb(|thumb| thumb.bg(bar).width(px(4.)).inset(px(3.)).radius(px(2.)))
        .thumb_hover(|thumb| thumb.bg(bar).width(px(6.)).inset(px(2.)).radius(px(3.)))
        .thumb_active(|thumb| thumb.bg(bar).width(px(6.)).inset(px(2.)).radius(px(3.)));
    base.scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Always)
        .with_styles(styles);
    cx.set_global(theme);
    cx.refresh_windows();
}

pub fn theme(cx: &App) -> Theme {
    *cx.global()
}

/// So many DIP, unless the user wants larger text.
pub fn dip(size: f32) -> Rems {
    rems(size / 16.)
}

/// Text that is not in the first line of what there is to say.
pub const SMALL: f32 = 12.;

/// Around what has the focus, a little away from it. `on` is what lies there otherwise.
pub fn ring(on: Hsla, theme: Theme) -> Vec<BoxShadow> {
    // Each is drawn over the one before it.
    vec![halo(theme.focus, 4.), halo(on, 2.)]
}

/// So much more all around, in one colour.
pub fn halo(color: Hsla, width: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(width),
        inset: false,
    }
}

pub fn ui_font() -> Font {
    // The whole family has no name that GPUI finds. It takes Segoe UI then and says nothing.
    with_chinese("Segoe UI Variable Text")
}

/// For what is written as in a file.
pub fn code_font() -> Font {
    with_chinese("Consolas")
}

fn with_chinese(name: &'static str) -> Font {
    let mut font = font(name);
    let chinese = vec!["Microsoft JhengHei UI".into()];
    font.fallbacks = Some(FontFallbacks::from_fonts(chinese));
    font
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accent_that_is_not_seen_gives_way_to_another() {
        let system = System {
            dark: true,
            accents: [rgb(0x303030).into(), rgb(0x60cdff).into(), white()],
            text_scale: 1.,
            contrast: None,
        };
        let theme = Theme::new(system);
        assert_eq!(theme.accent, rgb(0x60cdff).into());
        assert_eq!(theme.on_accent, black());
        assert!(ratio(theme.outline, theme.card) >= 3.);
    }

    #[test]
    fn text_is_readable_on_all_that_lies_below_it() {
        for dark in [true, false] {
            let theme = Theme::new(System {
                dark,
                accents: [gpui::blue(); 3],
                text_scale: 1.,
                contrast: None,
            });
            for below in [theme.ground, theme.card, theme.hover, theme.chosen] {
                assert!(ratio(theme.dim, below) >= 4.5);
                assert!(ratio(theme.bad, below) >= 4.5);
            }
        }
    }
}
