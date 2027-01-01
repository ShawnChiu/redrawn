//! Undo and redo, by the whole text of the settings.
use super::value::Leaf;
use std::time::Duration;

/// Which windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    All,
    /// By its place among the rules of the file.
    Rule(usize),
}

/// In the order of their tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Page {
    Shape,
    Glass,
    Colour,
    Motion,
    Condition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Setting(Leaf),
    Condition,
    Added,
    Copied,
    Removed,
    Moved,
}

/// Where something was changed, so that the panel can go there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub scope: Scope,
    pub page: Page,
    pub what: What,
}

/// Which changes belong together. The caller has the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A step of its own.
    Once,
    /// All with the same number are one step.
    Drag(u64),
    /// A key pressed at this time, from any start. Those within `KEYS` of each other are one step.
    Keys(Duration),
}

pub const KEYS: Duration = Duration::from_millis(800);

#[derive(Clone, Debug)]
struct Step {
    /// The other side of the step: what to go to.
    text: String,
    at: At,
    /// The scope that there is after it, which is another one for some changes to rules.
    after: Scope,
    /// None once it has been undone or done again.
    gesture: Option<Gesture>,
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    /// Notes a change from `before` to `now`.
    pub fn push(&mut self, before: &str, now: &str, at: At, after: Scope, gesture: Gesture) {
        let joins = self.redo.is_empty()
            && self.undo.last().is_some_and(|last| {
                let same = last.at.scope == at.scope && last.at.what == at.what;
                same && match (last.gesture, gesture) {
                    (Some(Gesture::Drag(a)), Gesture::Drag(b)) => a == b,
                    (Some(Gesture::Keys(a)), Gesture::Keys(b)) => b.saturating_sub(a) <= KEYS,
                    _ => false,
                }
            });
        if joins {
            let last = self.undo.last_mut().expect("just seen");
            (last.after, last.gesture) = (after, Some(gesture));
            // Back where it started.
            if last.text == now {
                self.undo.pop();
            }
        } else {
            self.undo.push(Step {
                text: before.to_string(),
                at,
                after,
                gesture: Some(gesture),
            });
        }
        self.redo.clear();
    }

    /// The text to go back to from `now`, and where that changes something.
    pub fn undo(&mut self, now: &str) -> Option<(String, At)> {
        let step = self.undo.pop()?;
        let (text, at) = (step.text.clone(), step.at);
        self.redo.push(Step {
            text: now.to_string(),
            gesture: None,
            ..step
        });
        Some((text, at))
    }

    pub fn redo(&mut self, now: &str) -> Option<(String, At)> {
        let step = self.redo.pop()?;
        let at = At {
            scope: step.after,
            ..step.at
        };
        let text = step.text.clone();
        self.undo.push(Step {
            text: now.to_string(),
            gesture: None,
            ..step
        });
        Some((text, at))
    }

    /// Where the next step back would change something.
    pub fn undoes(&self) -> Option<At> {
        self.undo.last().map(|step| step.at)
    }

    pub fn redoes(&self) -> Option<At> {
        self.redo.last().map(|step| step.at)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
