//! Whole rules in the file: each is a block of lines, from the comments right above its [[rule]] on.
use super::text::{Path, eol, lead};
use std::ops::Range;
use toml_edit::{Document, Item, Table};

/// The rules cannot be moved as blocks: they are written as one list, or a table of one stands away from it.
#[derive(Debug, PartialEq)]
pub struct NotInBlocks;

/// Where every header is, in the order of the file.
fn headers(text: &str) -> Result<Vec<(Path, Range<usize>)>, NotInBlocks> {
    fn walk(table: &Table, path: &[String], all: &mut Vec<(Path, Range<usize>)>) {
        for (name, item) in table.iter() {
            let mut path = path.to_vec();
            path.push(name.to_string());
            match item {
                Item::Table(sub) => {
                    if !sub.is_dotted() && !sub.is_implicit() {
                        all.push((path.clone(), sub.span().unwrap_or_default()));
                    }
                    walk(sub, &path, all);
                }
                Item::ArrayOfTables(array) => {
                    for (i, sub) in array.iter().enumerate() {
                        let mut path = path.clone();
                        path.push(i.to_string());
                        all.push((path.clone(), sub.span().unwrap_or_default()));
                        walk(sub, &path, all);
                    }
                }
                _ => {}
            }
        }
    }
    let document = Document::parse(text).map_err(|_| NotInBlocks)?;
    if matches!(document.as_table().get("rule"), Some(Item::Value(_))) {
        return Err(NotInBlocks);
    }
    let mut all = vec![];
    walk(document.as_table(), &[], &mut all);
    all.sort_by_key(|(_, span)| span.start);
    Ok(all)
}

/// The end of the last value in a part of the file, or of its last header.
fn last_said(text: &str, part: Range<usize>) -> usize {
    fn walk(table: &Table, part: &Range<usize>, last: &mut usize) {
        for (_, item) in table.iter() {
            match item {
                Item::Value(value) => {
                    if let Some(span) = value.span().filter(|s| part.contains(&s.start)) {
                        *last = span.end.max(*last);
                    }
                }
                Item::Table(sub) => walk(sub, part, last),
                Item::ArrayOfTables(array) => array.iter().for_each(|sub| walk(sub, part, last)),
                Item::None => {}
            }
        }
    }
    let mut last = part.start;
    if let Ok(document) = Document::parse(text) {
        walk(document.as_table(), &part, &mut last);
    }
    last
}

fn after_line(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |found| at + found + 1)
}

/// The block of each rule.
fn blocks(text: &str) -> Result<Vec<Range<usize>>, NotInBlocks> {
    let headers = headers(text)?;
    let is_rule = |path: &Path| path.len() == 2 && path[0] == "rule";
    let mut all = vec![];
    for (i, (path, header)) in headers.iter().enumerate() {
        if !is_rule(path) {
            continue;
        }
        // Its own tables follow it.
        let mut next = i + 1;
        while headers.get(next).is_some_and(|(p, _)| p.starts_with(path)) {
            next += 1;
        }
        if headers[next..].iter().any(|(p, _)| p.starts_with(path)) {
            return Err(NotInBlocks);
        }
        let limit = headers
            .get(next)
            .map_or(text.len(), |(_, h)| lead(text, h.start));
        let start = lead(text, header.start);
        let last = last_said(text, header.start..limit).max(headers[next - 1].1.end);
        let mut end = after_line(text, last);
        // The comments that follow without a blank line are about it, too.
        while end < limit && text[end..].trim_start_matches([' ', '\t']).starts_with('#') {
            end = after_line(text, end);
        }
        all.push(start..end);
    }
    Ok(all)
}

/// `text` with `block` after it, set apart by a blank line.
fn appended(text: &str, block: &str) -> String {
    if text.is_empty() {
        return block.to_string();
    }
    let eol = eol(text);
    let mut all = text.to_string();
    if !all.ends_with('\n') {
        all.push_str(eol);
    }
    if !all.ends_with(&format!("{eol}{eol}")) {
        all.push_str(eol);
    }
    all + block
}

/// A new rule at the end. `lines` are its settings, without the header.
pub fn add(text: &str, lines: &[String]) -> Result<String, NotInBlocks> {
    headers(text)?;
    let eol = eol(text);
    let block: String = std::iter::once("[[rule]]")
        .chain(lines.iter().map(String::as_str))
        .map(|line| format!("{line}{eol}"))
        .collect();
    Ok(appended(text, &block))
}

/// The same rule once more, after the one that there is.
pub fn copy(text: &str, rule: usize) -> Result<String, NotInBlocks> {
    let block = blocks(text)?.get(rule).cloned().ok_or(NotInBlocks)?;
    let eol = eol(text);
    let mut new = text[block.clone()].to_string();
    let mut head = text[..block.end].to_string();
    if !new.ends_with('\n') {
        new.push_str(eol);
        head.push_str(eol);
    }
    Ok(format!("{head}{eol}{new}{}", &text[block.end..]))
}

pub fn remove(text: &str, rule: usize) -> Result<String, NotInBlocks> {
    let block = blocks(text)?.get(rule).cloned().ok_or(NotInBlocks)?;
    let (mut head, tail) = (&text[..block.start], &text[block.end..]);
    let rest = tail.trim_start_matches([' ', '\t', '\r', '\n']);
    if rest.is_empty() {
        // The blank lines before it go, and the line before it keeps its end.
        let kept = head.trim_end().len();
        head = if kept == 0 {
            ""
        } else {
            &head[..after_line(head, kept)]
        };
        return Ok(head.to_string());
    }
    let blank = &tail[..tail.len() - rest.len()];
    let skipped = blank.rfind('\n').map_or(0, |at| at + 1);
    Ok(format!("{head}{}", &tail[skipped..]))
}

/// Puts the rule that is at `from` to `to`. The places of the blocks stay as they are, and what is between them.
pub fn reorder(text: &str, from: usize, to: usize) -> Result<String, NotInBlocks> {
    let places = blocks(text)?;
    if from >= places.len() || to >= places.len() {
        return Err(NotInBlocks);
    }
    let eol = eol(text);
    let ended = text.ends_with('\n');
    let mut all: Vec<String> = places.iter().map(|p| text[p.clone()].to_string()).collect();
    for block in &mut all {
        if !block.ends_with('\n') {
            block.push_str(eol);
        }
    }
    let moved = all.remove(from);
    all.insert(to, moved);
    let mut new = String::new();
    let mut done = 0;
    for (place, block) in places.iter().zip(all) {
        new.push_str(&text[done..place.start]);
        new.push_str(&block);
        done = place.end;
    }
    new.push_str(&text[done..]);
    if !ended && new.ends_with(eol) {
        new.truncate(new.len() - eol.len());
    }
    Ok(new)
}
