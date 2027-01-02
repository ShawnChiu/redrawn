//! The colours and sizes of the panel, which follow Windows while it runs. The colours are those of WinUI, from
//! `Common_themeresources_any.xaml` of `microsoft/microsoft-ui-xaml`.
use crate::Args;
use crate::system::{Contrast, Shades, System, Watch};
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, BoxShadow, Font, FontFallbacks, FontWeight, Global, Hsla, Rems, Rgba, Styled};
use gpui::{black, px, rems, rgb, rgba, white};
use gpui::{font, point};
use gpui_base::{
    ScrollbarMode, ScrollbarStyles, ScrollbarTheme, Theme as BaseTheme, apply_system_reduce_motion,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub ground: Hsla,
    pub card: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    /// Of words while they are pressed.
    pub faint: Hsla,
    /// Of what is known only by its outline: switches, boxes to tick, sliders and the lower side of text fields.
    pub outline: Hsla,
    /// Around cards.
    pub edge: Hsla,
    /// What pops up over the rest, and the line around it.
    pub flyout: Hsla,
    pub flyout_edge: Hsla,
    /// Between parts of the panel, which nobody has to see to use it. To be laid over them, as all of these.
    pub line: Hsla,
    /// What is pressed, opened or typed in, and the same under the mouse, held down and with the focus.
    pub fill: Hsla,
    pub fill_hover: Hsla,
    pub fill_down: Hsla,
    pub fill_typed: Hsla,
    /// Around that, and on its one side that is seen better: the upper one if it is dark, or else the lower one.
    pub rim: Hsla,
    pub rim_strong: Hsla,
    /// In a switch that is off.
    pub well: Hsla,
    /// What has no fill of its own, when it is under the mouse or chosen, and held down.
    pub hover: Hsla,
    pub hover_down: Hsla,
    /// Around the dot of a slider.
    pub knob: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    /// Of words that lead somewhere.
    pub accent_text: Hsla,
    pub bad: Hsla,
    pub caution: Hsla,
    /// Behind a notice: one that only tells something, one to be careful about, and one that something is wrong.
    pub info_fill: Hsla,
    pub caution_fill: Hsla,
    pub bad_fill: Hsla,
    /// Around what has the focus.
    pub focus: Hsla,
    pub shades: Shades,
    pub text_scale: f32,
    pub dark: bool,
    /// Whether these are the colours of a contrast theme, where only lines tell one part from another.
    pub contrast: bool,
}

impl Global for Theme {}

impl Theme {
    pub fn new(system: System) -> Self {
        if let Some(colors) = system.contrast {
            return Self::contrast(colors, &system);
        }
        let pick = |dark: u32, light: u32| Hsla::from(rgba(if system.dark { dark } else { light }));
        // SolidBackgroundFillColorBase, and CardBackgroundFillColorDefault on it.
        let ground = pick(0x202020ff, 0xf3f3f3ff);
        let card = ground.blend(pick(0xffffff0d, 0xffffffb3));
        // TextFillColorPrimary, Secondary and Tertiary. The last is too pale on light ground to be read by everybody, so nothing stays in it.
        let text = card.blend(pick(0xffffffff, 0x000000e4));
        let dim = card.blend(pick(0xffffffc5, 0x0000009e));
        let faint = card.blend(pick(0xffffff87, 0x00000072));
        // ControlStrongStrokeColorDefault.
        let outline = card.blend(pick(0xffffff8b, 0x00000072));
        // Windows may have taken it from the wallpaper, and it cannot always be seen on what it lies on here.
        let is_seen = |accent: &Hsla| [ground, card].iter().all(|on| ratio(*accent, *on) >= 3.);
        let seen = system.accents.into_iter().find(is_seen);
        let accent = seen.unwrap_or(text);
        let on_accent = match ratio(white(), accent) > ratio(black(), accent) {
            true => white(),
            false => black(),
        };
        // SystemFillColorAttentionBackground and SystemFillColorCriticalBackground.
        let info_fill = ground.blend(pick(0xffffff08, 0xf6f6f680));
        let bad_fill = pick(0x442726ff, 0xfde7e9ff);
        // AccentTextFillColorPrimary is the second one. It has to be read on all that links lie on.
        let can_be_read = |accent: &Hsla| {
            let on = [ground, card, info_fill, bad_fill];
            on.iter().all(|on| ratio(*accent, *on) >= 4.5)
        };
        let read = system.accents.into_iter().skip(1).find(can_be_read);
        let accent_text = read.unwrap_or(text);
        Self {
            ground,
            card,
            text,
            dim,
            faint,
            outline,
            // CardStrokeColorDefaultSolid.
            edge: pick(0x1c1c1cff, 0xebebebff),
            // What AcrylicInAppFillColorDefault is without transparency, and SurfaceStrokeColorFlyout.
            flyout: pick(0x2c2c2cff, 0xf9f9f9ff),
            flyout_edge: ground.blend(pick(0x00000033, 0x0000000f)),
            // DividerStrokeColorDefault.
            line: pick(0xffffff15, 0x0000000f),
            // ControlFillColorDefault, Secondary, Tertiary and InputActive.
            fill: pick(0xffffff0f, 0xffffffb3),
            fill_hover: pick(0xffffff15, 0xf9f9f980),
            fill_down: pick(0xffffff08, 0xf9f9f94d),
            fill_typed: pick(0x1e1e1eb3, 0xffffffff),
            // ControlStrokeColorDefault and Secondary.
            rim: pick(0xffffff12, 0x0000000f),
            rim_strong: pick(0xffffff18, 0x00000029),
            // ControlAltFillColorSecondary.
            well: pick(0x00000019, 0x00000006),
            // SubtleFillColorSecondary and SubtleFillColorTertiary.
            hover: pick(0xffffff0f, 0x00000009),
            hover_down: pick(0xffffff0a, 0x00000006),
            // ControlSolidFillColorDefault.
            knob: pick(0x454545ff, 0xffffffff),
            accent,
            on_accent,
            accent_text,
            // SystemFillColorCritical and Caution, and the background of the latter.
            bad: pick(0xff99a4ff, 0xc42b1cff),
            caution: pick(0xfce100ff, 0x9d5d00ff),
            info_fill,
            caution_fill: pick(0x433519ff, 0xfff4ceff),
            bad_fill,
            focus: text,
            shades: system.shades,
            text_scale: system.text_scale,
            dark: system.dark,
            contrast: false,
        }
    }

    fn contrast(colors: Contrast, system: &System) -> Self {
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
            faint: text,
            outline: text,
            edge: text,
            flyout: ground,
            flyout_edge: text,
            line: text,
            fill: ground,
            fill_hover: ground,
            fill_down: ground,
            fill_typed: ground,
            rim: text,
            rim_strong: text,
            well: ground,
            hover: ground,
            hover_down: ground,
            knob: ground,
            accent,
            on_accent,
            accent_text: text,
            bad: text,
            caution: text,
            info_fill: ground,
            caution_fill: ground,
            bad_fill: ground,
            focus: accent,
            // In pictures, which keep their colours.
            shades: system.shades,
            text_scale: system.text_scale,
            dark: ground.l < 0.5,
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

/// For when Windows does not tell.
pub fn blue() -> Shades {
    let accent = rgb(0x0078d4).into();
    Shades {
        light_2: rgb(0x60cdff).into(),
        light_1: accent,
        accent,
        dark_1: rgb(0x005fb8).into(),
    }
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
            shades: blue(),
            text_scale: 1.,
            contrast: None,
        };
        let mut system = system.unwrap_or(fallback(false));
        if let Some(dark) = dark.filter(|dark| *dark != system.dark) {
            system = System {
                shades: system.shades,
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

/// The sizes of text in Windows 11, with the height of a line and the cut of the font that is made for each. What says
/// nothing is Body, 14 on 20, and Body Strong is the same in semibold. There are no sizes between them.
pub trait TypeRamp: Styled {
    /// What is said about something else, 12 on 16.
    fn caption(self) -> Self {
        self.font_family("Segoe UI Variable Small")
            .text_size(dip(12.))
            .line_height(dip(16.))
    }

    /// The name of all that is below it, 20 on 28.
    fn subtitle(self) -> Self {
        self.font_family("Segoe UI Variable Display")
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(dip(20.))
            .line_height(dip(28.))
    }
}

impl<E: Styled> TypeRamp for E {}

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

/// Below what pops up over the rest.
pub fn shadow(theme: Theme) -> Vec<BoxShadow> {
    let (near, far) = match (theme.contrast, theme.dark) {
        (true, _) => return Vec::new(),
        (false, true) => (0.24, 0.28),
        (false, false) => (0.12, 0.14),
    };
    let one = |alpha, down, blur| BoxShadow {
        color: black().opacity(alpha),
        offset: point(px(0.), px(down)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    vec![one(near, 0., 2.), one(far, 8., 16.)]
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
    // Its twin for user interfaces has the same glyphs, but less room above them (1.02 em, not 1.08 as Segoe UI). A line
    // with only Chinese in it would be higher than others.
    let chinese = vec!["Microsoft JhengHei".into()];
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
            shades: blue(),
            text_scale: 1.,
            contrast: None,
        };
        let theme = Theme::new(system);
        assert_eq!(theme.accent, rgb(0x60cdff).into());
        assert_eq!(theme.on_accent, black());
        assert!(ratio(theme.outline, theme.card) >= 3.);
    }

    #[test]
    fn any_accent_is_seen_and_can_be_written_on() {
        let steps = |count: u32| (0..=count).map(move |i| i as f32 / count as f32);
        for dark in [true, false] {
            for (h, s, l) in steps(24)
                .flat_map(|h| steps(4).map(move |s| (h, s)))
                .flat_map(|(h, s)| steps(20).map(move |l| (h, s, l)))
            {
                let one = |l| gpui::hsla(h, s, l, 1.);
                let further = if dark { 1. } else { 0. };
                let theme = Theme::new(System {
                    dark,
                    accents: [one(l), one((l + further) / 2.), one(further)],
                    shades: blue(),
                    text_scale: 1.,
                    contrast: None,
                });
                assert!(ratio(theme.accent, theme.ground) >= 3.);
                assert!(ratio(theme.accent, theme.card) >= 3.);
                assert!(ratio(theme.on_accent, theme.accent) >= 4.5);
                for on in [theme.ground, theme.card, theme.info_fill, theme.bad_fill] {
                    assert!(ratio(theme.accent_text, on) >= 4.5);
                }
            }
        }
    }

    /// Measured in the settings of Windows 11, build 26300.
    #[test]
    fn a_dark_panel_looks_as_the_settings_of_windows() {
        let theme = Theme::new(System {
            dark: true,
            accents: [white(); 3],
            shades: blue(),
            text_scale: 1.,
            contrast: None,
        });
        let button = theme.card.blend(theme.fill);
        let [rim, strong] = [theme.rim, theme.rim_strong].map(|rim| theme.card.blend(rim));
        let seen = [theme.ground, theme.card, theme.edge, button, rim, strong];
        let measured = [0x202020, 0x2b2b2b, 0x1d1d1d, 0x373737, 0x3a3a3a, 0x3f3f3f];
        for (seen, measured) in seen.into_iter().zip(measured) {
            let measured = Hsla::from(rgb(measured));
            assert!((seen.l - measured.l).abs() < 1.5 / 255., "{measured:?}");
        }
    }

    #[test]
    fn text_is_readable_on_all_that_lies_below_it() {
        for dark in [true, false] {
            let theme = Theme::new(System {
                dark,
                accents: [gpui::blue(); 3],
                shades: blue(),
                text_scale: 1.,
                contrast: None,
            });
            let on_ground = [theme.fill, theme.fill_hover, theme.hover];
            let on_card = [theme.fill, theme.fill_hover, theme.fill_typed, theme.hover];
            let on_flyout = [theme.flyout, theme.flyout.blend(theme.hover)];
            let below = [theme.ground, theme.card].into_iter().chain(on_flyout);
            let below = below.chain(on_ground.map(|it| theme.ground.blend(it)));
            for below in below.chain(on_card.map(|it| theme.card.blend(it))) {
                assert!(ratio(theme.dim, below) >= 4.5);
                assert!(ratio(theme.bad, below) >= 4.5);
            }
            for below in [theme.info_fill, theme.caution_fill, theme.bad_fill] {
                assert!(ratio(theme.text, below) >= 4.5);
                assert!(ratio(theme.dim, below) >= 4.5);
            }
            // The dot of a notice, and the sign in it.
            for (dot, below) in [
                (theme.caution, theme.caution_fill),
                (theme.bad, theme.bad_fill),
            ] {
                assert!(ratio(dot, below) >= 3. && ratio(theme.ground, dot) >= 3.);
            }
        }
    }
}
