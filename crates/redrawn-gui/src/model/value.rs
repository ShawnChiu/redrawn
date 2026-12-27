//! What stands in the file for a setting, and the names by which the panel asks for one.
use redrawn_config::look::SETTINGS;
use toml::de::DeValue;

/// A value as it is written. Tables keep their order, which says nothing when two are compared.
#[derive(Clone, Debug)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    Table(Vec<(String, Value)>),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Table(a), Value::Table(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| other.get(k) == Some(v))
            }
            _ => false,
        }
    }
}

/// An empty table, which says nothing.
impl Default for Value {
    fn default() -> Self {
        Value::Table(vec![])
    }
}

impl Value {
    pub fn text(text: impl Into<String>) -> Self {
        Value::Text(text.into())
    }

    /// From a number of a look, without what being an f32 adds to it.
    pub fn number(number: f32) -> Self {
        Value::Number(clean(number.into()))
    }

    pub fn table<const N: usize>(entries: [(&str, Value); N]) -> Self {
        Value::Table(entries.map(|(k, v)| (k.to_string(), v)).into())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Table(all) => all.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Without the dirt that arithmetic leaves, as in 0.30000000000000004.
    pub(super) fn cleaned(self) -> Self {
        match self {
            Value::Number(n) => Value::Number(clean(n)),
            Value::List(all) => Value::List(all.into_iter().map(Value::cleaned).collect()),
            Value::Table(all) => {
                Value::Table(all.into_iter().map(|(k, v)| (k, v.cleaned())).collect())
            }
            other => other,
        }
    }

    /// As TOML.
    pub(super) fn toml(&self) -> String {
        match self {
            Value::Bool(on) => on.to_string(),
            // Never with an exponent. A whole number is written without a point.
            Value::Number(n) if n.is_infinite() => if *n > 0.0 { "inf" } else { "-inf" }.into(),
            Value::Number(n) => n.to_string(),
            Value::Text(text) => toml_edit::Value::from(text.as_str()).to_string(),
            Value::List(all) => {
                let all: Vec<_> = all.iter().map(Value::toml).collect();
                format!("[{}]", all.join(", "))
            }
            Value::Table(all) if all.is_empty() => "{}".into(),
            Value::Table(all) => {
                let all: Vec<_> = all.iter().map(|(k, v)| entry(k, &v.toml())).collect();
                format!("{{ {} }}", all.join(", "))
            }
        }
    }

    pub(super) fn from_edit(value: &toml_edit::Value) -> Self {
        use toml_edit::Value as V;
        match value {
            V::String(text) => Value::Text(text.value().clone()),
            V::Integer(v) => Value::Number(*v.value() as f64),
            V::Float(v) => Value::Number(*v.value()),
            V::Boolean(v) => Value::Bool(*v.value()),
            V::Datetime(v) => Value::Text(v.value().to_string()),
            V::Array(all) => Value::List(all.iter().map(Value::from_edit).collect()),
            V::InlineTable(all) => Value::Table(
                all.iter()
                    .map(|(k, v)| (k.to_string(), Value::from_edit(v)))
                    .collect(),
            ),
        }
    }

    pub(super) fn from_de(value: &DeValue) -> Self {
        match value {
            DeValue::String(text) => Value::text(text.as_ref()),
            DeValue::Integer(v) => Value::Number(
                i64::from_str_radix(v.as_str(), v.radix()).map_or(f64::NAN, |v| v as f64),
            ),
            DeValue::Float(v) => Value::Number(v.as_str().parse().unwrap_or(f64::NAN)),
            DeValue::Boolean(on) => Value::Bool(*on),
            DeValue::Datetime(v) => Value::Text(v.to_string()),
            DeValue::Array(all) => {
                Value::List(all.iter().map(|v| Value::from_de(v.get_ref())).collect())
            }
            DeValue::Table(all) => {
                let mut all: Vec<_> = all.iter().collect();
                all.sort_by_key(|(k, _)| k.span().start);
                let entry = |(k, v): (&toml::Spanned<_>, &toml::Spanned<DeValue>)| {
                    let k: &std::borrow::Cow<str> = k.get_ref();
                    (k.to_string(), Value::from_de(v.get_ref()))
                };
                Value::Table(all.into_iter().map(entry).collect())
            }
        }
    }
}

/// `key = value`. The keys of the settings need no quotes, but those of a file that someone wrote may.
pub(super) fn entry(key: &str, value: &str) -> String {
    format!("{key} = {value}")
}

fn clean(number: f64) -> f64 {
    let number = match number as f32 {
        // The shortest way to write the f32, not the f64 that it is equal to.
        short if f64::from(short) == number => short.to_string().parse().unwrap_or(number),
        _ => number,
    };
    let rounded = (number * 1e6).round() / 1e6;
    if rounded.is_finite() { rounded } else { number }
}

macro_rules! leaves {
    ($($name:literal)*) => { &[$(Leaf($name)),*] };
}

/// One setting of one scope, by its name as in the file, such as "opacity" or "open.time".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Leaf(&'static str);

/// All of them. Those of `transition` for one setting each are those of `SETTINGS`.
const LEAVES: &[Leaf] = leaves!(
    "plain" "radius" "corner" "border" "border_color" "shadow" "shadow_size" "shadow_y" "shadow_opacity" "opacity"
    "blur" "blur_saturation" "xray" "saturation" "shader" "animation" "curve"
    "open.style" "open.time" "open.curve" "open.size" "open.x" "open.y" "open.opacity"
    "close.style" "close.time" "close.curve" "close.size" "close.x" "close.y" "close.opacity"
    "move.style" "move.time" "move.curve"
    "resize.style" "resize.time" "resize.curve" "resize.snapshot"
    "transition.style" "transition.time" "transition.curve" "transition.in.time" "transition.out.time"
    "transition.radius" "transition.corner" "transition.border" "transition.border_color" "transition.shadow"
    "transition.shadow_size" "transition.shadow_y" "transition.shadow_opacity" "transition.opacity" "transition.xray"
    "transition.blur" "transition.blur_saturation" "transition.saturation" "transition.shader"
);

impl Leaf {
    pub fn all() -> impl Iterator<Item = Leaf> {
        LEAVES.iter().copied()
    }

    pub fn parse(name: &str) -> Option<Leaf> {
        Leaf::all().find(|leaf| leaf.0 == name)
    }

    /// For names that are written in the program. Panics for any other.
    pub fn of(name: &str) -> Leaf {
        Leaf::parse(name).unwrap_or_else(|| panic!("there is no setting {name}"))
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    pub(super) fn parts(self) -> Vec<&'static str> {
        self.0.split('.').collect()
    }

    pub(super) fn kind(self) -> Kind {
        let parts = self.parts();
        match parts[..] {
            [name] => Kind::Top(name),
            ["transition", part @ ("style" | "time" | "curve")] => Kind::Fade(part, None),
            ["transition", way @ ("in" | "out"), _] => Kind::Fade("time", Some(way == "in")),
            ["transition", name] => {
                let setting = SETTINGS.iter().find(|s| s.name == name);
                Kind::Single(setting.expect("`LEAVES` names only such").name)
            }
            [act, part] => Kind::Act(act, part),
            _ => unreachable!("`LEAVES` has no other"),
        }
    }
}

/// How the value of a leaf is found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// Written under its own name, and nothing else sets it.
    Top(&'static str),
    /// One of `open`, `close`, `move` and `resize`.
    Act(&'static str, &'static str),
    /// Of `transition` as a whole, or only for rules that begin (true) or end (false).
    Fade(&'static str, Option<bool>),
    /// How one setting goes.
    Single(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_leaf_for_every_setting_that_can_be_on_its_way() {
        for setting in SETTINGS {
            let leaf = Leaf::of(&format!("transition.{}", setting.name));
            assert_eq!(leaf.kind(), Kind::Single(setting.name));
        }
        for leaf in Leaf::all() {
            leaf.kind();
        }
    }

    #[test]
    fn numbers_have_no_rounding_dirt() {
        for (number, wanted) in [
            (Value::number(0.92), "0.92"),
            (Value::number(2.618), "2.618"),
            (Value::number(11.3), "11.3"),
            (Value::Number(f64::from(0.92_f32)).cleaned(), "0.92"),
            (Value::Number(0.1 + 0.2).cleaned(), "0.3"),
            (Value::Number(13.0), "13"),
            (Value::Number(-20.0), "-20"),
            (Value::Number(100_000.0), "100000"),
            (Value::number(0.944272), "0.944272"),
        ] {
            assert_eq!(number.toml(), wanted);
        }
    }

    #[test]
    fn values_are_written_as_toml() {
        let list = Value::List(vec![Value::text("#ffffff25"), Value::Number(1.0)]);
        assert_eq!(list.toml(), r##"["#ffffff25", 1]"##);
        let table = Value::table([("stiffness", Value::Number(800.0))]);
        assert_eq!(table.toml(), "{ stiffness = 800 }");
        for text in ["a", "a\"b", r"a\b", "a'b\"c", "中文", ""] {
            let written = format!("x = {}", Value::text(text).toml());
            let read = written.parse::<toml_edit::DocumentMut>().unwrap();
            assert_eq!(read["x"].as_str(), Some(text), "{written}");
        }
    }
}
