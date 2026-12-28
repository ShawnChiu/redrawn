//! How rules and values are called.
use crate::model::{Leaf, Name, NamePart, Scope, Shown, Source, Value, What};
use crate::state::State;
use crate::words::{W, or, say, t};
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
    let total = count.to_string();
    let rest = count.saturating_sub(1).to_string();
    say(
        word,
        &[("first", first), ("total", &total), ("rest", &rest)],
        cx,
    )
}

pub fn rule(name: &Name, cx: &App) -> SharedString {
    let part = |part: &NamePart| match part {
        NamePart::Programs { first, count: 1 } => first.into(),
        NamePart::Programs { first, count } => many(W::ManyPrograms, first, *count, cx),
        NamePart::Title(title) => say(W::Title, &[("title", title)], cx),
        NamePart::Focused(true) => t(W::WithFocus, cx),
        NamePart::Focused(false) => t(W::WithoutFocus, cx),
        NamePart::Dark(true) => t(W::DarkWindows, cx),
        NamePart::Dark(false) => t(W::LightWindows, cx),
        NamePart::Hours(from, to) => say(
            W::Hours,
            &[("from", &from.to_string()), ("to", &to.to_string())],
            cx,
        ),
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
    let rules = state.model().rules();
    match rules.get(i).map(|rule| &rule.name) {
        // Counted from the top of the list, where the last one of the file is.
        Some(Name::Text(_)) | None => {
            let place = rules.len().saturating_sub(i);
            say(W::Nth, &[("index", &place.to_string())], cx)
        }
        Some(name) => say(W::Quoted, &[("text", &rule(name, cx))], cx),
    }
}

/// The word for a top-level setting that can also transition on its own.
fn setting_word(name: &str) -> Option<W> {
    Some(match name {
        "corner" => W::Corner,
        "radius" => W::Radius,
        "border" => W::Border,
        "border_color" => W::BorderColour,
        "shadow" => W::Shadow,
        "shadow_opacity" => W::ShadowOpacity,
        "shadow_size" => W::ShadowSize,
        "shadow_y" => W::ShadowY,
        "opacity" => W::Opacity,
        "blur" => W::Blur,
        "blur_saturation" => W::BlurSaturation,
        "xray" => W::ShowsThrough,
        "saturation" => W::Saturation,
        "shader" => W::Tint,
        _ => return None,
    })
}

/// What a step is about, for the buttons that undo and redo. None for what has no name yet.
pub fn what(what: What, cx: &App) -> Option<SharedString> {
    let leaf = match what {
        What::Setting(leaf) => leaf,
        What::Added => return Some(t(W::AddRule, cx)),
        What::Copied => return Some(t(W::DuplicateRule, cx)),
        What::Removed => return Some(t(W::DeleteRule, cx)),
        What::Moved => return Some(t(W::RuleOrder, cx)),
        What::Condition => return Some(t(W::Condition, cx)),
    };
    if let Some(word) = setting_word(leaf.name()) {
        return Some(t(word, cx));
    }
    let pair = |a: W, b: W| say(W::Part, &[("first", &t(a, cx)), ("second", &t(b, cx))], cx);
    let act = |name: &str| match name {
        "open" => Some(W::Open),
        "close" => Some(W::CloseIt),
        "move" => Some(W::Move),
        "resize" => Some(W::Resize),
        "transition" => Some(W::Transition),
        _ => None,
    };
    Some(match leaf.name() {
        "plain" => t(W::LeaveAsIs, cx),
        "animation" => t(W::Time, cx),
        "curve" => t(W::Pace, cx),
        "transition.in.time" => pair(W::Transition, W::TransitionIn),
        "transition.out.time" => pair(W::Transition, W::TransitionOut),
        name => {
            let (head, tail) = name.split_once('.')?;
            let head = act(head)?;
            match (head, tail) {
                (_, "style") => t(head, cx),
                (_, "time") => pair(head, W::Time),
                (_, "curve") => pair(head, W::Pace),
                (W::Open, "size") => pair(head, W::SizeStart),
                (W::CloseIt, "size") => pair(head, W::SizeEnd),
                (W::Open | W::CloseIt, "x") => pair(head, W::OffsetX),
                (W::Open | W::CloseIt, "y") => pair(head, W::OffsetY),
                (W::Open, "opacity") => pair(head, W::OpacityStart),
                (W::CloseIt, "opacity") => pair(head, W::OpacityEnd),
                (W::Resize, "snapshot") => pair(head, W::Snapshot),
                (W::Transition, other) => pair(head, setting_word(other)?),
                _ => return None,
            }
        }
    })
}

pub fn corner(value: &Value, cx: &App) -> SharedString {
    let name = match value {
        Value::Number(n) => return say(W::Superellipse, &[("power", &number(*n))], cx),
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

fn curve(value: &Value, cx: &App) -> SharedString {
    let name = match value {
        Value::Text(name) => match name.as_str() {
            "smooth" => W::Smooth,
            "linear" => W::Linear,
            "ease" => W::Ease,
            "ease-in" => W::EaseIn,
            "ease-out" => W::EaseOut,
            "ease-in-out" => W::EaseInOut,
            "overshoot" => W::Overshoot,
            "bounce" => W::Bounce,
            "spring" => W::Spring,
            _ => W::OwnCurve,
        },
        Value::Table(_) => W::OwnSpring,
        _ => W::OwnCurve,
    };
    t(name, cx)
}

fn tint(value: &Value, cx: &App) -> SharedString {
    let name = match value {
        Value::Text(name) => match name.as_str() {
            "" => W::AsTheyAre,
            "warm" => W::Warm,
            "dim" => W::Dim,
            "invert" => W::Invert,
            "gray" => W::Grey,
            file => return file_name(file),
        },
        Value::List(all) if matches!(all.first(), Some(Value::List(_))) => W::Mixture,
        _ => W::OwnAmounts,
    };
    t(name, cx)
}

fn style(act: &str, value: &Value, cx: &App) -> SharedString {
    let Value::Text(name) = value else {
        return SharedString::default();
    };
    let name = match (act, name.as_str()) {
        ("transition", "none") => W::AtOnce,
        ("transition", "fade") => W::Gradually,
        ("close", "slide") => W::SlideDown,
        (_, "slide") => W::SlideIn,
        (_, "zoom") => W::Zoom,
        (_, "fade") => W::Fade,
        (_, "glide") => W::Glide,
        (_, "crop") => W::Crop,
        (_, "stretch") => W::Stretch,
        (_, "none") => W::NoAnimation,
        (_, file) => return file_name(file),
    };
    t(name, cx)
}

/// Without its folders, which nobody has room for.
fn file_name(path: &str) -> SharedString {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.to_string().into()
}

/// As the control of the setting has it.
pub fn value(leaf: Leaf, value: &Value, cx: &App) -> String {
    match (leaf.name(), value) {
        ("corner", _) => return corner(value, cx).into(),
        ("shader", _) => return tint(value, cx).into(),
        ("xray", Value::Bool(on)) => {
            let word = if *on { W::OnlyWallpaper } else { W::WindowsToo };
            return t(word, cx).into();
        }
        (name, _) => match name.rsplit_once('.').unwrap_or(("", name)) {
            (_, "curve") => return curve(value, cx).into(),
            (act, "style") => return style(act, value, cx).into(),
            _ => {}
        },
    }
    match value {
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

/// What a value comes from that the same scope gives to another setting.
fn of_the_scope(leaf: Leaf) -> W {
    match leaf.name().split_once('.') {
        Some(("open" | "close", "size" | "x" | "y" | "opacity")) => W::ByStyle,
        _ => W::Follows,
    }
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
                Source::Given => t(W::Given, cx),
                Source::All if state.scope() == Scope::All => t(of_the_scope(leaf), cx),
                Source::All => say(
                    W::From,
                    &[("source", &say(W::Quoted, &[("text", &t(W::All, cx))], cx))],
                    cx,
                ),
                Source::Rule(i) if state.scope() == Scope::Rule(*i) => t(of_the_scope(leaf), cx),
                Source::Rule(i) => say(W::From, &[("source", &called(*i, state, cx))], cx),
            };
            From {
                long: match short(value) {
                    Some(value) => say(W::Says, &[("label", &from), ("value", &value)], cx),
                    None => from.clone(),
                },
                short: from,
            }
        }
        all => {
            let values: Vec<_> = all.iter().map(|(v, _)| value(leaf, v, cx)).collect();
            let values = or(&values, cx);
            both(match values.chars().count() <= LONGEST {
                true => say(W::Varies, &[("values", &values)], cx),
                false => t(W::VariesOnly, cx),
            })
        }
    })
}
