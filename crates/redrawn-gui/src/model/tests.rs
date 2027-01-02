use super::condition::TitleOp;
use super::own::set_language;
use super::*;
use redrawn_config::look::{Corner, LOOK, Style};
use std::fs;
use std::sync::Arc;
use std::time::Duration;

/// A folder of a test's own, which is gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("redrawn-gui-model-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn model(&self, text: &str) -> Model {
        let file = self.join("config.toml");
        fs::write(&file, text).unwrap();
        Model::open(file)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn window(exe: &str, title: &str, dark: bool, focused: bool) -> Window {
    Window {
        id: 0,
        exe: exe.into(),
        title: title.into(),
        dark,
        focused,
        place: [0; 4],
    }
}

fn read_text(text: &str, folder: &Path) -> Result<Looks, Mistake> {
    super::read_text(text, folder)
}

fn desk() -> Desk {
    Desk {
        windows: vec![
            window("zen.exe", "A video - YouTube", true, true),
            window("Code.exe", "main.rs", true, false),
            window("notepad.exe", "notes.txt", false, false),
        ],
        hour: 14,
    }
}

fn number(n: f64) -> Value {
    Value::Number(n)
}

fn text(t: &str) -> Value {
    Value::text(t)
}

const ALL: Scope = Scope::All;

fn rule(i: usize) -> Scope {
    Scope::Rule(i)
}

fn set(model: &mut Model, scope: Scope, leaf: &str, value: Value) {
    let op = Op::Set(scope, Leaf::of(leaf), value);
    model.apply(op, Page::Shape, Gesture::Once).unwrap();
}

fn reset(model: &mut Model, scope: Scope, leaf: &str) {
    let op = Op::Reset(scope, Leaf::of(leaf));
    model.apply(op, Page::Shape, Gesture::Once).unwrap();
}

/// Sets and gives the new text.
fn after_set(old: &str, scope: Scope, leaf: &str, value: Value) -> String {
    let new = set_leaf(old, scope, Leaf::of(leaf), &value);
    if let Err(mistake) = read_text(&new, Path::new("")) {
        panic!("{mistake:?}\n{new}");
    }
    new
}

fn after_reset(old: &str, scope: Scope, leaf: &str) -> String {
    let len = scope_path(scope).len();
    let new = text::remove(old, &leaf_path(scope, Leaf::of(leaf)), len);
    if let Err(mistake) = read_text(&new, Path::new("")) {
        panic!("{mistake:?}\n{new}");
    }
    new
}

const EXAMPLE: &str = include_str!("../../../../docs/examples/config.toml");

/// Comments in odd places, odd spacing and several ways to write things.
const ODD: &str = r##"# top
   [ look ]   # after the header
radius=21# no blanks
   corner   =    "squircle"    # indented
border_color = [ "#ffffff25",   # top
    "#ffffff0e" ]              # bottom
open = { style = "slide",   time = 0.4 }  # inline
close.style = "fade"
saturation = 0.9
close.time = 0.3   # apart from the other one

[look.transition]   # a table of its own
time = 0.5
opacity = { time = 0.2, curve = "ease" }

   # before the rules

# about zen
[[rule]]
match = { exe = "zen.exe" }
opacity = 1
  # commented out: blur = 3

[[rule]]
  match = 'hour >= 21 || hour < 6'
  shader = "warm"
  move.curve.stiffness = 800
  move.curve.damping = 0.7
"##;

fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// The lines that are in one and not in the other.
fn changed_lines(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let mut old: Vec<String> = old.split_inclusive('\n').map(str::to_string).collect();
    let mut new: Vec<String> = new.split_inclusive('\n').map(str::to_string).collect();
    while !old.is_empty() && old.first() == new.first() {
        old.remove(0);
        new.remove(0);
    }
    while !old.is_empty() && old.last() == new.last() {
        old.pop();
        new.pop();
    }
    (old, new)
}

#[test]
fn only_the_value_that_changes_is_other_bytes() {
    for original in [
        EXAMPLE.to_string(),
        crlf(EXAMPLE),
        ODD.to_string(),
        crlf(ODD),
    ] {
        for (leaf, value, old, new) in [
            ("radius", number(20.0), "21", "20"),
            ("saturation", number(0.25), "0.9", "0.25"),
        ] {
            if !original.contains("saturation = 0.9") && leaf == "saturation" {
                continue;
            }
            let changed = after_set(&original, ALL, leaf, value);
            let line = |l: &str| l.starts_with(leaf);
            let at = original
                .split_inclusive('\n')
                .scan(0, |at, l| {
                    let here = *at;
                    *at += l.len();
                    Some((here, l))
                })
                .find(|(_, l)| line(l.trim_start()))
                .map(|(at, l)| at + l.find(old).unwrap())
                .unwrap();
            let wanted = format!("{}{new}{}", &original[..at], &original[at + old.len()..]);
            assert_eq!(changed, wanted);
        }
    }
}

#[test]
fn a_new_setting_is_a_line_of_its_own_and_reset_takes_it_away() {
    for original in [
        EXAMPLE.to_string(),
        crlf(EXAMPLE),
        ODD.to_string(),
        crlf(ODD),
    ] {
        let eol = text::eol(&original);
        let rules = original.matches("\n[[rule]]").count();
        for scope in std::iter::once(ALL).chain((0..rules).map(rule)) {
            let changed = after_set(&original, scope, "blur_saturation", number(1.5));
            if original.contains("blur_saturation = 1.8") && scope == ALL {
                continue;
            }
            let (old, new) = changed_lines(&original, &changed);
            assert!(old.is_empty(), "{old:?}");
            assert_eq!(new.len(), 1, "{new:?}");
            assert_eq!(new[0].trim(), "blur_saturation = 1.5");
            assert!(new[0].ends_with(eol));
            assert_eq!(after_reset(&changed, scope, "blur_saturation"), original);
        }
    }
}

/// Every setting with a value that it can be given.
fn samples() -> Vec<(Leaf, Vec<Value>)> {
    let spring = Value::table([("stiffness", number(600.0)), ("damping", number(0.9))]);
    let four = |v: Value| Value::List(vec![v.clone(), v.clone(), v.clone(), v]);
    let row = |a: f64, b: f64| Value::List(vec![number(a), number(b), number(0.0), number(0.0)]);
    let matrix = Value::List(vec![row(1.0, 0.0), row(0.0, 1.0), row(0.5, 0.5)]);
    let curves = vec![
        text("ease"),
        Value::List([0.1, 0.2, 0.3, 0.4].map(number).into()),
        spring,
        text("M0,100 C30,100 0,0 100,0"),
    ];
    Leaf::all()
        .map(|leaf| {
            let values = match leaf.kind() {
                Kind::Single(_) => vec![number(0.3), text("none"), number(0.0)],
                _ => match leaf.name() {
                    "plain" | "shadow" | "xray" | "resize.snapshot" => {
                        vec![Value::Bool(true), Value::Bool(false)]
                    }
                    "radius" => vec![number(7.0), four(number(3.0))],
                    "corner" => vec![
                        text("notch"),
                        number(3.3),
                        text("M0,1 C0,0.3 0.3,0 1,0"),
                        four(text("round")),
                    ],
                    "border_color" => vec![
                        text("#01020304"),
                        Value::List(vec![text("#010203ff"), text("#040506")]),
                    ],
                    "shader" => vec![
                        text(""),
                        text("dim"),
                        text("my.hlsl"),
                        Value::List([1.0, 0.9, 0.8].map(number).into()),
                        matrix.clone(),
                    ],
                    name if name.ends_with("curve") => curves.clone(),
                    "open.style" | "close.style" => {
                        vec![text("fade"), text("none"), text("burn.hlsl"), text("slide")]
                    }
                    "move.style" => vec![text("none"), text("jelly.hlsl"), text("glide")],
                    "resize.style" => vec![text("stretch"), text("crop"), text("wipe.hlsl")],
                    "transition.style" => vec![text("none"), text("fade"), text("spread.hlsl")],
                    "border" | "shadow_size" | "shadow_y" | "blur" => vec![number(4.5)],
                    name if name.ends_with(".x") || name.ends_with(".y") => vec![number(-40.0)],
                    _ => vec![number(0.35), number(1.0)],
                },
            };
            (leaf, values)
        })
        .collect()
}

/// Every way in which a value of an animation or of transition can already be written.
const FORMS: &[&str] = &[
    "",
    "[look]\n",
    "[look]\n# nothing yet\n",
    "[look]\nopen = \"zoom\"\nclose = \"fade\"\nmove = \"glide\"\nresize = \"crop\"\ntransition = \"fade\"\n",
    "[look]\ntransition = 0.4\nanimation = 0.2\ncurve = \"ease\"\n",
    "[look]\nopen = { style = \"zoom\", time = 0.3, curve = \"linear\" }\nclose = { time = 0.3 }\nmove = { curve = { stiffness = 800, damping = 0.7 } }\nresize = {}\ntransition = { time = 0.3, in = { time = 0.1 }, out = 0.2, radius = \"none\", opacity = { time = 0.5 } }\n",
    "[look]\nopen.style = \"slide\"\nopen.time = 0.3\nclose.size = 0.8\nmove.curve.stiffness = 800\nmove.curve.damping = 0.7\nresize.snapshot = false\ntransition.radius = \"none\"\ntransition.opacity.time = 0.5\ntransition.in.time = 0.2\n",
    "[look]\nradius = 13\n\n[look.open]\nstyle = \"fade\"\n\n[look.close]\ntime = 0.5\n\n[look.move.curve]\nstiffness = 900\n\n[look.resize]\n\n[look.transition]\ntime = 0.2\n\n[look.transition.out]\ntime = 0.1\n",
    "[look.open]\ntime = 0.5\n\n[[rule]]\nmatch = { dark = true }\n",
    "look.open.time = 0.5\nlook.radius = 2\n",
    "look = { open = \"zoom\", radius = 2 }\n",
    "[look]\nradius = [1, 2, 3, 4]\ncorner = [\"round\", 2, 3, \"square\"]\nborder_color = [\n  \"#000000\", # top\n  \"#ffffff\",\n]\nshader = [\n  [1, 0, 0, 0],\n  [0, 1, 0, 0],\n  [0, 0, 1, 0],\n]\n",
    "[[rule]]\nmatch.focused = false\nopacity = 0.5\n[rule.open]\ntime = 0.1\n",
    "rule = [{ match = { dark = true }, open = \"fade\" }, { match = { dark = false } }]\n",
];

/// Whether the value that is there now says what was set.
fn says(text_now: &str, scope: Scope, leaf: Leaf, value: &Value) -> bool {
    let found = text::get(text_now, &leaf_path(scope, leaf)).or_else(|| {
        // The short way to write a table.
        let mut path = leaf_path(scope, leaf);
        let key = path.pop().unwrap();
        let above = text::get(text_now, &path)?;
        let len = scope_path(scope).len();
        (text::short(&path[len..], &above) == Some(key.as_str())).then_some(above)
    });
    match (leaf.kind(), found) {
        (Kind::Single(_), Some(Value::Table(table))) => {
            let table = Value::Table(table);
            match value {
                Value::Number(_) => table.get("time") == Some(value),
                _ => table == *value,
            }
        }
        (Kind::Single(_), found) if *value == number(0.0) => found == Some(text("none")),
        (_, found) => {
            let both_same =
                matches!(value, Value::List(l) if leaf.name() == "border_color" && l[0] == l[1]);
            both_same || found.as_ref() == Some(value)
        }
    }
}

#[test]
fn every_setting_can_be_set_and_reset_in_every_form() {
    let mut count = 0;
    for form in FORMS {
        for form in [form.to_string(), crlf(form)] {
            read_text(&form, Path::new("")).unwrap_or_else(|m| panic!("{m:?}\n{form}"));
            let mut scopes = vec![ALL];
            if form.contains("rule") {
                scopes.push(rule(0));
            }
            for scope in scopes {
                for (leaf, values) in samples() {
                    for value in values {
                        check(&form, scope, leaf, &value);
                        count += 1;
                    }
                }
            }
        }
    }
    assert!(count > 3000, "{count}");
}

/// Sets and resets one setting, and looks at what else changed.
fn check(form: &str, scope: Scope, leaf: Leaf, value: &Value) {
    let context = || format!("{} = {value:?} in {scope:?} of\n{form}", leaf.name());
    let new = set_leaf(form, scope, leaf, value);
    // redrawn refuses a time beside a spring, which the panel does not offer.
    let parts = leaf.parts();
    if parts.last() == Some(&"time") && parts.len() > 1 {
        let mut curve = leaf_path(scope, leaf);
        curve.pop();
        curve.push("curve".into());
        if matches!(text::get(form, &curve), Some(Value::Table(_))) {
            return;
        }
    }
    if let Err(mistake) = read_text(&new, Path::new("")) {
        panic!("{mistake:?}\nset {}\ngives\n{new}", context());
    }
    assert!(
        says(&new, scope, leaf, value),
        "set {}\ngives\n{new}",
        context()
    );
    // Setting what is there changes nothing.
    assert_eq!(
        set_leaf(&new, scope, leaf, value),
        new,
        "twice {}",
        context()
    );

    // All else that was said is as it was.
    let (before, after) = (flat(form), flat(&new));
    let path = leaf_path(scope, leaf).join(".");
    let spring = parts.last() == Some(&"curve") && matches!(value, Value::Table(_));
    let time = path.strip_suffix("curve").map(|p| format!("{p}time"));
    for (key, old) in &before {
        let related = path == *key
            || key.starts_with(&format!("{path}."))
            || path.starts_with(&format!("{key}."))
            || spring && time.as_ref() == Some(key);
        if !related {
            assert_eq!(
                after.get(key),
                Some(old),
                "{key} after set {}\ngives\n{new}",
                context()
            );
        }
    }
    // Comments stay where they are.
    let comments = |t: &str| t.matches('#').count() - t.matches("\"#").count();
    if !matches!(value, Value::List(_)) && !matches!(leaf.name(), "shader" | "border_color") {
        assert_eq!(
            comments(&new),
            comments(form),
            "{}\ngives\n{new}",
            context()
        );
    }
    assert_eq!(
        new.contains("\r\n"),
        form.contains("\r\n") || form.is_empty() && new.contains("\r\n")
    );
    assert!(!new.replace("\r\n", "").contains('\r'), "{new:?}");
    if form.contains("\r\n") {
        assert!(!new.replace("\r\n", "").contains('\n'), "{new:?}");
    }

    let len = scope_path(scope).len();
    let gone = text::remove(&new, &leaf_path(scope, leaf), len);
    read_text(&gone, Path::new(""))
        .unwrap_or_else(|m| panic!("{m:?}\nreset {}\ngives\n{gone}", context()));
    let mut left = leaf_path(scope, leaf);
    let still = text::get(&gone, &left);
    assert_eq!(still, None, "reset {}\ngives\n{gone}", context());
    // No table that this left empty is there.
    while left.len() > len {
        left.pop();
        if left.len() > len || left == ["look"] {
            let was_empty = text::get(form, &left) == Some(Value::Table(vec![]));
            assert!(
                was_empty || text::get(&gone, &left) != Some(Value::Table(vec![])),
                "{left:?} is empty after reset {}\ngives\n{gone}",
                context()
            );
        }
    }
    // What was not there before leaves nothing behind.
    let was_there = flat(form).keys().any(|key| {
        key == &path || path.starts_with(&format!("{key}.")) || key.starts_with(&format!("{path}."))
    });
    let spring_over_time = spring && time.is_some_and(|t| flat(form).contains_key(&t));
    // A table that was empty from the start looks like one that this has emptied, and goes too.
    let mut above = leaf_path(scope, leaf);
    let empty_before = std::iter::from_fn(|| {
        above.pop();
        (above.len() >= len).then(|| text::get(form, &above))
    })
    .any(|found| found == Some(Value::Table(vec![])));
    if !was_there && !spring_over_time && !empty_before {
        assert_eq!(gone, form, "set and reset {}\nby way of\n{new}", context());
    }
}

/// Every value that a text has, by its path.
fn flat(t: &str) -> std::collections::BTreeMap<String, String> {
    fn walk(
        path: &str,
        value: &toml::de::DeValue,
        out: &mut std::collections::BTreeMap<String, String>,
    ) {
        let join = |key: &str| match path {
            "" => key.to_string(),
            path => format!("{path}.{key}"),
        };
        match value {
            toml::de::DeValue::Table(table) => {
                for (key, value) in table.iter() {
                    walk(&join(key.get_ref()), value.get_ref(), out);
                }
            }
            toml::de::DeValue::Array(all) if all.iter().any(|v| v.get_ref().is_table()) => {
                for (i, value) in all.iter().enumerate() {
                    walk(&join(&i.to_string()), value.get_ref(), out);
                }
            }
            value => {
                out.insert(path.to_string(), format!("{:?}", Value::from_de(value)));
            }
        }
    }
    let table = toml::de::DeTable::parse(t).unwrap();
    let mut out = Default::default();
    walk("", &toml::de::DeValue::Table(table.into_inner()), &mut out);
    out
}

#[test]
fn settings_are_written_in_the_short_way_until_more_is_said() {
    let start = "[look]\nopen = \"zoom\" # c\ntransition = 0.4\n";
    let more = after_set(start, ALL, "open.time", number(0.5));
    assert_eq!(
        more,
        "[look]\nopen = { style = \"zoom\", time = 0.5 } # c\ntransition = 0.4\n"
    );
    assert_eq!(after_reset(&more, ALL, "open.time"), start);
    let more = after_set(start, ALL, "transition.in.time", number(0.1));
    assert_eq!(
        more,
        "[look]\nopen = \"zoom\" # c\ntransition = { time = 0.4, in = 0.1 }\n"
    );
    assert_eq!(after_reset(&more, ALL, "transition.in.time"), start);
    // Only the time of a transition, or only a style.
    for (leaf, value, line) in [
        ("transition.time", number(0.4), "transition = 0.4"),
        (
            "transition.in.time",
            number(0.4),
            "transition = { in = 0.4 }",
        ),
        (
            "transition.opacity",
            number(0.4),
            "transition = { opacity = 0.4 }",
        ),
        ("open.style", text("fade"), "open = \"fade\""),
        ("open.time", number(0.4), "open = { time = 0.4 }"),
    ] {
        let new = after_set("", ALL, leaf, value);
        assert_eq!(new, format!("[look]\n{line}\n"));
        assert_eq!(after_reset(&new, ALL, leaf), "");
    }
}

// Values and where they are from, held against what redrawn-config makes of whole windows.

/// What a look has of a leaf that is no `transition`.
fn field(look: &Look, leaf: Leaf) -> String {
    match leaf.kind() {
        Kind::Top(name) => match name {
            "plain" => format!("{:?}", look.plain),
            "radius" => format!("{:?}", look.radius),
            "corner" => format!("{:?}", look.corner),
            "border" => format!("{:?}", look.border),
            "border_color" => format!("{:?}", look.border_color),
            "shadow" => format!("{:?}", look.shadow),
            "shadow_size" => format!("{:?}", look.shadow_size),
            "shadow_y" => format!("{:?}", look.shadow_y),
            "shadow_opacity" => format!("{:?}", look.shadow_opacity),
            "opacity" => format!("{:?}", look.opacity),
            "blur" => format!("{:?}", look.blur),
            "blur_saturation" => format!("{:?}", look.blur_saturation),
            "xray" => format!("{:?}", look.xray),
            "saturation" => format!("{:?}", look.saturation),
            "shader" => format!("{:?} {:?}", look.shader, look.mixture),
            other => unreachable!("{other} is no part of a look"),
        },
        Kind::Act(act, part) => {
            let change = match act {
                "open" => &look.open,
                "close" => &look.close,
                "move" => &look.shift,
                _ => &look.resize,
            };
            let far = if act == "open" {
                look.opening
            } else {
                look.closing
            };
            match part {
                "style" if act == "resize" && change.style != Style::None => {
                    format!("{:?} {}", change.style, look.stretch)
                }
                "style" => format!("{:?}", change.style),
                "time" => format!("{:?}", change.time),
                // Not how long a spring takes, which a later `time` takes away.
                "curve" => {
                    let mut curve = change.curve.clone();
                    curve.time = None;
                    format!("{curve:?}")
                }
                "size" => format!("{:?}", far.size),
                "x" => format!("{:?}", far.away[0]),
                "y" => format!("{:?}", far.away[1]),
                "opacity" => format!("{:?}", far.opacity),
                _ => format!("{:?}", look.snapshot),
            }
        }
        _ => unreachable!("no look says how a setting goes"),
    }
}

/// The same of a file that says only that value.
fn field_of(value: &Value, leaf: Leaf, folder: &Path) -> String {
    let text = format!("[look]\n{} = {}\n", leaf.name(), value.toml());
    let looks = read_text(&text, folder).unwrap_or_else(|m| panic!("{m:?}\n{text}"));
    field(&looks.look(&vec![true; looks.rules.len()]), leaf)
}

const LOOKS: &[&str] = &[
    "",
    "[look]\nanimation = 0.3\nopen = 'fade'\ntransition = 0.1\nopacity = 0.7\ncurve = 'linear'\nradius = 9\n",
    "[look]\nopen = { style = 'slide', x = 5 }\ntransition = { time = 0.6, curve = 'ease-in', shadow = 'none' }\nclose.opacity = 0.5\nmove = 'none'\nshader = 'dim'\n",
    "[look]\nanimation = 0.4\nopen = { curve = { stiffness = 300 } }\ncorner = 'M0,1 C0,0.3 0.3,0 1,0'\nresize.style = 'wipe.hlsl'\ntransition = 'none'\n",
];

const RULES: &[&str] = &[
    "match = { focused = false }\nopacity = 0.8\nanimation = 0.5\nsaturation = 0.3\n",
    "match = { exe = 'zen.exe' }\nopen = 'slide'\ncurve = 'ease'\nshader = 'warm'\n",
    "match = { dark = false }\nopen = { size = 0.5, time = 0.1 }\ncorner = 'squircle'\nradius = [1, 2, 3, 4]\n",
    "match = 'hour >= 9 && hour < 17'\nclose = 'none'\nmove.curve.stiffness = 700\nresize = 'stretch'\nborder_color = '#ff000080'\n",
    "match = { title = 'main.rs' }\ncurve = { stiffness = 500 }\nresize.snapshot = false\nclose = 'fade'\n",
    "match = { exe = ['Code.exe', 'notepad.exe'] }\ntransition = 'none'\nshadow = false\n",
    "match = { exe = 'zen.exe', focused = true }\ntransition = { time = 0.7, opacity = 'none', in = 0.2 }\nopacity = 1\n",
    "match = { exe = 'absent.exe' }\nblur = 0\nplain = true\ntransition.radius = 0.9\nradius = 2\nanimation = 1\n",
    "match = 'exe == \"a.exe\" || exe == \"b.exe\"'\nopen = 'burn.hlsl'\nborder = 3\nmove = 'glide'\n",
    "match = { dark = true }\ntransition.blur = { time = 0.3, curve = 'bounce' }\nblur = 30\ntransition.out.time = 0.9\n",
];

/// Some of the rules in some order, always the same ones for a number.
fn some_settings(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let mut text = LOOKS[random(LOOKS.len())].to_string();
    let mut left: Vec<&str> = RULES.to_vec();
    for _ in 0..random(5) + 1 {
        let rule = left.remove(random(left.len()));
        text.push_str("[[rule]]\n");
        text.push_str(rule);
    }
    text
}

/// The holding rules, without those after the scope.
fn masked(looks: &Looks, facts: &Facts, upto: usize) -> Vec<bool> {
    let mut holding = looks.holding(facts);
    holding[upto..].fill(false);
    holding
}

#[test]
fn the_values_of_a_scope_are_those_that_redrawn_gives_its_windows() {
    let folder = Folder::new("values");
    let desk = desk();
    let mut compared = 0;
    for seed in 0..80 {
        let settings = some_settings(seed);
        let model = folder.model(&settings);
        assert_eq!(model.broken(), None, "{settings}");
        let scopes = std::iter::once(ALL).chain((0..model.rule_count()).map(rule));
        for scope in scopes {
            let kinds = model.some_kinds(scope, &desk);
            let len = scope_path(scope).len();
            for leaf in Leaf::all() {
                if !matches!(leaf.kind(), Kind::Top(_) | Kind::Act(..))
                    || matches!(leaf.name(), "animation" | "curve")
                {
                    continue;
                }
                let shown = model.shown(scope, leaf, &desk);
                let context = || format!("{} of {scope:?}: {shown:?}\n{settings}", leaf.name());
                // Without what the scope says, as redrawn would read that.
                let without = text::remove(&settings, &leaf_path(scope, leaf), len);
                let without = read_text(&without, &folder.0).unwrap();
                let places = Places::new(&without);
                // For a window that no other rule is for.
                let mine = Model::own_rule(places, scope);
                let holding: Vec<_> = (0..without.rules.len())
                    .map(|i| Some(i) == mine || places.has_look && i == 0)
                    .collect();
                let wanted = field(&without.look(&holding), leaf);
                let said = field_of(&shown.inherited.0, leaf, &folder.0);
                assert_eq!(said, wanted, "{}", context());
                compared += 1;

                // And with it, as long as no later rule says otherwise.
                let upto = Model::upto(model.places(), scope);
                for facts in &kinds {
                    let all = field(
                        &model.read.looks.look(&model.read.looks.holding(facts)),
                        leaf,
                    );
                    let here = field(
                        &model
                            .read
                            .looks
                            .look(&masked(&model.read.looks, facts, upto)),
                        leaf,
                    );
                    if let Some(own) = &shown.own {
                        let mine = scope == ALL || model.read.looks.holding(facts)[upto - 1];
                        if mine {
                            assert_eq!(field_of(own, leaf, &folder.0), here, "{}", context());
                        }
                    }
                    if shown.later.is_empty() {
                        assert_eq!(all, here, "nothing later: {}", context());
                    }
                }
            }
        }
    }
    assert!(compared > 10_000, "{compared}");
}

#[test]
fn how_a_setting_goes_is_what_redrawn_does_when_the_rule_of_the_scope_begins_or_ends() {
    let folder = Folder::new("transitions");
    let desk = desk();
    let mut compared = 0;
    for seed in 0..300 {
        let settings = some_settings(seed);
        let model = folder.model(&settings);
        let looks = Arc::new(read_text(&settings, &folder.0).unwrap());
        for i in 0..model.rule_count() {
            let at = model.places().first_rule() + i;
            for setting in redrawn_config::look::SETTINGS {
                // Only a rule that changes a setting can be what that setting changes for.
                if !looks.rules[at].what.contains_key(setting.name) {
                    continue;
                }
                for facts in model.some_kinds(rule(i), &desk) {
                    let now = masked(&looks, &facts, at + 1);
                    if !now[at] {
                        continue;
                    }
                    let mut before = now.clone();
                    before[at] = false;
                    let (before, now) = (looks.choice(before), looks.choice(now));
                    let change = before.change(&now, setting.name);
                    let leaf = Leaf::of(&format!("transition.{}", setting.name));
                    let places = model.places();
                    let holding = masked(&looks, &facts, at + 1);
                    // What the panel says of one window.
                    let (said, _) =
                        source::of_transition(&looks, places, &holding, None, Some(at), leaf);
                    // With nothing said by setting for rules that begin, redrawn takes what is said for all.
                    let wanted = match change.style {
                        Style::None => text("none"),
                        _ => Value::number(change.time),
                    };
                    let begins_apart = looks.rules.iter().any(|r| {
                        r.said.iter().any(|s| {
                            s.begins.is_some() && s.setting.is_none_or(|s| s == setting.name)
                        })
                    });
                    if !begins_apart {
                        assert_eq!(said, wanted, "{} of rule {i}\n{settings}", setting.name);
                        compared += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

#[test]
fn begin_and_end_go_their_own_times_as_redrawn_has_them() {
    let folder = Folder::new("in-out");
    let settings = "[look]\ntransition = 0.4\n[[rule]]\nmatch = { focused = false }\nopacity = 0.5\n\
                    transition = { time = 0.3, out = 0.1 }\n";
    let model = folder.model(settings);
    let looks = Arc::new(read_text(settings, &folder.0).unwrap());
    let [off, on] = [false, true].map(|holds| looks.choice(vec![true, holds]));
    assert_eq!(off.change(&on, "opacity").time, 0.3);
    assert_eq!(on.change(&off, "opacity").time, 0.1);
    let shown = |leaf| model.shown(rule(0), Leaf::of(leaf), &desk());
    assert_eq!(shown("transition.time").own, Some(number(0.3)));
    assert_eq!(shown("transition.out.time").own, Some(number(0.1)));
    let in_time = shown("transition.in.time");
    assert_eq!(in_time.own, None);
    assert_eq!(in_time.inherited, (number(0.3), Source::SameTime));
    let opacity = shown("transition.opacity");
    assert_eq!(opacity.inherited, (number(0.3), Source::SameTime));
}

#[test]
fn a_value_is_shown_with_whose_it_is() {
    let folder = Folder::new("sources");
    let model = folder.model(
        "[look]\nopacity = 0.7\nanimation = 0.3\nopen = { time = 0.5 }\n\
         [[rule]]\nmatch = { exe = 'zen.exe' }\nopacity = 1\nopen = 'slide'\n\
         [[rule]]\nmatch = { focused = false }\nanimation = 0.9\n",
    );
    let desk = desk();
    let shown = |scope, leaf| model.shown(scope, Leaf::of(leaf), &desk);
    let saturation = shown(ALL, "saturation");
    assert_eq!(saturation.own, None);
    assert_eq!(saturation.inherited, (number(1.0), Source::BuiltIn));
    let opacity = shown(ALL, "opacity");
    assert_eq!(opacity.own, Some(number(0.7)));
    assert_eq!(opacity.later, [0]);
    assert_eq!(opacity.inherited, (number(0.854), Source::BuiltIn));
    assert_eq!(
        shown(rule(0), "opacity").inherited,
        (number(0.7), Source::All)
    );
    assert_eq!(
        shown(rule(1), "blur").inherited,
        (number(20.0), Source::BuiltIn)
    );
    // `animation` reaches into each of them, also of later rules.
    let time = shown(ALL, "open.time");
    assert_eq!(time.own, Some(number(0.5)));
    assert_eq!(time.inherited, (number(0.3), Source::All));
    assert_eq!(time.later, [1]);
    assert_eq!(
        shown(rule(0), "open.time").inherited,
        (number(0.5), Source::All)
    );
    // The `animation` of the scope itself counts.
    assert_eq!(
        shown(rule(1), "open.time").inherited,
        (number(0.9), Source::Rule(1))
    );
    assert_eq!(shown(ALL, "close.time").own, None);
    assert_eq!(
        shown(ALL, "close.time").inherited,
        (number(0.3), Source::All)
    );
    // A style says how far a window is when it begins to open.
    assert_eq!(shown(rule(0), "open.y").own, None);
    assert_eq!(
        shown(rule(0), "open.y").inherited,
        (number(60.0), Source::Rule(0))
    );
    // The rule before this one sets that for some of the same windows, which is not said here.
    assert_eq!(
        shown(rule(1), "open.style").inherited,
        (text("zoom"), Source::BuiltIn)
    );
    assert_eq!(
        shown(ALL, "open.style").inherited,
        (text("zoom"), Source::BuiltIn)
    );
    assert_eq!(
        shown(ALL, "curve").inherited,
        (text("smooth"), Source::BuiltIn)
    );
    assert_eq!(
        shown(ALL, "corner").inherited,
        (number(2.618), Source::BuiltIn)
    );
    assert_eq!(model.matching(0, &desk), [0]);
    assert_eq!(model.matching(1, &desk), [1, 2]);
    assert_eq!(model.rules_for(&desk.windows[0], 14), [0]);
}

#[test]
fn what_a_rule_does_not_set_is_shown_as_for_all_windows() {
    let folder = Folder::new("one-value");
    // After the rule that there is without a file, which is for one of the same windows.
    let mut model = Model::open(folder.join("config.toml"));
    let zen = Form {
        exe: vec!["zen.exe".into()],
        ..Form::default()
    };
    done(&mut model, Op::Add(Match::Form(zen)));
    let of = |model: &Model, leaf| model.shown(rule(1), Leaf::of(leaf), &desk()).inherited;
    for leaf in Leaf::all() {
        if matches!(leaf.kind(), Kind::Top(_) | Kind::Act(..)) {
            let all = model.shown(ALL, leaf, &desk()).inherited;
            assert_eq!(of(&model, leaf.name()), all, "{}", leaf.name());
        }
    }
    assert_eq!(of(&model, "saturation"), (number(1.0), Source::BuiltIn));
    set(&mut model, ALL, "saturation", number(0.8));
    assert_eq!(of(&model, "saturation"), (number(0.8), Source::All));
    // Another rule for the same program does not count either, but what this one brings along itself does.
    set(&mut model, rule(0), "saturation", number(0.2));
    assert_eq!(of(&model, "saturation"), (number(0.8), Source::All));
    set(&mut model, rule(1), "animation", number(0.9));
    assert_eq!(of(&model, "open.time"), (number(0.9), Source::Rule(1)));
}

#[test]
fn the_rule_there_is_without_a_file_can_be_changed_and_removed() {
    let folder = Folder::new("default-rule");
    let mut model = Model::open(folder.join("config.toml"));
    assert_eq!(model.rule_count(), 1);
    let shadow = |model: &Model, scope| model.shown(scope, Leaf::of("shadow_size"), &desk());
    assert_eq!(shadow(&model, ALL).later, [0]);
    assert_eq!(shadow(&model, rule(0)).own, Some(number(11.3)));
    set(&mut model, rule(0), "shadow_size", number(20.0));
    assert_eq!(shadow(&model, rule(0)).own, Some(number(20.0)));
    // It is gone for good, and not there again because the file says nothing.
    done(&mut model, Op::Remove(0));
    assert!(shadow(&model, ALL).later.is_empty());
    model.save().1.unwrap();
    assert_eq!(fs::read_to_string(model.path()).unwrap(), "");
    assert_eq!(Model::open(model.path()).rule_count(), 0);
}

#[test]
fn a_rule_for_programs_that_are_not_open_is_for_all_their_windows() {
    let folder = Folder::new("kinds");
    let model = folder.model(
        "[[rule]]\nmatch = { exe = 'Absent.exe' }\n\
         [[rule]]\nmatch = 'exe == \"a.exe\" || title.contains(\"x\")'\n\
         [[rule]]\nmatch = 'hour >= 21 || hour < 6'\n\
         [[rule]]\nmatch = 'exe == \"a.exe\" && exe == \"b.exe\"'\n",
    );
    let desk = desk();
    let kinds = model.kinds(rule(0), &desk);
    assert_eq!(kinds.len(), 4);
    assert!(kinds.iter().all(|f| f.exe == "absent.exe" && f.hour == 14));
    assert!(model.kinds(rule(1), &desk).iter().any(|f| f.exe == "a.exe"));
    assert!(model.kinds(rule(1), &desk).iter().any(|f| f.title == "x"));
    // Another hour if it does not hold in this one.
    assert!(model.kinds(rule(2), &desk).iter().all(|f| f.hour == 0));
    // And any window for one that is for none.
    assert!(model.kinds(rule(3), &desk).is_empty());
    let opacity = model.shown(rule(3), Leaf::of("opacity"), &desk);
    assert_eq!(opacity.inherited, (number(0.854), Source::BuiltIn));
    let (look, of) = model.picture(rule(3), &desk, true);
    assert_eq!(of.exe, OTHER);
    assert_eq!(look.opacity, LOOK.opacity);
}

#[test]
fn a_small_picture_is_of_the_rule_and_those_before_it() {
    let folder = Folder::new("picture");
    let model = folder.model(
        "[[rule]]\nmatch = { dark = true }\ncorner = 'square'\n\
         [[rule]]\nmatch = { focused = false }\ncorner = 'round'\nradius = 3\n",
    );
    let desk = desk();
    let (look, of) = model.picture(rule(0), &desk, false);
    // The one that the other rule leaves alone.
    assert_eq!(of.exe, "zen.exe");
    assert_eq!(look.corner, [const { Corner::Power(f32::INFINITY) }; 4]);
    assert_eq!(look.radius, LOOK.radius);
    assert_eq!(model.picture(rule(1), &desk, true).0.radius, [3.0; 4]);
    // That of all windows is without any of them.
    assert_eq!(model.picture(ALL, &desk, true).0, LOOK);
}

#[test]
fn a_small_picture_is_dark_or_light_as_its_window_is() {
    let folder = Folder::new("picture-dark");
    let model = folder.model(
        "[[rule]]\nmatch = { dark = true }\nradius = 3\n\
         [[rule]]\nmatch = { exe = 'notepad.exe' }\n\
         [[rule]]\nmatch = { exe = 'absent.exe', dark = false }\n\
         [[rule]]\nmatch = { exe = 'absent.exe', dark = true }\n",
    );
    let is_dark = |scope, desk: &Desk, dark| model.picture(scope, desk, dark).1.dark;
    for dark in [true, false] {
        // As Windows is, also where there is a rule for the others.
        assert_eq!(is_dark(ALL, &desk(), dark), dark);
        // As the one that is open.
        assert!(!is_dark(rule(1), &desk(), dark));
        // As the rule wants it where none is open.
        assert!(!is_dark(rule(2), &desk(), dark));
        assert!(is_dark(rule(3), &desk(), dark));
    }
    // As Windows is if the rule is for both.
    let folder = Folder::new("picture-both");
    let model = folder.model("[[rule]]\nmatch = { exe = 'absent.exe' }\n");
    for dark in [true, false] {
        assert_eq!(model.picture(rule(0), &desk(), dark).1.dark, dark);
    }
}

// Conditions.

fn forms() -> Vec<Form> {
    let exes: [&[&str]; 3] = [&[], &["Zen.exe"], &["zen.exe", "中文.exe"]];
    let titles = [
        None,
        Some((TitleOp::Is, r#"a "b" \c 'd'"#)),
        Some((TitleOp::Contains, "YouTube")),
        Some((TitleOp::Starts, r"C:\")),
        Some((TitleOp::Ends, ".pdf")),
    ];
    let flags = [None, Some(true), Some(false)];
    let hours = [
        None,
        Some((9, 17)),
        Some((21, 6)),
        Some((23, 0)),
        Some((0, 1)),
    ];
    let mut all = vec![];
    for exe in exes {
        for title in titles {
            for focused in flags {
                for dark in flags {
                    for hours in hours {
                        all.push(Form {
                            exe: exe.iter().map(|e| e.to_string()).collect(),
                            title: title.map(|(op, t)| (op, t.to_string())),
                            focused,
                            dark,
                            hours,
                        });
                    }
                }
            }
        }
    }
    all
}

/// Whether a window is one that the form asks for.
fn fits(form: &Form, facts: &Facts) -> bool {
    let exe = form.exe.is_empty() || form.exe.iter().any(|e| e.to_lowercase() == facts.exe);
    let title = form.title.as_ref().is_none_or(|(op, t)| match op {
        TitleOp::Is => facts.title == *t,
        TitleOp::Contains => facts.title.contains(t),
        TitleOp::Starts => facts.title.starts_with(t),
        TitleOp::Ends => facts.title.ends_with(t),
    });
    let hour = form.hours.is_none_or(|(from, to)| {
        let (from, to, now) = (u32::from(from), u32::from(to), facts.hour);
        match from < to {
            true => now >= from && now < to,
            false => now >= from || now < to,
        }
    });
    exe && title
        && form.focused.is_none_or(|on| on == facts.focused)
        && form.dark.is_none_or(|on| on == facts.dark)
        && hour
}

#[test]
fn a_form_is_written_and_read_back_and_means_what_it_says() {
    let folder = Folder::new("forms");
    let mut windows = vec![];
    for exe in ["zen.exe", "中文.exe", "other.exe"] {
        for title in [r#"a "b" \c 'd'"#, "YouTube", r"C:\x.pdf", ""] {
            for (dark, focused) in [(true, true), (false, false), (true, false)] {
                for hour in [0, 5, 6, 9, 16, 17, 23] {
                    windows.push(source::facts(exe, title, dark, focused, hour));
                }
            }
        }
    }
    let mut model = folder.model("");
    for form in forms() {
        let written = form.write();
        let needs_text = form.hours.is_some()
            || form
                .title
                .as_ref()
                .is_some_and(|(op, _)| *op != TitleOp::Is);
        assert_eq!(matches!(written, Value::Text(_)), needs_text, "{written:?}");
        model
            .apply(
                Op::Add(Match::Form(form.clone())),
                Page::Condition,
                Gesture::Once,
            )
            .unwrap_or_else(|e| panic!("{e:?} {written:?}"));
        assert_eq!(model.rules()[0].form.as_ref(), Some(&form), "{written:?}");
        let at = model.places().first_rule();
        for facts in &windows {
            let holds = model.read.looks.holding(facts)[at];
            assert_eq!(holds, fits(&form, facts), "{written:?} {facts:?}");
        }
        // Not written again if nothing changes, also as an expression.
        let before = model.text().to_string();
        for same in [Match::Form(form), Match::Expression(model.expression(0))] {
            let done = model.apply(Op::Condition(0, same), Page::Condition, Gesture::Once);
            assert_eq!(done, Ok(None));
        }
        assert_eq!(model.text(), before);
        model
            .apply(Op::Remove(0), Page::Condition, Gesture::Once)
            .unwrap();
        assert_eq!(model.text(), "");
    }
}

#[test]
fn what_a_form_cannot_say_stays_text() {
    let folder = Folder::new("odd");
    let form = |condition: &str| {
        let model = folder.model(&format!("[[rule]]\nmatch = {condition}\n"));
        assert_eq!(model.broken(), None, "{condition}");
        model.rules().remove(0)
    };
    for condition in [
        r#"'exe == "a.exe" || exe == "b.exe"'"#,
        r#"'!(exe == "a.exe")'"#,
        r#"'exe != "a.exe"'"#,
        r#"'title.matches("a+")'"#,
        r#"'title in ["a"]'"#,
        "{ title = ['a', 'b'] }",
        "{ focused = [true] }",
        "{ hour = [1, 2] }",
        "'hour >= 9'",
        "'hour >= 17 && hour < 9'",
        "'hour < 6 || hour >= 21'",
        "'hour > 9 && hour < 17'",
        "'focused && focused'",
        "'focused != true'",
        "'(focused && dark) && title == \"a\"'",
        r#"'title.contains("a") && title.contains("b")'"#,
        "'true'",
        "'focused || dark'",
    ] {
        let rule = form(condition);
        assert_eq!(rule.form, None, "{condition}");
        assert!(matches!(rule.name, Name::Text(_)), "{condition}");
    }
    for (condition, wanted) in [
        ("'focused'", "true"),
        ("'focused == false'", "false"),
        (r#"'"A.exe" == exe'"#, "A.exe"),
        ("{ hour = 23 }", "(23, 0)"),
        (r#"'!dark && exe in ["b.exe", "C.exe"]'"#, "C.exe"),
        (r#"{ exe = ["Zen.exe"] }"#, "Zen.exe"),
    ] {
        let found = form(condition).form;
        assert!(
            format!("{found:?}").contains(wanted),
            "{condition} {found:?}"
        );
    }
    let rule = form(r#"{ exe = ["zen.exe", "b.exe"], focused = false, hour = 21 }"#);
    assert_eq!(
        rule.name,
        Name::Parts(vec![
            NamePart::Programs {
                first: "zen.exe".into(),
                count: 2
            },
            NamePart::Focused(false),
            NamePart::Hours(21, 22),
        ])
    );
    assert_eq!(form("{}").name, Name::Every);
}

#[test]
fn a_condition_keeps_the_way_in_which_it_is_written() {
    let folder = Folder::new("condition");
    let mut model = folder.model(
        "[[rule]] # a\nmatch = { exe = \"a.exe\", focused = false } # b\nopacity = 1\n\
         [[rule]]\nmatch.dark = true\n[[rule]]\n[rule.match]\nfocused = true # c\n",
    );
    let dark = |on| {
        Match::Form(Form {
            dark: Some(on),
            ..Form::default()
        })
    };
    let change = |model: &mut Model, i, to: Match| {
        model
            .apply(Op::Condition(i, to), Page::Condition, Gesture::Once)
            .unwrap();
    };
    change(&mut model, 0, dark(false));
    change(&mut model, 1, dark(false));
    change(&mut model, 2, dark(true));
    assert_eq!(
        model.text(),
        "[[rule]] # a\nmatch = { dark = false } # b\nopacity = 1\n\
         [[rule]]\nmatch.dark = false\n[[rule]]\n[rule.match]\ndark = true\n"
    );
    change(&mut model, 0, Match::Expression("hour > 3".into()));
    change(&mut model, 2, Match::Expression("hour > 4".into()));
    change(&mut model, 1, Match::Form(Form::default()));
    assert!(
        model
            .text()
            .starts_with("[[rule]] # a\nmatch = \"hour > 3\" # b\n")
    );
    assert_eq!(model.expression(2), "hour > 4");
    assert_eq!(model.expression(1), "true");
    let wrong = model.apply(
        Op::Condition(0, Match::Expression("hour >".into())),
        Page::Condition,
        Gesture::Once,
    );
    assert!(
        matches!(wrong, Err(Refused::Wrong(Mistake { line: 2, .. }))),
        "{wrong:?}"
    );
    assert_eq!(model.expression(0), "hour > 3");
}

// Rules as blocks.

const THREE: &str = "# The file.\n\n[look]\nradius = 1\n\n# first\n# more of it\n[[rule]]\nmatch = { exe = \"a.exe\" }\n\
                     opacity = 1\n# blur = 2\n\n# A loose comment.\n\n# second\n[[rule]]\nmatch = { exe = \"b.exe\" }\n\
                     [rule.open]\ntime = 1 # s\n\n[[rule]]\nmatch = { exe = \"c.exe\" }\n";

fn done(model: &mut Model, op: Op) -> Option<Scope> {
    model.apply(op, Page::Condition, Gesture::Once).unwrap()
}

fn exes(model: &Model) -> Vec<String> {
    let exe = |r: &RuleInfo| r.form.as_ref().map_or(String::new(), |f| f.exe.join(","));
    model.rules().iter().map(exe).collect()
}

#[test]
fn rules_move_with_the_comments_before_them() {
    for three in [THREE.to_string(), crlf(THREE), THREE.trim_end().to_string()] {
        let folder = Folder::new("move");
        let mut model = folder.model(&three);
        assert_eq!(done(&mut model, Op::Move(0, 2)), Some(rule(2)));
        assert_eq!(exes(&model), ["b.exe", "c.exe", "a.exe"]);
        let moved = model.text().replace("\r\n", "\n");
        assert_eq!(
            moved.trim_end(),
            "# The file.\n\n[look]\nradius = 1\n\n# second\n[[rule]]\nmatch = { exe = \"b.exe\" }\n[rule.open]\n\
             time = 1 # s\n\n# A loose comment.\n\n[[rule]]\nmatch = { exe = \"c.exe\" }\n\n# first\n# more of it\n\
             [[rule]]\nmatch = { exe = \"a.exe\" }\nopacity = 1\n# blur = 2"
        );
        assert_eq!(model.text().ends_with('\n'), three.ends_with('\n'));
        done(&mut model, Op::Move(2, 0));
        assert_eq!(model.text(), three);
        assert_eq!(
            model.apply(Op::Move(1, 1), Page::Condition, Gesture::Once),
            Ok(None)
        );
    }
}

#[test]
fn rules_are_removed_copied_and_added() {
    let folder = Folder::new("remove");
    let mut model = folder.model(THREE);
    // The one below it in the panel, where the last one is on top.
    assert_eq!(done(&mut model, Op::Remove(1)), Some(rule(0)));
    assert_eq!(exes(&model), ["a.exe", "c.exe"]);
    assert!(
        model
            .text()
            .contains("# blur = 2\n\n# A loose comment.\n\n[[rule]]\nmatch = { exe = \"c.exe\" }")
    );
    assert!(!model.text().contains("second"));
    assert_eq!(done(&mut model, Op::Remove(1)), Some(rule(0)));
    assert!(
        model.text().ends_with("# A loose comment.\n"),
        "{}",
        model.text()
    );
    assert_eq!(done(&mut model, Op::Remove(0)), Some(ALL));
    assert_eq!(
        model.text(),
        "# The file.\n\n[look]\nradius = 1\n\n# A loose comment.\n"
    );

    let mut model = folder.model(THREE);
    assert_eq!(done(&mut model, Op::Copy(1)), Some(rule(2)));
    assert_eq!(exes(&model), ["a.exe", "b.exe", "b.exe", "c.exe"]);
    assert_eq!(model.text().matches("# second").count(), 2);
    done(&mut model, Op::Remove(2));
    assert_eq!(model.text(), THREE);

    // A new one goes to the end, and removing it gives back what there was.
    for start in [
        THREE.to_string(),
        crlf(THREE),
        EXAMPLE.to_string(),
        crlf(EXAMPLE),
        String::new(),
    ] {
        let mut model = folder.model(&start);
        let form = Form {
            focused: Some(false),
            ..Form::default()
        };
        let count = model.rule_count();
        assert_eq!(
            done(&mut model, Op::Add(Match::Form(form))),
            Some(rule(count))
        );
        let eol = text::eol(&start);
        assert!(
            model
                .text()
                .ends_with(&format!("[[rule]]{eol}match = {{ focused = false }}{eol}"))
        );
        assert!(model.text().starts_with(&start));
        set(&mut model, rule(count), "opacity", number(0.5));
        reset(&mut model, rule(count), "opacity");
        done(&mut model, Op::Remove(count));
        assert_eq!(model.text(), start);
    }
}

#[test]
fn rules_written_as_one_list_can_only_be_changed_inside() {
    let folder = Folder::new("list");
    let mut model = folder.model("rule = [{ match = { dark = true } }]\n");
    for op in [
        Op::Remove(0),
        Op::Add(Match::Form(Form::default())),
        Op::Copy(0),
    ] {
        assert_eq!(
            model.apply(op, Page::Condition, Gesture::Once),
            Err(Refused::Form)
        );
    }
    set(&mut model, rule(0), "opacity", number(0.5));
    assert_eq!(
        model.text(),
        "rule = [{ match = { dark = true }, opacity = 0.5 }]\n"
    );
    assert_eq!(
        model.apply(Op::Remove(3), Page::Condition, Gesture::Once),
        Err(Refused::NoRule)
    );
}

#[test]
fn a_value_that_redrawn_refuses_is_not_taken() {
    let folder = Folder::new("refused");
    let mut model = folder.model("[look]\nradius = 5\nmove.curve.stiffness = 800\n");
    for (leaf, value) in [
        ("radius", number(101.0)),
        ("corner", text("triangle")),
        ("move.time", number(1.0)),
        ("open.style", text("a.txt")),
    ] {
        let done = model.apply(
            Op::Set(ALL, Leaf::of(leaf), value),
            Page::Shape,
            Gesture::Once,
        );
        assert!(matches!(done, Err(Refused::Wrong(_))), "{leaf}: {done:?}");
    }
    assert_eq!(
        model.text(),
        "[look]\nradius = 5\nmove.curve.stiffness = 800\n"
    );
    assert!(model.undoes().is_none());
}

// Undo and redo.

#[test]
fn steps_go_back_and_forth_and_say_where_they_were() {
    let folder = Folder::new("undo");
    let mut model = folder.model("");
    let opacity = Leaf::of("opacity");
    let apply = |model: &mut Model, value: f64, gesture| {
        model
            .apply(Op::Set(ALL, opacity, number(value)), Page::Effects, gesture)
            .unwrap()
    };
    let at = At {
        scope: ALL,
        page: Page::Effects,
        what: What::Setting(opacity),
    };
    for value in [0.9, 0.8, 0.7] {
        apply(&mut model, value, Gesture::Drag(1));
    }
    apply(&mut model, 0.6, Gesture::Drag(2));
    let keys = |ms| Gesture::Keys(Duration::from_millis(ms));
    apply(&mut model, 0.5, keys(1000));
    apply(&mut model, 0.4, keys(1800));
    apply(&mut model, 0.3, keys(2600));
    apply(&mut model, 0.2, keys(3401));
    let value = |model: &Model| text::get(model.text(), &text::path(&["look", "opacity"]));
    for wanted in [
        Some(number(0.3)),
        Some(number(0.6)),
        Some(number(0.7)),
        None,
    ] {
        assert_eq!(model.undo(), Some(at));
        assert_eq!(value(&model), wanted);
    }
    assert_eq!(model.text(), "");
    assert_eq!((model.undoes(), model.redoes()), (None, Some(at)));
    assert_eq!(model.undo(), None);
    assert_eq!(model.redo(), Some(at));
    assert_eq!(value(&model), Some(number(0.7)));
    // A change after an undo ends what could be done again, and does not join the step before.
    apply(&mut model, 0.1, Gesture::Drag(1));
    assert!(model.redoes().is_none());
    model.undo();
    assert_eq!(value(&model), Some(number(0.7)));
    // A drag back to where it began is no step.
    model.redo();
    apply(&mut model, 0.2, Gesture::Drag(7));
    apply(&mut model, 0.1, Gesture::Drag(7));
    model.undo();
    assert_eq!(value(&model), Some(number(0.7)));
}

#[test]
fn undo_goes_to_the_rule_that_there_is_then() {
    let folder = Folder::new("undo-rules");
    let mut model = folder.model(THREE);
    done(&mut model, Op::Remove(2));
    done(&mut model, Op::Add(Match::Expression("dark".into())));
    let scope = |at: Option<At>| at.map(|at| (at.scope, at.what));
    assert_eq!(scope(model.undo()), Some((ALL, What::Added)));
    assert_eq!(scope(model.undo()), Some((rule(2), What::Removed)));
    assert_eq!(model.text(), THREE);
    assert_eq!(scope(model.redo()), Some((rule(1), What::Removed)));
    assert_eq!(scope(model.redo()), Some((rule(2), What::Added)));
}

// The file.

#[test]
fn a_file_is_made_at_the_first_real_change_with_its_folder() {
    let folder = Folder::new("first");
    let file = folder.join("redrawn").join("config.toml");
    let mut model = Model::open(&file);
    assert_eq!(model.broken(), None);
    reset(&mut model, ALL, "opacity");
    model.save().1.unwrap();
    assert!(!file.parent().unwrap().exists());
    set(&mut model, ALL, "opacity", number(0.5));
    assert!(!file.exists(), "not before it is saved");
    model.save().1.unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!("[look]\nopacity = 0.5\n\n{WITHOUT_FILE}")
    );
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(model.check(), Outside::default());
}

#[test]
fn a_byte_order_mark_and_line_ends_are_kept() {
    let folder = Folder::new("bom");
    let start = "\u{feff}[look]\r\nradius = 5 # r\r\n";
    let mut model = folder.model(start);
    set(&mut model, ALL, "radius", number(6.0));
    set(&mut model, ALL, "blur", number(6.0));
    model.save().1.unwrap();
    assert_eq!(
        fs::read(model.path()).unwrap(),
        "\u{feff}[look]\r\nradius = 6 # r\r\nblur = 6\r\n".as_bytes()
    );
}

#[test]
fn a_change_from_outside_is_read_and_ours_is_put_on_top() {
    let folder = Folder::new("outside");
    let mut model = folder.model(THREE);
    set(&mut model, rule(1), "opacity", number(0.5));
    // Someone puts a rule before the one that was changed.
    let theirs = THREE.replace(
        "# first\n",
        "[[rule]]\nmatch = { exe = \"new.exe\" }\n\n# first\n",
    );
    fs::write(model.path(), &theirs).unwrap();
    let (outside, done) = model.save();
    done.unwrap();
    assert_eq!(
        outside,
        Outside {
            changed: true,
            lost: 0
        }
    );
    let written = fs::read_to_string(model.path()).unwrap();
    assert_eq!(written, after_set(&theirs, rule(2), "opacity", number(0.5)));
    assert!(model.undoes().is_none());
    assert_eq!(model.check(), Outside::default());

    // The rule is gone: the change cannot be made, and what they wrote stays.
    set(&mut model, rule(2), "blur", number(3.0));
    fs::write(model.path(), "[look]\nradius = 2\n").unwrap();
    assert_eq!(
        model.check(),
        Outside {
            changed: true,
            lost: 1
        }
    );
    model.save().1.unwrap();
    assert_eq!(
        fs::read_to_string(model.path()).unwrap(),
        "[look]\nradius = 2\n"
    );

    // Without anything of ours it is only read, and there is nothing left to undo.
    set(&mut model, ALL, "radius", number(4.0));
    model.save().1.unwrap();
    fs::write(model.path(), "[look]\nradius = 9\n").unwrap();
    assert_eq!(
        model.check(),
        Outside {
            changed: true,
            lost: 0
        }
    );
    assert_eq!(model.text(), "[look]\nradius = 9\n");
    assert!(model.undoes().is_none());

    // Once the file is deleted, all is as before there was one.
    fs::remove_file(model.path()).unwrap();
    assert!(model.check().changed);
    assert_eq!(model.text(), WITHOUT_FILE);
    model.save().1.unwrap();
    assert!(!model.path().exists());
}

#[test]
fn an_undo_is_not_put_on_top_of_a_change_from_outside() {
    let folder = Folder::new("undo-outside");
    let mut model = folder.model("[look]\nradius = 1\n");
    set(&mut model, ALL, "radius", number(2.0));
    model.save().1.unwrap();
    model.undo();
    fs::write(model.path(), "[look]\nradius = 7\n").unwrap();
    let (outside, done) = model.save();
    done.unwrap();
    assert_eq!(
        outside,
        Outside {
            changed: true,
            lost: 1
        }
    );
    assert_eq!(model.text(), "[look]\nradius = 7\n");
}

#[test]
fn a_file_with_a_mistake_is_not_changed() {
    let folder = Folder::new("broken");
    let mut model = folder.model("[look]\nradius = 5\n");
    set(&mut model, ALL, "blur", number(3.0));
    fs::write(model.path(), "[look]\nradius = 5\nopacity = 2 # too much\n").unwrap();
    assert!(model.check().changed);
    let mistake = model.broken().unwrap();
    assert_eq!(
        (mistake.line, &mistake.text[..]),
        (3, "opacity = 2 # too much")
    );
    assert_eq!(
        mistake.why,
        Why::Says("opacity has to be a number from 0 to 1".into())
    );
    // The last good values can still be read.
    let radius = model.shown(ALL, Leaf::of("radius"), &desk());
    assert_eq!(radius.own, Some(number(5.0)));
    let op = Op::Set(ALL, Leaf::of("radius"), number(1.0));
    assert_eq!(
        model.apply(op, Page::Shape, Gesture::Once),
        Err(Refused::Broken)
    );
    assert_eq!(model.undo(), None);
    assert!(matches!(model.save(), (_, Err(SaveError::Broken))));
    // Once it is good again, what was waiting goes on top.
    fs::write(model.path(), "[look]\nradius = 6\n").unwrap();
    assert_eq!(
        model.check(),
        Outside {
            changed: true,
            lost: 0
        }
    );
    assert_eq!(model.broken(), None);
    model.save().1.unwrap();
    assert_eq!(
        fs::read_to_string(model.path()).unwrap(),
        "[look]\nradius = 6\nblur = 3\n"
    );

    fs::write(model.path(), b"[look]\n# \xff\n").unwrap();
    model.check();
    let mistake = model.broken().unwrap();
    assert_eq!((mistake.line, &mistake.why), (2, &Why::NotUtf8));
    let model = folder.model("nonsense");
    assert_eq!(model.broken().unwrap().line, 1);
}

#[test]
fn the_old_file_stays_if_saving_fails() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = Folder::new("fails");
    let start = "[look]\nradius = 5\n";
    let mut model = folder.model(start);
    set(&mut model, ALL, "radius", number(6.0));
    // In the way of the new file.
    let new = folder.join("config.toml.redrawn-new");
    fs::create_dir(&new).unwrap();
    assert!(matches!(model.save(), (_, Err(SaveError::Io))));
    assert_eq!(fs::read_to_string(model.path()).unwrap(), start);
    fs::remove_dir(&new).unwrap();
    // In the way of the old one: it may be read, but not replaced.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(model.path())
        .unwrap();
    assert!(matches!(model.save(), (_, Err(SaveError::Io))));
    assert_eq!(fs::read_to_string(model.path()).unwrap(), start);
    assert!(!new.exists());
    drop(held);
    let (outside, done) = model.save();
    done.unwrap();
    assert_eq!(outside, Outside::default());
    assert_eq!(
        fs::read_to_string(model.path()).unwrap(),
        "[look]\nradius = 6\n"
    );
}

#[test]
fn settings_that_are_a_link_are_written_where_it_points() {
    use std::os::windows::fs::symlink_file;
    let folder = Folder::new("link");
    fs::create_dir(folder.join("dotfiles")).unwrap();
    let target = folder.join("dotfiles").join("redrawn.toml");
    let link = folder.join("config.toml");
    fs::write(&target, "[look]\nradius = 5\n").unwrap();
    // A relative one, which begins where the link is.
    if let Err(e) = symlink_file(Path::new("dotfiles").join("redrawn.toml"), &link) {
        eprintln!("not tested, this account cannot make links: {e}");
        return;
    }
    let mut model = Model::open(&link);
    set(&mut model, ALL, "radius", number(6.0));
    model.save().1.unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "[look]\nradius = 6\n");
    // One that points to nothing yet.
    fs::remove_file(&target).unwrap();
    model.check();
    set(&mut model, ALL, "radius", number(7.0));
    model.save().1.unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    let wanted = format!("[look]\nradius = 7\n\n{WITHOUT_FILE}");
    assert_eq!(fs::read_to_string(&target).unwrap(), wanted);
}

// The settings of the panel.

#[test]
fn the_language_has_a_file_only_when_it_is_not_that_of_the_system() {
    let en = Language::Locale(LocaleId::EN);
    let zh = Language::Locale(LocaleId::from_code("zh-TW").unwrap());
    let folder = Folder::new("language");
    let file = folder.join("redrawn").join("panel.toml");
    assert_eq!(language(&file), Language::System);
    set_language(&file, Language::System).unwrap();
    assert!(!file.parent().unwrap().exists());
    for wanted in [en, zh] {
        set_language(&file, wanted).unwrap();
        assert_eq!(language(&file), wanted);
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "language = \"zh-TW\"\n");
    set_language(&file, Language::System).unwrap();
    assert!(!file.exists());
    // One that cannot be understood is left untouched, never overwritten or deleted.
    fs::write(&file, "language = ").unwrap();
    assert_eq!(language(&file), Language::System);
    assert!(set_language(&file, en).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "language = ");
    // Others' lines stay.
    fs::write(&file, "# mine\nsomething = 1\n").unwrap();
    set_language(&file, en).unwrap();
    set_language(&file, Language::System).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# mine\nsomething = 1\n"
    );
}

#[test]
fn unreadable_or_broken_panel_settings_are_not_wiped_or_rewritten() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = Folder::new("own-broken");
    let file = folder.join("panel.toml");
    let sample = Place {
        at: [100, 100],
        size: [540, 720],
    };

    // Syntax error: neither overwritten nor deleted.
    let broken = "language = \n# keep me\n";
    fs::write(&file, broken).unwrap();
    assert!(set_language(&file, Language::System).is_err());
    assert!(set_place(&file, sample).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), broken);

    // Non-UTF-8 bytes: neither overwritten nor deleted.
    let bad_utf8 = b"language = \xff\n";
    fs::write(&file, bad_utf8).unwrap();
    assert!(set_language(&file, Language::System).is_err());
    assert!(set_place(&file, sample).is_err());
    assert_eq!(fs::read(&file).unwrap(), bad_utf8);

    // Locked by another process: fails without deleting or wiping.
    let good = "language = \"zh-TW\"\n# mine\n";
    fs::write(&file, good).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    assert!(set_language(&file, Language::System).is_err());
    assert!(set_place(&file, sample).is_err());
    drop(held);
    assert_eq!(fs::read_to_string(&file).unwrap(), good);

    // Unchanged content is not rewritten (succeeds even while read-only).
    let before = fs::metadata(&file).unwrap().permissions();
    let mut locked = before.clone();
    locked.set_readonly(true);
    fs::set_permissions(&file, locked).unwrap();
    let zh = Language::Locale(LocaleId::from_code("zh-TW").unwrap());
    set_language(&file, zh).unwrap();
    fs::set_permissions(&file, before).unwrap();
}

#[test]
fn panel_settings_keep_a_byte_order_mark() {
    let folder = Folder::new("own-bom");
    let file = folder.join("panel.toml");
    let bom = b"\xef\xbb\xbf";
    fs::write(&file, [bom, b"[extra]\nfoo = 1\n".as_slice()].concat()).unwrap();
    let en = Language::Locale(LocaleId::EN);
    set_language(&file, en).unwrap();
    let raw = fs::read(&file).unwrap();
    assert!(raw.starts_with(bom), "{raw:?}");
    let body = std::str::from_utf8(&raw[bom.len()..]).unwrap();
    assert!(!body.contains('\u{feff}'), "{body:?}");
    assert!(body.parse::<toml_edit::DocumentMut>().is_ok(), "{body:?}");
    assert_eq!(language(&file), en);

    let where_it_is = Place {
        at: [50, 60],
        size: [540, 720],
    };
    set_place(&file, where_it_is).unwrap();
    assert_eq!(place(&file), Some(where_it_is));
    assert!(fs::read(&file).unwrap().starts_with(bom));

    // Removing the only key in a BOM file deletes the empty file.
    fs::write(&file, [bom, b"language = \"en\"\n".as_slice()].concat()).unwrap();
    set_language(&file, Language::System).unwrap();
    assert!(!file.exists());
}

#[test]
fn symlinked_panel_settings_stay_a_link_when_cleared() {
    use std::os::windows::fs::symlink_file;
    let folder = Folder::new("own-link");
    fs::create_dir(folder.join("dotfiles")).unwrap();
    let target = folder.join("dotfiles").join("panel.toml");
    let link = folder.join("panel.toml");
    fs::write(&target, "language = \"en\"\n").unwrap();
    if let Err(e) = symlink_file(Path::new("dotfiles").join("panel.toml"), &link) {
        eprintln!("not tested, this account cannot make links: {e}");
        return;
    }
    set_language(&link, Language::System).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "");
    assert_eq!(language(&link), Language::System);
}

#[test]
fn child_header_before_parent_does_not_misplace_root_keys_or_headers() {
    let folder = Folder::new("child-before-parent");

    // Root dotted key inserted before the earliest header, not inside [look.open.curve] or [[rule]].
    let start = "[look.open.curve]\nstiffness = 800\n\n[[rule]]\nmatch = { dark = true }\n\n[look.open]\nstyle = \"zoom\"\n";
    let mut model = folder.model(start);
    set(&mut model, ALL, "radius", number(10.0));
    assert!(
        model
            .text()
            .starts_with("look.radius = 10\n[look.open.curve]\n"),
        "{}",
        model.text()
    );
    read_text(model.text(), Path::new("")).unwrap();

    // panel.toml with child table before parent table.
    let own = folder.join("panel.toml");
    fs::write(&own, "[a.b]\nx = 1\n\n[a]\n").unwrap();
    let en = Language::Locale(LocaleId::EN);
    set_language(&own, en).unwrap();
    assert_eq!(language(&own), en);
    assert!(
        fs::read_to_string(&own)
            .unwrap()
            .starts_with("language = \"en\"\n[a.b]\n")
    );

    // with_header inserts [look] before the earliest header even when rules come after a child table.
    let with_rules = "[a.b]\nx = 1\n\n[[rule]]\nmatch = { dark = true }\n\n[a]\ny = 2\n";
    let added = text::set(
        with_rules,
        &text::path(&["look", "radius"]),
        1,
        &number(10.0),
    );
    assert!(
        added.starts_with("[look]\nradius = 10\n\n[a.b]\n"),
        "{added}"
    );
}

#[test]
fn save_reports_outside_changes_even_when_writing_fails() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = Folder::new("save-outside-err");
    let start = "[look]\nradius = 5\n\n[[rule]]\nmatch = { focused = false }\n\n[[rule]]\nmatch = { dark = true }\n";
    let mut model = folder.model(start);
    set(&mut model, ALL, "radius", number(9.0));
    set(&mut model, rule(1), "blur", number(4.0));

    // Delete rule 1 externally and block renaming so file::read succeeds while file::write fails.
    let shorter = "[look]\nradius = 5\n\n[[rule]]\nmatch = { focused = false }\n";
    fs::write(model.path(), shorter).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(model.path())
        .unwrap();
    let (outside, done) = model.save();
    drop(held);
    assert_eq!(
        outside,
        Outside {
            changed: true,
            lost: 1
        }
    );
    assert!(matches!(done, Err(SaveError::Io)));
    assert!(model.has_pending());
    assert_eq!(model.rule_count(), 1);

    // Broken file on save also reports outside.changed and preserves pending.
    fs::write(model.path(), "[look]\nradius = broken\n").unwrap();
    let (outside, done) = model.save();
    assert!(outside.changed);
    assert!(matches!(done, Err(SaveError::Broken)));
    assert!(model.has_pending());
}

#[test]
fn the_place_of_the_window_is_kept_beside_the_language() {
    let folder = Folder::new("place");
    let file = folder.join("panel.toml");
    assert_eq!(place(&file), None);
    let en = Language::Locale(LocaleId::EN);
    set_language(&file, en).unwrap();
    // A screen on the left of the first one has places below zero.
    let left = Place {
        at: [-1200, 40],
        size: [540, 720],
    };
    set_place(&file, left).unwrap();
    assert_eq!(place(&file), Some(left));
    assert_eq!(language(&file), en);
    set_language(&file, Language::System).unwrap();
    assert_eq!(place(&file), Some(left));
    fs::write(&file, "window = [1, 2, 3]\n").unwrap();
    assert_eq!(place(&file), None);
}

#[test]
fn on_top_is_kept_beside_the_language_and_removed_when_default() {
    let folder = Folder::new("on-top");
    let file = folder.join("panel.toml");
    assert!(on_top(&file));
    assert!(!file.exists());
    // Default writes nothing.
    set_on_top(&file, true).unwrap();
    assert!(!file.exists());
    set_on_top(&file, false).unwrap();
    assert!(!on_top(&file));
    assert_eq!(fs::read_to_string(&file).unwrap().trim(), "on_top = false");
    // Coexists with language, and removing it leaves language intact.
    let en = Language::Locale(LocaleId::EN);
    set_language(&file, en).unwrap();
    assert!(!on_top(&file));
    assert_eq!(language(&file), en);
    set_on_top(&file, true).unwrap();
    assert!(on_top(&file));
    assert_eq!(language(&file), en);
    assert_eq!(
        fs::read_to_string(&file).unwrap().trim(),
        "language = \"en\""
    );
    // Back to default with no other keys deletes panel.toml.
    set_language(&file, Language::System).unwrap();
    assert!(!file.exists());
    // An invalid value falls back to true.
    fs::write(&file, "on_top = \"no\"\n").unwrap();
    assert!(on_top(&file));
}

#[test]
fn find_rule_and_replayed_track_rules_across_outside_changes() {
    let folder = Folder::new("find-replayed");
    let start = "\
[[rule]]
match = { focused = false }
border = 1

[[rule]]
match = { dark = false }
opacity = 0.9

[[rule]]
match = { dark = false }
radius = 8
";
    let mut model = folder.model(start);
    let unfocused = model.rule_match(0).unwrap();
    let light = model.rule_match(1).unwrap();
    assert_eq!(model.find_rule(0, &unfocused), Some(0));
    assert_eq!(model.find_rule(2, &light), Some(2));
    assert_eq!(model.find_rule(0, &light), None);

    // Inserting a rule above shifts the unique rule and leaves the duplicate ambiguous for index 1.
    let inserted = format!("[[rule]]\nmatch = {{ exe = \"x.exe\" }}\n\n{start}");
    fs::write(model.path(), &inserted).unwrap();
    assert!(model.check().changed);
    assert_eq!(model.find_rule(0, &unfocused), Some(1));
    assert_eq!(model.find_rule(2, &light), Some(2));
    assert_eq!(model.find_rule(1, &light), None);
    assert_eq!(model.replayed(), None);

    // Replaying Copy(1) after another insert at the top reports the copy's new index (3).
    model
        .apply(Op::Copy(1), Page::Shape, Gesture::Once)
        .unwrap();
    let inserted2 = format!("[[rule]]\nmatch = {{ exe = \"y.exe\" }}\n\n{inserted}");
    fs::write(model.path(), &inserted2).unwrap();
    let (outside, done) = model.save();
    done.unwrap();
    assert_eq!(
        outside,
        Outside {
            changed: true,
            lost: 0
        }
    );
    assert_eq!(model.replayed(), Some(Scope::Rule(3)));

    // A lost operation leaves replayed as None.
    model
        .apply(Op::Copy(0), Page::Shape, Gesture::Once)
        .unwrap();
    fs::write(model.path(), "[[rule]]\nmatch = { exe = \"z.exe\" }\n").unwrap();
    let (outside, done) = model.save();
    done.unwrap();
    assert_eq!(
        outside,
        Outside {
            changed: true,
            lost: 1
        }
    );
    assert_eq!(model.replayed(), None);
}
