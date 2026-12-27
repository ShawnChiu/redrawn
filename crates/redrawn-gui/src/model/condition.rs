//! What a rule's `match` is to the panel: the fields of a form if a form can say all of it, and a name. What it means
//! is read by redrawn-config, whose tree this goes through.
use super::value::Value;
use redrawn_config::condition::{Condition, Expr, NAMES, Token, Value as Constant, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleOp {
    Is,
    Contains,
    Starts,
    Ends,
}

impl TitleOp {
    fn method(self) -> &'static str {
        match self {
            TitleOp::Is => "==",
            TitleOp::Contains => "contains",
            TitleOp::Starts => "startsWith",
            TitleOp::Ends => "endsWith",
        }
    }
}

/// All of what is set has to hold, and one of the programs is enough.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    pub exe: Vec<String>,
    pub title: Option<(TitleOp, String)>,
    pub focused: Option<bool>,
    pub dark: Option<bool>,
    /// From the first hour on, up to and without the second.
    pub hours: Option<(u8, u8)>,
}

/// What stands behind `match`.
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    Form(Form),
    Expression(String),
}

/// A part of the name of a rule in the list. The panel has the words.
#[derive(Clone, Debug, PartialEq)]
pub enum NamePart {
    /// The first of so many programs.
    Programs {
        first: String,
        count: usize,
    },
    Title(String),
    Focused(bool),
    Dark(bool),
    Hours(u8, u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    /// The condition asks for nothing.
    Every,
    Parts(Vec<NamePart>),
    /// What a form cannot say is named as it is written.
    Text(String),
}

fn is_name(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Name(i) => Some(NAMES[*i].0),
        _ => None,
    }
}

fn constant(expr: &Expr) -> Option<&Constant<'static>> {
    match expr {
        Expr::Value(value) => Some(value),
        _ => None,
    }
}

fn text_of(value: &Constant) -> Option<String> {
    match value {
        Constant::Text(text) => Some(text.to_string()),
        _ => None,
    }
}

fn hour_of(value: &Constant) -> Option<u8> {
    match value {
        Constant::Number(n) if n.fract() == 0.0 && (0.0..=23.0).contains(n) => Some(*n as u8),
        _ => None,
    }
}

/// `hour >= a` or `hour < a`.
fn hour_bound(expr: &Expr, sign: &str) -> Option<u8> {
    match expr {
        Expr::Compare(a, s, b) if *s == sign && is_name(a) == Some("hour") => hour_of(constant(b)?),
        _ => None,
    }
}

/// The names as they are written, for redrawn-config compares those of programs in small letters.
fn written_texts(value: &Value) -> Vec<String> {
    match value {
        Value::Text(expression) => match tokens(expression) {
            Ok(all) => all
                .iter()
                .filter_map(|(_, token)| match token {
                    Token::Value(value) => text_of(value),
                    _ => None,
                })
                .collect(),
            Err(_) => vec![],
        },
        Value::Table(all) => all
            .iter()
            .flat_map(|(_, value)| match value {
                Value::Text(text) => vec![text.clone()],
                Value::List(all) => all
                    .iter()
                    .filter_map(|v| match v {
                        Value::Text(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            })
            .collect(),
        _ => vec![],
    }
}

/// None if a form cannot say all of it. `written` is what stands behind `match`.
pub fn form(condition: &Condition, written: &Value) -> Option<Form> {
    // A table with an expression in it is the expression.
    let expression = matches!(written, Value::Text(_));
    let texts = written_texts(written);
    let exe = |value: &Constant| {
        let small = text_of(value)?;
        let as_written = texts.iter().find(|t| t.to_lowercase() == small);
        Some(as_written.cloned().unwrap_or(small))
    };
    let mut form = Form::default();
    let (mut from, mut to) = (None, None);
    let parts = match &condition.0 {
        Expr::All(all) => all.iter().collect(),
        one => vec![one],
    };
    for part in parts {
        match part {
            Expr::Name(_) => flag(&mut form, is_name(part)?, true)?,
            Expr::Not(inner) => flag(&mut form, is_name(inner)?, false)?,
            Expr::Compare(a, "==", b) => {
                // The name may stand on either side.
                let (name, value) = match is_name(a) {
                    Some(name) => (name, constant(b)?),
                    None => (is_name(b)?, constant(a)?),
                };
                match name {
                    "exe" if form.exe.is_empty() => form.exe = vec![exe(value)?],
                    "title" if form.title.is_none() => {
                        form.title = Some((TitleOp::Is, text_of(value)?));
                    }
                    "focused" | "dark" => match value {
                        Constant::Bool(on) => flag(&mut form, name, *on)?,
                        _ => return None,
                    },
                    "hour" if form.hours.is_none() => {
                        let hour = hour_of(value)?;
                        form.hours = Some((hour, (hour + 1) % 24));
                    }
                    _ => return None,
                }
            }
            Expr::In(left, list) => match is_name(left)? {
                "exe" if form.exe.is_empty() && !list.is_empty() => {
                    form.exe = list.iter().map(exe).collect::<Option<_>>()?;
                }
                _ => return None,
            },
            Expr::Method(left, method, of) => {
                let op = [TitleOp::Contains, TitleOp::Starts, TitleOp::Ends]
                    .into_iter()
                    .find(|op| op.method() == *method)?;
                if is_name(left)? != "title" || form.title.is_some() {
                    return None;
                }
                form.title = Some((op, text_of(constant(of)?)?));
            }
            Expr::Any(any) if expression && form.hours.is_none() => {
                let [a, b] = &any[..] else { return None };
                let (a, b) = (hour_bound(a, ">=")?, hour_bound(b, "<")?);
                if a <= b {
                    return None;
                }
                form.hours = Some((a, b));
            }
            part => {
                if let Some(hour) = hour_bound(part, ">=").filter(|_| from.is_none()) {
                    from = Some(hour);
                } else {
                    to = Some(hour_bound(part, "<").filter(|_| to.is_none())?);
                }
            }
        }
    }
    if from.is_some() || to.is_some() {
        let (from, to) = (from?, to?);
        if form.hours.is_some() || from >= to {
            return None;
        }
        form.hours = Some((from, to));
    }
    Some(form)
}

fn flag(form: &mut Form, name: &str, on: bool) -> Option<()> {
    let flag = match name {
        "focused" => &mut form.focused,
        "dark" => &mut form.dark,
        _ => return None,
    };
    flag.replace(on).is_none().then_some(())
}

/// What a rule asks for by name, to find windows that it could hold for: programs in small letters, and titles.
pub fn asked_for(condition: &Condition) -> (Vec<String>, Vec<String>) {
    fn walk(expr: &Expr, exes: &mut Vec<String>, titles: &mut Vec<String>) {
        let mut put = |of: &Expr, value: &Constant| {
            let list = match is_name(of) {
                Some("exe") => &mut *exes,
                Some("title") => &mut *titles,
                _ => return,
            };
            list.extend(text_of(value).filter(|t| !list.contains(t)));
        };
        match expr {
            Expr::Compare(a, _, b) => {
                if let Some(value) = constant(b) {
                    put(a, value);
                }
                if let Some(value) = constant(a) {
                    put(b, value);
                }
            }
            Expr::In(of, list) => list.iter().for_each(|value| put(of, value)),
            Expr::Method(of, _, value) => {
                if let Some(value) = constant(value) {
                    put(of, value);
                }
            }
            Expr::Small(e) | Expr::Not(e) | Expr::Matches(e, _) => walk(e, exes, titles),
            Expr::All(all) | Expr::Any(all) => all.iter().for_each(|e| walk(e, exes, titles)),
            Expr::Name(_) | Expr::Value(_) => {}
        }
    }
    let (mut exes, mut titles) = (vec![], vec![]);
    walk(&condition.0, &mut exes, &mut titles);
    (exes, titles)
}

/// Text in quotes, as an expression takes it: only \, " and ' can stand behind a \.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

fn list_of(exe: &[String]) -> String {
    let all: Vec<_> = exe.iter().map(|e| quoted(e)).collect();
    all.join(", ")
}

impl Form {
    /// The shortest way to write it: a table if that can say it, and else an expression.
    pub fn write(&self) -> Value {
        let plain_title = self.title.as_ref().is_none_or(|(op, _)| *op == TitleOp::Is);
        if self.hours.is_none() && plain_title {
            let mut table = vec![];
            let mut put = |key: &str, value| table.push((key.to_string(), value));
            match &self.exe[..] {
                [] => {}
                [one] => put("exe", Value::text(one)),
                all => put("exe", Value::List(all.iter().map(Value::text).collect())),
            }
            if let Some((_, title)) = &self.title {
                put("title", Value::text(title));
            }
            if let Some(on) = self.focused {
                put("focused", Value::Bool(on));
            }
            if let Some(on) = self.dark {
                put("dark", Value::Bool(on));
            }
            return Value::Table(table);
        }
        let mut parts = vec![];
        match &self.exe[..] {
            [] => {}
            [one] => parts.push(format!("exe == {}", quoted(one))),
            all => parts.push(format!("exe in [{}]", list_of(all))),
        }
        match &self.title {
            Some((TitleOp::Is, title)) => parts.push(format!("title == {}", quoted(title))),
            Some((op, title)) => {
                parts.push(format!("title.{}({})", op.method(), quoted(title)));
            }
            None => {}
        }
        for (name, flag) in [("focused", self.focused), ("dark", self.dark)] {
            if let Some(on) = flag {
                parts.push(format!("{}{name}", if on { "" } else { "!" }));
            }
        }
        if let Some((from, to)) = self.hours {
            parts.push(match from < to {
                true => format!("hour >= {from} && hour < {to}"),
                false if parts.is_empty() => format!("hour >= {from} || hour < {to}"),
                false => format!("(hour >= {from} || hour < {to})"),
            });
        }
        Value::Text(parts.join(" && "))
    }

    pub fn name(&self) -> Name {
        let mut all = vec![];
        if let Some(first) = self.exe.first() {
            let (first, count) = (first.clone(), self.exe.len());
            all.push(NamePart::Programs { first, count });
        }
        all.extend(self.title.as_ref().map(|(_, t)| NamePart::Title(t.clone())));
        all.extend(self.focused.map(NamePart::Focused));
        all.extend(self.dark.map(NamePart::Dark));
        all.extend(self.hours.map(|(from, to)| NamePart::Hours(from, to)));
        match all.is_empty() {
            true => Name::Every,
            false => Name::Parts(all),
        }
    }
}

/// What a table says, as an expression, for someone who wants to write on from there.
pub fn expression(written: &Value) -> String {
    let constant = |value: &Value| match value {
        Value::Text(text) => quoted(text),
        other => other.toml(),
    };
    let Value::Table(all) = written else {
        return match written {
            Value::Text(text) => text.clone(),
            other => other.toml(),
        };
    };
    let parts: Vec<_> = all
        .iter()
        .map(|(name, value)| match value {
            Value::List(list) => {
                let list: Vec<_> = list.iter().map(constant).collect();
                format!("{name} in [{}]", list.join(", "))
            }
            Value::Bool(on) => format!("{}{name}", if *on { "" } else { "!" }),
            value => format!("{name} == {}", constant(value)),
        })
        .collect();
    match parts.is_empty() {
        true => "true".into(),
        false => parts.join(" && "),
    }
}
