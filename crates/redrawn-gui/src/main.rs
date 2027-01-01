//! The settings panel of redrawn.
#![windows_subsystem = "windows"]

mod add;
mod caret;
mod condition;
mod controls;
mod head;
mod line;
mod link;
mod list;
mod model;
mod names;
mod notices;
mod pages;
mod panel;
mod picture;
mod settings;
mod single;
mod start;
mod state;
mod system;
mod theme;
mod window;
mod words;

#[cfg(test)]
mod tests;

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui::{App, AppContext as _, Entity, TaskExt as _, TitlebarOptions, WindowOptions, px, size};
use gpui_base::Root;
use link::Link;
use model::{Language, LocaleId, Model, Page, Scope};
use panel::Panel;
use single::First;
use state::{Reach, State};
use std::path::PathBuf;
use std::time::Duration;

/// All but `config` and `pipe` are for tests. redrawn passes those two on when it starts the panel.
#[derive(Clone, Default)]
pub struct Args {
    /// Never seen, never active and not in the taskbar.
    cloak: bool,
    /// Instead of what Windows says.
    dark: Option<bool>,
    contrast: bool,
    text_scale: Option<f32>,
    language: Option<Language>,
    /// As if the window were moved to a screen with so many, two seconds after it is shown.
    dpi: Option<u16>,
    /// Ends by itself after so long.
    seconds: Option<u64>,
    /// The settings, if not the user's own.
    config: Option<PathBuf>,
    /// The redrawn that was started with that.
    pipe: Option<String>,
    /// In DIP, to begin with.
    size: Option<(i32, i32)>,
    /// Which windows and page to begin with.
    rule: Option<usize>,
    page: Option<Page>,
    /// The cards that are open, of `pages::CARDS`.
    unfold: Vec<&'static str>,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Option<Self> {
        let mut new = Self::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--cloak" => new.cloak = true,
                "--dark" => new.dark = Some(true),
                "--light" => new.dark = Some(false),
                "--contrast" => new.contrast = true,
                "--text-scale" => new.text_scale = Some(args.next()?.parse().ok()?),
                "--language" => {
                    let code = args.next()?;
                    let id = LocaleId::from_code(&code).or_else(|| {
                        LocaleId::all().find(|id| {
                            id.info()
                                .matches
                                .iter()
                                .any(|pat| pat.eq_ignore_ascii_case(&code))
                        })
                    })?;
                    new.language = Some(Language::Locale(id));
                }
                "--dpi" => new.dpi = Some(args.next()?.parse().ok()?),
                "--seconds" => new.seconds = Some(args.next()?.parse().ok()?),
                "--config" => new.config = Some(args.next()?.into()),
                "--pipe" => new.pipe = Some(args.next()?),
                "--size" => {
                    let (width, height) = args.next()?.split_once('x').map(owned)?;
                    new.size = Some((width.parse().ok()?, height.parse().ok()?));
                }
                "--rule" => new.rule = Some(args.next()?.parse().ok()?),
                "--page" => {
                    new.page = Some(match args.next()?.as_str() {
                        "shape" => Page::Shape,
                        "glass" => Page::Glass,
                        "colour" => Page::Colour,
                        "motion" => Page::Motion,
                        "condition" => Page::Condition,
                        _ => return None,
                    })
                }
                "--unfold" => {
                    let id = args.next()?;
                    new.unfold
                        .push(pages::CARDS.into_iter().find(|card| *card == id)?)
                }
                _ => return None,
            }
        }
        Some(new)
    }

    fn settings(&self) -> Option<PathBuf> {
        let own = || Some(PathBuf::from(std::env::var_os("APPDATA")?).join("redrawn/config.toml"));
        self.config.clone().or_else(own)
    }
}

fn owned((a, b): (&str, &str)) -> (String, String) {
    (a.into(), b.into())
}

fn main() {
    let args = Args::parse(std::env::args().skip(1));
    let Some((args, settings)) = args.and_then(|args| {
        let settings = args.settings()?;
        Some((args, settings))
    }) else {
        std::process::exit(2);
    };
    // A test without a pipe of its own must not call the user's panel to the front.
    let is_test = args.cloak && args.pipe.is_none();
    let first = match is_test {
        true => None,
        false => match single::claim(args.pipe.as_deref()) {
            Ok(None) => return,
            // Without knowing of others, the user still gets a panel.
            first => first.ok().flatten(),
        },
    };
    gpui_platform::application().run(move |cx| run(args, settings, first, cx));
}

fn run(args: Args, settings: PathBuf, first: Option<First>, cx: &mut App) {
    gpui_base::init(cx);
    panel::bind_keys(cx);
    let system = theme::follow_system(&args, cx);
    let own = settings.with_file_name("panel.toml");
    words::speak(args.language.unwrap_or_else(|| model::language(&own)), cx);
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
    let state = connected(&args, settings, cx);
    let its = state.clone();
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
        window_min_size: Some(size(px(360.), px(420.))),
        inactive_frame_interval: Some(Duration::from_millis(33)),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        let panel = cx.new(|cx| Panel::new(state, window, cx));
        cx.new(|cx| Root::new(panel, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = opening.await?;
        let hwnd = window.update(cx, |_, window, _| window::hwnd(window))?;
        let (caret, mut carets) = unbounded();
        let (place, mut places) = unbounded();
        let (in_sight, mut in_sights) = unbounded();
        let listeners = window::Listeners {
            settings: system,
            caret,
            place,
            in_sight,
        };
        window::listen(hwnd, listeners);
        let wanted = window::Wanted {
            place: model::place(&own),
            size: args.size,
            on_top: model::on_top(&own),
        };
        window::show(window, wanted, args.cloak, cx).await?;
        let is_in_sight = window::is_in_sight(hwnd);
        cx.update(|cx| its.update(cx, |state, cx| state.set_in_sight(is_in_sight, cx)));
        cx.spawn(async move |cx| {
            while let Some(seen) = in_sights.next().await {
                cx.update(|cx| its.update(cx, |state, cx| state.set_in_sight(seen, cx)));
            }
        })
        .detach();
        cx.spawn(async move |_| {
            while let Some(place) = places.next().await {
                // The next time will do if this cannot be written now.
                let _ = model::set_place(&own, place);
            }
        })
        .detach();
        let (again, mut agains) = unbounded();
        if let Some(first) = first {
            first.listen(move || _ = again.unbounded_send(()));
        }
        cx.spawn(async move |_| {
            while agains.next().await.is_some() {
                if !args.cloak {
                    single::to_front(hwnd);
                }
            }
        })
        .detach();
        if let Some(dpi) = args.dpi {
            let wait = Duration::from_secs(2);
            cx.background_executor().timer(wait).await;
            window::pretend_dpi(hwnd, dpi);
        }
        while let Some(caret) = carets.next().await {
            window.update(cx, |_, window, cx| {
                controls::field::put_caret(caret, window, cx);
            })?;
        }
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

/// What the panel knows, with the settings and redrawn behind it.
fn connected(args: &Args, settings: PathBuf, cx: &mut App) -> Entity<State> {
    let (link, mut news) = Link::start(args.pipe.clone());
    let state = cx.new(|cx| {
        let model = Model::open(settings);
        let ask = move |ask| link.ask(ask);
        let mut reach = match args.cloak {
            true => Reach::only_asks(ask),
            false => Reach::new(ask),
        };
        // Not `settings`: without the option, redrawn is started without it as well.
        reach.config = args.config.clone();
        reach.log = redrawn_config::log::file();
        let mut state = State::new(model, reach, cx);
        state.unfolded.extend(args.unfold.iter().copied());
        if let Some(i) = args.rule.filter(|i| *i < state.model().rule_count()) {
            state.select(Scope::Rule(i), cx);
        }
        state.turn_to(args.page.unwrap_or(Page::Shape), cx);
        state
    });
    let its = state.clone();
    cx.spawn(async move |cx| {
        while let Some(news) = news.next().await {
            cx.update(|cx| its.update(cx, |state, cx| state.hear(news, cx)));
        }
    })
    .detach();
    state
}
