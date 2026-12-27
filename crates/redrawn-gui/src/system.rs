//! What Windows knows of the user's wishes and GPUI does not ask for.
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{Hsla, Rgba};
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};

#[derive(Clone, Copy)]
pub struct System {
    pub dark: bool,
    pub accent: Hsla,
    /// 1 to 2.25.
    pub text_scale: f32,
}

/// Tells of every change for as long as it lives.
pub struct Watch {
    settings: UISettings,
    changes: UnboundedReceiver<()>,
}

impl Watch {
    pub fn new() -> windows::core::Result<Self> {
        let settings = UISettings::new()?;
        let (tell, changes) = unbounded();
        // Both are called on threads of Windows.
        let also = tell.clone();
        settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.unbounded_send(());
            Ok(())
        }))?;
        settings.TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
            let _ = also.unbounded_send(());
            Ok(())
        }))?;
        Ok(Self { settings, changes })
    }

    pub async fn changed(&mut self) {
        self.changes.next().await;
    }

    pub fn read(&self) -> windows::core::Result<System> {
        let color = |which| {
            let c = self.settings.GetColorValue(which)?;
            let [r, g, b] = [c.R, c.G, c.B].map(|part| part as f32 / 255.);
            windows::core::Result::Ok(Rgba { r, g, b, a: 1. })
        };
        // As Windows' own programs do: light on dark ground and the other way round.
        let dark = color(UIColorType::Background)?.r < 0.5;
        let accent = if dark {
            UIColorType::AccentLight2
        } else {
            UIColorType::AccentDark1
        };
        Ok(System {
            dark,
            accent: color(accent)?.into(),
            text_scale: self.settings.TextScaleFactor()? as f32,
        })
    }
}
