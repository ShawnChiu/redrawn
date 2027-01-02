//! The tint editor (three amounts and 3×4 mixture) in the card of the tint.
use super::*;
use redrawn_config::settings::parse;
use std::path::Path;

const BASE: &str = "[look]\nsaturation = 0.8\n";

fn parse_look(text: &str) {
    parse(text, Path::new("")).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
}

impl Bench<'_> {
    fn open_tint(&mut self) {
        self.click_on("tab 1");
        self.unfold();
        self.frames();
    }

    fn drag_bar_to(&mut self, bar: &'static str, from: f32, to: f32) {
        let all = self.place(bar);
        let (left_x, right_x) = (all.left() + px(9.), all.right() - px(9.));
        let at = |part: f32| point(left_x + (right_x - left_x) * part, all.center().y);
        let (from, to) = (at(from), at(to));
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        for step in 1..=5 {
            let at = from + (to - from) * (step as f32 / 5.);
            self.cx.simulate_mouse_move(at, left, none);
        }
    }

    fn release_mouse(&mut self) {
        let at = self.cx.update(|window, _| window.mouse_position());
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn click_bottom_field(&mut self, row: &'static str) {
        let row = self.place(row);
        self.click(point(row.right() - px(28.), row.bottom() - px(14.)));
    }
}

fn amounts(r: f64, g: f64, b: f64) -> Option<Value> {
    Some(Value::List(vec![
        Value::Number(r),
        Value::Number(g),
        Value::Number(b),
    ]))
}

fn matrix(rows: [[f64; 4]; 3]) -> Option<Value> {
    Some(Value::List(
        rows.into_iter()
            .map(|row| Value::List(row.into_iter().map(Value::Number).collect()))
            .collect(),
    ))
}

#[gpui::test]
fn custom_in_tint_opens_its_card_without_changing_file(cx: &mut TestAppContext) {
    // 1. Named diagonal tint ("warm") opens in Amounts mode with its values, file untouched.
    let warm = "[look]\nshader = \"warm\"\n";
    let panel_size = size(px(window::SIZE.0 as f32), px(window::SIZE.1 as f32));
    let mut bench = Bench::new("colour-custom-warm", warm, cx);
    bench.cx.simulate_resize(panel_size);
    bench.click_on("tab 1");
    bench.frames();
    bench.click_menu("Tint");
    bench.keys("end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    assert_eq!(bench.file(), warm);
    let scroll = bench.place("scroll");
    let kind = bench.place("KindOfTint");
    let preview = bench.place("tint preview");
    let red = bench.place("tint red");
    let blue = bench.place("tint blue");
    assert!(kind.top() >= scroll.top(), "{kind:?} {scroll:?}");
    assert!(
        preview.bottom() <= red.top() + px(0.5),
        "{preview:?} {red:?}"
    );
    assert!(
        red.top() >= scroll.top() && blue.bottom() <= scroll.bottom(),
        "{red:?} {blue:?} {scroll:?}"
    );
    assert!(bench.cx.debug_bounds("tint matrix").is_none());

    // 2. Named full mixture ("invert") opens in Mixture mode, file untouched.
    drop(bench);
    let invert = "[look]\nshader = \"invert\"\n";
    let mut bench = Bench::new("colour-custom-invert", invert, cx);
    bench.cx.simulate_resize(panel_size);
    bench.click_on("tab 1");
    bench.click_menu("Tint");
    bench.keys("end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    assert_eq!(bench.file(), invert);
    bench.place("tint preview");
    bench.place("tint matrix");
    assert!(bench.cx.debug_bounds("tint red").is_none());

    // 3. Built-in default ("") opens in Amounts mode, file untouched.
    drop(bench);
    let mut bench = Bench::new("colour-custom-default", BASE, cx);
    bench.click_on("tab 1");
    bench.click_menu("Tint");
    bench.keys("end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    assert_eq!(bench.file(), BASE);
    bench.place("tint red");
    bench.place("tint green");
    bench.place("tint blue");

    // 4. Existing three amounts opens in Amounts mode, file untouched.
    drop(bench);
    let own = "[look]\nshader = [0.9, 0.8, 0.7]\n";
    let mut bench = Bench::new("colour-custom-own", own, cx);
    bench.click_on("tab 1");
    bench.click_menu("Tint");
    bench.keys("end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    assert_eq!(bench.file(), own);
    bench.place("tint red");
}

#[gpui::test]
fn chosen_hlsl_file_is_never_replaced_without_a_click(cx: &mut TestAppContext) {
    let start = "[look]\nshader = \"mine.hlsl\"\n";
    let mut bench = Bench::new("colour-keep-file", start, cx);
    fs::write(bench.folder.join("mine.hlsl"), "// shader").unwrap();
    bench.click_on("tab 1");
    bench.frames();
    bench.place("shader file");

    // Clicking Custom… in Tint opens its card without replacing the HLSL file.
    bench.click_menu("Tint");
    bench.keys("end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    assert_eq!(bench.file(), start);
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("shader file");
    bench.place("tint file note");
    assert!(bench.cx.debug_bounds("tint preview").is_none());
    assert!(bench.cx.debug_bounds("tint red").is_none());
    assert!(bench.cx.debug_bounds("tint matrix").is_none());

    // Only an explicit click on Amounts replaces the file, and Ctrl+Z brings it back.
    bench.pick("KindOfTint control", 0);
    bench.frames();
    assert_eq!(bench.own("shader"), amounts(1., 1., 1.));
    parse_look(&bench.file());
    bench.place("tint preview");
    bench.place("tint red");
    assert!(bench.cx.debug_bounds("tint file note").is_none());
    assert!(bench.cx.debug_bounds("shader file").is_none());

    bench.keys("ctrl-z");
    bench.frames();
    assert_eq!(bench.file(), start);
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("tint file note");
    bench.place("shader file");
    assert!(bench.cx.debug_bounds("tint preview").is_none());

    // Only an explicit click on Mixture replaces the file, and Ctrl+Z brings it back.
    bench.pick("KindOfTint control", 1);
    bench.frames();
    assert_eq!(
        bench.own("shader"),
        matrix([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    );
    parse_look(&bench.file());
    bench.place("tint preview");
    bench.place("tint matrix");

    bench.keys("ctrl-z");
    bench.frames();
    assert_eq!(bench.file(), start);
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("tint file note");
    assert!(bench.cx.debug_bounds("tint preview").is_none());
}

#[gpui::test]
fn amounts_drag_and_fields_save_validate_and_undo(cx: &mut TestAppContext) {
    let mut bench = Bench::new("colour-amounts", BASE, cx);
    bench.open_tint();

    // Dragging Red saves once on release and previews live during the drag.
    let before_previews = bench.previews();
    bench.drag_bar_to("tint red bar", 0.5, 0.25);
    assert!(bench.previews() > before_previews + 1);
    assert_eq!(bench.file(), BASE);
    bench.release_mouse();
    assert_eq!(bench.own("shader"), amounts(0.5, 1., 1.));
    parse_look(&bench.file());

    // One undo step restores the file cleanly.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), BASE);
    bench.keys("ctrl-y");
    assert_eq!(bench.own("shader"), amounts(0.5, 1., 1.));

    // Numbers outside the 0..2 slider range (up to -10..10) work in the fields.
    bench.click_on("tint green field");
    bench.keys("ctrl-a - 2 . 5 enter");
    assert_eq!(bench.own("shader"), amounts(0.5, -2.5, 1.));
    bench.click_on("tint blue field");
    bench.keys("ctrl-a 4 . 5 enter");
    assert_eq!(bench.own("shader"), amounts(0.5, -2.5, 4.5));
    parse_look(&bench.file());

    // Out-of-range or non-numeric input is refused with an inline error and never written.
    let red_h = bench.place("tint red").size.height;
    let good = bench.file();
    for bad in ["1 1 enter", "- 1 0 . 5 enter", "x enter"] {
        bench.click_on("tint red field");
        bench.keys("ctrl-a");
        bench.keys(bad);
        assert_eq!(bench.file(), good, "{bad}");
        assert!(bench.place("tint red").size.height > red_h, "{bad}");
    }
    bench.click_on("tint red field");
    bench.keys("ctrl-a 0 . 8 enter");
    assert_eq!(bench.own("shader"), amounts(0.8, -2.5, 4.5));
    assert_eq!(bench.place("tint red").size.height, red_h);

    // Switching to Mixture carries the three amounts onto the diagonal.
    bench.pick("KindOfTint control", 1);
    bench.frames();
    assert_eq!(
        bench.own("shader"),
        matrix([[0.8, 0., 0., 0.], [0., -2.5, 0., 0.], [0., 0., 4.5, 0.]])
    );
    parse_look(&bench.file());
}

#[gpui::test]
fn mixture_cells_validate_convert_and_keep_three_by_three_until_edited(cx: &mut TestAppContext) {
    let start = "[look]\n# keep\nshader = [[1, 0, 0], [0, 0.8, 0], [0, 0, 0.6]]\n";
    let mut bench = Bench::new("colour-mixture", start, cx);
    bench.open_tint();
    bench.place("tint matrix");
    assert_eq!(bench.file(), start);

    // Editing Saturation beside it keeps the 3×3 matrix and comment untouched.
    bench.click_bottom_field("Saturation");
    bench.keys("ctrl-a 0 . 5 enter");
    let after_sat = bench.file();
    parse_look(&after_sat);
    assert!(after_sat.contains("# keep"), "{after_sat}");
    assert!(
        after_sat.contains("shader = [[1, 0, 0], [0, 0.8, 0], [0, 0, 0.6]]"),
        "{after_sat}"
    );

    // Editing a cell in the 4th column writes the full 3×4 mixture.
    bench.click_on("mix 0 3");
    bench.keys("ctrl-a 0 . 2 enter");
    assert_eq!(
        bench.own("shader"),
        matrix([[1., 0., 0., 0.2], [0., 0.8, 0., 0.], [0., 0., 0.6, 0.]])
    );
    bench.click_on("mix 1 2");
    bench.keys("ctrl-a - 1 . 5 enter");
    assert_eq!(
        bench.own("shader"),
        matrix([[1., 0., 0., 0.2], [0., 0.8, -1.5, 0.], [0., 0., 0.6, 0.]])
    );
    parse_look(&bench.file());

    // Invalid input is refused with an inline error and never written.
    let good = bench.file();
    bench.click_on("mix 2 0");
    bench.keys("ctrl-a 1 2 enter");
    assert_eq!(bench.file(), good);
    bench.place("mix wrong");

    // Valid input clears the error.
    bench.click_on("mix 2 0");
    bench.keys("ctrl-a 0 . 1 enter");
    assert!(bench.cx.debug_bounds("mix wrong").is_none());
    assert_eq!(
        bench.own("shader"),
        matrix([[1., 0., 0., 0.2], [0., 0.8, -1.5, 0.], [0.1, 0., 0.6, 0.]])
    );

    // Converting to Amounts takes the diagonal, and Ctrl+Z restores the 3×4 mixture.
    bench.pick("KindOfTint control", 0);
    bench.frames();
    assert_eq!(bench.own("shader"), amounts(1., 0.8, 0.6));
    bench.keys("ctrl-z");
    bench.frames();
    assert_eq!(
        bench.own("shader"),
        matrix([[1., 0., 0., 0.2], [0., 0.8, -1.5, 0.], [0.1, 0., 0.6, 0.]])
    );
    bench.place("tint matrix");
}

#[gpui::test]
fn tint_works_with_keys_only_and_both_languages(cx: &mut TestAppContext) {
    // 1. Keys-only navigation from list -> Effects -> Tint Custom… -> Amounts -> Mixture -> Amounts.
    let mut bench = Bench::new("colour-keys", "[look]\nradius = 12\n", cx);
    bench.keys("tab tab tab tab right");
    bench.frames();
    assert_eq!(bench.with(|s| s.page()), Page::Effects);
    // Opacity (bar, field), ShowsThrough, Blur (card, bar, field), Saturation (bar, field), the card of Tint, its menu.
    bench.keys("tab tab tab tab tab tab tab tab tab tab");
    bench.keys("enter end up up enter");
    bench.frames();
    assert!(bench.is_open("tint"));
    // Focus landed on tint red bar: step down twice.
    bench.keys("left left");
    bench.wait(900);
    assert_eq!(bench.own("shader"), amounts(0.98, 1., 1.));
    // Shift+Tab to the menu, and Down to Mixture.
    bench.keys("shift-tab");
    bench.keys("enter down enter");
    bench.frames();
    assert_eq!(
        bench.own("shader"),
        matrix([[0.98, 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    );
    // Tab to mix 0 0, then mix 0 1, and type 0.2.
    bench.keys("tab tab");
    bench.keys("0 . 2 enter");
    assert_eq!(
        bench.own("shader"),
        matrix([[0.98, 0.2, 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    );
    // Shift+Tab back to the menu, and up to return to Amounts.
    bench.keys("shift-tab shift-tab");
    bench.keys("enter up enter");
    bench.frames();
    assert_eq!(bench.own("shader"), amounts(0.98, 1., 1.));
    // The mixture is there again with the other choice.
    bench.keys("enter down enter");
    bench.frames();
    assert_eq!(
        bench.own("shader"),
        matrix([[0.98, 0.2, 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    );
    drop(bench);

    // 2. Both languages and narrow 360 DIP + 200% text scale.
    let words_to_check = [
        W::KindOfTint,
        W::Amounts,
        W::Mixture,
        W::RedAmount,
        W::GreenAmount,
        W::BlueAmount,
        W::MixRed,
        W::MixGreen,
        W::MixBlue,
        W::MixAdd,
        W::MixCell,
        W::FileInUse,
    ];
    for locale in LocaleId::all() {
        let code = locale.code();
        let mut bench = Bench::new(&format!("colour-lang-{code}"), BASE, cx);
        bench.cx.update(|_, cx| words::set_locale(locale, cx));
        for word in words_to_check {
            let text = bench.cx.update(|_, cx| words::t(word, cx));
            assert!(!text.is_empty(), "{code} {word:?}");
        }
        bench.open_tint();
        bench.cx.update(|_, cx| {
            let system = System {
                dark: true,
                accents: [gpui::rgb(0x60cdff).into(); 3],
                shades: theme::blue(),
                text_scale: 2.,
                contrast: None,
            };
            theme::set(Theme::new(system), cx);
        });
        // So high that all of it is in sight.
        bench.cx.simulate_resize(size(px(360.), px(2400.)));
        bench.frames();

        // Preview and Amounts rows do not overlap vertically and stay within 360 DIP.
        let preview = bench.place("tint preview");
        let red = bench.place("tint red");
        assert!(preview.right() <= px(360.5), "{code} {preview:?}");
        assert!(
            preview.bottom() <= red.top() + px(0.5),
            "{code} {preview:?} {red:?}"
        );
        for pair in [["tint red", "tint green"], ["tint green", "tint blue"]] {
            let (a, b) = (bench.place(pair[0]), bench.place(pair[1]));
            assert!(a.bottom() <= b.top() + px(0.5), "{code} {a:?} {b:?}");
            assert!(a.right() <= px(360.5) && b.right() <= px(360.5));
        }

        // Mixture grid cells do not overlap horizontally or vertically and stay within 360 DIP.
        bench.pick("KindOfTint control", 1);
        bench.frames();
        let cells: [[Bounds<Pixels>; 4]; 3] = [
            [
                bench.place("mix 0 0"),
                bench.place("mix 0 1"),
                bench.place("mix 0 2"),
                bench.place("mix 0 3"),
            ],
            [
                bench.place("mix 1 0"),
                bench.place("mix 1 1"),
                bench.place("mix 1 2"),
                bench.place("mix 1 3"),
            ],
            [
                bench.place("mix 2 0"),
                bench.place("mix 2 1"),
                bench.place("mix 2 2"),
                bench.place("mix 2 3"),
            ],
        ];
        for (r, row) in cells.iter().enumerate() {
            for c in 0..3 {
                assert!(
                    row[c].right() <= row[c + 1].left() + px(0.5),
                    "{code} row {r} col {c}: {:?} {:?}",
                    row[c],
                    row[c + 1]
                );
            }
            assert!(
                row[3].right() <= px(360.5),
                "{code} row {r} overflows 360: {:?}",
                row[3]
            );
        }
        for r in 0..2 {
            assert!(
                cells[r][0].bottom() <= cells[r + 1][0].top() + px(0.5),
                "{code} row {r} overlaps {next}: {:?} {:?}",
                cells[r][0],
                cells[r + 1][0],
                next = r + 1
            );
        }
    }
}

#[gpui::test]
fn pausing_mid_number_in_tint_keeps_what_was_typed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("colour-tint-pause-typing", BASE, cx);
    bench.open_tint();
    bench.click_bottom_field("tint red");
    bench.cx.simulate_input("0.");
    bench.wait(800);
    bench.cx.simulate_input("85");
    bench.keys("enter");
    assert_eq!(bench.own("shader"), amounts(0.85, 1.0, 1.0));
}
