//! HLSL files in Tint (Effects) and Open, Close, Move, Resize, Transition (Motion).
use super::*;
use redrawn_config::look::Style;
use redrawn_config::settings::parse;
use std::path::Path;

const BASE: &str = "[look]\nradius = 12\n";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("redrawn-hlsl-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Bench<'_> {
    fn allow_outside(&mut self) {
        self.change(|state, _| state.reach.outside = true);
    }

    /// Picks "From a file…" (second-to-last entry) in a menu and feeds `file` to the file dialog.
    fn pick_from_file(&mut self, row: &'static str, file: PathBuf) {
        self.click_menu(row);
        self.keys("end up enter");
        self.cx.run_until_parked();
        assert!(self.cx.did_prompt_for_paths(), "{row} did not open dialog");
        self.cx
            .simulate_path_prompt_response(move |_: &gpui::PathPromptOptions| Some(vec![file]));
        self.cx.run_until_parked();
    }

    /// Picks "Start from an example" (last entry) in a menu.
    fn pick_example(&mut self, row: &'static str) {
        self.click_menu(row);
        self.keys("end enter");
        self.cx.run_until_parked();
    }
}

/// Checks that redrawn-config parses `config.toml` and resolves the setting to `wanted`.
fn resolved_path(folder: &Path, text: &str, leaf: &str) -> PathBuf {
    let looks = parse(text, folder).expect("redrawn-config reads it");
    let look = looks.look(&vec![true; looks.rules.len()]);
    match leaf {
        "shader" => look.shader.expect("shader file"),
        "open.style" => match look.open.style {
            Style::Own(path) => path,
            other => panic!("open: {other:?}"),
        },
        "close.style" => match look.close.style {
            Style::Own(path) => path,
            other => panic!("close: {other:?}"),
        },
        "move.style" => match look.shift.style {
            Style::Own(path) => path,
            other => panic!("move: {other:?}"),
        },
        "resize.style" => match look.resize.style {
            Style::Own(path) => path,
            other => panic!("resize: {other:?}"),
        },
        "transition.style" => looks
            .changes()
            .next()
            .expect("transition file")
            .to_path_buf(),
        other => panic!("unexpected leaf {other}"),
    }
}

#[gpui::test]
fn from_a_file_in_all_six_menus_writes_what_redrawn_reads(cx: &mut TestAppContext) {
    let mut bench = Bench::new("hlsl-six", BASE, cx);
    bench.allow_outside();
    let cases = [
        (
            "tab 1",
            "Tint",
            "shader",
            "tint.hlsl",
            "shader file",
            "shader open",
            "shader choose",
        ),
        (
            "tab 2",
            "Open",
            "open.style",
            "open.hlsl",
            "open.style file",
            "open.style open",
            "open.style choose",
        ),
        (
            "tab 2",
            "CloseIt",
            "close.style",
            "sub/Close.HLSL",
            "close.style file",
            "close.style open",
            "close.style choose",
        ),
        (
            "tab 2",
            "Move",
            "move.style",
            "move.hlsl",
            "move.style file",
            "move.style open",
            "move.style choose",
        ),
        (
            "tab 2",
            "Resize",
            "resize.style",
            "resize.hlsl",
            "resize.style file",
            "resize.style open",
            "resize.style choose",
        ),
        (
            "tab 2",
            "Transition",
            "transition.style",
            "spread.hlsl",
            "transition.style file",
            "transition.style open",
            "transition.style choose",
        ),
    ];
    for (tab, row, leaf, rel, file_sel, open_sel, choose_sel) in cases {
        let file = bench.folder.join(rel);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&file, "// hlsl").unwrap();
        bench.click_on(tab);
        bench.pick_from_file(row, file.clone());
        assert_eq!(bench.own(leaf), Some(Value::text(rel)), "{leaf}");
        let saved = bench.file();
        let read = resolved_path(&bench.folder, &saved, leaf);
        assert_eq!(
            fs::canonicalize(&read).unwrap(),
            fs::canonicalize(&file).unwrap(),
            "{leaf}"
        );
        // The file strip and its Open/Choose buttons appear, and Open in editor opens this file.
        bench.place(file_sel);
        bench.place(choose_sel);
        bench.click_on(open_sel);
        assert_eq!(
            fs::canonicalize(bench.cx.opened_path().expect("opened")).unwrap(),
            fs::canonicalize(&file).unwrap(),
            "{leaf}"
        );
    }
}

#[gpui::test]
fn a_file_in_another_folder_is_written_and_opened(cx: &mut TestAppContext) {
    let mut bench = Bench::new("hlsl-other", BASE, cx);
    bench.allow_outside();
    let other = TempDir::new("other");
    let external = other.0.join("glow.hlsl");
    fs::write(&external, "// external shader").unwrap();
    bench.click_on("tab 1");
    bench.pick_from_file("Tint", external.clone());
    let Some(Value::Text(stored)) = bench.own("shader") else {
        panic!("shader not written: {:?}", bench.own("shader"));
    };
    assert!(
        stored.ends_with("/glow.hlsl") && !stored.contains('\\'),
        "{stored}"
    );
    let saved = bench.file();
    let read = resolved_path(&bench.folder, &saved, "shader");
    assert_eq!(
        fs::canonicalize(&read).unwrap(),
        fs::canonicalize(&external).unwrap()
    );
    // Where it is cannot be seen in the menu, which has only its name.
    bench.place("shader path");
    // Choose another… replaces it with a file beside config.toml.
    let local = bench.folder.join("local.hlsl");
    fs::write(&local, "// local shader").unwrap();
    bench.click_on("shader choose");
    let local_copy = local.clone();
    bench
        .cx
        .simulate_path_prompt_response(move |_| Some(vec![local_copy]));
    bench.cx.run_until_parked();
    assert_eq!(bench.own("shader"), Some(Value::text("local.hlsl")));
    assert!(bench.cx.debug_bounds("shader path").is_none());
    bench.click_on("shader open");
    assert_eq!(
        fs::canonicalize(bench.cx.opened_path().expect("opened")).unwrap(),
        fs::canonicalize(&local).unwrap()
    );
}

#[gpui::test]
fn a_name_that_is_too_long_for_the_menu_is_below_it(cx: &mut TestAppContext) {
    let names = [
        "a.hlsl",
        "evening-light.hlsl",
        "soft-evening-light-with-warm-shadows.hlsl",
    ];
    let mut bench = Bench::new("hlsl-long", BASE, cx);
    bench.click_on("tab 1");
    let mut seen = vec![];
    for name in names {
        fs::write(bench.folder.join(name), "// shader").unwrap();
        bench.change(|state, cx| {
            let _ = state.set(Leaf::of("shader"), Value::text(name), Gesture::Once, cx);
        });
        // To and fro, as it goes by the room that there is now.
        for width in [720., 570., 720.] {
            bench.cx.simulate_resize(size(px(width), px(2400.)));
            bench.frames();
            let path = bench.cx.debug_bounds("shader path");
            let row = bench.place("Tint");
            assert!(path.is_none_or(|path| path.right() <= row.right() + px(0.5)));
            seen.push(path.is_some());
        }
    }
    assert_eq!(seen[..3], [false; 3]);
    assert_eq!(seen[3..6], [false, true, false]);
    assert_eq!(seen[6..], [true; 3]);
}

#[gpui::test]
fn a_wrong_ending_or_missing_file_is_said_and_not_written(cx: &mut TestAppContext) {
    let mut bench = Bench::new("hlsl-bad", BASE, cx);
    bench.allow_outside();
    let not_hlsl = bench.folder.join("notes.txt");
    fs::write(&not_hlsl, "hello").unwrap();
    let missing = bench.folder.join("gone.hlsl");
    bench.click_on("tab 1");
    // Wrong ending is refused and shown, and config.toml is untouched.
    bench.pick_from_file("Tint", not_hlsl);
    assert_eq!(bench.own("shader"), None);
    assert_eq!(bench.file(), BASE);
    bench.place("shader wrong");
    // Missing file is refused and shown, and config.toml is untouched.
    bench.pick_from_file("Tint", missing);
    assert_eq!(bench.own("shader"), None);
    assert_eq!(bench.file(), BASE);
    bench.place("shader wrong");
    // Picking a valid file clears the error.
    let good = bench.folder.join("good.hlsl");
    fs::write(&good, "// ok").unwrap();
    bench.pick_from_file("Tint", good);
    assert_eq!(bench.own("shader"), Some(Value::text("good.hlsl")));
    assert!(bench.cx.debug_bounds("shader wrong").is_none());
    // Choose another… with a wrong ending keeps the existing file and says why.
    let bad_replace = bench.folder.join("wrong.glsl");
    fs::write(&bad_replace, "// glsl").unwrap();
    let before = bench.file();
    bench.click_on("shader choose");
    let bad_copy = bad_replace.clone();
    bench
        .cx
        .simulate_path_prompt_response(move |_| Some(vec![bad_copy]));
    bench.cx.run_until_parked();
    assert_eq!(bench.own("shader"), Some(Value::text("good.hlsl")));
    assert_eq!(bench.file(), before);
    bench.place("shader wrong");
    // Also on Motion: a wrong ending via From a file… keeps the setting untouched and says why.
    bench.click_on("tab 2");
    let before = bench.file();
    bench.pick_from_file("Open", bad_replace);
    assert_eq!(bench.own("open.style"), None);
    assert_eq!(bench.file(), before);
    bench.place("open.style wrong");
}

#[gpui::test]
fn starting_from_an_example_copies_under_a_free_name_and_selects_it(cx: &mut TestAppContext) {
    let mut bench = Bench::new("hlsl-example", BASE, cx);
    // Pre-existing user file must never be overwritten.
    let user_file = "// my own colours shader";
    fs::write(bench.folder.join("colours.hlsl"), user_file).unwrap();
    bench.click_on("tab 1");
    bench.pick_example("Tint");
    assert_eq!(bench.own("shader"), Some(Value::text("colours-2.hlsl")));
    assert_eq!(
        fs::read_to_string(bench.folder.join("colours.hlsl")).unwrap(),
        user_file
    );
    let copied = fs::read_to_string(bench.folder.join("colours-2.hlsl")).unwrap();
    assert!(copied.contains("redrawn_picture"), "{copied}");
    bench.place("shader file");
    assert!(bench.cx.debug_bounds("shader path").is_none());
    // All five Motion menus copy their fitting example under a free name.
    bench.click_on("tab 2");
    let motion_cases = [
        ("Open", "open.style", "open.hlsl", "redrawn_window(uv)"),
        ("CloseIt", "close.style", "close.hlsl", "redrawn_window(uv)"),
        ("Move", "move.style", "move.hlsl", "redrawn_from"),
        ("Resize", "resize.style", "resize.hlsl", "redrawn_old_size"),
        (
            "Transition",
            "transition.style",
            "transition.hlsl",
            "redrawn_old",
        ),
    ];
    for (row, leaf, expected_name, expected_snippet) in motion_cases {
        bench.pick_example(row);
        assert_eq!(bench.own(leaf), Some(Value::text(expected_name)), "{leaf}");
        let disk = bench.folder.join(expected_name);
        let text = fs::read_to_string(&disk).unwrap();
        assert!(text.contains(expected_snippet), "{leaf}: {text}");
        let saved = bench.file();
        let read = resolved_path(&bench.folder, &saved, leaf);
        assert_eq!(
            fs::canonicalize(&read).unwrap(),
            fs::canonicalize(&disk).unwrap(),
            "{leaf}"
        );
    }
    // Running it again on Open creates open-2.hlsl without overwriting open.hlsl.
    let first_open = fs::read_to_string(bench.folder.join("open.hlsl")).unwrap();
    bench.pick_example("Open");
    assert_eq!(bench.own("open.style"), Some(Value::text("open-2.hlsl")));
    assert_eq!(
        fs::read_to_string(bench.folder.join("open.hlsl")).unwrap(),
        first_open
    );
}

#[gpui::test]
fn a_set_file_that_is_missing_on_disk_is_shown_and_said(cx: &mut TestAppContext) {
    let text = "[look]\nshader = \"vanished.hlsl\"\nopen = \"gone.hlsl\"\n";
    let mut bench = Bench::new("hlsl-missing", text, cx);
    bench.allow_outside();
    // On Colour: shown and said, Open in editor is disabled, Choose another… works.
    bench.click_on("tab 1");
    bench.place("shader file");
    bench.place("shader missing");
    bench.click_on("shader open");
    assert!(bench.cx.opened_path().is_none());
    // On Motion: same for open.style.
    bench.click_on("tab 2");
    bench.place("open.style file");
    bench.place("open.style missing");
    bench.click_on("open.style open");
    assert!(bench.cx.opened_path().is_none());
    // Once the file appears on disk, the missing notice goes away and Open in editor works.
    let open_path = bench.folder.join("gone.hlsl");
    fs::write(&open_path, "// restored").unwrap();
    bench.frames();
    assert!(bench.cx.debug_bounds("open.style missing").is_none());
    bench.click_on("open.style open");
    assert_eq!(
        fs::canonicalize(bench.cx.opened_path().expect("opened")).unwrap(),
        fs::canonicalize(&open_path).unwrap()
    );
}

#[gpui::test]
fn undo_and_picking_a_name_again_replace_the_file(cx: &mut TestAppContext) {
    let start = "[look]\nshader = \"warm\"\nopen = \"zoom\"\n";
    let mut bench = Bench::new("hlsl-undo", start, cx);
    bench.allow_outside();
    let f = bench.folder.join("mine.hlsl");
    fs::write(&f, "// mine").unwrap();
    // Pick file on Tint, then undo restores "warm", redo restores "mine.hlsl".
    bench.click_on("tab 1");
    bench.pick_from_file("Tint", f);
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("shader file");
    bench.keys("ctrl-z");
    assert_eq!(bench.own("shader"), Some(Value::text("warm")));
    assert!(bench.cx.debug_bounds("shader file").is_none());
    assert_eq!(bench.file(), start);
    bench.keys("ctrl-y");
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("shader file");
    // Picking a built-in name ("dim") from the menu replaces the file and hides the file strip.
    bench.click_menu("Tint");
    // Index 0 = mine.hlsl, 1 = "", 2 = "warm", 3 = "dim"
    bench.click_on("choice 3");
    assert_eq!(bench.own("shader"), Some(Value::text("dim")));
    assert!(bench.cx.debug_bounds("shader file").is_none());
    // Undo brings the file back.
    bench.keys("ctrl-z");
    assert_eq!(bench.own("shader"), Some(Value::text("mine.hlsl")));
    bench.place("shader file");
    // Same on Motion: start from example, then pick "fade" from the menu, then undo.
    bench.click_on("tab 2");
    bench.pick_example("Open");
    assert_eq!(bench.own("open.style"), Some(Value::text("open.hlsl")));
    bench.place("open.style file");
    bench.click_menu("Open");
    // Index 0 = open.hlsl, 1 = "zoom", 2 = "fade"
    bench.click_on("choice 2");
    assert_eq!(bench.own("open.style"), Some(Value::text("fade")));
    assert!(bench.cx.debug_bounds("open.style file").is_none());
    bench.keys("ctrl-z");
    assert_eq!(bench.own("open.style"), Some(Value::text("open.hlsl")));
    bench.place("open.style file");
}

#[gpui::test]
fn cloaked_panel_opens_neither_dialog_nor_editor(cx: &mut TestAppContext) {
    let text = "[look]\nshader = \"mine.hlsl\"\n";
    let mut bench = Bench::new("hlsl-cloak", text, cx);
    fs::write(bench.folder.join("mine.hlsl"), "// mine").unwrap();
    // Default in Bench is reach.outside == false (cloaked).
    bench.click_on("tab 1");
    bench.click_on("shader open");
    assert!(bench.cx.opened_path().is_none());
    bench.click_on("shader choose");
    assert!(!bench.cx.did_prompt_for_paths());
    bench.click_menu("Tint");
    bench.keys("end up enter");
    bench.cx.run_until_parked();
    assert!(!bench.cx.did_prompt_for_paths());
}

#[gpui::test]
fn both_languages_work_for_hlsl_files(cx: &mut TestAppContext) {
    let words_to_check = [
        W::FromFile,
        W::StartFromExample,
        W::OpenInEditor,
        W::ChooseAnother,
        W::NotHlsl,
        W::FileNotFound,
        W::FileMissing,
        W::FileNotUsed,
        W::ExampleNotSaved,
    ];
    for locale in LocaleId::all() {
        let code = locale.code();
        let text = "[look]\nshader = \"missing.hlsl\"\nopen = \"open.hlsl\"\n";
        let mut bench = Bench::new(&format!("hlsl-lang-{code}"), text, cx);
        fs::write(bench.folder.join("open.hlsl"), "// open").unwrap();
        bench.cx.update(|_, cx| words::set_locale(locale, cx));
        for word in words_to_check {
            let text = bench.cx.update(|_, cx| words::t(word, cx));
            assert!(!text.is_empty(), "{code} {word:?}");
        }
        // Colour page: missing file shown and said.
        bench.click_on("tab 1");
        let file = bench.place("shader file");
        let open = bench.place("shader open");
        let choose = bench.place("shader choose");
        let missing = bench.place("shader missing");
        assert!(file.contains(&open.center()) && file.contains(&missing.center()));
        // The menu and the message have its name already.
        assert!(bench.cx.debug_bounds("shader path").is_none());
        assert!(
            open.bottom() <= missing.top() && choose.bottom() <= missing.top(),
            "{code} {open:?} {choose:?} {missing:?}"
        );
        // Motion page: existing file with Open in editor, Choose another…, and ▶ button.
        bench.click_on("tab 2");
        bench.place("play Open");
        let open_row = bench.place("Open");
        let close_row = bench.place("CloseIt");
        assert!(
            open_row.bottom() <= close_row.top(),
            "{code} {open_row:?} {close_row:?}"
        );
        // Narrow 330 DIP + 200% text scale: buttons wrap without overlapping the next row.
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
        bench.cx.simulate_resize(size(px(330.), px(720.)));
        bench.frames();
        let open_row = bench.place("Open");
        let close_row = bench.place("CloseIt");
        assert!(
            open_row.bottom() <= close_row.top(),
            "{code} narrow: {open_row:?} {close_row:?}"
        );
    }
}
