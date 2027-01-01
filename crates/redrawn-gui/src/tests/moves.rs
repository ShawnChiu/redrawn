//! How things get to where they are. That of cards is in `cards`.
use super::*;

impl Bench<'_> {
    /// Where something is in the frames after this, one every so many ms.
    fn way_of(&mut self, what: &'static str, ms: u64, frames: usize) -> Vec<Point<Pixels>> {
        let mut path = vec![];
        for _ in 0..frames {
            self.frames();
            path.push(self.place(what).origin);
            self.wait(ms);
        }
        path
    }
}

#[gpui::test]
fn tabs_come_in_from_their_side(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-tabs", SAMPLE, cx);
    bench.click_on("tab 1");
    let blur = bench.place("blur control").origin;
    bench.click_on("tab 0");
    let (radius, head) = (bench.place("radius control").origin, bench.place("head"));
    bench.with_motion();
    for (tab, what, there, side) in [
        ("tab 1", "blur control", blur, 1.),
        ("tab 0", "radius control", radius, -1.),
    ] {
        bench.click_on(tab);
        let path = bench.way_of(what, 50, 8);
        let away: Vec<_> = path.iter().map(|at| (at.x - there.x) * side).collect();
        assert_eq!(away[0], px(200.), "{tab}");
        assert!(away.is_sorted_by(|a, b| a >= b), "{tab}: {away:?}");
        assert!(away[2] > px(0.) && away[2] < px(60.), "{tab}: {away:?}");
        assert!(path.iter().all(|at| at.y == there.y), "{tab}: {path:?}");
        assert_eq!(path[7], there, "{tab}");
        assert_eq!(bench.place("head"), head);
    }
}

#[gpui::test]
fn another_rule_comes_up_from_below(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-rules", SAMPLE, cx);
    bench.click_on("scope 1");
    let places = ["head", "radius control"].map(|what| bench.place(what).origin);
    bench.click_on("scope 0");
    bench.with_motion();
    bench.click_on("scope 1");
    bench.frames();
    for (what, there) in ["head", "radius control"].into_iter().zip(places) {
        let at = bench.place(what).origin;
        assert_eq!(at - there, point(px(0.), px(140.)), "{what}");
    }
    let path = bench.way_of("radius control", 50, 8);
    assert!(path.is_sorted_by(|a, b| a.y >= b.y), "{path:?}");
    assert_eq!(path[7], places[1]);
    // To the one that is there already.
    bench.click_on("scope 1");
    assert_eq!(bench.way_of("radius control", 0, 1), [places[1]]);
}

#[gpui::test]
fn what_is_gone_back_to_is_where_it_was(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-back", SAMPLE, cx);
    let there = bench.place("radius control").origin;
    bench.with_motion();
    bench.click_on("gear");
    let path = bench.way_of("language", 50, 8);
    assert_eq!(path[0].y - path[7].y, px(140.));
    bench.click_on("back");
    assert_eq!(bench.way_of("radius control", 50, 3), [there; 3]);
    // An undo is to be seen at once.
    bench.click_on("tab 1");
    bench.wait(400);
    bench.frames();
    bench.click_field("row blur");
    bench.keys("ctrl-a 9 enter");
    bench.click_on("tab 0");
    bench.wait(400);
    bench.keys("ctrl-z");
    let path = bench.way_of("blur control", 50, 3);
    assert_eq!(path, [path[2]; 3]);
}

#[gpui::test]
fn what_is_scrolled_to_on_its_way_in_is_in_sight_later(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-reveal", SAMPLE, cx);
    bench.cx.simulate_resize(size(px(360.), px(300.)));
    bench.frames();
    bench.click_on("scope");
    bench.frames();
    bench.with_motion();
    bench.click_on("add rule");
    bench.frames();
    // Only the keyboard scrolls.
    bench.keys("tab shift-tab");
    bench.frames();
    bench.wait(400);
    bench.frames();
    let (bar, it) = (bench.place("gear"), bench.place("exe control"));
    let is_seen = it.top() > bar.bottom() && it.bottom() < px(300.);
    assert!(is_seen, "{bar:?} {it:?}");
}

#[gpui::test]
fn the_bar_of_the_list_goes_to_what_is_chosen(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-bar", SAMPLE, cx);
    let bar = |bench: &mut Bench| {
        bench.frames();
        let item = bench.place("scope 0");
        bench.cx.update(|window, cx| {
            let scale = window.scale_factor();
            let accent = gpui::Background::from(theme::theme(cx).accent);
            let left = item.left().scale(scale);
            let quads = window.painted_quads();
            let mut its = quads.iter().filter(|quad| {
                let (at, is_narrow) = (quad.bounds.origin.x, quad.bounds.size.width.0 < 5. * scale);
                quad.background == accent && is_narrow && (at - left).0.abs() < 1.
            });
            let it = its.next().expect("no bar").bounds;
            // What is round is painted in several parts, each with the bounds of all of it.
            assert!(its.all(|quad| quad.bounds == it), "two bars");
            (px(it.top().0 / scale), px(it.bottom().0 / scale))
        })
    };
    let beside = |item: Bounds<Pixels>| (item.top() + px(14.), item.bottom() - px(14.));
    let (all, rule) = (bench.place("scope 0"), bench.place("scope 1"));
    assert_eq!(bar(&mut bench), beside(all));
    bench.with_motion();
    let ways = [("scope 1", all, rule, true), ("scope 0", rule, all, false)];
    for (item, from, to, goes_down) in ways {
        let ((top, bottom), ends) = (beside(from), beside(to));
        bench.click_on(item);
        assert_eq!(bar(&mut bench), (top, bottom), "{item}");
        // First it gets longer, and then it follows.
        bench.wait(200);
        let long = match goes_down {
            true => (top, ends.1),
            false => (ends.0, bottom),
        };
        assert_eq!(bar(&mut bench), long, "{item}");
        bench.wait(400);
        assert_eq!(bar(&mut bench), ends, "{item}");
    }
    // A rule takes it along.
    bench.click_on("scope 1");
    bench.wait(600);
    bench.frames();
    bench.keys("alt-up");
    assert_eq!(bench.with(|state| state.scope()), Scope::Rule(1));
    bench.frames();
    let now = bench.place("scope 2");
    assert_ne!(now, rule);
    assert_eq!(bar(&mut bench), beside(now));
    bench.click_on("scope 1");
    bench.wait(600);
    // An undo goes back to what it has changed, at once.
    bench.keys("ctrl-z");
    bench.frames();
    let now = match bench.with(|state| state.scope()) {
        Scope::Rule(0) => bench.place("scope 1"),
        _ => bench.place("scope 2"),
    };
    assert_eq!(bar(&mut bench), beside(now));
}

impl Bench<'_> {
    /// What is painted of what pops up, from top to bottom.
    fn sheet(&mut self) -> Option<(Pixels, Pixels)> {
        self.frames();
        self.cx.update(|window, _| {
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let is_it = |quad: &&gpui::Quad| {
                // Knobs of sliders are as round, but small.
                let is_wide = quad.bounds.size.width.0 > 60. * scale;
                let round = is_wide && quad.corner_radii.top_left.0 == 9. * scale;
                round && quad.border_widths.top.0 > 0.
            };
            let it = quads.iter().find(is_it)?.bounds;
            Some((px(it.top().0 / scale), px(it.bottom().0 / scale)))
        })
    }
}

#[gpui::test]
fn a_list_opens_around_what_is_chosen(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-list", "[look]\ncorner = \"bevel\"\n", cx);
    // Somewhere in the middle of it.
    let chosen = "choice 3";
    bench.click_menu("Corner");
    let (still, all) = (bench.place(chosen), bench.sheet().unwrap());
    bench.keys("escape");
    assert_eq!(bench.sheet(), None);
    bench.with_motion();
    bench.click_menu("Corner");
    let mut before = bench.sheet().unwrap();
    let high = all.1 - all.0;
    assert!(
        (before.1 - before.0 - high / 2.).abs() <= px(1.),
        "{before:?}"
    );
    for _ in 0..4 {
        assert!(before.0 <= still.top() && before.1 >= still.bottom());
        assert_eq!(bench.place(chosen), still);
        bench.wait(50);
        let now = bench.sheet().unwrap();
        assert!(now.0 <= before.0 && now.1 >= before.1, "{before:?} {now:?}");
        before = now;
    }
    bench.wait(50);
    assert_eq!(bench.sheet(), Some(all));
    // It closes to it as well, and is gone only then.
    bench.keys("escape");
    bench.wait(80);
    let now = bench.sheet().unwrap();
    assert!(now.1 - now.0 < high / 2., "{now:?}");
    bench.wait(90);
    assert_eq!(bench.sheet(), None);
    assert!(bench.cx.debug_bounds("list").is_none());
}

#[gpui::test]
fn a_menu_comes_out_of_its_button(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-menu", SAMPLE, cx);
    bench.click_on("scope 2");
    bench.click_on("More");
    let all = bench.sheet().unwrap();
    bench.keys("escape");
    bench.with_motion();
    bench.click_on("More");
    let first = bench.sheet().unwrap();
    assert_eq!(first.0, all.0);
    assert!(
        (first.1 - (all.0 + all.1) / 2.).abs() <= px(1.),
        "{first:?}"
    );
    // The last entry is the first one that is seen.
    let last = bench.place("choice 4");
    assert!(last.bottom() < first.1 && last.top() > first.0);
    bench.wait(250);
    assert_eq!(bench.sheet(), Some(all));
    // While it goes away, it does nothing any more.
    let (down, text) = (bench.place("choice 3").center(), bench.text());
    bench.keys("escape");
    bench.wait(40);
    assert_eq!(bench.sheet(), Some(all));
    bench.click(down);
    assert_eq!(bench.text(), text);
    bench.keys("escape");
    bench.wait(200);
    assert_eq!(bench.sheet(), None);
    // And it can be opened again before it is gone.
    bench.click_on("More");
    bench.wait(250);
    bench.keys("escape");
    bench.wait(40);
    bench.click_on("More");
    bench.wait(250);
    assert_eq!(bench.sheet(), Some(all));
    bench.click_on("choice 4");
    assert_eq!(bench.with(|state| state.model().rule_count()), 1);
}
