//! Cards that open for more settings.
use super::*;

const SHADOW: &str = "[look]\nshadow = true\nshadow_size = 20\nradius = 12\n";

impl Bench<'_> {
    fn height_of(&mut self, what: &'static str) -> Pixels {
        self.place(what).size.height
    }
}

#[gpui::test]
fn a_card_opens_from_anywhere_but_its_controls(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cards-open", SHADOW, cx);
    bench.click_on("toggle shadow");
    assert_eq!(bench.own("shadow"), Some(Value::Bool(false)));
    bench.click_on("reset shadow");
    assert_eq!(bench.own("shadow"), None);
    bench.click_field("Radius");
    let rail = bench.rail("Radius", 0.5);
    bench.click(rail);
    bench.click_menu("Corner");
    bench.keys("escape");
    assert!(bench.with(|state| state.unfolded.is_empty()));
    // The arrow, the name and the edge below it.
    let (row, head) = (bench.place("Shadow"), bench.place("head shadow"));
    let arrow = bench.place("fold shadow").center();
    let name = point(row.left() + px(10.), row.center().y);
    let edge = point(head.left() + px(4.), head.bottom() - px(4.));
    for at in [arrow, name, edge] {
        bench.click(at);
        assert!(bench.is_open("shadow"), "{at:?}");
        bench.place("body shadow");
        bench.click(at);
        assert!(!bench.is_open("shadow"), "{at:?}");
        assert!(bench.cx.debug_bounds("body shadow").is_none());
    }
    // The settings in it do not close it.
    bench.click_on("fold shadow");
    bench.click_field("ShadowY");
    bench.click_on("body shadow");
    assert!(bench.is_open("shadow"));
}

#[gpui::test]
fn all_of_the_upper_part_changes_under_the_mouse(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cards-hover", SHADOW, cx);
    let hover = bench.cx.update(|_, cx| {
        let theme = theme::theme(cx);
        gpui::Background::from(theme.ground.blend(theme.fill_hover))
    });
    for mouse in ["head shadow", "fold shadow", "toggle shadow"] {
        assert_eq!(bench.behind("head shadow", mouse), hover, "{mouse}");
    }
    // But not with what is in it.
    bench.click_on("fold shadow");
    assert_ne!(bench.behind("card shadow", "body shadow"), hover);
}

#[gpui::test]
fn a_card_slides_open_and_closed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cards-move", SHADOW, cx);
    let closed = bench.height_of("card shadow");
    bench.unfold();
    let open = bench.height_of("card shadow");
    bench.fold();
    bench.with_motion();
    for (time, from, to) in [(333, closed, open), (167, open, closed)] {
        bench.click_on("fold shadow");
        let mut before = from;
        // Not the last one, as the sizes are rounded.
        for step in 1..5 {
            bench.wait(time / 6);
            bench.frames();
            let card = bench.place("card shadow");
            let is_on = match from < to {
                true => card.size.height > before && card.size.height < to,
                false => card.size.height < before && card.size.height > to,
            };
            assert!(is_on, "{from:?} to {to:?}, {step}: {before:?} {card:?}");
            // It comes down from behind the upper part.
            let body = bench.place("body shadow");
            let away = body.bottom() + px(1.) - card.bottom();
            assert!(away.abs() <= px(1.), "{body:?} {card:?}");
            before = card.size.height;
        }
        bench.wait(time);
        bench.frames();
        assert_eq!(bench.height_of("card shadow"), to);
    }
    assert!(bench.cx.debug_bounds("body shadow").is_none());
}

/// While it moves, only all of it together is somewhere else, so that nothing jumps when it is there.
#[gpui::test]
fn what_is_in_a_card_keeps_its_place_in_it_while_it_moves(cx: &mut TestAppContext) {
    let cards: [(_, _, _, &[&str]); 4] = [
        (
            "tab 0",
            "fold shadow",
            "body shadow",
            &[
                "row shadow_size",
                "shadow_opacity control",
                "shadow_size control",
                "shadow_y control",
            ],
        ),
        (
            "tab 0",
            "fold border",
            "body border",
            &["row border_color", "border_color control", "well 0"],
        ),
        (
            "tab 2",
            "fold tint",
            "body tint",
            &["tint preview", "tint red", "tint blue"],
        ),
        (
            "tab 3",
            "fold open",
            "body open",
            &["row open.curve", "open.curve control", "open.size control"],
        ),
    ];
    let mut bench = Bench::new("cards-places", SHADOW, cx);
    for width in [720., 540., 360.] {
        bench.cx.simulate_resize(size(px(width), px(2400.)));
        for (tab, fold, body, parts) in cards {
            bench.click_on(tab);
            bench.frames();
            let places = |bench: &mut Bench| -> Vec<Bounds<Pixels>> {
                let all = bench.place(body);
                let inside = parts.iter().map(|part| {
                    let part = bench.place(part);
                    Bounds::new(part.origin - all.origin, part.size)
                });
                let own = Bounds::new(point(all.left(), px(0.)), all.size);
                inside.chain([own]).collect()
            };
            bench.cx.update(|_, cx| cx.set_reduce_motion(true));
            bench.click_on(fold);
            bench.frames();
            let still = places(&mut bench);
            bench.click_on(fold);
            bench.with_motion();
            // Open and closed again.
            for _ in 0..2 {
                bench.click_on(fold);
                for _ in 0..4 {
                    bench.wait(30);
                    bench.frames();
                    let moving = places(&mut bench);
                    for (i, (moving, still)) in moving.iter().zip(&still).enumerate() {
                        let part = parts.get(i).unwrap_or(&body);
                        let is_there = (moving.origin - still.origin).magnitude() <= 1.5
                            && (moving.size.width - still.size.width).abs() <= px(1.)
                            && (moving.size.height - still.size.height).abs() <= px(1.);
                        assert!(is_there, "{width} {part}: {moving:?}, later {still:?}");
                    }
                }
                bench.wait(400);
                bench.frames();
            }
        }
    }
}

#[gpui::test]
fn what_an_undo_changed_is_there_at_once(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cards-undo", SHADOW, cx);
    bench.unfold();
    let open = bench.height_of("card shadow");
    bench.click_field("row shadow_size");
    bench.keys("ctrl-a 3 0 enter");
    assert_eq!(bench.own("shadow_size"), number(30.));
    bench.fold();
    bench.with_motion();
    bench.keys("ctrl-z");
    bench.frames();
    assert_eq!(bench.own("shadow_size"), number(20.));
    assert_eq!(bench.height_of("card shadow"), open);
    // What a card shows when it is closed does not open it.
    bench.fold();
    bench.click_field("Radius");
    bench.keys("ctrl-a 8 enter ctrl-z");
    bench.frames();
    assert_eq!(bench.own("radius"), number(12.));
    assert!(!bench.is_open("radius"));
}

#[gpui::test]
fn a_card_says_that_it_can_be_opened(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cards-a11y", SHADOW, cx);
    bench.cx.simulate_accessibility_activation();
    let tree = |bench: &mut Bench| {
        bench.frames();
        bench.cx.update(|w, _| w.debug_a11y_tree_json()).unwrap()
    };
    let closed = tree(&mut bench);
    assert!(closed.contains("\"More settings for Shadow\""), "{closed}");
    assert!(!closed.contains("\"expanded\": true"), "{closed}");
    bench.click_on("fold shadow");
    let open = tree(&mut bench);
    assert!(open.contains("\"expanded\": true"), "{open}");
}
