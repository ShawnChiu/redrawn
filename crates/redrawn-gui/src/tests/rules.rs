//! Reordering, duplicating and deleting rules in the list and the More menu.
use super::*;
use crate::model::What;

const RULES: &str = r##"# Top comment
[look]
radius = 20

# First rule comment
[[rule]]
match = { focused = false }
border = 1
# trailing comment of first

# Second rule comment
[[rule]]
match = { exe = ["zen.exe", "photos.exe"] }
radius = 12

# Third rule comment
[[rule]]
match = { dark = false }
opacity = 0.9
"##;

const ARRAY_RULES: &str = r##"rule = [
  { match = { focused = false }, border = 1 },
  { match = { dark = false }, opacity = 0.9 },
]
[look]
radius = 20
"##;

impl Bench<'_> {
    fn focused_id(&mut self) -> String {
        self.cx
            .update(|window, cx| window.focused(cx).map(|focus| format!("{focus:?}")))
            .expect("something has the focus")
    }

    fn rule_names(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| {
            let state = self.state.read(cx);
            state
                .model()
                .rules()
                .iter()
                .map(|info| crate::names::rule(&info.name, cx).to_string())
                .collect()
        })
    }

    fn spoken(&mut self) -> Option<String> {
        self.with(|state| state.announcement().map(|(_, text)| text.to_string()))
    }

    fn drag_rule_to(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        for step in 1..=6 {
            let at = from + (to - from) * (step as f32 / 6.);
            self.cx.simulate_mouse_move(at, left, none);
        }
        self.cx.run_until_parked();
    }

    fn drop_rule_at(&mut self, at: Point<Pixels>) {
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.cx.run_until_parked();
    }

    pub(super) fn set_readonly(&self, readonly: bool) {
        let file = self.folder.join("config.toml");
        let mut rights = fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(readonly);
        fs::set_permissions(&file, rights).unwrap();
    }
}

#[gpui::test]
fn the_rule_that_wins_is_on_top(cx: &mut TestAppContext) {
    let text = "[[rule]]\nmatch = 'dark || exe.startsWith(\"a\")'\nradius = 4\n\n[[rule]]\nmatch = 'dark || exe.startsWith(\"b\")'\nradius = 8\n";
    let mut bench = Bench::new("rules-order", text, cx);
    let tops = |bench: &mut Bench, all: &[&'static str]| -> Vec<Pixels> {
        all.iter().map(|&name| bench.place(name).top()).collect()
    };
    assert!(tops(&mut bench, &["scope 0", "scope 2", "scope 1"]).is_sorted());

    // Without a name of its own, a rule is called by its place in the list.
    let called = |bench: &mut Bench, i| {
        let state = bench.state.clone();
        let cx = &mut bench.cx;
        cx.update(|_, cx| crate::names::called(i, state.read(cx), cx))
    };
    assert_eq!(called(&mut bench, 1), "Rule 1");
    assert_eq!(called(&mut bench, 0), "Rule 2");

    // A new one wins over all others: it comes last in the file, and is on top here.
    bench.click_on("add rule");
    bench.frames();
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
    assert!(tops(&mut bench, &["scope 0", "scope 3", "scope 2", "scope 1"]).is_sorted());
    assert!(bench.text().starts_with(text), "{}", bench.text());
}

#[gpui::test]
fn dragging_a_rule_up_and_down_moves_it_with_comments_and_writes_once(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-drag", RULES, cx);
    let r0 = bench.place("scope 1");
    let r2 = bench.place("scope 3");

    // Moving less than 4 DIP is still a click that chooses the rule, not a drag.
    let small = r0.center() + point(px(0.), px(3.));
    bench
        .cx
        .simulate_mouse_down(r0.center(), MouseButton::Left, Modifiers::default());
    bench
        .cx
        .simulate_mouse_move(small, MouseButton::Left, Modifiers::default());
    bench.cx.run_until_parked();
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(small);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.previews(), 0);

    // Drag rule 0, which is at the bottom, up past the last one of the file.
    let end = point(r2.center().x, r2.top() + px(4.));
    bench.drag_rule_to(r0.center(), end);
    let line = bench.place("drop line");
    assert!(line.top() <= r2.center().y, "{line:?} {r2:?}");
    // Nothing is written to disk while dragging, even after waiting.
    bench.wait(1000);
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.previews(), 0);

    bench.drop_rule_at(end);
    assert!(bench.cx.debug_bounds("drop line").is_none());
    assert_eq!(bench.previews(), 1);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
    assert_eq!(
        bench.rule_names(),
        ["zen.exe and 1 more", "Light windows", "Without focus"]
    );
    assert_eq!(
        bench.spoken().as_deref(),
        Some("“Without focus” is now 1 of 3")
    );

    // Comments moved along with their rule.
    let after_up = bench.file();
    let zen_at = after_up.find("# Second rule comment").unwrap();
    let light_at = after_up.find("# Third rule comment").unwrap();
    let first_at = after_up.find("# First rule comment").unwrap();
    let trailing_at = after_up.find("# trailing comment of first").unwrap();
    assert!(
        zen_at < light_at && light_at < first_at && first_at < trailing_at,
        "{after_up}"
    );

    // Drag the same rule back down to the bottom.
    let r0_now = bench.place("scope 1");
    let r2_now = bench.place("scope 3");
    let bottom = point(r0_now.center().x, r0_now.bottom() - px(4.));
    bench.drag_rule_to(r2_now.center(), bottom);
    let line = bench.place("drop line");
    assert!(line.top() >= r0_now.center().y, "{line:?} {r0_now:?}");
    assert_eq!(bench.file(), after_up);

    bench.drop_rule_at(bottom);
    assert_eq!(bench.previews(), 2);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.file(), RULES);
    assert_eq!(
        bench.spoken().as_deref(),
        Some("“Without focus” is now 3 of 3")
    );

    // Each drag is one step to undo.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), after_up);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
}

#[gpui::test]
fn a_drag_that_ends_where_it_began_writes_nothing(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-noop-drag", RULES, cx);
    bench.click_on("scope 3");
    let top = bench.place("scope 3");
    let middle = bench.place("scope 2");
    let bottom = bench.place("scope 1");

    // Make the file read-only so any write attempt would surface as Trouble::NotSaved.
    bench.set_readonly(true);
    let (left, none) = (MouseButton::Left, Modifiers::default());

    // Drag down past 4 DIP, then back to the slot right above the rule.
    bench.cx.simulate_mouse_down(top.center(), left, none);
    bench.cx.simulate_mouse_move(bottom.center(), left, none);
    let back_above = point(top.center().x, top.top() + px(4.));
    bench.cx.simulate_mouse_move(back_above, left, none);
    bench.cx.run_until_parked();
    bench.place("drop line");
    bench.drop_rule_at(back_above);
    assert_eq!(bench.with(|s| s.trouble()), None);
    assert_eq!(bench.previews(), 0);
    assert!(bench.with(|s| s.model().undoes().is_none()));

    // Drag to the slot right below the rule, which is the same place.
    let right_below = point(middle.center().x, middle.top() + px(4.));
    bench.drag_rule_to(top.center(), right_below);
    bench.place("drop line");
    bench.drop_rule_at(right_below);
    assert_eq!(bench.with(|s| s.trouble()), None);
    assert_eq!(bench.previews(), 0);
    assert!(bench.with(|s| s.model().undoes().is_none()));

    bench.set_readonly(false);
    assert_eq!(bench.file(), RULES);
}

#[gpui::test]
fn escape_cancels_a_rule_drag_and_puts_it_back(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-esc", RULES, cx);
    let top = bench.place("scope 3");
    let bottom = bench.place("scope 1");
    let end = point(bottom.center().x, bottom.bottom() - px(4.));

    // Even when focus was elsewhere (on a tab), Esc cancels the drag.
    bench.click_on("tab 1");
    bench.drag_rule_to(top.center(), end);
    bench.place("drop line");
    bench.keys("escape");
    bench.cx.run_until_parked();
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(end);

    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.previews(), 0);
    assert!(bench.with(|s| s.model().undoes().is_none()));
    assert_eq!(
        bench.rule_names(),
        ["Without focus", "zen.exe and 1 more", "Light windows"]
    );
}

#[gpui::test]
fn dragging_near_the_edge_of_a_long_list_scrolls_it(cx: &mut TestAppContext) {
    let mut text = String::from("[look]\nradius = 20\n");
    for i in 0..14 {
        text.push_str(&format!("\n[[rule]]\nmatch = {{ exe = \"app{i}.exe\" }}\n"));
    }
    let mut bench = Bench::new("rules-edge-scroll", &text, cx);
    bench.cx.simulate_resize(size(px(540.), px(420.)));
    bench.frames();

    let first = bench.place("scope 14");
    let top_before = first.top();
    // Near the bottom of the list, just above the 44 DIP footer.
    let near_bottom = point(first.center().x, px(420. - 44. - 16.));
    bench.drag_rule_to(first.center(), near_bottom);
    bench.wait(250);
    bench.frames();
    assert!(
        bench.place("scope 14").top() < top_before - px(30.),
        "list did not scroll down while dragging near its bottom edge"
    );
    bench.drop_rule_at(near_bottom);
    assert_ne!(bench.rule_names()[13], "app13.exe");
}

#[gpui::test]
fn alt_up_and_down_move_the_rule_and_keep_focus_on_it(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-alt", RULES, cx);
    bench.click_on("scope 1");
    let focus = bench.focused_id();

    // At the bottom end, Alt+Down does nothing.
    bench.keys("alt-down");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.previews(), 0);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.focused_id(), focus);

    // Move up twice, keeping focus on the moved rule each time.
    bench.keys("alt-up");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(bench.focused_id(), focus);
    assert_eq!(
        bench.rule_names(),
        ["zen.exe and 1 more", "Without focus", "Light windows"]
    );
    assert_eq!(
        bench.spoken().as_deref(),
        Some("“Without focus” is now 2 of 3")
    );

    bench.keys("alt-up");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
    assert_eq!(bench.focused_id(), focus);
    assert_eq!(
        bench.rule_names(),
        ["zen.exe and 1 more", "Light windows", "Without focus"]
    );
    assert!(bench.file().contains("# First rule comment"));
    assert!(bench.file().contains("# trailing comment of first"));

    // At the top end, Alt+Up does nothing.
    let at_top = bench.file();
    let previews = bench.previews();
    bench.keys("alt-up");
    assert_eq!(bench.file(), at_top);
    assert_eq!(bench.previews(), previews);
    assert_eq!(bench.focused_id(), focus);

    // Move back down and verify undo.
    bench.keys("alt-down");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(bench.focused_id(), focus);
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), at_top);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));
}

#[gpui::test]
fn delete_chooses_the_next_rule_and_undo_restores_rule_and_choice(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-delete", RULES, cx);

    // Deleting the rule at the bottom chooses the one above it (formerly rule 1).
    bench.click_on("scope 1");
    bench.keys("delete");
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.rule_names(), ["zen.exe and 1 more", "Light windows"]);
    assert_eq!(bench.own("radius"), number(12.));
    assert_eq!(bench.spoken().as_deref(), Some("Deleted “Without focus”"));

    // Undo brings back both the deleted rule and the choice on it.
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.own("border"), number(1.));

    // Deleting any other chooses the one below it, and undo chooses the deleted one again.
    bench.click_on("scope 2");
    bench.keys("delete");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.rule_names(), ["Without focus", "Light windows"]);
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));

    bench.click_on("scope 3");
    bench.keys("delete");
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(bench.rule_names(), ["Without focus", "zen.exe and 1 more"]);
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(2));

    // Deleting the only rule falls back to All windows, and undo restores both.
    drop(bench);
    let single = "[look]\nradius = 20\n\n[[rule]]\nmatch = { focused = false }\nborder = 1\n";
    let mut bench = Bench::new("rules-delete-only", single, cx);
    bench.click_on("scope 1");
    bench.keys("delete");
    assert_eq!(bench.with(|s| s.model().rule_count()), 0);
    assert_eq!(bench.with(|s| s.scope()), Scope::All);
    bench.keys("ctrl-z");
    assert_eq!(bench.file(), single);
    assert_eq!(bench.with(|s| s.model().rule_count()), 1);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
}

#[gpui::test]
fn duplicate_copies_the_rule_and_undoes_in_one_step(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-copy", RULES, cx);
    bench.click_on("scope 1");
    bench.click_on("More");
    bench.click_on("choice 2");

    assert_eq!(bench.with(|s| s.model().rule_count()), 4);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(bench.own("border"), number(1.));
    assert_eq!(
        bench.rule_names(),
        [
            "Without focus",
            "Without focus",
            "zen.exe and 1 more",
            "Light windows"
        ]
    );
    assert_eq!(
        bench.spoken().as_deref(),
        Some("Duplicated “Without focus”")
    );

    bench.keys("ctrl-z");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    bench.keys("ctrl-y");
    assert_eq!(bench.with(|s| s.model().rule_count()), 4);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
}

#[gpui::test]
fn ends_of_the_list_disable_impossible_moves(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-ends", RULES, cx);

    // On All windows, the More menu only has "Leave as Windows draws them".
    bench.click_on("More");
    bench.place("choice 0");
    assert!(bench.cx.debug_bounds("choice 1").is_none());
    bench.keys("escape");

    // On the rule at the bottom, Move down (choice 4) is disabled and does nothing.
    bench.click_on("scope 1");
    bench.click_on("More");
    bench.click_on("choice 4");
    assert_eq!(bench.file(), RULES);
    assert_eq!(bench.previews(), 0);
    // Still open because clicking a disabled item does nothing; Move up (choice 3) works.
    bench.click_on("choice 3");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));

    // On the rule on top, Move up (choice 3) is disabled and does nothing.
    bench.click_on("scope 3");
    let before = bench.file();
    let previews = bench.previews();
    bench.click_on("More");
    bench.click_on("choice 3");
    assert_eq!(bench.file(), before);
    assert_eq!(bench.previews(), previews);
    bench.keys("escape");

    // With only one rule, both Move up and Move down are disabled and drag does not start.
    drop(bench);
    let single = "[look]\nradius = 20\n\n[[rule]]\nmatch = { focused = false }\nborder = 1\n";
    let mut bench = Bench::new("rules-single", single, cx);
    bench.click_on("scope 1");
    bench.click_on("More");
    bench.click_on("choice 3");
    bench.click_on("choice 4");
    assert_eq!(bench.file(), single);
    assert_eq!(bench.previews(), 0);
    bench.keys("escape");

    let r0 = bench.place("scope 1");
    bench.drag_rule_to(r0.center(), r0.center() + point(px(0.), px(40.)));
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(r0.center() + point(px(0.), px(40.)));
    assert_eq!(bench.file(), single);
}

#[gpui::test]
fn rules_as_an_array_say_why_they_cannot_be_changed_here(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-array", ARRAY_RULES, cx);
    assert!(!bench.with(|s| s.rule_form_refused()));
    assert!(bench.cx.debug_bounds("rule form").is_none());

    // Trying to move, duplicate, delete or drag refuses without touching the file and shows why.
    bench.click_on("scope 1");
    bench.keys("alt-up");
    assert!(bench.with(|s| s.rule_form_refused()));
    bench.place("rule form");
    assert_eq!(bench.file(), ARRAY_RULES);
    assert_eq!(
        bench.spoken().as_deref(),
        Some(
            "Rules written as rule = [...] cannot be added, moved, duplicated or deleted here; write them as [[rule]] instead."
        )
    );

    bench.keys("delete");
    assert_eq!(bench.file(), ARRAY_RULES);
    bench.click_on("More");
    bench.click_on("choice 2");
    assert_eq!(bench.file(), ARRAY_RULES);

    let r0 = bench.place("scope 1");
    let r1 = bench.place("scope 2");
    let end = point(r1.center().x, r1.top() + px(4.));
    bench.drag_rule_to(r0.center(), end);
    bench.drop_rule_at(end);
    assert_eq!(bench.file(), ARRAY_RULES);

    // Once the file uses [[rule]], the notice goes away.
    fs::write(bench.folder.join("config.toml"), RULES).unwrap();
    bench.wait(600);
    assert!(!bench.with(|s| s.rule_form_refused()));
    assert!(bench.cx.debug_bounds("rule form").is_none());
}

#[gpui::test]
fn everything_in_the_rule_list_works_with_keys_only(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-keys-only", RULES, cx);
    // Starts focused on the list (Scope::All). Alt+Up/Down and Delete do nothing on All windows.
    bench.keys("alt-down alt-up delete");
    assert_eq!(bench.file(), RULES);

    // Choose rule 0 and move it up and back down with Alt+Up / Alt+Down.
    bench.keys("end alt-up");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(
        bench.rule_names(),
        ["zen.exe and 1 more", "Without focus", "Light windows"]
    );
    bench.keys("alt-down");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.file(), RULES);

    // Tab to More (past both ways to add and Edit condition), duplicate (choice 2), move the copy down, then delete it — all with keys.
    bench.keys("tab tab tab tab enter down down enter");
    assert_eq!(bench.with(|s| s.model().rule_count()), 4);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));

    // Move down (choice 4) from More (which regained focus).
    // The copy is the same as the rule below it, so the file does not change, but the choice still moves.
    bench.keys("enter down down down down enter");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));

    // Disabled Move down at the bottom does nothing on Enter; Escape closes the menu.
    let before = bench.file();
    bench.keys("enter down down down down enter escape");
    assert_eq!(bench.file(), before);

    // Delete from More (end = choice 5).
    bench.keys("enter end enter");
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);

    // Back to the list with Shift+Tab (past Edit condition and both ways to add), delete rule 0, then undo.
    bench.keys("shift-tab shift-tab shift-tab shift-tab delete");
    assert_eq!(bench.with(|s| s.model().rule_count()), 2);
    bench.keys("ctrl-z");
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
}

#[gpui::test]
fn rule_actions_speak_both_languages(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-languages", RULES, cx);
    bench.click_on("scope 1");
    bench.keys("alt-up");
    assert_eq!(
        bench.spoken().as_deref(),
        Some("“Without focus” is now 2 of 3")
    );
    assert_eq!(
        bench.cx.update(|_, cx| crate::names::what(What::Moved, cx)),
        Some("Order of rules".into())
    );
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Copied, cx)),
        Some("Duplicate rule".into())
    );
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Removed, cx)),
        Some("Delete rule".into())
    );

    // Switch to Traditional Chinese.
    bench
        .cx
        .update(|_, cx| words::speak(crate::model::Language::TraditionalChinese, cx));
    bench.cx.run_until_parked();

    bench.keys("alt-down");
    assert_eq!(
        bench.spoken().as_deref(),
        Some("「沒有焦點」移到第 3 個，共 3 個")
    );
    bench.click_on("More");
    bench.click_on("choice 2");
    assert_eq!(bench.spoken().as_deref(), Some("已複製「沒有焦點」"));
    bench.click_on("More");
    bench.click_on("choice 5");
    assert_eq!(bench.spoken().as_deref(), Some("已刪除「沒有焦點」"));
    assert_eq!(
        bench.cx.update(|_, cx| crate::names::what(What::Moved, cx)),
        Some("規則順序".into())
    );
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Copied, cx)),
        Some("複製規則".into())
    );
    assert_eq!(
        bench
            .cx
            .update(|_, cx| crate::names::what(What::Removed, cx)),
        Some("刪除規則".into())
    );

    // Array notice in Chinese as well.
    fs::write(bench.folder.join("config.toml"), ARRAY_RULES).unwrap();
    bench.wait(600);
    bench.click_on("scope 1");
    bench.keys("alt-up");
    assert_eq!(
        bench.spoken().as_deref(),
        Some(
            "設定檔的規則寫成 rule = [...]，在這裡不能新增、調整順序、複製或刪除；改成 [[rule]] 就可以。"
        )
    );
}

#[gpui::test]
fn narrow_panel_moves_duplicates_and_deletes_from_more(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-narrow", RULES, cx);
    bench.cx.simulate_resize(size(px(440.), px(720.)));
    bench.frames();

    // Open the narrow list menu and verify dragging inside it does nothing.
    bench.click_on("scope");
    let r0 = bench.place("scope 1");
    let r2 = bench.place("scope 3");
    bench.drag_rule_to(r0.center(), r2.center());
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(r2.center());
    assert_eq!(bench.file(), RULES);

    // Choose rule 0 from the narrow menu.
    if bench.cx.debug_bounds("scope 1").is_none() {
        bench.click_on("scope");
    }
    bench.click_on("scope 1");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));

    // Move up, move down, duplicate and delete via More.
    bench.click_on("More");
    bench.click_on("choice 3");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));
    assert_eq!(
        bench.rule_names(),
        ["zen.exe and 1 more", "Without focus", "Light windows"]
    );
    assert!(bench.file().contains("# First rule comment"));

    bench.click_on("More");
    bench.click_on("choice 4");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));
    assert_eq!(bench.file(), RULES);

    bench.click_on("More");
    bench.click_on("choice 2");
    assert_eq!(bench.with(|s| s.model().rule_count()), 4);
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(1));

    bench.click_on("More");
    bench.click_on("choice 5");
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);
    assert_eq!(bench.file(), RULES);
}

#[gpui::test]
fn a_locked_panel_cannot_reorder_duplicate_or_delete_rules(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-locked", RULES, cx);
    let broken = "[look]\nradius = nope\n";
    fs::write(bench.folder.join("config.toml"), broken).unwrap();
    bench.wait(600);
    assert!(bench.with(|s| s.is_locked()));
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);

    // Selecting a rule still works when locked.
    bench.click_on("scope 1");
    assert_eq!(bench.with(|s| s.scope()), Scope::Rule(0));

    // Keys do nothing.
    bench.keys("alt-down alt-up delete");
    assert_eq!(bench.text(), RULES);
    assert_eq!(bench.file(), broken);

    // Drag does not start.
    let r0 = bench.place("scope 1");
    let r2 = bench.place("scope 3");
    bench.drag_rule_to(r0.center(), r2.center());
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(r2.center());
    assert_eq!(bench.text(), RULES);
    assert_eq!(bench.file(), broken);

    // More menu is disabled and does not open.
    bench.click_on("More");
    assert!(bench.cx.debug_bounds("choice 0").is_none());
    assert_eq!(bench.text(), RULES);
    assert_eq!(bench.file(), broken);
}

#[gpui::test]
fn changing_the_rule_list_mid_drag_cancels_the_drag(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-drag-outside", RULES, cx);
    let r1 = bench.place("scope 2");
    let r2 = bench.place("scope 3");
    let end = point(r2.center().x, r2.top() + px(4.));
    bench.drag_rule_to(r1.center(), end);
    bench.place("drop line");

    // Externally delete rule 0 so rule 1 shifts to 0 while rule count is still 2 (> drag.from = 1).
    let two = "[look]\nradius = 20\n\n[[rule]]\nmatch = { exe = [\"zen.exe\", \"photos.exe\"] }\nradius = 12\n\n[[rule]]\nmatch = { dark = false }\nopacity = 0.9\n";
    fs::write(bench.folder.join("config.toml"), two).unwrap();
    bench.wait(600);
    assert!(bench.cx.debug_bounds("drop line").is_none());
    bench.drop_rule_at(end);
    assert_eq!(bench.file(), two);
    assert_eq!(bench.rule_names(), ["zen.exe and 1 more", "Light windows"]);
}

#[gpui::test]
fn list_keys_do_not_change_rules_during_add_view(cx: &mut TestAppContext) {
    let mut bench = Bench::new("rules-add-keys", RULES, cx);
    bench.click_on("scope 1");
    bench.click_on("add from window");
    assert_eq!(bench.with(|s| s.view()), View::Add);

    // Shift+Tab from Add's back button past both ways to add into the List.
    bench.keys("shift-tab shift-tab shift-tab delete alt-down alt-up");
    assert_eq!(bench.with(|s| s.view()), View::Add);
    assert_eq!(bench.with(|s| s.model().rule_count()), 3);
    assert_eq!(bench.file(), RULES);

    // Arrow navigation still works in the list and leaves Add.
    bench.keys("up");
    assert_eq!(bench.with(|s| s.view()), View::Pages);
}
