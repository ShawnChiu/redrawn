//! The value of a setting for a scope, and whose it is. Which rules hold, and what each of them sets, is asked of
//! redrawn-config, so that the panel says what redrawn does.
use super::value::{Kind, Leaf, Value};
use redrawn_config::look::{Act, Change, Color, Corner, Far, LOOK, Look, Style, ZOOM};
use redrawn_config::mixture::Mixture;
use redrawn_config::settings::{How, Looks, Rule, Said, changed};
use redrawn_config::{condition::Facts, curve::Curve};
use toml::de::{DeTable, DeValue};

/// Whose value it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    /// [look]
    All,
    /// By its place among the rules of the file.
    Rule(usize),
    /// Nothing says how long this takes by itself, so it takes what transition does as a whole.
    SameTime,
    /// What redrawn was started with.
    Given,
}

/// Where the rules of the file are among those of redrawn-config.
#[derive(Clone, Copy, Debug)]
pub struct Places {
    /// Those that are built in come first, so many.
    pub built_in: usize,
    pub has_look: bool,
    /// Those that redrawn was started with, after [look].
    pub given: usize,
}

impl Places {
    pub fn new(looks: &Looks, built_in: usize, given: usize) -> Self {
        let has_look = looks
            .rules
            .get(built_in)
            .is_some_and(|rule| rule.when.is_none());
        Self {
            built_in,
            has_look,
            given,
        }
    }

    pub fn first_rule(&self) -> usize {
        self.built_in + usize::from(self.has_look) + self.given
    }

    pub fn source(&self, i: usize) -> Source {
        match i {
            i if i < self.built_in => Source::BuiltIn,
            i if self.has_look && i == self.built_in => Source::All,
            i if i < self.first_rule() => Source::Given,
            i => Source::Rule(i - self.first_rule()),
        }
    }
}

/// What a rule writes by the name of a leaf, in whichever way: `parts` are those of the name.
pub fn written(what: &DeTable, parts: &[&str]) -> Option<Value> {
    fn walk(value: &DeValue, rest: &[&str]) -> Option<Value> {
        let Some((key, more)) = rest.split_first() else {
            return Some(Value::from_de(value));
        };
        match value {
            DeValue::Table(table) => walk(table.get(*key)?.get_ref(), more),
            // The short ways to write a table with one key.
            DeValue::String(_) if more.is_empty() && *key == "style" => Some(Value::from_de(value)),
            DeValue::Integer(_) | DeValue::Float(_) if more.is_empty() && *key == "time" => {
                Some(Value::from_de(value))
            }
            _ => None,
        }
    }
    let (first, rest) = parts.split_first()?;
    walk(what.get(*first)?.get_ref(), rest)
}

fn act_of(name: &str) -> Act {
    match name {
        "open" => Act::Open,
        "close" => Act::Close,
        "move" => Act::Move,
        _ => Act::Resize,
    }
}

fn far<'a>(look: &'a Look, act: &str) -> &'a Far {
    match act {
        "open" => &look.opening,
        _ => &look.closing,
    }
}

/// Whether two looks have the same in one part of one animation.
fn same_part(a: &Look, b: &Look, act: &str, part: &str) -> bool {
    let change = |look: &Look| look.change(act_of(act)).clone();
    match part {
        "style" => change(a).style == change(b).style,
        "time" => change(a).time == change(b).time,
        "curve" => change(a).curve == change(b).curve,
        "size" => far(a, act).size == far(b, act).size,
        "x" => far(a, act).away[0] == far(b, act).away[0],
        "y" => far(a, act).away[1] == far(b, act).away[1],
        "opacity" => far(a, act).opacity == far(b, act).opacity,
        _ => a.snapshot == b.snapshot,
    }
}

/// Two looks that have nothing in common. What a rule writes over both, it sets.
fn probes(base: &Look) -> [Look; 2] {
    let probe = |n: f32, curve: &str, shader: &str| {
        let mut look = base.clone();
        let change = Change {
            style: Style::Own(shader.into()),
            time: -n,
            curve: Curve::named(curve).expect("a name"),
        };
        let far = Far {
            size: -n,
            away: [-n; 2],
            opacity: -n,
        };
        (look.open, look.close) = (change.clone(), change.clone());
        (look.shift, look.resize) = (change.clone(), change);
        (look.opening, look.closing) = (far, far);
        look.snapshot = n > 1.0;
        look
    };
    [probe(1.0, "linear", "one"), probe(2.0, "ease", "other")]
}

/// What each rule writes over both `probes`.
pub fn effects(looks: &Looks) -> Vec<[Look; 2]> {
    let base = looks.look(&vec![false; looks.rules.len()]);
    let probes = probes(&base);
    let effect = |rule: &Rule| {
        let mut both = probes.clone();
        both.iter_mut().for_each(|look| rule.set(look));
        both
    };
    looks.rules.iter().map(effect).collect()
}

/// Whether a rule sets this part of an animation, by whichever of its settings, and a look that has what it sets.
fn sets_part<'a>(effect: &'a [Look; 2], act: &str, part: &str) -> Option<&'a Look> {
    let [a, b] = effect;
    same_part(a, b, act, part).then_some(a)
}

fn hex(color: Color) -> Value {
    let [r, g, b, a] = color;
    Value::Text(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
}

fn curve_name(curve: &Curve) -> Value {
    const NAMES: [&str; 9] = [
        "smooth",
        "linear",
        "ease",
        "ease-in",
        "ease-out",
        "ease-in-out",
        "overshoot",
        "bounce",
        "spring",
    ];
    let name = NAMES
        .into_iter()
        .find(|name| Curve::named(name).as_ref() == Some(curve));
    Value::text(name.unwrap_or(NAMES[0]))
}

/// What a look has, as it would be written, for what no file says: what is built in, and what follows from a style.
fn of_look(look: &Look, leaf: Leaf) -> Value {
    let four = |all: [Value; 4]| match all.iter().all(|v| *v == all[0]) {
        true => all[0].clone(),
        false => Value::List(all.into()),
    };
    let number = Value::number;
    match leaf.kind() {
        Kind::Top(name) => match name {
            "plain" => Value::Bool(look.plain),
            "radius" => four(look.radius.map(number)),
            "corner" => four(look.corner.clone().map(|corner| match corner {
                Corner::Power(n) if n.is_infinite() => Value::text("square"),
                Corner::Power(n) => number(n),
                // Only a file has such a one, and then its path is written there.
                _ => Value::text(""),
            })),
            "border" => number(look.border),
            "border_color" => {
                let [top, bottom] = look.border_color;
                match top == bottom {
                    true => hex(top),
                    false => Value::List(vec![hex(top), hex(bottom)]),
                }
            }
            "shadow" => Value::Bool(look.shadow),
            "shadow_size" => number(look.shadow_size),
            "shadow_y" => number(look.shadow_y),
            "shadow_opacity" => number(look.shadow_opacity),
            "opacity" => number(look.opacity),
            "blur" => number(look.blur),
            "blur_saturation" => number(look.blur_saturation),
            "xray" => Value::Bool(look.xray),
            "saturation" => number(look.saturation),
            "shader" => match &look.shader {
                Some(file) => Value::text(file.to_string_lossy()),
                None if look.mixture == Mixture::SAME => Value::text(""),
                None => Value::List(
                    look.mixture
                        .0
                        .iter()
                        .map(|row| Value::List(row.iter().map(|n| number(*n)).collect()))
                        .collect(),
                ),
            },
            "animation" => number(look.open.time),
            _ => curve_name(&look.open.curve),
        },
        Kind::Act(act, part) => {
            let change = look.change(act_of(act));
            match part {
                "style" => Value::text(match &change.style {
                    Style::None => "none".into(),
                    Style::Own(file) => file.to_string_lossy().into_owned(),
                    Style::BuiltIn => match act {
                        "move" => "glide".into(),
                        "resize" if look.stretch => "stretch".into(),
                        "resize" => "crop".into(),
                        _ if *far(look, act) == ZOOM => "zoom".into(),
                        _ if far(look, act).away == [0.0; 2] => "fade".into(),
                        _ => "slide".into(),
                    },
                }),
                "time" => number(change.time),
                "curve" => curve_name(&change.curve),
                "size" => number(far(look, act).size),
                "x" => number(far(look, act).away[0]),
                "y" => number(far(look, act).away[1]),
                "opacity" => number(far(look, act).opacity),
                _ => Value::Bool(look.snapshot),
            }
        }
        Kind::Fade(..) | Kind::Single(_) => unreachable!("no look says how a setting goes"),
    }
}

/// Whether a rule writes anything that the leaf goes by. `effect` is that of the rule.
pub fn sets(rule: &Rule, effect: &[Look; 2], leaf: Leaf) -> bool {
    match leaf.kind() {
        Kind::Top(name) => rule.what.contains_key(name),
        Kind::Act(act, part) => sets_part(effect, act, part).is_some(),
        Kind::Fade(part, way) => rule
            .said
            .iter()
            .any(|said| said.setting.is_none() && said.begins == way && is_about(said, part)),
        Kind::Single(name) => rule.said.iter().any(|said| said.setting == Some(name)),
    }
}

/// Whether a setting of the rule other than the leaf's own may set it as well.
pub fn reaches(rule: &Rule, leaf: Leaf) -> bool {
    let has = |name: &str| rule.what.contains_key(name);
    match leaf.kind() {
        Kind::Top(_) => false,
        Kind::Act(_, "time") => has("animation"),
        Kind::Act(_, "curve") => has("curve"),
        // A style says how far a window is when it opens or closes.
        Kind::Act(act, "size" | "x" | "y" | "opacity") => {
            written(&rule.what, &[act, "style"]).is_some()
        }
        Kind::Act(..) => false,
        Kind::Fade(..) | Kind::Single(_) => true,
    }
}

fn is_about(said: &Said, part: &str) -> bool {
    matches!(
        (&said.what, part),
        (How::Style(_), "style") | (How::Time(_), "time") | (How::Curve(_), "curve")
    )
}

/// What the rules that hold make of a leaf that is no `transition`, up to the rule `upto`, without `skip`.
pub fn of_holding(
    looks: &Looks,
    places: Places,
    effects: &[[Look; 2]],
    holding: &[bool],
    upto: usize,
    skip: Option<usize>,
    leaf: Leaf,
) -> (Value, Source) {
    let base = looks.look(&vec![false; looks.rules.len()]);
    let start = of_look(&base, leaf);
    let source = match start == of_look(&LOOK, leaf) {
        true => Source::BuiltIn,
        false => Source::Given,
    };
    let mut found = (start, source);
    let parts = leaf.parts();
    for (i, rule) in looks.rules.iter().enumerate().take(upto) {
        if !holding[i] || Some(i) == skip {
            continue;
        }
        let value = match leaf.kind() {
            // It names its file in a way of its own.
            Kind::Top("shader") if places.source(i) == Source::Given => {
                let mut look = base.clone();
                rule.set(&mut look);
                Some(of_look(&look, leaf))
            }
            Kind::Top(name) => rule
                .what
                .contains_key(name)
                .then(|| written(&rule.what, &parts).expect("it is there")),
            Kind::Act(act, part) => sets_part(&effects[i], act, part).map(|look| {
                // A name says more than what it stands for. `curve` is for all of them.
                let general = (part == "curve").then(|| written(&rule.what, &["curve"]));
                written(&rule.what, &parts)
                    .or(general.flatten())
                    .unwrap_or_else(|| of_look(look, leaf))
            }),
            Kind::Fade(..) | Kind::Single(_) => None,
        };
        if let Some(value) = value {
            found = (value, places.source(i));
        }
    }
    found
}

/// The same for `transition`. Its settings are for the changes that a rule brings, so of the rules that hold, only
/// those count that are for all changes, and the rule that the scope is about, `own`.
pub fn of_transition(
    looks: &Looks,
    places: Places,
    holding: &[bool],
    upto: usize,
    skip: Option<usize>,
    own: Option<usize>,
    leaf: Leaf,
) -> (Value, Source) {
    let (part, setting, way) = match leaf.kind() {
        Kind::Fade(part, way) => (part, None, way),
        Kind::Single(name) => ("time", Some(name), None),
        _ => unreachable!("only for transition"),
    };
    let begins = way.unwrap_or(true);
    let takes = |said: &&Said| {
        said.setting.is_none_or(|s| Some(s) == setting)
            && said.begins.is_none_or(|b| way.is_some() && b == begins)
    };
    // Whether it is said for this leaf, not only for all that this leaf is one of.
    let is_own = |said: &Said| match setting {
        Some(_) => said.setting == setting,
        None => said.begins == way && is_about(said, part),
    };
    let value_of = |change: &Change| match (setting, part) {
        (Some(_), _) if change.style == Style::None => Value::text("none"),
        (_, "style") => Value::text(match &change.style {
            Style::None => "none".into(),
            Style::BuiltIn => "fade".into(),
            Style::Own(file) => file.to_string_lossy().into_owned(),
        }),
        (_, "curve") => curve_name(&change.curve),
        _ => Value::number(change.time),
    };

    let mut said = vec![];
    let mut value = value_of(&changed(std::iter::empty()));
    let mut source = Source::BuiltIn;
    let mut said_here = false;
    let mut name = None;
    for (i, rule) in looks.rules.iter().enumerate().take(upto) {
        let counts = rule.is_general() || Some(i) == own;
        if !holding[i] || Some(i) == skip || !counts {
            continue;
        }
        said.extend(rule.said.iter().filter(takes));
        let new = value_of(&changed(said.iter().copied()));
        let here = rule.said.iter().filter(takes).any(is_own);
        if here || new != value {
            source = places.source(i);
        }
        said_here |= here;
        value = new;
        if part != "time" {
            // As it is written, which a look does not keep.
            let general = (part == "curve").then(|| written(&rule.what, &["curve"]));
            let parts = leaf.parts();
            name = written(&rule.what, &parts).or(general.flatten()).or(name);
        }
    }
    if let (Some(name), "curve") = (&name, part) {
        value = name.clone();
    } else if let (Some(Value::Text(name)), "style") = (&name, part)
        && name.to_lowercase().ends_with(".hlsl")
        && value != Value::text("none")
    {
        value = Value::text(name);
    }
    let same_time = setting.is_some() || way.is_some();
    if same_time && !said_here {
        source = Source::SameTime;
    }
    (value, source)
}

/// What is asked about: the windows of one hour that `holding` says of which rules hold.
pub fn facts(exe: &str, title: &str, dark: bool, focused: bool, hour: u32) -> Facts {
    Facts {
        exe: exe.to_lowercase(),
        title: title.to_string(),
        focused,
        dark,
        hour,
    }
}
