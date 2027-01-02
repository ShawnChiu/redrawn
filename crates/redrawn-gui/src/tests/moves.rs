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

/// What is painted below a button, if anything is.
fn ground(bench: &mut Bench, what: &'static str) -> Option<gpui::Hsla> {
    bench.frames();
    let at = bench.place(what);
    bench.cx.update(|window, _| {
        let at = at.scale(window.scale_factor());
        let quads = window.painted_quads();
        let is_it = |quad: &&gpui::Quad| quad.bounds == at && !quad.background.is_transparent();
        let it = quads.iter().rfind(is_it)?;
        it.background.as_solid()
    })
}

#[gpui::test]
fn a_button_gets_lighter_bit_by_bit(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-button", SAMPLE, cx);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let (gear, undo) = (bench.place("gear").center(), bench.place("undo").center());
    bench.click_on("scope 2");
    bench.click_on("tab 4");
    let still = ground(&mut bench, "cond as text").expect("it has a ground");
    bench.with_motion();
    // One that has no ground of its own gets one.
    assert_eq!(ground(&mut bench, "gear"), None);
    bench.cx.simulate_mouse_move(gear, None, none);
    bench.frames();
    bench.wait(40);
    let half = ground(&mut bench, "gear").unwrap();
    assert!(half.a > 0.3 && half.a < 0.7, "{half:?}");
    bench.wait(50);
    let over = ground(&mut bench, "gear").unwrap();
    assert_eq!(over.a, 1.);
    bench.cx.simulate_mouse_down(gear, left, none);
    bench.frames();
    bench.wait(90);
    let down = ground(&mut bench, "gear").unwrap();
    assert!(down.l < over.l, "{down:?} {over:?}");
    // And one that can not be pressed stays as it is.
    bench.cx.simulate_mouse_move(undo, left, none);
    bench.cx.simulate_mouse_up(undo, left, none);
    bench.frames();
    bench.wait(90);
    assert_eq!(ground(&mut bench, "gear"), None);
    assert_eq!(ground(&mut bench, "undo"), None);
    let reset = bench.place("cond as text").center();
    bench.cx.simulate_mouse_move(reset, None, none);
    bench.frames();
    bench.wait(90);
    let lit = ground(&mut bench, "cond as text").unwrap();
    assert!(lit.l > still.l, "{still:?} {lit:?}");
}

#[gpui::test]
fn a_button_that_was_off_for_a_while_forgets_the_mouse(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-off", SAMPLE, cx);
    bench.click_field("Radius");
    bench.keys("ctrl-a 9 enter");
    // There is nothing more to undo, and so it is off below the mouse.
    bench.click_on("undo");
    assert_eq!(ground(&mut bench, "undo"), None);
    let away = bench.place("head").center();
    let none = Modifiers::default();
    bench.cx.simulate_mouse_move(away, None, none);
    bench.frames();
    bench.change(|state, cx| state.redo(cx));
    assert_eq!(ground(&mut bench, "undo"), None);
    let undo = bench.place("undo").center();
    bench.cx.simulate_mouse_move(undo, None, none);
    assert!(ground(&mut bench, "undo").is_some());
}

#[gpui::test]
fn a_tooltip_fades_in(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-tip", SAMPLE, cx);
    bench.with_motion();
    let gear = bench.place("gear").center();
    bench
        .cx
        .simulate_mouse_move(gear, None, Modifiers::default());
    bench.frames();
    // Until it is there.
    bench.wait(500);
    let mut seen = vec![];
    for _ in 0..5 {
        bench.frames();
        let tip = bench.place("tip");
        seen.push(bench.cx.update(|window, cx| {
            let tip = tip.scale(window.scale_factor());
            let flyout = theme::theme(cx).flyout;
            let quads = window.painted_quads();
            let is_it = |quad: &&gpui::Quad| {
                let away = quad.bounds.center() - tip.center();
                let is_there = away.x.0.abs() < 2. && away.y.0.abs() < 2.;
                is_there && !quad.background.is_transparent()
            };
            let ground = quads.iter().rfind(is_it);
            let ground = ground.and_then(|quad| quad.background.as_solid());
            ground.map_or(0., |it| it.a / flyout.a)
        }));
        bench.wait(50);
    }
    assert!(seen.is_sorted() && seen[0] < 0.1, "{seen:?}");
    assert!(seen[2] > 0.5 && seen[2] < 0.7, "{seen:?}");
    assert_eq!(seen[4], 1.);
}

#[gpui::test]
fn what_popped_up_goes_away_when_its_button_is_pressed_again(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-again", SAMPLE, cx);
    bench.connected(vec![condition::win(1, "a.exe", "A", true, false)]);
    let mut wrong = vec![];
    let mut again = |bench: &mut Bench, button: &'static str, popped: &'static str| {
        for has_motion in [false, true] {
            bench.cx.update(|_, cx| cx.set_reduce_motion(!has_motion));
            let at = bench.place(button).center();
            for turn in 0..4 {
                bench.click(at);
                bench.wait(400);
                bench.frames();
                let is_there = bench.cx.debug_bounds(popped).is_some();
                if is_there != (turn % 2 == 0) {
                    wrong.push((button, has_motion, turn));
                }
            }
            bench.keys("escape");
            bench.wait(400);
            bench.frames();
        }
    };
    again(&mut bench, "More", "list");
    bench.click_on("scope 2");
    again(&mut bench, "More", "list");
    again(&mut bench, "more 2", "list");
    bench.click_on("tab 4");
    again(&mut bench, "Down", "list");
    bench.click_on("scope 0");
    bench.click_on("tab 0");
    bench.unfold();
    bench.frames();
    bench.wait(400);
    bench.frames();
    again(&mut bench, "well 0", "picker");
    bench.cx.simulate_resize(size(px(479.), px(720.)));
    bench.frames();
    again(&mut bench, "scope", "scope 1");
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[gpui::test]
fn the_press_that_closes_a_menu_does_nothing_else(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-lid", SAMPLE, cx);
    bench.click_on("scope 2");
    let (scope, page) = bench.with(|state| (state.scope(), state.page()));
    let tab = bench.place("tab 1").center();
    for button in ["More", "more 2"] {
        for other in ["tab 1", "scope 0"] {
            bench.click_on(button);
            bench.click_on(other);
            bench.frames();
            assert!(bench.cx.debug_bounds("list").is_none());
            let now = bench.with(|state| (state.scope(), state.page()));
            assert_eq!(now, (scope, page), "{button} {other}");
        }
    }
    // The next one counts again.
    bench.click(tab);
    assert_ne!(bench.with(|state| state.page()), page);
}

#[gpui::test]
fn a_menu_lights_only_what_the_mouse_or_a_key_is_on(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-lit", SAMPLE, cx);
    let all = ["choice 0", "choice 1", "choice 2", "choice 3", "choice 4"];
    let lit = |bench: &mut Bench| -> Vec<usize> {
        let is_lit = |i: &usize| ground(bench, all[*i]).is_some();
        (0..all.len()).filter(is_lit).collect()
    };
    bench.click_on("scope 2");
    bench.click_on("More");
    assert!(lit(&mut bench).is_empty());
    let (first, last) = (bench.place(all[1]), bench.place(all[4]));
    assert_eq!(first.size.height, px(28.));
    let none = Modifiers::default();
    bench.cx.simulate_mouse_move(last.center(), None, none);
    assert_eq!(lit(&mut bench), [4]);
    bench.keys("home");
    assert_eq!(lit(&mut bench), [0]);
    bench.keys("down");
    assert_eq!(lit(&mut bench), [1]);
}

#[gpui::test]
fn no_tooltip_covers_the_menu_of_its_button(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-menu-tip", SAMPLE, cx);
    bench.click_on("scope 2");
    for button in ["More", "more 2"] {
        let at = bench.place(button).center();
        for is_open in [false, true] {
            bench.cx.simulate_mouse_move(at, None, Modifiers::default());
            if is_open {
                bench.click(at);
            }
            bench.frames();
            bench.wait(1000);
            bench.frames();
            let has_tip = bench.cx.debug_bounds("tip").is_some();
            assert_eq!(has_tip, !is_open, "{button}");
        }
        bench.keys("escape");
        bench.frames();
    }
}

#[gpui::test]
fn what_is_chosen_stays_where_it_is_at_any_scale(cx: &mut TestAppContext) {
    let mut bench = Bench::new("moves-scale", "", cx);
    let all = ["round", "squircle", "square", "bevel"];
    for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
        bench.cx.update(|window, _| window.set_scale_factor(scale));
        for name in all {
            let corner = Value::text(name);
            let _ =
                bench.change(|state, cx| state.set(Leaf::of("corner"), corner, Gesture::Once, cx));
            bench.frames();
            let button = bench.control("Corner");
            bench.click_menu("Corner");
            bench.frames();
            let i = all.iter().position(|it| *it == name).unwrap();
            let entry = bench.place(["choice 0", "choice 1", "choice 2", "choice 3"][i]);
            let away = (entry.center().y - button.center().y).abs() * scale;
            // Half units are not always whole pixels at the other scales, and then it may be one beside it.
            let most = match [1., 1.25, 1.5, 2.].contains(&scale) {
                true => px(0.1),
                false => px(1.1),
            };
            assert!(away < most, "{away:?} at {scale}, {name}");
            bench.keys("escape");
            bench.frames();
        }
    }
}
