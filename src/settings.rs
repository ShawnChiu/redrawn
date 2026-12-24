//! The user's settings: a TOML file that says how windows are to look.
use crate::args::Args;
use crate::complain;
use crate::look::{Color, LOOK, Look};
use std::borrow::Cow;
use std::io::ErrorKind::NotFound;
use std::path::{Path, PathBuf};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

pub struct Settings {
    pub look: &'static Look,
}

type Key<'a> = Spanned<Cow<'a, str>>;
type Value<'a> = Spanned<DeValue<'a>>;
/// What is wrong in a file, and at which byte.
type Wrong = (usize, String);

impl Settings {
    /// Without a file, or with one that is no good, all is as built in.
    pub fn new(args: &Args) -> Self {
        let mut look = &LOOK;
        if let Some(file) = args.config.clone().or_else(|| own_file(args)) {
            match read(&file) {
                Ok(Some(new)) => look = Box::leak(Box::new(new)),
                Ok(None) if args.config.is_none() => {}
                Ok(None) => complain(&format!("there is no {}", file.display())),
                Err(e) => complain(&e),
            }
        }
        Self { look }
    }

    /// Does any window let through what lies behind it?
    pub fn see_through(&self) -> bool {
        self.look.dark_opacity.min(self.look.light_opacity) < 1.0
    }
}

/// The one that nobody has to name. No test may ever read it.
fn own_file(args: &Args) -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA").filter(|_| args.only_pid.is_none())?;
    Some(Path::new(&folder).join("desktop-stage").join("config.toml"))
}

/// None if there is no such file.
fn read(file: &Path) -> Result<Option<Look>, String> {
    let name = file.display();
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == NotFound => return Ok(None),
        Err(e) => return Err(format!("{name}: {e}")),
    };
    parse(&text)
        .map(Some)
        .map_err(|wrong| format!("{name}, {}", tell(&text, wrong)))
}

fn tell(text: &str, (at, what): Wrong) -> String {
    let number = text.bytes().take(at).filter(|b| *b == b'\n').count();
    let line = text.lines().nth(number).unwrap_or_default();
    format!("line {}: {what}\n    {}", number + 1, line.trim())
}

fn parse(text: &str) -> Result<Look, Wrong> {
    let file = DeTable::parse(text).map_err(|e| {
        let at = e.span().map_or(0, |span| span.start);
        (at, e.message().to_string())
    })?;
    let mut look = LOOK.clone();
    for (key, value) in in_order(file.get_ref()) {
        let what = match (key.get_ref().as_ref(), value.get_ref()) {
            ("look", DeValue::Table(table)) => {
                for (key, value) in in_order(table) {
                    set(&mut look, key, value)?;
                }
                continue;
            }
            ("look", _) => "this has to begin with [look]".into(),
            (name, DeValue::Table(_) | DeValue::Array(_)) => format!("there is no [{name}]"),
            (name, _) => format!("{name} has to be somewhere below [look]"),
        };
        return Err((key.span().start, what));
    }
    Ok(look)
}

/// As they are in the file, so that the first mistake is the one that is told.
fn in_order<'t, 'a>(table: &'t DeTable<'a>) -> Vec<(&'t Key<'a>, &'t Value<'a>)> {
    let mut all: Vec<_> = table.iter().collect();
    all.sort_by_key(|(key, _)| key.span().start);
    all
}

/// The limits are far beyond what looks good. They keep one number from bringing everything to a stop.
fn set(look: &mut Look, key: &Key, value: &Value) -> Result<(), Wrong> {
    let name = key.get_ref().as_ref();
    let done = match name {
        "radius" => number(value, 0.0, 100.0).map(|v| look.radius = v),
        "exponent" => number(value, 1.0, 20.0).map(|v| look.exponent = v),
        "border" => number(value, 0.0, 20.0).map(|v| look.border = v),
        "border_active" => colors(value).map(|v| (look.dark.active, look.light.active) = (v, v)),
        "border_inactive" => {
            colors(value).map(|v| (look.dark.inactive, look.light.inactive) = (v, v))
        }
        "shadow" => switch(value).map(|v| look.shadow = v),
        "shadow_size" => number(value, 0.0, 50.0).map(|v| look.shadow_size = v),
        "shadow_y" => number(value, 0.0, 50.0).map(|v| look.shadow_y = v),
        "shadow_opacity" => number(value, 0.0, 1.0).map(|v| look.shadow_opacity = v),
        "opacity" => {
            number(value, 0.0, 1.0).map(|v| (look.dark_opacity, look.light_opacity) = (v, v))
        }
        "blur" => number(value, 0.0, 100.0).map(|v| look.blur = v),
        "blur_saturation" => number(value, 0.0, 2.0).map(|v| look.blur_saturation = v),
        "inactive_saturation" => number(value, 0.0, 1.0).map(|v| look.inactive_saturation = v),
        "animation" => number(value, 0.0, 10.0).map(|v| look.animation = v),
        "opening" => number(value, 0.0, 1.0).map(|v| look.opening = v),
        "curve" => curve(value).map(|v| look.curve = v),
        _ => return Err((key.span().start, format!("there is no setting {name}"))),
    };
    done.map_err(|wanted| (value.span().start, format!("{name} has to be {wanted}")))
}

fn number(value: &Value, from: f32, to: f32) -> Result<f32, String> {
    let number = match value.get_ref() {
        DeValue::Integer(v) => i64::from_str_radix(v.as_str(), v.radix())
            .ok()
            .map(|v| v as f32),
        DeValue::Float(v) => v.as_str().parse().ok(),
        _ => None,
    };
    // Neither is anything that is no number.
    let number = number.filter(|v| (from..=to).contains(v));
    number.ok_or_else(|| format!("a number from {from} to {to}"))
}

fn switch(value: &Value) -> Result<bool, String> {
    let on = value.get_ref().as_bool();
    on.ok_or("true or false".into())
}

fn curve(value: &Value) -> Result<[f32; 4], String> {
    let all = value.get_ref().as_array();
    let all = all.map(|all| all.iter().map(|v| number(v, 0.0, 1.0)).collect());
    let all: Option<Vec<f32>> = all.and_then(Result::ok);
    let all = all.and_then(|all| all.try_into().ok());
    all.ok_or("four numbers from 0 to 1, such as [0.17, 0.0, 0.11, 1.0]".into())
}

fn colors(value: &Value) -> Result<[Color; 2], String> {
    let all = value.get_ref().as_array();
    let all = all.map(|all| all.iter().map(color).collect());
    let all: Option<Vec<Color>> = all.and_then(|all: Option<_>| all);
    let all = all.and_then(|all| all.try_into().ok());
    all.ok_or(r##"two colours, such as ["#ffffff25", "#ffffff0e"]"##.into())
}

/// Like #ff8000, or with an opacity #ff800080.
fn color(value: &Value) -> Option<Color> {
    let digits = value.get_ref().as_str()?.strip_prefix('#')?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        8 => Some(number.to_be_bytes()),
        6 => Some((number << 8 | 0xff).to_be_bytes()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changes_what_it_names() {
        assert_eq!(parse(""), Ok(LOOK.clone()));
        assert_eq!(parse("\u{feff}# Nothing.\r\n[look]\r\n"), Ok(LOOK.clone()));
        let text = r##"
            [look]
            radius = 20
            exponent = 2
            border = 2.5
            border_active = ["#010203", "#04050607"]
            border_inactive = ["#ffffffff", "#00000000"]
            shadow = false
            shadow_size = 1
            shadow_y = 2
            shadow_opacity = 0.3
            opacity = 1
            blur = 0
            blur_saturation = 1.5
            inactive_saturation = 1.0
            animation = 0
            opening = 0.5
            curve = [0, 0.25, 0.5, 1]
        "##;
        let (active, inactive) = ([[1, 2, 3, 255], [4, 5, 6, 7]], [[255; 4], [0; 4]]);
        let border = crate::look::Border { active, inactive };
        let wanted = Look {
            radius: 20.0,
            exponent: 2.0,
            border: 2.5,
            dark: border.clone(),
            light: border,
            shadow: false,
            shadow_size: 1.0,
            shadow_y: 2.0,
            shadow_opacity: 0.3,
            dark_opacity: 1.0,
            light_opacity: 1.0,
            blur: 0.0,
            blur_saturation: 1.5,
            inactive_saturation: 1.0,
            animation: 0.0,
            opening: 0.5,
            curve: [0.0, 0.25, 0.5, 1.0],
        };
        assert_eq!(parse(text), Ok(wanted));
    }

    /// The line of the mistake, and what is said about it.
    fn wrong(text: &str) -> String {
        let error = tell(text, parse(text).unwrap_err());
        let said = error.strip_prefix("line ").expect(&error);
        // Then comes that line.
        said.split_once("\n    ").expect(said).0.to_string()
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (text, wanted) in [
            ("[look]\nradios = 3", "2: there is no setting radios"),
            (
                "[look]\nborder = 1\nradius = \"13\"",
                "3: radius has to be a number from 0 to 100",
            ),
            (
                "[look]\nradius = -1",
                "2: radius has to be a number from 0 to 100",
            ),
            (
                "[look]\nopacity = 92",
                "2: opacity has to be a number from 0 to 1",
            ),
            (
                "[look]\nopacity = nan",
                "2: opacity has to be a number from 0 to 1",
            ),
            ("[look]\nshadow = 1", "2: shadow has to be true or false"),
            (
                "[look]\ncurve = [0, 0, 1]",
                "2: curve has to be four numbers from 0 to 1, such as [0.17, 0.0, 0.11, 1.0]",
            ),
            (
                "[look]\nborder_active = \"#ffffff\"",
                "2: border_active has to be two colours, such as [\"#ffffff25\", \"#ffffff0e\"]",
            ),
            (
                "# My settings\nradius = 3",
                "2: radius has to be somewhere below [look]",
            ),
            ("[looks]\nradius = 3", "1: there is no [looks]"),
            // The first of several.
            (
                "[look]\nshadow_size = -1\nborder = -1",
                "2: shadow_size has to be a number from 0 to 50",
            ),
        ] {
            assert_eq!(wrong(text), wanted, "{text}");
        }
        // The parser's own words.
        for (text, line) in [
            ("[look]\nradius = 13px", "2: "),
            ("[look]\nopacity = 0,92", "2: "),
            ("[look]\nopacity = .92", "2: "),
            ("[look]\nradius 13", "2: "),
            ("[look\nradius = 13", "1: "),
            ("[look]\nradius = 1\nradius = 2", "3: "),
            ("[look]\nshadow = False", "2: "),
        ] {
            let said = wrong(text);
            println!("{text:?}\n  line {said}");
            assert!(said.starts_with(line), "{said}");
        }
    }
}
