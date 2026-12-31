use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use toml::de::{DeTable, DeValue};

const TRAY_KEYS: [&str; 10] = [
    "settings",
    "pause",
    "resume",
    "quit",
    "running",
    "paused",
    "blocked",
    "steps_aside",
    "steps_aside_unknown",
    "steps_aside_more",
];

struct LocaleEntry {
    code: String,
    name: String,
    matches: Vec<String>,
    tray: BTreeMap<String, String>,
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let locales_dir = manifest_dir.join("../../locales");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", locales_dir.display());

    let mut files = Vec::new();
    let entries = fs::read_dir(&locales_dir).unwrap_or_else(|err| {
        panic!(
            "failed to read locales directory {}: {err}",
            locales_dir.display()
        )
    });
    for entry in entries {
        let entry = entry.expect("failed to read locales directory entry");
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
            continue;
        }
        if !path.is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", path.display());
        let code = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| panic!("invalid locale file name: {}", path.display()))
            .to_string();
        files.push((code, path));
    }

    // Put "en" at index 0, followed by all other locale codes sorted lexicographically.
    files.sort_by(|(a, _), (b, _)| {
        let a_en = a == "en";
        let b_en = b == "en";
        b_en.cmp(&a_en).then_with(|| a.cmp(b))
    });

    assert!(
        files.first().is_some_and(|(code, _)| code == "en"),
        "required base locale en.toml not found in {}",
        locales_dir.display()
    );

    let mut locales = Vec::with_capacity(files.len());
    for (code, path) in &files {
        locales.push(parse_locale(code, path));
    }

    let en_tray = locales[0].tray.clone();
    for key in TRAY_KEYS {
        assert!(
            en_tray.contains_key(key),
            "en.toml is missing required [tray].{key} key"
        );
    }

    let mut out = String::new();
    writeln!(out, "pub const LOCALES: &[Locale] = &[").unwrap();
    for locale in &locales {
        writeln!(out, "    Locale {{").unwrap();
        writeln!(out, "        code: {:?},", locale.code).unwrap();
        writeln!(out, "        name: {:?},", locale.name).unwrap();
        write!(out, "        matches: &[").unwrap();
        for (i, pat) in locale.matches.iter().enumerate() {
            if i > 0 {
                write!(out, ", ").unwrap();
            }
            write!(out, "{pat:?}").unwrap();
        }
        writeln!(out, "],").unwrap();
        writeln!(out, "    }},").unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "pub const TRAY_WORDS: &[TrayWords] = &[").unwrap();
    for locale in &locales {
        let get = |key: &str| {
            locale
                .tray
                .get(key)
                .unwrap_or_else(|| &en_tray[key])
                .as_str()
        };
        writeln!(out, "    TrayWords {{").unwrap();
        for key in TRAY_KEYS {
            writeln!(out, "        {key}: {:?},", get(key)).unwrap();
        }
        writeln!(out, "    }},").unwrap();
    }
    writeln!(out, "];").unwrap();

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("locales.rs"), out).expect("failed to write generated locales.rs");
}

fn parse_locale(code: &str, path: &Path) -> LocaleEntry {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
    let root = DeTable::parse(&text)
        .unwrap_or_else(|err| panic!("failed to parse {}: {err}", path.display()));
    let root = root.get_ref();

    let meta = match root.get("meta").map(|v| v.get_ref()) {
        Some(DeValue::Table(table)) => table,
        _ => panic!("{} is missing required [meta] table", path.display()),
    };

    let name = match meta.get("name").map(|v| v.get_ref()) {
        Some(DeValue::String(s)) if !s.trim().is_empty() => s.to_string(),
        _ => panic!(
            "{} must define a non-empty string [meta].name",
            path.display()
        ),
    };

    let matches = match meta.get("match").map(|v| v.get_ref()) {
        Some(DeValue::Array(items)) if !items.is_empty() => items
            .iter()
            .map(|item| match item.get_ref() {
                DeValue::String(s) if !s.trim().is_empty() => s.to_string(),
                _ => panic!(
                    "{} [meta].match must contain only non-empty strings",
                    path.display()
                ),
            })
            .collect(),
        _ => panic!(
            "{} must define a non-empty array [meta].match",
            path.display()
        ),
    };

    let mut tray = BTreeMap::new();
    match root.get("tray").map(|v| v.get_ref()) {
        Some(DeValue::Table(table)) => {
            for (k, v) in table {
                let key = k.get_ref().as_ref();
                assert!(
                    TRAY_KEYS.contains(&key),
                    "{} has unknown key [tray].{key}",
                    path.display()
                );
                let value = match v.get_ref() {
                    DeValue::String(s) if !s.is_empty() => s.to_string(),
                    _ => panic!("{} [tray].{key} must be a non-empty string", path.display()),
                };
                if matches!(key, "running" | "paused" | "blocked") {
                    assert!(
                        value.encode_utf16().count() <= 127,
                        "{} [tray].{key} must fit in NOTIFYICONDATAW::szTip (<= 127 UTF-16 code units)",
                        path.display()
                    );
                }
                assert_eq!(
                    value.contains("{program}"),
                    key == "steps_aside",
                    "{}: only [tray].steps_aside has a {{program}} in it",
                    path.display()
                );
                tray.insert(key.to_string(), value);
            }
        }
        Some(_) => panic!("{} [tray] must be a table", path.display()),
        None => {
            if code == "en" {
                panic!("{} is missing required [tray] table", path.display());
            }
        }
    }

    LocaleEntry {
        code: code.to_string(),
        name,
        matches,
        tray,
    }
}
