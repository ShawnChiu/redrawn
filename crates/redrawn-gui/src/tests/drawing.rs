//! Lines that are drawn by hand.
use super::*;
use crate::line::{Kind, Line};
use gpui::{ClipboardItem, ExternalPaths, FileDropEvent};

const CORNER: &str = "[look]\ncorner = \"round\"\nradius = 20\n";

impl Bench<'_> {
    /// The editor of the corner, which has the focus then.
    fn draw(&mut self) {
        self.change(|state, cx| {
            state.reach.outside = true;
            state.open_advanced(Leaf::of("corner"), cx);
        });
        self.frames();
    }

    /// The middle of the picture of a line, so far to the right and down.
    fn spot(&mut self, x: f32, y: f32) -> Point<Pixels> {
        let all = self.place("picture");
        let part = |v: f32| 0.1 + v * 0.8;
        all.origin + point(all.size.width * part(x), all.size.height * part(y))
    }

    fn pull(&mut self, from: [f32; 2], to: [f32; 2]) {
        let [from, to] = [from, to].map(|[x, y]| self.spot(x, y));
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        for step in 1..=5 {
            let at = from + (to - from) * (step as f32 / 5.);
            self.cx.simulate_mouse_move(at, left, none);
        }
    }

    fn let_go(&mut self) {
        let at = self.cx.update(|window, _| window.mouse_position());
        let none = Modifiers::default();
        self.cx.simulate_mouse_up(at, MouseButton::Left, none);
        self.cx.run_until_parked();
    }

    fn path(&mut self) -> String {
        match self.own("corner") {
            Some(Value::Text(text)) => text,
            other => panic!("{other:?}"),
        }
    }

    fn line(&mut self) -> Line {
        let own = self.own("corner").unwrap();
        Line::read(Kind::Corner, &own).unwrap()
    }

    /// Reading a picture has a thread of its own.
    fn read(&mut self) {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }

    fn paste(&mut self, text: &str) {
        let item = ClipboardItem::new_string(text.into());
        self.cx.write_to_clipboard(item);
        self.click_on("paste svg");
        self.read();
    }

    fn drop_file(&mut self, file: PathBuf) {
        let position = self.spot(0.5, 0.5);
        let paths = ExternalPaths([file].into_iter().collect());
        self.cx
            .simulate_event(FileDropEvent::Entered { position, paths });
        self.cx.simulate_event(FileDropEvent::Pending { position });
        self.frames();
        self.cx.simulate_event(FileDropEvent::Submit { position });
        self.read();
    }
}

fn near(found: [f64; 2], wanted: [f64; 2]) -> bool {
    (found[0] - wanted[0]).hypot(found[1] - wanted[1]) < 0.02
}

#[gpui::test]
fn a_corner_is_dragged(cx: &mut TestAppContext) {
    let mut bench = Bench::new("dragged", CORNER, cx);
    bench.draw();
    // Nothing is written before something is changed.
    assert_eq!(bench.file(), CORNER);
    let before = bench.previews();
    bench.pull([0., 0.448], [0.3, 0.7]);
    assert!(near(bench.line().points[0].after, [0.3, 0.7]));
    // The other half does the same, and the desktop has seen all of it.
    assert!(near(bench.line().points[1].before, [0.7, 0.3]));
    assert!(bench.previews() > before + 3);
    assert_eq!(bench.file(), CORNER);
    bench.let_go();
    let path = bench.path();
    assert_eq!(bench.file(), CORNER.replace("round", &path));
    // One step.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), CORNER);
    bench.keys("ctrl-y");
    assert_eq!(bench.path(), path);
    // From where it is now, also outside of the picture.
    bench.pull([0.3, 0.7], [-3., 0.2]);
    bench.let_go();
    assert!(near(bench.line().points[0].after, [0., 0.2]));
}

#[gpui::test]
fn a_line_never_crosses_itself(cx: &mut TestAppContext) {
    let mut bench = Bench::new("crosses", CORNER, cx);
    bench.draw();
    bench.click_on("symmetrical");
    bench.pull([0., 0.448], [1., 0.]);
    bench.pull([0.448, 0.], [0., 1.]);
    bench.let_go();
    // It stays at the last good place, and what the file says is right.
    assert!(bench.line().is_good());
    bench.wait(1000);
    assert!(bench.with(|state| state.model().broken().is_none()));
}

#[gpui::test]
fn points_come_with_a_click_and_go_with_a_key(cx: &mut TestAppContext) {
    let mut bench = Bench::new("points", CORNER, cx);
    bench.draw();
    // On the line, in the middle: one that both halves have.
    let on_line = bench.spot(0.293, 0.293);
    bench.click(on_line);
    let line = bench.line();
    assert_eq!(line.points.len(), 3);
    assert!(near(line.points[1].at, [0.293, 0.293]));
    // It is chosen, so that the keys and the buttons are for it.
    bench.keys("right right shift-down");
    let at = bench.line().points[1].at;
    assert!(near(at, [0.353, 0.353]), "{at:?}");
    bench.press("space");
    assert!(!bench.line().points[1].is_smooth);
    bench.click_on("smooth");
    assert!(bench.line().points[1].is_smooth);
    bench.click_on("Point(1)");
    bench.keys("delete");
    assert_eq!(bench.line().points.len(), 2);
    // Beside the line there is nothing to add to.
    let beside = bench.spot(0.8, 0.8);
    bench.click(beside);
    assert_eq!(bench.line().points.len(), 2);
    bench.click_on("add point");
    assert_eq!(bench.line().points.len(), 3);
    bench.click_on("remove point");
    assert_eq!(bench.line().points.len(), 2);
}

#[gpui::test]
fn all_dots_are_reached_and_moved_with_keys(cx: &mut TestAppContext) {
    let mut bench = Bench::new("dots", CORNER, cx);
    bench.draw();
    // The first handle has the focus.
    bench.keys("right right right");
    assert!(near(bench.line().points[0].after, [0.03, 0.448]));
    bench.wait(900);
    bench.keys("tab down");
    assert!(near(bench.line().points[1].before, [0.448, 0.04]));
    assert!(near(bench.line().points[0].after, [0.04, 0.448]));
    bench.keys("ctrl-z");
    assert!(near(bench.line().points[0].after, [0.03, 0.448]));
    // Then come the buttons.
    bench.keys("tab");
    bench.press("enter");
    assert_eq!(bench.line().points.len(), 3);
    bench.keys("tab tab");
    bench.press("space");
    let has_ends = |bench: &mut Bench| bench.cx.debug_bounds("Point(0)").is_some();
    assert!(!has_ends(&mut bench));
}

#[gpui::test]
fn both_sides_are_the_same_or_not(cx: &mut TestAppContext) {
    let mut bench = Bench::new("sides", CORNER, cx);
    bench.draw();
    bench.click_on("symmetrical");
    // Nothing has changed yet, but now the ends can be moved, too.
    assert_eq!(bench.file(), CORNER);
    bench.pull([0., 1.], [0.2, 0.5]);
    bench.let_go();
    let line = bench.line();
    assert!(near(line.points[0].at, [0., 0.5]));
    assert_eq!(line.points[1].at, [1., 0.]);
    // The longest is as far as redrawn makes it, so that the picture is what windows look like.
    bench.pull([1., 0.], [0.5, 0.]);
    bench.let_go();
    let ends = [0, 1].map(|i| bench.line().points[i].at);
    assert!(near(ends[0], [0., 1.]) && near(ends[1], [1., 0.]));
    bench.pull([0., 0.4], [0.5, 0.4]);
    bench.let_go();
    assert!(!bench.line().is_symmetrical());
    bench.click_on("symmetrical");
    assert!(bench.line().is_symmetrical());
}

#[gpui::test]
fn one_of_four_corners_is_drawn(cx: &mut TestAppContext) {
    let text = "[look]\ncorner = [\"round\", 3, \"bevel\", \"notch\"]\n";
    let mut bench = Bench::new("one", text, cx);
    bench.draw();
    bench.change(|state, cx| {
        state.corner = 2;
        cx.notify();
    });
    bench.click_on("picture");
    bench.keys("up");
    let Some(Value::List(all)) = bench.own("corner") else {
        panic!()
    };
    let others = [
        Value::text("round"),
        Value::Number(3.),
        Value::text("notch"),
    ];
    assert_eq!([&all[0], &all[1], &all[3]], others.each_ref());
    assert!(matches!(&all[2], Value::Text(path) if path.starts_with('M')));
}

#[gpui::test]
fn the_editor_follows_what_is_shown(cx: &mut TestAppContext) {
    let text = format!("{CORNER}\n[[rule]]\nmatch = {{ focused = false }}\ncorner = \"bevel\"\n");
    let mut bench = Bench::new("follows", &text, cx);
    bench.draw();
    bench.pull([0., 0.448], [0.3, 0.7]);
    bench.let_go();
    bench.click_on("scope 1");
    // The straight line of that rule, whose handles lie on it.
    bench.pull([1. / 3., 2. / 3.], [0.5, 0.7]);
    bench.let_go();
    let line = bench.line();
    assert!(near(line.points[0].after, [0.5, 0.7]), "{line:?}");
    // From elsewhere.
    let changed = bench
        .file()
        .replace("[look]\ncorner", "[look]\n# was corner");
    fs::write(bench.folder.join("config.toml"), changed).unwrap();
    bench.wait(600);
    bench.click_on("scope 0");
    assert_eq!(bench.own("corner"), None);
    bench.click_on("symmetrical");
    assert_eq!(bench.own("corner"), None);
}

#[gpui::test]
fn svg_tools_and_path_are_in_one_fold_and_drop_always_works(cx: &mut TestAppContext) {
    let mut bench = Bench::new("svg-fold", CORNER, cx);
    bench.draw();
    let fold = bench.place("svg");
    let mirror = bench.place("symmetrical");
    assert!(fold.top() >= mirror.bottom(), "{fold:?} {mirror:?}");
    for hidden in ["open svg", "paste svg", "save svg", "path"] {
        assert!(bench.cx.debug_bounds(hidden).is_none(), "{hidden}");
    }
    // Dropping on the picture works even while the SVG fold is closed.
    let svg = |inside: &str| {
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'>{inside}</svg>")
    };
    let one = bench.folder.join("one.svg");
    fs::write(&one, svg("<path stroke='red' d='M0,9 L3,3 L9,0'/>")).unwrap();
    bench.drop_file(one);
    assert_eq!(bench.path(), "M0,1 L0.333,0.333 L1,0");
    // A multi-line drop shows the choices even while closed.
    let two = bench.folder.join("two.svg");
    let both = "<path stroke='red' d='M0,9 L1,1 9,0'/><path stroke='red' d='M0,9 L5,5 9,0'/>";
    fs::write(&two, svg(both)).unwrap();
    bench.drop_file(two);
    bench.click_on("line 1");
    assert_eq!(bench.path(), "M0,1 L0.556,0.556 L1,0");
    // Opening the fold shows the three SVG buttons and the path field together.
    bench.click_on("svg");
    for shown in ["open svg", "paste svg", "save svg", "path"] {
        bench.place(shown);
    }
    bench.click_on("svg");
    for hidden in ["open svg", "paste svg", "save svg", "path"] {
        assert!(bench.cx.debug_bounds(hidden).is_none(), "{hidden}");
    }
}

#[gpui::test]
fn pictures_are_pasted_opened_and_dropped(cx: &mut TestAppContext) {
    let mut bench = Bench::new("pictures", CORNER, cx);
    bench.draw();
    bench.click_on("svg");
    let svg = |inside: &str| {
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'>{inside}</svg>")
    };
    let one = svg("<path stroke='red' d='M0,9 L3,3 L9,0'/>");
    bench.paste(&one);
    let first = "M0,1 L0.333,0.333 L1,0";
    assert_eq!(bench.path(), first);
    // One of several.
    let two = "<path stroke='red' d='M0,9 L1,1 9,0'/><path stroke='red' d='M0,9 L5,5 9,0'/>";
    bench.paste(&svg(two));
    assert_eq!(bench.path(), first);
    bench.click_on("line 1");
    assert_eq!(bench.path(), "M0,1 L0.556,0.556 L1,0");
    bench.click_on("line 0");
    let chosen = bench.path();
    assert_eq!(chosen, "M0,1 L0.111,0.111 L1,0");
    // What is of no use changes nothing.
    let height = bench.place("OwnCorner").size.height;
    bench.paste(&svg("<circle r='3'/>"));
    assert_eq!(bench.path(), chosen);
    assert!(bench.cx.debug_bounds("line 0").is_none());
    assert!(bench.place("OwnCorner").size.height < height);
    // Out of a file.
    let file = bench.folder.join("mine.svg");
    fs::write(&file, &one).unwrap();
    bench.click_on("open svg");
    let its = file.clone();
    let choose = move |_: &gpui::PathPromptOptions| Some(vec![its]);
    bench.cx.simulate_path_prompt_response(choose);
    bench.read();
    assert_eq!(bench.path(), first);
    bench.keys("ctrl-z");
    assert_eq!(bench.path(), chosen);
    bench.drop_file(file);
    assert_eq!(bench.path(), first);
}

#[gpui::test]
fn a_drawing_is_saved_as_a_picture(cx: &mut TestAppContext) {
    let mut bench = Bench::new("saved", CORNER, cx);
    bench.draw();
    bench.click_on("svg");
    bench.click_on("save svg");
    let to = bench.folder.join("corner.svg");
    let its = to.clone();
    bench.cx.simulate_new_path_selection(move |_| Some(its));
    bench.cx.run_until_parked();
    let text = fs::read_to_string(&to).unwrap();
    assert!(text.contains("M0,100 C0,44.77 44.77,0 100,0"), "{text}");
    bench.paste(&text);
    assert_eq!(bench.path(), "M0,1 C0,0.448 0.448,0 1,0");
}

/// Without a desktop of its own, a test is not to be in anybody's way.
#[gpui::test]
fn a_cloaked_panel_asks_for_nothing(cx: &mut TestAppContext) {
    let mut bench = Bench::new("nothing", CORNER, cx);
    bench.draw();
    bench.click_on("svg");
    bench.change(|state, _| state.reach.outside = false);
    bench.click_on("open svg");
    assert!(!bench.cx.did_prompt_for_paths());
    bench.click_on("save svg");
    assert!(!bench.cx.did_prompt_for_new_path());
    bench.paste("M0,1 L1,0");
    assert_eq!(bench.file(), CORNER);
}

#[gpui::test]
fn custom_scrolls_the_title_and_picture_into_sight(cx: &mut TestAppContext) {
    let mut bench = Bench::new("custom-scroll", CORNER, cx);
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    bench.frames();
    let seen = |bench: &mut Bench| {
        bench.frames();
        let scroll = bench.place("scroll");
        let row = bench.place("OwnCorner");
        let picture = bench.place("picture");
        assert!(row.top() >= scroll.top(), "{row:?} {scroll:?}");
        assert!(
            picture.top() >= scroll.top() && picture.bottom() <= scroll.bottom(),
            "{picture:?} {scroll:?}"
        );
    };
    // Clicked with the mouse in the Corner menu.
    bench.click_menu("Corner");
    bench.click_on("choice 6");
    seen(&mut bench);
    // Scrolled below it, then asked for again.
    let scroll_by = |bench: &mut Bench, dy: f32| {
        let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(dy)));
        bench.cx.simulate_event(gpui::ScrollEvent {
            position: point(px(360.), px(400.)),
            delta,
            ..Default::default()
        });
        bench.frames();
    };
    scroll_by(&mut bench, -400.);
    assert!(bench.place("OwnCorner").top() < bench.place("scroll").top());
    bench.change(|state, cx| state.open_advanced(Leaf::of("corner"), cx));
    seen(&mut bench);
    // From the top again, chosen with keys.
    bench.change(|state, cx| {
        state.advanced = false;
        cx.notify();
    });
    scroll_by(&mut bench, 1000.);
    bench.click_menu("Corner");
    bench.keys("end enter");
    seen(&mut bench);
}

#[gpui::test]
fn what_is_drawn_can_be_opened_from_where_it_is_shown(cx: &mut TestAppContext) {
    let text = "[look]\ncorner = \"M0,1 C0,0.3 0.3,0 1,0\"\ncurve = [0.3, 0.0, 0.0, 1.0]\n";
    let mut bench = Bench::new("edit-drawn", text, cx);
    bench.frames();
    let opens = |bench: &mut Bench, link: &'static str| {
        assert!(!bench.with(|state| state.advanced));
        bench.click_on(link);
        bench.frames();
        assert!(bench.with(|state| state.advanced));
        let (scroll, picture) = (bench.place("scroll"), bench.place("picture"));
        assert!(
            picture.top() >= scroll.top() && picture.top() < scroll.bottom(),
            "{picture:?} {scroll:?}"
        );
    };
    opens(&mut bench, "EditCorner");
    bench.change(|state, cx| {
        state.advanced = false;
        cx.notify();
    });
    bench.click_on("tab 3");
    bench.frames();
    opens(&mut bench, "EditCurve");
    assert_eq!(bench.file(), text);
    // Those with a name have nothing to open.
    drop(bench);
    let mut bench = Bench::new("edit-named", CORNER, cx);
    bench.frames();
    assert!(bench.cx.debug_bounds("EditCorner").is_none());
    bench.click_on("tab 3");
    bench.frames();
    assert!(bench.cx.debug_bounds("EditCurve").is_none());
}

#[gpui::test]
fn losing_activation_mid_drag_finishes_a_drawing_drag(cx: &mut TestAppContext) {
    let mut bench = Bench::new("draw-deactivate", CORNER, cx);
    bench.draw();
    bench.pull([0., 0.448], [0.3, 0.7]);
    assert_eq!(bench.file(), CORNER);
    bench.cx.deactivate_window();
    assert_ne!(bench.file(), CORNER);
    assert_eq!(bench.file(), CORNER.replace("round", &bench.path()));
}

#[gpui::test]
fn deleting_a_point_during_a_drag_does_not_panic(cx: &mut TestAppContext) {
    // A symmetrical 4-point corner: deleting Point(2) removes both Point(2) and Point(1).
    let mut line = Line::read(Kind::Corner, &Value::text("round")).unwrap();
    line.add(0, 0.3, true).unwrap();
    assert_eq!(line.points.len(), 4);
    assert!(line.is_symmetrical());
    let Value::Text(svg) = line.value() else {
        panic!("expected svg");
    };
    let four = format!("[look]\ncorner = {svg:?}\n");
    let mut bench = Bench::new("draw-delete-mid-drag", &four, cx);
    bench.draw();
    let start = bench.place("Point(2)").center();
    let (left, none) = (MouseButton::Left, Modifiers::default());
    bench.cx.simulate_mouse_down(start, left, none);
    bench.keys("delete");
    bench
        .cx
        .simulate_mouse_move(start + point(px(10.), px(10.)), left, none);
    bench.let_go();
    assert_eq!(bench.line().points.len(), 2);
}
