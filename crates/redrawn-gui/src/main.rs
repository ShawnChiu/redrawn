//! The settings panel of redrawn. So far a trial of GPUI: it changes nothing.
#![windows_subsystem = "windows"]

mod log;
mod model;
mod panel;
mod system;
mod theme;
mod window;

use gpui::{AppContext as _, TaskExt as _, TitlebarOptions, WindowOptions, px, size};
use gpui_base::Root;
use panel::Panel;
use std::path::PathBuf;
use std::time::Duration;

/// All of them are for tests.
#[derive(Clone, Default)]
pub struct Args {
    /// Never seen, never active and not in the taskbar.
    cloak: bool,
    /// The slider moves without stopping.
    sweep: bool,
    /// Instead of what Windows says.
    dark: Option<bool>,
    text_scale: Option<f32>,
    /// As if the window were moved to a screen with so many, two seconds after it is shown.
    dpi: Option<u16>,
    /// Writes down what happens in the panel.
    log: Option<PathBuf>,
    /// Ends by itself after so long.
    seconds: Option<u64>,
}

impl Args {
    fn parse() -> Option<Self> {
        let mut new = Self::default();
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--cloak" => new.cloak = true,
                "--sweep" => new.sweep = true,
                "--dark" => new.dark = Some(true),
                "--light" => new.dark = Some(false),
                "--text-scale" => new.text_scale = Some(args.next()?.parse().ok()?),
                "--dpi" => new.dpi = Some(args.next()?.parse().ok()?),
                "--log" => new.log = Some(args.next()?.into()),
                "--seconds" => new.seconds = Some(args.next()?.parse().ok()?),
                _ => return None,
            }
        }
        Some(new)
    }
}

fn main() {
    let Some(args) = Args::parse() else {
        std::process::exit(2);
    };
    gpui_platform::application().run(move |cx| {
        gpui_base::init(cx);
        panel::bind_keys(cx);
        theme::follow_system(&args, cx);
        if let Some(path) = &args.log {
            log::start(path, cx);
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if let Some(seconds) = args.seconds {
            let timer = cx.background_executor().timer(Duration::from_secs(seconds));
            cx.spawn(async move |cx| {
                timer.await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("redrawn".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            // `window::show` does both, once the window is as it should be.
            show: false,
            focus: false,
            is_minimizable: false,
            window_min_size: Some(size(px(360.), px(320.))),
            // A window that is not active gets 30 frames in a second otherwise.
            inactive_frame_interval: (!args.sweep).then_some(Duration::from_millis(33)),
            ..Default::default()
        };
        let Args {
            cloak, sweep, dpi, ..
        } = args;
        let opening = cx.open_window(options, move |window, cx| {
            let panel = cx.new(|cx| Panel::new(sweep, window, cx));
            cx.new(|cx| Root::new(panel, window, cx))
        });
        cx.spawn(async move |cx| {
            let hwnd = window::show(opening.await?, cloak, cx).await?;
            if let Some(dpi) = dpi {
                let wait = Duration::from_secs(2);
                cx.background_executor().timer(wait).await;
                window::pretend_dpi(hwnd, dpi);
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    });
}
