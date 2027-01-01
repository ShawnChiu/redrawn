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
