//! The curve editor and the spring on the page Motion.
use super::*;
use crate::line::{Kind, Line};

const EASE: &str = "[look]\ncurve = \"ease\"\n";

impl Bench<'_> {
    fn open_curve(&mut self) {
        self.click_on("tab 3");
        self.change(|state, cx| {
            state.reach.outside = true;
            state.open_advanced(Leaf::of("curve"), cx);
        });
        self.frames();
    }

    /// A place in the motion curve picture, for the default vertical reach [-0.45, 1.45].
    fn curve_spot(&mut self, x: f32, y: f32) -> Point<Pixels> {
        let all = self.place("picture");
        let part_x = 0.1 + x * 0.8;
        let part_y = 0.1 + ((y - 1.45) / (-0.45 - 1.45)) * 0.8;
        all.origin + point(all.size.width * part_x, all.size.height * part_y)
    }

    fn drag_between(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        for step in 1..=5 {
            let at = from + (to - from) * (step as f32 / 5.);
            self.cx.simulate_mouse_move(at, left, none);
        }
    }

    fn release(&mut self) {
        let at = self.cx.update(|window, _| window.mouse_position());
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn bar_at(&mut self, bar: &'static str, part: f32) -> Point<Pixels> {
        let all = self.place(bar);
        let (from, to) = (all.left() + px(9.), all.right() - px(9.));
        point(from + (to - from) * part, all.center().y)
    }

    fn curve_line(&mut self) -> Line {
        let own = self.own("curve").unwrap();
        Line::read(Kind::Motion, &own).unwrap()
    }

    fn spring_values(&mut self) -> (f64, Option<f64>) {
        let Some(Value::Table(_)) = self.own("curve") else {
            panic!("not a spring: {:?}", self.own("curve"));
        };
        let table = self.own("curve").unwrap();
        let number = |key| match table.get(key) {
            Some(Value::Number(n)) => Some(*n),
            _ => None,
        };
        (number("stiffness").unwrap(), number("damping"))
    }
}

fn near(found: [f64; 2], wanted: [f64; 2]) -> bool {
    (found[0] - wanted[0]).hypot(found[1] - wanted[1]) < 0.03
}

fn near_px(found: Point<Pixels>, wanted: Point<Pixels>) -> bool {
    let off = found - wanted;
    off.x.as_f32().hypot(off.y.as_f32()) < 3.
}

/// A valid curve path in redrawn-config with too many sharp corners for the point editor.
fn zigzag_path() -> String {
    let mut path = String::from("M0,1");
    for i in 1..25 {
        let x = i as f64 / 25.;
        let y = if i % 2 == 1 { 0.2 } else { 0.8 };
        path.push_str(&format!(" L{x:.2},{y}"));
    }
    path.push_str(" L1,0");
    path
}

#[gpui::test]
fn custom_in_pace_opens_the_curve_editor_with_the_set_curve_and_play_in_sight(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("motion-custom", EASE, cx);
    bench.connected(vec![listed("a.exe", "A", true)]);
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    bench.click_on("tab 3");
    bench.frames();
    // Open Custom… from the Pace menu.
    bench.click_menu("Pace");
    bench.click_on("choice 9");
    bench.frames();
    // Opening does not touch the file, and shows title, play button and picture without scrolling.
    assert_eq!(bench.file(), EASE);
    let scroll = bench.place("scroll");
    let row = bench.place("OwnCurve");
    let play = bench.place("play curve");
    let picture = bench.place("picture");
    assert!(row.top() >= scroll.top(), "{row:?} {scroll:?}");
    assert!(
        play.top() >= scroll.top() && play.bottom() <= scroll.bottom(),
        "{play:?} {scroll:?}"
    );
    assert!(
        picture.top() >= scroll.top() && picture.bottom() <= scroll.bottom(),
        "{picture:?} {scroll:?}"
    );
    // The handles start where "ease" has them: [0.25, 0.1, 0.25, 1.0].
    let handle = bench.place("After(0)").center();
    let wanted = bench.curve_spot(0.25, 0.1);
    assert!(near_px(handle, wanted), "{handle:?} vs {wanted:?}");
    // Playing works right from the editor without scrolling.
    bench.asked.borrow_mut().clear();
    bench.click_on("play curve");
    assert_eq!(
        bench.asked.borrow().last(),
        Some(&Ask::Play {
            window: 1,
            act: Act::Open,
        })
    );
    // Four-number list: opened as drawn, untouched.
    drop(bench);
    let list_text = "[look]\ncurve = [0.3, -0.2, 0.5, 1.4]\n";
    let mut bench = Bench::new("motion-custom-list", list_text, cx);
    bench.click_on("tab 3");
    bench.click_menu("Pace");
    bench.keys("end enter");
    bench.frames();
    assert_eq!(bench.file(), list_text);
    let handle = bench.place("After(0)").center();
    let wanted = bench.curve_spot(0.3, -0.2);
    assert!(near_px(handle, wanted), "{handle:?} vs {wanted:?}");
    // Path: opened with its interior point, untouched.
    drop(bench);
    let path_text = "[look]\ncurve = \"M0,100 L30,70 L100,0\"\n";
    let mut bench = Bench::new("motion-custom-path", path_text, cx);
    bench.click_on("tab 3");
    bench.click_menu("Pace");
    bench.keys("end enter");
    bench.frames();
    assert_eq!(bench.file(), path_text);
    let mid = bench.place("Point(1)").center();
    let wanted = bench.curve_spot(0.3, 0.3);
    assert!(near_px(mid, wanted), "{mid:?} vs {wanted:?}");
    // Spring with other numbers: opens in Spring mode, untouched.
    drop(bench);
    let spring_text = "[look]\ncurve = { stiffness = 500, damping = 1.2 }\n";
    let mut bench = Bench::new("motion-custom-spring", spring_text, cx);
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    bench.click_on("tab 3");
    bench.click_menu("Pace");
    bench.keys("end enter");
    bench.frames();
    assert_eq!(bench.file(), spring_text);
    bench.place("spring plot");
    bench.place("Stiffness");
    bench.place("Damping");
    bench.place("spring time");
}

#[gpui::test]
fn dragging_a_curve_saves_once_per_drag_and_undoes_in_one_step(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-drag", EASE, cx);
    bench.open_curve();
    assert_eq!(bench.file(), EASE);
    let before = bench.previews();
    let from = bench.place("After(0)").center();
    let to = bench.curve_spot(0.6, 0.8);
    bench.drag_between(from, to);
    assert!(bench.previews() > before + 3);
    // Nothing is written to the file while dragging.
    assert_eq!(bench.file(), EASE);
    bench.release();
    let line = bench.curve_line();
    assert!(near(line.points[0].after, [0.6, 0.8]), "{line:?}");
    let dragged = bench.own("curve").unwrap();
    assert!(matches!(dragged, Value::List(ref all) if all.len() == 4));
    assert_ne!(bench.file(), EASE);
    // One undo step brings back the named curve.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), EASE);
    bench.keys("ctrl-y");
    assert_eq!(bench.own("curve"), Some(dragged.clone()));
    // Adding a point turns four numbers into a path, and undo brings four numbers back.
    bench.click_on("add point");
    assert!(matches!(bench.own("curve"), Some(Value::Text(ref p)) if p.starts_with('M')));
    bench.keys("ctrl-z");
    assert_eq!(bench.own("curve"), Some(dragged));
    // Dragging the logarithmic stiffness slider saves once and lands near the geometric middle.
    bench.click_on("mode 1");
    bench.frames();
    let before_spring = bench.file();
    let before_previews = bench.previews();
    let from = bench.bar_at("stiffness bar", 0.68);
    let to = bench.bar_at("stiffness bar", 0.5);
    bench.drag_between(from, to);
    assert!(bench.previews() > before_previews + 1);
    assert_eq!(bench.file(), before_spring);
    bench.release();
    let (stiffness, damping) = bench.spring_values();
    // Geometric middle of 50..3000 is ~387 (snapped to 390), nowhere near linear 1525.
    assert!(
        (350.0..=430.0).contains(&stiffness),
        "expected log midpoint ~390, got {stiffness}"
    );
    assert_eq!(damping, Some(0.7));
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), before_spring);
}

#[gpui::test]
fn spring_numbers_are_written_in_range_and_refused_with_a_reason(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-spring", EASE, cx);
    bench.open_curve();
    bench.click_on("mode 1");
    bench.frames();
    // Begins with { stiffness = 800, damping = 0.7 } and shows its duration.
    assert_eq!(bench.spring_values(), (800., Some(0.7)));
    bench.place("spring time");
    // Values across the full file range (including beyond the slider) are accepted.
    for (keys, wanted) in [
        ("1 0 enter", 10.),
        ("5 0 0 0 0 enter", 50_000.),
        ("1 0 0 0 0 0 enter", 100_000.),
        ("1 enter", 1.),
    ] {
        bench.click_on("stiffness field");
        bench.keys("ctrl-a");
        bench.keys(keys);
        assert_eq!(bench.spring_values().0, wanted, "{keys}");
    }
    for (keys, wanted) in [("0 . 1 enter", 0.1), ("5 enter", 5.), ("1 0 enter", 10.)] {
        bench.click_on("damping field");
        bench.keys("ctrl-a");
        bench.keys(keys);
        assert_eq!(bench.spring_values().1, Some(wanted), "{keys}");
    }
    // Out-of-range or non-numeric stiffness is refused with a visible reason and never written.
    bench.click_on("stiffness field");
    bench.keys("ctrl-a 8 0 0 enter");
    let stiff_height = bench.place("Stiffness").size.height;
    let good = bench.file();
    for bad in ["0 enter", "- 5 enter", "1 0 0 0 0 1 enter", "x enter"] {
        bench.click_on("stiffness field");
        bench.keys("ctrl-a");
        bench.keys(bad);
        assert_eq!(bench.file(), good, "{bad}");
        assert!(bench.place("Stiffness").size.height > stiff_height, "{bad}");
    }
    bench.click_on("stiffness field");
    bench.keys("ctrl-a 8 0 0 enter");
    assert_eq!(bench.place("Stiffness").size.height, stiff_height);
    // Out-of-range or non-numeric damping is refused with a visible reason and never written.
    let damp_height = bench.place("Damping").size.height;
    let good = bench.file();
    for bad in ["0 enter", "0 . 0 5 enter", "1 0 . 1 enter", "x enter"] {
        bench.click_on("damping field");
        bench.keys("ctrl-a");
        bench.keys(bad);
        assert_eq!(bench.file(), good, "{bad}");
        assert!(bench.place("Damping").size.height > damp_height, "{bad}");
    }
    // A spring written without damping keeps damping omitted until damping itself is changed.
    drop(bench);
    let no_damping = "[look]\ncurve = { stiffness = 500 }\n";
    let mut bench = Bench::new("motion-spring-no-damping", no_damping, cx);
    bench.open_curve();
    assert_eq!(bench.file(), no_damping);
    bench.click_on("stiffness field");
    bench.keys("6 0 0 enter");
    assert_eq!(bench.spring_values(), (600., None));
    bench.click_on("damping field");
    bench.keys("0 . 8 enter");
    assert_eq!(bench.spring_values(), (600., Some(0.8)));
}

#[gpui::test]
fn switching_between_own_curve_and_spring_brings_back_what_was_there(cx: &mut TestAppContext) {
    // 1. Four-number list -> spring (edited) -> back -> spring again.
    let list_text = "[look]\ncurve = [0.3, -0.2, 0.5, 1.4]\n";
    let mut bench = Bench::new("motion-switch-list", list_text, cx);
    bench.open_curve();
    let original = bench.own("curve").unwrap();
    bench.click_on("mode 1");
    bench.frames();
    bench.click_on("stiffness field");
    bench.keys("1 2 0 0 enter");
    assert_eq!(bench.spring_values(), (1200., Some(0.7)));
    bench.click_on("mode 0");
    bench.frames();
    assert_eq!(bench.own("curve"), Some(original));
    bench.click_on("mode 1");
    bench.frames();
    assert_eq!(bench.spring_values(), (1200., Some(0.7)));
    // 2. User-written SVG path -> spring -> back brings back the exact path.
    drop(bench);
    let path_text = "[look]\ncurve = \"M0,100 L30,70 L100,0\"\n";
    let mut bench = Bench::new("motion-switch-path", path_text, cx);
    bench.open_curve();
    bench.click_on("mode 1");
    bench.frames();
    assert_eq!(bench.spring_values(), (800., Some(0.7)));
    bench.click_on("mode 0");
    bench.frames();
    assert_eq!(
        bench.own("curve"),
        Some(Value::text("M0,100 L30,70 L100,0"))
    );
    // 3. Inherited built-in curve -> spring -> back resets to inherited.
    drop(bench);
    let empty = "[look]\nradius = 12\n";
    let mut bench = Bench::new("motion-switch-inherited", empty, cx);
    bench.open_curve();
    assert_eq!(bench.own("curve"), None);
    bench.click_on("mode 1");
    bench.frames();
    assert!(bench.own("curve").is_some());
    bench.click_on("mode 0");
    bench.frames();
    assert_eq!(bench.own("curve"), None);
    // 4. Starting from a spring with other numbers -> own curve -> back brings back those numbers.
    drop(bench);
    let spring_text = "[look]\ncurve = { stiffness = 450, damping = 1.3 }\n";
    let mut bench = Bench::new("motion-switch-spring", spring_text, cx);
    bench.open_curve();
    bench.click_on("mode 0");
    bench.frames();
    assert!(matches!(bench.own("curve"), Some(Value::List(_))));
    bench.click_on("mode 1");
    bench.frames();
    assert_eq!(bench.spring_values(), (450., Some(1.3)));
}

#[gpui::test]
fn what_cannot_be_drawn_is_kept_and_said(cx: &mut TestAppContext) {
    // 1. Named "spring" preset cannot be dragged as points.
    let named_spring = "[look]\ncurve = \"spring\"\n";
    let mut bench = Bench::new("motion-undrawable-spring", named_spring, cx);
    bench.open_curve();
    assert_eq!(bench.file(), named_spring);
    bench.place("curve plot");
    bench.place("not drawn");
    assert!(bench.cx.debug_bounds("picture").is_none());
    // Switching to Spring and back brings back "spring".
    bench.click_on("mode 1");
    bench.frames();
    assert_eq!(bench.spring_values(), (800., Some(0.7)));
    bench.click_on("mode 0");
    bench.frames();
    assert_eq!(bench.own("curve"), Some(Value::text("spring")));
    // 2. A valid SVG path with > 19 sharp segments cannot be drawn, is kept and said.
    drop(bench);
    let zigzag = zigzag_path();
    assert!(Line::read(Kind::Motion, &Value::text(&zigzag)).is_none());
    let path_text = format!("[look]\ncurve = \"{zigzag}\"\n");
    let mut bench = Bench::new("motion-undrawable-path", &path_text, cx);
    assert!(bench.with(|s| s.model().broken().is_none()));
    bench.open_curve();
    assert_eq!(bench.file(), path_text);
    bench.place("curve plot");
    bench.place("not drawn");
    assert!(bench.cx.debug_bounds("picture").is_none());
    bench.click_on("mode 1");
    bench.frames();
    bench.click_on("mode 0");
    bench.frames();
    assert_eq!(bench.own("curve"), Some(Value::text(zigzag)));
    // 3. Multiple curves depending on the window ("Mixed"): kept and said.
    drop(bench);
    let mixed = "\
[look]
[[rule]]
match = { dark = true }
curve = \"ease\"
[[rule]]
match = { dark = false }
curve = \"linear\"
[[rule]]
match = { focused = false }
border = 1
";
    let mut bench = Bench::new("motion-mixed", mixed, cx);
    let mut light = listed("b.exe", "B", false);
    light.window = 2;
    light.dark = false;
    bench.connected(vec![listed("a.exe", "A", false), light]);
    bench.click_on("scope 3");
    bench.open_curve();
    assert_eq!(bench.file(), mixed);
    bench.place("not drawn");
    assert!(bench.cx.debug_bounds("picture").is_none());
    assert!(bench.cx.debug_bounds("Stiffness").is_none());
}

#[gpui::test]
fn the_curve_editor_works_with_keys_only(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-keys", EASE, cx);
    bench.connected(vec![listed("a.exe", "A", true)]);
    // From the list, reach the tabs with Tab (over both ways to add and More), turn to Motion with arrows, then Tab to Pace.
    bench.keys("tab tab tab tab right right right");
    bench.frames();
    assert_eq!(bench.with(|state| state.page()), Page::Motion);
    // Time bar, Time field, Pace reset, Pace menu.
    bench.keys("tab tab tab tab");
    bench.keys("enter end enter");
    bench.frames();
    // Move the first handle with arrow keys and undo it.
    bench.keys("right right shift-up");
    bench.wait(900);
    let line = bench.curve_line();
    assert!(near(line.points[0].after, [0.27, 0.2]), "{line:?}");
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), EASE);
    // Shift+Tab back to "Own curve | Spring", switch to Spring with Right.
    bench.keys("shift-tab");
    bench.keys("right");
    bench.frames();
    assert_eq!(bench.spring_values(), (800., Some(0.7)));
    // Tab through Stiffness bar, Stiffness field, Damping bar, Damping field.
    bench.keys("tab right right");
    bench.wait(900);
    assert_eq!(bench.spring_values(), (820., Some(0.7)));
    bench.keys("tab ctrl-a 1 0 0 0 enter");
    assert_eq!(bench.spring_values(), (1000., Some(0.7)));
    bench.keys("tab right");
    bench.wait(900);
    assert_eq!(bench.spring_values(), (1000., Some(0.75)));
    bench.keys("tab ctrl-a 0 . 5 enter");
    assert_eq!(bench.spring_values(), (1000., Some(0.5)));
    // Shift+Tab back to the Spring segment and press Left to restore "ease".
    bench.keys("shift-tab shift-tab shift-tab shift-tab");
    bench.keys("left");
    bench.frames();
    assert_eq!(bench.own("curve"), Some(Value::text("ease")));
    // Shift+Tab to the play button and activate it with Space.
    bench.asked.borrow_mut().clear();
    bench.keys("shift-tab");
    bench.press("space");
    assert_eq!(
        bench.asked.borrow().last(),
        Some(&Ask::Play {
            window: 1,
            act: Act::Open,
        })
    );
}

#[gpui::test]
fn both_languages_work_for_the_curve_editor(cx: &mut TestAppContext) {
    let words_to_check = [
        W::OwnCurveChoice,
        W::Stiffness,
        W::Damping,
        W::SpringTakes,
        W::CurveNotDrawn,
        W::CurveMixed,
    ];
    for locale in LocaleId::all() {
        let code = locale.code();
        let mut bench = Bench::new(&format!("motion-lang-{code}"), EASE, cx);
        bench.cx.update(|_, cx| words::set_locale(locale, cx));
        for word in words_to_check {
            let text = bench.cx.update(|_, cx| words::t(word, cx));
            assert!(!text.is_empty(), "{code} {word:?}");
        }
        bench.open_curve();
        bench.place("OwnCurve");
        bench.place("play curve");
        bench.place("mode 0");
        bench.place("mode 1");
        bench.place("picture");
        // Switch to Spring and check layout (including at narrow width + 200% text).
        bench.click_on("mode 1");
        bench.frames();
        bench.place("spring plot");
        bench.place("spring time");
        let stiff = bench.place("Stiffness");
        let damp = bench.place("Damping");
        assert!(stiff.bottom() <= damp.top(), "{stiff:?} {damp:?}");
        // Out-of-range error in this language.
        bench.click_on("stiffness field");
        bench.keys("ctrl-a 0 enter");
        assert!(bench.place("Stiffness").size.height > stiff.size.height);
        // Narrow + 200% text: Stiffness and Damping still do not overlap.
        bench.cx.update(|_, cx| {
            let system = System {
                dark: true,
                accents: [gpui::rgb(0x60cdff).into(); 3],
                text_scale: 2.,
                contrast: None,
            };
            theme::set(Theme::new(system), cx);
        });
        bench.cx.simulate_resize(size(px(360.), px(720.)));
        bench.frames();
        let stiff = bench.place("Stiffness");
        let damp = bench.place("Damping");
        assert!(stiff.bottom() <= damp.top(), "{code} {stiff:?} {damp:?}");
    }
}

const PLAIN_LOOK: &str = "[look]\nradius = 12\n";

fn parse_look(text: &str) -> redrawn_config::look::Look {
    let looks = redrawn_config::settings::parse(
        text,
        std::path::Path::new(""),
        &redrawn_config::settings::Given::default(),
    )
    .unwrap_or_else(|e| panic!("redrawn-config refused config:\n{text}\nerror: {e:?}"));
    let holding: Vec<_> = looks.rules.iter().map(|r| r.when.is_none()).collect();
    looks.look(&holding)
}

impl Bench<'_> {
    /// Of a row with nothing below the field. Its name may take two lines.
    fn click_low_field(&mut self, row: &'static str) {
        let row = self.place(row);
        self.click(point(row.right() - px(28.), row.bottom() - px(14.)));
    }

    fn open_motion_advanced(&mut self) {
        self.click_on("tab 3");
        self.change(|state, cx| {
            state.advanced = true;
            cx.notify();
        });
        self.frames();
    }
}

#[gpui::test]
fn open_close_move_and_resize_have_their_own_time_and_pace(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-per-action", PLAIN_LOOK, cx);
    bench.connected(vec![listed("a.exe", "A", true)]);
    bench.open_motion_advanced();
    // All five action folds start closed.
    for fold in ["open", "close", "move", "resize", "transition"] {
        bench.place(match fold {
            "open" => "fold open",
            "close" => "fold close",
            "move" => "fold move",
            "resize" => "fold resize",
            _ => "fold transition",
        });
    }
    assert!(bench.cx.debug_bounds("body open").is_none());
    assert!(bench.cx.debug_bounds("body transition").is_none());

    let cases = [
        (
            "fold open",
            "row open.time",
            "reset open.time",
            "open.time",
            "row open.curve",
            "reset open.curve",
            "open.curve",
            Act::Open,
        ),
        (
            "fold close",
            "row close.time",
            "reset close.time",
            "close.time",
            "row close.curve",
            "reset close.curve",
            "close.curve",
            Act::Close,
        ),
        (
            "fold move",
            "row move.time",
            "reset move.time",
            "move.time",
            "row move.curve",
            "reset move.curve",
            "move.curve",
            Act::Move,
        ),
        (
            "fold resize",
            "row resize.time",
            "reset resize.time",
            "resize.time",
            "row resize.curve",
            "reset resize.curve",
            "resize.curve",
            Act::Resize,
        ),
    ];

    for (fold, time_row, time_reset, time_leaf, curve_row, curve_reset, curve_leaf, act) in cases {
        bench.click_on(fold);
        bench.frames();
        // Set time and verify redrawn-config reads it, then remove it again.
        bench.click_field(time_row);
        bench.keys("ctrl-a 0 . 4 enter");
        assert_eq!(bench.own(time_leaf), number(0.4), "{time_leaf}");
        assert_eq!(parse_look(&bench.file()).change(act).time, 0.4, "{act:?}");
        bench.click_on(time_reset);
        assert_eq!(bench.own(time_leaf), None, "{time_leaf}");
        assert_eq!(bench.file(), PLAIN_LOOK, "{time_leaf} reset");

        // Choose a pace from the menu (0 = Same as all animations, 1 = smooth, 2 = linear, 3 = ease).
        bench.click_menu(curve_row);
        bench.click_on("choice 3");
        bench.frames();
        assert_eq!(
            bench.own(curve_leaf),
            Some(Value::text("ease")),
            "{curve_leaf}"
        );
        assert_eq!(
            parse_look(&bench.file()).change(act).curve,
            redrawn_config::curve::Curve::named("ease").unwrap(),
            "{act:?}"
        );
        // Going back to "Same as all animations" removes the key.
        bench.click_menu(curve_row);
        bench.click_on("choice 0");
        bench.frames();
        assert_eq!(bench.own(curve_leaf), None, "{curve_leaf}");
        assert_eq!(bench.file(), PLAIN_LOOK, "{curve_leaf} back to all");

        // "Custom…" opens the same curve editor for this action and plays this action.
        bench.click_menu(curve_row);
        bench.keys("end enter");
        bench.frames();
        assert_eq!(bench.with(|s| s.curve), Leaf::of(curve_leaf));
        bench.place("curve target");
        bench.asked.borrow_mut().clear();
        bench.click_on("play curve");
        assert_eq!(
            bench.asked.borrow().last(),
            Some(&Ask::Play { window: 1, act })
        );
        let from = bench.place("After(0)").center();
        let to = bench.curve_spot(0.6, 0.8);
        bench.drag_between(from, to);
        bench.release();
        assert!(bench.own(curve_leaf).is_some(), "{curve_leaf} drawn");
        assert_eq!(bench.own("curve"), None, "main curve untouched");
        parse_look(&bench.file());

        // Switching back to all animations hides the target strip and leaves this action's curve intact.
        bench.click_on("curve back");
        bench.frames();
        assert_eq!(bench.with(|s| s.curve), Leaf::of("curve"));
        assert!(bench.cx.debug_bounds("curve target").is_none());
        bench.click_on(curve_reset);
        assert_eq!(bench.own(curve_leaf), None);
        assert_eq!(bench.file(), PLAIN_LOOK);

        bench.click_on(fold);
        bench.frames();
    }
}

#[gpui::test]
fn time_beside_a_spring_is_disabled_and_says_why(cx: &mut TestAppContext) {
    let start = "[look]\nopen = { time = 0.5 }\n";
    let mut bench = Bench::new("motion-spring-time", start, cx);
    bench.open_motion_advanced();
    bench.click_on("fold open");
    bench.frames();
    let normal_h = bench.place("row open.time").size.height;

    // Switch open.curve to a spring via Custom…: open.time is removed and disabled.
    bench.click_menu("row open.curve");
    bench.keys("end enter");
    bench.frames();
    bench.click_on("mode 1");
    bench.frames();
    assert!(matches!(bench.own("open.curve"), Some(Value::Table(_))));
    assert_eq!(bench.own("open.time"), None);
    let with_spring = bench.file();
    parse_look(&with_spring);

    // Dragging or typing into disabled open.time does nothing and leaves the file valid.
    bench.drag("row open.time", 0.2, 0.8);
    bench.drop_at("row open.time", 0.8);
    bench.click_field("row open.time");
    bench.keys("0 . 3 enter");
    assert_eq!(bench.own("open.time"), None);
    assert_eq!(bench.file(), with_spring);

    // Going back to "Follow global" re-enables open.time.
    bench.click_menu("row open.curve");
    bench.click_on("choice 0");
    bench.frames();
    assert_eq!(bench.place("row open.time").size.height, normal_h);
    bench.click_field("row open.time");
    bench.keys("ctrl-a 0 . 6 enter");
    assert_eq!(bench.own("open.time"), number(0.6));

    // Also check transition.time, transition.in.time, and transition.<setting> beside spring tables.
    drop(bench);
    let trans_spring = "[look]\ntransition = { curve = { stiffness = 800, damping = 0.7 }, in = { curve = { stiffness = 600 } }, opacity = { curve = { stiffness = 500 } } }\n";
    let mut bench = Bench::new("motion-trans-spring", trans_spring, cx);
    parse_look(trans_spring);
    bench.open_motion_advanced();
    bench.click_on("fold transition");
    bench.frames();
    // Disabled fields ignore typing while transition.out.time (no spring) still works.
    bench.click_field("row transition.time");
    bench.keys("0 . 4 enter");
    bench.click_low_field("row transition.in.time");
    bench.keys("0 . 4 enter");
    bench.click_on("single opacity field");
    bench.keys("0 . 4 enter");
    assert_eq!(bench.file(), trans_spring);
    bench.click_low_field("row transition.out.time");
    bench.keys("ctrl-a 0 . 3 enter");
    assert_eq!(bench.own("transition.out.time"), number(0.3));
    parse_look(&bench.file());
}

#[gpui::test]
fn open_and_close_numbers_and_resize_snapshot(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-numbers", PLAIN_LOOK, cx);
    bench.open_motion_advanced();
    // Open numbers (including values beyond the slider).
    bench.click_on("fold open");
    bench.frames();
    for (row, keys, leaf, wanted) in [
        ("row open.size", "ctrl-a 2 . 5 enter", "open.size", 2.5),
        ("row open.x", "ctrl-a - 3 5 0 enter", "open.x", -350.),
        ("row open.y", "ctrl-a 4 0 0 enter", "open.y", 400.),
        (
            "row open.opacity",
            "ctrl-a 0 . 5 enter",
            "open.opacity",
            0.5,
        ),
    ] {
        bench.click_field(row);
        bench.keys(keys);
        assert_eq!(bench.own(leaf), number(wanted), "{leaf}");
    }
    let look = parse_look(&bench.file());
    assert_eq!(look.opening.size, 2.5);
    assert_eq!(look.opening.away, [-350., 400.]);
    assert_eq!(look.opening.opacity, 0.5);
    // Out-of-range value is refused with an inline error and never written.
    let op_h = bench.place("row open.opacity").size.height;
    let good = bench.file();
    bench.click_field("row open.opacity");
    bench.keys("ctrl-a 2 enter");
    assert_eq!(bench.file(), good);
    assert!(bench.place("row open.opacity").size.height > op_h);
    bench.click_field("row open.opacity");
    bench.keys("ctrl-a 0 . 5 enter");
    assert_eq!(bench.place("row open.opacity").size.height, op_h);
    // Resetting all four removes open from the file.
    for reset in [
        "reset open.size",
        "reset open.x",
        "reset open.y",
        "reset open.opacity",
    ] {
        bench.click_on(reset);
    }
    assert_eq!(bench.file(), PLAIN_LOOK);
    bench.click_on("fold open");
    bench.frames();

    // Close numbers.
    bench.click_on("fold close");
    bench.frames();
    for (row, keys, leaf, wanted) in [
        ("row close.size", "ctrl-a 0 . 8 enter", "close.size", 0.8),
        ("row close.x", "ctrl-a 1 2 0 enter", "close.x", 120.),
        ("row close.y", "ctrl-a - 8 0 enter", "close.y", -80.),
        (
            "row close.opacity",
            "ctrl-a 0 . 2 enter",
            "close.opacity",
            0.2,
        ),
    ] {
        bench.click_field(row);
        bench.keys(keys);
        assert_eq!(bench.own(leaf), number(wanted), "{leaf}");
    }
    let look = parse_look(&bench.file());
    assert_eq!(look.closing.size, 0.8);
    assert_eq!(look.closing.away, [120., -80.]);
    assert_eq!(look.closing.opacity, 0.2);
    bench.click_on("fold close");
    bench.frames();

    // resize.snapshot toggle and reset.
    bench.click_on("fold resize");
    bench.frames();
    bench.click_on("toggle resize.snapshot");
    assert_eq!(bench.own("resize.snapshot"), Some(Value::Bool(false)));
    assert!(!parse_look(&bench.file()).snapshot);
    bench.click_on("toggle resize.snapshot");
    assert_eq!(bench.own("resize.snapshot"), Some(Value::Bool(true)));
    assert!(parse_look(&bench.file()).snapshot);
    bench.click_on("reset resize.snapshot");
    assert_eq!(bench.own("resize.snapshot"), None);
    assert!(!bench.file().contains("snapshot"));
}

#[gpui::test]
fn transition_in_out_and_single_settings_with_zero_as_none(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-transition", PLAIN_LOOK, cx);
    bench.open_motion_advanced();
    bench.click_on("fold transition");
    bench.frames();

    // transition.time, transition.curve, transition.in.time, transition.out.time.
    bench.click_field("row transition.time");
    bench.keys("ctrl-a 0 . 6 enter");
    assert_eq!(bench.own("transition.time"), number(0.6));
    bench.click_menu("row transition.curve");
    bench.click_on("choice 5"); // ease-out
    bench.frames();
    assert_eq!(bench.own("transition.curve"), Some(Value::text("ease-out")));
    bench.click_low_field("row transition.in.time");
    bench.keys("ctrl-a 0 . 2 enter");
    assert_eq!(bench.own("transition.in.time"), number(0.2));
    bench.click_low_field("row transition.out.time");
    bench.keys("ctrl-a 0 . 8 enter");
    assert_eq!(bench.own("transition.out.time"), number(0.8));
    parse_look(&bench.file());

    // Custom… on transition.curve opens CurveEditor without a play button (transition has no Act).
    bench.click_menu("row transition.curve");
    bench.keys("end enter");
    bench.frames();
    assert_eq!(bench.with(|s| s.curve), Leaf::of("transition.curve"));
    bench.place("curve target");
    assert!(bench.cx.debug_bounds("play curve").is_none());
    bench.click_on("curve back");
    bench.frames();

    // Single settings: add opacity (index 8 in SETTINGS), set 0 -> writes "none", then 0.4, then remove.
    bench.click_on("single add");
    bench.click_on("choice 8");
    bench.frames();
    assert_eq!(bench.own("transition.opacity"), number(0.25));
    bench.place("single opacity");

    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 enter");
    assert_eq!(bench.own("transition.opacity"), Some(Value::text("none")));
    assert!(
        bench.file().contains("opacity = \"none\""),
        "{}",
        bench.file()
    );
    parse_look(&bench.file());

    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 . 4 enter");
    assert_eq!(bench.own("transition.opacity"), number(0.4));

    // Invalid number in single setting is refused and shown inline.
    let single_h = bench.place("single opacity").size.height;
    let good = bench.file();
    bench.click_on("single opacity field");
    bench.keys("ctrl-a 1 5 enter");
    assert_eq!(bench.file(), good);
    assert!(bench.place("single opacity").size.height > single_h);
    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 enter");
    assert_eq!(bench.own("transition.opacity"), Some(Value::text("none")));

    // Add radius (index 0) and remove opacity: radius stays while opacity disappears.
    bench.click_on("single add");
    bench.click_on("choice 0");
    bench.frames();
    assert_eq!(bench.own("transition.radius"), number(0.25));
    bench.click_on("single opacity remove");
    bench.frames();
    assert_eq!(bench.own("transition.opacity"), None);
    assert!(bench.cx.debug_bounds("single opacity").is_none());
    assert_eq!(bench.own("transition.radius"), number(0.25));

    // Resetting all transition settings returns the file cleanly to PLAIN_LOOK.
    bench.click_on("single radius remove");
    bench.click_on("reset transition.in.time");
    bench.click_on("reset transition.out.time");
    bench.click_on("reset transition.curve");
    bench.click_on("reset transition.time");
    assert_eq!(bench.file(), PLAIN_LOOK);
}

#[gpui::test]
fn hand_written_keys_without_controls_survive_edits_beside_them(cx: &mut TestAppContext) {
    let start = "\
# User notes
[look]
open = { style = \"zoom\", time = 0.3 } # keep comment
transition = { style = \"fade\", in = { style = \"fade\", curve = \"ease-out\", blur = 0.5 }, out = { style = \"none\", curve = \"linear\", shadow = \"none\" }, opacity = { time = 0.3, curve = \"ease-in\" } }
";
    let check_kept = |text: &str| {
        parse_look(text);
        assert!(text.contains("# User notes"), "{text}");
        assert!(text.contains("# keep comment"), "{text}");
        let doc: toml_edit::DocumentMut = text.parse().unwrap();
        let trans = &doc["look"]["transition"];
        assert_eq!(trans["in"]["style"].as_str(), Some("fade"), "{text}");
        assert_eq!(trans["in"]["curve"].as_str(), Some("ease-out"), "{text}");
        assert_eq!(trans["in"]["blur"].as_float(), Some(0.5), "{text}");
        assert_eq!(trans["out"]["style"].as_str(), Some("none"), "{text}");
        assert_eq!(trans["out"]["curve"].as_str(), Some("linear"), "{text}");
        assert_eq!(trans["out"]["shadow"].as_str(), Some("none"), "{text}");
        assert_eq!(
            trans["opacity"]["curve"].as_str(),
            Some("ease-in"),
            "{text}"
        );
    };

    let mut bench = Bench::new("motion-survive", start, cx);
    check_kept(&bench.file());
    bench.open_motion_advanced();
    bench.click_on("fold transition");
    bench.frames();

    // Edit and reset transition.time, transition.curve, transition.in.time, transition.out.time.
    bench.click_field("row transition.time");
    bench.keys("ctrl-a 0 . 7 enter");
    check_kept(&bench.file());
    bench.click_on("reset transition.time");
    check_kept(&bench.file());

    bench.click_menu("row transition.curve");
    bench.click_on("choice 7"); // overshoot
    bench.frames();
    check_kept(&bench.file());
    bench.click_menu("row transition.curve");
    bench.click_on("choice 0");
    bench.frames();
    check_kept(&bench.file());

    bench.click_low_field("row transition.in.time");
    bench.keys("ctrl-a 0 . 3 5 enter");
    check_kept(&bench.file());
    bench.click_on("reset transition.in.time");
    check_kept(&bench.file());

    bench.click_low_field("row transition.out.time");
    bench.keys("ctrl-a 0 . 1 5 enter");
    check_kept(&bench.file());
    bench.click_on("reset transition.out.time");
    check_kept(&bench.file());

    // Editing opacity's time (including to 0) keeps opacity.curve intact.
    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 . 6 enter");
    check_kept(&bench.file());
    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 enter");
    check_kept(&bench.file());
    let doc: toml_edit::DocumentMut = bench.file().parse().unwrap();
    assert_eq!(
        doc["look"]["transition"]["opacity"]["time"].as_integer(),
        Some(0)
    );

    // Adding, editing to "none", and removing another single setting beside opacity keeps everything.
    bench.click_on("single add");
    bench.click_on("choice 0"); // radius
    bench.frames();
    check_kept(&bench.file());
    bench.click_on("single radius field");
    bench.keys("ctrl-a 0 enter");
    check_kept(&bench.file());
    bench.click_on("single radius remove");
    bench.frames();
    check_kept(&bench.file());

    // Short form `in = "fade"` expands to `{ style = "fade", time = ... }` without losing style.
    drop(bench);
    let short_in = "[look]\ntransition = { in = \"fade\" }\n";
    let mut bench = Bench::new("motion-short-in", short_in, cx);
    bench.open_motion_advanced();
    bench.click_on("fold transition");
    bench.frames();
    bench.click_low_field("row transition.in.time");
    bench.keys("ctrl-a 0 . 4 enter");
    let text = bench.file();
    parse_look(&text);
    let doc: toml_edit::DocumentMut = text.parse().unwrap();
    assert_eq!(
        doc["look"]["transition"]["in"]["style"].as_str(),
        Some("fade"),
        "{text}"
    );
    assert_eq!(
        doc["look"]["transition"]["in"]["time"].as_float(),
        Some(0.4),
        "{text}"
    );
}

#[gpui::test]
fn motion_advanced_undo_reopens_folds_and_restores_replaced_time(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-adv-undo", PLAIN_LOOK, cx);
    bench.open_motion_advanced();

    // 1. Set open.time, then switch open.curve to Spring (removing open.time): undo brings open.time back.
    bench.click_on("fold open");
    bench.frames();
    bench.click_field("row open.time");
    bench.keys("ctrl-a 0 . 5 enter");
    let with_open_time = bench.file();
    bench.click_menu("row open.curve");
    bench.keys("end enter");
    bench.frames();
    bench.click_on("mode 1");
    bench.frames();
    assert_eq!(bench.own("open.time"), None);
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), with_open_time);
    assert_eq!(bench.own("open.time"), number(0.5));
    bench.click_on("fold open");
    bench.frames();

    // 2. Toggle resize.snapshot, add & zero transition.opacity, then close both folds and Advanced.
    bench.click_on("fold resize");
    bench.frames();
    bench.click_on("toggle resize.snapshot");
    assert_eq!(bench.own("resize.snapshot"), Some(Value::Bool(false)));
    bench.click_on("fold resize");
    bench.frames();

    bench.click_on("fold transition");
    bench.frames();
    bench.click_on("single add");
    bench.click_on("choice 8"); // opacity
    bench.frames();
    bench.click_on("single opacity field");
    bench.keys("ctrl-a 0 enter");
    assert_eq!(bench.own("transition.opacity"), Some(Value::text("none")));
    bench.click_on("fold transition");
    bench.frames();
    bench.change(|state, cx| {
        state.advanced = false;
        cx.notify();
    });
    bench.frames();
    assert!(bench.cx.debug_bounds("body transition").is_none());

    // Undo opens Advanced and the transition fold automatically.
    bench.keys("ctrl-z");
    bench.frames();
    assert!(bench.with(|s| s.advanced));
    bench.place("body transition");
    assert_eq!(bench.own("transition.opacity"), number(0.25));
    // Redo puts "none" back.
    bench.keys("ctrl-y");
    assert_eq!(bench.own("transition.opacity"), Some(Value::text("none")));

    // Undo back past opacity addition to resize.snapshot while closed: opens Advanced and resize fold.
    bench.keys("ctrl-z ctrl-z");
    bench.click_on("fold resize");
    bench.frames();
    bench.change(|state, cx| {
        state.advanced = false;
        cx.notify();
    });
    bench.frames();
    bench.keys("ctrl-z");
    bench.frames();
    assert!(bench.with(|s| s.advanced));
    bench.place("body resize");
    assert_eq!(bench.own("resize.snapshot"), None);
}

#[gpui::test]
fn motion_advanced_works_with_keys_only(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-adv-keys", PLAIN_LOOK, cx);
    // From list -> Add rule -> From a window -> More -> Tabs -> Motion.
    bench.keys("tab tab tab tab right right right");
    bench.frames();
    assert_eq!(bench.with(|s| s.page()), Page::Motion);
    // Time bar, Time field, Pace, Open, Close, Move, Resize, Transition, Advanced fold.
    bench.keys("tab tab tab tab tab tab tab tab tab");
    bench.press("space");
    bench.frames();
    assert!(bench.with(|s| s.advanced));

    // Back to the list, then wrap over close & gear to the last fold (transition).
    for _ in 0..16 {
        bench.keys("shift-tab");
    }
    bench.press("space");
    bench.frames();
    bench.place("body transition");

    // Inside transition: time bar/field (2), curve (1), in.time bar/field (2), out.time bar/field (2), add single (1).
    bench.keys("tab tab tab tab tab");
    bench.keys("0 . 2 enter");
    assert_eq!(bench.own("transition.in.time"), number(0.2));
    bench.keys("tab tab");
    bench.keys("0 . 6 enter");
    assert_eq!(bench.own("transition.out.time"), number(0.6));
    bench.keys("tab enter enter");
    bench.frames();
    assert_eq!(bench.own("transition.radius"), number(0.25));
    // Focus moved to the new radius field: type 0 to write "none", then Tab to remove it.
    bench.keys("0 enter");
    assert_eq!(bench.own("transition.radius"), Some(Value::text("none")));
    bench.keys("tab");
    bench.press("space");
    bench.frames();
    assert_eq!(bench.own("transition.radius"), None);

    // Focus returned to "Add one": 10 shift-tabs back to fold transition, close it, then step to fold resize.
    for _ in 0..10 {
        bench.keys("shift-tab");
    }
    bench.press("space");
    bench.frames();
    assert!(bench.cx.debug_bounds("body transition").is_none());

    bench.keys("shift-tab");
    bench.press("space");
    bench.frames();
    bench.place("body resize");
    // resize.time bar/field (2), resize.curve (1), resize.snapshot switch (1).
    bench.keys("tab tab tab tab");
    bench.press("space");
    assert_eq!(bench.own("resize.snapshot"), Some(Value::Bool(false)));
    // Close fold resize (5 shift-tabs: snapshot reset, curve, time field, time bar, fold resize).
    bench.keys("shift-tab shift-tab shift-tab shift-tab shift-tab");
    bench.press("space");
    bench.frames();
    assert!(bench.cx.debug_bounds("body resize").is_none());

    // Step over move and close folds to fold open and open it.
    bench.keys("shift-tab shift-tab shift-tab");
    bench.press("space");
    bench.frames();
    bench.place("body open");
    bench.keys("tab right right");
    bench.wait(900);
    assert_eq!(bench.own("open.time"), number(0.27));
    bench.keys("tab ctrl-a 0 . 5 enter");
    assert_eq!(bench.own("open.time"), number(0.5));
    bench.keys("tab enter down down down enter");
    bench.frames();
    assert_eq!(bench.own("open.curve"), Some(Value::text("ease")));
    bench.keys("enter home enter");
    bench.frames();
    assert_eq!(bench.own("open.curve"), None);
    // Open Custom… for open.curve with keys only and move the first handle.
    bench.keys("enter end enter");
    bench.frames();
    assert_eq!(bench.with(|s| s.curve), Leaf::of("open.curve"));
    bench.keys("right right");
    bench.wait(900);
    assert!(bench.own("open.curve").is_some());
    assert_eq!(bench.own("curve"), None);
}

#[gpui::test]
fn both_languages_and_narrow_large_text_work_for_motion_advanced(cx: &mut TestAppContext) {
    let words_to_check = [
        W::CurveFor,
        W::AllAnimations,
        W::SizeStart,
        W::SizeEnd,
        W::OffsetX,
        W::OffsetY,
        W::OpacityStart,
        W::OpacityEnd,
        W::Snapshot,
        W::TransitionIn,
        W::TransitionOut,
        W::SingleTimes,
        W::AddSingle,
        W::SingleTime,
        W::RemoveSingle,
    ];
    let start = "\
[look]
open = { curve = { stiffness = 800, damping = 0.7 } }
resize = { snapshot = false }
transition = { opacity = \"none\", blur_saturation = 0.4 }
";
    for locale in LocaleId::all() {
        let code = locale.code();
        let mut bench = Bench::new(&format!("motion-adv-lang-{code}"), start, cx);
        bench.cx.update(|_, cx| words::set_locale(locale, cx));
        for word in words_to_check {
            let text = bench.cx.update(|_, cx| words::t(word, cx));
            assert!(!text.is_empty(), "{code} {word:?}");
        }
        bench.open_motion_advanced();
        // Open from bottom to top so every fold stays inside the 2400 DIP test viewport when clicked.
        for fold in [
            "fold transition",
            "fold resize",
            "fold move",
            "fold close",
            "fold open",
        ] {
            bench.click_on(fold);
        }
        bench.click_menu("row open.curve");
        bench.keys("end enter");
        bench.frames();

        // Narrow (360 DIP) with 200% text scale: nothing overlaps vertically or clips past 360 DIP.
        bench.cx.update(|_, cx| {
            let system = System {
                dark: true,
                accents: [gpui::rgb(0x60cdff).into(); 3],
                text_scale: 2.,
                contrast: None,
            };
            theme::set(Theme::new(system), cx);
        });
        bench.cx.simulate_resize(size(px(360.), px(720.)));
        bench.frames();

        let stacked = |bench: &mut Bench, names: &[&'static str]| {
            for pair in names.windows(2) {
                let (a, b) = (bench.place(pair[0]), bench.place(pair[1]));
                assert!(
                    a.bottom() <= b.top() + px(0.5),
                    "{code} {} ({a:?}) overlaps {} ({b:?})",
                    pair[0],
                    pair[1]
                );
            }
        };
        stacked(
            &mut bench,
            &[
                "row open.time",
                "row open.curve",
                "row open.size",
                "row open.x",
                "row open.y",
                "row open.opacity",
            ],
        );
        stacked(
            &mut bench,
            &[
                "row close.time",
                "row close.curve",
                "row close.size",
                "row close.x",
                "row close.y",
                "row close.opacity",
            ],
        );
        stacked(&mut bench, &["row move.time", "row move.curve"]);
        stacked(
            &mut bench,
            &["row resize.time", "row resize.curve", "row resize.snapshot"],
        );
        stacked(
            &mut bench,
            &[
                "row transition.time",
                "row transition.curve",
                "row transition.in.time",
                "row transition.out.time",
                "single times",
            ],
        );
        stacked(
            &mut bench,
            &["single opacity", "single blur_saturation", "single add"],
        );
        for item in [
            "curve target",
            "toggle resize.snapshot",
            "single opacity remove",
            "single blur_saturation remove",
            "single add",
        ] {
            let bounds = bench.place(item);
            assert!(
                bounds.right() <= px(360.5),
                "{code} {item} overflows 360 wide: {bounds:?}"
            );
        }
    }
}

#[gpui::test]
fn numbers_of_a_style_do_not_say_that_they_follow_all_animations(cx: &mut TestAppContext) {
    let text = "[look]\nopen = 'slide'\nanimation = 0.4\n";
    let bench = Bench::new("motion-by-style", text, cx);
    let state = bench.state.clone();
    let mut from = |leaf| {
        let leaf = Leaf::of(leaf);
        bench.cx.update(|_, cx| {
            let state = state.read(cx);
            let from = crate::names::from(leaf, &state.shown(leaf), state, cx);
            from.unwrap().short.to_string()
        })
    };
    assert_eq!(from("open.y"), "Preset");
    assert_eq!(from("open.time"), "Follow global");
    assert_eq!(from("close.size"), "Default");
}

#[gpui::test]
fn bounce_keeps_its_start_and_end_handles_visible(cx: &mut TestAppContext) {
    let mut bench = Bench::new("motion-bounce-handles", "[look]\ncurve = \"bounce\"\n", cx);
    bench.open_curve();
    bench.place("After(0)");
    bench.place("Before(4)");
    bench.click_on("Point(2)");
    bench.place("After(0)");
    bench.place("Before(4)");
}

#[gpui::test]
fn removing_single_time_with_uncommitted_edit_does_not_resurrect_it(cx: &mut TestAppContext) {
    let text = "[look]\ntransition.opacity = 0.2\n";
    let mut bench = Bench::new("motion-single-remove-blur", text, cx);
    bench.open_motion_advanced();
    bench.click_on("fold transition");
    bench.frames();
    bench.click_on("single opacity field");
    bench.cx.simulate_input("0.5");
    let at = bench.place("single opacity remove").center();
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
    assert_eq!(bench.own("transition.opacity"), None);
}
