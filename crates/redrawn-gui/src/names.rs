//! How rules and values are called.
use crate::model::{Leaf, Name, NamePart, Scope, Shown, Source, Value, What};
use crate::state::State;
use crate::words::{Tongue, W, or, say, t, tongue};
use gpui::{App, SharedString};

/// Values that take more than this are not named beside their setting.
const LONGEST: usize = 24;

/// Without the zeros and dirt that nobody wants to read.
pub fn number(number: f64) -> String {
    match number {
        _ if number.is_infinite() => "∞".into(),
        _ => ((number * 1000.).round() / 1000.).to_string(),
    }
}

/// The first of many, and how many there are.
pub fn many(word: W, first: &str, count: usize, cx: &App) -> SharedString {
    // Chinese says how many there are, and English how many more.
    let more = (tongue(cx) == Tongue::English) as usize;
    say(word, &[first, &(count - more).to_string()], cx)
}

pub fn rule(name: &Name, cx: &App) -> SharedString {
    let part = |part: &NamePart| match part {
        NamePart::Programs { first, count: 1 } => first.into(),
        NamePart::Programs { first, count } => many(W::ManyPrograms, first, *count, cx),
        NamePart::Title(title) => say(W::Title, &[title], cx),
        NamePart::Focused(true) => t(W::WithFocus, cx),
        NamePart::Focused(false) => t(W::WithoutFocus, cx),
        NamePart::Dark(true) => t(W::DarkWindows, cx),
        NamePart::Dark(false) => t(W::LightWindows, cx),
        NamePart::Hours(from, to) => say(W::Hours, &[&from.to_string(), &to.to_string()], cx),
    };
    match name {
        Name::Every => t(W::Every, cx),
        Name::Parts(all) => {
            let all: Vec<_> = all.iter().map(part).collect();
            all.join(&t(W::Join, cx)).into()
        }
        Name::Text(text) => text.into(),
    }
}

/// In a sentence. An expression is too long for that.
pub fn called(i: usize, state: &State, cx: &App) -> SharedString {
    match state.model().rules().get(i).map(|rule| &rule.name) {
        Some(Name::Text(_)) | None => say(W::Nth, &[&(i + 1).to_string()], cx),
        Some(name) => say(W::Quoted, &[&rule(name, cx)], cx),
    }
}

/// What a step is about, for the buttons that undo and redo. None for what has no name yet.
pub fn what(what: What) -> Option<W> {
    let What::Setting(leaf) = what else {
        return None;
    };
    Some(match leaf.name() {
        "corner" => W::Corner,
        "radius" => W::Radius,
        "border" => W::Border,
        "border_color" => W::BorderColour,
        "shadow" => W::Shadow,
        "shadow_opacity" => W::ShadowOpacity,
        "shadow_size" => W::ShadowSize,
        "shadow_y" => W::ShadowY,
        _ => return None,
    })
}

pub fn corner(value: &Value, cx: &App) -> SharedString {
    let name = match value {
        Value::Number(n) => return say(W::Superellipse, &[&number(*n)], cx),
        Value::List(_) => W::FourCorners,
        Value::Text(name) => match name.as_str() {
            "round" => W::Round,
            "squircle" => W::Squircle,
            "square" => W::Square,
            "bevel" => W::Bevel,
            "scoop" => W::Scoop,
            "notch" => W::Notch,
            _ => W::Drawn,
        },
        _ => W::Drawn,
    };
    t(name, cx)
}

/// As the control of the setting has it.
pub fn value(leaf: Leaf, value: &Value, cx: &App) -> String {
    match value {
        _ if leaf == Leaf::of("corner") => corner(value, cx).into(),
        Value::Number(n) => number(*n),
        Value::Bool(on) => t(if *on { W::On } else { W::Off }, cx).into(),
        Value::Text(text) => text.clone(),
        Value::List(all) => {
            let all: Vec<_> = all.iter().map(|one| self::value(leaf, one, cx)).collect();
            or(&all, cx)
        }
        Value::Table(_) => String::new(),
    }
}

/// Where the value of a setting is from, if this scope does not have its own.
pub struct From {
    /// Beside the setting.
    pub short: SharedString,
    /// What it goes back to, in a sentence.
    pub long: SharedString,
}

/// None if that cannot be told without knowing which windows there are.
pub fn from(leaf: Leaf, shown: &Shown, state: &State, cx: &App) -> Option<From> {
    if let Scope::Rule(i) = state.scope()
        && state.windows_of(i).is_none()
        && state.model().rules().get(i)?.form.is_none()
    {
        return None;
    }
    let short = |v: &Value| Some(value(leaf, v, cx)).filter(|v| v.chars().count() <= LONGEST);
    let both = |text: SharedString| From {
        short: text.clone(),
        long: text,
    };
    Some(match &shown.inherited[..] {
        [(value, source)] => {
            let from = match source {
                Source::SameTime => return Some(both(t(W::SameTime, cx))),
                Source::BuiltIn => t(W::BuiltIn, cx),
                Source::All if state.scope() == Scope::All => t(W::Follows, cx),
                Source::All => say(W::From, &[&say(W::Quoted, &[&t(W::All, cx)], cx)], cx),
                Source::Rule(i) if state.scope() == Scope::Rule(*i) => t(W::Follows, cx),
                Source::Rule(i) => say(W::From, &[&called(*i, state, cx)], cx),
            };
            From {
                long: match short(value) {
                    Some(value) => say(W::Says, &[&from, &value], cx),
                    None => from.clone(),
                },
                short: from,
            }
        }
        all => {
            let values: Vec<_> = all.iter().map(|(v, _)| value(leaf, v, cx)).collect();
            let values = or(&values, cx);
            both(match values.chars().count() <= LONGEST {
                true => say(W::Varies, &[&values], cx),
                false => t(W::VariesOnly, cx),
            })
        }
    })
}
