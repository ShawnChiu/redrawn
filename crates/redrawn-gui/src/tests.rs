//! What the panel does, in a window that is never drawn.
use crate::caret::Caret;
use crate::controls::field::{compose, put_caret};
use crate::controls::row::Row;
use crate::controls::segments::Segments;
use crate::link::{News, Why};
use crate::model::{Leaf, Model, Page, Scope, Value};
use crate::panel::{Panel, bind_keys};
use crate::state::{Redrawn, State, Trouble};
use crate::system::System;
use crate::theme::{self, Theme};
use crate::words::{self, Tongue, W};
use gpui::{AppContext as _, Bounds, Entity, KeyUpEvent, Keystroke, Modifiers};
use gpui::{MouseButton, Pixels, Point, ScrollHandle, TestAppContext, VisualTestContext};
use gpui::{point, px, size};
use gpui_base::Root;
use redrawn_config::pipe::{Ask, Listed, Report, Status};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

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

struct Bench<'a> {
    folder: PathBuf,
    state: Entity<State>,
    asked: Rc<RefCell<Vec<Ask>>>,
    cx: &'a mut VisualTestContext,
}

impl Drop for Bench<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn dress(tongue: Tongue, cx: &mut gpui::App) {
    gpui_base::init(cx);
    bind_keys(cx);
    cx.set_global(tongue);
    let system = System {
        dark: true,
        accents: [gpui::rgb(0x60cdff).into(); 3],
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
        cx.update(|cx| dress(Tongue::English, cx));
        let asked: Rc<RefCell<Vec<Ask>>> = Rc::default();
        let (its, file) = (asked.clone(), folder.join("config.toml"));
        let state = cx.new(|cx| {
            let model = Model::open(file);
            State::new(model, move |ask| its.borrow_mut().push(ask), cx)
        });
        let shown = state.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let panel = cx.new(|cx| Panel::new(shown, window, cx));
            Root::new(panel, window, cx)
        });
        // Fields are told of the focus only then.
        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(540.), px(1600.)));
        cx.run_until_parked();
        Self {
            folder,
            state,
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
        self.cx.simulate_click(at, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn click_on(&mut self, what: &'static str) {
        let at = self.place(what).center();
        self.click(at);
    }

    /// In a row, so far along the rail of its slider.
    fn rail(&mut self, row: &'static str, part: f32) -> Point<Pixels> {
        let row = self.place(row);
        let (from, to) = (row.left() + px(9.), row.right() - px(56. + 10. + 9.));
        point(from + (to - from) * part, row.top() + px(42.))
    }

    fn click_field(&mut self, row: &'static str) {
        let row = self.place(row);
        self.click(point(row.right() - px(28.), row.top() + px(42.)));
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

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    /// A button waits for the key to come up, which `keys` never does.
    fn press(&mut self, key: &'static str) {
        self.keys(key);
        let keystroke = Keystroke::parse(key).unwrap();
        self.cx.simulate_event(KeyUpEvent { keystroke });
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
        assert!(
            row.top() > px(100.) && row.bottom() < px(500. - 44.),
            "{row:?}"
        );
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
    let row = bench.place("Radius");
    bench.click(point(row.right() - px(10.), row.top() + px(14.)));
    assert_eq!(bench.own("radius"), None);
    assert!(!bench.file().contains("radius = 12"));
    // The slider has the focus now, and can go on.
    bench.keys("right");
    assert_eq!(bench.own("radius"), number(21.));
}

#[gpui::test]
fn several_values_become_one(cx: &mut TestAppContext) {
    let mut bench = Bench::new("several", SAMPLE, cx);
    bench.click_on("scope 2");
    let inherited = bench.with(|state| state.shown(Leaf::of("border")).inherited.len());
    assert_eq!(inherited, 2);
    let (row, plain) = (bench.place("Border"), bench.place("ShadowOpacity"));
    // It says so.
    assert!(row.size.height > plain.size.height);
    bench.drag("Border", 0.2, 0.6);
    bench.drop_at("Border", 0.6);
    assert_eq!(bench.own("border"), number(6.));
}

#[gpui::test]
fn an_undo_goes_to_what_it_changes(cx: &mut TestAppContext) {
    let mut bench = Bench::new("goes", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.change(|state, cx| state.open_advanced(Leaf::of("shadow_y"), cx));
    bench.drag("ShadowY", 0.1, 0.5);
    bench.drop_at("ShadowY", 0.5);
    let changed = bench.own("shadow_y");
    assert_eq!(changed, number(15.));
    bench.click_on("scope 0");
    bench.click_on("tab 3");
    bench.change(|state, cx| {
        state.advanced = false;
        cx.notify();
    });
    assert_eq!(bench.with(|state| state.page()), Page::Motion);
    // From the list, where the focus is now.
    bench.keys("ctrl-z");
    let at = bench.with(|state| (state.scope(), state.page(), state.framed(), state.advanced));
    let leaf = Some(Leaf::of("shadow_y"));
    assert_eq!(at, (Scope::Rule(0), Page::Shape, leaf, true));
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
    bench.change(|state, cx| state.open_advanced(Leaf::of("shadow_y"), cx));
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
    bench.change(|state, cx| {
        state.advanced = true;
        cx.notify();
    });
    bench.cx.simulate_resize(size(px(540.), px(500.)));
    // From the list to the end of the page, over the button that closes the panel.
    bench.keys("shift-tab shift-tab");
    bench.expect_seen("ShadowY");
    // And around again: close, list, tabs, reset.
    bench.keys("tab tab tab tab");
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
    assert_eq!(seen, [one, two, two, one, Scope::All, two]);
}

#[gpui::test]
fn a_narrow_panel_has_a_menu_for_the_list(cx: &mut TestAppContext) {
    let mut bench = Bench::new("narrow", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(479.), px(720.)));
    bench.cx.run_until_parked();
    assert!(bench.cx.debug_bounds("scope 1").is_none());
    bench.click_on("scope");
    bench.click_on("scope 1");
    assert_eq!(bench.with(|state| state.scope()), Scope::Rule(0));
    assert!(bench.cx.debug_bounds("scope 1").is_none());
    // The same with keys, from the button that has the focus again.
    bench.press("enter");
    bench.keys("down");
    bench.keys("enter");
    assert_eq!(bench.with(|state| state.scope()), Scope::Rule(1));
    assert!(bench.cx.debug_bounds("scope 1").is_none());
}

#[gpui::test]
fn tabs_turn_the_page_with_arrows(cx: &mut TestAppContext) {
    let mut bench = Bench::new("tabs", SAMPLE, cx);
    bench.click_on("tab 0");
    bench.keys("right");
    assert_eq!(bench.with(|state| state.page()), Page::Glass);
    bench.keys("left left");
    assert_eq!(bench.with(|state| state.page()), Page::Motion);
}

#[gpui::test]
fn a_corner_is_chosen_with_keys(cx: &mut TestAppContext) {
    let mut bench = Bench::new("choice", SAMPLE, cx);
    let row = bench.place("Corner");
    let menu = point(row.center().x, row.top() + px(42.));
    bench.click(menu);
    bench.keys("down enter");
    assert_eq!(bench.own("corner"), Some(Value::text("square")));
    // By its first letter, and nothing with Escape.
    bench.keys("down n enter");
    assert_eq!(bench.own("corner"), Some(Value::text("notch")));
    bench.keys("enter up escape");
    assert_eq!(bench.own("corner"), Some(Value::text("notch")));
    // What is still another corner is a step to go on with.
    bench.keys("enter end enter");
    assert!(bench.with(|state| state.advanced));
    let input = "M0,1 L0.2,0.2 L1,0";
    bench.cx.simulate_input(input);
    bench.wait(750);
    assert_eq!(bench.own("corner"), Some(Value::text(input)));
}

#[gpui::test]
fn squareness_is_the_number_of_the_corner(cx: &mut TestAppContext) {
    let mut bench = Bench::new("squareness", SAMPLE, cx);
    let at = bench.rail("Squareness", 0.5);
    bench.click(at);
    bench.keys("right");
    assert_eq!(bench.own("corner"), number(4.1));
    // A drawn corner has none, and says so.
    let height = bench.place("Squareness").size.height;
    let drawn = Value::text("M0,1 L1,0");
    bench
        .change(|state, cx| {
            let gesture = state.new_drag();
            state.set(Leaf::of("corner"), drawn.clone(), gesture, cx)
        })
        .unwrap();
    assert!(bench.place("Squareness").size.height > height);
    bench.drag("Squareness", 0.1, 0.9);
    bench.drop_at("Squareness", 0.9);
    assert_eq!(bench.own("corner"), Some(drawn));
}

#[gpui::test]
fn a_path_that_is_none_is_said(cx: &mut TestAppContext) {
    let mut bench = Bench::new("path", SAMPLE, cx);
    bench.change(|state, cx| state.open_advanced(Leaf::of("corner"), cx));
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
    bench.change(|state, cx| {
        state.advanced = true;
        cx.notify();
    });
    let row = bench.place("Four");
    let switch = point(row.right() - px(20.), row.top() + px(14.));
    bench.click(switch);
    let twenty = Value::Number(20.);
    assert_eq!(
        bench.own("radius"),
        Some(Value::List(vec![twenty.clone(); 4]))
    );
    // The field at the lower left is the last one.
    let row = bench.place("Four");
    bench.click(point(row.left() + px(40.), row.bottom() - px(14.)));
    bench.keys("5 enter");
    let mut wanted = vec![twenty; 4];
    wanted[3] = Value::Number(5.);
    assert_eq!(bench.own("radius"), Some(Value::List(wanted)));
    // It has moved, because the sharp corner has a note now.
    let row = bench.place("Four");
    bench.click(point(row.right() - px(20.), row.top() + px(14.)));
    assert_eq!(bench.own("radius"), number(20.));
    assert_eq!(bench.own("corner"), Some(Value::text("squircle")));
}

#[gpui::test]
fn a_colour_is_picked(cx: &mut TestAppContext) {
    let mut bench = Bench::new("colour", SAMPLE, cx);
    let row = bench.place("BorderColour");
    bench.click(point(row.left() + px(30.), row.top() + px(42.)));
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
    // The list and the tabs; two for the corner and its reset, two for its number, three for its size, three for the
    // border, three for its colours, the shadow, two for its strength; Advanced; and undo is off: peek, power, close.
    assert_eq!(seen.len(), 2 + 2 + 2 + 3 + 3 + 3 + 1 + 2 + 1 + 3);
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
        ("zen.exe and 1 more".into(), "1 window now".into())
    );
    bench
        .cx
        .update(|_, cx| words::speak(crate::model::Language::TraditionalChinese, cx));
    bench.cx.run_until_parked();
    assert_eq!(
        count(&mut bench),
        ("zen.exe 等 2 個".into(), "現在有 1 個視窗".into())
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
            let from = crate::names::from(leaf, &state.shown(leaf), state, cx).unwrap();
            [from.short, from.long].map(String::from)
        })
    };
    let two = Scope::Rule(1);
    assert_eq!(
        from(&mut bench, Scope::All, "radius"),
        ["Built in", "Built in: 13"]
    );
    let all = ["From “All windows”", "From “All windows”: Squircle"];
    assert_eq!(from(&mut bench, two, "corner"), all);
    let both = "Depends on the window: 1 / 2";
    assert_eq!(from(&mut bench, two, "border"), [both, both]);
    // Without a setting there are a few, too many to name.
    fs::write(bench.folder.join("config.toml"), "").unwrap();
    bench.wait(600);
    let corner = ["Built in", "Built in: Superellipse 2.618"];
    assert_eq!(from(&mut bench, Scope::All, "corner"), corner);
    let colours = ["Depends on the window"; 2];
    assert_eq!(from(&mut bench, Scope::All, "border_color"), colours);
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
    let peek = bench.place("peek").center();
    let (left, none) = (MouseButton::Left, Modifiers::default());
    bench.cx.simulate_mouse_down(peek, left, none);
    bench
        .cx
        .simulate_mouse_up(point(px(5.), px(5.)), left, none);
    assert_eq!(*bench.asked.borrow(), [Ask::Hold(true), Ask::Hold(false)]);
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
    assert_eq!(bench.with(|state| state.page()), Page::Glass);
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
    assert_eq!(bench.with(|state| state.trouble()), Some(Trouble::NotSaved));
    set_locked(false);
    bench.wait(600);
    assert_eq!(bench.with(|state| state.trouble()), None);
    assert!(bench.file().contains("radius = 24"));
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
    bench.change(|state, cx| state.open_advanced(Leaf::of("corner"), cx));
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
    put(&mut bench, 1, 4);
    assert_eq!(selected(&mut bench), 3..3);
    // About another text than there is by now.
    put(&mut bench, 2, 3);
    assert_eq!(selected(&mut bench), 3..3);
    // As long as it is not finished, it is not looked at.
    bench.wait(750);
    assert_eq!(bench.own("corner"), Some(Value::text("squircle")));
}

/// No page has it yet.
#[gpui::test]
fn segments_choose_one_of_a_few(cx: &mut TestAppContext) {
    let mut bench = Bench::new("segments", "[look]\nxray = true\n", cx);
    let its = bench.state.clone();
    let (_, cx) = bench.cx.add_window_view(|window, cx| {
        let row = Row::new(&its, "xray", W::Glass, &ScrollHandle::new());
        let choices = vec![(Value::Bool(true), W::On), (Value::Bool(false), W::Off)];
        let segments = cx.new(|cx| Segments::new(row, choices, cx));
        Root::new(segments, window, cx)
    });
    cx.run_until_parked();
    // The first is the button that resets it.
    cx.simulate_keystrokes("tab tab right");
    assert_eq!(bench.own("xray"), Some(Value::Bool(false)));
}
