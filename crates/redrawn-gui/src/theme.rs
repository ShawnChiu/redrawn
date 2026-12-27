//! The colours and sizes of the panel, which follow Windows while it runs.
use crate::Args;
use crate::system::{System, Watch};
use gpui::{App, Font, FontFallbacks, Global, Hsla, Rems, font, rems, rgb};
use gpui_base::Theme as BaseTheme;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub ground: Hsla,
    pub card: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub outline: Hsla,
    pub accent: Hsla,
    pub text_scale: f32,
}

impl Global for Theme {}

impl Theme {
    pub fn new(system: System) -> Self {
        let [ground, card, text, dim, outline] = if system.dark {
            [0x202020, 0x2c2c2c, 0xf0f0f0, 0xb0b0b0, 0x8a8a8a]
        } else {
            [0xf3f3f3, 0xffffff, 0x1c1c1c, 0x5a5a5a, 0x7a7a7a]
        }
        .map(|color| rgb(color).into());
        Self {
            ground,
            card,
            text,
            dim,
            outline,
            accent: system.accent,
            text_scale: system.text_scale,
        }
    }
}

/// Keeps `Theme` as Windows wants it.
pub fn follow_system(args: &Args, cx: &mut App) {
    let (dark, text_scale) = (args.dark, args.text_scale);
    let mut watch = Watch::new().ok();
    let read = move |watch: &Option<Watch>| {
        let system = watch.as_ref().and_then(|watch| watch.read().ok());
        let mut system = system.unwrap_or(System {
            dark: false,
            accent: rgb(0x005fb8).into(),
            text_scale: 1.,
        });
        system.dark = dark.unwrap_or(system.dark);
        system.text_scale = text_scale.unwrap_or(system.text_scale);
        Theme::new(system)
    };
    set(read(&watch), cx);
    cx.spawn(async move |cx| {
        while let Some(it) = &mut watch {
            it.changed().await;
            let theme = read(&watch);
            cx.update(|cx| set(theme, cx));
        }
    })
    .detach();
}

pub fn set(theme: Theme, cx: &mut App) {
    // The text fields take their colours from here.
    let colors = &mut BaseTheme::global_mut(cx).tokens.colors;
    colors.foreground = theme.text;
    colors.muted_foreground = theme.dim;
    colors.surface = theme.card;
    colors.border = theme.outline;
    colors.selection = theme.accent.opacity(0.4);
    cx.set_global(theme);
    cx.refresh_windows();
}

/// So many DIP, unless the user wants larger text.
pub fn dip(size: f32) -> Rems {
    rems(size / 16.)
}

pub fn ui_font() -> Font {
    // The whole family has no name that GPUI finds. It takes Segoe UI then and says nothing.
    let mut font = font("Segoe UI Variable Text");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Microsoft JhengHei UI".into(),
    ]));
    font
}
