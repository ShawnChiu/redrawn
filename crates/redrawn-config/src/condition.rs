//! What stands behind `match` in a rule: a table, or an expression in a part of CEL, with the same meaning as there.
use regex_lite::{Regex, RegexBuilder};
use std::borrow::Cow;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// What is known of a window, and of the time, when it is decided which rules are for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// In small letters.
    pub exe: String,
    pub title: String,
    pub focused: bool,
    pub dark: bool,
    /// From 0 to 23.
    pub hour: u32,
}

/// Every name that can be asked for, whether it can change while a window is there, and its value, which also says of
/// what kind it is.
pub const NAMES: &[(&str, bool, Get)] = &[
    ("exe", STAYS, |f| Value::Text(Cow::Borrowed(&f.exe))),
    ("title", CHANGES, |f| Value::Text(Cow::Borrowed(&f.title))),
    ("focused", CHANGES, |f| Value::Bool(f.focused)),
    ("dark", CHANGES, |f| Value::Bool(f.dark)),
    ("hour", CHANGES, |f| Value::Number(f.hour.into())),
];

const STAYS: bool = false;
const CHANGES: bool = true;

pub type Get = for<'a> fn(&'a Facts) -> Value<'a>;

const METHODS: [&str; 4] = ["contains", "startsWith", "endsWith", "matches"];
/// Those that stand between two parts, or around them. A longer one comes before its beginning.
const SIGNS: [&str; 16] = [
    "||", "&&", "==", "!=", "<=", ">=", "<", ">", "!", "-", "(", ")", "[", "]", ",", ".",
];
/// How deeply an expression can be nested. Each level takes some of the stack, which must not run out: up to 18 KB
/// without optimisations, of the 1 MB that the program has.
const MOST: usize = 16;

const TEXT: &str = "text";
const NUMBER: &str = "a number";
const BOOL: &str = "true or false";

#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub enum Value<'a> {
    Text(Cow<'a, str>),
    Number(f64),
    Bool(bool),
}

impl Value<'_> {
    fn kind(&self) -> &'static str {
        match self {
            Value::Text(_) => TEXT,
            Value::Number(_) => NUMBER,
            Value::Bool(_) => BOOL,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pattern(Regex);

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Name(usize),
    Value(Value<'static>),
    /// In small letters, to be compared with the name of a program.
    Small(Box<Expr>),
    Not(Box<Expr>),
    All(Vec<Expr>),
    Any(Vec<Expr>),
    Compare(Box<Expr>, &'static str, Box<Expr>),
    In(Box<Expr>, Vec<Value<'static>>),
    Method(Box<Expr>, &'static str, Box<Expr>),
    Matches(Box<Expr>, Pattern),
}

impl Expr {
    fn value<'a>(&'a self, facts: &'a Facts) -> Value<'a> {
        let text = |e: &'a Expr| match e.value(facts) {
            Value::Text(text) => text,
            _ => Cow::Borrowed(""), // `read` lets nothing else through.
        };
        Value::Bool(match self {
            Expr::Name(name) => return NAMES[*name].2(facts),
            Expr::Value(Value::Text(text)) => return Value::Text(Cow::Borrowed(text)),
            Expr::Value(value) => return value.clone(),
            Expr::Small(e) => return Value::Text(text(e).to_lowercase().into()),
            Expr::Not(e) => !e.holds(facts),
            Expr::All(all) => all.iter().all(|e| e.holds(facts)),
            Expr::Any(any) => any.iter().any(|e| e.holds(facts)),
            Expr::Compare(a, sign, b) => {
                let (a, b) = (a.value(facts), b.value(facts));
                match *sign {
                    "==" => a == b,
                    "!=" => a != b,
                    "<" => a < b,
                    "<=" => a <= b,
                    ">" => a > b,
                    _ => a >= b,
                }
            }
            Expr::In(e, list) => list.contains(&e.value(facts)),
            Expr::Method(e, method, of) => {
                let (all, part) = (text(e), text(of));
                match *method {
                    "contains" => all.contains(&*part),
                    "startsWith" => all.starts_with(&*part),
                    _ => all.ends_with(&*part),
                }
            }
            Expr::Matches(e, pattern) => pattern.0.is_match(&text(e)),
        })
    }

    fn holds(&self, facts: &Facts) -> bool {
        self.value(facts) == Value::Bool(true)
    }

    fn is_exe(&self) -> bool {
        matches!(self, Expr::Name(name) if NAMES[*name].0 == "exe")
    }

    /// As it has to be where the other side is the name of a program, whose case says nothing.
    fn small(self) -> Expr {
        match self {
            Expr::Value(value) => Expr::Value(small(value)),
            e if e.is_exe() => e,
            e => Expr::Small(e.into()),
        }
    }
}

fn small(value: Value<'static>) -> Value<'static> {
    match value {
        Value::Text(text) => Value::Text(text.to_lowercase().into()),
        other => other,
    }
}

/// Refuses what no program can be called, or the rule would be for no window and nobody would know why.
fn check_program(name: &Value) -> Result<(), String> {
    match name {
        Value::Text(name) if !name.contains('.') || name.contains(['\\', '/']) => {
            Err(r#"exe has to be the file name of a program, such as "notepad.exe""#.into())
        }
        _ => Ok(()),
    }
}

/// Which windows a rule is for, and when. With all of the `NAMES` that it asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition(pub Expr, pub Vec<usize>);

impl Condition {
    /// From what stands behind `match`: a table or an expression. A mistake is told with the byte of the file at which
    /// it is.
    pub(crate) fn read(value: &Spanned<DeValue>) -> Result<Self, (usize, String)> {
        match value.get_ref() {
            DeValue::String(text) => {
                let read = tokens(text).and_then(|tokens| Parser::new(tokens).whole());
                read.map_err(|(at, what)| (in_file(value, text, at), what))
            }
            DeValue::Table(table) => from_table(table),
            _ => {
                let what = r#"match has to be a table, such as { exe = "zen.exe" }, or an expression, such as "focused""#;
                Err((value.span().start, what.into()))
            }
        }
    }

    pub(crate) fn holds(&self, facts: &Facts) -> bool {
        self.0.holds(facts)
    }

    /// Whether it asks for this, such as the title, which has to be fetched for each window every time.
    pub(crate) fn asks_for(&self, what: &str) -> bool {
        self.1.iter().any(|name| NAMES[*name].0 == what)
    }

    /// Whether it can begin or cease to hold for a window that is there.
    pub(crate) fn can_change(&self) -> bool {
        self.1.iter().any(|name| NAMES[*name].1)
    }
}

/// The byte of the file at which byte `at` of a string is. Only the length of what is written is known here, which says
/// how many quotes there are and whether there are escapes. The line is right, unless a `\` has joined two lines.
fn in_file(value: &Spanned<DeValue>, text: &str, at: usize) -> usize {
    let span = value.span();
    let mut more = span.len().saturating_sub(text.len());
    let mut escapes = 0;
    // These are the lengths of the quotes alone, with the line break that may follow three of them.
    if !matches!(more, 2 | 6..=8) {
        more = more.saturating_sub(text.matches('\\').count());
        escapes = text.as_bytes()[..at]
            .iter()
            .filter(|b| **b == b'\\')
            .count();
    }
    let before = match more {
        ..6 => 1,
        6 => 3,
        7 => 4,
        _ => 5,
    };
    (span.start + before + at + escapes).min(span.end - 1)
}

fn all(mut parts: Vec<Expr>) -> Expr {
    match parts.len() {
        1 => parts.remove(0),
        _ => Expr::All(parts),
    }
}

fn find(name: &str) -> Result<usize, String> {
    let found = NAMES.iter().position(|(n, ..)| *n == name);
    found.ok_or_else(|| {
        let names: Vec<_> = NAMES.iter().map(|(n, ..)| *n).collect();
        let (last, others) = names.split_last().expect("there are names");
        let others = others.join(", ");
        format!("there is no {name} to ask for, only {others} and {last}")
    })
}

fn from_table(table: &DeTable) -> Result<Condition, (usize, String)> {
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by_key(|(key, _)| key.span().start);
    let mut parts = vec![];
    let mut names = vec![];
    for (key, value) in entries {
        let name = find(key.get_ref()).map_err(|what| (key.span().start, what))?;
        names.push(name);
        let kind = NAMES[name].2(&Facts::default()).kind();
        let name = Expr::Name(name);
        let read = |value: &Spanned<DeValue>| {
            let found = match value.get_ref() {
                DeValue::String(text) => Some(Value::Text(text.to_string().into())),
                DeValue::Boolean(on) => Some(Value::Bool(*on)),
                DeValue::Integer(v) => i64::from_str_radix(v.as_str(), v.radix())
                    .ok()
                    .map(|v| Value::Number(v as f64)),
                DeValue::Float(v) => v.as_str().parse().ok().map(Value::Number),
                _ => None,
            };
            let found = found.filter(|v| v.kind() == kind);
            if let Some(found) = found.as_ref().filter(|_| name.is_exe()) {
                check_program(found).map_err(|what| (value.span().start, what))?;
            }
            let found = found.map(|v| if name.is_exe() { small(v) } else { v });
            found.ok_or_else(|| {
                let wanted = match kind {
                    TEXT => r#"text, such as "zen.exe""#,
                    NUMBER => "a number, such as 9",
                    _ => BOOL,
                };
                let what = format!("{} has to be {wanted}, or a list of these", key.get_ref());
                (value.span().start, what)
            })
        };
        parts.push(match value.get_ref() {
            DeValue::Array(list) => {
                let list = list.iter().map(read).collect::<Result<_, _>>()?;
                Expr::In(name.into(), list)
            }
            _ => {
                let value = Expr::Value(read(value)?);
                Expr::Compare(name.into(), "==", value.into())
            }
        });
    }
    Ok(Condition(all(parts), names))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Token<'a> {
    Word(&'a str),
    Value(Value<'static>),
    Sign(&'static str),
    End,
}

/// What is wrong in an expression, and at which byte of it.
pub type Wrong = (usize, String);

fn wrong<T>(at: usize, what: impl Into<String>) -> Result<T, Wrong> {
    Err((at, what.into()))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Each with the byte at which it begins.
pub fn tokens(text: &str) -> Result<Vec<(usize, Token<'_>)>, Wrong> {
    let mut all = vec![];
    let mut at = 0;
    // The end is told as at the last thing before it, which is in the line that lacks something.
    let end = text.trim_ascii_end().len().saturating_sub(1);
    loop {
        let rest = text[at..].trim_ascii_start();
        at = text.len() - rest.len();
        let Some(first) = rest.chars().next() else {
            all.push((end, Token::End));
            return Ok(all);
        };
        let is_number = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
        let is_fraction = |text: &str| text.strip_prefix('.').is_some_and(is_number);
        let (token, length) = if is_number(rest) || is_fraction(rest) {
            let digits = |from: usize| {
                let others = rest[from..].find(|c: char| !c.is_ascii_digit());
                others.map_or(rest.len(), |n| from + n)
            };
            let mut length = digits(0);
            if is_fraction(&rest[length..]) {
                length = digits(length + 1);
            }
            let number = rest[..length].parse();
            let number = number.ok().filter(|_| !rest[length..].starts_with(is_word));
            let wanted = "a number has to be whole or decimal, such as 9 or 0.5";
            let number = number.ok_or((at, wanted.to_string()))?;
            (Token::Value(Value::Number(number)), length)
        } else if let Some(sign) = SIGNS.iter().find(|sign| rest.starts_with(**sign)) {
            (Token::Sign(sign), sign.len())
        } else if first == '"' || first == '\'' || rest.starts_with("r\"") || rest.starts_with("r'")
        {
            string(rest).map_err(|(n, what)| (at + n, what))?
        } else if is_word(first) {
            let length = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let word = &rest[..length];
            match word {
                "and" => return wrong(at, "write && instead of and"),
                "or" => return wrong(at, "write || instead of or"),
                "not" => return wrong(at, "write ! instead of not"),
                _ => (Token::Word(word), length),
            }
        } else {
            let what = match first {
                '&' => "write && instead of &".into(),
                '|' => "write || instead of |".into(),
                '=' => "write == instead of = to compare two values".into(),
                '?' | ':' => "? : is not taken, write it with &&, || and ! instead".into(),
                '+' | '*' | '/' | '%' => {
                    format!("{first} is not taken, for nothing can be calculated here")
                }
                _ => format!("{first} means nothing here, text has to be in quotes"),
            };
            return wrong(at, what);
        };
        all.push((at, token));
        at += length;
    }
}

/// Text in quotes, which `text` begins with, and how long it is as written.
fn string(text: &str) -> Result<(Token<'static>, usize), Wrong> {
    let raw = text.starts_with('r');
    let mut all = text.char_indices().skip(usize::from(raw));
    let (_, quote) = all.next().expect("it begins with a quote");
    let mut found = String::new();
    while let Some((at, c)) = all.next() {
        match c {
            _ if c == quote => {
                return Ok((Token::Value(Value::Text(found.into())), at + 1));
            }
            '\n' | '\r' => break,
            '\\' if !raw => match all.next() {
                Some((_, c @ ('\\' | '"' | '\''))) => found.push(c),
                _ => {
                    let what = r#"in text, \ can only stand before \, " or ', or write r"…" where it is as any other"#;
                    return wrong(at, what);
                }
            },
            _ => found.push(c),
        }
    }
    wrong(
        0,
        format!("this text has to end with {quote} in the line where it begins"),
    )
}

/// A part of an expression, of which the kind is known, and the byte at which it begins.
struct Node {
    expr: Expr,
    kind: &'static str,
    at: usize,
}

struct Parser<'a> {
    tokens: Vec<(usize, Token<'a>)>,
    next: usize,
    deep: usize,
    /// Comparisons that follow another one, as in `a == b == c`. Each makes the tree one level deeper.
    chained: usize,
    names: Vec<usize>,
}

type Parsed = Result<Node, Wrong>;

impl<'a> Parser<'a> {
    fn new(tokens: Vec<(usize, Token<'a>)>) -> Self {
        Self {
            tokens,
            next: 0,
            deep: 0,
            chained: 0,
            names: vec![],
        }
    }

    fn whole(mut self) -> Result<Condition, Wrong> {
        if self.peek() == Token::End {
            let what = "there has to be an expression here, such as focused && hour >= 21";
            return wrong(0, what);
        }
        let node = self.any()?;
        match self.peek() {
            Token::End if node.kind == BOOL => Ok(Condition(node.expr, self.names)),
            Token::End => {
                let what = r#"the expression has to be true or false, such as exe == "zen.exe""#;
                wrong(node.at, what)
            }
            Token::Sign(")") => wrong(self.at(), "there is a ) too many"),
            _ => wrong(self.at(), "there has to be && or || between two parts"),
        }
    }

    fn peek(&self) -> Token<'a> {
        self.tokens[self.next].1.clone()
    }

    fn at(&self) -> usize {
        self.tokens[self.next].0
    }

    /// The end stays where it is.
    fn step(&mut self) {
        self.next = (self.next + 1).min(self.tokens.len() - 1);
    }

    fn take(&mut self, sign: &'static str) -> bool {
        let found = self.peek() == Token::Sign(sign);
        if found {
            self.step();
        }
        found
    }

    fn expect(&mut self, sign: &'static str, what: &str) -> Result<(), Wrong> {
        match self.take(sign) {
            true => Ok(()),
            false => wrong(self.at(), what),
        }
    }

    fn deeper(&mut self, part: fn(&mut Self) -> Parsed) -> Parsed {
        self.deep += 1;
        self.limit(self.deep)?;
        let node = part(self);
        self.deep -= 1;
        node
    }

    fn limit(&self, count: usize) -> Result<(), Wrong> {
        match count > MOST {
            true => wrong(
                self.at(),
                format!("an expression can only be nested {MOST} times"),
            ),
            false => Ok(()),
        }
    }

    fn any(&mut self) -> Parsed {
        self.joined("||", Self::both, Expr::Any)
    }

    fn both(&mut self) -> Parsed {
        self.joined("&&", Self::compare, Expr::All)
    }

    fn joined(
        &mut self,
        sign: &'static str,
        part: fn(&mut Self) -> Parsed,
        join: fn(Vec<Expr>) -> Expr,
    ) -> Parsed {
        let first = part(self)?;
        if self.peek() != Token::Sign(sign) {
            return Ok(first);
        }
        let at = first.at;
        let check = |node: Node| match node.kind {
            BOOL => Ok(node.expr),
            kind => {
                let what = format!("{sign} has to have true or false on both sides, not {kind}");
                wrong(node.at, what)
            }
        };
        let mut parts = vec![check(first)?];
        while self.take(sign) {
            parts.push(check(part(self)?)?);
        }
        let expr = join(parts);
        Ok(Node {
            expr,
            kind: BOOL,
            at,
        })
    }

    fn compare(&mut self) -> Parsed {
        let mut left = self.unary()?;
        let mut first = true;
        loop {
            let sign = match self.peek() {
                Token::Sign(sign @ ("==" | "!=" | "<" | "<=" | ">" | ">=")) => sign,
                Token::Word("in") => "in",
                _ => return Ok(left),
            };
            self.chained += usize::from(!first);
            self.limit(self.chained)?;
            first = false;
            self.step();
            let (kind, at) = (left.kind, left.at);
            let expr = if sign == "in" {
                self.list(left.expr, kind)?
            } else {
                let right = self.unary()?;
                if right.kind != kind {
                    let other = right.kind;
                    let what = format!("{kind} can only be compared with {kind}, not with {other}");
                    return wrong(right.at, what);
                }
                if kind != NUMBER && !matches!(sign, "==" | "!=") {
                    return wrong(at, format!("{sign} is only for numbers, not for {kind}"));
                }
                let (mut a, mut b) = (left.expr, right.expr);
                if a.is_exe() || b.is_exe() {
                    for (side, at) in [(&a, at), (&b, right.at)] {
                        if let Expr::Value(name) = side {
                            check_program(name).map_err(|what| (at, what))?;
                        }
                    }
                    (a, b) = (a.small(), b.small());
                }
                Expr::Compare(a.into(), sign, b.into())
            };
            left = Node {
                expr,
                kind: BOOL,
                at,
            };
        }
    }

    /// What stands after `in`.
    fn list(&mut self, left: Expr, kind: &str) -> Result<Expr, Wrong> {
        let what = r#"in has to have a list after it, such as ["a.exe", "b.exe"]"#;
        self.expect("[", what)?;
        let mut list = vec![];
        while !self.take("]") {
            let at = self.at();
            let Expr::Value(value) = self.unary()?.expr else {
                return wrong(at, r#"a list can only hold values, such as "a.exe" or 9"#);
            };
            if value.kind() != kind {
                let other = value.kind();
                let what = format!("the list has to hold {kind}, as stands before in, not {other}");
                return wrong(at, what);
            }
            if left.is_exe() {
                check_program(&value).map_err(|what| (at, what))?;
            }
            list.push(value);
            if !self.take(",") {
                self.expect("]", "there has to be a ] or a , after a value in a list")?;
                break;
            }
        }
        if left.is_exe() {
            list = list.into_iter().map(small).collect();
        }
        Ok(Expr::In(left.into(), list))
    }

    fn unary(&mut self) -> Parsed {
        let at = self.at();
        if self.take("!") {
            let node = self.deeper(Self::unary)?;
            if node.kind != BOOL {
                let what = format!(
                    "! has to stand before true or false, not before {}",
                    node.kind
                );
                return wrong(node.at, what);
            }
            let expr = Expr::Not(node.expr.into());
            return Ok(Node { expr, at, ..node });
        }
        if self.take("-") {
            let node = self.deeper(Self::unary)?;
            let Expr::Value(Value::Number(number)) = node.expr else {
                return wrong(at, "- can only stand before a number, such as -1");
            };
            let expr = Expr::Value(Value::Number(-number));
            return Ok(Node { expr, at, ..node });
        }
        self.member()
    }

    fn member(&mut self) -> Parsed {
        let mut node = self.primary()?;
        while self.take(".") {
            let at = self.at();
            let name = match self.peek() {
                Token::Word(word) => word,
                _ => "",
            };
            let Some(method) = METHODS.into_iter().find(|method| *method == name) else {
                let what = "after a dot there has to be contains, startsWith, endsWith or matches";
                return wrong(at, what);
            };
            if node.kind != TEXT {
                let what = format!("{method} is only for text, not for {}", node.kind);
                return wrong(at, what);
            }
            self.step();
            self.expect("(", &format!("there has to be a ( after {method}"))?;
            let of = self.deeper(Self::any)?;
            let example = format!(r#"such as title.{method}("Tube")"#);
            if of.kind != TEXT {
                return wrong(of.at, format!("{method} has to be given text, {example}"));
            }
            self.expect(")", "there is a ) missing")?;
            let (mut on, mut given) = (node.expr, of.expr);
            let expr = if method == "matches" {
                let Expr::Value(Value::Text(pattern)) = given else {
                    let what = format!("matches has to be given text in quotes, {example}");
                    return wrong(of.at, what);
                };
                let any_case = on.is_exe();
                // Without regard to case only goes for English letters there.
                let pattern: String = match any_case {
                    true => pattern.chars().map(small_if_foreign).collect(),
                    false => pattern.into(),
                };
                let regex = RegexBuilder::new(&pattern)
                    .case_insensitive(any_case)
                    .build();
                let regex = regex.map_err(|e| {
                    let what = format!("this regular expression cannot be used: {e}");
                    (of.at, what)
                })?;
                Expr::Matches(on.into(), Pattern(regex))
            } else {
                if on.is_exe() || given.is_exe() {
                    (on, given) = (on.small(), given.small());
                }
                Expr::Method(on.into(), method, given.into())
            };
            node = Node {
                expr,
                kind: BOOL,
                at: node.at,
            };
        }
        Ok(node)
    }

    fn primary(&mut self) -> Parsed {
        let at = self.at();
        let token = self.peek();
        self.step();
        let expr = match token {
            Token::Value(value) => Expr::Value(value),
            Token::Word("true") => Expr::Value(Value::Bool(true)),
            Token::Word("false") => Expr::Value(Value::Bool(false)),
            Token::Word(name) if name != "in" => {
                if METHODS.contains(&name) && self.peek() == Token::Sign("(") {
                    let what =
                        format!(r#"{name} has to stand after text, as in title.{name}("a")"#);
                    return wrong(at, what);
                }
                let name = find(name).map_err(|what| (at, what))?;
                self.names.push(name);
                Expr::Name(name)
            }
            Token::Sign("(") => {
                let node = self.deeper(Self::any)?;
                self.expect(")", "there is a ) missing")?;
                return Ok(Node { at, ..node });
            }
            Token::Sign("[") => return wrong(at, "a list can only stand after in"),
            Token::End => return wrong(at, "a name or a value is missing at the end"),
            _ => return wrong(at, "there has to be a name or a value here"),
        };
        let kind = match &expr {
            Expr::Name(name) => NAMES[*name].2(&Facts::default()).kind(),
            Expr::Value(value) => value.kind(),
            _ => BOOL,
        };
        Ok(Node { expr, kind, at })
    }
}

fn small_if_foreign(c: char) -> String {
    match c.is_ascii() {
        true => c.into(),
        false => c.to_lowercase().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(toml: &str) -> Result<Condition, (usize, String)> {
        let file = DeTable::parse(toml).expect(toml);
        Condition::read(&file.get_ref()["match"])
    }

    fn read(expression: &str) -> Condition {
        of(&format!("match = '''{expression}'''")).expect(expression)
    }

    fn zen() -> Facts {
        Facts {
            exe: "zen.exe".into(),
            title: "YouTube - Zen".into(),
            focused: true,
            dark: false,
            hour: 9,
        }
    }

    fn check(cases: &[(&str, bool)]) {
        for (expression, wanted) in cases {
            assert_eq!(read(expression).holds(&zen()), *wanted, "{expression}");
        }
    }

    #[test]
    fn every_operator_compares_as_in_cel() {
        check(&[
            ("focused", true),
            ("!dark", true),
            ("!!dark", false),
            ("focused && dark", false),
            ("focused || dark", true),
            ("hour == 9", true),
            ("hour == 9.0", true),
            ("hour != 9", false),
            ("hour < 9", false),
            ("hour <= 9", true),
            ("hour > 8.5", true),
            ("hour > .5", true),
            ("hour >= 10", false),
            ("hour > -1", true),
            ("hour > - -10", false),
            ("hour > -(1)", true),
            ("9 == hour", true),
            ("1 < 2", true),
            ("title == \"YouTube - Zen\"", true),
            ("title != 'YouTube - Zen'", false),
            ("title == 'youtube - zen'", false),
            ("focused == true", true),
            ("dark != false", false),
            ("hour in [1, 9]", true),
            ("hour in [1, 2,]", false),
            ("hour in []", false),
            ("title in ['YouTube - Zen']", true),
            ("dark in [false]", true),
            ("focused\n\t&& hour\r\n== 9", true),
        ]);
    }

    #[test]
    fn every_method_looks_into_text() {
        check(&[
            ("title.contains('Tube')", true),
            ("title.contains('tube')", false),
            ("title.startsWith('You')", true),
            ("title.startsWith('Zen')", false),
            ("title.endsWith('Zen')", true),
            ("title.endsWith('You')", false),
            ("title.matches('Tu.e')", true),
            ("title.matches('^Tube')", false),
            ("title.matches('tube')", false),
            ("title.matches('(?i)tube')", true),
            (r"title.matches(r'\bZen$')", true),
            (r"title.matches('\\bZen$')", true),
            ("'abc'.contains('b')", true),
            ("title . contains ( ('Tube') )", true),
            ("!title.contains('Tube')", false),
            ("title.contains('Tube') == focused", true),
        ]);
    }

    #[test]
    fn text_has_the_two_ways_to_be_written() {
        let facts = Facts {
            title: r#"a\b"c'd"#.into(),
            ..Facts::default()
        };
        for expression in [
            r#"title == "a\\b\"c\'d""#,
            r#"title == 'a\\b\"c\'d'"#,
            r#"title.startsWith(r"a\b") && title.endsWith(r"c'd")"#,
        ] {
            assert!(read(expression).holds(&facts), "{expression}");
        }
    }

    #[test]
    fn the_case_of_a_program_says_nothing() {
        check(&[
            ("exe == 'Zen.EXE'", true),
            ("'ZEN.exe' == exe", true),
            ("exe != 'ZEN.EXE'", false),
            ("(exe) in ['a.exe', 'Zen.exe']", true),
            ("exe.contains('EN.')", true),
            ("exe.startsWith('ZE')", true),
            ("exe.endsWith('.Exe')", true),
            ("exe.matches('^Z.N')", true),
            ("'my ZEN.EXE'.contains(exe)", true),
            ("title.contains(exe)", false),
            ("title.endsWith('zen')", false),
        ]);
        let facts = Facts {
            exe: "übung.exe".into(),
            title: "ÜBUNG.exe".into(),
            ..Facts::default()
        };
        for expression in [
            "exe == 'Übung.exe'",
            "exe.matches('^ÜB')",
            "title == exe",
            "exe in ['ÜBUNG.EXE']",
        ] {
            assert!(read(expression).holds(&facts), "{expression}");
        }
    }

    #[test]
    fn binds_as_cel_does() {
        check(&[
            ("focused || dark && dark", true),
            ("(focused || dark) && dark", false),
            ("dark && dark || focused", true),
            ("!dark && focused", true),
            ("!(dark && focused)", true),
            ("!focused == dark", true),
            ("!(focused == dark)", true),
            ("!dark == focused", true),
            ("hour == 9 && hour < 10 || dark", true),
            ("focused == (hour > 3)", true),
            ("hour > 3 == focused", true),
            ("dark == focused == false", true),
            ("dark in [false] == focused", true),
        ]);
    }

    #[test]
    fn a_table_is_as_the_expression_it_stands_for() {
        for (table, expression) in [
            ("{ exe = 'Zen.exe' }", "exe == 'zen.exe'"),
            (
                "{ exe = ['Zen.exe', 'b.exe'], focused = false }",
                "exe in ['zen.exe', 'b.exe'] && focused == false",
            ),
            (
                "{ title = 'A', dark = true, hour = [1, 0x2] }",
                "title == 'A' && dark == true && hour in [1, 2]",
            ),
            ("{ hour = 9.5 }", "hour == 9.5"),
            ("{ exe = [] }", "exe in []"),
        ] {
            let table = of(&format!("match = {table}")).unwrap();
            assert_eq!(table, read(expression), "{expression}");
        }
        let empty = of("match = {}").unwrap();
        assert!(empty.holds(&zen()) && empty.holds(&Facts::default()));
        assert!(!of("match = { exe = [] }").unwrap().holds(&zen()));
    }

    #[test]
    fn knows_whether_it_can_change_while_a_window_is_there() {
        for name in ["title == 'a'", "focused", "!dark", "hour > 3"] {
            assert!(read(name).can_change(), "{name}");
            assert!(read(&format!("exe == 'a.exe' || {name}")).can_change());
        }
        assert!(of("match = { focused = false }").unwrap().can_change());
        assert!(
            !of("match = { exe = ['a.exe', 'b.exe'] }")
                .unwrap()
                .can_change()
        );
        assert!(!of("match = {}").unwrap().can_change());
        assert!(!read("!exe.contains('focused')").can_change());
        assert!(!read("true").can_change());
    }

    #[test]
    fn knows_whether_it_asks_for_the_title() {
        assert!(read("focused || title == ''").asks_for("title"));
        assert!(read("exe.contains(title)").asks_for("title"));
        assert!(of("match = { title = 'a' }").unwrap().asks_for("title"));
        assert!(!read("exe == 'title.exe'").asks_for("title"));
        let program = of("match = { exe = 'title.exe' }").unwrap();
        assert!(!program.asks_for("title") && program.asks_for("exe"));
    }

    /// What random expressions are made of.
    enum Tree {
        Leaf(usize),
        Not(Box<Tree>),
        All(Vec<Tree>),
        Any(Vec<Tree>),
    }

    const LEAVES: [&str; 6] = [
        "focused",
        "dark",
        "true",
        "false",
        "exe == 'zen.exe'",
        "hour < 12",
    ];

    fn random(seed: &mut u64, below: u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed % below
    }

    fn tree(seed: &mut u64, depth: u32) -> Tree {
        let kind = if depth > 3 { 0 } else { random(seed, 4) };
        let count = 2 + random(seed, 2);
        let mut parts = || (0..count).map(|_| tree(seed, depth + 1)).collect();
        match kind {
            0 => Tree::Leaf(random(seed, 6) as usize),
            1 => Tree::Not(tree(seed, depth + 1).into()),
            2 => Tree::All(parts()),
            _ => Tree::Any(parts()),
        }
    }

    /// With the parentheses that are needed, and now and then one more. `around` says how tightly what is around binds.
    fn write(tree: &Tree, seed: &mut u64, around: u32) -> String {
        let (text, binds) = match tree {
            Tree::Leaf(i) => (LEAVES[*i].into(), if *i < 4 { 4 } else { 3 }),
            Tree::Not(t) => (format!("!{}", write(t, seed, 4)), 4),
            Tree::All(all) => {
                let parts: Vec<_> = all.iter().map(|t| write(t, seed, 2)).collect();
                (parts.join(" && "), 2)
            }
            Tree::Any(any) => {
                let parts: Vec<_> = any.iter().map(|t| write(t, seed, 1)).collect();
                (parts.join(" || "), 1)
            }
        };
        match binds < around || random(seed, 8) == 0 {
            true => format!("({text})"),
            false => text,
        }
    }

    fn simple(tree: &Tree, facts: &Facts) -> bool {
        match tree {
            Tree::Leaf(i) => [
                facts.focused,
                facts.dark,
                true,
                false,
                facts.exe == "zen.exe",
                facts.hour < 12,
            ][*i],
            Tree::Not(t) => !simple(t, facts),
            Tree::All(all) => all.iter().all(|t| simple(t, facts)),
            Tree::Any(any) => any.iter().any(|t| simple(t, facts)),
        }
    }

    #[test]
    fn thousands_of_random_expressions_hold_as_their_trees_do() {
        let mut seed = 0x2545_f491_4f6c_dd1d;
        for _ in 0..5000 {
            let tree = tree(&mut seed, 0);
            let text = write(&tree, &mut seed, 0);
            let condition = read(&text);
            for bits in 0..16 {
                let facts = Facts {
                    exe: if bits & 1 == 0 { "zen.exe" } else { "a.exe" }.into(),
                    focused: bits & 2 != 0,
                    dark: bits & 4 != 0,
                    hour: if bits & 8 == 0 { 3 } else { 20 },
                    ..Facts::default()
                };
                assert_eq!(condition.holds(&facts), simple(&tree, &facts), "{text}");
            }
        }
    }

    #[test]
    fn nesting_has_a_limit() {
        // Tests have more stack than the program.
        let small = std::thread::Builder::new().stack_size(512 * 1024);
        small.spawn(nest).unwrap().join().unwrap();
    }

    fn nest() {
        let nested = |n: usize| format!("{}focused{}", "(".repeat(n), ")".repeat(n));
        assert!(read(&nested(MOST)).holds(&zen()));
        read(&format!("{}focused", "!".repeat(MOST)));
        // Every way to go deeper at once.
        let chain = format!("focused{}", " == true".repeat(MOST));
        read(&format!(
            "{}{chain}{}",
            "!(".repeat(MOST / 2),
            ")".repeat(MOST / 2)
        ));
        let long = vec!["focused"; 100_000].join(" && ");
        assert!(read(&long).holds(&zen()));
        for text in [
            nested(MOST + 1),
            "(".repeat(50_000),
            "!".repeat(50_000),
            "-".repeat(50_000),
            "title.contains(".repeat(50_000),
            format!("focused{}", " == true".repeat(50_000)),
            format!("focused{}", " in [true]".repeat(50_000)),
        ] {
            let (_, what) = of(&format!("match = '''{text}'''")).unwrap_err();
            assert!(
                what.starts_with("an expression can only be nested"),
                "{what}"
            );
        }
        let (_, what) =
            of(&format!("match = '''hour in [{}1]'''", "-".repeat(50_000))).unwrap_err();
        assert!(
            what.starts_with("an expression can only be nested"),
            "{what}"
        );
    }

    /// Each with what the file says from the place of the mistake on.
    fn wrong(cases: &[(&str, &str, &str)]) {
        for (expression, from, wanted) in cases {
            let text = format!("match = '''{expression}'''");
            let (at, what) = of(&text).expect_err(expression);
            assert_eq!(what, *wanted, "{expression}");
            assert_eq!(&text[at..], format!("{from}'''"), "{expression}");
        }
    }

    #[test]
    fn says_what_is_wrong_with_names_signs_and_words() {
        const NAME: &str = "there is no width to ask for, only exe, title, focused, dark and hour";
        const BETWEEN: &str = "there has to be && or || between two parts";
        wrong(&[
            ("width > 3", "width > 3", NAME),
            ("dark && width", "width", NAME),
            ("focused & dark", "& dark", "write && instead of &"),
            ("focused | dark", "| dark", "write || instead of |"),
            (
                "hour = 9",
                "= 9",
                "write == instead of = to compare two values",
            ),
            ("focused and dark", "and dark", "write && instead of and"),
            ("focused or dark", "or dark", "write || instead of or"),
            ("not dark", "not dark", "write ! instead of not"),
            (
                "dark ? 1 : 2",
                "? 1 : 2",
                "? : is not taken, write it with &&, || and ! instead",
            ),
            (
                "hour + 1 > 3",
                "+ 1 > 3",
                "+ is not taken, for nothing can be calculated here",
            ),
            (
                "hour % 2 == 0",
                "% 2 == 0",
                "% is not taken, for nothing can be calculated here",
            ),
            (
                "exe == zen.exe",
                "zen.exe",
                "there is no zen to ask for, only exe, title, focused, dark and hour",
            ),
            (
                "exe == {}",
                "{}",
                "{ means nothing here, text has to be in quotes",
            ),
            ("focused dark", "dark", BETWEEN),
            (
                "hour > 1e3",
                "1e3",
                "a number has to be whole or decimal, such as 9 or 0.5",
            ),
            (
                "hour > 5u",
                "5u",
                "a number has to be whole or decimal, such as 9 or 0.5",
            ),
            (
                "hour > -dark",
                "-dark",
                "- can only stand before a number, such as -1",
            ),
        ]);
    }

    #[test]
    fn says_what_is_wrong_with_kinds() {
        wrong(&[
            (
                r#"hour == "9""#,
                r#""9""#,
                "a number can only be compared with a number, not with text",
            ),
            (
                "title > 3",
                "3",
                "text can only be compared with text, not with a number",
            ),
            (
                "dark != 1",
                "1",
                "true or false can only be compared with true or false, not with a number",
            ),
            (
                "title < 'a'",
                "title < 'a'",
                "< is only for numbers, not for text",
            ),
            (
                "dark >= focused",
                "dark >= focused",
                ">= is only for numbers, not for true or false",
            ),
            (
                "focused == hour > 3",
                "hour > 3",
                "true or false can only be compared with true or false, not with a number",
            ),
            (
                "1 < 2 < 3",
                "3",
                "true or false can only be compared with true or false, not with a number",
            ),
            (
                "exe && focused",
                "exe && focused",
                "&& has to have true or false on both sides, not text",
            ),
            (
                "dark || hour",
                "hour",
                "|| has to have true or false on both sides, not a number",
            ),
            (
                "!hour == 3",
                "hour == 3",
                "! has to stand before true or false, not before a number",
            ),
            (
                "exe",
                "exe",
                r#"the expression has to be true or false, such as exe == "zen.exe""#,
            ),
            (
                "exe in 'a'",
                "'a'",
                r#"in has to have a list after it, such as ["a.exe", "b.exe"]"#,
            ),
            (
                "hour in [1, 'a']",
                "'a']",
                "the list has to hold a number, as stands before in, not text",
            ),
            (
                "exe in [title]",
                "title]",
                r#"a list can only hold values, such as "a.exe" or 9"#,
            ),
            ("exe == ['a']", "['a']", "a list can only stand after in"),
        ]);
    }

    #[test]
    fn says_what_no_program_can_be_called() {
        const PROGRAM: &str = r#"exe has to be the file name of a program, such as "notepad.exe""#;
        wrong(&[
            ("exe == 'zen'", "'zen'", PROGRAM),
            ("'zen' != exe", "'zen' != exe", PROGRAM),
            ("exe in ['a.exe', 'zen']", "'zen']", PROGRAM),
            (r"exe == r'c:\zen.exe'", r"r'c:\zen.exe'", PROGRAM),
        ]);
        for (table, from) in [
            ("{ exe = 'zen' }", "'zen' }"),
            ("{ exe = ['a.exe', 'c:/zen.exe'] }", "'c:/zen.exe'] }"),
        ] {
            let text = format!("match = {table}");
            let (at, what) = of(&text).expect_err(table);
            assert_eq!((&text[at..], what.as_str()), (from, PROGRAM));
        }
        // Only a part of it can be anything.
        assert!(read("exe.startsWith('Zen') && !exe.contains('zen/')").holds(&zen()));
    }

    #[test]
    fn says_what_is_wrong_with_methods() {
        const METHOD: &str =
            "after a dot there has to be contains, startsWith, endsWith or matches";
        wrong(&[
            ("title.has('a')", "has('a')", METHOD),
            ("title.", ".", METHOD),
            (
                "hour.contains('1')",
                "contains('1')",
                "contains is only for text, not for a number",
            ),
            (
                "dark.matches('1')",
                "matches('1')",
                "matches is only for text, not for true or false",
            ),
            (
                "title.contains == 1",
                "== 1",
                "there has to be a ( after contains",
            ),
            (
                "title.endsWith(1)",
                "1)",
                r#"endsWith has to be given text, such as title.endsWith("Tube")"#,
            ),
            (
                "title.matches(exe)",
                "exe)",
                r#"matches has to be given text in quotes, such as title.matches("Tube")"#,
            ),
            (
                "contains(title, 'a')",
                "contains(title, 'a')",
                r#"contains has to stand after text, as in title.contains("a")"#,
            ),
        ]);
        let (at, what) = of("match = '''title.matches(\"a(\")'''").unwrap_err();
        assert!(
            what.starts_with("this regular expression cannot be used: "),
            "{what}"
        );
        assert!(!what.ends_with('.') && at == 25, "{at} {what}");
        for pattern in ["[", "a{999999999}", "(?<", &"(".repeat(10_000)] {
            of(&format!("match = '''title.matches(r'{pattern}')'''")).expect_err(pattern);
        }
    }

    #[test]
    fn says_what_is_missing_or_too_much() {
        const END: &str = "a name or a value is missing at the end";
        const VALUE: &str = "there has to be a name or a value here";
        const DOUBLE: &str = "this text has to end with \" in the line where it begins";
        const ESCAPE: &str =
            r#"in text, \ can only stand before \, " or ', or write r"…" where it is as any other"#;
        wrong(&[
            (r#"exe == "a"#, r#""a"#, DOUBLE),
            (r#"exe == r"a"#, r#"r"a"#, DOUBLE),
            (r#"exe == "a\""#, r#""a\""#, DOUBLE),
            (
                "title == 'a\nb'",
                "'a\nb'",
                "this text has to end with ' in the line where it begins",
            ),
            (r#"title == "a\d""#, r#"\d""#, ESCAPE),
            (r#"title == "\n""#, r#"\n""#, ESCAPE),
            ("(dark || focused", "d", "there is a ) missing"),
            ("title.contains('a'", "'", "there is a ) missing"),
            ("dark) && focused", ") && focused", "there is a ) too many"),
            (
                "hour in [1 2]",
                "2]",
                "there has to be a ] or a , after a value in a list",
            ),
            ("dark &&", "&", END),
            ("!", "!", END),
            ("()", ")", VALUE),
            ("&& dark", "&& dark", VALUE),
            ("in [1]", "in [1]", VALUE),
        ]);
        for empty in ["", "  \n "] {
            let (at, what) = of(&format!("match = '''{empty}'''")).unwrap_err();
            let wanted = "there has to be an expression here, such as focused && hour >= 21";
            assert_eq!(what, wanted);
            assert!(at >= 8);
        }
    }

    #[test]
    fn says_what_is_wrong_with_a_table() {
        const NEITHER: &str = r#"match has to be a table, such as { exe = "zen.exe" }, or an expression, such as "focused""#;
        const EXE: &str = r#"exe has to be text, such as "zen.exe", or a list of these"#;
        const FOCUSED: &str = "focused has to be true or false, or a list of these";
        for (text, from, wanted) in [
            ("match = 1", "1", NEITHER),
            ("match = ['dark']", "['dark']", NEITHER),
            ("match = true", "true", NEITHER),
            (
                "match = { dark = true, class = 'a' }",
                "class = 'a' }",
                "there is no class to ask for, only exe, title, focused, dark and hour",
            ),
            ("match = { exe = 1 }", "1 }", EXE),
            ("match = { exe = ['a.exe', 1] }", "1] }", EXE),
            ("match = { exe = [['a']] }", "['a']] }", EXE),
            ("match = { focused = 'no' }", "'no' }", FOCUSED),
            (
                "match = { hour = 'a', exe = 2 }",
                "'a', exe = 2 }",
                "hour has to be a number, such as 9, or a list of these",
            ),
        ] {
            let (at, what) = of(text).expect_err(text);
            assert_eq!((&text[at..], what.as_str()), (from, wanted), "{text}");
        }
    }

    #[test]
    fn the_line_of_a_mistake_is_right_in_strings_of_several_lines() {
        // The mistake is in the third line of the expression.
        let body = "focused &&\n  !dark &&\nwidth";
        let tail = "\n  && dark";
        let mut texts = vec![];
        for quotes in ["'''", "\"\"\""] {
            for start in ["", "\n"] {
                for end in ["", tail, "\n"] {
                    texts.push(format!("match = {quotes}{start}{body}{end}{quotes}\n"));
                }
            }
        }
        // With escapes, which make the file longer than what is read from it.
        let escapes = "\"a\\\\\\\\b\\\\\\\\c\"";
        let text = format!("title == {escapes} ||\ntitle == {escapes} ||\nwidth");
        texts.push(format!("match = \"\"\"\n{text}\n\"\"\"\n"));
        texts.push(format!("match = \"\"\"{text}\"\"\"\n"));
        texts.push(
            "match = '''\ntitle == r'\\a\\b\\c\\d\\e' ||\ntitle == r'\\a\\b' ||\nwidth\n'''".into(),
        );
        for text in texts
            .iter()
            .flat_map(|t| [t.clone(), t.replace('\n', "\r\n")])
        {
            let (at, _) = of(&text).expect_err(&text);
            let line = text[..at].matches('\n').count();
            let found = text.lines().position(|line| line.contains("width"));
            assert_eq!(Some(line), found, "{text:?}");
        }
        // Where it is at the end, the line is the last one that says something.
        for text in [
            "match = '''\ndark &&\n(focused\n'''",
            "match = \"\"\"\r\ndark &&\r\n(focused\r\n\"\"\"",
        ] {
            let (at, _) = of(text).unwrap_err();
            assert_eq!(text[..at].matches('\n').count(), 2, "{text:?}");
        }
        // One line, however it is written.
        for text in [
            r#"match = "title == \"a\" && title != \"b\" && width""#,
            r#"match = "width == \"a\"""#,
        ] {
            let (at, _) = of(text).unwrap_err();
            assert!(at > 8 && at < text.len(), "{at}");
        }
        let (at, _) = of("match = 'width'").unwrap_err();
        assert_eq!(at, 9);
        let (at, _) = of("match = \"width\"").unwrap_err();
        assert_eq!(at, 9);
    }

    #[test]
    fn nothing_that_can_be_written_ends_the_program() {
        const PARTS: [&str; 26] = [
            "exe", "title", "hour", "dark", "==", "<", "in", "&&", "!", "-", "(", ")", "[", "]",
            ",", ".", "contains", "matches", "'", "\"", "r", "\\", " ", "1", "ü", "\n",
        ];
        let mut seed = 7;
        for _ in 0..30_000 {
            let count = random(&mut seed, 12);
            let text: String = (0..count)
                .map(|_| PARTS[random(&mut seed, PARTS.len() as u64) as usize])
                .collect();
            let toml = format!("match = '''{text}'''");
            if DeTable::parse(&toml).is_ok()
                && let Err((at, what)) = of(&toml)
            {
                assert!(at < toml.len() && !what.ends_with('.'), "{text:?} {what}");
            }
        }
    }
}
