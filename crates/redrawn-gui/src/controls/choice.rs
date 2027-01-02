//! A choice out of a list that drops down.
use super::pop::{From, Popping, lid};
use super::row::{Parts, Row, Side};
use super::{HEIGHT, Read, Reveal, beside, has_ring, marked, raised, ringed, sheet, tip};
use crate::model::{Gesture, Value};
use crate::names;
use crate::picture::{Icon, icon};
use crate::state::State;
use crate::theme::{dip, ring, theme};
use crate::words::{W, t};
use gpui::{
    Anchor, AnyElement, App, Bounds, Context, Entity, FocusHandle, Hsla, IntoElement, Pixels, Rems,
};
use gpui::{AppContext as _, KeyDownEvent, ParentElement as _, Render, Role, ScrollHandle};
use gpui::{InteractiveElement as _, SharedString, StatefulInteractiveElement as _, Styled};
use gpui::{
    Subscription, Window, anchored, canvas, deferred, div, point, prelude::FluentBuilder as _, px,
};
use gpui_base::actions::{SelectDown, SelectUp};
use gpui_base::{Popup, Select};
use std::cell::Cell;
use std::rc::Rc;

/// A small picture before a name, in the colour of the text.
type Choose = dyn Fn(usize, &mut Window, &mut App);
pub type Picture = Rc<dyn Fn(Hsla) -> AnyElement>;

#[derive(Clone)]
pub struct Item {
    pub name: SharedString,
    pub picture: Option<Picture>,
    pub is_chosen: bool,
    /// Whether a line sets it apart from what is above.
    pub has_line: bool,
    pub disabled: bool,
}

pub struct Reading {
    /// What is chosen.
    pub name: SharedString,
    pub picture: Option<Picture>,
    pub disabled: bool,
}

/// What there is to choose, and what comes of it.
#[derive(Clone)]
pub struct Choices {
    /// For screen readers.
    pub name: Read<SharedString>,
    pub read: Read<Reading>,
    pub items: Read<Vec<Item>>,
    /// By its place among them.
    pub choose: Rc<Choose>,
}

type Pictured = fn(&Value, &State) -> Option<Picture>;
type Action = Rc<dyn Fn(&mut Window, &mut App)>;
type BeforeCustom = Rc<dyn Fn(&mut State, &mut Context<State>)>;

/// An extra entry at the bottom of a menu, after a line.
#[derive(Clone)]
struct Extra {
    name: W,
    act: Action,
}

/// The choices of a setting for which the file has names.
#[derive(Clone)]
pub struct Named {
    names: Vec<&'static str>,
    pictured: Pictured,
    is_custom: bool,
    before_custom: Option<BeforeCustom>,
    extras: Vec<Extra>,
}

impl Named {
    pub fn new(names: Vec<&'static str>) -> Self {
        Self {
            names,
            pictured: |_, _| None,
            is_custom: false,
            before_custom: None,
            extras: vec![],
        }
    }

    pub fn pictured(self, pictured: Pictured) -> Self {
        Self { pictured, ..self }
    }

    /// With an entry that leads to where more can be said, further down in the card.
    pub fn custom(self) -> Self {
        Self {
            is_custom: true,
            ..self
        }
    }

    /// The same, after changing the setting first when needed so that the card can open.
    pub fn custom_with(self, before: impl Fn(&mut State, &mut Context<State>) + 'static) -> Self {
        Self {
            is_custom: true,
            before_custom: Some(Rc::new(before)),
            ..self
        }
    }

    /// An extra action at the bottom of the menu, below a line.
    pub fn extra(mut self, name: W, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.extras.push(Extra {
            name,
            act: Rc::new(act),
        });
        self
    }

    /// What there is to choose from for a value. If it has no name it comes first, so that it can be kept.
    fn all(&self, now: &Value) -> Vec<Value> {
        let names = self.names.iter().map(|name| Value::text(*name));
        let other = (!names.clone().any(|name| name == *now)).then(|| now.clone());
        other.into_iter().chain(names).collect()
    }

    pub fn of(self, row: &Row) -> Choices {
        let (its, list, how) = (row.clone(), row.clone(), self.clone());
        let (state, leaf) = (row.state.clone(), row.leaf);
        Choices {
            name: Choice::name(row),
            read: Rc::new(move |cx| {
                let shown = its.shown(cx);
                let now = shown.value();
                Reading {
                    name: names::value(leaf, now, cx).into(),
                    picture: (self.pictured)(now, its.state.read(cx)),
                    disabled: its.is_locked(cx),
                }
            }),
            items: Rc::new({
                let how = how.clone();
                move |cx| {
                    let shown = list.shown(cx);
                    let now = shown.value();
                    let named = how.all(now).into_iter().map(|value| Item {
                        name: names::value(leaf, &value, cx).into(),
                        picture: (how.pictured)(&value, list.state.read(cx)),
                        is_chosen: *now == value,
                        has_line: false,
                        disabled: false,
                    });
                    let custom = how.is_custom.then(|| Item {
                        name: t(W::Custom, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: true,
                        disabled: false,
                    });
                    let extras = how.extras.iter().enumerate().map(|(i, extra)| Item {
                        name: t(extra.name, cx),
                        picture: None,
                        is_chosen: false,
                        has_line: i == 0 && !how.is_custom,
                        disabled: false,
                    });
                    named.chain(custom).chain(extras).collect()
                }
            }),
            choose: Rc::new(move |i, window, cx| {
                enum Pick {
                    Nothing,
                    Set(Value),
                    Custom,
                    Extra(Action),
                }
                let pick = {
                    let state = state.read(cx);
                    let shown = state.shown(leaf);
                    let now = shown.value();
                    let all = how.all(now);
                    let base = all.len();
                    if let Some(value) = all.into_iter().nth(i) {
                        match value == *now {
                            true => Pick::Nothing,
                            false => Pick::Set(value),
                        }
                    } else {
                        let rest = i - base;
                        if how.is_custom && rest == 0 {
                            Pick::Custom
                        } else {
                            let extra_i = rest - usize::from(how.is_custom);
                            match how.extras.get(extra_i) {
                                Some(extra) => Pick::Extra(extra.act.clone()),
                                None => Pick::Nothing,
                            }
                        }
                    }
                };
                match pick {
                    Pick::Nothing => {}
                    Pick::Set(value) => {
                        state.update(cx, |state, cx| {
                            let _ = state.set(leaf, value, Gesture::Once, cx);
                        });
                    }
                    Pick::Custom => {
                        state.update(cx, |state, cx| {
                            if let Some(before) = &how.before_custom {
                                before(state, cx);
                            }
                            state.go_on(leaf, cx);
                        });
                    }
                    Pick::Extra(act) => act(window, cx),
                }
            }),
        }
    }
}

/// How much lower words are, in DIP. With the paddings of WinUI the middle of capital letters is in the middle, which is
/// 0.35 em above the line that they stand on. That of Chinese glyphs is at 0.39 em, which is 0.5 more at this size.
fn lower(words: &str) -> Rems {
    let is_chinese = |letter| matches!(letter, '\u{3400}'..='\u{9fff}');
    dip(if words.contains(is_chinese) { 0.5 } else { 0. })
}

/// For a picture beside the words of a drop-down list. There is 2 more below them than above, which is not for pictures.
fn centred<E: Styled>(picture: E) -> E {
    picture.relative().top(px(1.))
}

/// How a list and its entries are drawn.
#[derive(Clone, Copy)]
struct Looks {
    /// The height of an entry with one line of text, in DIP.
    entry: f32,
    /// Of a line of text, in DIP.
    line: f32,
    /// Above and below the text of it.
    padding: [Pixels; 2],
    /// What is free at both sides of an entry.
    beside: Pixels,
    round: Pixels,
    /// Above the first entry and below the last one.
    around: Pixels,
    /// Of all of it.
    least_width: Pixels,
}

impl Looks {
    /// ComboBoxItemThemePadding, ComboBoxItemCornerRadius and ComboBoxDropdownContentMargin of WinUI.
    const LIST: Self = Self {
        entry: HEIGHT,
        line: 20.,
        padding: [px(5.), px(7.)],
        beside: px(5.),
        round: px(3.),
        around: px(4.),
        least_width: px(0.),
    };
    /// MenuFlyoutItemThemePaddingNarrow around a line as high as Segoe UI has it, 18.6, MenuFlyoutItemMargin, ControlCornerRadius,
    /// MenuFlyoutPresenterThemePadding and FlyoutThemeMinWidth.
    const MENU: Self = Self {
        entry: 28.,
        line: 19.,
        padding: [px(4.), px(5.)],
        beside: px(4.),
        round: px(4.),
        around: px(2.),
        least_width: px(96.),
    };
    /// Above and below every entry.
    const GAP: Pixels = px(2.);

    /// Of an entry, with what is around it. Every length is a whole number of pixels on its own, as it is when drawn, or
    /// the last ones of many would be far from where they are.
    fn entry(&self, window: &Window) -> Pixels {
        let entry = window.pixel_snap(window.rem_size() * (self.entry / 16.));
        entry + window.pixel_snap(Self::GAP) * 2.
    }

    /// Of these entries, with the lines between them.
    fn height(&self, items: &[Item], window: &Window) -> Pixels {
        let lines = items.iter().filter(|item| item.has_line).count();
        self.entry(window) * items.len() as f32 + window.pixel_snap(px(1.)) * 3. * lines as f32
    }

    /// From the edge of the list to its first entry, with the line around it.
    fn edge(&self, window: &Window) -> Pixels {
        window.pixel_snap(self.around) + window.pixel_snap(px(1.))
    }

    /// Of a list with all of these entries.
    fn whole(&self, items: &[Item], window: &Window) -> Pixels {
        self.height(items, window) + self.edge(window) * 2.
    }
}

/// Where the list of a button opens.
struct Place {
    /// How far below the button it begins.
    away: Pixels,
    height: Pixels,
    /// How far it is scrolled.
    scrolled: Pixels,
}

impl Place {
    /// Over the button, so that what is chosen stays where it is, as in Windows, and all of it in the window.
    fn over(button: Bounds<Pixels>, items: &[Item], window: &Window) -> Self {
        /// What is kept free at the edges of the window.
        const AWAY: Pixels = px(8.);
        /// A longer list is to be scrolled.
        const MOST: usize = 15;
        let (none, looks) = (px(0.), Looks::LIST);
        let room = window.viewport_size().height - AWAY * 2.;
        let most = looks.whole(&items[..items.len().min(MOST)], window);
        let shown = most.min(room);
        let hidden = looks.whole(items, window) - shown;
        // From the top of all entries to the middle of the chosen one.
        let chosen = items.iter().position(|item| item.is_chosen).unwrap_or(0);
        let before =
            looks.height(&items[..items.len().min(chosen + 1)], window) + looks.edge(window);
        let middle = before - looks.entry(window) / 2.;
        let at = button.center().y;
        // There are entries on both sides of it, if there are more than are shown.
        let scrolled = (middle - shown / 2.).min(hidden).max(none);
        let wanted = at + scrolled - middle;
        // One that is scrolled anyway may as well be shorter, if that keeps the chosen one where it is.
        let (top, bottom) = (wanted.max(AWAY), (wanted + shown).min(room + AWAY));
        let (top, shown) = match hidden > none && bottom - top > shown / 2. {
            true => (top, bottom - top),
            false => (wanted.min(room + AWAY - shown).max(AWAY), shown),
        };
        Self {
            away: top - button.bottom(),
            height: shown,
            scrolled: scrolled + top - wanted,
        }
    }
}

pub struct Menu {
    choices: Choices,
    /// What its button shows instead of what is chosen.
    icon: Option<Icon>,
    /// Whether that is seen as a button also without the mouse, on a card.
    is_raised: bool,
    /// What gets the focus from it, if it has no button and opens where it is told.
    back: Option<FocusHandle>,
    /// Whether its button has too little room for the name of what is chosen.
    is_cut: bool,
    pub focus: FocusHandle,
    /// Of the list.
    inside: FocusHandle,
    is_open: bool,
    /// The one that Enter would choose.
    at: usize,
    list: ScrollHandle,
    reveal: Reveal,
    place: Rc<Cell<Bounds<Pixels>>>,
    popping: Popping,
    /// What its list shows, also while that goes away.
    items: Vec<Item>,
    _leaving: Subscription,
}

impl Menu {
    pub fn new(choices: Choices, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let inside = cx.focus_handle();
        let leaving = cx.on_blur(&inside, window, |this, _, cx| {
            this.is_open = false;
            cx.notify();
        });
        Self {
            choices,
            icon: None,
            is_raised: false,
            back: None,
            is_cut: false,
            focus: cx.focus_handle(),
            inside,
            is_open: false,
            at: 0,
            list: ScrollHandle::new(),
            reveal: Reveal::default(),
            place: Rc::default(),
            popping: Popping::default(),
            items: vec![],
            _leaving: leaving,
        }
    }

    /// Behind a small button with a picture.
    pub fn behind(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    /// The same on a card, beside a field.
    pub fn behind_raised(self, icon: Icon) -> Self {
        Self {
            is_raised: true,
            ..self.behind(icon)
        }
    }

    /// Without a button, for what `open_at` is told.
    pub fn without_button(self, back: &FocusHandle) -> Self {
        Self {
            back: Some(back.clone()),
            ..self.behind(Icon::More)
        }
    }

    /// Below or above this.
    pub fn open_at(&mut self, it: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.place.set(it);
        self.open(true, window, cx);
    }

    /// Where the focus is without its list.
    fn home(&self) -> &FocusHandle {
        self.back.as_ref().unwrap_or(&self.focus)
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Finds out whether there is room for a name, from inside of what it is in.
    fn measure(&self, name: &str, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        // Only the file can have a name with more than one line.
        let name = name.replace(['\r', '\n'], " ");
        let run = style.to_run(name.len());
        let line = window
            .text_system()
            .shape_line(name.into(), size, &[run], None);
        let (wanted, was_cut, this) = (line.width, self.is_cut, cx.weak_entity());
        let compare = move |room: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let is_cut = wanted > room.size.width;
            if is_cut != was_cut {
                // Nothing can be drawn anew while it is being drawn.
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.is_cut = is_cut;
                        cx.notify();
                    });
                });
            }
        };
        canvas(compare, |_, _, _, _| {}).absolute().inset_0()
    }

    fn open(&mut self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = is_open;
        if is_open {
            let items = (self.choices.items)(cx);
            self.at = items.iter().position(|i| i.is_chosen).unwrap_or(0);
            let scrolled = match self.icon {
                Some(_) => px(0.),
                None => Place::over(self.place.get(), &items, window).scrolled,
            };
            self.list.set_offset(point(px(0.), -scrolled));
            self.reveal.ask();
            self.inside.focus(window, cx);
        } else {
            let home = self.home().clone();
            home.focus(window, cx);
            if self.back.is_some() {
                // `Select` gives it to a button after this, and there is none.
                window.defer(cx, move |window, cx| home.focus(window, cx));
            }
        }
        cx.notify();
    }

    fn choose(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if (self.choices.items)(cx)
            .get(i)
            .is_some_and(|item| item.disabled)
        {
            return;
        }
        self.open(false, window, cx);
        let (choose, focus) = (self.choices.choose.clone(), self.home().clone());
        // It may change what this menu shows, or put the focus somewhere else. `Select` gives it to the list, which is
        // gone by then.
        window.defer(cx, move |window, cx| {
            focus.focus(window, cx);
            choose(i, window, cx);
        });
    }

    fn go(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = (self.choices.items)(cx).len();
        if count == 0 {
            return;
        }
        let at = self.at.min(count - 1);
        self.at = (at + count).saturating_add_signed(by) % count;
        self.reveal.ask();
        cx.notify();
    }

    /// What the list does with other keys.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let items = (self.choices.items)(cx);
        if items.is_empty() {
            return;
        }
        let at = self.at.min(items.len() - 1);
        let key = event.keystroke.key.as_str();
        self.at = match key {
            _ if event.keystroke.modifiers.modified() => return,
            "home" => 0,
            "end" => items.len() - 1,
            letter if letter.chars().count() == 1 => {
                let begins = |i: &usize| items[*i].name.to_lowercase().starts_with(letter);
                let after = (at + 1..items.len()).chain(0..at);
                match after.into_iter().find(begins) {
                    Some(found) => found,
                    None => return,
                }
            }
            _ => return,
        };
        self.reveal.ask();
        cx.stop_propagation();
        cx.notify();
    }

    fn drop_down(
        &self,
        height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let (place, is_open) = (self.place.get(), self.is_open);
        let items = self.items.clone();
        let count = items.len();
        let at = self.at.min(count.saturating_sub(1));
        let has_pictures = items.iter().any(|item| item.picture.is_some());
        // A list says by a mark at its side what is chosen. A menu has only what can be done, and nothing that is chosen.
        let looks = match self.icon {
            None => Looks::LIST,
            Some(_) => Looks::MENU,
        };
        let by_key = window.last_input_was_keyboard();
        let line = px(if theme.contrast { 1. } else { 0. });
        let all = items.into_iter().enumerate().map(|(i, item)| {
            let is_here = i == at;
            // One in a menu is only lit while the mouse is on it.
            let is_lit = is_here && (self.icon.is_none() || by_key);
            let mark = div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(px(3.))
                        .h(dip(16.))
                        .rounded(px(1.5))
                        .bg(theme.accent),
                );
            let picture = item.picture.map(|picture| picture(theme.text));
            let disabled = item.disabled;
            let row = div()
                .id(i)
                .debug_selector(move || format!("choice {i}"))
                .role(Role::ListBoxOption)
                .aria_label(item.name.clone())
                .aria_selected(item.is_chosen)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .when(is_here, |row| row.aria_active_descendant())
                .when(disabled, |row| {
                    row.text_color(theme.dim)
                        .opacity(0.45)
                        .a11y_synthetic_children(|builder| builder.parent_node().set_disabled())
                })
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .min_h(dip(looks.entry))
                .line_height(dip(looks.line))
                // In high contrast there is room for a line around it, so that it stays as large when it is lit.
                .border(line)
                .border_color(gpui::transparent_black())
                .pt(looks.padding[0] - line)
                .pb(looks.padding[1] - line)
                .px(px(11.) - line)
                .rounded(looks.round)
                .when(!disabled, |row| {
                    let [over, down] =
                        [theme.hover, theme.hover_down].map(|it| theme.flyout.blend(it));
                    row.when(is_lit || item.is_chosen, |row| row.bg(over))
                        .when(self.icon.is_some(), |row| {
                            row.hover(move |row| marked(row.bg(over), theme))
                        })
                        .active(move |row| row.bg(down))
                })
                .when(item.is_chosen, |row| row.child(mark))
                .when(is_here, |row| {
                    let row = row.child(self.reveal.draw(&self.list));
                    let row = if disabled || !is_lit {
                        row
                    } else {
                        marked(row, theme)
                    };
                    row.when(by_key, |row| {
                        row.shadow(ring(theme.flyout, theme)[..1].to_vec())
                    })
                })
                .when(has_pictures, |row| {
                    row.child(centred(div()).size(dip(20.)).flex_none().children(picture))
                })
                .child({
                    let name = div().relative().top(lower(&item.name)).min_w_0();
                    name.child(item.name)
                })
                .when(!disabled && is_open, |row| {
                    let row = row.on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.at != i {
                            this.at = i;
                            cx.notify();
                        }
                    }));
                    row.on_click(cx.listener(move |this, _, window, cx| this.choose(i, window, cx)))
                });
            let line = div().h(px(1.)).my(px(1.)).flex_none().bg(theme.line);
            let line = item.has_line.then_some(line);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .children(line)
                .child(div().px(looks.beside).py(Looks::GAP).child(row))
        });
        sheet("list", cx)
            .debug_selector(|| "list".into())
            .role(Role::ListBox)
            .aria_label((self.choices.name)(cx))
            .track_scroll(&self.list)
            // What is below it can be used again while it goes away.
            .when(is_open, |list| list.track_focus(&self.inside).occlude())
            .flex()
            .flex_col()
            .py(looks.around)
            .min_w(place.size.width.max(looks.least_width))
            .max_w(window.viewport_size().width - px(16.))
            .max_h(height)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.go(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.go(1, cx)))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                // Not while it goes away.
                if this.is_open {
                    this.open(false, window, cx);
                }
            }))
            .children(all)
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, now) = (theme(cx), (self.choices.read)(cx));
        let given = self.back.as_ref().map(|_| self.place.get());
        let is_open = self.is_open && !now.disabled;
        if is_open {
            self.items = (self.choices.items)(cx);
        }
        let (items, button_place) = (&self.items, self.place.get());
        let (from, anchor, away, height) = match self.icon {
            Some(_) => {
                let wanted =
                    Looks::MENU.whole(items, window) * (16. / f32::from(window.rem_size()));
                let (anchor, height) = beside(button_place, wanted.into(), window);
                let from = match anchor {
                    Anchor::BottomLeft => From::Below,
                    _ => From::Above,
                };
                // At the mouse it begins right there.
                let is_button = button_place.size.height > px(0.);
                (from, anchor, px(if is_button { 4. } else { 0. }), height)
            }
            None => {
                let place = Place::over(button_place, items, window);
                let from = From::Chosen {
                    at: button_place.center().y,
                    top: button_place.bottom() + place.away,
                };
                (from, Anchor::TopLeft, place.away, place.height)
            }
        };
        let popped = self.popping.sample(is_open, from, window, cx);
        if given.is_some() && popped.is_none() {
            return div().into_any_element();
        }
        let place = self.place.clone();
        let measure = canvas(move |it, _, _| place.set(it), |_, _, _, _| {});
        let this = cx.entity();
        let button = div()
            .id("button")
            .relative()
            .flex()
            .items_center()
            .rounded(px(4.))
            .map(|button| {
                let is_seen = has_ring(&self.focus, window);
                let (button, on) = match self.icon {
                    _ if given.is_some() => return button,
                    Some(_) if !self.is_raised => {
                        let hover = theme.ground.blend(theme.hover);
                        let button = button.hover(move |style| marked(style.bg(hover), theme));
                        (button, theme.ground)
                    }
                    _ => (raised(button, theme.card, theme), theme.card),
                };
                ringed(button, is_seen, on, theme)
            })
            .child(measure.absolute().inset_0())
            .children(is_open.then(|| lid(window)))
            .map(|button| match self.icon {
                // What it opens at is drawn by somebody else.
                _ if let Some(given) = given => button.w(given.size.width).h(given.size.height),
                Some(picture) => button
                    .debug_selector(move || format!("{picture:?}"))
                    .size(dip(if self.is_raised { HEIGHT } else { 28. }))
                    .justify_center()
                    // It would cover the list.
                    .when(!self.is_open, |button| {
                        button.tooltip(tip((self.choices.name)(cx)))
                    })
                    .child(icon(picture, theme.text)),
                None => button
                    .gap(px(8.))
                    .min_h(dip(HEIGHT))
                    .px(px(12.))
                    // ComboBoxPadding.
                    .pt(px(5.))
                    .pb(px(7.))
                    .text_color(theme.text)
                    .children(now.picture.map(|it| centred(div()).child(it(theme.text))))
                    .child(
                        div()
                            .relative()
                            .top(lower(&now.name))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.measure(&now.name, window, cx))
                            .child(now.name.clone()),
                    )
                    .child(centred(icon(Icon::Down, theme.dim)).size(dip(12.))),
            })
            .when(!now.disabled, |button| {
                button.on_click(cx.listener(|this, _, window, cx| {
                    this.open(!this.is_open, window, cx);
                }))
            });
        let list = popped.map(|popped| {
            let list = self.drop_down(height, window, cx);
            (anchor, away, popped.draw(list))
        });
        let all = match given {
            None => {
                let popup = Popup::new("popup", button);
                let popup = match list {
                    Some((anchor, away, list)) => popup.anchor(anchor).offset(away).content(list),
                    None => popup,
                };
                popup.into_any_element()
            }
            // `Popup` has to find out first where its button is. Without a list in the first frame, the focus would be lost.
            Some(it) => {
                let list = list.map(|(anchor, away, list)| {
                    let at = match anchor {
                        Anchor::BottomLeft => it.origin - point(px(0.), away),
                        _ => it.bottom_left() + point(px(0.), away),
                    };
                    let list = anchored().anchor(anchor).position(at).child(list);
                    deferred(list.snap_to_window_with_margin(px(8.))).with_priority(1)
                });
                let button = anchored().position(it.origin).child(button);
                div().child(button).children(list).into_any_element()
            }
        };
        let confirmed = this.clone();
        Select::new("menu")
            .when(self.icon.is_none(), |all| all.w_full())
            .focus_handle(&self.focus)
            .content_focus_handle(&self.inside)
            .open(self.is_open)
            .disabled(now.disabled)
            .when(now.disabled, |all| all.opacity(0.45))
            .accessibility_label((self.choices.name)(cx))
            .accessibility_value(now.name)
            .on_open_change(move |is_open, window, cx| {
                this.update(cx, |this, cx| this.open(is_open, window, cx));
            })
            .on_confirm(move |window, cx| {
                confirmed.update(cx, |this, cx| this.choose(this.at, window, cx));
            })
            .child(all)
            .into_any_element()
    }
}

/// A menu with something right beside its button, such as ▶.
pub fn with(menu: &Entity<Menu>, what: impl IntoElement) -> Side {
    let menu = div().flex_1().min_w_0().child(menu.clone());
    let all = div().flex().gap(px(8.)).child(menu).child(what);
    Side::Menu(all.into_any_element())
}

/// The row of a setting that is one out of many.
pub struct Choice {
    row: Row,
    menu: Entity<Menu>,
}

impl Choice {
    pub fn new(
        row: Row,
        choices: impl FnOnce(&Row) -> Choices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let choices = choices(&row);
        let menu = cx.new(|cx| Menu::new(choices, window, cx));
        Self { row, menu }
    }

    /// The name of a row, for its menu.
    pub fn name(row: &Row) -> Read<SharedString> {
        let name = row.name;
        Rc::new(move |cx| t(name, cx))
    }
}

impl Render for Choice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = Parts {
            beside: Some(Side::Menu(self.menu.clone().into_any_element())),
            ..Default::default()
        };
        self.row.draw(parts, &self.menu.read(cx).focus, cx)
    }
}
