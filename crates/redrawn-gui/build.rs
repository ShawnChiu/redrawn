use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use toml::de::{DeTable, DeValue};

fn main() {
    println!("cargo:rerun-if-changed=../../assets/redrawn.ico");
    // For the program alone: `compile` would put these into the tests as well.
    winresource::WindowsResource::new()
        .set_icon("../../assets/redrawn.ico")
        .set("ProductName", "redrawn")
        // What Windows calls the program, in the Task Manager for example.
        .set("FileDescription", "redrawn settings")
        .compile_for("redrawn-gui")
        .unwrap();

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let locales_dir = manifest_dir.join("../../locales");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../locales");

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
        if path.extension().and_then(|ext| ext.to_str()) != Some("toml") || !path.is_file() {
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

    let mut parsed = Vec::with_capacity(files.len());
    for (code, path) in &files {
        let panel = parse_panel(code, path);
        parsed.push((code.as_str(), path.as_path(), panel));
    }

    let en_panel = &parsed[0].2;
    assert!(
        !en_panel.is_empty(),
        "en.toml [panel] table must not be empty"
    );

    let mut variants = Vec::with_capacity(en_panel.len());
    let mut seen_variants = BTreeSet::new();
    for key in en_panel.keys() {
        let variant = to_pascal_case(key);
        assert!(
            seen_variants.insert(variant.clone()),
            "duplicate enum variant {variant} generated from key {key:?}"
        );
        variants.push((key.as_str(), variant));
    }

    for (code, path, panel) in &parsed[1..] {
        for key in panel.keys() {
            assert!(
                en_panel.contains_key(key),
                "{} (locale {code}) contains unknown [panel] key {key:?}",
                path.display()
            );
        }
    }

    let mut out = String::new();
    writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]").unwrap();
    writeln!(out, "pub enum W {{").unwrap();
    for (_, variant) in &variants {
        writeln!(out, "    {variant},").unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "#[allow(dead_code)]").unwrap();
    writeln!(out, "pub const KEYS: &[&str] = &[").unwrap();
    for (key, _) in &variants {
        writeln!(out, "    {key:?},").unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "#[allow(dead_code)]").unwrap();
    writeln!(out, "pub const LOCALE_CODES: &[&str] = &[").unwrap();
    for (code, _, _) in &parsed {
        writeln!(out, "    {code:?},").unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "const TABLE: &[&[&str]] = &[").unwrap();
    let mut missing_per_locale: Vec<Vec<&str>> = Vec::with_capacity(parsed.len());
    for (_, _, panel) in &parsed {
        let mut missing = Vec::new();
        writeln!(out, "    &[").unwrap();
        for &(key, _) in &variants {
            let value = match panel.get(key) {
                Some(value) => value.as_str(),
                None => {
                    missing.push(key);
                    en_panel[key].as_str()
                }
            };
            writeln!(out, "        {value:?},").unwrap();
        }
        writeln!(out, "    ],").unwrap();
        missing_per_locale.push(missing);
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "#[allow(dead_code)]").unwrap();
    writeln!(out, "pub const MISSING: &[&[&str]] = &[").unwrap();
    for missing in &missing_per_locale {
        write!(out, "    &[").unwrap();
        for (i, key) in missing.iter().enumerate() {
            if i > 0 {
                write!(out, ", ").unwrap();
            }
            write!(out, "{key:?}").unwrap();
        }
        writeln!(out, "],").unwrap();
    }
    writeln!(out, "];").unwrap();

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("words.rs"), out).expect("failed to write generated words.rs");
}

fn parse_panel(code: &str, path: &Path) -> BTreeMap<String, String> {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
    let root = DeTable::parse(&text)
        .unwrap_or_else(|err| panic!("failed to parse {}: {err}", path.display()));
    let root = root.get_ref();

    let mut panel = BTreeMap::new();
    match root.get("panel").map(|v| v.get_ref()) {
        Some(DeValue::Table(table)) => {
            for (k, v) in table {
                let key = k.get_ref().as_ref();
                let value = match v.get_ref() {
                    DeValue::String(s) if !s.is_empty() => s.to_string(),
                    _ => panic!(
                        "{} [panel].{key} must be a non-empty string",
                        path.display()
                    ),
                };
                panel.insert(key.to_string(), value);
            }
        }
        Some(_) => panic!("{} [panel] must be a table", path.display()),
        None => {
            if code == "en" {
                panic!("{} is missing required [panel] table", path.display());
            }
        }
    }
    panel
}

fn to_pascal_case(key: &str) -> String {
    assert!(!key.is_empty(), "empty [panel] key in en.toml");
    let mut out = String::with_capacity(key.len());
    for segment in key.split('_') {
        assert!(
            !segment.is_empty(),
            "invalid [panel] key {key:?} in en.toml"
        );
        let mut chars = segment.chars();
        let first = chars.next().unwrap();
        assert!(
            first.is_ascii_lowercase() || first.is_ascii_digit(),
            "invalid [panel] key {key:?} in en.toml"
        );
        out.push(first.to_ascii_uppercase());
        for ch in chars {
            assert!(
                ch.is_ascii_lowercase() || ch.is_ascii_digit(),
                "invalid [panel] key {key:?} in en.toml"
            );
            out.push(ch);
        }
    }
    out
}
