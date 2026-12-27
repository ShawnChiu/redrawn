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
    // From the list, reach the tabs with Tab, turn to Motion with arrows, then Tab to Pace.
    bench.keys("tab tab right right right");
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
        W::DampingHint,
        W::SpringTakes,
        W::CurveNotDrawn,
        W::CurveMixed,
    ];
    for (name, tongue) in [
        ("motion-lang-zh", Tongue::Chinese),
        ("motion-lang-en", Tongue::English),
    ] {
        let mut bench = Bench::new(name, EASE, cx);
        bench.cx.update(|_, cx| cx.set_global(tongue));
        for word in words_to_check {
            let text = bench.cx.update(|_, cx| words::t(word, cx));
            assert!(!text.is_empty(), "{tongue:?} {word:?}");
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
        assert!(
            stiff.bottom() <= damp.top(),
            "{tongue:?} {stiff:?} {damp:?}"
        );
    }
}
