//! What Windows knows of the user's wishes and GPUI does not ask for.
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{Hsla, Rgba, rgb};
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

#[derive(Clone, Copy)]
pub struct System {
    pub dark: bool,
    /// The user's accent colour, and lighter ones on dark ground or darker ones on light ground.
    pub accents: [Hsla; 3],
    pub shades: Shades,
    /// 1 to 2.25.
    pub text_scale: f32,
    /// None without a contrast theme.
    pub contrast: Option<Contrast>,
}

/// The user's accent colour and some of its shades, on dark and on light ground the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shades {
    pub light_2: Hsla,
    pub light_1: Hsla,
    pub accent: Hsla,
    pub dark_1: Hsla,
}

/// The colours of a contrast theme.
#[derive(Clone, Copy)]
pub struct Contrast {
    pub ground: Hsla,
    pub text: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
}

/// Tells of every change for as long as it lives.
pub struct Watch {
    settings: UISettings,
    changes: UnboundedReceiver<()>,
    tell: UnboundedSender<()>,
}

impl Watch {
    pub fn new() -> windows::core::Result<Self> {
        let settings = UISettings::new()?;
        let (tell, changes) = unbounded();
        // Both are called on threads of Windows.
        let [colors, size] = [tell.clone(), tell.clone()];
        settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = colors.unbounded_send(());
            Ok(())
        }))?;
        settings.TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
            let _ = size.unbounded_send(());
            Ok(())
        }))?;
        Ok(Self {
            settings,
            changes,
            tell,
        })
    }

    /// For whoever hears of a change in another way: that of the animations comes only to windows.
    pub fn teller(&self) -> UnboundedSender<()> {
        self.tell.clone()
    }

    pub async fn changed(&mut self) {
        self.changes.next().await;
    }

    pub fn read(&self) -> windows::core::Result<System> {
        let color = |which| {
            let c = self.settings.GetColorValue(which)?;
            let [r, g, b] = [c.R, c.G, c.B].map(|part| part as f32 / 255.);
            windows::core::Result::Ok(Hsla::from(Rgba { r, g, b, a: 1. }))
        };
        // As Windows' own programs do: light on dark ground and the other way round.
        let dark = color(UIColorType::Background)?.l < 0.5;
        let [a, b, c] = match dark {
            true => [
                UIColorType::AccentLight2,
                UIColorType::AccentLight3,
                UIColorType::Foreground,
            ],
            false => [
                UIColorType::AccentDark1,
                UIColorType::AccentDark2,
                UIColorType::AccentDark3,
            ],
        };
        Ok(System {
            dark,
            accents: [color(a)?, color(b)?, color(c)?],
            shades: Shades {
                light_2: color(UIColorType::AccentLight2)?,
                light_1: color(UIColorType::AccentLight1)?,
                accent: color(UIColorType::Accent)?,
                dark_1: color(UIColorType::AccentDark1)?,
            },
            text_scale: self.settings.TextScaleFactor()? as f32,
            contrast: contrast(),
        })
    }
}

fn contrast() -> Option<Contrast> {
    let mut now = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let to = Some((&raw mut now).cast());
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, now.cbSize, to, Default::default()) }
        .ok()?;
    let color = |which| {
        // Red comes in the lowest byte.
        let [r, g, b, _] = unsafe { GetSysColor(which) }.to_le_bytes();
        Hsla::from(rgb(u32::from_be_bytes([0, r, g, b])))
    };
    now.dwFlags.contains(HCF_HIGHCONTRASTON).then(|| Contrast {
        ground: color(COLOR_WINDOW),
        text: color(COLOR_WINDOWTEXT),
        accent: color(COLOR_HIGHLIGHT),
        on_accent: color(COLOR_HIGHLIGHTTEXT),
    })
}
