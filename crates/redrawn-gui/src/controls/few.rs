//! A few choices that are words of the panel. They are in a menu, as in the settings of Windows: next to each other they
//! would all draw as much attention, though one of them fits most users.
use super::choice::{Choices, Item, Reading};
use super::row::Row;
use crate::model::{Gesture, Value};
use crate::words::{W, t};
use gpui::{App, Window};
use std::rc::Rc;

/// What is chosen of them now.
#[derive(Clone, Copy)]
pub struct Now {
    /// By its place. What the file says may be none of them.
    pub at: Option<usize>,
    pub is_locked: bool,
}

pub fn few(
    name: W,
    words: &[W],
    now: impl Fn(&App) -> Now + 'static,
    choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Choices {
    let (words, now): (Rc<[W]>, _) = (words.into(), Rc::new(now));
    let (its, list, before) = (words.clone(), now.clone(), now.clone());
    Choices {
        name: Rc::new(move |cx| t(name, cx)),
        read: Rc::new(move |cx| {
            let Now { at, is_locked } = now(cx);
            Reading {
                name: t(at.map_or(W::PickOne, |i| its[i]), cx),
                picture: None,
                disabled: is_locked,
            }
        }),
        items: Rc::new(move |cx| {
            let at = list(cx).at;
            let all = words.iter().enumerate();
            let all = all.map(|(i, word)| Item {
                name: t(*word, cx),
                picture: None,
                is_chosen: at == Some(i),
                has_line: false,
                disabled: false,
            });
            all.collect()
        }),
        choose: Rc::new(move |i, window, cx| {
            if before(cx).at != Some(i) {
                choose(i, window, cx);
            }
        }),
    }
}

/// The values of a setting for which the file has no names.
pub fn values(row: &Row, choices: &[(Value, W)]) -> Choices {
    let words: Vec<W> = choices.iter().map(|(_, word)| *word).collect();
    let all: Rc<[Value]> = choices.iter().map(|(value, _)| value.clone()).collect();
    let (its, known, state, leaf) = (row.clone(), all.clone(), row.state.clone(), row.leaf);
    let now = move |cx: &App| Now {
        at: known
            .iter()
            .position(|value| value == its.shown(cx).value()),
        is_locked: its.is_locked(cx),
    };
    few(row.name, &words, now, move |i, _, cx| {
        state.update(cx, |state, cx| {
            let _ = state.set(leaf, all[i].clone(), Gesture::Once, cx);
        });
    })
}
