//! Adding a rule from a window (from the list or by clicking a window on the desktop) or from a starter condition.
use super::*;
use crate::add::describe_window_list;
use crate::model::{What, Window as DeskWindow};
use redrawn_config::settings::parse;
use std::path::Path;

const ARRAY_RULES: &str = r##"rule = [
  { match = { focused = false }, border = 1 },
  { match = { dark = false }, opacity = 0.9 },
]
[look]
radius = 20
"##;

fn win(id: i64, exe: &str, title: &str, dark: bool, focused: bool, place: [i32; 4]) -> Listed {
    Listed {
        window: id,
        exe: exe.into(),
        title: title.into(),
        dark,
        focused,
        place,
    }
}

fn report_windows(bench: &mut Bench, windows: Vec<Listed>) {
    bench.change(|state, cx| state.hear(News::Report(Report::Windows(windows)), cx));
}

fn assert_redrawn_reads(text: &str) {
    parse(text, Path::new(""), &Default::default())
        .unwrap_or_else(|err| panic!("redrawn refused config: {err:?}\n{text}"));
}

#[gpui::test]
fn a_new_rule_begins_with_its_condition(cx: &mut TestAppContext) {
    let start = "[look]\nradius = 20\n";
    let mut bench = Bench::new("add-new", start, cx);
    bench.click_on("add rule");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Condition, Scope::Rule(0))
    );
    // It is there already, for every window, and what is typed now is the program.
    assert_eq!(bench.file(), format!("{start}\n[[rule]]\nmatch = {{}}\n"));
    bench.keys("z e n . e x e enter");
    assert!(
        bench.file().ends_with("match = { exe = \"zen.exe\" }\n"),
        "{}",
        bench.file()
    );
    bench.click_on("condition back");
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Pages, Scope::Rule(0))
    );
    bench.keys("ctrl-z ctrl-z");
    assert_eq!(bench.file(), start);
    assert_eq!(
        bench.with(|s| (s.view(), s.scope())),
        (View::Pages, Scope::All)
    );

    // From the menu of a narrow panel, which is out of the way then.
    bench.cx.simulate_resize(size(px(440.), px(720.)));
    bench.frames();
    bench.click_on("scope");
    bench.click_on("add rule");
    assert_eq!(bench.with(|s| s.view()), View::Condition);
    assert!(bench.cx.debug_bounds("scope 0").is_none());

    // Not into a file with a mistake.
    let wrong = "[look]\nradius = nope\n";
    bench.cx.simulate_resize(size(px(540.), px(720.)));
    fs::write(bench.folder.join("config.toml"), wrong).unwrap();
    bench.wait(600);
    bench.click_on("add rule");
    assert_eq!(bench.file(), wrong);
}

#[gpui::test]
fn add_button_stays_in_sight_with_many_rules_empty_list_and_narrow_menu(cx: &mut TestAppContext) {
    // 1. With many rules in a short panel, the button stays outside the scrollable list and in sight.
    let mut many = String::from("[look]\nradius = 20\n");
    for i in 0..16 {
        many.push_str(&format!("\n[[rule]]\nmatch = {{ exe = \"app{i}.exe\" }}\n"));
    }
    let mut bench = Bench::new("add-btn-many", &many, cx);
    bench.cx.simulate_resize(size(px(540.), px(420.)));
    bench.frames();
    let add_before = bench.place("add from window");
    assert!(
        add_before.top() >= px(40.) && add_before.bottom() <= px(420. - 44.),
        "{add_before:?}"
    );
    // Scrolling the rule list does not move the Add button out of sight.
    let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(-400.)));
    bench.cx.simulate_event(gpui::ScrollEvent {
        position: point(px(90.), px(200.)),
        delta,
        ..Default::default()
    });
    bench.frames();
    assert_eq!(bench.place("add from window"), add_before);

    // Adding a new rule chooses it and scrolls it into sight in the list.
    bench.click_on("add from window");
    bench.click_on("preset 0");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(16));
    bench.frames();
    let new_item = bench.place("scope 17");
    let add_now = bench.place("add from window");
    assert!(
        new_item.top() >= px(40.) && new_item.bottom() <= add_now.top() + px(2.),
        "{new_item:?} {add_now:?}"
    );

    // 2. With no rules yet, the button is still there and in sight.
    drop(bench);
    let mut bench = Bench::new("add-btn-empty", "[look]\nradius = 20\n", cx);
    bench.cx.simulate_resize(size(px(540.), px(500.)));
    bench.frames();
    let add = bench.place("add from window");
    assert!(add.bottom() <= px(500. - 44.), "{add:?}");

    // 3. In a narrow panel, the button is at the end of the narrow list menu.
    bench.cx.simulate_resize(size(px(440.), px(720.)));
    bench.frames();
    assert!(bench.cx.debug_bounds("add from window").is_none());
    bench.click_on("scope");
    let all_item = bench.place("scope 0");
    let narrow_add = bench.place("add from window");
    assert!(
        narrow_add.top() >= all_item.bottom(),
        "{all_item:?} {narrow_add:?}"
    );
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    assert!(bench.cx.debug_bounds("scope 0").is_none());
}

#[gpui::test]
fn window_list_puts_front_one_first_and_choosing_in_list_adds_rule_and_undoes(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("add-list", SAMPLE, cx);
    bench.connected(vec![
        win(10, "code.exe", "main.rs", true, true, [0, 0, 1200, 800]),
        win(20, "zen.exe", "A video", true, false, [100, 50, 1100, 750]),
        win(
            30,
            "notepad.exe",
            "notes.txt",
            false,
            false,
            [200, 80, 900, 680],
        ),
    ]);
    // Start on Rule 0 and Glass so undo has to go back right there.
    bench.click_on("scope 1");
    bench.click_on("tab 1");
    assert_eq!(
        bench.with(|s| (s.scope(), s.page())),
        (Scope::Rule(0), Page::Glass)
    );

    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    // Front window (code.exe) is above the second (zen.exe), which is above the third (notepad.exe).
    let w0 = bench.place("pick window 0");
    let w1 = bench.place("pick window 1");
    let w2 = bench.place("pick window 2");
    assert!(
        w0.top() < w1.top() && w1.top() < w2.top(),
        "{w0:?} {w1:?} {w2:?}"
    );

    // Choose the second window (zen.exe, which already matches Rule 0 [unfocused] and Rule 1 [zen.exe]).
    bench.click_on("pick window 1");
    bench.place("matched rule 0");
    bench.place("matched rule 1");

    // Clicking "Another window" goes back to the list of windows.
    bench.click_on("add again");
    bench.place("pick window 0");

    // Choose the first window (code.exe, matches no existing rule since it is focused).
    bench.click_on("pick window 0");
    assert!(bench.cx.debug_bounds("matched rule 0").is_none());
    bench.click_on("add confirm");

    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);
    let saved = bench.file();
    assert_redrawn_reads(&saved);
    assert!(saved.contains("match = { exe = \"code.exe\" }"), "{saved}");

    // Undo removes the new rule and goes back to where the user was (Rule 0, Glass).
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), SAMPLE);
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
    assert_eq!(
        bench.with(|s| (s.scope(), s.page())),
        (Scope::Rule(0), Page::Glass)
    );

    // Redo restores the rule and chooses it again.
    bench.keys("ctrl-y");
    assert_eq!(bench.file(), saved);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));

    // Clicking an already-matching rule link jumps straight to that rule.
    bench.click_on("add from window");
    bench.click_on("pick window 1");
    bench.click_on("matched rule 1");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
}

#[gpui::test]
fn desktop_click_chooses_newly_focused_window_without_taking_focus(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-desktop-click", SAMPLE, cx);
    let code_focused = win(10, "code.exe", "main.rs", true, true, [0, 0, 1000, 700]);
    let code_unfocused = win(10, "code.exe", "main.rs", true, false, [0, 0, 1000, 700]);
    let zen_unfocused = win(20, "zen.exe", "Docs", true, false, [50, 50, 1050, 750]);
    let zen_focused = win(20, "zen.exe", "Docs", true, true, [50, 50, 1050, 750]);

    // Window 10 was already focused before the panel opened.
    bench.connected(vec![code_focused.clone(), zen_unfocused.clone()]);
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    // Must not take the pre-existing focused window by itself while active.
    assert!(bench.cx.debug_bounds("add confirm").is_none());

    // Panel becomes inactive (user clicked on the desktop).
    bench.asked.borrow_mut().clear();
    bench.cx.deactivate_window();
    // Asked redrawn immediately, and again after 150 ms.
    let lists = |bench: &Bench| {
        bench
            .asked
            .borrow()
            .iter()
            .filter(|a| matches!(a, Ask::List))
            .count()
    };
    assert!(lists(&bench) >= 1);
    bench.wait(160);
    assert!(lists(&bench) >= 2);

    // First report still shows the old focused window: must not be taken.
    report_windows(
        &mut bench,
        vec![code_focused.clone(), zen_unfocused.clone()],
    );
    assert!(bench.cx.debug_bounds("add confirm").is_none());

    // Reports with a window of the panel or redrawn itself as focused: ignored.
    report_windows(
        &mut bench,
        vec![
            win(
                99,
                "redrawn-gui.exe",
                "redrawn",
                true,
                true,
                [0, 0, 540, 720],
            ),
            code_unfocused.clone(),
            zen_unfocused.clone(),
        ],
    );
    assert!(bench.cx.debug_bounds("add confirm").is_none());
    report_windows(
        &mut bench,
        vec![
            win(98, "redrawn.exe", "", true, true, [0, 0, 1920, 1080]),
            code_unfocused.clone(),
            zen_unfocused.clone(),
        ],
    );
    assert!(bench.cx.debug_bounds("add confirm").is_none());

    // Now the newly clicked desktop window (zen.exe) arrives as focused within 1 second.
    bench.wait(150);
    report_windows(
        &mut bench,
        vec![zen_focused.clone(), code_unfocused.clone()],
    );
    // Chosen! And the panel did NOT steal focus back.
    bench.place("add confirm");
    assert!(!bench.cx.update(|window, _| window.is_window_active()));

    // Confirming writes the rule for zen.exe.
    bench.cx.update(|window, _| window.activate_window());
    bench.click_on("add confirm");
    let saved = bench.file();
    assert_redrawn_reads(&saved);
    assert!(saved.contains("match = { exe = \"zen.exe\" }"), "{saved}");
}

/// While the panel has the focus, redrawn says that the window before it has it. So nothing changes in what it tells.
#[gpui::test]
fn the_window_that_was_used_last_can_be_clicked_too(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-same-window", SAMPLE, cx);
    let all = vec![
        win(10, "code.exe", "main.rs", true, true, [0, 0, 1000, 700]),
        win(20, "zen.exe", "Docs", true, false, [50, 50, 1050, 750]),
    ];
    bench.connected(all.clone());
    bench.click_on("add from window");
    bench.cx.deactivate_window();
    // Something else has been clicked, such as the taskbar, which the list does not have.
    bench.wait(160);
    report_windows(&mut bench, all.clone());
    assert!(bench.cx.debug_bounds("add confirm").is_none());
    crate::add::FRONT.set(Some(10));
    bench.wait(160);
    report_windows(&mut bench, all);
    bench.place("add confirm");
    bench.click_on("add confirm");
    let saved = bench.file();
    assert!(saved.contains("match = { exe = \"code.exe\" }"), "{saved}");
}

#[gpui::test]
fn desktop_click_chooses_nothing_after_one_second(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-timeout", SAMPLE, cx);
    let code_focused = win(10, "code.exe", "main.rs", true, true, [0, 0, 1000, 700]);
    let code_unfocused = win(10, "code.exe", "main.rs", true, false, [0, 0, 1000, 700]);
    let zen_unfocused = win(20, "zen.exe", "Docs", true, false, [50, 50, 1050, 750]);
    let zen_focused = win(20, "zen.exe", "Docs", true, true, [50, 50, 1050, 750]);

    bench.connected(vec![code_focused.clone(), zen_unfocused.clone()]);
    bench.click_on("add from window");
    bench.cx.deactivate_window();

    // Wait over 1 second (e.g. user clicked the taskbar or desktop background).
    bench.wait(300);
    report_windows(
        &mut bench,
        vec![code_unfocused.clone(), zen_unfocused.clone()],
    );
    assert!(bench.cx.debug_bounds("add confirm").is_none());
    bench.wait(800);

    // After 1 second has elapsed, a later focus change on the desktop is NOT taken.
    report_windows(&mut bench, vec![zen_focused, code_unfocused]);
    assert!(bench.cx.debug_bounds("add confirm").is_none());
    bench.place("pick window 0");
}

#[gpui::test]
fn every_choice_combination_is_written_as_redrawn_reads_it(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-formats", "[look]\nradius = 12\n", cx);
    let plain_title = "Docs - Main";
    let special_title = "Say \"hi\" \\ test";
    bench.connected(vec![
        win(1, "code.exe", plain_title, true, true, [0, 0, 1000, 700]),
        win(2, "zen.exe", special_title, true, true, [0, 0, 1000, 700]),
        win(3, "notepad.exe", "", false, false, [10, 10, 500, 400]),
    ]);

    let cases: &[(&str, &str, &str)] = &[
        ("by exe", "when always", r#"match = { exe = "code.exe" }"#),
        (
            "by exe",
            "when focus",
            r#"match = { exe = "code.exe", focused = true }"#,
        ),
        (
            "by exe",
            "when no focus",
            r#"match = { exe = "code.exe", focused = false }"#,
        ),
        (
            "by title",
            "when always",
            r#"match = { exe = "code.exe", title = "Docs - Main" }"#,
        ),
        (
            "by title",
            "when focus",
            r#"match = { exe = "code.exe", title = "Docs - Main", focused = true }"#,
        ),
        (
            "by title",
            "when no focus",
            r#"match = { exe = "code.exe", title = "Docs - Main", focused = false }"#,
        ),
    ];

    for (by, when, expected) in cases {
        bench.click_on("add from window");
        bench.click_on("pick window 0");
        bench.click_on(by);
        bench.click_on(when);
        bench.click_on("add confirm");
        let saved = bench.file();
        assert_redrawn_reads(&saved);
        assert!(saved.contains(expected), "{by}/{when}: {saved}");
        let last = bench.with(|s| s.model().rule_count() - 1);
        let matches = bench.with(|s| {
            s.model()
                .rules_for(&s.desk().windows[0], 14)
                .contains(&last)
        });
        assert_eq!(matches, *when != "when no focus", "{by}/{when}");
    }

    // A title with quotes and backslashes round-trips through TOML and matches the window.
    bench.click_on("add from window");
    bench.click_on("pick window 1");
    bench.click_on("by title");
    bench.click_on("add confirm");
    let saved = bench.file();
    assert_redrawn_reads(&saved);
    let doc: toml_edit::DocumentMut = saved.parse().unwrap();
    let last = bench.with(|s| s.model().rule_count() - 1);
    assert_eq!(
        doc["rule"][last]["match"]["title"].as_str(),
        Some(special_title),
        "{saved}"
    );
    assert!(bench.with(|s| {
        s.model()
            .rules_for(&s.desk().windows[1], 14)
            .contains(&last)
    }));

    // Untitled window offers only the program choice (no empty title written).
    bench.click_on("add from window");
    bench.click_on("pick window 2");
    bench.place("by exe");
    assert!(bench.cx.debug_bounds("by title").is_none());
    bench.click_on("when no focus");
    bench.click_on("add confirm");
    let saved = bench.file();
    assert_redrawn_reads(&saved);
    assert!(
        saved.contains(r#"match = { exe = "notepad.exe", focused = false }"#),
        "{saved}"
    );
    assert!(!saved.contains("title = \"\""), "{saved}");
}

#[gpui::test]
fn several_windows_of_one_program_and_untitled_windows_are_told_apart(cx: &mut TestAppContext) {
    let bench = Bench::new("add-disambiguate", SAMPLE, cx);
    let make = |id, exe: &str, title: &str, dark, focused, place| DeskWindow {
        id,
        exe: exe.into(),
        title: title.into(),
        dark,
        focused,
        place,
    };
    let all = [
        make(1, "code.exe", "main.rs", true, true, [0, 0, 1000, 700]),
        make(2, "code.exe", "lib.rs", true, false, [0, 0, 1000, 700]),
        make(3, "zen.exe", "New Tab", true, true, [0, 0, 1000, 700]),
        make(4, "zen.exe", "New Tab", false, false, [0, 0, 1000, 700]),
        make(5, "notepad.exe", "", false, false, [0, 0, 800, 600]),
        make(6, "notepad.exe", "", false, false, [300, 100, 1100, 700]),
        make(7, "term.exe", "", true, false, [0, 0, 0, 0]),
        make(8, "term.exe", "", true, false, [0, 0, 0, 0]),
    ];
    let refs: Vec<&DeskWindow> = all.iter().collect();
    let labels = bench.cx.update(|_, cx| describe_window_list(&refs, cx));
    assert_eq!(labels.len(), 8);
    // Different titles of one program stay clean.
    assert_eq!(
        (labels[0].title.as_ref(), labels[0].details.as_ref()),
        ("main.rs", "code.exe")
    );
    assert_eq!(
        (labels[1].title.as_ref(), labels[1].details.as_ref()),
        ("lib.rs", "code.exe")
    );
    // Same title: told apart by focus and dark/light.
    assert_ne!(labels[2].details, labels[3].details);
    assert!(labels[2].details.contains("With focus") && labels[2].details.contains("Dark"));
    assert!(labels[3].details.contains("Light"));
    // Two untitled windows of same program & size: told apart by position.
    assert!(labels[4].untitled && labels[5].untitled);
    assert_eq!(labels[4].title, "No title");
    assert!(labels[4].details.contains("800×600") && labels[4].details.contains("(0, 0)"));
    assert!(labels[5].details.contains("800×600") && labels[5].details.contains("(300, 100)"));
    // Completely identical metadata: numbered #1, #2.
    assert!(labels[6].details.contains("#1"), "{:?}", labels[6]);
    assert!(labels[7].details.contains("#2"), "{:?}", labels[7]);
    // Every accessible label is distinct.
    let unique: std::collections::HashSet<_> =
        labels.iter().map(|l| l.accessible.as_ref()).collect();
    assert_eq!(unique.len(), 8, "{labels:?}");
}

#[gpui::test]
fn the_three_presets_without_a_window_work(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-presets", "[look]\nradius = 12\n", cx);
    bench.connected(vec![]);

    let expected = [
        r#"match = { focused = false }"#,
        r#"match = { dark = false }"#,
        r#"match = "hour >= 21 || hour < 6""#,
    ];
    for (i, want) in expected.iter().enumerate() {
        bench.click_on("add from window");
        let preset = match i {
            0 => "preset 0",
            1 => "preset 1",
            _ => "preset 2",
        };
        bench.click_on(preset);
        assert_eq!(bench.with(|s| s.view()), View::Pages);
        assert_eq!(bench.with(|s| s.scope()), Scope::Rule(i));
        let saved = bench.file();
        assert_redrawn_reads(&saved);
        assert!(saved.contains(want), "preset {i}: {saved}");
    }
}

#[gpui::test]
fn without_redrawn_shows_start_button_and_still_offers_the_three_presets(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-no-redrawn", "[look]\nradius = 12\n", cx);
    bench.change(|state, cx| {
        state.reach.start = || Start::Started;
        state.hear(News::Gone(Why::NotRunning), cx);
    });

    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    assert!(bench.cx.debug_bounds("pick window 0").is_none());
    // The three starter conditions are still available.
    bench.place("preset 0");
    bench.place("preset 1");
    bench.place("preset 2");

    // A preset still adds a rule even without redrawn running.
    bench.click_on("preset 2");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert!(bench.file().contains(r#"match = "hour >= 21 || hour < 6""#));
}

#[gpui::test]
fn a_file_with_a_mistake_is_not_said_to_have_no_rules(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-none", "[look]\nradius = 12\n", cx);
    bench.place("no rules");
    drop(bench);
    let broken = "[look]\nradius = nope\n\n[[rule]]\nmatch = { dark = true }\nborder = 0\n";
    let mut bench = Bench::new("add-none-broken", broken, cx);
    assert!(bench.with(|s| s.is_locked()));
    assert!(bench.cx.debug_bounds("no rules").is_none());
}

#[gpui::test]
fn locked_panel_cannot_add_rules(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-locked", SAMPLE, cx);
    let broken = "[look]\nradius = nope\n";
    fs::write(bench.folder.join("config.toml"), broken).unwrap();
    bench.wait(600);
    assert!(bench.with(|s| s.is_locked()));

    // Add button in wide list is disabled and does nothing.
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.file(), broken);

    // If the file breaks while already on the Add page, presets and Add rule are disabled.
    fs::write(bench.folder.join("config.toml"), SAMPLE).unwrap();
    bench.wait(600);
    bench.connected(vec![win(
        1,
        "code.exe",
        "main.rs",
        true,
        true,
        [0, 0, 800, 600],
    )]);
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    fs::write(bench.folder.join("config.toml"), broken).unwrap();
    bench.wait(600);
    bench.click_on("preset 0");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    assert_eq!(bench.file(), broken);
    bench.click_on("pick window 0");
    bench.click_on("add confirm");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    assert_eq!(bench.file(), broken);
    // Back still works so the user is never stuck.
    bench.click_on("add back");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
}

#[gpui::test]
fn array_rules_refuse_adding_with_same_sentence_and_lose_nothing(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-array", ARRAY_RULES, cx);
    bench.connected(vec![win(
        1,
        "code.exe",
        "main.rs",
        true,
        true,
        [0, 0, 800, 600],
    )]);

    bench.click_on("add from window");
    bench.click_on("pick window 0");
    bench.click_on("add confirm");
    assert!(bench.with(|s| s.rule_form_refused()));
    bench.place("rule form");
    assert_eq!(bench.file(), ARRAY_RULES);
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
    let spoken = bench.with(|s| s.announcement().map(|(_, t)| t.to_string()));
    assert_eq!(
        spoken.as_deref(),
        Some(
            "Rules written as rule = [...] cannot be moved, duplicated or deleted here; write them as [[rule]] instead."
        )
    );

    // Preset also refuses cleanly without touching the file.
    bench.click_on("add again");
    bench.click_on("preset 0");
    assert_eq!(bench.file(), ARRAY_RULES);
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
}

#[gpui::test]
fn escape_and_back_leave_the_add_page(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-esc-back", SAMPLE, cx);
    bench.connected(vec![win(
        1,
        "code.exe",
        "main.rs",
        true,
        true,
        [0, 0, 800, 600],
    )]);

    // Back from step 1.
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    bench.click_on("add back");
    assert_eq!(bench.with(|s| s.view()), View::Pages);

    // Esc from step 1.
    bench.click_on("add from window");
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);

    // Esc from step 2 (after picking a window).
    bench.click_on("add from window");
    bench.click_on("pick window 0");
    bench.place("add confirm");
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);

    // Back from step 2.
    bench.click_on("add from window");
    bench.click_on("pick window 0");
    bench.click_on("add back");
    assert_eq!(bench.with(|s| s.view()), View::Pages);

    // In narrow mode, Esc closes the open list menu first before leaving Add.
    bench.cx.simulate_resize(size(px(440.), px(720.)));
    bench.frames();
    bench.click_on("scope");
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    bench.click_on("scope");
    bench.place("scope 0");
    bench.keys("escape");
    assert!(bench.cx.debug_bounds("scope 0").is_none());
    assert_eq!(bench.with(|s| s.view()), View::Add);
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.file(), SAMPLE);
}

#[gpui::test]
fn adding_a_rule_works_with_keys_only(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-keys-only", "[look]\nradius = 12\n", cx);
    bench.connected(vec![win(
        1,
        "code.exe",
        "main.rs",
        true,
        true,
        [0, 0, 900, 600],
    )]);

    // Starts on the list -> Tab past "Add rule" to "From a window…" -> Enter.
    bench.keys("tab tab");
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Add);

    // Back has focus -> Tab to the first window -> Enter to pick it.
    bench.keys("tab");
    bench.press("enter");
    bench.frames();
    bench.place("add confirm");

    // Focus is on "All windows of code.exe" -> Down selects "Only those titled 'main.rs'".
    bench.keys("down");
    bench.frames();
    // Tab to "When" radio group -> Right selects "With focus".
    bench.keys("tab");
    bench.frames();
    bench.keys("right");
    bench.frames();
    // Tab to "Add this rule" -> Enter.
    bench.keys("tab");
    bench.press("enter");

    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    let saved = bench.file();
    assert_redrawn_reads(&saved);
    assert!(
        saved.contains(r#"match = { exe = "code.exe", title = "main.rs", focused = true }"#),
        "{saved}"
    );

    // Narrow panel with keys only: open scope menu, Tab to From a window…, Enter, add preset.
    bench.cx.simulate_resize(size(px(440.), px(720.)));
    bench.frames();
    bench.click_on("scope");
    bench.keys("tab tab");
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    // Esc returns focus to the narrow scope button; from there everything works with keys alone.
    bench.keys("escape");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    bench.press("enter");
    bench.keys("tab tab");
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    // Back -> window 0 -> preset 0 -> Enter.
    bench.keys("tab tab");
    bench.press("enter");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
}

#[gpui::test]
fn add_page_speaks_both_languages(cx: &mut TestAppContext) {
    let mut bench = Bench::new("add-languages", SAMPLE, cx);
    bench.connected(vec![
        win(1, "code.exe", "", true, false, [0, 0, 0, 0]),
        win(2, "code.exe", "", true, false, [0, 0, 0, 0]),
    ]);
    assert_eq!(
        bench.cx.update(|_, cx| crate::names::what(What::Added, cx)),
        Some("Add rule".into())
    );
    bench.click_on("add from window");
    bench.click_on("preset 2");
    assert_eq!(
        bench
            .with(|s| s.announcement().map(|(_, t)| t.to_string()))
            .as_deref(),
        Some("Added “21:00 to 6:00”")
    );

    // Switch to Traditional Chinese.
    bench
        .cx
        .update(|_, cx| words::speak(crate::model::Language::TraditionalChinese, cx));
    bench.cx.run_until_parked();
    assert_eq!(
        bench.cx.update(|_, cx| crate::names::what(What::Added, cx)),
        Some("新增規則".into())
    );
    let labels = bench.cx.update(|_, cx| {
        let state = bench.state.read(cx);
        let refs: Vec<&DeskWindow> = state.desk().windows.iter().collect();
        describe_window_list(&refs, cx)
    });
    assert_eq!(labels[0].title, "沒有標題");
    assert!(labels[0].details.contains("第 1 個"), "{:?}", labels[0]);
    assert!(labels[1].details.contains("第 2 個"), "{:?}", labels[1]);

    bench.click_on("add from window");
    bench.click_on("preset 0");
    assert_eq!(
        bench
            .with(|s| s.announcement().map(|(_, t)| t.to_string()))
            .as_deref(),
        Some("已新增「沒有焦點」")
    );
}

#[gpui::test]
fn narrow_panel_with_200_percent_text_lays_out_add_page_without_overlapping(
    cx: &mut TestAppContext,
) {
    let mut bench = Bench::new("add-narrow-200", SAMPLE, cx);
    bench.connected(vec![
        win(
            1,
            "code.exe",
            "A very long window title that wraps on narrow screens",
            true,
            true,
            [0, 0, 1200, 800],
        ),
        win(2, "notepad.exe", "", false, false, [50, 50, 850, 650]),
    ]);
    bench.cx.update(|_, cx| {
        let mut theme = theme::theme(cx);
        theme.text_scale = 2.;
        theme::set(theme, cx);
    });
    bench.cx.simulate_resize(size(px(360.), px(720.)));
    bench.frames();

    // Narrow list menu has Add from a window… below the rules without overlapping.
    bench.click_on("scope");
    let first_scope = bench.place("scope 0");
    let add_btn = bench.place("add from window");
    assert!(
        first_scope.bottom() <= add_btn.top() + px(1.),
        "{first_scope:?} {add_btn:?}"
    );
    assert!(
        add_btn.left() >= px(0.) && add_btn.right() <= px(360.),
        "{add_btn:?}"
    );

    // Step 1 on Add page: scope button, back, windows, and presets do not overlap.
    bench.click_on("add from window");
    bench.frames();
    let scope_btn = bench.place("scope");
    let back = bench.place("add back");
    let w0 = bench.place("pick window 0");
    let w1 = bench.place("pick window 1");
    let p0 = bench.place("preset 0");
    let p2 = bench.place("preset 2");
    assert!(
        scope_btn.bottom() <= back.top() + px(2.),
        "{scope_btn:?} {back:?}"
    );
    assert!(back.bottom() <= w0.top() + px(2.), "{back:?} {w0:?}");
    assert!(w0.bottom() <= w1.top() + px(2.), "{w0:?} {w1:?}");
    assert!(w1.bottom() <= p0.top() + px(2.), "{w1:?} {p0:?}");
    assert!(p0.bottom() <= p2.top() + px(2.), "{p0:?} {p2:?}");
    assert!(w0.right() <= px(360.), "{w0:?}");

    // Step 2 on Add page: chosen window, radios and primary button stack cleanly and fit width.
    bench.click_on("pick window 0");
    bench.frames();
    let again = bench.place("add again");
    let by_exe = bench.place("by exe");
    let by_title = bench.place("by title");
    let when_always = bench.place("when always");
    let confirm = bench.place("add confirm");
    assert!(
        again.bottom() <= by_exe.top() + px(2.),
        "{again:?} {by_exe:?}"
    );
    assert!(
        by_exe.bottom() <= by_title.top() + px(2.),
        "{by_exe:?} {by_title:?}"
    );
    assert!(
        by_title.bottom() <= when_always.top() + px(2.),
        "{by_title:?} {when_always:?}"
    );
    assert!(
        when_always.bottom() <= confirm.top() + px(2.),
        "{when_always:?} {confirm:?}"
    );
    assert!(confirm.right() <= px(360.), "{confirm:?}");

    // Also works with Traditional Chinese at 200% text.
    bench
        .cx
        .update(|_, cx| words::speak(crate::model::Language::TraditionalChinese, cx));
    bench.frames();
    let confirm_zh = bench.place("add confirm");
    assert!(confirm_zh.right() <= px(360.), "{confirm_zh:?}");
}
