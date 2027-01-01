//! Editing the condition of a rule.
use super::*;
use crate::model::{Form, TitleOp, What};
use redrawn_config::settings::parse;
use std::path::Path;

const ARRAY_RULES: &str = r##"rule = [
  { match = { focused = false }, border = 1 },
  { match = { dark = false }, opacity = 0.9 },
]
[look]
radius = 20
"##;

const ODD_RULE: &str = r##"# Keep comments intact
[look]
radius = 12

# Complex rule
[[rule]]
match = 'exe == "a.exe" || focused' # trailing
opacity = 0.85
"##;

fn assert_redrawn_reads(text: &str) {
    parse(text, Path::new(""))
        .unwrap_or_else(|err| panic!("redrawn refused config: {err:?}\n{text}"));
}

fn win(id: i64, exe: &str, title: &str, dark: bool, focused: bool) -> Listed {
    Listed {
        window: id,
        exe: exe.into(),
        title: title.into(),
        dark,
        focused,
        place: [0, 0, 800, 600],
    }
}

#[gpui::test]
fn the_button_for_open_programs_goes_with_the_field_beside_it(cx: &mut TestAppContext) {
    let mut bench = Bench::new("programs-button", "", cx);
    bench.connected(vec![win(1, "a.exe", "A", true, false)]);
    bench.click_on("add rule");
    bench.frames();
    let [field, button] = ["exe field", "exe open"].map(|it| bench.place(it));
    assert_eq!(
        (field.top(), field.bottom()),
        (button.top(), button.bottom())
    );
    // On its card, and not as if it were beside one.
    let seen = bench.under_mouse("exe open");
    let theme = bench.cx.update(|_, cx| theme::theme(cx));
    assert_eq!(seen, theme.card.blend(theme.fill_hover).into());
}

#[gpui::test]
fn open_programs_are_listed_where_there_is_room(cx: &mut TestAppContext) {
    let mut bench = Bench::new("programs-room", "", cx);
    let open = ["a.exe", "b.exe", "c.exe", "d.exe"];
    let open = open
        .iter()
        .zip(1..)
        .map(|(exe, i)| win(i, exe, exe, true, false));
    bench.connected(open.collect());
    bench.click_on("add rule");
    let mut opened = |height: f32| {
        bench.cx.simulate_resize(size(px(360.), px(height)));
        bench.frames();
        bench.click_on("exe open");
        bench.frames();
        let (button, list) = (bench.place("exe open"), bench.place("list"));
        bench.keys("escape");
        bench.frames();
        (button, list)
    };
    let whole = opened(2400.).1.size.height;
    for height in (300..600).step_by(4) {
        let (button, list) = opened(height as f32);
        // It is to be scrolled only if there is not enough room above the button either.
        let above = button.top() - px(12.);
        assert!(
            list.size.height == whole || above < whole,
            "in a panel {height} high: {list:?}"
        );
    }
}

impl Bench<'_> {
    fn form_of(&mut self, rule: usize) -> Option<Form> {
        self.with(|s| s.model().rules().get(rule).and_then(|r| r.form.clone()))
    }

    fn expr_of(&mut self, rule: usize) -> String {
        self.with(|s| s.model().expression(rule))
    }

    fn expr_wrong(&mut self) -> Option<String> {
        self.panel.read_with(self.cx, |p, cx| {
            p.condition().read(cx).expr_wrong(cx).map(|s| s.to_string())
        })
    }

    fn exe_wrong(&mut self) -> Option<String> {
        self.panel.read_with(self.cx, |p, cx| {
            p.condition().read(cx).exe_wrong(cx).map(|s| s.to_string())
        })
    }

    fn hour_wrong(&mut self) -> Option<String> {
        self.panel.read_with(self.cx, |p, cx| {
            p.condition().read(cx).hour_wrong().map(|s| s.to_string())
        })
    }

    fn is_text_mode(&mut self) -> bool {
        self.panel
            .read_with(self.cx, |p, cx| p.condition().read(cx).is_text_mode(cx))
    }

    fn reopen_form_from_disk(&self, rule: usize) -> Option<Form> {
        let model = Model::open(self.folder.join("config.toml"));
        assert_eq!(model.broken(), None);
        model.rules().get(rule).and_then(|r| r.form.clone())
    }
}

/// Not all of a day is seen at once.
fn choose_hour(bench: &mut Bench, choice: &'static str) {
    let hour: u32 = choice.trim_start_matches("choice ").parse().unwrap();
    bench.keys(if hour < 12 { "home" } else { "end" });
    bench.frames();
    bench.click_on(choice);
}

#[gpui::test]
fn each_part_of_the_form_writes_what_redrawn_reads_and_shows_again_after_reopening(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("cond-form", SAMPLE, cx);
    bench.connected(vec![
        win(1, "code.exe", "main.rs - Code", true, true),
        win(2, "zen.exe", "Docs - Zen", true, false),
        win(3, "notepad.exe", "notes.txt", false, false),
    ]);
    // Start on Rule 0, Glass tab; verify quiet link and More menu both reach Condition and return here.
    bench.click_on("scope 1");
    bench.click_on("tab 1");
    assert_eq!(
        bench.with(|s| (s.scope(), s.page())),
        (Scope::Rule(0), Page::Glass)
    );

    // Open via More menu (first item below the line = choice 1).
    bench.click_on("More");
    bench.click_on("choice 1");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    assert!(!bench.is_text_mode());
    bench.place("cond matching");
    bench.place("cond count");
    // Back returns to Rule 0, Glass tab.
    bench.click_on("condition back");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope(), s.page())),
        (View::Pages, Scope::Rule(0), Page::Glass)
    );

    // Open via the quiet link beside the rule's heading.
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    // Rule 0 starts as { focused = false } -> matches zen.exe and notepad.exe (2 windows).
    assert_eq!(bench.with(|s| s.windows_of(0).unwrap().len()), 2);

    // 1. Program (exe): add code.exe via typing + Enter.
    bench.click_on("exe field");
    bench.cx.simulate_input("code.exe");
    bench.keys("enter");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["code.exe"]);
    // code.exe is focused, rule also has focused = false -> 0 matching windows now.
    assert_eq!(bench.with(|s| s.windows_of(0).unwrap().len()), 0);

    // 2. Focus: switch to With -> matches code.exe (1 window).
    bench.pick("focus control", 1);
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().focused, Some(true));
    assert_eq!(bench.with(|s| s.windows_of(0).unwrap().len()), 1);
    // Switch to Any.
    bench.pick("focus control", 0);
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().focused, None);

    // 3. Window colour (shade): Dark -> Light -> Dark.
    bench.pick("shade control", 2);
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().dark, Some(false));
    bench.pick("shade control", 1);
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().dark, Some(true));

    // 4. Title: Contains, Begins with, Ends with, Is exactly.
    for (choice, op) in [
        ("choice 2", TitleOp::Contains),
        ("choice 3", TitleOp::Starts),
        ("choice 4", TitleOp::Ends),
        ("choice 1", TitleOp::Is),
    ] {
        bench.click_on("title op");
        bench.click_on(choice);
        bench.frames();
        assert_redrawn_reads(&bench.file());
        assert_eq!(bench.form_of(0).unwrap().title.as_ref().unwrap().0, op);
    }
    bench.click_on("title op");
    bench.click_on("choice 2");
    bench.frames();
    bench.click_on("title field");
    bench.cx.simulate_input("main.rs");
    bench.keys("enter");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(
        bench.form_of(0).unwrap().title,
        Some((TitleOp::Contains, "main.rs".into()))
    );

    // 5. Time of day: Only between (defaults to 21..6), then change to 9..17.
    bench.pick("time control", 1);
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().hours, Some((21, 6)));
    bench.click_on("hour from");
    choose_hour(&mut bench, "choice 9");
    bench.frames();
    bench.click_on("hour to");
    choose_hour(&mut bench, "choice 17");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    let expected = Form {
        exe: vec!["code.exe".into()],
        title: Some((TitleOp::Contains, "main.rs".into())),
        focused: None,
        dark: Some(true),
        hours: Some((9, 17)),
    };
    assert_eq!(bench.form_of(0), Some(expected.clone()));
    assert_eq!(bench.reopen_form_from_disk(0), Some(expected.clone()));

    // Leave with Esc and reopen: every field shows again as saved.
    bench.keys("escape");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope(), s.page())),
        (View::Pages, Scope::Rule(0), Page::Glass)
    );
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    assert!(!bench.is_text_mode());
    assert_eq!(bench.form_of(0), Some(expected));
    bench.place("remove exe 0");
    bench.place("title field");
    bench.place("hour from");
    bench.place("hour to");

    // Without redrawn running, the notice above says so and the page does not repeat it.
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    assert!(bench.cx.debug_bounds("cond matching").is_none());
}

#[gpui::test]
fn several_programs_can_be_added_and_one_removed(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-programs", SAMPLE, cx);
    bench.connected(vec![
        win(1, "code.exe", "main.rs", true, true),
        win(2, "notepad.exe", "notes.txt", false, false),
    ]);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    // Add first program by typing.
    bench.click_on("exe field");
    bench.cx.simulate_input("zen.exe");
    bench.keys("enter");
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["zen.exe"]);

    // Add second program from the open-programs dropdown (code.exe is choice 0).
    bench.click_on("exe open");
    bench.click_on("choice 0");
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["zen.exe", "code.exe"]);

    // Add third program by typing.
    // A pause in the middle of the name does not add what there is of it.
    bench.click_on("exe field");
    bench.cx.simulate_input("notepad.e");
    bench.wait(900);
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["zen.exe", "code.exe"]);
    bench.cx.simulate_input("xe");
    bench.keys("enter");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(
        bench.form_of(0).unwrap().exe,
        vec!["zen.exe", "code.exe", "notepad.exe"]
    );
    assert!(
        bench
            .file()
            .contains(r#"exe = ["zen.exe", "code.exe", "notepad.exe"]"#),
        "{}",
        bench.file()
    );

    // Remove the middle one (code.exe).
    bench.click_on("remove exe 1");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(
        bench.form_of(0).unwrap().exe,
        vec!["zen.exe", "notepad.exe"]
    );
    assert_eq!(
        bench.reopen_form_from_disk(0).unwrap().exe,
        vec!["zen.exe", "notepad.exe"]
    );

    // Undo restores code.exe in one step.
    bench.keys("ctrl-z");
    assert_eq!(
        bench.form_of(0).unwrap().exe,
        vec!["zen.exe", "code.exe", "notepad.exe"]
    );
}

#[gpui::test]
fn a_wrong_program_name_is_refused_and_changes_nothing(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-wrong-exe", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    for bad in [
        "notepad",
        r"C:\Windows\notepad.exe",
        "dir/app.exe",
        ".exe",
        "app.",
    ] {
        bench.click_on("exe field");
        bench.keys("ctrl-a");
        bench.cx.simulate_input(bad);
        bench.keys("enter");
        bench.frames();
        bench.place("exe wrong");
        assert_eq!(
            bench.exe_wrong().as_deref(),
            Some("Enter an executable name, e.g. zen.exe"),
            "{bad}"
        );
        assert_eq!(bench.file(), SAMPLE, "{bad}");
        assert_eq!(bench.previews(), 0, "{bad}");
    }

    // Typing a valid program clears the mistake and writes the file.
    bench.keys("ctrl-a");
    bench.cx.simulate_input("notepad.exe");
    bench.keys("enter");
    bench.frames();
    assert!(bench.cx.debug_bounds("exe wrong").is_none());
    assert_eq!(bench.exe_wrong(), None);
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["notepad.exe"]);
    assert_redrawn_reads(&bench.file());
}

#[gpui::test]
fn title_with_quotes_round_trips_and_matches(cx: &mut TestAppContext) {
    let special = r#"Say "hi" \ 'yo'"#;
    let mut bench = Bench::new("cond-quotes", SAMPLE, cx);
    bench.connected(vec![win(
        1,
        "code.exe",
        &format!("Lead {special} Tail"),
        true,
        false,
    )]);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    // Title contains with quotes and backslash -> written as expression, read by redrawn, matches window.
    bench.click_on("title op");
    bench.click_on("choice 2");
    bench.frames();
    bench.click_on("title field");
    bench.cx.simulate_input(special);
    bench.keys("enter");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(
        bench.reopen_form_from_disk(0).unwrap().title,
        Some((TitleOp::Contains, special.into()))
    );
    assert_eq!(bench.with(|s| s.windows_of(0).unwrap().len()), 1);

    // Switch to Is exactly -> written as inline table with escaped quotes, survives reopening.
    bench.click_on("title op");
    bench.click_on("choice 1");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(
        bench.reopen_form_from_disk(0).unwrap().title,
        Some((TitleOp::Is, special.into()))
    );

    // Leave and reopen: still shows the exact title with quotes.
    bench.click_on("condition back");
    bench.click_on("edit condition");
    assert_eq!(
        bench.form_of(0).unwrap().title,
        Some((TitleOp::Is, special.into()))
    );
}

#[gpui::test]
fn hours_over_midnight_and_same_hour_twice(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-hours", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    // Turn on Only between -> defaults to 21:00 to 6:00 over midnight alongside !focused.
    bench.pick("time control", 1);
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.form_of(0).unwrap().hours, Some((21, 6)));
    assert!(
        bench
            .file()
            .contains("!focused && (hour >= 21 || hour < 6)"),
        "{}",
        bench.file()
    );

    // Change to 22:00 to 3:00 (still over midnight).
    bench.click_on("hour from");
    choose_hour(&mut bench, "choice 22");
    bench.frames();
    bench.click_on("hour to");
    choose_hour(&mut bench, "choice 3");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.reopen_form_from_disk(0).unwrap().hours, Some((22, 3)));

    // Not all hours are seen at once. The chosen one is, and where the button is: GPUI scrolls 2 less than there are.
    for (button, chosen) in [("hour from", "choice 22"), ("hour to", "choice 3")] {
        let place = bench.place(button);
        bench.click_on(button);
        bench.frames();
        let list = [bench.place("list"), bench.place(chosen)];
        assert!(
            list[0].top() >= px(0.) && list[0].bottom() <= bench.height(),
            "{list:?}"
        );
        assert!(
            (list[1].center().y - place.center().y).abs() < px(2.5),
            "{list:?} {place:?}"
        );
        bench.keys("escape");
        bench.frames();
    }

    // Same hour twice: picking 3 for From when To is 3 refuses without writing.
    let before = bench.file();
    let previews = bench.previews();
    bench.click_on("hour from");
    choose_hour(&mut bench, "choice 3");
    bench.frames();
    bench.place("hour wrong");
    assert_eq!(
        bench.hour_wrong().as_deref(),
        Some("Start and end hours must differ")
    );
    assert_eq!(bench.file(), before);
    assert_eq!(bench.previews(), previews);

    // Also picking 22 for To when From is 22 refuses without writing.
    bench.click_on("hour to");
    choose_hour(&mut bench, "choice 22");
    bench.frames();
    bench.place("hour wrong");
    assert_eq!(bench.file(), before);
    assert_eq!(bench.previews(), previews);

    // Picking a distinct hour clears the error and updates the file.
    bench.click_on("hour to");
    choose_hour(&mut bench, "choice 5");
    bench.frames();
    assert!(bench.cx.debug_bounds("hour wrong").is_none());
    assert_eq!(bench.hour_wrong(), None);
    assert_eq!(bench.reopen_form_from_disk(0).unwrap().hours, Some((22, 5)));
}

#[gpui::test]
fn an_expression_the_form_cannot_say_survives_opening_looking_and_leaving(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-odd", ODD_RULE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    // Begins as text, explains why, and does NOT offer "Use the form".
    assert!(bench.is_text_mode());
    bench.place("cond odd");
    bench.place("expr field");
    assert!(bench.cx.debug_bounds("cond as form").is_none());
    assert!(bench.cx.debug_bounds("exe field").is_none());

    // Looking and leaving writes nothing and keeps comments and quotes byte-for-byte.
    bench.wait(900);
    bench.click_on("condition back");
    assert_eq!(bench.file(), ODD_RULE);
    assert_eq!(bench.previews(), 0);
    assert!(bench.with(|s| s.model().undoes().is_none()));

    // Opening a form-able rule, looking at it as text, and leaving also writes nothing.
    drop(bench);
    let mut bench = Bench::new("cond-look-text", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    bench.click_on("cond as text");
    assert!(bench.is_text_mode());
    bench.place("cond as form");
    bench.wait(900);
    bench.keys("escape");
    assert_eq!(bench.file(), SAMPLE);
    assert_eq!(bench.previews(), 0);

    // Editing an odd expression into one the form can say offers "Use the form".
    drop(bench);
    let mut bench = Bench::new("cond-odd-to-form", ODD_RULE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    assert!(bench.cx.debug_bounds("cond as form").is_none());
    bench.click_on("expr field");
    bench.keys("ctrl-a");
    bench.cx.simulate_input("focused && dark");
    bench.wait(750);
    bench.frames();
    assert_redrawn_reads(&bench.file());
    // The page does not go over to the form by itself, for it would take the field from under the hands.
    assert!(bench.is_text_mode());
    bench.place("cond as form");
    bench.click_on("cond as form");
    assert!(!bench.is_text_mode());
    assert_eq!(bench.form_of(0).unwrap().focused, Some(true));
    assert_eq!(bench.form_of(0).unwrap().dark, Some(true));
}

#[gpui::test]
fn a_mistake_in_the_expression_shows_redrawn_words_and_keeps_last_good_file(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("cond-text-mistake", ODD_RULE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");

    for (bad, expected_fragment) in [
        ("foo == 1", "there is no foo to ask for"),
        ("hour >", "missing at the end"),
        (r#"exe == "notepad""#, "file name of a program"),
    ] {
        bench.click_on("expr field");
        bench.keys("ctrl-a");
        bench.cx.simulate_input(bad);
        bench.wait(750);
        bench.frames();
        bench.place("expr wrong");
        let err = bench.expr_wrong().expect("redrawn mistake shown");
        assert!(
            err.contains(expected_fragment),
            "{bad}: got {err:?}, wanted {expected_fragment:?}"
        );
        assert_eq!(bench.file(), ODD_RULE, "{bad}");
        assert_eq!(bench.expr_of(0), r#"exe == "a.exe" || focused"#, "{bad}");
    }

    // Correcting the expression clears the mistake and saves it.
    bench.click_on("expr field");
    bench.keys("ctrl-a");
    bench.cx.simulate_input(r#"exe == "b.exe" || !dark"#);
    bench.wait(750);
    bench.frames();
    assert!(bench.cx.debug_bounds("expr wrong").is_none());
    assert_eq!(bench.expr_wrong(), None);
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.expr_of(0), r#"exe == "b.exe" || !dark"#);
}

#[gpui::test]
fn array_rules_allow_editing_conditions_in_place(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-array", ARRAY_RULES, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Condition);

    // Edit via form (program + focus).
    bench.click_on("exe field");
    bench.cx.simulate_input("zen.exe");
    bench.keys("enter");
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert!(!bench.with(|s| s.rule_form_refused()));
    assert_eq!(bench.reopen_form_from_disk(0).unwrap().exe, vec!["zen.exe"]);

    // Edit into an expression (hours over midnight) inside rule = [...].
    bench.pick("time control", 1);
    bench.frames();
    assert_redrawn_reads(&bench.file());
    assert_eq!(bench.reopen_form_from_disk(0).unwrap().hours, Some((21, 6)));

    // Undo twice restores the original rule = [...] file.
    bench.keys("ctrl-z ctrl-z");
    assert_eq!(bench.file(), ARRAY_RULES);
}

#[gpui::test]
fn locked_panel_cannot_open_or_edit_conditions(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-locked", SAMPLE, cx);
    let broken = "[look]\nradius = nope\n";
    fs::write(bench.folder.join("config.toml"), broken).unwrap();
    bench.wait(600);
    assert!(bench.with(|s| s.is_locked()));

    // On a rule while locked, both Edit condition link and More are disabled.
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    bench.click_on("More");
    assert!(bench.cx.debug_bounds("choice 1").is_none());

    // If the file breaks while already on the Condition page, controls do nothing but Back/Esc still leaves.
    fs::write(bench.folder.join("config.toml"), SAMPLE).unwrap();
    bench.wait(600);
    bench.click_on("scope 2");
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    fs::write(bench.folder.join("config.toml"), broken).unwrap();
    bench.wait(600);
    assert!(bench.with(|s| s.is_locked()));

    for menu in ["focus control", "shade control", "time control"] {
        bench.click_on(menu);
        assert!(bench.cx.debug_bounds("choice 1").is_none(), "{menu}");
    }
    bench.click_on("remove exe 0");
    assert_eq!(bench.text(), SAMPLE);
    assert_eq!(bench.file(), broken);

    bench.click_on("condition back");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
}

#[gpui::test]
fn undo_goes_back_to_the_condition_page(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-undo", SAMPLE, cx);
    // Start on Rule 1, Glass tab.
    bench.click_on("scope 2");
    bench.click_on("tab 1");
    bench.click_on("edit condition");

    // Make two condition edits (each one undo step).
    bench.pick("focus control", 2);
    bench.pick("shade control", 1);
    assert_eq!(bench.form_of(1).unwrap().focused, Some(false));
    assert_eq!(bench.form_of(1).unwrap().dark, Some(true));

    // Leave to Pages, switch to All windows / Shape tab.
    bench.click_on("condition back");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope(), s.page())),
        (View::Pages, Scope::Rule(1), Page::Glass)
    );
    bench.click_on("scope 0");
    bench.click_on("tab 0");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope(), s.page())),
        (View::Pages, Scope::All, Page::Shape)
    );

    // Undo jumps right back to Rule 1 on the Condition page!
    bench.keys("ctrl-z");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Condition, Scope::Rule(1))
    );
    assert_eq!(bench.form_of(1).unwrap().dark, None);
    assert_eq!(bench.form_of(1).unwrap().focused, Some(false));

    // Second undo reverts focus, still on the Condition page.
    bench.keys("ctrl-z");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Condition, Scope::Rule(1))
    );
    assert_eq!(bench.file(), SAMPLE);

    // Redo brings focus back on the Condition page.
    bench.keys("ctrl-y");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Condition, Scope::Rule(1))
    );
    assert_eq!(bench.form_of(1).unwrap().focused, Some(false));

    // Esc leaves cleanly back to Pages on Rule 1.
    bench.keys("escape");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Pages, Scope::Rule(1))
    );
}

#[gpui::test]
fn condition_page_works_with_keys_only(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-keys", SAMPLE, cx);
    // From List: End to Rule 0 -> Tab (Add rule, From a window) -> Tab (More) -> Tab (card of the condition) -> Enter.
    bench.keys("end tab tab tab tab");
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Condition);

    // Back has focus -> Tab to exe field -> type "app.exe" + Enter.
    bench.keys("tab");
    bench.cx.simulate_input("app.exe");
    bench.keys("enter");
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().exe, vec!["app.exe"]);

    // Tab through title op -> open menu, pick Contains (down down enter).
    bench.keys("tab enter down down enter");
    bench.frames();
    assert_eq!(
        bench.form_of(0).unwrap().title,
        Some((TitleOp::Contains, String::new()))
    );
    // Tab into title field, type "hello" + Enter.
    bench.keys("tab");
    bench.cx.simulate_input("hello");
    bench.keys("enter");
    bench.frames();
    assert_eq!(
        bench.form_of(0).unwrap().title,
        Some((TitleOp::Contains, "hello".into()))
    );

    // Tab to Focus -> up from Without to With.
    bench.keys("tab enter up enter");
    assert_eq!(bench.form_of(0).unwrap().focused, Some(true));

    // Tab to Shade -> down from Any to Dark.
    bench.keys("tab enter down enter");
    assert_eq!(bench.form_of(0).unwrap().dark, Some(true));

    // Tab to Time -> down from Any time to Only between.
    bench.keys("tab enter down enter");
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().hours, Some((21, 6)));

    // Tab past From and To hour menus to "Write an expression" link -> Enter.
    bench.keys("tab tab tab");
    bench.press("enter");
    bench.frames();
    assert!(bench.is_text_mode());

    // Edit expression, Tab to "Use the form" -> Enter -> returns to form mode.
    bench.keys("ctrl-a");
    bench.cx.simulate_input("dark");
    bench.keys("tab");
    bench.frames();
    assert_eq!(bench.form_of(0).unwrap().dark, Some(true));
    assert!(bench.form_of(0).unwrap().exe.is_empty());
    bench.press("enter");
    bench.frames();
    assert!(!bench.is_text_mode());

    // Esc leaves Condition page and puts focus back on the card that led there.
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    // Pressing Enter right away reopens Condition page!
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    bench.keys("escape");

    // Also reach Condition page via More menu with keys only (back to More -> Enter -> Down -> Enter).
    bench.keys("shift-tab enter down enter");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    // Esc returns focus to More, so Enter opens More again.
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    bench.keys("enter");
    bench.place("choice 1");
    bench.keys("escape");
}

#[gpui::test]
fn condition_and_other_file_speak_both_languages(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-languages", SAMPLE, cx);
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Condition, cx)),
        Some("Condition".into())
    );
    assert_eq!(
        bench.cx.update(|_, cx| words::t(W::OtherFile, cx)),
        "redrawn is using a different config file"
    );

    bench.click_on("scope 1");
    bench.click_on("edit condition");
    bench.click_on("exe field");
    bench.cx.simulate_input("bad");
    bench.keys("enter");
    bench.frames();
    assert_eq!(
        bench.exe_wrong().as_deref(),
        Some("Enter an executable name, e.g. zen.exe")
    );

    // Switch to Traditional Chinese.
    bench
        .cx
        .update(|_, cx| words::speak(Language::Locale(zh_tw()), cx));
    bench.cx.run_until_parked();
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Condition, cx)),
        Some("條件".into())
    );
    assert_eq!(
        bench.cx.update(|_, cx| words::t(W::OtherFile, cx)),
        "redrawn 使用不同的設定檔"
    );
    assert_eq!(
        bench.cx.update(|_, cx| words::t(W::EditConditionMenu, cx)),
        "編輯條件…"
    );

    bench.click_on("exe field");
    bench.keys("ctrl-a");
    bench.cx.simulate_input("bad2");
    bench.keys("enter");
    bench.frames();
    assert_eq!(
        bench.exe_wrong().as_deref(),
        Some("請輸入執行檔名稱，例如 zen.exe")
    );

    bench.pick("time control", 1);
    bench.frames();
    bench.click_on("hour to");
    choose_hour(&mut bench, "choice 21");
    bench.frames();
    assert_eq!(
        bench.hour_wrong().as_deref(),
        Some("開始與結束時間不可相同")
    );
}

#[gpui::test]
fn narrow_panel_with_200_percent_text_lays_out_condition_and_other_file_cleanly(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("cond-narrow-200", SAMPLE, cx);
    let other = bench
        .folder
        .join("other/deep/folder/name/for/testing/config.toml");
    bench.change(|state, cx| {
        state.hear(News::Here, cx);
        let status = Status {
            on: true,
            file: Some(other.to_string_lossy().into_owned()),
            ..Default::default()
        };
        state.hear(News::Report(Report::Status(status)), cx);
        state.hear(
            News::Report(Report::Windows(vec![
                win(1, "zen.exe", "A long window title", true, false),
                win(2, "code.exe", "main.rs", true, true),
            ])),
            cx,
        );
    });
    bench.cx.update(|_, cx| {
        let mut theme = theme::theme(cx);
        theme.text_scale = 2.;
        theme::set(theme, cx);
    });
    bench.cx.simulate_resize(size(px(360.), px(720.)));
    bench.frames();

    // Other-file notice and its dismiss button sit cleanly above scope without overlapping.
    let notice = bench.place("other file");
    let dismiss = bench.place("dismiss other file");
    let scope = bench.place("scope");
    assert!(
        dismiss.top() >= notice.top()
            && dismiss.bottom() <= notice.bottom()
            && dismiss.right() <= notice.right(),
        "{dismiss:?} {notice:?}"
    );
    assert!(
        notice.bottom() <= scope.top() + px(1.),
        "{notice:?} {scope:?}"
    );
    assert!(notice.right() <= px(360.), "{notice:?}");

    // Choose Rule 1 (zen.exe, photos.exe): the card of its condition is below More and fits.
    bench.change(|state, cx| state.select(Scope::Rule(1), cx));
    bench.frames();
    let edit = bench.place("edit condition");
    let more = bench.place("More");
    assert!(more.bottom() <= edit.top(), "{edit:?} {more:?}");
    assert!(edit.right() <= px(360.), "{edit:?}");
    assert!(more.right() <= px(360.), "{more:?}");

    // Dismissing the other-file notice works in narrow 200 % layout.
    bench.click_on("dismiss other file");
    bench.frames();
    assert!(bench.cx.debug_bounds("other file").is_none());

    // Open Condition page (form mode) with title field + hours open, then check 360 x 720 layout.
    bench.cx.simulate_resize(size(px(360.), px(2400.)));
    bench.frames();
    bench.click_on("edit condition");
    bench.frames();
    bench.click_on("title op");
    bench.click_on("choice 2");
    bench.frames();
    bench.pick("time control", 1);
    bench.frames();
    bench.cx.simulate_resize(size(px(360.), px(720.)));
    bench.frames();
    let back = bench.place("condition back");
    let exe = bench.place("exe field");
    let title_op = bench.place("title op");
    let title_field = bench.place("title field");
    let hour_from = bench.place("hour from");
    let hour_to = bench.place("hour to");
    let matching = bench.place("cond matching");
    let as_text = bench.place("cond as text");
    assert!(back.bottom() <= exe.top() + px(2.), "{back:?} {exe:?}");
    assert!(
        exe.bottom() <= title_op.top() + px(2.),
        "{exe:?} {title_op:?}"
    );
    assert!(
        title_op.bottom() <= title_field.top() + px(2.),
        "{title_op:?} {title_field:?}"
    );
    assert!(
        hour_from.bottom() <= hour_to.top() + px(2.),
        "{hour_from:?} {hour_to:?}"
    );
    assert!(
        hour_to.bottom() <= matching.top() + px(2.),
        "{hour_to:?} {matching:?}"
    );
    assert!(
        matching.bottom() <= as_text.top() + px(2.),
        "{matching:?} {as_text:?}"
    );
    assert!(exe.right() <= px(360.), "{exe:?}");
    assert!(title_field.right() <= px(360.), "{title_field:?}");
    assert!(hour_to.right() <= px(360.), "{hour_to:?}");

    // Text mode at 360 x 720 200 % with mistake below it.
    bench.cx.simulate_resize(size(px(360.), px(2400.)));
    bench.frames();
    bench.click_on("cond as text");
    bench.frames();
    bench.keys("ctrl-a");
    bench.cx.simulate_input("foo == 1");
    bench.wait(750);
    bench.cx.simulate_resize(size(px(360.), px(720.)));
    bench.frames();
    let expr = bench.place("expr field");
    let wrong = bench.place("expr wrong");
    let as_form = bench.place("cond as form");
    assert!(expr.bottom() <= wrong.top() + px(2.), "{expr:?} {wrong:?}");
    assert!(
        wrong.bottom() <= as_form.top() + px(2.),
        "{wrong:?} {as_form:?}"
    );
    assert!(wrong.right() <= px(360.), "{wrong:?}");
}

#[gpui::test]
fn shrinking_open_programs_menu_does_not_panic_on_keys(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-shrink-menu", SAMPLE, cx);
    bench.connected(vec![
        win(1, "a.exe", "A", true, true),
        win(2, "b.exe", "B", true, false),
        win(3, "c.exe", "C", true, false),
        win(4, "d.exe", "D", true, false),
    ]);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    bench.click_on("exe open");
    bench.keys("down down down");

    // Shrink the open list below `at = 3`, then to empty.
    bench.change(|s, cx| {
        s.hear(
            News::Report(Report::Windows(vec![win(1, "a.exe", "A", true, true)])),
            cx,
        );
    });
    bench.keys("z end");
    bench.change(|s, cx| s.hear(News::Report(Report::Windows(vec![])), cx));
    bench.keys("end home a down up escape");
}

#[gpui::test]
fn deleting_or_replacing_the_rule_leaves_the_condition_page(cx: &mut TestAppContext) {
    // 1. Deleting the only rule while Condition is open returns to normal pages.
    let single = "[look]\nradius = 20\n\n[[rule]]\nmatch = { focused = false }\n";
    let mut bench = Bench::new("cond-deleted-only", single, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    bench.keys("shift-tab shift-tab shift-tab delete");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Pages, Scope::All)
    );
    bench.place("Corner");
    drop(bench);

    // 2. Externally deleting rule 0 so former rule 1 takes index 0 must not keep Condition open on it.
    let mut bench = Bench::new("cond-replaced", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Condition, Scope::Rule(0))
    );
    let only_second = "[look]\nradius = 20\n\n[[rule]]\nmatch = { exe = [\"zen.exe\", \"photos.exe\"] }\nradius = 12\n";
    fs::write(bench.folder.join("config.toml"), only_second).unwrap();
    bench.wait(600);
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    bench.place("Corner");

    // 3. Selecting an out-of-bounds rule clamps to Scope::All.
    bench.change(|s, cx| s.select(Scope::Rule(99), cx));
    assert_eq!(bench.with(|s| s.scope()), Scope::All);
}

#[gpui::test]
fn tabbing_down_a_tall_condition_form_scrolls_each_row_into_sight(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-tall-reveal", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    bench.cx.simulate_resize(size(px(540.), px(380.)));
    bench.frames();
    assert!(bench.place("time control").bottom() > px(380.));

    // From Back: exe -> title op -> focus -> shade -> time.
    bench.keys("tab tab tab tab tab");
    bench.frames();
    let time = bench.place("time control");
    assert!(
        time.top() >= px(48.) && time.bottom() <= px(380.),
        "{time:?}"
    );
}

#[gpui::test]
fn opening_a_menu_keeps_typed_program_and_title(cx: &mut TestAppContext) {
    let mut bench = Bench::new("cond-menu-keeps-typing", SAMPLE, cx);
    bench.click_on("scope 1");
    bench.click_on("edit condition");
    // Type a program name without pressing Enter, then click the menu for Focus within one frame
    // (as with a fast click or touchpad tap where MouseDown and MouseUp arrive before redraw).
    bench.click_on("exe field");
    bench.cx.simulate_input("code.exe");
    let at = bench.place("focus control").center();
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
    bench.click_on("choice 1");
    let form = bench.form_of(0).unwrap();
    assert_eq!(form.exe, vec!["code.exe".to_string()]);
    assert_eq!(form.focused, Some(true));
}
