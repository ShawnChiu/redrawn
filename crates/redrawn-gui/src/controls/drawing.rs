//! A large picture of a line that is changed by dragging its points: a corner, or how an animation goes on. A line can also
//! come out of an SVG picture, and innermost, it can be typed.
use super::field::{self, Entry, Field, Kind as Text};
use super::switch::check;
use super::{Read, button, fold, has_ring, ringed, wrong};
use crate::line::svg::{self, Useless};
use crate::line::{Kind, Line, Part, Place};
use crate::model::{Gesture, Leaf, Refused, Scope, Value, look_of};
use crate::names;
use crate::picture;
use crate::state::State;
use crate::theme::{SMALL, dip, halo, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, App, AppContext as _, Bounds, Context, Entity, ExternalPaths, FocusHandle};
use gpui::{
    Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
};
use gpui::{MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, PathPromptOptions};
use gpui::{
    PathBuilder, Pixels, PlatformInput, Point, Render, Role, ScrollHandle, SharedString, Task,
    Window,
};
use gpui::{StatefulInteractiveElement as _, Styled as _, canvas, div, point, relative};
use gpui::{prelude::FluentBuilder as _, px};
use gpui_base::input::TextareaMode;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What is left free around the line, as a part of the picture. The dots at the sides need room, too.
const INSET: f64 = 0.1;
/// Half of what can be hit of a dot, in DIP.
const NEAR: f32 = 14.;
/// All handles are shown as long as there are no more points than this, and then only those of the chosen one.
const FEW: usize = 4;

type Write = dyn Fn(Value, Gesture, &mut App) -> Result<(), Refused>;

#[derive(Clone, Default)]
pub struct Reading {
    /// None if there is no line in it to go on from.
    pub value: Option<Value>,
    pub disabled: bool,
}

/// What is drawn, wherever it stands in the settings.
#[derive(Clone)]
pub struct Subject {
    pub kind: Kind,
    /// For screen readers.
    pub name: Read<SharedString>,
    pub read: Read<Reading>,
    pub write: Rc<Write>,
}

struct Drag {
    part: Part,
    /// From the mouse to the middle of what it has taken.
    off: Place,
    gesture: Gesture,
    /// Where the picture was at first. What is above it may grow meanwhile.
    bounds: Bounds<Pixels>,
    /// The part that was in the picture at first. It stays so until the end, or what is dragged would leave the mouse.
    area: Area,
}

/// What there is to say below the buttons.
#[derive(Clone, Copy, PartialEq)]
enum Said {
    Wrong(W),
    Good(W),
}

pub struct Drawing {
    state: Entity<State>,
    subject: Subject,
    page: ScrollHandle,
    line: Line,
    /// The value that the line is of.
    seen: Option<Value>,
    is_mirrored: bool,
    chosen: Option<Part>,
    drag: Option<Drag>,
    dots: HashMap<Part, FocusHandle>,
    /// Of what is to be ticked.
    checks: [FocusHandle; 2],
    place: Rc<Cell<Bounds<Pixels>>>,
    /// The lines of a picture, if there is more than one.
    found: Vec<Line>,
    said: Option<Said>,
    reading: Option<Task<()>>,
    is_svg: bool,
    field: Entity<Field<TextareaMode>>,
}

/// Where a place of the line is in the picture, in parts of its size, and the other way round.
#[derive(Clone, Copy)]
struct Area {
    kind: Kind,
    reach: [f64; 2],
}

impl Area {
    fn of(line: &Line) -> Self {
        Self {
            kind: line.kind,
            reach: line.reach(),
        }
    }

    /// The upper and the lower side. For an animation, up is more.
    fn sides(self) -> [f64; 2] {
        let [low, high] = self.reach;
        match self.kind {
            Kind::Corner => [low, high],
            Kind::Motion => [high, low],
        }
    }

    fn part(self, [x, y]: Place) -> [f32; 2] {
        let [top, bottom] = self.sides();
        let all = [x, (y - top) / (bottom - top)];
        all.map(|v| (INSET + v * (1. - 2. * INSET)) as f32)
    }

    fn place(self, part: [f64; 2]) -> Place {
        let [x, y] = part.map(|v| (v - INSET) / (1. - 2. * INSET));
        let [top, bottom] = self.sides();
        [x, top + y * (bottom - top)]
    }

    fn at(self, place: Place, bounds: Bounds<Pixels>) -> Point<Pixels> {
        let [x, y] = self.part(place);
        bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
    }

    fn from(self, at: Point<Pixels>, bounds: Bounds<Pixels>) -> Place {
        let off = at - bounds.origin;
        self.place([
            f64::from(off.x / bounds.size.width),
            f64::from(off.y / bounds.size.height),
        ])
    }
}

/// How wide the picture is at most in DIP, and how much higher than wide.
fn size_of(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Corner => (280., 1.),
        Kind::Motion => (320., 0.75),
    }
}

/// Goes on from here if there is nothing else.
fn usual(kind: Kind) -> Line {
    let name = match kind {
        Kind::Corner => "round",
        Kind::Motion => "smooth",
    };
    Line::read(kind, &Value::text(name)).expect("a name of redrawn")
}

fn said(why: Useless, kind: Kind) -> W {
    match (why, kind) {
        (Useless::Unreadable, _) => W::FileNotRead,
        (Useless::TooLarge, _) => W::FileTooLarge,
        (Useless::NoPicture, _) => W::NoPicture,
        (Useless::NoLine, _) => W::NoLine,
        (Useless::NoneFits, Kind::Corner) => W::NoCornerLine,
        (Useless::NoneFits, Kind::Motion) => W::NoCurveLine,
    }
}

/// Why redrawn does not take a path that was typed.
fn mistake(refused: &Refused, kind: Kind) -> W {
    let why = match refused {
        Refused::Wrong(mistake) => mistake.says(),
        _ => "",
    };
    match kind {
        _ if why.contains("than 20 curves") => W::TooManyCurves,
        _ if why.contains("open line") => W::NotOneLine,
        _ if why.contains("cross itself") => W::CrossesItself,
        Kind::Corner => W::NoCorner,
        Kind::Motion => W::NoCurve,
    }
}

impl Drawing {
    pub fn new(
        state: &Entity<State>,
        subject: Subject,
        page: &ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entry = Self::entry(&subject);
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.up(cx);
            }
        })
        .detach();
        Self {
            state: state.clone(),
            page: page.clone(),
            line: usual(subject.kind),
            subject,
            seen: None,
            is_mirrored: false,
            chosen: None,
            drag: None,
            dots: HashMap::new(),
            checks: [(); 2].map(|_| cx.focus_handle()),
            place: Rc::default(),
            found: vec![],
            said: None,
            reading: None,
            is_svg: false,
            field: cx.new(|cx| Field::new(state, entry, window, cx)),
        }
    }

    /// The line as text.
    fn entry(subject: &Subject) -> Entry {
        let Subject {
            kind, read, write, ..
        } = subject.clone();
        let hint = match kind {
            Kind::Corner => "M0,1 C0,0.3 0.3,0 1,0",
            Kind::Motion => "M0,1 C0.3,1 0,0 1,0",
        };
        Entry {
            name: Rc::new(|cx| t(W::AsText, cx)),
            kind: Text::Code,
            read: Rc::new(move |cx| {
                let now = read(cx);
                let text = match now.value {
                    // Names are in a menu.
                    Some(Value::Text(path)) if path.trim_start().starts_with(['M', 'm']) => path,
                    _ => String::new(),
                };
                field::Reading {
                    text,
                    hint: hint.into(),
                    pale: false,
                    disabled: now.disabled,
                }
            }),
            write: Rc::new(move |text, gesture, cx| {
                // A name is right in the file, but it is no path.
                let wrong = match text.starts_with(['M', 'm']) {
                    false => mistake(&Refused::Form, kind),
                    true => match write(Value::text(text), gesture, cx) {
                        Ok(()) | Err(Refused::Broken) => return Ok(()),
                        Err(why) => mistake(&why, kind),
                    },
                };
                Err(t(wrong, cx))
            }),
            step: None,
        }
    }

    /// Gives the focus to the first thing that can be moved.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update(cx);
        if let Some(first) = self.parts().first().copied() {
            self.choose(first, window, cx);
        }
    }

    /// The line follows the settings, unless they only say what it said itself.
    fn update(&mut self, cx: &App) {
        let now = (self.subject.read)(cx).value;
        if now == self.seen {
            return;
        }
        let line = now
            .as_ref()
            .and_then(|value| Line::read(self.subject.kind, value));
        self.line = line.unwrap_or_else(|| usual(self.subject.kind));
        self.is_mirrored = self.line.is_symmetrical();
        self.seen = now;
        (self.drag, self.said) = (None, None);
        self.found.clear();
        self.chosen = self
            .chosen
            .filter(|part| self.line.has(*part, self.is_mirrored));
    }

    /// Writes the line, or leaves everything as it was if redrawn would not take it.
    fn put(&mut self, line: Line, gesture: Gesture, cx: &mut Context<Self>) -> bool {
        let mut settled = line.clone();
        settled.settle();
        let value = settled.value();
        let is_new = self.seen.as_ref() != Some(&value);
        if is_new && (self.subject.write.clone())(value.clone(), gesture, cx).is_err() {
            return false;
        }
        // In the middle of a drag, the rest of it does not move away.
        self.line = if self.drag.is_some() { line } else { settled };
        self.seen = Some(value);
        self.said = None;
        cx.notify();
        true
    }

    /// The points and handles that are seen, from the beginning to the end.
    fn parts(&self) -> Vec<Part> {
        let count = self.line.points.len();
        let all = (0..count).flat_map(|i| [Part::Before(i), Part::Point(i), Part::After(i)]);
        all.filter(|part| self.line.has(*part, self.is_mirrored) && self.is_shown(*part))
            .collect()
    }

    fn is_shown(&self, part: Part) -> bool {
        let is_near = self
            .chosen
            .is_some_and(|chosen| chosen.point() == part.point());
        let is_fixed_end = !self.line.has(Part::Point(part.point()), self.is_mirrored);
        matches!(part, Part::Point(_)) || self.line.points.len() <= FEW || is_near || is_fixed_end
    }

    /// The point that the buttons are for.
    fn point(&self) -> Option<usize> {
        let i = self.chosen?.point();
        (i < self.line.points.len() && self.line.can_remove(i)).then_some(i)
    }

    fn choose(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = Some(part);
        self.dot(part, cx).focus(window, cx);
        cx.notify();
    }

    fn dot(&mut self, part: Part, cx: &App) -> FocusHandle {
        let new = || cx.focus_handle().tab_stop(true);
        self.dots.entry(part).or_insert_with(new).clone()
    }

    /// What part of the line's surroundings is in the picture.
    fn area(&self) -> Area {
        let dragged = self.drag.as_ref().map(|drag| drag.area);
        dragged.unwrap_or_else(|| Area::of(&self.line))
    }

    fn down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        field::finish_typing(cx);
        self.update(cx);
        if (self.subject.read)(cx).disabled {
            return;
        }
        let (area, bounds) = (self.area(), self.place.get());
        let near = window.rem_size() * (NEAR / 16.);
        let away = |place: Place| {
            let off = area.at(place, bounds) - event.position;
            off.x.as_f32().hypot(off.y.as_f32())
        };
        let mut all: Vec<_> = self.parts();
        // Of two in the same place, the handle, or nobody could pull it out.
        all.sort_by_key(|part| matches!(part, Part::Point(_)));
        let nearest = all
            .into_iter()
            .map(|part| (away(self.line.place(part)), part));
        let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
        let taken = nearest.filter(|(far, _)| *far <= near.as_f32());
        let gesture = self.state.update(cx, |state, _| state.new_drag());
        let part = match taken {
            Some((_, part)) => part,
            None => {
                let (_, i, t) = self.line.nearest(area.from(event.position, bounds));
                let mut line = self.line.clone();
                let is_near = away(line.along(i, t)) <= near.as_f32();
                let new = is_near.then(|| line.add(i, t, self.is_mirrored)).flatten();
                match new {
                    Some(new) if self.put(line, gesture, cx) => Part::Point(new),
                    _ => return,
                }
            }
        };
        let (at, mouse) = (self.line.place(part), area.from(event.position, bounds));
        self.drag = Some(Drag {
            part,
            off: [at[0] - mouse[0], at[1] - mouse[1]],
            gesture,
            bounds,
            area,
        });
        self.choose(part, window, cx);
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (part, off, gesture, area) = (drag.part, drag.off, drag.gesture, drag.area);
        if event.pressed_button != Some(MouseButton::Left) || !self.line.has(part, self.is_mirrored)
        {
            return self.up(cx);
        }
        let mouse = area.from(event.position, drag.bounds);
        let to = [mouse[0] + off[0], mouse[1] + off[1]];
        let mut line = self.line.clone();
        line.drag(part, to, self.is_mirrored);
        self.put(line, gesture, cx);
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.line.settle();
            self.state.update(cx, |state, cx| state.settle(cx));
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let is_other = key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
        let Some(part) = self
            .chosen
            .filter(|part| !is_other && self.line.has(*part, self.is_mirrored))
        else {
            return;
        };
        if (self.subject.read)(cx).disabled {
            return;
        }
        let step = if key.modifiers.shift { 0.1 } else { 0.01 };
        // Up is less in a corner, and more in an animation.
        let up = match self.line.kind {
            Kind::Corner => -step,
            Kind::Motion => step,
        };
        let by = match key.key.as_str() {
            "left" => [-step, 0.],
            "right" => [step, 0.],
            "up" => [0., up],
            "down" => [0., -up],
            "delete" | "backspace" => {
                cx.stop_propagation();
                return self.remove(window, cx);
            }
            "space" | "enter" if matches!(part, Part::Point(_)) => {
                cx.stop_propagation();
                return self.smooth(cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        let [x, y] = self.line.place(part);
        let mut line = self.line.clone();
        line.drag(part, [x + by[0], y + by[1]], self.is_mirrored);
        let gesture = self.state.read(cx).key(cx);
        self.put(line, gesture, cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.up(cx);
        let mut line = self.line.clone();
        let near = self.chosen.map(Part::point);
        if let Some(new) = line.add_somewhere(near, self.is_mirrored)
            && self.put(line, Gesture::Once, cx)
        {
            self.choose(Part::Point(new), window, cx);
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.up(cx);
        let Some(i) = self.point() else {
            return;
        };
        let mut line = self.line.clone();
        line.remove(i, self.is_mirrored);
        if self.put(line, Gesture::Once, cx) {
            let near = Part::Point(i.min(self.line.points.len() - 1).saturating_sub(1));
            self.chosen = Some(near);
            let parts = self.parts();
            let next = parts.iter().find(|part| part.point() == near.point());
            if let Some(next) = next.or(parts.first()).copied() {
                self.choose(next, window, cx);
            }
        }
    }

    fn smooth(&mut self, cx: &mut Context<Self>) {
        self.up(cx);
        let Some(i) = self.point() else {
            return;
        };
        let mut line = self.line.clone();
        line.set_smooth(i, !line.points[i].is_smooth, self.is_mirrored);
        self.put(line, Gesture::Once, cx);
    }

    fn mirror(&mut self, on: bool, cx: &mut Context<Self>) {
        self.up(cx);
        let mut line = self.line.clone();
        if on && !line.is_symmetrical() {
            line.make_symmetrical();
            if !self.put(line, Gesture::Once, cx) {
                return;
            }
        }
        (self.is_mirrored, self.chosen) = (on, None);
        cx.notify();
    }

    fn choose_file(&mut self, cx: &mut Context<Self>) {
        if !self.state.read(cx).reach.outside {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let scope = self.state.read(cx).scope();
        self.reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.load(path, scope, cx));
            }
        }));
    }

    fn load(&mut self, file: PathBuf, scope: Scope, cx: &mut Context<Self>) {
        let kind = self.subject.kind;
        self.take(scope, move || svg::load(&file, kind), cx);
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if !self.state.read(cx).reach.outside {
            return;
        }
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        let (kind, scope) = (self.subject.kind, self.state.read(cx).scope());
        let text = text.unwrap_or_default();
        self.take(scope, move || svg::read_text(&text, kind), cx);
    }

    /// Reads lines beside everything else, as that may take a moment, and goes on with the only one.
    fn take(
        &mut self,
        scope: Scope,
        read: impl FnOnce() -> Result<Vec<Line>, Useless> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let reading = cx.background_executor().spawn(async move { read() });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                // Never for windows that it was not meant for.
                if this.state.read(cx).scope() == scope {
                    this.taken(read, cx);
                }
            });
        }));
    }

    fn taken(&mut self, read: Result<Vec<Line>, Useless>, cx: &mut Context<Self>) {
        self.update(cx);
        (self.found, self.said) = match read {
            Ok(all) => (all, None),
            Err(why) => (vec![], Some(Said::Wrong(said(why, self.subject.kind)))),
        };
        if let [one] = &self.found[..] {
            let one = one.clone();
            self.found.clear();
            self.use_line(one, cx);
        }
        cx.notify();
    }

    fn use_line(&mut self, line: Line, cx: &mut Context<Self>) {
        self.up(cx);
        let is_symmetrical = line.is_symmetrical();
        if self.put(line, Gesture::Once, cx) {
            (self.is_mirrored, self.chosen) = (is_symmetrical, None);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.state.read(cx).reach.outside {
            return;
        }
        let (name, hint) = match self.subject.kind {
            Kind::Corner => ("corner.svg", W::CornerHint),
            Kind::Motion => ("curve.svg", W::CurveHint),
        };
        let text = svg::template(&self.line, &t(hint, cx));
        let to = cx.prompt_for_new_path(Path::new(""), Some(name));
        self.reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(to))) = to.await {
                let done = std::fs::write(to, text);
                let _ = this.update(cx, |this, cx| {
                    this.said = Some(match done {
                        Ok(()) => Said::Good(W::TemplateSaved),
                        Err(_) => Said::Wrong(W::TemplateNotSaved),
                    });
                    cx.notify();
                });
            }
        }));
    }

    /// Listens to the mouse on the whole picture, for the dots are close to each other and the nearest one counts.
    fn listener(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (place, this) = (self.place.clone(), cx.weak_entity());
        let held = self.drag.as_ref().map(|drag| drag.bounds.top());
        let page = self.page.clone();
        canvas(
            move |bounds, window, _| {
                place.set(bounds);
                // It stays below the mouse, even if a note comes up further above.
                let by = held.map_or(px(0.), |top| top - bounds.top());
                if by != px(0.) {
                    let to = (page.offset().y + by).clamp(-page.max_offset().y, px(0.));
                    if to != page.offset().y {
                        page.set_offset(point(px(0.), to));
                        window.on_next_frame(|window, _| window.refresh());
                    }
                }
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox: Hitbox, window, _| {
                let its = this.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let is_it = event.button == MouseButton::Left && hitbox.is_hovered(window);
                    if phase.bubble() && is_it {
                        // Otherwise the focus would go to the dot that is drawn last.
                        window.prevent_default();
                        window.capture_pointer(hitbox.id);
                        let _ = its.update(cx, |this, cx| this.down(event, window, cx));
                    }
                });
                let its = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if cx.has_active_drag() && window.last_input_was_keyboard() {
                        // For GPUI, a file that comes after a key was pressed is above nothing.
                        let move_again = PlatformInput::MouseMove(event.clone());
                        window.defer(cx, move |window, cx| {
                            window.dispatch_event(move_again, cx);
                        });
                    }
                    if phase.capture() {
                        let _ = its.update(cx, |this, cx| this.moved(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = this.update(cx, |this, cx| this.up(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The line, and what it is about.
    fn lines(&self, cx: &App) -> impl IntoElement + use<> {
        let (theme, line, area) = (theme(cx), self.line.clone(), self.area());
        let arms: Vec<_> = self
            .parts()
            .into_iter()
            .filter(|part| !matches!(part, Part::Point(_)))
            .map(|part| [line.points[part.point()].at, line.place(part)])
            .collect();
        let is_mirrored = self.is_mirrored;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let at = |place: Place| area.at(place, bounds);
                let thin = |from: Place, to: Place, window: &mut Window| {
                    let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(4.)]);
                    path.move_to(at(from));
                    path.line_to(at(to));
                    picture::paint(path, theme.outline, window);
                };
                let along = |path: &mut PathBuilder| {
                    for curve in line.beziers() {
                        let [a, b, to] = [curve.p1, curve.p2, curve.p3].map(|p| at([p.x, p.y]));
                        path.cubic_bezier_to(to, a, b);
                    }
                };
                let [first, last] = [0, line.points.len() - 1].map(|i| line.points[i].at);
                let mut path = PathBuilder::stroke(px(2.5));
                if line.kind == Kind::Corner {
                    // The sides of the window go on to the edge of the picture.
                    let end = bounds.bottom_right();
                    let [down, right] = [point(at(first).x, end.y), point(end.x, at(last).y)];
                    let mut inside = PathBuilder::fill();
                    inside.move_to(down);
                    inside.line_to(at(first));
                    along(&mut inside);
                    inside.line_to(right);
                    inside.line_to(end);
                    inside.close();
                    picture::paint(inside, theme.accent.opacity(0.16), window);
                    if is_mirrored {
                        thin([0., 0.], [1., 1.], window);
                    }
                    path.move_to(down);
                    path.line_to(at(first));
                    along(&mut path);
                    path.line_to(right);
                } else {
                    thin([0., 0.], [1., 0.], window);
                    thin([0., 1.], [1., 1.], window);
                    path.move_to(at(first));
                    along(&mut path);
                }
                picture::paint(path, theme.accent, window);
                for [from, to] in arms {
                    let mut arm = PathBuilder::stroke(px(1.));
                    arm.move_to(at(from));
                    arm.line_to(at(to));
                    picture::paint(arm, theme.text, window);
                }
            },
        )
        .absolute()
        .inset_0()
    }

    fn name_of(&self, part: Part, cx: &App) -> SharedString {
        let count = self.line.points.len();
        let i = part.point();
        let nth = (i + 1).to_string();
        let what = match part {
            Part::Point(0) => t(W::Beginning, cx),
            Part::Point(_) if i + 1 == count => t(W::End, cx),
            Part::Point(_) => say(
                W::PointOf,
                &[("index", &nth), ("total", &count.to_string())],
                cx,
            ),
            Part::Before(_) => say(W::HandleBefore, &[("index", &nth)], cx),
            Part::After(_) => say(W::HandleAfter, &[("index", &nth)], cx),
        };
        let [x, y] = self.line.place(part).map(|v| (v * 100.).round() / 100.);
        let [x, y] = [x, y].map(names::number);
        let coords = match self.line.kind {
            Kind::Corner => say(W::AcrossDown, &[("x", &x), ("y", &y)], cx),
            Kind::Motion => say(W::TimeDone, &[("time", &x), ("progress", &y)], cx),
        };
        say(W::Part, &[("first", &what), ("second", &coords)], cx)
    }

    fn draw_dot(
        &mut self,
        part: Part,
        is_disabled: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let focus = self.dot(part, cx).tab_stop(!is_disabled);
        let has_ring = has_ring(&focus, window);
        let is_chosen = self.chosen == Some(part);
        let is_point = matches!(part, Part::Point(_));
        let is_sharp = is_point && self.point_is_sharp(part.point());
        let size = if is_point { 13. } else { 10. };
        let dot = div()
            .size(dip(size))
            .when(!is_sharp, |dot| dot.rounded_full())
            .when(is_sharp, |dot| dot.rounded(px(2.)))
            .map(|dot| match is_point {
                true => dot.bg(theme.accent).border_2().border_color(theme.ground),
                false => dot.bg(theme.ground).border_2().border_color(theme.text),
            })
            .when(is_chosen, |dot| dot.shadow(vec![halo(theme.text, 2.)]))
            .map(|dot| ringed(dot, has_ring, theme.ground, theme));
        let [x, y] = self.area().part(self.line.place(part));
        div()
            .id(SharedString::from(format!("{part:?}")))
            .debug_selector(move || format!("{part:?}"))
            .track_focus(&focus)
            .role(Role::Button)
            .aria_label(self.name_of(part, cx))
            .aria_selected(is_chosen)
            .when(is_disabled, |dot| {
                dot.a11y_synthetic_children(|builder| builder.parent_node().set_disabled())
            })
            .on_key_down(cx.listener(Self::key))
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .size(dip(2. * NEAR))
            .ml(dip(-NEAR))
            .mt(dip(-NEAR))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(dot)
    }

    fn point_is_sharp(&self, i: usize) -> bool {
        self.line.can_remove(i) && !self.line.points[i].is_smooth
    }

    /// The ends of a corner that is the same on both sides, which stay where they are.
    fn fixed(&self, cx: &App) -> Vec<AnyElement> {
        let area = self.area();
        let ends = [0, self.line.points.len() - 1].map(Part::Point);
        let ends = ends.into_iter();
        ends.filter(|part| !self.line.has(*part, self.is_mirrored))
            .map(|part| {
                let [x, y] = area.part(self.line.place(part));
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .size(dip(6.))
                    .ml(dip(-3.))
                    .mt(dip(-3.))
                    .rounded_full()
                    .bg(theme(cx).accent)
                    .into_any_element()
            })
            .collect()
    }

    fn draw_picture(
        &mut self,
        is_disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (theme, (width, height)) = (theme(cx), size_of(self.subject.kind));
        let focused = self.parts().into_iter().find(|part| {
            let focus = self.dots.get(part);
            focus.is_some_and(|focus| focus.is_focused(window))
        });
        self.chosen = focused.or(self.chosen);
        let parts = self.parts();
        let dots: Vec<_> = parts
            .into_iter()
            .map(|part| {
                self.draw_dot(part, is_disabled, window, cx)
                    .into_any_element()
            })
            .collect();
        let state = self.state.clone();
        div()
            .id("picture")
            .debug_selector(|| "picture".into())
            .role(Role::Group)
            .aria_label((self.subject.name)(cx))
            .relative()
            .w_full()
            .max_w(dip(width))
            .mx_auto()
            .aspect_ratio(1. / height)
            .rounded(px(4.))
            .bg(theme.ground)
            .border_1()
            .border_color(theme.line)
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(theme.accent))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.load(path.clone(), state.read(cx).scope(), cx);
                }
            }))
            .child(self.lines(cx))
            .children(self.fixed(cx))
            .children(dots)
            .child(self.listener(cx))
    }

    fn tools(&self, is_disabled: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, its) = (cx.entity(), cx.entity());
        let card = theme(cx).card;
        let point = self.point().filter(|_| !is_disabled);
        let faint = |is_off: bool| if is_off { 0.45 } else { 1. };
        let has_room = self.line.has_room(self.is_mirrored) && !is_disabled;
        let add = button("add", t(W::AddPoint, cx), card, cx)
            .debug_selector(|| "add point".into())
            .disabled(!has_room)
            .opacity(faint(!has_room))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let remove = button("remove", t(W::RemovePoint, cx), card, cx)
            .debug_selector(|| "remove point".into())
            .disabled(point.is_none())
            .opacity(faint(point.is_none()))
            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)));
        let is_smooth = point.is_some_and(|i| self.line.points[i].is_smooth);
        let smooth = check(t(W::SmoothPoint, cx), is_smooth, &self.checks[0], cx)
            .debug_selector(|| "smooth".into())
            .disabled(point.is_none())
            .on_change(move |_, _, _, cx| its.update(cx, |this, cx| this.smooth(cx)));
        let smooth = div()
            .id("smooth")
            .opacity(faint(point.is_none()))
            .child(smooth);
        let mirror = (self.line.kind == Kind::Corner).then(|| {
            let name = t(W::Symmetrical, cx);
            let mirror = check(name, self.is_mirrored, &self.checks[1], cx)
                .debug_selector(|| "symmetrical".into())
                .disabled(is_disabled)
                .on_change(move |_, _, _, cx| {
                    this.update(cx, |this, cx| this.mirror(!this.is_mirrored, cx));
                });
            div().id("mirror").opacity(faint(is_disabled)).child(mirror)
        });
        let line = || div().flex().flex_wrap().gap_x(px(14.)).gap_y(px(6.));
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(line().gap_x(px(8.)).child(add).child(remove))
            .child(line().child(smooth).children(mirror))
    }

    /// For whoever has a drawing already, or wants to type a path.
    fn svg(&self, is_disabled: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let card = theme(cx).card;
        let faint = if is_disabled { 0.45 } else { 1. };
        let fold = fold("svg", W::Svg, self.is_svg, card, cx)
            .debug_selector(|| "svg".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_svg = !this.is_svg;
                cx.notify();
            }));
        let one = |id: &'static str, name: W, cx: &App| {
            button(id, t(name, cx), card, cx).debug_selector(move || id.into())
        };
        let open = one("open svg", W::OpenSvg, cx)
            .disabled(is_disabled)
            .opacity(faint)
            .on_click(cx.listener(|this, _, _, cx| this.choose_file(cx)));
        let paste = one("paste svg", W::PasteSvg, cx)
            .disabled(is_disabled)
            .opacity(faint)
            .on_click(cx.listener(|this, _, _, cx| this.paste(cx)));
        let save = one("save svg", W::SaveTemplate, cx)
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children([open, paste, save]);
        let said = self.said.map(|said| match said {
            Said::Wrong(what) => wrong(t(what, cx), cx).into_any_element(),
            Said::Good(what) => div()
                .id("said")
                .role(Role::Status)
                .a11y_synthetic_children(|builder| {
                    builder
                        .parent_node()
                        .set_live(gpui::accesskit::Live::Polite);
                })
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .child(t(what, cx))
                .into_any_element(),
        });
        let wrong_text = self.field.read(cx).wrong();
        let typed = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(dip(SMALL))
                    .line_height(dip(17.))
                    .text_color(theme(cx).dim)
                    .child(t(W::AsText, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "path".into())
                    .child(self.field.clone()),
            )
            .children(wrong_text.map(|text| wrong(text, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(fold)
            .when(self.is_svg, |all| all.child(buttons))
            .children(said)
            .when(!self.found.is_empty(), |all| all.child(self.choices(cx)))
            .when(self.is_svg, |all| all.child(typed))
    }

    /// The lines of a picture that has several, to choose one.
    fn choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let count = self.found.len().to_string();
        let all = self.found.iter().enumerate().map(|(i, line)| {
            let is_used = self.seen.as_ref() == Some(&line.value());
            let (color, its) = (theme.text, line.clone());
            let name = say(
                W::LineOf,
                &[("index", &(i + 1).to_string()), ("total", &count)],
                cx,
            );
            button(("line", i), "".into(), theme.card, cx)
                .debug_selector(move || format!("line {i}"))
                .accessibility_label(name)
                .aria_selected(is_used)
                .p(px(4.))
                .when(is_used, |button| {
                    button.border_2().border_color(theme.accent).p(px(3.))
                })
                .child(small(line, color))
                .on_click(cx.listener(move |this, _, _, cx| this.use_line(its.clone(), cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(t(W::WhichLine, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(all.collect::<Vec<_>>()),
            )
    }
}

/// A line in a small picture.
fn small(line: &Line, color: gpui::Hsla) -> impl IntoElement + use<> {
    let value = line.value();
    let leaf = match line.kind {
        Kind::Corner => "corner",
        Kind::Motion => "curve",
    };
    let look = look_of(Leaf::of(leaf), &value);
    let picture = look.map(|look| match line.kind {
        Kind::Corner => picture::corner(look.corner[0].clone(), color, 40.).into_any_element(),
        Kind::Motion => picture::curve(look.open.curve, color, 40.).into_any_element(),
    });
    div().size(dip(40.)).children(picture)
}

impl Render for Drawing {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update(cx);
        let is_disabled = (self.subject.read)(cx).disabled;
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .when(is_disabled, |all| all.opacity(0.45))
                    .child(self.draw_picture(is_disabled, window, cx)),
            )
            .child(self.tools(is_disabled, cx))
            .child(self.svg(is_disabled, cx))
    }
}
