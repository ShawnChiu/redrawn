//! What the panel does, in a window that is never drawn.
use crate::caret::Caret;
use crate::controls::AWAY;
use crate::controls::field::{carets, compose, put_caret};
use crate::link::{News, Why};
use crate::model::{Gesture, Language, Leaf, LocaleId, Model, Page, Scope, Value};
use crate::pages::CARDS;
use crate::panel::{LEAST_WIDTH, Panel, bind_keys};
use crate::start::{Start, Startup};
use crate::state::{Reach, Redrawn, State, Trouble, Unstarted, View};
use crate::system::System;
use crate::theme::{self, Theme};
use crate::window;
use crate::words::{self, W};
use gpui::{AppContext as _, Bounds, Entity, KeyUpEvent, Keystroke, Modifiers};
use gpui::{MouseButton, Pixels, Point, ScaledPixels, TestAppContext, VisualTestContext};
use gpui::{point, px, size};
use gpui_base::Root;
use redrawn_config::RUNS_ALREADY;
use redrawn_config::look::{Act, WITHOUT_FILE};
use redrawn_config::pipe::{Ask, Listed, Report, Status};
use std::cell::{Cell, RefCell};
use std::os::windows::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::rc::Rc;
use std::time::Duration;
use std::{fs, io};

mod add;
mod cards;
mod colour;
mod condition;
mod drawing;
mod hlsl;
mod motion;
mod moves;
mod other_file;
mod rules;

const SAMPLE: &str = r##"# Mine.
[look]
corner = "squircle"
radius = 20 # large
border = 2
border_color = ["#ffffffa0", "#ffffff20"]

[[rule]]
match = { focused = false }
border = 1

[[rule]]
match = { exe = ["zen.exe", "photos.exe"] }
radius = 12
"##;

const CORNER_OF_ALL: &str = "[look]\ncorner = \"bevel\"\n";

struct Bench<'a> {
    folder: PathBuf,
    state: Entity<State>,
    panel: Entity<Panel>,
    asked: Rc<RefCell<Vec<Ask>>>,
    cx: &'a mut VisualTestContext,
}

impl Drop for Bench<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn zh_tw() -> LocaleId {
    LocaleId::from_code("zh-TW").expect("zh-TW locale must exist")
}

fn dress(locale: LocaleId, cx: &mut gpui::App) {
    gpui_base::init(cx);
    // Nobody waits for something to move here, but for the tests of just that.
    cx.set_reduce_motion(true);
    bind_keys(cx);
    words::set_locale(locale, cx);
    let system = System {
        dark: true,
        accents: [gpui::rgb(0x60cdff).into(); 3],
        shades: theme::blue(),
        text_scale: 1.,
        contrast: None,
    };
    theme::set(Theme::new(system), cx);
}

impl<'a> Bench<'a> {
    /// With a panel that is so high that all of a page is in sight.
    fn new(name: &str, text: &str, cx: &'a mut TestAppContext) -> Self {
        let name = format!("redrawn-gui-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("config.toml"), text).unwrap();
        cx.update(|cx| dress(LocaleId::EN, cx));
        let asked: Rc<RefCell<Vec<Ask>>> = Rc::default();
        let (its, file) = (asked.clone(), folder.join("config.toml"));
        let state = cx.new(|cx| {
            let model = Model::open(file);
            let ask = move |ask| its.borrow_mut().push(ask);
            State::new(model, Reach::only_asks(ask), cx)
        });
        let shown = state.clone();
        let mut panel_entity = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let panel = cx.new(|cx| Panel::new(shown, window, cx));
            panel_entity = Some(panel.clone());
            Root::new(panel, window, cx)
        });
        let panel = panel_entity.unwrap();
        // Fields are told of the focus only then.
        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(540.), px(2400.)));
        cx.run_until_parked();
        Self {
            folder,
            state,
            panel,
            asked,
            cx,
        }
    }

    fn file(&self) -> String {
        fs::read_to_string(self.folder.join("config.toml")).unwrap()
    }

    fn text(&mut self) -> String {
        self.with(|state| state.model().text().to_string())
    }

    fn with<R>(&mut self, f: impl FnOnce(&State) -> R) -> R {
        self.state.read_with(self.cx, |state, _| f(state))
    }

    fn change<R>(&mut self, f: impl FnOnce(&mut State, &mut gpui::Context<State>) -> R) -> R {
        let out = self.state.update(self.cx, f);
        self.cx.run_until_parked();
        out
    }

    fn own(&mut self, leaf: &str) -> Option<Value> {
        self.with(|state| state.shown(Leaf::of(leaf)).own)
    }

    fn previews(&self) -> usize {
        let is_preview = |ask: &&Ask| matches!(ask, Ask::Preview { .. });
        self.asked.borrow().iter().filter(is_preview).count()
    }

    fn wait(&mut self, ms: u64) {
        let time = Duration::from_millis(ms);
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn place(&mut self, what: &'static str) -> Bounds<Pixels> {
        let found = self.cx.debug_bounds(what);
        found.unwrap_or_else(|| panic!("{what} is not there"))
    }

    fn click(&mut self, at: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(at, left, none);
        // A finger is slower than a frame.
        self.frames();
        self.cx.simulate_mouse_up(at, left, none);
        self.cx.run_until_parked();
    }

    fn click_on(&mut self, what: &'static str) {
        let at = self.place(what).center();
        self.click(at);
    }

    /// Chooses in a menu, by the place of the entry.
    fn pick(&mut self, menu: &'static str, i: usize) {
        self.click_on(menu);
        self.click_on(["choice 0", "choice 1", "choice 2"][i]);
    }

    /// What stands at the right of the name in a row, or below it.
    fn control(&mut self, row: &'static str) -> Bounds<Pixels> {
        let leaf = match row {
            "Radius" => "radius",
            "Corner" => "corner",
            "Border" => "border",
            "BorderColour" => "border_color",
            "ShadowY" => "shadow_y",
            "Opacity" => "opacity",
            "Blur" => "blur",
            "BlurSaturation" => "blur_saturation",
            "ShowsThrough" => "xray",
            "Tint" => "shader",
            "Time" => "animation",
            "Pace" => "curve",
            "Open" => "open.style",
            "CloseIt" => "close.style",
            "Move" => "move.style",
            "Resize" => "resize.style",
            "Transition" => "transition.style",
            other => other.strip_prefix("row ").unwrap_or(other),
        };
        self.place(format!("{leaf} control").leak())
    }

    /// In a row, so far along the rail of its slider.
    fn rail(&mut self, row: &'static str, part: f32) -> Point<Pixels> {
        let all = self.control(row);
        let (from, to) = (all.left() + px(9.), all.right() - px(64. + 10. + 9.));
        point(from + (to - from) * part, all.top() + px(16.))
    }

    fn click_menu(&mut self, row: &'static str) {
        let menu = self.control(row);
        self.click(point(menu.left() + px(40.), menu.top() + px(16.)));
    }

    fn click_field(&mut self, row: &'static str) {
        let all = self.control(row);
        self.click(point(all.right() - px(28.), all.top() + px(16.)));
    }

    fn drag(&mut self, row: &'static str, from: f32, to: f32) {
        let (from, to) = (self.rail(row, from), self.rail(row, to));
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        for step in 1..=10 {
            let at = from + (to - from) * (step as f32 / 10.);
            self.cx.simulate_mouse_move(at, left, none);
        }
    }

    fn drop_at(&mut self, row: &'static str, part: f32) {
        let at = self.rail(row, part);
        let none = Modifiers::default();
        self.cx.simulate_mouse_up(at, MouseButton::Left, none);
    }

    /// To the field for the path of a corner.
    fn type_path(&mut self) {
        self.change(|state, cx| state.go_on(Leaf::of("corner"), cx));
        self.click_on("path");
    }

    fn unfold(&mut self) {
        self.change(|state, cx| {
            state.unfolded = CARDS.into();
            cx.notify();
        });
    }

    fn unfold_only(&mut self, card: &'static str) {
        self.change(|state, cx| {
            state.unfolded = [card].into();
            cx.notify();
        });
        self.frames();
    }

    fn fold(&mut self) {
        self.change(|state, cx| {
            state.unfolded.clear();
            cx.notify();
        });
    }

    fn is_open(&mut self, card: &str) -> bool {
        self.with(|state| state.unfolded.contains(card))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    /// A button waits for the key to come up, which `keys` never does.
    fn press(&mut self, key: &'static str) {
        self.keys(key);
        let keystroke = Keystroke::parse(key).unwrap();
        self.cx.simulate_event(KeyUpEvent { keystroke });
    }

    fn height(&mut self) -> Pixels {
        self.cx.update(|window, _| window.viewport_size().height)
    }

    /// Things move as they do for most people.
    fn with_motion(&mut self) {
        self.cx.update(|_, cx| cx.set_reduce_motion(false));
    }

    fn scale_text(&mut self, to: f32) {
        self.cx.update(|_, cx| {
            let mut theme = theme::theme(cx);
            theme.text_scale = to;
            theme::set(theme, cx);
        });
    }

    /// Tests have no next frame of their own.
    fn frames(&mut self) {
        for _ in 0..4 {
            self.cx.update(|window, _| window.refresh());
            self.cx.run_until_parked();
        }
    }

    /// In a panel that is 500 high.
    fn expect_seen(&mut self, row: &'static str) {
        self.frames();
        let row = self.place(row);
        assert!(row.top() > px(100.) && row.bottom() < px(500.), "{row:?}");
    }

    /// What is painted behind something with the mouse on it.
    fn under_mouse(&mut self, what: &'static str) -> gpui::Background {
        self.behind(what, what)
    }

    /// The same with the mouse on something else.
    fn behind(&mut self, what: &'static str, mouse: &'static str) -> gpui::Background {
        let (at, mouse) = (self.place(what), self.place(mouse).center());
        let none = Modifiers::default();
        self.cx.simulate_mouse_move(mouse, None, none);
        self.frames();
        self.cx.update(|window, _| {
            let at = at.scale(window.scale_factor());
            let quads = window.painted_quads();
            let mut its = quads.iter().rev().filter(|quad| {
                let away = quad.bounds.origin - at.origin;
                away.x.0.abs() < 1. && away.y.0.abs() < 1. && !quad.background.is_transparent()
            });
            its.next().expect("nothing is painted there").background
        })
    }

    /// redrawn is there, with these windows.
    fn connected(&mut self, windows: Vec<Listed>) {
        self.change(|state, cx| {
            state.hear(News::Here, cx);
            let status = Status {
                on: true,
                ..Default::default()
            };
            state.hear(News::Report(Report::Status(status)), cx);
            state.hear(News::Report(Report::Windows(windows)), cx);
        });
    }
}

fn listed(exe: &str, title: &str, focused: bool) -> Listed {
    Listed {
        window: 1,
        exe: exe.into(),
        title: title.into(),
        dark: true,
        focused,
        place: [0; 4],
    }
}

fn number(n: f64) -> Option<Value> {
    Some(Value::Number(n))
}

#[gpui::test]
fn a_drag_is_seen_at_once_and_saved_when_it_ends(cx: &mut TestAppContext) {
    let mut bench = Bench::new("drag", SAMPLE, cx);
    bench.drag("Radius", 0.4, 0.75);
    assert_eq!(bench.own("radius"), number(36.));
    assert!(bench.previews() > 3);
    assert_eq!(bench.file(), SAMPLE);
    // Not even if it takes long.
    bench.wait(3000);
    assert_eq!(bench.file(), SAMPLE);
    bench.drop_at("Radius", 0.75);
    let saved = SAMPLE.replace("radius = 20 # large", "radius = 36 # large");
    assert_eq!(bench.file(), saved);
    // All of it is one step.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), SAMPLE);
    bench.keys("ctrl-shift-z");
    assert_eq!(bench.file(), saved);
    bench.keys("ctrl-z ctrl-y");
    assert_eq!(bench.file(), saved);
}

#[gpui::test]
fn keys_on_a_slider_are_saved_when_they_rest(cx: &mut TestAppContext) {
    let mut bench = Bench::new("keys", SAMPLE, cx);
    let at = bench.rail("Radius", 0.5);
    bench.click(at);
    assert_eq!(bench.own("radius"), number(24.));
    let before = bench.file();
    bench.keys("right right up left pageup");
    assert_eq!(bench.own("radius"), number(36.));
    assert_eq!(bench.file(), before);
    bench.wait(900);
    assert!(bench.file().contains("radius = 36 # large"));
    bench.keys("end");
    assert_eq!(bench.own("radius"), number(48.));
    // Further than the slider goes, but not than the file.
    bench.keys("right");
    assert_eq!(bench.own("radius"), number(49.));
    bench.keys("home left");
    assert_eq!(bench.own("radius"), number(0.));
    // Keys close to each other are one step, and those after a rest another.
    bench.keys("ctrl-z");
    assert_eq!(bench.own("radius"), number(36.));
    bench.keys("ctrl-z");
    assert_eq!(bench.own("radius"), number(24.));
}

#[gpui::test]
fn what_is_typed_counts_after_a_rest(cx: &mut TestAppContext) {
    let mut bench = Bench::new("typed", SAMPLE, cx);
    bench.click_field("Radius");
    // All of it is selected, so that it is replaced.
    bench.keys("3 0");
    assert_eq!(bench.own("radius"), number(20.));
    bench.wait(750);
    assert_eq!(bench.own("radius"), number(30.));
    assert!(bench.file().contains("radius = 30 # large"));
    bench.keys("up");
    assert_eq!(bench.own("radius"), number(31.));
    bench.keys("ctrl-a 1 2 , 5 enter");
    assert_eq!(bench.own("radius"), number(12.5));
    // All of one visit is one step, also right from the field.
    bench.keys("ctrl-z");
    assert_eq!(bench.own("radius"), number(20.));
    bench.keys("4 5 escape");
    bench.wait(750);
    assert_eq!(bench.own("radius"), number(20.));
}

#[gpui::test]
fn a_rest_leaves_what_is_typed_as_it_is(cx: &mut TestAppContext) {
    let mut bench = Bench::new("typed-point", SAMPLE, cx);
    bench.click_field("Radius");
    bench.keys("1 2 .");
    bench.wait(750);
    assert_eq!(bench.own("radius"), number(12.));
    bench.keys("0");
    bench.wait(750);
    bench.keys("5");
    bench.wait(750);
    assert_eq!(bench.own("radius"), number(12.05));
    // What changes otherwise is shown all the same.
    fs::write(bench.folder.join("config.toml"), "[look]\nradius = 7\n").unwrap();
    bench.wait(600);
    bench.keys("end 5 enter");
    assert_eq!(bench.own("radius"), number(75.));
}

#[gpui::test]
fn a_wrong_number_is_said_and_changes_nothing(cx: &mut TestAppContext) {
    let mut bench = Bench::new("wrong", SAMPLE, cx);
    let height = bench.place("Radius").size.height;
    bench.click_field("Radius");
    bench.keys("4 0 0 enter");
    assert_eq!(bench.own("radius"), number(20.));
    // There is a line more now.
    assert!(bench.place("Radius").size.height > height);
    // What is wrong is undone in the field, not the last change.
    bench.keys("ctrl-z ctrl-z ctrl-z");
    assert_eq!(bench.own("radius"), number(20.));
    bench.keys("ctrl-a");
    bench.keys("x enter");
    assert!(bench.place("Radius").size.height > height);
    // It does not stay for other windows.
    bench.click_on("scope 1");
    bench.click_on("scope 0");
    assert_eq!(bench.place("Radius").size.height, height);
    assert_eq!(bench.file(), SAMPLE);
}

#[gpui::test]
fn what_is_being_typed_is_for_the_windows_that_it_was_typed_for(cx: &mut TestAppContext) {
    let mut bench = Bench::new("scope", SAMPLE, cx);
    bench.click_field("Radius");
    bench.keys("7");
    bench.click_on("scope 2");
    assert_eq!(bench.own("radius"), number(12.));
    bench.wait(750);
    assert!(bench.file().contains("radius = 7 # large"));
    assert!(bench.file().contains("radius = 12"));
}

#[gpui::test]
fn a_value_goes_back_to_where_it_is_from(cx: &mut TestAppContext) {
    let mut bench = Bench::new("reset", SAMPLE, cx);
    bench.click_on("scope 2");
    bench.click_on("reset radius");
    assert_eq!(bench.own("radius"), None);
    assert!(!bench.file().contains("radius = 12"));
    // The slider has the focus now, and can go on.
    bench.keys("right");
    assert_eq!(bench.own("radius"), number(21.));
}

#[gpui::test]
fn a_rule_shows_what_all_windows_have_until_it_has_its_own(cx: &mut TestAppContext) {
    let mut bench = Bench::new("until-own", SAMPLE, cx);
    bench.click_on("scope 2");
    // The rule before it has another one, and is for some of the same windows.
    let shown = bench.with(|state| state.shown(Leaf::of("border")).value().clone());
    assert_eq!(shown, Value::Number(2.));
    bench.frames();
    assert!(has_accent(&mut bench, "Border"));
    bench.drag("Border", 0.2, 0.6);
    bench.drop_at("Border", 0.6);
    assert_eq!(bench.own("border"), number(6.));
}

#[gpui::test]
fn an_undo_goes_to_what_it_changes(cx: &mut TestAppContext) {
    let mut bench = Bench::new("goes", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.change(|state, cx| state.go_on(Leaf::of("shadow_y"), cx));
    bench.drag("ShadowY", 0.1, 0.5);
    bench.drop_at("ShadowY", 0.5);
    let changed = bench.own("shadow_y");
    assert_eq!(changed, number(15.));
    bench.click_on("scope 0");
    bench.click_on("tab 2");
    bench.fold();
    assert_eq!(bench.with(|state| state.page()), Page::Motion);
    // From the list, where the focus is now.
    bench.keys("ctrl-z");
    let at = bench.with(|state| (state.scope(), state.page(), state.framed()));
    let leaf = Some(Leaf::of("shadow_y"));
    assert_eq!(at, (Scope::Rule(0), Page::Shape, leaf));
    assert!(bench.is_open("shadow"));
    assert_eq!(bench.own("shadow_y"), None);
    bench.place("ShadowY");
    bench.wait(1300);
    assert_eq!(bench.with(|state| state.framed()), None);
    // With the buttons as well.
    bench.click_on("redo");
    assert_eq!(bench.own("shadow_y"), changed);
    bench.click_on("undo");
    assert_eq!(bench.own("shadow_y"), None);
}

#[gpui::test]
fn an_undo_brings_its_row_into_sight(cx: &mut TestAppContext) {
    let mut bench = Bench::new("sight", SAMPLE, cx);
    bench.change(|state, cx| state.go_on(Leaf::of("shadow_y"), cx));
    bench.drag("ShadowY", 0.1, 0.5);
    bench.drop_at("ShadowY", 0.5);
    bench.cx.simulate_resize(size(px(540.), px(500.)));
    bench.cx.run_until_parked();
    bench.keys("ctrl-z");
    bench.expect_seen("ShadowY");
}

#[gpui::test]
fn what_a_key_goes_to_comes_into_sight(cx: &mut TestAppContext) {
    let mut bench = Bench::new("key", SAMPLE, cx);
    bench.unfold();
    bench.cx.simulate_resize(size(px(540.), px(500.)));
    // From the list to the end of the page, over the buttons at the top.
    bench.keys("shift-tab shift-tab");
    bench.expect_seen("ShadowY");
    // And around again: close, list, both ways to add a rule, the settings, more, tabs, the first card.
    bench.keys("tab tab tab tab tab tab tab tab");
    bench.expect_seen("Corner");
    // It stays away when the user has scrolled it there.
    let at = point(px(400.), px(400.));
    let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(-300.)));
    bench.cx.simulate_event(gpui::ScrollEvent {
        position: at,
        delta,
        ..Default::default()
    });
    bench.frames();
    assert!(bench.place("Corner").bottom() < px(0.));
}

#[gpui::test]
fn the_list_is_used_with_keys(cx: &mut TestAppContext) {
    let mut bench = Bench::new("list", SAMPLE, cx);
    let mut seen = vec![];
    for key in ["down", "down", "down", "up", "home", "end"] {
        bench.keys(key);
        seen.push(bench.with(|state| state.scope()));
    }
    let [one, two] = [Scope::Rule(0), Scope::Rule(1)];
    // The last one of the file wins, so it is on top.
    assert_eq!(seen, [two, one, one, two, Scope::All, one]);
}

#[gpui::test]
fn a_narrow_panel_has_a_menu_for_the_list(cx: &mut TestAppContext) {
    let mut bench = Bench::new("narrow", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(479.), px(720.)));
    bench.cx.run_until_parked();
    assert!(bench.cx.debug_bounds("scope 1").is_none());
    bench.click_on("scope");
    bench.click_on("scope 2");
    assert_eq!(bench.with(|state| state.scope()), Scope::Rule(1));
    assert!(bench.cx.debug_bounds("scope 1").is_none());
    // The same with keys, from the button that has the focus again.
    bench.press("enter");
    bench.keys("down");
    bench.keys("enter");
    assert_eq!(bench.with(|state| state.scope()), Scope::Rule(0));
    assert!(bench.cx.debug_bounds("scope 1").is_none());
}

#[gpui::test]
fn tabs_turn_the_page_with_arrows(cx: &mut TestAppContext) {
    let mut bench = Bench::new("tabs", SAMPLE, cx);
    bench.click_on("tab 0");
    bench.keys("right");
    assert_eq!(bench.with(|state| state.page()), Page::Effects);
    bench.keys("left left");
    assert_eq!(bench.with(|state| state.page()), Page::Motion);
}

#[gpui::test]
fn the_line_below_a_tab_grows_from_its_middle(cx: &mut TestAppContext) {
    let mut bench = Bench::new("tab-line", SAMPLE, cx);
    bench.with_motion();
    bench.click_on("tab 1");
    bench.wait(30);
    bench.frames();
    let (between, tab) = (bench.place("line"), bench.place("tab 1"));
    bench.wait(200);
    bench.frames();
    let line = bench.place("line");
    assert_eq!((line.size.width, line.size.height), (px(16.), px(3.)));
    assert!(between.size.width > px(4.) && between.size.width < px(16.));
    for line in [between, line] {
        assert!((line.center().x - tab.center().x).abs() <= px(1.));
        assert_eq!(line.bottom(), tab.bottom());
    }
}

#[gpui::test]
fn a_corner_is_chosen_with_keys(cx: &mut TestAppContext) {
    let mut bench = Bench::new("choice", SAMPLE, cx);
    let menu = bench.control("Corner").center();
    bench.click(menu);
    bench.keys("down enter");
    assert_eq!(bench.own("corner"), Some(Value::text("square")));
    // By its first letter, and nothing with Escape.
    bench.keys("down n enter");
    assert_eq!(bench.own("corner"), Some(Value::text("notch")));
    bench.keys("enter up escape");
    assert_eq!(bench.own("corner"), Some(Value::text("notch")));
    // What is still another corner is drawn, and goes on from this one.
    bench.keys("enter end enter");
    assert!(bench.is_open("corner"));
    bench.keys("up");
    bench.wait(900);
    let path = "M0,1 C0.333,0.99 0.667,1 1,1 C1,0.667 0.99,0.333 1,0";
    assert_eq!(bench.own("corner"), Some(Value::text(path)));
}

/// What is round in there, in pixels of the screen: from the first thing painted to the last.
fn round(bench: &mut Bench, what: &'static str) -> Vec<Bounds<ScaledPixels>> {
    let all = bench.place(what);
    bench.cx.update(|window, _| {
        let all = all.scale(window.scale_factor());
        let quads = window.painted_quads().into_iter().filter(|quad| {
            let half = quad.bounds.size.height / 2.;
            quad.corner_radii.top_left == half && all.contains(&quad.bounds.center())
        });
        quads.map(|quad| quad.bounds).collect()
    })
}

fn dot(bench: &mut Bench, what: &'static str) -> Bounds<ScaledPixels> {
    *round(bench, what).last().expect("nothing round is there")
}

#[gpui::test]
fn the_dot_of_a_switch_moves(cx: &mut TestAppContext) {
    let mut bench = Bench::new("switch-moves", "[look]\nshadow = true\n", cx);
    let on = dot(&mut bench, "toggle shadow").center().x;
    bench.with_motion();
    bench.click_on("toggle shadow");
    bench.wait(50);
    bench.frames();
    let between = dot(&mut bench, "toggle shadow").center().x;
    bench.wait(400);
    bench.frames();
    let off = dot(&mut bench, "toggle shadow").center().x;
    assert_eq!(
        (on - off).0,
        20. * bench.cx.update(|window, _| window.scale_factor())
    );
    assert!(between < on && between > off, "{between:?}");
}

#[gpui::test]
fn a_dot_is_in_the_middle_at_every_scale(cx: &mut TestAppContext) {
    let mut bench = Bench::new("dots", "", cx);
    bench.connected(vec![listed("zen.exe", "Zen", false)]);
    bench.click_on("add from window");
    bench.click_on("pick window 0");
    for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
        bench.cx.update(|window, _| window.set_scale_factor(scale));
        bench.frames();
        for what in ["power", "by exe"] {
            let all = round(&mut bench, what);
            let (track, dot) = (all[0], all[all.len() - 1]);
            let (above, below) = (dot.top() - track.top(), track.bottom() - dot.bottom());
            assert_eq!(above, below, "{what} at {scale}: {track:?} {dot:?}");
        }
    }
}

#[gpui::test]
fn dots_grow_under_the_mouse_and_stay_in_the_middle(cx: &mut TestAppContext) {
    let mut bench = Bench::new("dots-grow", "[look]\nradius = 20\n", cx);
    bench.connected(vec![listed("zen.exe", "Zen", false)]);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    // How wide and how high a dot is with the mouse beside it, on it, and held down on it.
    let knob = ([10., 10.], [14., 14.], [9., 9.]);
    for (what, away, [still, over, down]) in [
        (
            "toggle shadow",
            "head shadow",
            [[12.; 2], [14.; 2], [17., 14.]],
        ),
        ("radius control", "head shadow", [knob.0, knob.1, knob.2]),
        ("by exe", "add confirm", [[12.; 2], [14.; 2], [10.; 2]]),
    ] {
        if what == "by exe" {
            bench.click_on("add from window");
            bench.click_on("pick window 0");
        }
        let scale = bench.cx.update(|window, _| window.scale_factor());
        let away = bench.place(away).origin + point(px(4.), px(4.));
        let on = |bench: &mut Bench| dot(bench, what).center().map(|it| px(it.0 / scale));
        let expect = |bench: &mut Bench, size: [f32; 2], why: &str| {
            bench.frames();
            let all = round(bench, what);
            let it = all[all.len() - 1];
            let now = [it.size.width, it.size.height].map(|it| it.0 / scale);
            assert_eq!(now, size, "{what} {why}");
            let around = all.iter().rfind(|all| all.size.height > it.size.height);
            let around = around.expect("it is in something");
            let (above, below) = (it.top() - around.top(), around.bottom() - it.bottom());
            assert_eq!(above, below, "{what} {why}: {around:?} {it:?}");
        };
        bench.cx.simulate_mouse_move(away, None, none);
        expect(&mut bench, still, "beside");
        let at = on(&mut bench);
        bench.cx.simulate_mouse_move(at, None, none);
        expect(&mut bench, over, "over");
        bench.cx.simulate_mouse_down(at, left, none);
        expect(&mut bench, down, "down");
        bench.cx.simulate_mouse_move(away, left, none);
        bench.cx.simulate_mouse_up(away, left, none);
        expect(&mut bench, still, "beside again");
    }
}

#[gpui::test]
fn squareness_is_the_number_of_the_corner(cx: &mut TestAppContext) {
    let mut bench = Bench::new("squareness", SAMPLE, cx);
    bench.unfold();
    let at = bench.rail("Squareness", 0.5);
    bench.click(at);
    bench.keys("right");
    assert_eq!(bench.own("corner"), number(4.1));
    // A drawn corner has none.
    let drawn = Value::text("M0,1 L1,0");
    bench
        .change(|state, cx| {
            let gesture = state.new_drag();
            state.set(Leaf::of("corner"), drawn.clone(), gesture, cx)
        })
        .unwrap();
    bench.drag("Squareness", 0.1, 0.9);
    bench.drop_at("Squareness", 0.9);
    assert_eq!(bench.own("corner"), Some(drawn));
}

#[gpui::test]
fn a_path_that_is_none_is_said(cx: &mut TestAppContext) {
    let mut bench = Bench::new("path", SAMPLE, cx);
    bench.type_path();
    let height = bench.place("OwnCorner").size.height;
    for wrong in ["M 0 1 L", "round", "nothing"] {
        bench.keys("ctrl-a");
        bench.cx.simulate_input(wrong);
        bench.wait(750);
        assert!(bench.place("OwnCorner").size.height > height, "{wrong}");
        assert_eq!(bench.own("corner"), Some(Value::text("squircle")));
    }
    // It is one of the stations of Tab, and takes none itself.
    bench.keys("ctrl-a");
    bench.cx.simulate_input("M0,1 L1,0");
    bench.keys("tab");
    assert_eq!(bench.own("corner"), Some(Value::text("M0,1 L1,0")));
}

#[gpui::test]
fn each_corner_can_be_on_its_own(cx: &mut TestAppContext) {
    let mut bench = Bench::new("four", SAMPLE, cx);
    bench.unfold_only("radius");
    let radii = |all: [f64; 4]| Some(Value::List(all.map(Value::Number).into()));
    bench.click_field("LowerLeft");
    bench.keys("5 enter");
    assert_eq!(bench.own("radius"), radii([20., 20., 20., 5.]));
    // Four that are the same are one in the file.
    bench.click_field("LowerLeft");
    bench.keys("ctrl-a 2 0 enter");
    assert_eq!(bench.own("radius"), number(20.));
    assert!(bench.file().contains("radius = 20 # large"));
    bench.unfold_only("corner");
    bench.click_menu("UpperRight");
    bench.click_on("choice 3");
    let [round, bevel] = ["squircle", "bevel"].map(Value::text);
    let all = vec![round.clone(), bevel, round.clone(), round];
    assert_eq!(bench.own("corner"), Some(Value::List(all)));
    // The first row is for all of them. Its menu begins with what they are now.
    bench.click_menu("Corner");
    bench.click_on("choice 1");
    assert_eq!(bench.own("corner"), Some(Value::text("round")));
}

#[gpui::test]
fn one_corner_or_all_are_drawn_as_the_menu_says(cx: &mut TestAppContext) {
    let mut bench = Bench::new("which-corner", CORNER_OF_ALL, cx);
    bench.change(|state, cx| state.go_on(Leaf::of("corner"), cx));
    bench.frames();
    let is_path = |value: &Value| matches!(value, Value::Text(path) if path.starts_with('M'));
    // The lower right one, which is the last one in the menu.
    bench.click_menu("OwnCorner");
    bench.click_on("choice 4");
    assert_eq!(bench.own("corner"), Some(Value::text("bevel")));
    bench.click_on("picture");
    bench.keys("up");
    let Some(Value::List(all)) = bench.own("corner") else {
        panic!()
    };
    assert!(is_path(&all[2]), "{all:?}");
    assert!([0, 1, 3].iter().all(|i| all[*i] == Value::text("bevel")));
    // All are as that one from then on.
    bench.click_menu("OwnCorner");
    bench.click_on("choice 0");
    assert_eq!(bench.own("corner"), Some(all[2].clone()));
}

#[gpui::test]
fn one_corner_stays_the_one_that_is_drawn_while_all_are_the_same(cx: &mut TestAppContext) {
    let text = "[look]\ncorner = [\"round\", \"M0,1 L1,0\", \"M0,1 L1,0\", \"M0,1 L1,0\"]\n";
    let mut bench = Bench::new("same-corner", text, cx);
    bench.type_path();
    bench.keys("ctrl-a");
    bench.cx.simulate_input("M0,1 L1,0");
    bench.keys("enter");
    let line = Value::text("M0,1 L1,0");
    assert_eq!(bench.own("corner"), Some(line.clone()));
    bench.keys("ctrl-a");
    bench.cx.simulate_input("M0,1 L0.5,0.5 L1,0");
    bench.keys("enter");
    let first = Value::text("M0,1 L0.5,0.5 L1,0");
    let all = vec![first, line.clone(), line.clone(), line];
    assert_eq!(bench.own("corner"), Some(Value::List(all)));
}

#[gpui::test]
fn a_shadow_that_is_off_has_nothing_to_set(cx: &mut TestAppContext) {
    let text = "[look]\nshadow = false\nshadow_size = 10\n";
    let mut bench = Bench::new("no-shadow", text, cx);
    bench.change(|state, cx| state.go_on(Leaf::of("shadow_y"), cx));
    bench.frames();
    let at = bench.rail("row shadow_size", 0.9);
    bench.click(at);
    bench.click_field("row shadow_size");
    bench.keys("2 enter");
    assert_eq!(bench.file(), text);
    let all = bench.control("row shadow");
    bench.click(point(all.right() - px(20.), all.center().y));
    bench.frames();
    bench.click(at);
    assert!(matches!(bench.own("shadow_size"), Some(Value::Number(n)) if n > 10.));
}

#[gpui::test]
fn a_colour_is_picked(cx: &mut TestAppContext) {
    let mut bench = Bench::new("colour", SAMPLE, cx);
    bench.unfold();
    bench.click_menu("BorderColour");
    // White has no hue, but the slider for it moves, and what comes next goes by it.
    bench.keys("pageup tab end");
    let both = |top: &str, bottom: &str| Some(Value::List([top, bottom].map(Value::text).into()));
    assert_eq!(bench.own("border_color"), both("#ff2b00a0", "#ffffff20"));
    bench.keys("tab tab home");
    assert_eq!(bench.own("border_color"), both("#ff2b0000", "#ffffff20"));
    bench.keys("tab ctrl-a 1 2 3 4 5 6 enter");
    assert_eq!(bench.own("border_color"), both("#123456", "#ffffff20"));
    // One for both sides.
    bench.keys("tab");
    bench.press("space");
    assert_eq!(bench.own("border_color"), Some(Value::text("#123456")));
    bench.keys("shift-tab ctrl-a 6 5 4 3 2 1 enter");
    assert_eq!(bench.own("border_color"), Some(Value::text("#654321")));
    // Back to the button, from where it opens again.
    bench.keys("escape");
    bench.press("enter");
    bench.keys("tab tab tab home");
    assert_eq!(bench.own("border_color"), Some(Value::text("#65432100")));
}

#[gpui::test]
fn everything_is_reached_with_tab(cx: &mut TestAppContext) {
    let mut bench = Bench::new("tab", SAMPLE, cx);
    bench.connected(vec![]);
    let focused = |bench: &mut Bench| {
        bench
            .cx
            .update(|window, cx| window.focused(cx).map(|focus| format!("{focus:?}")))
            .expect("something has the focus")
    };
    let begin = focused(&mut bench);
    let mut seen = vec![begin.clone()];
    for _ in 0..60 {
        bench.keys("tab");
        let now = focused(&mut bench);
        if now == begin {
            break;
        }
        assert!(!seen.contains(&now), "a circle without the beginning");
        seen.push(now);
    }
    // The list, both ways to add a rule, what else there is for it and the tabs; each card, and in it two for the corner
    // and its reset, three for its size, three for the border and the shadow; power, the settings and close, as undo is off.
    assert_eq!(seen.len(), 5 + 4 + 2 + 3 + 3 + 1 + 3);
    for i in (0..seen.len()).rev() {
        bench.keys("shift-tab");
        assert_eq!(focused(&mut bench), seen[i]);
    }
}

#[gpui::test]
fn everything_is_said_in_both_languages(cx: &mut TestAppContext) {
    let mut bench = Bench::new("tongues", SAMPLE, cx);
    bench.connected(vec![listed("zen.exe", "A video", true)]);
    let count = |bench: &mut Bench| {
        bench.cx.update(|_, cx| {
            let state = bench.state.read(cx);
            let rules = state.model().rules();
            let rule = crate::names::rule(&rules[1].name, cx);
            (rule.to_string(), words::t(W::OneWindow, cx).to_string())
        })
    };
    assert_eq!(
        count(&mut bench),
        ("zen.exe and 1 more".into(), "1 window".into())
    );
    bench
        .cx
        .update(|_, cx| words::speak(Language::Locale(zh_tw()), cx));
    bench.cx.run_until_parked();
    assert_eq!(
        count(&mut bench),
        ("zen.exe 等 2 個".into(), "1 個視窗".into())
    );
}

#[gpui::test]
fn sources_are_named(cx: &mut TestAppContext) {
    let mut bench = Bench::new("sources", SAMPLE, cx);
    let from = |bench: &mut Bench, scope, leaf: &str| {
        bench.change(|state, cx| state.select(scope, cx));
        bench.cx.update(|_, cx| {
            let state = bench.state.read(cx);
            let leaf = Leaf::of(leaf);
            let from = crate::names::from(leaf, &state.shown(leaf), state.scope(), cx);
            [from.short, from.long].map(String::from)
        })
    };
    let two = Scope::Rule(1);
    assert_eq!(
        from(&mut bench, Scope::All, "radius"),
        ["Default", "Default: 21"]
    );
    let all = ["From “All windows”", "From “All windows”: Squircle"];
    assert_eq!(from(&mut bench, two, "corner"), all);
    // The rule before it does not count.
    let all = ["From “All windows”", "From “All windows”: 2"];
    assert_eq!(from(&mut bench, two, "border"), all);
    // Nor does the rule that there is without a file.
    let text = format!("{WITHOUT_FILE}\n[[rule]]\nmatch = {{ exe = 'zen.exe' }}\n");
    fs::write(bench.folder.join("config.toml"), text).unwrap();
    bench.wait(600);
    let corner = ["Default", "Default: Superellipse 2.618"];
    assert_eq!(from(&mut bench, Scope::All, "corner"), corner);
    let colours = ["Default", "Default: #ffffff25 / #ffffff0e"];
    for scope in [Scope::All, Scope::Rule(1)] {
        assert_eq!(from(&mut bench, scope, "border_color"), colours);
    }
}

#[gpui::test]
fn windows_are_counted_only_when_they_are_known(cx: &mut TestAppContext) {
    let mut bench = Bench::new("windows", SAMPLE, cx);
    let count = |state: &State| state.windows_of(1).map(|all| all.len());
    assert_eq!(bench.with(count), None);
    bench.connected(vec![
        listed("zen.exe", "A video", true),
        listed("code.exe", "main.rs", false),
    ]);
    assert_eq!(bench.with(count), Some(1));
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    assert_eq!(bench.with(count), None);
    assert_eq!(bench.with(|state| state.desk().windows.len()), 0);
}

#[gpui::test]
fn redrawn_is_asked_only_what_it_has_to_know(cx: &mut TestAppContext) {
    let mut bench = Bench::new("asked", SAMPLE, cx);
    bench.connected(vec![]);
    // It has read the file by itself.
    assert_eq!(*bench.asked.borrow(), [Ask::List]);
    bench.asked.borrow_mut().clear();
    // What it has not seen yet, because it has just begun.
    bench.drag("Radius", 0.4, 0.75);
    bench.asked.borrow_mut().clear();
    bench.change(|state, cx| {
        state.hear(News::Gone(Why::NotRunning), cx);
        state.hear(News::Here, cx);
    });
    assert_eq!(bench.previews(), 1);
    assert_eq!(
        bench.with(|state| state.redrawn().clone()),
        Redrawn::Gone(Why::NotRunning)
    );
}

#[gpui::test]
fn a_file_that_others_change_is_read_again(cx: &mut TestAppContext) {
    let mut bench = Bench::new("outside", SAMPLE, cx);
    bench.click_on("scope 2");
    let file = bench.folder.join("config.toml");
    fs::write(&file, "[look]\nradius = 5\n").unwrap();
    bench.wait(600);
    assert_eq!(bench.with(|state| state.scope()), Scope::All);
    assert_eq!(bench.own("radius"), number(5.));
    // With a mistake in it, nothing can be changed until that is gone.
    fs::write(&file, "[look]\nradius = five\n").unwrap();
    bench.wait(600);
    assert!(bench.with(|state| state.is_locked()));
    bench.drag("Radius", 0.4, 0.75);
    bench.drop_at("Radius", 0.75);
    assert_eq!(bench.text(), "[look]\nradius = 5\n");
    bench.click_on("tab 1");
    assert_eq!(bench.with(|state| state.page()), Page::Effects);
    fs::write(&file, "[look]\nradius = 6\n").unwrap();
    bench.wait(600);
    assert_eq!(bench.own("radius"), number(6.));
}

#[gpui::test]
fn what_cannot_be_saved_is_tried_again(cx: &mut TestAppContext) {
    let mut bench = Bench::new("locked", SAMPLE, cx);
    let file = bench.folder.join("config.toml");
    let set_locked = |on: bool| {
        let mut rights = fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(on);
        fs::set_permissions(&file, rights).unwrap();
    };
    set_locked(true);
    let at = bench.rail("Radius", 0.5);
    bench.click(at);
    // For a moment, that is nothing to speak of.
    assert_eq!(bench.with(|state| state.trouble()), None);
    bench.wait(30);
    set_locked(false);
    bench.wait(30);
    assert!(bench.file().contains("radius = 24"));
    set_locked(true);
    let at = bench.rail("Radius", 0.25);
    bench.click(at);
    for _ in 0..5 {
        bench.wait(30);
    }
    assert_eq!(bench.with(|state| state.trouble()), Some(Trouble::NotSaved));
    set_locked(false);
    bench.wait(600);
    assert_eq!(bench.with(|state| state.trouble()), None);
    assert!(!bench.file().contains("radius = 24"));
    assert_eq!(bench.file(), bench.text());
}

#[gpui::test]
fn closing_saves_what_is_still_being_typed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("close", SAMPLE, cx);
    bench.click_field("Radius");
    bench.keys("9");
    bench.cx.simulate_close();
    assert!(bench.file().contains("radius = 9 # large"));
}

/// The caret goes through what an input method composes.
#[gpui::test]
fn the_caret_moves_in_a_composition(cx: &mut TestAppContext) {
    let mut bench = Bench::new("caret", SAMPLE, cx);
    bench.type_path();
    bench.cx.simulate_input("ab");
    let put = |bench: &mut Bench, at: usize, length: usize| {
        bench.cx.update(|window, cx| {
            put_caret(Caret { at, length }, window, cx);
        });
        bench.cx.run_until_parked();
    };
    let selected = |bench: &mut Bench| bench.cx.update(|window, cx| compose(None, window, cx));
    let text = Some("今天晚上");
    bench.cx.update(|window, cx| compose(text, window, cx));
    bench.cx.run_until_parked();
    assert_eq!(selected(&mut bench), 6..6);
    // What is drawn counts, not only what is selected.
    let drawn = |bench: &mut Bench| bench.cx.update(carets);
    let [at_end, usual] = drawn(&mut bench);
    let off = at_end.origin - usual.origin;
    assert!(off.x.abs() <= px(1.) && off.y.abs() <= px(1.), "{off:?}");
    put(&mut bench, 1, 4);
    assert_eq!(selected(&mut bench), 3..3);
    let [after_one, _] = drawn(&mut bench);
    put(&mut bench, 0, 4);
    let [at_start, _] = drawn(&mut bench);
    assert!(at_start.left() < after_one.left() && after_one.left() < at_end.left());
    assert_eq!(after_one.top(), at_end.top());
    put(&mut bench, 1, 4);
    // About another text than there is by now.
    put(&mut bench, 2, 3);
    assert_eq!(selected(&mut bench), 3..3);
    // As long as it is not finished, it is not looked at.
    bench.wait(750);
    assert_eq!(bench.own("corner"), Some(Value::text("squircle")));
}

#[gpui::test]
fn glass_controls_update_settings(cx: &mut TestAppContext) {
    let mut bench = Bench::new("glass", SAMPLE, cx);
    bench.click_on("tab 1");
    bench.unfold();
    bench.drag("Opacity", 0.9, 0.5);
    bench.drop_at("Opacity", 0.5);
    assert_eq!(bench.own("opacity"), number(0.5));
    bench.click_field("Blur");
    // Further than the slider goes.
    bench.keys("8 0 enter");
    bench.click_field("BlurSaturation");
    bench.keys("1 . 5 enter");
    assert_eq!(bench.own("blur"), number(80.));
    assert_eq!(bench.own("blur_saturation"), number(1.5));
    let menu = bench.control("ShowsThrough").center();
    bench.click(menu);
    bench.click_on("choice 1");
    assert_eq!(bench.own("xray"), Some(Value::Bool(false)));
    bench.keys("enter up enter");
    assert_eq!(bench.own("xray"), Some(Value::Bool(true)));
    assert!(bench.file().contains("xray = true"));
}

#[gpui::test]
fn colours_open_where_there_is_room_for_all_of_them(cx: &mut TestAppContext) {
    let mut bench = Bench::new("colours-room", "", cx);
    bench.unfold();
    let mut opened = |height: Pixels| {
        let width = px(window::SIZE.0 as f32);
        bench.cx.simulate_resize(size(width, height));
        bench.frames();
        // Not the whole control, in which the two colours may stand one below the other.
        bench.click_on("well 0");
        bench.frames();
        let (button, picker) = (bench.place("well 0"), bench.place("picker"));
        bench.keys("escape");
        bench.frames();
        (button, picker)
    };
    let (button, picker) = opened(px(2400.));
    let whole = picker.size.height;
    assert!(button.top() >= whole + AWAY, "no room above {button:?}");
    // The lowest panel with room for all of them below the button, and one that is a little lower.
    let enough = button.bottom() + whole + AWAY;
    for (height, is_below) in [(enough, true), (enough - px(1.), false)] {
        let (button, picker) = opened(height);
        let what = format!("in a panel {height} high: {picker:?} at {button:?}");
        assert_eq!(picker.size.height, whole, "{what}");
        assert!(
            picker.top() >= px(0.) && picker.bottom() <= height,
            "{what}"
        );
        match is_below {
            true => assert!(picker.top() >= button.bottom(), "{what}"),
            false => assert!(picker.bottom() <= button.top(), "{what}"),
        }
    }
}

#[gpui::test]
fn colours_have_names(cx: &mut TestAppContext) {
    let text = "[look]\nshader = \"mine/old film.hlsl\"\n";
    let mut bench = Bench::new("tints", text, cx);
    bench.click_on("tab 1");
    let own = bench.own("shader");
    let name = |bench: &mut Bench, value: &Value| {
        let shader = Leaf::of("shader");
        bench
            .cx
            .update(|_, cx| crate::names::value(shader, value, cx))
    };
    assert_eq!(name(&mut bench, own.as_ref().unwrap()), "old film.hlsl");
    // What has no other name is the first in the list, and stays when it is chosen.
    bench.click_menu("Tint");
    bench.keys("home enter");
    assert_eq!(bench.own("shader"), own);
    assert_eq!(bench.file(), text);
    bench.keys("enter down down enter");
    assert_eq!(bench.own("shader"), Some(Value::text("warm")));
    let rows = Value::List(vec![Value::List(vec![Value::Number(1.)])]);
    assert_eq!(name(&mut bench, &rows), "Colour matrix");
    let amounts = Value::List(vec![Value::Number(1.); 3]);
    assert_eq!(name(&mut bench, &amounts), "RGB scale");
}

#[gpui::test]
fn motion_is_chosen_by_name(cx: &mut TestAppContext) {
    let text = "[look]\ncurve = [0.1, 0.2, 0.3, 1]\n";
    let mut bench = Bench::new("motion", text, cx);
    bench.click_on("tab 2");
    bench.click_field("Time");
    bench.keys("2 , 5 enter");
    assert_eq!(bench.own("animation"), number(2.5));
    // The own curve comes first.
    bench.click_menu("Pace");
    bench.keys("home enter");
    assert!(bench.file().contains("curve = [0.1, 0.2, 0.3, 1]"));
    bench.keys("enter down enter");
    assert_eq!(bench.own("curve"), Some(Value::text("smooth")));
    let rows = [
        (
            "Open",
            "open.style",
            ["zoom", "fade", "slide", "none"].as_slice(),
        ),
        ("CloseIt", "close.style", &["zoom", "fade", "slide", "none"]),
        ("Move", "move.style", &["glide", "none"]),
        ("Resize", "resize.style", &["crop", "stretch", "none"]),
        ("Transition", "transition.style", &["fade", "none"]),
    ];
    for (row, leaf, names) in rows {
        for (i, name) in names.iter().enumerate() {
            bench.click_menu(row);
            bench.keys("home");
            for _ in 0..i {
                bench.keys("down");
            }
            bench.keys("enter");
            // What is chosen already need not be written.
            let now = bench.with(|state| state.shown(Leaf::of(leaf)).value().clone());
            assert_eq!(now, Value::text(*name), "{leaf}");
        }
    }
}

#[gpui::test]
fn an_animation_plays_on_the_front_window_that_has_it(cx: &mut TestAppContext) {
    let text = format!("{SAMPLE}open.style = \"none\"\n");
    let mut bench = Bench::new("play", &text, cx);
    bench.click_on("tab 2");
    let why = |bench: &mut Bench| bench.with(|state| state.to_play(Act::Open).map(|w| w.id));
    assert_eq!(why(&mut bench), Err(W::Stopped));
    bench.connected(vec![]);
    assert_eq!(why(&mut bench), Err(W::NoPlay));
    // Without anything to show it on, the button does nothing.
    bench.asked.borrow_mut().clear();
    bench.click_on("play Open");
    assert_eq!(*bench.asked.borrow(), []);
    let mut windows = vec![
        listed("zen.exe", "A video", true),
        listed("a.exe", "A", false),
    ];
    windows[1].window = 2;
    bench.connected(windows);
    // The one in front opens without an animation.
    assert_eq!(why(&mut bench), Ok(2));
    bench.click_field("Time");
    bench.keys("1");
    bench.asked.borrow_mut().clear();
    bench.click_on("play Open");
    let asked = bench.asked.borrow().clone();
    // redrawn has to know what was typed before it plays.
    assert!(matches!(asked[0], Ask::Preview { .. }));
    let play = Ask::Play {
        window: 2,
        act: Act::Open,
    };
    assert_eq!(asked.last(), Some(&play));
    bench.click_on("play Close");
    let play = Ask::Play {
        window: 1,
        act: Act::Close,
    };
    assert_eq!(bench.asked.borrow().last(), Some(&play));
    // It may still have nothing to play, which is said below the row.
    let height = bench.place("CloseIt").size.height;
    let said = |begins| Report::Played {
        window: 1,
        act: Act::Close,
        begins,
    };
    bench.change(|state, cx| state.hear(News::Report(said(false)), cx));
    assert!(bench.place("CloseIt").size.height > height);
    bench.click_on("play Close");
    assert_eq!(bench.place("CloseIt").size.height, height);
    bench.click_on("scope 2");
    assert_eq!(why(&mut bench), Err(W::NoSuchAnimation));
    bench.change(|state, cx| {
        state.hear(News::Report(Report::Status(Status::default())), cx);
    });
    assert_eq!(why(&mut bench), Err(W::Paused));
}

#[gpui::test]
fn only_the_window_that_is_chosen_has_the_accent(cx: &mut TestAppContext) {
    let mut bench = Bench::new("by-what", SAMPLE, cx);
    bench.connected(vec![listed("zen.exe", "Zen", false)]);
    bench.click_on("add from window");
    bench.click_on("pick window 0");
    assert!(has_accent(&mut bench, "by exe") && !has_accent(&mut bench, "by title"));
    bench.click_on("by title");
    assert!(has_accent(&mut bench, "by title") && !has_accent(&mut bench, "by exe"));
}

/// Whether something in there is painted with the accent of Windows.
fn has_accent(bench: &mut Bench, what: &'static str) -> bool {
    let all = bench.place(what);
    bench.cx.update(|window, cx| {
        let accent = theme::theme(cx).accent.into();
        let all = all.scale(window.scale_factor());
        let quads = window.painted_quads();
        quads
            .iter()
            .any(|quad| quad.background == accent && all.contains(&quad.bounds.center()))
    })
}

#[gpui::test]
fn a_default_looks_like_any_other_value(cx: &mut TestAppContext) {
    let mut bench = Bench::new("default-look", "", cx);
    for (page, rows) in [
        (Page::Shape, ["Radius", "Shadow"]),
        (Page::Effects, ["Blur", "Opacity"]),
    ] {
        bench.change(|state, cx| state.turn_to(page, cx));
        bench.frames();
        for row in rows {
            assert!(has_accent(&mut bench, row), "{row}");
        }
    }
}

#[gpui::test]
fn an_open_panel_takes_a_new_accent(cx: &mut TestAppContext) {
    let mut bench = Bench::new("new-accent", SAMPLE, cx);
    let [old, new] = [0x60cdff, 0xff99a4].map(|color| gpui::Hsla::from(gpui::rgb(color)));
    let painted = |bench: &mut Bench, color: gpui::Hsla| {
        let quads = bench.cx.update(|window, _| window.painted_quads());
        let has_it = |quad: &&gpui::Quad| quad.background == color.into();
        quads.iter().filter(has_it).count()
    };
    let before = painted(&mut bench, old);
    assert!(before > 0 && painted(&mut bench, new) == 0);
    bench.cx.update(|_, cx| {
        let system = System {
            dark: true,
            accents: [new; 3],
            shades: theme::blue(),
            text_scale: 1.,
            contrast: None,
        };
        theme::set(Theme::new(system), cx);
    });
    // Without anything else that would have it painted again.
    bench.cx.run_until_parked();
    assert_eq!([old, new].map(|c| painted(&mut bench, c)), [0, before]);
}

#[gpui::test]
fn small_pictures_have_the_accent_behind_them(cx: &mut TestAppContext) {
    let mut bench = Bench::new("picture-accent", SAMPLE, cx);
    let red = crate::system::Shades {
        light_1: gpui::rgb(0xff99a4).into(),
        dark_1: gpui::rgb(0xc42b1c).into(),
        ..theme::blue()
    };
    let painted = |bench: &mut Bench, shades: crate::system::Shades| {
        let wall = gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(shades.dark_1, 0.),
            gpui::linear_color_stop(shades.light_1, 1.),
        );
        let quads = bench.cx.update(|window, _| window.painted_quads());
        quads.iter().filter(|q| q.background == wall).count()
    };
    let before = painted(&mut bench, theme::blue());
    assert!(before > 0 && painted(&mut bench, red) == 0);
    bench.cx.update(|_, cx| {
        let system = System {
            dark: true,
            accents: [gpui::rgb(0x60cdff).into(); 3],
            shades: red,
            text_scale: 1.,
            contrast: None,
        };
        theme::set(Theme::new(system), cx);
    });
    bench.cx.run_until_parked();
    let now = [theme::blue(), red].map(|shades| painted(&mut bench, shades));
    assert_eq!(now, [0, before]);
}

#[gpui::test]
fn windows_can_be_left_as_they_are(cx: &mut TestAppContext) {
    let mut bench = Bench::new("plain", SAMPLE, cx);
    bench.connected(vec![listed("a.exe", "A", true)]);
    let other = |bench: &mut Bench| {
        bench.click_on("More");
        bench.keys("home enter");
    };
    let is_plain = |bench: &mut Bench| bench.with(|state| state.is_plain());
    other(&mut bench);
    assert_eq!(bench.own("plain"), Some(Value::Bool(true)));
    let play = bench.with(|state| state.to_play(Act::Open).err());
    assert_eq!(play, Some(W::NoSuchAnimation));
    // A rule can still be for windows that are drawn.
    bench.click_on("scope 2");
    assert!(is_plain(&mut bench));
    bench.click_on("redraw");
    assert_eq!(bench.own("plain"), Some(Value::Bool(false)));
    // Back to what it would be anyway.
    other(&mut bench);
    assert_eq!((bench.own("plain"), is_plain(&mut bench)), (None, true));
    bench.click_on("scope 0");
    bench.click_on("redraw");
    assert_eq!(bench.own("plain"), None);
    assert_eq!(bench.file(), SAMPLE);
    assert!(bench.cx.debug_bounds("redraw").is_none());
}

#[gpui::test]
fn the_panel_has_settings_of_its_own(cx: &mut TestAppContext) {
    let mut bench = Bench::new("own", SAMPLE, cx);
    let own = bench.folder.join("panel.toml");
    bench.click_on("gear");
    assert_eq!(bench.with(|state| state.view()), View::Settings);
    assert!(bench.cx.debug_bounds("Corner").is_none());
    bench.click_menu("language");
    let zh_choice = LocaleId::from_code("zh-TW").unwrap().index() + 1;
    bench.keys("home");
    for _ in 0..zh_choice {
        bench.keys("down");
    }
    bench.keys("enter");
    let title = |bench: &mut Bench| bench.cx.update(|_, cx| words::t(W::Settings, cx));
    assert_eq!(title(&mut bench), "設定");
    assert_eq!(
        fs::read_to_string(&own).unwrap().trim(),
        "language = \"zh-TW\""
    );
    bench.keys("enter home down enter");
    assert_eq!(title(&mut bench), "Settings");
    // It is none of the changes that can be undone.
    assert!(bench.with(|state| state.model().undoes().is_none()));
    // The list closes first, then the page, and the gear has the focus again.
    bench.keys("enter escape");
    assert_eq!(bench.with(|state| state.view()), View::Settings);
    bench.keys("escape");
    assert_eq!(bench.with(|state| state.view()), View::Pages);
    bench.press("enter");
    assert_eq!(bench.with(|state| state.view()), View::Settings);
    // It is one of what can be chosen in the list, and so stays.
    assert!(bench.cx.debug_bounds("back").is_none());
    bench.press("enter");
    assert_eq!(bench.with(|state| state.view()), View::Settings);
    bench.click_on("scope 0");
    assert_eq!(bench.with(|state| state.view()), View::Pages);
    // In a narrow panel it takes the place of the list, and has a way back.
    bench.cx.simulate_resize(size(px(LEAST_WIDTH), px(720.)));
    bench.frames();
    bench.click_on("scope");
    bench.click_on("gear");
    assert_eq!(bench.with(|state| state.view()), View::Settings);
    assert!(bench.cx.debug_bounds("scope").is_none());
    bench.press("enter");
    assert_eq!(bench.with(|state| state.view()), View::Pages);
    bench.press("enter");
    bench.place("gear");
    assert_eq!(bench.file(), SAMPLE);
}

#[gpui::test]
fn the_panel_can_leave_the_top_layer(cx: &mut TestAppContext) {
    let mut bench = Bench::new("on-top", SAMPLE, cx);
    let own = bench.folder.join("panel.toml");
    let turn = |bench: &mut Bench| {
        let row = bench.control("on top");
        bench.click(point(row.right() - px(20.), row.center().y));
    };
    bench.click_on("gear");
    assert!(!own.exists());
    turn(&mut bench);
    assert_eq!(fs::read_to_string(&own).unwrap().trim(), "on_top = false");
    // It is none of the changes that can be undone, and config.toml is untouched.
    assert!(bench.with(|state| state.model().undoes().is_none()));
    assert_eq!(bench.file(), SAMPLE);
    // Turning it back on returns to the default and removes the empty panel.toml.
    turn(&mut bench);
    assert!(!own.exists());
    // When panel.toml cannot be written, the notice appears below the row.
    let height = bench.place("on top").size.height;
    fs::create_dir(&own).unwrap();
    turn(&mut bench);
    assert!(bench.place("on top").size.height > height);
    fs::remove_dir(&own).unwrap();
    // There it is a window like any other, so animations are played on it when it is in front.
    bench.click_on("scope 0");
    let panel = listed("redrawn-gui.exe", "redrawn", true);
    let id = panel.window;
    bench.connected(vec![
        panel,
        Listed {
            window: id + 1,
            ..listed("notepad.exe", "notes.txt", false)
        },
    ]);
    assert_eq!(bench.with(|s| s.to_play(Act::Open).map(|w| w.id)), Ok(id));
}

thread_local! {
    /// What a test has instead of the registry.
    static STARTUP: Cell<bool> = const { Cell::new(false) };
}

#[gpui::test]
fn redrawn_can_start_with_windows(cx: &mut TestAppContext) {
    let mut bench = Bench::new("startup", SAMPLE, cx);
    bench.change(|state, _| {
        state.reach.startup = || {
            Ok(Startup {
                on: STARTUP.get(),
                ..Default::default()
            })
        };
        state.reach.set_startup = |on| {
            STARTUP.set(on);
            Ok(())
        };
    });
    let turn = |bench: &mut Bench| {
        let row = bench.control("with windows");
        bench.click(point(row.right() - px(20.), row.center().y));
    };
    bench.click_on("gear");
    turn(&mut bench);
    assert!(STARTUP.get());
    turn(&mut bench);
    assert!(!STARTUP.get());
    // Why it cannot be done stands below.
    let height = bench.place("with windows").size.height;
    bench.change(|state, _| state.reach.set_startup = |_| Err(io::Error::other("no")));
    turn(&mut bench);
    assert!(bench.place("with windows").size.height > height);
    assert!(!STARTUP.get());
    // Only Windows itself can turn it on again, so the switch does nothing.
    bench.change(|state, _| {
        state.reach.set_startup = |_| panic!("the switch is off");
        state.reach.startup = || {
            Ok(Startup {
                on: true,
                off_in_windows: true,
                ..Default::default()
            })
        };
    });
    bench.click_on("scope 0");
    bench.click_on("gear");
    turn(&mut bench);
}

#[gpui::test]
fn the_log_is_opened_from_the_settings(cx: &mut TestAppContext) {
    let mut bench = Bench::new("log", SAMPLE, cx);
    bench.click_on("gear");
    // Nobody knows where it is.
    assert!(bench.cx.debug_bounds("log").is_none());
    let log = bench.folder.join("redrawn.log");
    let its = log.clone();
    bench.change(|state, cx| {
        state.reach.outside = true;
        state.reach.log = Some(its);
        cx.notify();
    });
    // redrawn has never been started, which is said beside the button, and above it if there is no room.
    let (why, button) = (bench.place("no log"), bench.place("log control"));
    assert!(why.right() <= button.left(), "{why:?} {button:?}");
    let scale = |bench: &mut Bench, to| {
        bench.cx.update(|_, cx| {
            let mut theme = theme::theme(cx);
            theme.text_scale = to;
            theme::set(theme, cx);
        });
        bench.frames();
    };
    bench.cx.simulate_resize(size(px(330.), px(2400.)));
    scale(&mut bench, 2.);
    let (why, button) = (bench.place("no log"), bench.place("log control"));
    assert!(why.bottom() <= button.top(), "{why:?} {button:?}");
    scale(&mut bench, 1.);
    let height = bench.place("log").size.height;
    bench.click_on("log control");
    assert_eq!(bench.cx.opened_path(), None);
    fs::write(&log, "redrawn starts").unwrap();
    bench.change(|_, cx| cx.notify());
    assert!(bench.place("log").size.height < height);
    bench.click_on("log control");
    assert_eq!(bench.cx.opened_path(), Some(log));
}

#[gpui::test]
fn redrawn_is_started(cx: &mut TestAppContext) {
    let mut bench = Bench::new("start", SAMPLE, cx);
    let gone = |bench: &mut Bench| {
        bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    };
    gone(&mut bench);
    bench.click_on("start");
    let unstarted = |bench: &mut Bench| bench.with(|state| state.unstarted().cloned());
    assert_eq!(unstarted(&mut bench), Some(Unstarted::Missing));
    bench.change(|state, _| {
        state.reach.config = Some("other.toml".into());
        state.reach.start = |config| {
            assert_eq!(config, Some("other.toml".as_ref()));
            Start::Started(Box::new(|| None))
        };
    });
    // The switch does the same.
    bench.click_on("power");
    assert!(bench.with(|state| state.is_starting()));
    assert_eq!(unstarted(&mut bench), None);
    assert!(bench.cx.debug_bounds("start").is_none());
    bench.wait(10_100);
    assert_eq!(unstarted(&mut bench), Some(Unstarted::Silent));
    bench.click_on("start");
    bench.connected(vec![]);
    assert!(!bench.with(|state| state.is_starting()));
    bench.wait(10_100);
    assert_eq!(unstarted(&mut bench), None);
    // Now that it is there, the switch only stops the drawing.
    bench.asked.borrow_mut().clear();
    bench.click_on("power");
    assert_eq!(*bench.asked.borrow(), [Ask::On(false)]);
}

#[gpui::test]
fn a_redrawn_that_ends_is_not_waited_for(cx: &mut TestAppContext) {
    let mut bench = Bench::new("start-ended", SAMPLE, cx);
    let now =
        |bench: &mut Bench| bench.with(|state| (state.is_starting(), state.unstarted().cloned()));
    let (waits, ended) = ((true, None), (false, Some(Unstarted::Ended)));
    bench.change(|state, cx| {
        state.reach.start = |_| Start::Started(Box::new(|| Some(ExitStatus::from_raw(1))));
        state.hear(News::Gone(Why::NotRunning), cx);
    });
    bench.click_on("start");
    assert_eq!(now(&mut bench), waits);
    bench.wait(200);
    assert_eq!(now(&mut bench), ended);
    // The next try is a new one, here with a redrawn that ends only after a while.
    bench.change(|state, _| {
        state.reach.start = |_| {
            let mut looks = 0;
            Start::Started(Box::new(move || {
                looks += 1;
                (looks > 3).then(|| ExitStatus::from_raw(0))
            }))
        };
    });
    bench.click_on("start");
    for _ in 0..3 {
        bench.wait(100);
        assert_eq!(now(&mut bench), waits);
    }
    bench.wait(100);
    assert_eq!(now(&mut bench), ended);
    // What becomes of it once it was there is another matter.
    bench.click_on("start");
    bench.connected(vec![]);
    bench.wait(1_000);
    assert_eq!(now(&mut bench), (false, None));
}

#[gpui::test]
fn why_redrawn_has_ended_is_in_the_log(cx: &mut TestAppContext) {
    let mut bench = Bench::new("see-log", SAMPLE, cx);
    let log = bench.folder.join("redrawn.log");
    let its = log.clone();
    bench.change(|state, cx| {
        state.reach.outside = true;
        state.reach.log = Some(its);
        state.hear(News::Gone(Why::NotRunning), cx);
    });
    let sees_log = |bench: &mut Bench, start| {
        bench.change(|state, _| state.reach.start = start);
        bench.click_on("start");
        bench.wait(200);
        assert!(bench.with(|state| state.unstarted().is_some()));
        bench.cx.debug_bounds("see log").is_some()
    };
    let ends = |_: Option<&Path>| Start::Started(Box::new(|| Some(ExitStatus::from_raw(1))));
    // It ended before it could write anything.
    assert!(!sees_log(&mut bench, ends));
    fs::write(&log, "redrawn did not start").unwrap();
    assert!(sees_log(&mut bench, ends));
    bench.click_on("see log");
    assert_eq!(bench.cx.opened_path(), Some(log));
    // What is in the log is of another start if this one has not even run.
    assert!(!sees_log(&mut bench, |_| Start::Missing));
    assert!(!sees_log(&mut bench, |_| Start::Failed(io::Error::other(
        "no"
    ))));
}

#[gpui::test]
fn a_redrawn_that_runs_already_is_waited_for(cx: &mut TestAppContext) {
    let mut bench = Bench::new("start-twice", SAMPLE, cx);
    let now =
        |bench: &mut Bench| bench.with(|state| (state.is_starting(), state.unstarted().cloned()));
    bench.change(|state, cx| {
        state.reach.start = |_| {
            let status = ExitStatus::from_raw(RUNS_ALREADY as u32);
            Start::Started(Box::new(move || Some(status)))
        };
        state.hear(News::Gone(Why::NotRunning), cx);
    });
    bench.click_on("start");
    bench.wait(1_000);
    assert_eq!(now(&mut bench), (true, None));
    bench.wait(9_100);
    assert_eq!(now(&mut bench), (false, Some(Unstarted::Silent)));
    bench.click_on("start");
    bench.wait(1_000);
    bench.connected(vec![]);
    assert_eq!(now(&mut bench), (false, None));
    bench.wait(10_100);
    assert_eq!(now(&mut bench), (false, None));
}

#[gpui::test]
fn in_a_low_panel_the_head_scrolls_away(cx: &mut TestAppContext) {
    let mut bench = Bench::new("low", SAMPLE, cx);
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    bench.cx.simulate_resize(size(px(330.), px(420.)));
    bench.frames();
    let before = bench.place("tab 0").top();
    let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(-200.)));
    bench.cx.simulate_event(gpui::ScrollEvent {
        position: point(px(180.), px(300.)),
        delta,
        ..Default::default()
    });
    bench.frames();
    assert_eq!(bench.place("tab 0").top(), before - px(200.));
    // Another page begins at its top.
    bench.change(|state, cx| state.turn_to(Page::Effects, cx));
    bench.frames();
    assert_eq!(bench.place("tab 0").top(), before);
}

#[gpui::test]
fn narrow_panel_with_large_text_scrolls_without_overlapping(cx: &mut TestAppContext) {
    let mut bench = Bench::new("narrow-large", SAMPLE, cx);
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    bench.cx.update(|_, cx| {
        let mut theme = theme::theme(cx);
        theme.text_scale = 2.;
        theme::set(theme, cx);
    });
    for height in [720., 800., 926.] {
        bench.cx.simulate_resize(size(px(330.), px(height)));
        bench.frames();
        let notice = bench.place("notice");
        let start = bench.place("start");
        let scope = bench.place("scope");
        let first_tab = bench.place("tab 0");
        let last_tab = bench.place("tab 2");
        let corner = bench.place("Corner");
        assert!(
            start.top() >= notice.top() && start.bottom() <= notice.bottom(),
            "height {height}: {start:?} {notice:?}"
        );
        let text = bench.place("notice text");
        assert!(
            text.right() <= notice.right() && notice.right() <= px(330.),
            "height {height}: {text:?} {notice:?}"
        );
        assert!(
            notice.bottom() <= scope.top(),
            "height {height}: {notice:?} {scope:?}"
        );
        assert!(
            start.bottom() <= scope.top(),
            "height {height}: {start:?} {scope:?}"
        );
        assert!(
            scope.bottom() <= first_tab.top(),
            "height {height}: {scope:?} {first_tab:?}"
        );
        assert!(
            last_tab.bottom() <= corner.top(),
            "height {height}: {last_tab:?} {corner:?}"
        );
    }
    // The whole page, including the notice, scrolls.
    let before = bench.place("notice").top();
    let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(-200.)));
    bench.cx.simulate_event(gpui::ScrollEvent {
        position: point(px(180.), px(300.)),
        delta,
        ..Default::default()
    });
    bench.frames();
    assert_eq!(bench.place("notice").top(), before - px(200.));
}

#[gpui::test]
fn controls_stand_at_the_right_of_their_names_if_there_is_room(cx: &mut TestAppContext) {
    let mut bench = Bench::new("beside", SAMPLE, cx);
    bench.unfold();
    let mut is_beside = |width: f32, row: &'static str| {
        bench.cx.simulate_resize(size(px(width), px(2400.)));
        bench.frames();
        let (row, control) = (bench.place(row), bench.control(row));
        assert!(
            control.right() <= row.right() + px(0.5),
            "{control:?} {row:?}"
        );
        // Below, it begins where the name does.
        control.left() > row.left() + px(90.)
    };
    // All of them in a panel as wide as it is at first, with the same edge for what takes all the room.
    for row in ["Corner", "Radius", "Border", "BorderColour"] {
        assert!(is_beside(window::SIZE.0 as f32, row), "{row}");
    }
    assert!(!is_beside(540., "Radius"));
    assert!(is_beside(570., "Corner"));
    let [radius, colour] = ["Radius", "BorderColour"].map(|row| {
        let width = px(window::SIZE.0 as f32);
        bench.cx.simulate_resize(size(width, px(2400.)));
        bench.frames();
        bench.control(row).left()
    });
    assert_eq!(radius, colour);
}

#[gpui::test]
fn a_menu_with_a_long_name_stays_on_its_card(cx: &mut TestAppContext) {
    let long = "a-name-that-is-longer-than-any-menu-in-the-narrowest-panel.hlsl";
    let text = format!("[look]\nshader = \"{long}\"\n");
    let mut bench = Bench::new("long-name", &text, cx);
    bench.change(|state, cx| state.turn_to(Page::Effects, cx));
    for (scale, width) in [(1., 540.), (1.5, 330.), (2., 330.), (2., 540.)] {
        bench.cx.update(|_, cx| {
            let mut theme = theme::theme(cx);
            theme.text_scale = scale;
            theme::set(theme, cx);
        });
        bench.cx.simulate_resize(size(px(width), px(2400.)));
        bench.frames();
        let (row, menu) = (bench.place("Tint"), bench.control("Tint"));
        assert!(
            menu.right() <= row.right() + px(0.5),
            "text {scale}, width {width}: {menu:?} {row:?}"
        );
    }
}

#[gpui::test]
fn a_list_stays_in_the_panel(cx: &mut TestAppContext) {
    let mut bench = Bench::new("list-inside", SAMPLE, cx);
    for width in [702., 540., 330.] {
        bench.cx.simulate_resize(size(px(width), px(900.)));
        bench.frames();
        bench.click_menu("Corner");
        bench.frames();
        let first = bench.place("choice 0");
        assert!(
            first.left() >= px(0.) && first.right() <= px(width),
            "{width}: {first:?}"
        );
        bench.keys("escape");
        bench.frames();
    }
}

#[gpui::test]
fn a_list_opens_with_what_is_chosen_where_it_was(cx: &mut TestAppContext) {
    let mut bench = Bench::new("list-over", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(702.), px(900.)));
    bench.frames();
    for (keys, chosen) in [
        ("home enter", "choice 0"),
        ("home down down enter", "choice 2"),
    ] {
        bench.click_menu("Corner");
        bench.keys(keys);
        bench.frames();
        let button = bench.control("Corner");
        bench.click_menu("Corner");
        bench.frames();
        let chosen = bench.place(chosen);
        assert!(
            (chosen.center().y - button.center().y).abs() < px(1.),
            "{chosen:?} {button:?}"
        );
        bench.keys("escape");
        bench.frames();
    }
}

#[gpui::test]
fn a_notice_is_above_the_page_and_not_above_the_list(cx: &mut TestAppContext) {
    let mut bench = Bench::new("notice-beside", SAMPLE, cx);
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    bench.cx.simulate_resize(size(px(702.), px(766.)));
    bench.frames();
    let (notice, list) = (bench.place("notice"), bench.place("scope 0"));
    let (card, tab) = (bench.place("card corner"), bench.place("tab 0"));
    assert!(notice.left() >= list.right(), "{notice:?} {list:?}");
    assert!(notice.bottom() <= tab.top(), "{notice:?} {tab:?}");
    // It ends where the cards do.
    assert_eq!(notice.left(), card.left());
    assert_eq!(notice.right(), card.right());
    // The button is beside the text.
    let (start, text) = (bench.place("start"), bench.place("notice text"));
    assert!(start.left() >= text.right() && start.bottom() <= notice.bottom());
}

#[gpui::test]
fn more_has_room_for_its_focus_ring_and_undo_tip_sits_below_the_title_bar(cx: &mut TestAppContext) {
    let mut bench = Bench::new("ring-and-tip", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    bench.frames();
    let head = bench.place("head");
    let more = bench.place("More");
    assert!(more.top() >= head.top() + px(4.), "{more:?} {head:?}");
    // Also when the head is at the top of the scrolled part.
    bench.cx.simulate_resize(size(px(540.), px(450.)));
    bench.frames();
    let scroll = bench.place("scroll");
    let more = bench.place("More");
    assert!(more.top() >= scroll.top() + px(4.), "{more:?} {scroll:?}");
    // The tooltip of a button in the title bar is below that, not over what stands beside it.
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    bench.change(|state, cx| state.set_plain(true, cx));
    bench.frames();
    let undo = bench.place("undo").center();
    bench
        .cx
        .simulate_mouse_move(undo, None, Modifiers::default());
    bench.frames();
    bench.wait(1000);
    bench.frames();
    let tip = bench.place("tip");
    assert!(tip.top() >= px(48.), "{tip:?}");
}

#[gpui::test]
fn what_is_for_the_whole_panel_is_at_the_foot_of_the_list(cx: &mut TestAppContext) {
    let mut bench = Bench::new("foot", SAMPLE, cx);
    bench.connected(vec![]);
    bench.cx.simulate_resize(size(px(720.), px(720.)));
    bench.frames();
    let (add, power) = (bench.place("add from window"), bench.place("power"));
    let gear = bench.place("gear");
    assert!(power.top() > add.bottom() && gear.top() >= power.bottom());
    assert!(gear.bottom() > px(700.) && gear.right() < bench.place("head").left());
    // All of it can be got to, however little room there is.
    for (wide, scale) in [(330., 1.), (330., 2.25), (800., 1.), (800., 2.25)] {
        bench.cx.simulate_resize(size(px(wide), px(420.)));
        bench.scale_text(scale);
        bench.frames();
        let gear = bench.cx.update(|window, cx| {
            let list = bench.panel.read(cx).list();
            let list = list.read(cx);
            let gear = list.gear.clone();
            list.scope_focus_handle().focus(window, cx);
            gear
        });
        let is_narrow = bench.cx.debug_bounds("scope").is_some();
        if is_narrow {
            bench.click_on("scope");
        }
        let is_there = |bench: &mut Bench| bench.cx.update(|window, _| gear.is_focused(window));
        for _ in 0..40 {
            if is_there(&mut bench) {
                break;
            }
            bench.press("tab");
        }
        assert!(is_there(&mut bench), "{wide} {scale}");
        bench.frames();
        let gear = bench.place("gear");
        assert!(
            bench.place("power name").right() <= gear.right(),
            "{wide} {scale}"
        );
        assert!(
            gear.top() >= px(48.) && gear.bottom() <= px(420.),
            "{wide} {scale}: {gear:?}"
        );
        if is_narrow {
            bench.keys("escape");
        }
    }
}

#[gpui::test]
fn a_pause_can_be_ended_where_it_is_said(cx: &mut TestAppContext) {
    let mut bench = Bench::new("resume", SAMPLE, cx);
    bench.connected(vec![]);
    assert!(bench.cx.debug_bounds("resume").is_none());
    bench.change(|state, cx| {
        let Redrawn::Here(status) = state.redrawn() else {
            panic!("it is connected")
        };
        let status = Status {
            on: false,
            ..status.clone()
        };
        state.hear(News::Report(Report::Status(status)), cx);
    });
    bench.frames();
    bench.asked.borrow_mut().clear();
    bench.click_on("resume");
    assert_eq!(*bench.asked.borrow(), [Ask::On(true)]);
}

#[gpui::test]
fn every_kept_look_key_survives_edits_beside_it(cx: &mut TestAppContext) {
    let start = "\
# Kept subtables and comments
[look]
radius = 12
transition.border_color = { time = 0.5, curve = \"bounce\" }

[look.transition.in]
style = \"fade\"
curve = \"ease-out\"
opacity = \"none\"
radius = { time = 0.4, curve = \"linear\" }

[look.transition.out]
style = \"none\"
curve = \"ease-in\"
shadow = 0.6
corner = { time = 0.3, curve = \"overshoot\" }

[look.transition.blur]
curve = { stiffness = 800, damping = 0.8 }
";
    let check_kept = |text: &str| {
        redrawn_config::settings::parse(text, std::path::Path::new(""))
            .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        assert!(text.contains("# Kept subtables and comments"), "{text}");
        let doc: toml_edit::DocumentMut = text.parse().unwrap();
        let trans = &doc["look"]["transition"];
        assert_eq!(trans["border_color"]["curve"].as_str(), Some("bounce"));
        assert_eq!(trans["in"]["style"].as_str(), Some("fade"));
        assert_eq!(trans["in"]["curve"].as_str(), Some("ease-out"));
        assert_eq!(trans["in"]["opacity"].as_str(), Some("none"));
        assert_eq!(trans["in"]["radius"]["time"].as_float(), Some(0.4));
        assert_eq!(trans["in"]["radius"]["curve"].as_str(), Some("linear"));
        assert_eq!(trans["out"]["style"].as_str(), Some("none"));
        assert_eq!(trans["out"]["curve"].as_str(), Some("ease-in"));
        assert_eq!(trans["out"]["shadow"].as_float(), Some(0.6));
        assert_eq!(trans["out"]["corner"]["time"].as_float(), Some(0.3));
        assert_eq!(trans["out"]["corner"]["curve"].as_str(), Some("overshoot"));
        assert_eq!(trans["blur"]["curve"]["stiffness"].as_integer(), Some(800));
        assert_eq!(trans["blur"]["curve"]["damping"].as_float(), Some(0.8));
    };

    let mut bench = Bench::new("kept-look-keys", start, cx);
    check_kept(&bench.file());

    // Edit Shape (radius) beside them.
    bench.click_field("Radius");
    bench.keys("ctrl-a 1 6 enter");
    check_kept(&bench.file());

    // Edit Motion -> Change of look beside them.
    bench.click_on("tab 2");
    bench.click_on("fold transition");
    bench.frames();

    // Edit and reset transition.in.time and transition.out.time inside the headers.
    let click_low = |bench: &mut Bench, row: &'static str| {
        let r = bench.place(row);
        bench.click(point(r.right() - px(28.), r.bottom() - px(14.)));
    };
    click_low(&mut bench, "row transition.in.time");
    bench.keys("ctrl-a 0 . 3 5 enter");
    check_kept(&bench.file());
    bench.click_on("reset transition.in.time");
    check_kept(&bench.file());

    click_low(&mut bench, "row transition.out.time");
    bench.keys("ctrl-a 0 . 2 enter");
    check_kept(&bench.file());
    bench.click_on("reset transition.out.time");
    check_kept(&bench.file());

    // Edit transition.border_color time: keeps border_color.curve intact.
    bench.click_on("single border_color field");
    bench.keys("ctrl-a 0 . 7 enter");
    check_kept(&bench.file());

    // Blur has a spring curve beside its time, so typing into its disabled field changes nothing.
    let before_blur = bench.file();
    bench.click_on("single blur field");
    bench.keys("0 . 3 enter");
    assert_eq!(bench.file(), before_blur);
    check_kept(&bench.file());
}

#[gpui::test]
fn every_leaf_has_a_distinct_undo_name_in_both_languages(cx: &mut TestAppContext) {
    use crate::model::What;
    use std::collections::HashSet;

    let mut bench = Bench::new("undo-names", SAMPLE, cx);
    for locale in LocaleId::all() {
        let code = locale.code();
        bench.cx.update(|_, cx| words::set_locale(locale, cx));
        let mut seen = HashSet::new();
        for leaf in Leaf::all() {
            let label = bench
                .cx
                .update(|_, cx| crate::names::what(What::Setting(leaf), cx))
                .unwrap_or_else(|| panic!("{code}: {} has no undo name", leaf.name()));
            assert!(!label.is_empty(), "{code}: {} is empty", leaf.name());
            assert!(
                seen.insert(label.to_string()),
                "{code}: duplicate undo name {label:?} for {}",
                leaf.name()
            );
        }
        // Every rule step has its own distinct undo name.
        for step in [
            What::Added,
            What::Copied,
            What::Removed,
            What::Moved,
            What::Condition,
        ] {
            let label = bench
                .cx
                .update(|_, cx| crate::names::what(step, cx))
                .unwrap_or_else(|| panic!("{code}: {step:?} has no undo name"));
            assert!(!label.is_empty(), "{code}: {step:?} is empty");
            assert!(
                seen.insert(label.to_string()),
                "{code}: duplicate undo name {label:?} for {step:?}"
            );
        }
    }

    // Spot-check compound names in both languages, and live undo state after editing a leaf in a card.
    bench.cx.update(|_, cx| words::set_locale(LocaleId::EN, cx));
    let label_of = |bench: &mut Bench, leaf: &str| {
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Setting(Leaf::of(leaf)), cx))
            .unwrap()
            .to_string()
    };
    assert_eq!(label_of(&mut bench, "open.time"), "Open, Duration (s)");
    assert_eq!(
        label_of(&mut bench, "close.opacity"),
        "Close, Final opacity"
    );
    assert_eq!(
        label_of(&mut bench, "resize.snapshot"),
        "Resize, Keep snapshot"
    );
    assert_eq!(
        label_of(&mut bench, "transition.in.time"),
        "Transition, Enter duration (s)"
    );
    assert_eq!(
        label_of(&mut bench, "transition.opacity"),
        "Transition, Opacity"
    );
    assert_eq!(
        label_of(&mut bench, "transition.shader"),
        "Transition, Tint and shader"
    );

    bench.cx.update(|_, cx| words::set_locale(zh_tw(), cx));
    assert_eq!(label_of(&mut bench, "open.time"), "開啟，時長（秒）");
    assert_eq!(label_of(&mut bench, "close.opacity"), "關閉，結束不透明度");
    assert_eq!(
        label_of(&mut bench, "resize.snapshot"),
        "調整大小，保留縮放前快照"
    );
    assert_eq!(
        label_of(&mut bench, "transition.in.time"),
        "狀態過場，套用時長（秒）"
    );
    assert_eq!(
        label_of(&mut bench, "transition.opacity"),
        "狀態過場，不透明度"
    );
    assert_eq!(
        label_of(&mut bench, "transition.shader"),
        "狀態過場，色調與著色器"
    );

    // Live edit on a leaf in a card populates model.undoes() with a named step.
    bench.click_on("tab 2");
    bench.click_on("fold resize");
    bench.frames();
    bench.click_on("toggle resize.snapshot");
    let step = bench.with(|s| s.model().undoes()).expect("undo step");
    assert_eq!(step.what, What::Setting(Leaf::of("resize.snapshot")));
    let undo_name = bench
        .cx
        .update(|_, cx| crate::names::what(step.what, cx))
        .unwrap();
    assert_eq!(undo_name, "調整大小，保留縮放前快照");
}

#[gpui::test]
fn external_change_reconciles_preview_and_replayed_edits_save_once_fixed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("reconcile-preview", SAMPLE, cx);
    bench.connected(vec![]);
    let file = bench.folder.join("config.toml");

    // 1. Rejected undo after an external edit updates redrawn to the external file and does not flash.
    bench.click_field("Radius");
    bench.keys("2 5 enter");
    assert_eq!(bench.own("radius"), number(25.));
    fs::write(&file, SAMPLE.replace("radius = 20", "radius = 30")).unwrap();
    bench.asked.borrow_mut().clear();
    bench.keys("ctrl-z");
    assert_eq!(bench.own("radius"), number(30.));
    assert_eq!(bench.with(|s| s.framed()), None);
    assert_eq!(bench.with(|s| s.trouble()), Some(Trouble::Lost));
    let previews: Vec<String> = bench
        .asked
        .borrow()
        .iter()
        .filter_map(|ask| match ask {
            Ask::Preview { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(previews.len(), 1, "{previews:?}");
    assert!(previews[0].contains("radius = 30"), "{previews:?}");
    assert!(!previews[0].contains("radius = 20"), "{previews:?}");

    // 2. Dragging while the file breaks sends no preview while locked, then saves once fixed.
    bench.drag("Radius", 0.2, 0.7);
    let dragged = bench.own("radius").unwrap();
    assert_ne!(dragged, Value::Number(30.));
    fs::write(&file, "[look]\nradius = nope\n").unwrap();
    bench.asked.borrow_mut().clear();
    bench.drop_at("Radius", 0.7);
    assert!(bench.with(|s| s.is_locked()));
    assert_eq!(bench.previews(), 0);

    // Reconnecting while locked still sends no preview.
    bench.change(|s, cx| {
        s.hear(News::Gone(Why::NotRunning), cx);
        s.hear(News::Here, cx);
    });
    assert_eq!(bench.previews(), 0);

    // Once the syntax error is fixed, the pending drag replays and is written to disk at once.
    fs::write(&file, "[look]\nradius = 15\n").unwrap();
    bench.wait(600);
    assert!(!bench.with(|s| s.is_locked()));
    assert_eq!(bench.own("radius"), Some(dragged));
    assert_eq!(bench.file(), bench.text());
    assert_ne!(bench.file(), "[look]\nradius = 15\n");
    assert!(bench.previews() >= 1);
}

#[gpui::test]
fn closing_picker_and_losing_activation_save_dragged_values(cx: &mut TestAppContext) {
    let mut bench = Bench::new("settle-drag", SAMPLE, cx);
    bench.unfold();

    // Drag a slider inside the colour picker and press Escape before releasing the mouse.
    bench.click_menu("BorderColour");
    bench.frames();
    let bar = bench.place("colour bar 2");
    let from = point(bar.left() + bar.size.width * 0.9, bar.center().y);
    let to = point(bar.left() + bar.size.width * 0.3, bar.center().y);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    bench.cx.simulate_mouse_down(from, left, none);
    for step in 1..=5 {
        let at = from + (to - from) * (step as f32 / 5.);
        bench.cx.simulate_mouse_move(at, left, none);
    }
    bench.cx.run_until_parked();
    assert_eq!(bench.file(), SAMPLE);
    bench.keys("escape");
    assert_ne!(bench.file(), SAMPLE);
    assert_eq!(bench.file(), bench.text());
    bench
        .cx
        .simulate_mouse_up(point(px(5.), px(5.)), left, none);
    bench.cx.run_until_parked();

    // Drag a slider and lose window activation without releasing the mouse.
    let before = bench.file();
    bench.drag("Radius", 0.4, 0.75);
    assert_eq!(bench.file(), before);
    bench.cx.deactivate_window();
    assert!(bench.file().contains("radius = 36 # large"));

    // The next drag starts a separate undo step.
    bench.cx.update(|window, _| window.activate_window());
    bench.drag("Radius", 0.75, 0.25);
    bench.drop_at("Radius", 0.25);
    assert_eq!(bench.own("radius"), number(12.));
    bench.keys("ctrl-z");
    assert_eq!(bench.own("radius"), number(36.));
}

#[gpui::test]
fn the_button_of_the_narrow_list_closes_it_again(cx: &mut TestAppContext) {
    let mut bench = Bench::new("scope-toggle", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(479.), px(720.)));
    bench.frames();
    bench.click_on("scope");
    bench.place("scope 1");
    bench.click_on("scope");
    assert!(bench.cx.debug_bounds("scope 1").is_none());
}

#[gpui::test]
fn the_title_bar_has_room_for_all_its_buttons_in_the_smallest_panel(cx: &mut TestAppContext) {
    let mut bench = Bench::new("title-bar", SAMPLE, cx);
    let names = ["logo", "undo", "redo", "minimise", "maximise", "close"];
    bench.cx.simulate_resize(size(px(LEAST_WIDTH), px(420.)));
    // Windows makes text at most 2.25 times as large.
    for scale in [1., 1.5, 2., 2.25] {
        bench.scale_text(scale);
        bench.frames();
        let all = names.map(|name| bench.place(name));
        for pair in all.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{scale}: {all:?}");
        }
        assert!(all[0].left() > px(0.), "{scale}: {all:?}");
        assert!(all[5].right() <= px(LEAST_WIDTH), "{scale}: {all:?}");
    }
}

#[gpui::test]
fn the_title_bar_keeps_room_to_hold_it_beside_the_low_buttons_of_windows(cx: &mut TestAppContext) {
    let mut bench = Bench::new("title-hold", SAMPLE, cx);
    for (wide, has_name) in [(720., true), (386., true), (385., false), (330., false)] {
        bench.cx.simulate_resize(size(px(wide), px(720.)));
        bench.frames();
        assert_eq!(bench.cx.debug_bounds("title").is_some(), has_name, "{wide}");
        let (redo, first) = (bench.place("redo"), bench.place("minimise"));
        assert!(first.left() - redo.right() >= px(48.), "{wide}: {redo:?}");
        let close = bench.place("close");
        assert_eq!((close.top(), close.right()), (px(0.), px(wide)));
        assert_eq!(close.size, size(px(46.), px(32.)));
        let logo = bench.place("logo");
        assert_eq!(
            logo,
            Bounds::new(point(px(16.), px(16.)), size(px(16.), px(16.)))
        );
    }
}

#[gpui::test]
fn a_panel_as_wide_as_the_screen_can_still_be_read(cx: &mut TestAppContext) {
    let mut bench = Bench::new("wide", SAMPLE, cx);
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    bench.cx.simulate_resize(size(px(1920.), px(1000.)));
    bench.frames();
    let (notice, head) = (bench.place("notice"), bench.place("head"));
    let (scroll, row) = (bench.place("scroll"), bench.place("Radius"));
    assert_eq!(head.size.width, px(1000.));
    // In the middle of what is beside the list, and what scrolls goes on to the side.
    assert_eq!(head.center().x, scroll.center().x);
    assert_eq!(scroll.right(), px(1920.));
    for it in [notice, row] {
        assert!(
            it.left() >= head.left() && it.right() <= head.right(),
            "{it:?}"
        );
    }
}

#[gpui::test]
fn undo_frame_reveals_once_and_allows_scrolling_away(cx: &mut TestAppContext) {
    let mut bench = Bench::new("undo-scroll-away", SAMPLE, cx);
    bench.change(|state, cx| state.go_on(Leaf::of("shadow_y"), cx));
    bench.drag("ShadowY", 0.1, 0.5);
    bench.drop_at("ShadowY", 0.5);
    bench.cx.simulate_resize(size(px(540.), px(500.)));
    bench.frames();
    bench.keys("ctrl-z");
    bench.expect_seen("ShadowY");
    assert_eq!(bench.with(|s| s.framed()), Some(Leaf::of("shadow_y")));

    // Scrolling away while the undo frame is still shown must not snap back.
    let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(400.)));
    bench.cx.simulate_event(gpui::ScrollEvent {
        position: point(px(400.), px(300.)),
        delta,
        ..Default::default()
    });
    bench.frames();
    assert_eq!(bench.with(|s| s.framed()), Some(Leaf::of("shadow_y")));
    assert!(
        bench.place("ShadowY").top() > px(460.),
        "{:?}",
        bench.place("ShadowY")
    );
}

#[gpui::test]
fn polling_pauses_when_minimized_or_in_settings_and_resumes_at_once(cx: &mut TestAppContext) {
    // Settings pauses Ask::List; minimized polls file at 2 s and resumes at once when back in sight.
    let mut bench = Bench::new("poll-hidden", SAMPLE, cx);
    let file = bench.folder.join("config.toml");
    bench.connected(vec![]);
    bench.asked.borrow_mut().clear();
    bench.click_on("gear");
    bench.wait(1100);
    assert!(bench.asked.borrow().is_empty());
    bench.click_on("scope 0");
    assert!(bench.asked.borrow().contains(&Ask::List));

    bench.change(|s, cx| s.set_in_sight(false, cx));
    bench.asked.borrow_mut().clear();
    fs::write(&file, "[look]\nradius = 7\n").unwrap();
    bench.wait(600);
    assert_eq!(bench.own("radius"), number(20.));
    assert!(bench.asked.borrow().is_empty());
    bench.wait(1500);
    assert_eq!(bench.own("radius"), number(7.));
    assert!(bench.asked.borrow().is_empty());

    fs::write(&file, "[look]\nradius = 9\n").unwrap();
    bench.change(|s, cx| s.set_in_sight(true, cx));
    assert_eq!(bench.own("radius"), number(9.));
    assert!(bench.asked.borrow().contains(&Ask::List));
}

#[gpui::test]
fn failing_to_save_again_and_again_draws_nothing_anew(cx: &mut TestAppContext) {
    let mut bench = Bench::new("not-saved-again", SAMPLE, cx);
    bench.set_readonly(true);
    let at = bench.rail("Radius", 0.5);
    bench.click(at);
    for _ in 0..5 {
        bench.wait(30);
    }
    assert_eq!(bench.with(|s| s.trouble()), Some(Trouble::NotSaved));
    let notices = Rc::new(Cell::new(0usize));
    let count = notices.clone();
    let state = bench.state.clone();
    let _sub = bench.panel.update(bench.cx, |_, cx| {
        cx.observe(&state, move |_, _, _| count.set(count.get() + 1))
    });
    bench.wait(1100);
    assert_eq!(notices.get(), 0);
    bench.set_readonly(false);
}

#[gpui::test]
fn accessibility_tree_and_keyboard_gaps_are_fixed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("a11y", SAMPLE, cx);
    bench.cx.simulate_accessibility_activation();
    bench.frames();
    let tree = bench.cx.update(|w, _| w.debug_a11y_tree_json()).unwrap();
    assert!(tree.contains("\"role\": \"TabList\""), "{tree}");
    assert!(tree.contains("\"label\": \"Pages\""), "{tree}");
    assert!(tree.contains("\"role\": \"TabPanel\""), "{tree}");
    assert!(tree.contains("\"label\": \"Shape\""), "{tree}");
    assert!(tree.contains("\"Click\""), "{tree}");

    // A menu of few choices is named, and says what is chosen.
    bench.click_on("tab 1");
    bench.frames();
    let effects = bench.cx.update(|w, _| w.debug_a11y_tree_json()).unwrap();
    assert!(effects.contains("\"label\": \"Effects\""), "{effects}");
    assert!(effects.contains("\"role\": \"ComboBox\""), "{effects}");
    assert!(effects.contains("Wallpaper only"), "{effects}");
    assert!(
        effects.contains("\"label\": \"Backdrop source\""),
        "{effects}"
    );

    // Settings has Region role, ignores Ctrl+Escape, and closes on plain Escape even from outside its body.
    bench.click_on("gear");
    bench.frames();
    let settings = bench.cx.update(|w, _| w.debug_a11y_tree_json()).unwrap();
    assert!(settings.contains("\"role\": \"Region\""), "{settings}");
    assert!(settings.contains("\"label\": \"Settings\""), "{settings}");
    bench.keys("ctrl-escape");
    assert_eq!(bench.with(|s| s.view()), View::Settings);
    bench.keys("shift-tab escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);

    // Disabled sliders and drawing dots are skipped by Tab when locked.
    bench.click_on("tab 0");
    bench.unfold();
    bench.frames();
    fs::write(bench.folder.join("config.toml"), "[look]\nradius = nope\n").unwrap();
    bench.wait(600);
    assert!(bench.with(|s| s.is_locked()));
    let focused = |bench: &mut Bench| {
        bench
            .cx
            .update(|window, cx| window.focused(cx).map(|f| format!("{f:?}")))
            .unwrap()
    };
    let start = focused(&mut bench);
    let mut stops = 1;
    for _ in 0..40 {
        bench.keys("tab");
        if focused(&mut bench) == start {
            break;
        }
        stops += 1;
    }
    // The numbers can still be read, so their ten fields stay, and the four cards can be opened.
    assert!(stops <= 20, "disabled controls remained tab stops: {stops}");
}

#[gpui::test]
fn what_is_typed_for_one_corner_does_not_come_back_after_all_are_set(cx: &mut TestAppContext) {
    let text = "[look]\nradius = [10, 20, 10, 20]\n";
    for typed in ["15", "abc"] {
        let mut bench = Bench::new("four-typed", text, cx);
        bench.unfold_only("radius");
        bench.click_field("UpperLeft");
        bench.cx.simulate_input(typed);
        let at = bench.rail("Radius", 0.5);
        bench.click(at);
        bench.frames();
        bench.wait(900);
        let Some(Value::Number(all)) = bench.own("radius") else {
            panic!("{typed}: {:?}", bench.own("radius"))
        };
        assert!(all > 20., "{typed}: {all}");
    }
}

#[gpui::test]
fn resetting_row_when_own_equals_inherited_does_not_commit_uncommitted_edit(
    cx: &mut TestAppContext,
) {
    let text = "[look]\nradius = 12\n\n[[rule]]\nmatch = { focused = false }\nradius = 12\n";
    let mut bench = Bench::new("row-reset-equal-blur", text, cx);
    bench.click_on("scope 1");
    bench.frames();
    bench.click_field("Radius");
    bench.cx.simulate_input("15");
    let at = bench.place("reset radius").center();
    bench.cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                position: at,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                position: at,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    });
    bench.frames();
    assert_eq!(bench.own("radius"), None);
}

#[gpui::test]
fn what_redrawn_steps_aside_for_is_said(cx: &mut TestAppContext) {
    let mut bench = Bench::new("blocked", SAMPLE, cx);
    bench.cx.simulate_accessibility_activation();
    bench.connected(vec![]);
    let mut tree = |on, blocked: Option<&str>| {
        let status = Status {
            on,
            blocked: blocked.map(String::from),
            ..Default::default()
        };
        bench.change(|state, cx| state.hear(News::Report(Report::Status(status)), cx));
        bench.frames();
        let shown = bench.cx.debug_bounds("blocked").is_some();
        assert_eq!(shown, on && blocked.is_some());
        bench.cx.update(|w, _| w.debug_a11y_tree_json()).unwrap()
    };
    let named = tree(true, Some("admin.exe"));
    let title = "\"label\": \"redrawn steps aside for admin.exe\"";
    assert!(named.contains(title), "{named}");
    let unnamed = tree(true, Some(""));
    let title = "\"label\": \"redrawn steps aside for another program\"";
    assert!(unnamed.contains(title), "{unnamed}");
    let free = tree(true, None);
    assert!(!free.contains("steps aside"), "{free}");
    // During a pause only that is said.
    let paused = tree(false, Some("admin.exe"));
    assert!(
        paused.contains("\"label\": \"Redrawing paused\""),
        "{paused}"
    );
    assert!(!paused.contains("steps aside"), "{paused}");
}

#[gpui::test]
fn effects_page_combines_transparency_and_colour_cards(cx: &mut TestAppContext) {
    let mut bench = Bench::new("effects-cards", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(702.), px(900.)));
    let shape_top = bench.place("card corner").top();
    bench.click_on("tab 1");
    bench.frames();
    let cards = [
        "card opacity",
        "card xray",
        "card blur",
        "card saturation",
        "card shader",
    ]
    .map(|name| bench.place(name));
    assert_eq!(cards[0].top(), shape_top);
    for pair in cards.windows(2) {
        assert_eq!(pair[1].top() - pair[0].bottom(), px(crate::controls::CARDS));
    }
}
