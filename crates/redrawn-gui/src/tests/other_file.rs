//! The notice that redrawn reads another settings file.
use super::*;
use crate::state::{normalized_path, shorten_middle};
use std::path::Path;

fn same_file(a: &Path, b: &Path) -> bool {
    normalized_path(a) == normalized_path(b)
}

#[gpui::test]
fn other_file_notice_compares_paths_properly_and_can_be_dismissed(cx: &mut TestAppContext) {
    // 1. Unit checks for path comparison (case, slashes, relative segments, \\?\ prefix) and middle shortening.
    assert!(same_file(
        Path::new(r"C:\Users\Someone\redrawn\config.toml"),
        Path::new("c:/users/someone/redrawn/CONFIG.TOML")
    ));
    assert!(same_file(
        Path::new(r"\\?\C:\Users\Someone\redrawn\config.toml"),
        Path::new(r"C:\Users\Someone\other\..\redrawn\.\config.toml")
    ));
    assert!(!same_file(
        Path::new(r"C:\Users\Someone\redrawn\config.toml"),
        Path::new(r"C:\Users\Someone\other\config.toml")
    ));
    if let Ok(cwd) = std::env::current_dir() {
        assert!(same_file(
            Path::new("rel-check.toml"),
            &cwd.join("REL-CHECK.TOML")
        ));
    }

    let short = r"D:\a\config.toml";
    assert_eq!(shorten_middle(short, 46), short);
    let long =
        r"C:\Users\Someone\Documents\Projects\VeryLongFolderName\AnotherFolder\work\config.toml";
    let shortened = shorten_middle(long, 46);
    assert_eq!(shortened.chars().count(), 46, "{shortened}");
    assert!(shortened.contains('…'), "{shortened}");
    assert!(shortened.starts_with(r"C:\Users\Someone"), "{shortened}");
    assert!(shortened.ends_with(r"work\config.toml"), "{shortened}");

    // 2. Through the panel: same file in other spelling (slashes, case, `..`, `\\?\`) says nothing.
    let mut bench = Bench::new("other-file", SAMPLE, cx);
    let actual = bench.folder.join("config.toml");
    let raw = actual.to_string_lossy().to_string();
    let other_case_slashes = raw.replace('\\', "/").to_uppercase();
    let with_dots = format!(
        "{}/../{}/./config.toml",
        bench.folder.to_string_lossy().replace('\\', "/"),
        bench
            .folder
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_uppercase()
    );
    let with_verbatim = format!(r"\\?\{}", raw.replace('/', "\\"));

    for spelling in [raw.clone(), other_case_slashes, with_dots, with_verbatim] {
        bench.change(|state, cx| {
            state.hear(
                News::Report(Report::Status(Status {
                    on: true,
                    file: Some(spelling.clone()),
                    ..Default::default()
                })),
                cx,
            );
        });
        assert!(
            bench.cx.debug_bounds("other file").is_none(),
            "same file should say nothing: {spelling}"
        );
    }

    // 3. Different file shows the notice while redrawn runs.
    let different = bench.folder.join("second.toml");
    let different_str = different.to_string_lossy().to_string();
    bench.change(|state, cx| {
        state.hear(
            News::Report(Report::Status(Status {
                on: true,
                file: Some(different_str.clone()),
                ..Default::default()
            })),
            cx,
        );
    });
    bench.place("other file");

    // Stops running -> notice disappears.
    bench.change(|state, cx| state.hear(News::Gone(Why::NotRunning), cx));
    assert!(bench.cx.debug_bounds("other file").is_none());

    // Runs again with the different file -> notice reappears, then closing hides it for this visit.
    bench.change(|state, cx| {
        state.hear(
            News::Report(Report::Status(Status {
                on: true,
                file: Some(different_str.clone()),
                ..Default::default()
            })),
            cx,
        );
    });
    bench.place("other file");
    bench.click_on("dismiss other file");
    assert!(bench.cx.debug_bounds("other file").is_none());

    // Another Status with the same mismatched file (even in other spelling) stays closed for this visit.
    bench.change(|state, cx| {
        state.hear(
            News::Report(Report::Status(Status {
                on: true,
                file: Some(different_str.replace('\\', "/").to_uppercase()),
                ..Default::default()
            })),
            cx,
        );
    });
    assert!(bench.cx.debug_bounds("other file").is_none());

    // A third different file shows the notice again.
    let third = bench
        .folder
        .join("third.toml")
        .to_string_lossy()
        .to_string();
    bench.change(|state, cx| {
        state.hear(
            News::Report(Report::Status(Status {
                on: true,
                file: Some(third),
                ..Default::default()
            })),
            cx,
        );
    });
    bench.place("other file");
}
