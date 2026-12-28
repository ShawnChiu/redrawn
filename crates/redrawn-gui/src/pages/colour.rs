//! What becomes of the colours of windows.
use super::{Card, Maker};
use crate::controls::choice::{Named, Picture};
use crate::controls::field::{Field, finish_typing};
use crate::controls::file::Kind as FileKind;
use crate::controls::number::{Bar, Number, Range, Reading, entry};
use crate::controls::row::{Control, Parts, Row};
use crate::controls::segments::{segment, track};
use crate::controls::wrong;
use crate::model::{Gesture, Leaf, Scope, Shown, Value, look_of};
use crate::picture;
use crate::state::State;
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, say, t};
use gpui::{
    App, AppContext as _, Axis, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::input::InputMode;
use redrawn_config::mixture::Mixture;
use std::rc::Rc;

const TINTS: [&str; 5] = ["", "warm", "dim", "invert", "gray"];
const AMOUNT: Range = Range::new(-10., 10., 0.01).slides_from(0.).slides_to(2.);
const MIX_CELL: Range = Range::new(-10., 10., 0.05);
const IDENTITY: [[f64; 4]; 3] = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
const ROW_NAMES: [W; 3] = [W::MixRed, W::MixGreen, W::MixBlue];
const COL_NAMES: [W; 4] = [W::MixRed, W::MixGreen, W::MixBlue, W::MixAdd];

pub fn cards(make: &mut Maker) -> Vec<Card> {
    let saturation = make.row("saturation", W::Saturation);
    let tint = make.row("shader", W::Tint);
    let tints = Named::new(TINTS.into()).pictured(picture_of).custom();
    vec![vec![
        make.slide(saturation, Range::new(0., 1., 0.01)),
        make.file_choice(tint, FileKind::Tint, tints),
    ]]
}

pub fn advanced(make: &mut Maker) -> Vec<Card> {
    let tint = make.row("shader", W::KindOfTint).second();
    vec![vec![make.make::<TintEditor>(tint)]]
}

/// None for a file, whose colours only the graphics card knows.
fn picture_of(value: &Value, _: &State) -> Option<Picture> {
    let look = look_of(Leaf::of("shader"), value)?;
    let colours = look.shader.is_none().then_some(look.mixture)?;
    Some(Rc::new(move |_| picture::tint(colours).into_any_element()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TintKind {
    Amounts([f64; 3]),
    Mixture([[f64; 4]; 3]),
    File,
    Mixed,
}

impl TintKind {
    fn mixture(self) -> Option<Mixture> {
        match self {
            Self::Amounts([r, g, b]) => Some(Mixture([
                [r as f32, 0., 0., 0.],
                [0., g as f32, 0., 0.],
                [0., 0., b as f32, 0.],
            ])),
            Self::Mixture(rows) => Some(Mixture(rows.map(|row| row.map(|n| n as f32)))),
            Self::File | Self::Mixed => None,
        }
    }
}

fn clean_f32(n: f32) -> f64 {
    match Value::number(n) {
        Value::Number(v) => v,
        _ => n.into(),
    }
}

fn of_mixture(mixture: Mixture) -> [[f64; 4]; 3] {
    mixture.0.map(|row| row.map(clean_f32))
}

fn read_row(value: &Value) -> Option<[f64; 4]> {
    let Value::List(all) = value else {
        return None;
    };
    if !(3..=4).contains(&all.len()) {
        return None;
    }
    let mut row = [0.; 4];
    for (to, item) in row.iter_mut().zip(all) {
        let Value::Number(n) = item else {
            return None;
        };
        *to = *n;
    }
    Some(row)
}

fn classify_value(value: &Value) -> TintKind {
    match value {
        Value::List(all) => match &all[..] {
            [Value::Number(r), Value::Number(g), Value::Number(b)] => {
                TintKind::Amounts([*r, *g, *b])
            }
            [r, g, b] => match (read_row(r), read_row(g), read_row(b)) {
                (Some(r), Some(g), Some(b)) => TintKind::Mixture([r, g, b]),
                _ => TintKind::File,
            },
            _ => TintKind::File,
        },
        Value::Text(name) => match name.as_str() {
            "" => TintKind::Amounts([1., 1., 1.]),
            "warm" => TintKind::Amounts([1., 0.85, 0.65]),
            "dim" => TintKind::Amounts([0.7, 0.7, 0.7]),
            "invert" | "gray" => {
                TintKind::Mixture(of_mixture(Mixture::named(name).expect("built-in tint")))
            }
            _ => TintKind::File,
        },
        _ => TintKind::File,
    }
}

fn classify(shown: &Shown) -> TintKind {
    let [one] = shown.values()[..] else {
        return TintKind::Mixed;
    };
    classify_value(one)
}

fn amounts_value(amounts: [f64; 3]) -> Value {
    Value::List(amounts.into_iter().map(Value::Number).collect())
}

/// What is left of a mixture as amounts.
fn diagonal(rows: [[f64; 4]; 3]) -> [f64; 3] {
    [rows[0][0], rows[1][1], rows[2][2]]
}

fn mixture_value(rows: [[f64; 4]; 3]) -> Value {
    Value::List(
        rows.into_iter()
            .map(|row| Value::List(row.into_iter().map(Value::Number).collect()))
            .collect(),
    )
}

struct AmountSpec {
    index: usize,
    name: W,
    selectors: [&'static str; 3],
}

const AMOUNT_SPECS: [AmountSpec; 3] = [
    AmountSpec {
        index: 0,
        name: W::RedAmount,
        selectors: ["tint red", "tint red bar", "tint red field"],
    },
    AmountSpec {
        index: 1,
        name: W::GreenAmount,
        selectors: ["tint green", "tint green bar", "tint green field"],
    },
    AmountSpec {
        index: 2,
        name: W::BlueAmount,
        selectors: ["tint blue", "tint blue bar", "tint blue field"],
    },
];

struct AmountPart {
    name: W,
    bar: Entity<Bar>,
    field: Entity<Field<InputMode>>,
    selectors: [&'static str; 3],
}

impl AmountPart {
    fn new(row: &Row, spec: AmountSpec, window: &mut Window, cx: &mut Context<TintEditor>) -> Self {
        let AmountSpec {
            index,
            name,
            selectors,
        } = spec;
        let (its, state) = (row.clone(), row.state.clone());
        let number = Number {
            name: Rc::new(move |cx| t(name, cx)),
            range: AMOUNT,
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let values = match classify(&shown) {
                    TintKind::Amounts(amounts) => vec![amounts[index]],
                    _ => vec![],
                };
                Reading {
                    disabled: its.is_locked(cx) || values.is_empty(),
                    values,
                    pale: shown.own.is_none(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let leaf = Leaf::of("shader");
                    let mut amounts = match classify(&state.shown(leaf)) {
                        TintKind::Amounts(amounts) => amounts,
                        _ => [1., 1., 1.],
                    };
                    amounts[index] = value;
                    let _ = state.set(leaf, amounts_value(amounts), gesture, cx);
                });
            }),
        };
        let bar = cx.new(|cx| Bar::new(&row.state, number.clone(), window, cx));
        let field = cx.new(|cx| Field::new(&row.state, entry(&number), window, cx));
        Self {
            name,
            bar,
            field,
            selectors,
        }
    }

    fn draw(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let wrong_text = self.field.read(cx).wrong();
        let [row_sel, bar_sel, field_sel] = self.selectors;
        let control = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(
                div()
                    .debug_selector(move || bar_sel.into())
                    .flex_1()
                    .min_w_0()
                    .child(self.bar.clone()),
            )
            .child(
                div()
                    .debug_selector(move || field_sel.into())
                    .w(dip(56.))
                    .flex_none()
                    .child(self.field.clone()),
            );
        div()
            .id(row_sel)
            .debug_selector(move || row_sel.into())
            .role(Role::Group)
            .aria_label(t(self.name, cx))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(t(self.name, cx)),
            )
            .child(control)
            .children(wrong_text.map(|text| wrong(text, cx)))
    }
}

/// Custom tint under Advanced on Colour: three RGB amounts or a 3×4 colour mixture.
struct TintEditor {
    row: Row,
    modes: [FocusHandle; 2],
    amounts: [AmountPart; 3],
    matrix: [[Entity<Field<InputMode>>; 4]; 3],
    /// The mixture that amounts took the place of. It comes back with the other choice if they are still the same.
    left: Option<Value>,
    seen: (Scope, Shown),
}

impl TintEditor {
    fn mix_field(
        row: &Row,
        r: usize,
        c: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Field<InputMode>> {
        let (its, state) = (row.clone(), row.state.clone());
        let (row_name, col_name) = (ROW_NAMES[r], COL_NAMES[c]);
        let number = Number {
            name: Rc::new(move |cx| {
                say(
                    W::MixCell,
                    &[("channel", &t(row_name, cx)), ("input", &t(col_name, cx))],
                    cx,
                )
            }),
            range: MIX_CELL,
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let values = match classify(&shown) {
                    TintKind::Mixture(rows) => vec![rows[r][c]],
                    _ => vec![],
                };
                Reading {
                    disabled: its.is_locked(cx) || values.is_empty(),
                    values,
                    pale: shown.own.is_none(),
                }
            }),
            write: Rc::new(move |value, gesture, cx| {
                state.update(cx, |state, cx| {
                    let leaf = Leaf::of("shader");
                    let mut rows = match classify(&state.shown(leaf)) {
                        TintKind::Mixture(rows) => rows,
                        _ => IDENTITY,
                    };
                    rows[r][c] = value;
                    let _ = state.set(leaf, mixture_value(rows), gesture, cx);
                });
            }),
        };
        cx.new(|cx| Field::new(&row.state, entry(&number), window, cx))
    }

    fn reset_fields(&self, window: &mut Window, cx: &mut Context<Self>) {
        for part in &self.amounts {
            part.field.update(cx, |field, cx| field.reset(window, cx));
        }
        for row in &self.matrix {
            for field in row {
                field.update(cx, |field, cx| field.reset(window, cx));
            }
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match classify(&self.row.shown(cx)) {
            TintKind::Amounts(_) => self.amounts[0].bar.read(cx).focus.clone().focus(window, cx),
            TintKind::Mixture(_) => self.matrix[0][0].read(cx).focus(cx).focus(window, cx),
            TintKind::File | TintKind::Mixed => self.modes[0].focus(window, cx),
        }
    }

    fn switch(&mut self, to_mixture: bool, window: &mut Window, cx: &mut Context<Self>) {
        finish_typing(cx);
        if self.row.is_locked(cx) {
            return;
        }
        let shown = self.row.shown(cx);
        let current = classify(&shown);
        if let (TintKind::Mixture(_), Some(own)) = (current, shown.own) {
            self.left = Some(own);
        }
        let left = self
            .left
            .clone()
            .filter(|left| match (classify_value(left), current) {
                (TintKind::Mixture(rows), TintKind::Amounts(now)) => diagonal(rows) == now,
                _ => false,
            });
        let next = if to_mixture {
            match current {
                TintKind::Mixture(_) => return,
                TintKind::Amounts([r, g, b]) => left.unwrap_or_else(|| {
                    mixture_value([[r, 0., 0., 0.], [0., g, 0., 0.], [0., 0., b, 0.]])
                }),
                TintKind::File | TintKind::Mixed => mixture_value(IDENTITY),
            }
        } else {
            match current {
                TintKind::Amounts(_) => return,
                TintKind::Mixture(rows) => amounts_value(diagonal(rows)),
                TintKind::File | TintKind::Mixed => amounts_value([1., 1., 1.]),
            }
        };
        self.reset_fields(window, cx);
        self.row.state.update(cx, |state, cx| {
            let _ = state.set(self.row.leaf, next, Gesture::Once, cx);
        });
        cx.notify();
    }

    fn mode_bar(
        &self,
        chosen: Option<usize>,
        pale: bool,
        is_locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let this = cx.entity();
        let names = [W::Amounts, W::Mixture];
        let items = names.into_iter().enumerate().map(|(i, name)| {
            let its = this.clone();
            let is_chosen = chosen == Some(i);
            segment(i, t(name, cx), is_chosen, pale, &self.modes[i], cx)
                .debug_selector(move || format!("tint mode {i}"))
                .disabled(is_locked)
                .set_position(i + 1, 2)
                .on_change(move |_, _, window, cx| {
                    its.update(cx, |this, cx| this.switch(i == 1, window, cx));
                })
        });
        track("tint-mode", theme)
            .axis(Axis::Horizontal)
            .aria_label(t(W::KindOfTint, cx))
            .when(is_locked, |all| all.opacity(0.45))
            .children(items)
    }

    fn amounts_body(&self, cx: &App) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(self.amounts.iter().map(|part| part.draw(cx)))
    }

    fn mixture_body(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let label_w = ROW_NAMES
            .into_iter()
            .map(|name| {
                let text = t(name, cx);
                let chars_w: f32 = text
                    .chars()
                    .map(|c| if c >= '\u{2E80}' { 12.0 } else { 6.5 })
                    .sum();
                chars_w + 4.0
            })
            .fold(20.0_f32, f32::max)
            .clamp(20.0, 44.0);
        let header = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().w(dip(label_w)).flex_none())
            .children(COL_NAMES.into_iter().map(|name| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .truncate()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(t(name, cx))
            }));
        let rows = self.matrix.iter().enumerate().map(|(r, fields)| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .w(dip(label_w))
                        .flex_none()
                        .truncate()
                        .text_size(dip(SMALL))
                        .line_height(dip(17.))
                        .text_color(theme.dim)
                        .child(t(ROW_NAMES[r], cx)),
                )
                .children(fields.iter().enumerate().map(|(c, field)| {
                    div()
                        .debug_selector(move || format!("mix {r} {c}"))
                        .flex_1()
                        .min_w_0()
                        .child(field.clone())
                }))
        });
        let bad = self
            .matrix
            .iter()
            .flatten()
            .find_map(|field| field.read(cx).wrong());
        div()
            .debug_selector(|| "tint matrix".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(header)
            .children(rows)
            .children(bad.map(|text| {
                div()
                    .debug_selector(|| "mix wrong".into())
                    .child(wrong(text, cx))
            }))
    }
}

impl Control for TintEditor {
    fn make(row: Row, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let amounts = AMOUNT_SPECS.map(|spec| AmountPart::new(&row, spec, window, cx));
        let matrix = std::array::from_fn(|r| {
            std::array::from_fn(|c| Self::mix_field(&row, r, c, window, cx))
        });
        let seen = (row.state.read(cx).scope(), row.shown(cx));
        Self {
            row,
            modes: [cx.focus_handle(), cx.focus_handle()],
            amounts,
            matrix,
            left: None,
            seen,
        }
    }
}

impl Render for TintEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = (self.row.state.read(cx).scope(), self.row.shown(cx));
        if now != self.seen {
            let scope_changed = now.0 != self.seen.0;
            let kind_changed = std::mem::discriminant(&classify(&now.1))
                != std::mem::discriminant(&classify(&self.seen.1));
            if scope_changed {
                self.left = None;
            }
            self.seen = now;
            if scope_changed || kind_changed {
                self.reset_fields(window, cx);
            }
        }
        if self.row.state.read(cx).is_wanted(self.row.leaf) {
            let (state, this) = (self.row.state.clone(), cx.weak_entity());
            window.defer(cx, move |window, cx| {
                state.update(cx, |state, _| state.wanted = None);
                let _ = this.update(cx, |this, cx| this.enter(window, cx));
            });
        }
        let theme = theme(cx);
        let is_locked = self.row.is_locked(cx);
        let pale = self.seen.1.own.is_none();
        let kind = classify(&self.seen.1);
        let chosen = match kind {
            TintKind::Amounts(_) => Some(0),
            TintKind::Mixture(_) => Some(1),
            TintKind::File | TintKind::Mixed => None,
        };
        let body = match kind {
            TintKind::Amounts(_) => Some(self.amounts_body(cx).into_any_element()),
            TintKind::Mixture(_) => Some(self.mixture_body(cx).into_any_element()),
            TintKind::File => Some(
                div()
                    .debug_selector(|| "tint file note".into())
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme.dim)
                    .child(t(W::FileInUse, cx))
                    .into_any_element(),
            ),
            TintKind::Mixed => None,
        };
        let border = match theme.contrast {
            true => theme.outline,
            false => theme.outline.opacity(0.35),
        };
        let preview = kind.mixture().map(|colours| {
            div()
                .debug_selector(|| "tint preview".into())
                .child(picture::tint_preview(colours, border))
        });
        let below = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(self.mode_bar(chosen, pale, is_locked, cx))
            .children(preview)
            .children(body);
        let parts = Parts {
            below: Some(below.into_any_element()),
            ..Default::default()
        };
        self.row.draw(parts, &self.modes[0], cx)
    }
}
