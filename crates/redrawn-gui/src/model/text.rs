//! Changes TOML in place: only the bytes of the entry that is changed are others afterwards. `toml_edit` says where
//! everything stands. It does not write the document itself, for that would turn CRLF into LF and put dotted keys
//! that stand apart next to each other.
use super::value::{Value, entry};
use std::ops::Range;
use toml_edit::{Document, InlineTable, Item, Table};

/// A path of keys. An element of `[[rule]]` is "rule" and then its number.
pub type Path = Vec<String>;

pub fn path(parts: &[&str]) -> Path {
    parts.iter().map(|p| p.to_string()).collect()
}

#[derive(Debug)]
enum Holds {
    /// What stands before all headers.
    Root,
    /// Below [a] or [[a]], which is where the header is.
    Header(Range<usize>),
    /// Between braces.
    Inline(Range<usize>),
}

#[derive(Debug)]
struct Container {
    path: Path,
    holds: Holds,
}

/// One `key = value`.
#[derive(Debug)]
struct Pair {
    path: Path,
    /// Where it begins, with all of a dotted key.
    at: usize,
    value: Range<usize>,
    container: usize,
    data: Value,
}

#[derive(Debug)]
struct Map {
    containers: Vec<Container>,
    /// In the order of the file.
    pairs: Vec<Pair>,
}

/// An empty map if this is no TOML, which only the file can be, and that is never changed.
fn map(text: &str) -> Map {
    let mut map = Map {
        containers: vec![Container {
            path: vec![],
            holds: Holds::Root,
        }],
        pairs: vec![],
    };
    if let Ok(document) = Document::parse(text) {
        map.table(text, document.as_table(), &[], 0);
    }
    map.pairs.sort_by_key(|pair| pair.at);
    map
}

fn with(path: &[String], key: impl ToString) -> Path {
    let mut path = path.to_vec();
    path.push(key.to_string());
    path
}

/// Where a key begins that may be the last part of a dotted one. A header or a pair of a section is all there is on its
/// line, and in braces it comes after one of these.
fn key_start(text: &str, last: usize, inline: bool) -> usize {
    let ends: &[char] = if inline { &['\n', '{', ','] } else { &['\n'] };
    let from = text[..last].rfind(ends).map_or(0, |at| at + 1);
    let blank = |c: char| c == ' ' || c == '\t' || c == '\r';
    last - text[from..last].trim_start_matches(blank).len()
}

impl Map {
    fn table(&mut self, text: &str, table: &Table, at: &[String], container: usize) {
        for (name, _) in table.iter() {
            let Some((key, item)) = table.get_key_value(name) else {
                continue;
            };
            let path = with(at, name);
            match item {
                Item::Value(value) => {
                    let start = key
                        .span()
                        .map_or(0, |span| key_start(text, span.start, false));
                    self.value(text, value, path, start, container);
                }
                Item::Table(sub) if sub.is_dotted() || sub.is_implicit() => {
                    self.table(text, sub, &path, container);
                }
                Item::Table(sub) => self.header(text, sub, path),
                Item::ArrayOfTables(all) => {
                    for (i, sub) in all.iter().enumerate() {
                        self.header(text, sub, with(&path, i));
                    }
                }
                Item::None => {}
            }
        }
    }

    fn header(&mut self, text: &str, table: &Table, path: Path) {
        let span = table.span().unwrap_or_default();
        self.containers.push(Container {
            path: path.clone(),
            holds: Holds::Header(span),
        });
        self.table(text, table, &path, self.containers.len() - 1);
    }

    fn inline(&mut self, text: &str, table: &InlineTable, at: &[String], container: usize) {
        for (name, value) in table.iter() {
            let path = with(at, name);
            match value.as_inline_table() {
                Some(sub) if sub.is_dotted() => self.inline(text, sub, &path, container),
                _ => {
                    let key = table.key(name).and_then(|key| key.span());
                    let start = key.map_or(0, |span| key_start(text, span.start, true));
                    self.value(text, value, path, start, container);
                }
            }
        }
    }

    fn value(
        &mut self,
        text: &str,
        value: &toml_edit::Value,
        path: Path,
        at: usize,
        container: usize,
    ) {
        let span = value.span().unwrap_or_default();
        self.pairs.push(Pair {
            path: path.clone(),
            at,
            value: span.clone(),
            container,
            data: Value::from_edit(value),
        });
        if let Some(table) = value.as_inline_table() {
            self.containers.push(Container {
                path: path.clone(),
                holds: Holds::Inline(span),
            });
            self.inline(text, table, &path, self.containers.len() - 1);
        } else if path == ["rule"]
            && let Some(all) = value.as_array()
        {
            // Rules that are written as one list.
            for (i, value) in all.iter().enumerate() {
                if let Some(table) = value.as_inline_table() {
                    let path = with(&path, i);
                    self.containers.push(Container {
                        path: path.clone(),
                        holds: Holds::Inline(value.span().unwrap_or_default()),
                    });
                    self.inline(text, table, &path, self.containers.len() - 1);
                }
            }
        }
    }

    fn pair(&self, path: &[String]) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.path == path)
    }

    fn container(&self, path: &[String]) -> Option<usize> {
        self.containers.iter().position(|c| c.path == path)
    }

    /// Whether there is anything below this path.
    fn has_below(&self, path: &[String]) -> bool {
        let below = |other: &Path| other.len() > path.len() && other.starts_with(path);
        self.pairs.iter().any(|pair| below(&pair.path))
            || self.containers.iter().any(|c| below(&c.path))
    }

    /// The pair whose value holds this path in itself, and is no table: a short way to write a table.
    fn short_above(&self, path: &[String]) -> Option<&Pair> {
        let above = |pair: &&Pair| pair.path.len() < path.len() && path.starts_with(&pair.path);
        self.pairs
            .iter()
            .filter(above)
            .find(|pair| !matches!(pair.data, Value::Table(_)) && pair.path != ["rule"])
    }
}

/// What stands at a path: a value, or a table of all that is below it.
pub fn get(text: &str, path: &[String]) -> Option<Value> {
    found(&map(text), path)
}

/// The same of many paths, for which the text is read once.
pub fn get_all(text: &str, paths: impl Iterator<Item = Path>) -> Vec<Option<Value>> {
    let map = map(text);
    paths.map(|path| found(&map, &path)).collect()
}

fn found(map: &Map, path: &[String]) -> Option<Value> {
    if let Some(pair) = map.pair(path) {
        return Some(pair.data.clone());
    }
    let mut table = vec![];
    for pair in &map.pairs {
        if pair.path.len() > path.len() && pair.path.starts_with(path) {
            put(&mut table, &pair.path[path.len()..], &pair.data);
        }
    }
    let is_there = !table.is_empty() || map.container(path).is_some();
    is_there.then_some(Value::Table(table))
}

fn put(table: &mut Vec<(String, Value)>, path: &[String], value: &Value) {
    let (key, rest) = path.split_first().expect("a path below");
    let at = table.iter().position(|(k, _)| k == key);
    if rest.is_empty() {
        if at.is_none() {
            table.push((key.clone(), value.clone()));
        }
        return;
    }
    let at = at.unwrap_or_else(|| {
        table.push((key.clone(), Value::Table(vec![])));
        table.len() - 1
    });
    if let Value::Table(sub) = &mut table[at].1 {
        put(sub, rest, value);
    }
}

/// The key that a value stands for where it stands for a table, such as the style in open = "zoom". `below` is the path
/// from the scope, such as ["open"] or ["transition", "in"].
pub fn short(below: &[String], value: &Value) -> Option<&'static str> {
    let fades = below.first().is_some_and(|k| k == "transition");
    let acts = ["open", "close", "move", "resize"];
    let is_act = below.len() == 1 && acts.contains(&below[0].as_str());
    match value {
        Value::Text(_) if fades || is_act => Some("style"),
        Value::Number(_) if fades => Some("time"),
        _ => None,
    }
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |at| at + 1)
}

/// Where the line ends that `at` is in, without and with its line break.
fn line_end(text: &str, at: usize) -> (usize, usize) {
    match text[at..].find('\n') {
        Some(found) => {
            let end = at + found;
            let before = if text[..end].ends_with('\r') {
                end - 1
            } else {
                end
            };
            (before, end + 1)
        }
        None => (text.len(), text.len()),
    }
}

pub fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

fn replaced(text: &str, range: Range<usize>, by: &str) -> String {
    let mut all = String::with_capacity(text.len() + by.len());
    all.push_str(&text[..range.start]);
    all.push_str(by);
    all.push_str(&text[range.end..]);
    all
}

/// Whether a table that has only this key is written as its value. `below` is the path of the table from the scope.
fn is_written_short(below: &[String], key: &str, value: &Value) -> bool {
    let style = key == "style" && below.len() == 1;
    let time = key == "time" && below.first().is_some_and(|k| k == "transition");
    (style || time) && short(below, value) == Some(key)
}

/// What is written for the key at `below` to hold `value` at the path `keys` in it.
fn nest(below: &[String], keys: &[String], value: &Value) -> Value {
    let Some((key, rest)) = keys.split_first() else {
        return value.clone();
    };
    if rest.is_empty() && is_written_short(below, key, value) {
        return value.clone();
    }
    Value::Table(vec![(key.clone(), nest(&with(below, key), rest, value))])
}

/// Makes `value` stand at `path`. The first `scope` parts of the path name the scope. A table is merged into what there
/// is, so that it keeps the way in which it is written.
pub fn set(text: &str, path: &[String], scope: usize, value: &Value) -> String {
    let map = map(text);
    let pair = map.pair(path);
    let has_below = map.has_below(path);
    if let Value::Table(entries) = value
        && !entries.is_empty()
        && (has_below || pair.is_some_and(|p| matches!(p.data, Value::Table(_))))
    {
        let mut text = text.to_string();
        for (key, value) in entries {
            text = set(&text, &with(path, key), scope, value);
        }
        if let Some(Value::Table(now)) = get(&text, path) {
            for (key, _) in now {
                if value.get(&key).is_none() {
                    text = remove(&text, &with(path, key), scope);
                }
            }
        }
        return text;
    }
    if let Some(pair) = pair {
        return match pair.data == *value {
            true => text.to_string(),
            false => replaced(text, pair.value.clone(), &value.toml()),
        };
    }
    if has_below {
        return gathered(text, &map, path, scope, value);
    }
    if let Some(pair) = map.short_above(path) {
        let rest = &path[pair.path.len()..];
        let Some(key) = short(&pair.path[scope..], &pair.data) else {
            return text.to_string();
        };
        if rest == [key] {
            return match pair.data == *value {
                true => text.to_string(),
                false => replaced(text, pair.value.clone(), &value.toml()),
            };
        }
        let first = entry(key, &text[pair.value.clone()]);
        let below = with(&pair.path[scope..], &rest[0]);
        let rest = entry(&rest[0], &nest(&below, &rest[1..], value).toml());
        return replaced(text, pair.value.clone(), &format!("{{ {first}, {rest} }}"));
    }
    insert(text, &map, path, scope, value)
}

/// Writes a table that is spread over several lines as one value: where its first line was if that is a dotted key.
fn gathered(text: &str, map: &Map, path: &[String], scope: usize, value: &Value) -> String {
    let headers = map
        .containers
        .iter()
        .any(|c| matches!(c.holds, Holds::Header(_)) && c.path.starts_with(path));
    let is_dotted = |map: &Map, pair: &Pair| {
        pair.path.starts_with(path) && map.containers[pair.container].path.len() < path.len()
    };
    if headers || !map.pairs.iter().any(|pair| is_dotted(map, pair)) {
        let text = remove(text, path, scope);
        return insert(&text, &self::map(&text), path, scope, value);
    }
    // All but the first go, from the last one up. The first one is rewritten at the end, so that what there is on the
    // way can always be read.
    let mut text = text.to_string();
    loop {
        let map = self::map(&text);
        let all: Vec<_> = map.pairs.iter().filter(|p| is_dotted(&map, p)).collect();
        match all[..] {
            [first] => {
                let container = &map.containers[first.container].path;
                let key = path[container.len()..].join(".");
                let new = entry(&key, &value.toml());
                return replaced(&text, first.at..first.value.end, &new);
            }
            [.., last] => text = without(&text, &map, last),
            [] => return text,
        }
    }
}

/// Adds what is not there yet, to the nearest table that there is above it.
fn insert(text: &str, map: &Map, path: &[String], scope: usize, value: &Value) -> String {
    for n in (0..path.len()).rev() {
        if n < scope {
            break;
        }
        let above = &path[..n];
        let value = nest(&path[scope..=n], &path[n + 1..], value).toml();
        if let Some(container) = map.container(above) {
            return add(text, map, container, &path[n], &value, None);
        }
        if !map.has_below(above) {
            continue;
        }
        // It is there by dotted keys, or only because of headers further down.
        let last = map.pairs.iter().rfind(|pair| {
            pair.path.starts_with(above) && map.containers[pair.container].path.len() < n
        });
        let (container, after) = match last {
            Some(pair) => (pair.container, Some(pair)),
            None => {
                let nearest = (0..n)
                    .rev()
                    .find_map(|m| map.container(&path[..m]))
                    .unwrap_or(0);
                (nearest, None)
            }
        };
        let key = path[map.containers[container].path.len()..=n].join(".");
        return add(text, map, container, &key, &value, after);
    }
    // Nothing of the scope is there: it gets a header.
    let value = nest(&path[scope..=scope], &path[scope + 1..], value).toml();
    with_header(text, map, &path[..scope], &entry(&path[scope], &value))
}

fn add(
    text: &str,
    map: &Map,
    container: usize,
    key: &str,
    value: &str,
    after: Option<&Pair>,
) -> String {
    let new = entry(key, value);
    let own = || map.pairs.iter().filter(|p| p.container == container);
    let last = after.or_else(|| own().max_by_key(|p| p.value.end));
    let header = match &map.containers[container].holds {
        Holds::Inline(braces) => {
            return match last {
                Some(last) => replaced(text, last.value.end..last.value.end, &format!(", {new}")),
                None => replaced(text, braces.clone(), &format!("{{ {new} }}")),
            };
        }
        Holds::Header(header) => Some(header),
        Holds::Root => None,
    };
    let (from, start) = match (last, header) {
        (Some(pair), _) => (pair.value.end, pair.at),
        (None, Some(header)) => (header.end, header.start),
        // Before the first header, and the comments that belong to it.
        (None, None) => {
            let first = map
                .containers
                .iter()
                .filter_map(|c| match &c.holds {
                    Holds::Header(header) => Some(header.start),
                    _ => None,
                })
                .min();
            let at = first.map_or(text.len(), |at| lead(text, at));
            let eol = eol(text);
            let before = if at > 0 && !text[..at].ends_with('\n') {
                eol
            } else {
                ""
            };
            return replaced(text, at..at, &format!("{before}{new}{eol}"));
        }
    };
    let indent = &text[line_start(text, start)..start];
    let indent = if indent.trim().is_empty() { indent } else { "" };
    let (end, _) = line_end(text, from);
    replaced(text, end..end, &format!("{}{indent}{new}", eol(text)))
}

/// Where the comments begin that stand right above the line of `at`.
pub fn lead(text: &str, at: usize) -> usize {
    let mut start = line_start(text, at);
    while start > 0 {
        let before = line_start(text, start - 1);
        if !text[before..start].trim_start().starts_with('#') {
            break;
        }
        start = before;
    }
    start
}

fn with_header(text: &str, map: &Map, path: &[String], line: &str) -> String {
    let eol = eol(text);
    let block = format!("[{}]{eol}{line}{eol}", path.join("."));
    let first = map
        .containers
        .iter()
        .filter_map(|c| match &c.holds {
            Holds::Header(header) => Some(header.start),
            _ => None,
        })
        .min();
    match first {
        Some(header) => {
            let at = lead(text, header);
            replaced(text, at..at, &format!("{block}{eol}"))
        }
        None if text.is_empty() => block,
        None => {
            let mut text = text.to_string();
            if !text.ends_with('\n') {
                text.push_str(eol);
            }
            let ended = text.ends_with(&format!("{eol}{eol}"));
            if !ended {
                text.push_str(eol);
            }
            text + &block
        }
    }
}

/// Takes one pair out, with its comma or its line.
fn without(text: &str, map: &Map, pair: &Pair) -> String {
    let start = line_start(text, pair.at);
    let (end, next_line) = line_end(text, pair.value.end);
    let alone = text[start..pair.at].trim().is_empty();
    let rest = text[pair.value.end..end].trim_start();
    let rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    let whole_line = alone && (rest.is_empty() || rest.starts_with('#'));
    let lines = || {
        // Without a line break at the end of the file, the one before goes instead.
        let start = match next_line == end && !text[..end].is_empty() {
            true if text[..start].ends_with("\r\n") => start - 2,
            true if text[..start].ends_with('\n') => start - 1,
            _ => start,
        };
        replaced(text, start..next_line, "")
    };
    let Holds::Inline(_) = map.containers[pair.container].holds else {
        return lines();
    };
    if whole_line {
        return lines();
    }
    let mut own = map.pairs.iter().filter(|p| p.container == pair.container);
    let before = own.clone().rfind(|p| p.at < pair.at);
    match (own.find(|p| p.at > pair.at), before) {
        (Some(next), _) => replaced(text, pair.at..next.at, ""),
        (None, Some(before)) => replaced(text, before.value.end..pair.value.end, ""),
        (None, None) => replaced(text, pair.at..pair.value.end, ""),
    }
}

/// Takes away a header whose section says nothing any more, with the blank lines that set it apart.
fn without_header(text: &str, map: &Map, at: &Range<usize>, even_if_commented: bool) -> String {
    let start = line_start(text, at.start);
    let (_, next_line) = line_end(text, at.end);
    let next_header = map
        .containers
        .iter()
        .filter_map(|c| match &c.holds {
            Holds::Header(other) if other.start > at.start => Some(line_start(text, other.start)),
            _ => None,
        })
        .min()
        .unwrap_or(text.len());
    let section = &text[next_line..next_header.max(next_line)];
    let (line, trailing) = (&text[start..next_line], text[at.end..next_line].trim());
    if !even_if_commented && (!section.trim().is_empty() || !trailing.is_empty()) {
        return text.to_string();
    }
    let mut range = start..start + line.len();
    let blank = section.len() - section.trim_start().len();
    if section.trim().is_empty() {
        range.end += section.len();
    } else if section[..blank].contains('\n') && text[..start].ends_with('\n') {
        range.end += section[..blank].rfind('\n').map_or(0, |at| at + 1);
    }
    if range.end == text.len() {
        // At the end of the file, the blank lines before it go.
        let kept = text[..start].trim_end().len();
        let (_, after) = line_end(text, kept);
        range.start = if kept == 0 { 0 } else { after.min(start) };
    }
    replaced(text, range, "")
}

/// Takes away all that stands at `path`. No table is left empty by that, but those of the rules.
pub fn remove(text: &str, path: &[String], scope: usize) -> String {
    let mut text = text.to_string();
    let mut found = false;
    loop {
        let map = map(&text);
        if let Some(pair) = map.pairs.iter().rfind(|p| p.path.starts_with(path)) {
            text = without(&text, &map, pair);
        } else if let Some(header) = map.containers.iter().rev().find_map(|c| match &c.holds {
            Holds::Header(header) if c.path.starts_with(path) => Some(header),
            _ => None,
        }) {
            text = without_header(&text, &map, header, true);
        } else if !found
            && let Some(pair) = map.short_above(path)
            && short(&pair.path[scope..], &pair.data) == path.get(pair.path.len()).map(|k| &k[..])
            && pair.path.len() + 1 == path.len()
        {
            let above = pair.path.clone();
            return remove(&text, &above, scope);
        } else {
            break;
        }
        found = true;
    }
    if found && path.len() > 1 {
        text = tidy(&text, &path[..path.len() - 1], scope);
    }
    text
}

/// After something was taken out of the table at `path`.
fn tidy(text: &str, path: &[String], scope: usize) -> String {
    let is_rule = path.len() == 2 && path[0] == "rule";
    if path.len() < scope || is_rule {
        return text.to_string();
    }
    let map = map(text);
    let pair = map.pair(path);
    let header = map
        .container(path)
        .and_then(|i| match &map.containers[i].holds {
            Holds::Header(header) => Some(header),
            _ => None,
        });
    if !map.has_below(path) {
        return match (pair, header) {
            (Some(pair), _) if matches!(&pair.data, Value::Table(t) if t.is_empty()) => {
                remove(text, path, scope)
            }
            (None, Some(header)) => {
                let new = without_header(text, &map, header, false);
                match new != text && path.len() > 1 {
                    true => tidy(&new, &path[..path.len() - 1], scope),
                    false => new,
                }
            }
            // It was there by dotted keys, and is gone with them.
            (None, None) if path.len() > 1 => tidy(text, &path[..path.len() - 1], scope),
            _ => text.to_string(),
        };
    }
    // What says only the style, or the time of a transition, is written short.
    if let Some(pair) = pair
        && let Value::Table(entries) = &pair.data
        && let [(key, value)] = &entries[..]
        && path.len() > scope
    {
        let below = &path[scope..];
        if is_written_short(below, key, value)
            && let Some(inner) = map.pair(&with(path, key))
        {
            return replaced(text, pair.value.clone(), &text[inner.value.clone()]);
        }
    }
    text.to_string()
}
