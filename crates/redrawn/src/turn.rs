//! What is seen of windows that go from one look to another: for each window, where each setting comes from, where it
//! goes to, since when and how.
use crate::files::{Change as Begun, known, seed};
use crate::look::{Change, Numbers, SETTINGS};
use crate::settings::Choice;
use redrawn_config::mixture::Mixture;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// The handle of a window and its thread, for the same handle can come again.
pub type Id = (isize, u32);

#[derive(Default)]
pub struct Turns {
    windows: HashMap<Id, Turn>,
}

/// What files are to make of the picture of a window right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// It goes through each of them that there is, and what is seen is mixed from both: so much of the second.
    pub files: [Option<&'static Path>; 2],
    pub part: f32,
    /// From 0 to 1, for it goes slowly from one to the other.
    pub active: f32,
    /// Draws the change instead.
    pub own: Option<Own>,
}

/// A file that draws how a window goes from one look to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    pub file: &'static Path,
    pub progress: f32,
    /// Another one for each change.
    pub seed: f32,
    /// What the picture went through before, and what became of its colours after that.
    pub old: (Option<&'static Path>, Mixture),
    /// What becomes of them now, after the second one of `files`.
    pub colours: Mixture,
}

/// What a picture goes through, and so what waits for the first one that has.
const CONTENTS: [&str; 2] = ["saturation", "shader"];

struct Turn {
    to: Arc<Choice>,
    /// Where each setting was when it began to go to where it is on its way to.
    from: Numbers,
    /// The file that gives way to that of `to`, and how much of that was seen already when it began to.
    file: Option<&'static Path>,
    seen: f32,
    /// Of each one in `SETTINGS`. None for those that are there.
    ways: [Option<Way>; SETTINGS.len()],
    /// Where `redrawn_active` comes from and where it goes to.
    active: [f32; 2],
    activates: Option<Way>,
    drawing: Option<Drawing>,
    /// As it is in the last step, when that was, and whether nothing could be seen of its files yet.
    now: Numbers,
    last: f64,
    waits: bool,
}

/// A change that a file draws.
struct Drawing {
    file: &'static Path,
    seed: Rc<f32>,
    /// The file of the look that it begins with, and its numbers.
    old: (Option<&'static Path>, Numbers),
    way: Way,
}

struct Way {
    begin: f64,
    change: Change,
}

impl Turns {
    /// Finds out what is seen at the time `seen`, in seconds, from what each window is to look like and whether it is
    /// active. For `now`, see `Moment`. These have to be all windows that there are: one that was not among them before is
    /// as it is to be at once, and so is every one after another file has been read. True as long as anything is on its way.
    pub fn step<'a>(
        &mut self,
        windows: impl IntoIterator<Item = (Id, &'a Arc<Choice>, bool)>,
        now: f64,
        seen: f64,
    ) -> bool {
        let mut known = std::mem::take(&mut self.windows);
        let mut goes = false;
        for (id, to, active) in windows {
            let turn = known.remove(&id).filter(|turn| turn.to.leads_to(to));
            let mut turn = turn.unwrap_or_else(|| Turn::new(to, active));
            goes |= turn.step((id, now.to_bits()), to, active, seen);
            self.windows.insert(id, turn);
        }
        goes
    }

    /// What was found out about a window in the last step.
    pub fn numbers(&self, id: Id) -> Option<&Numbers> {
        self.windows.get(&id).map(|turn| &turn.now)
    }

    /// `colours` tells what becomes of those of the window with some numbers.
    pub fn recipe(&self, id: Id, colours: impl Fn(&Numbers) -> Mixture) -> Recipe {
        let turn = self.windows.get(&id);
        turn.map_or(Recipe::NONE, |turn| turn.recipe(turn.last, colours))
    }

    /// There is no picture yet that has gone through the files that a window needs since the last step. What became of its
    /// picture before stays until then.
    pub fn hold(&mut self, id: Id) {
        if let Some(turn) = self.windows.get_mut(&id) {
            turn.waits = true;
        }
    }
}

impl Recipe {
    /// Leaves the picture as it is.
    pub const NONE: Self = Self {
        files: [None; 2],
        part: 1.0,
        active: 0.0,
        own: None,
    };
}

impl Turn {
    /// Of a window that is there already.
    fn new(to: &Arc<Choice>, active: bool) -> Self {
        Self {
            from: to.numbers.clone(),
            file: None,
            seen: 1.0,
            ways: [const { None }; SETTINGS.len()],
            active: [active as u8 as f32; 2],
            activates: None,
            drawing: None,
            now: to.numbers.clone(),
            last: 0.0,
            waits: false,
            to: to.clone(),
        }
    }

    fn step(&mut self, change: Begun, to: &Arc<Choice>, active: bool, now: f64) -> bool {
        if std::mem::take(&mut self.waits) {
            self.begin_again(now);
        }
        self.last = now;
        let active = active as u8 as f32;
        if self.active[1] != active {
            self.active = [self.active(now), active];
            let change = self.to.change(to, "shader");
            self.activates = Some(Way { begin: now, change });
        }
        if !Arc::ptr_eq(&self.to, to) {
            self.go(change, to, now);
        }
        for way in self.ways.iter_mut().chain([&mut self.activates]) {
            way.take_if(|way| way.is_over(now));
        }
        self.drawing.take_if(|drawing| drawing.way.is_over(now));
        self.now = self.at(now);
        let ways = self.ways.iter().any(Option::is_some);
        ways || self.activates.is_some() || self.drawing.is_some()
    }

    /// Takes the way from here to another look.
    fn go(&mut self, begun: Begun, to: &Arc<Choice>, now: f64) {
        let here = self.at(now);
        let (part, before, file) = (self.part(now), file_of(&self.to), file_of(to));
        let most = if part < 0.5 { self.file } else { before };
        let own = self.to.own(to);
        let own = own.map(|(file, change)| (known(file), change));
        for (setting, way) in SETTINGS.iter().zip(&mut self.ways) {
            // One with the same aim as before is not disturbed.
            if !self.to.differs(to, setting) {
                continue;
            }
            (setting.go)(&mut self.from, &here, &here, 0.0);
            let mut goes = !(setting.is_same)(&here, &to.numbers);
            if setting.name == "shader" {
                (self.file, self.seen) = match file {
                    _ if file == before => (self.file, part),
                    _ if file == self.file => (before, 1.0 - part),
                    _ => (most, 0.0),
                };
                goes |= self.file != file && self.seen < 1.0;
            }
            // What a file draws takes as long as that.
            let change = match &own {
                Some((_, change)) if CONTENTS.contains(&setting.name) => change.clone(),
                _ => self.to.change(to, setting.name),
            };
            *way = goes.then_some(Way { begin: now, change });
        }
        if let Some((file, change)) = own {
            self.drawing = Some(Drawing {
                file,
                seed: seed(begun),
                old: (most, here),
                way: Way { begin: now, change },
            });
        }
        self.to = to.clone();
    }

    /// Whatever goes with files and began with the last step begins only now.
    fn begin_again(&mut self, now: f64) {
        let ways = SETTINGS.iter().zip(&mut self.ways);
        let ways = ways.filter(|(setting, _)| CONTENTS.contains(&setting.name));
        let ways = ways.filter_map(|(_, way)| way.as_mut());
        let drawing = self.drawing.as_mut().map(|drawing| &mut drawing.way);
        for way in ways.chain(self.activates.as_mut()).chain(drawing) {
            if way.begin == self.last {
                way.begin = now;
            }
        }
    }

    fn active(&self, now: f64) -> f32 {
        let [from, to] = self.active;
        let part = self.activates.as_ref().map_or(1.0, |w| w.part(now, false));
        from + (to - from) * part
    }

    /// How much is seen of what the file of `to` does.
    fn part(&self, now: f64) -> f32 {
        let mut ways = SETTINGS.iter().zip(&self.ways);
        let way = ways.find_map(|(s, way)| way.as_ref().filter(|_| s.name == "shader"));
        way.map_or(1.0, |way| {
            self.seen + (1.0 - self.seen) * way.part(now, false)
        })
    }

    fn recipe(&self, now: f64, colours: impl Fn(&Numbers) -> Mixture) -> Recipe {
        let (part, file) = (self.part(now), file_of(&self.to));
        let is_there = part == 1.0 || self.file == file;
        Recipe {
            files: [self.file.filter(|_| !is_there), file],
            part: if is_there { 1.0 } else { part },
            active: self.active(now),
            own: self.drawing.as_ref().map(|drawing| Own {
                file: drawing.file,
                progress: drawing.way.part(now, false),
                seed: *drawing.seed,
                old: (drawing.old.0, colours(&drawing.old.1)),
                colours: colours(&self.to.numbers),
            }),
        }
    }

    fn at(&self, now: f64) -> Numbers {
        let to = &self.to.numbers;
        let mut all = to.clone();
        for (setting, way) in SETTINGS.iter().zip(&self.ways) {
            if let Some(way) = way {
                (setting.go)(&mut all, &self.from, to, way.part(now, setting.in_steps));
            }
        }
        all
    }
}

/// The one that the picture of a window goes through.
fn file_of(choice: &Choice) -> Option<&'static Path> {
    choice.file().map(known)
}

impl Way {
    fn is_over(&self, now: f64) -> bool {
        (now - self.begin) as f32 >= self.change.time()
    }

    /// How much of it is done.
    fn part(&self, now: f64, in_steps: bool) -> f32 {
        let done = self.change.faded((now - self.begin) as f32);
        match in_steps {
            true => stepped(done, self.change.time()),
            false => done,
        }
    }
}

/// The nearest of so many even steps that none of them is seen, even at the end of the way, where it is slow. By them,
/// windows that go the same way or back share their pictures, and nothing is drawn for what nobody could see.
fn stepped(done: f32, time: f32) -> f32 {
    let steps = (time * 144.0).round().clamp(64.0, 256.0);
    // What is left of 1 has to be exactly a step as well, for whoever comes from the other side. No part of a power of
    // two is rounded when it is taken from 1.
    const FINE: f32 = 65536.0;
    ((done * steps).round() / steps * FINE).round() / FINE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Corner;
    use crate::settings::Settings;
    use redrawn_config::condition::Facts;
    use redrawn_config::mixture::Mixture;

    const ID: Id = (1, 1);

    fn facts(focused: bool, hour: u32) -> Facts {
        Facts {
            focused,
            hour,
            dark: true,
            ..Facts::default()
        }
    }

    /// With the focus, and without it.
    fn both(settings: &Settings) -> [Arc<Choice>; 2] {
        [true, false].map(|focused| settings.choice(&facts(focused, 12)))
    }

    /// What is seen of a window that begins to go from one to the other at 0, at these times.
    fn film(from: &Arc<Choice>, to: &Arc<Choice>, times: &[f64]) -> Vec<Numbers> {
        let mut turns = Turns::default();
        turns.step([(ID, from, true)], -1.0, -1.0);
        turns.step([(ID, to, true)], 0.0, 0.0);
        let mut at = |time: &f64| {
            turns.step([(ID, to, true)], *time, *time);
            turns.numbers(ID).unwrap().clone()
        };
        times.iter().map(&mut at).collect()
    }

    /// With an even curve.
    const TEXT: &str = "
        [look]
        opacity = 0.92
        radius = 13
        curve = 'M0,1 L1,0'
        transition.time = 0.5
        [[rule]]
        match.focused = false
        opacity = 0.12
        saturation = 0.5
        radius = [3, 13, 13, 13]
        shadow = false
        transition.blur = 2
        blur = 100
        shader = [0, 1, 0.5]
    ";

    #[test]
    fn windows_go_from_one_look_to_another() {
        let [with, without] = &both(&Settings::of(TEXT));
        let mut turns = Turns::default();
        // One that is new is there at once.
        assert!(!turns.step([(ID, with, true)], 7.0, 7.0));
        assert_eq!(*turns.numbers(ID).unwrap(), with.numbers);
        assert_eq!(turns.numbers((2, 1)), None);
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice, true)], time, time);
            (goes, turns.numbers(ID).unwrap().clone())
        };
        assert_eq!(at(without, 10.0), (true, with.numbers.clone()));
        let (goes, half) = at(without, 10.25);
        assert!(goes && (half.opacity - 0.52).abs() < 1e-6);
        assert_eq!(half.radius, [8.0, 13.0, 13.0, 13.0]);
        assert_eq!((half.shadow, half.saturation), (0.5, 0.75));
        assert_eq!(half.shader.of([1.0; 3]), [0.5, 1.0, 0.75]);
        // Each takes its own time.
        assert_eq!(half.blur, 30.0);
        let (goes, almost) = at(without, 11.0);
        let wanted = Numbers {
            blur: 60.0,
            ..without.numbers.clone()
        };
        assert_eq!((goes, almost), (true, wanted));
        assert_eq!(at(without, 12.0), (false, without.numbers.clone()));
        assert_eq!(at(without, 99.0), (false, without.numbers.clone()));
    }

    #[test]
    fn a_window_turns_back_from_where_it_is() {
        let [with, without] = &both(&Settings::of(TEXT));
        let mut turns = Turns::default();
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice, true)], time, time);
            (goes, turns.numbers(ID).unwrap().clone())
        };
        at(with, 0.0);
        at(without, 1.0);
        // Also if nothing was drawn for a while.
        let (_, there) = at(with, 1.25);
        assert_eq!((there.saturation, there.radius[0]), (0.75, 8.0));
        // In the whole time.
        let (_, half) = at(with, 1.5);
        assert_eq!((half.saturation, half.radius[0]), (0.875, 10.5));
        let (goes, all) = at(with, 1.75);
        assert_eq!((goes, all.saturation), (true, 1.0));
        assert_eq!(at(with, 3.25), (false, with.numbers.clone()));
        // And back at once, before anything has moved.
        at(without, 4.0);
        assert_eq!(at(with, 4.0), (false, with.numbers.clone()));
    }

    #[test]
    fn a_change_does_not_disturb_the_others() {
        let text = "
            [look]
            opacity = 0.92
            curve = 'linear'
            [[rule]]
            match.focused = false
            opacity = 0.12
            transition.time = 1
            [[rule]]
            match = 'hour >= 21'
            border = 9
            transition.time = 0.5
        ";
        let settings = Settings::of(text);
        let [day, away, night] = &[(true, 1), (false, 1), (false, 22)]
            .map(|(focused, hour)| settings.choice(&facts(focused, hour)));
        let mut turns = Turns::default();
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice, true)], time, time);
            let now = turns.numbers(ID).unwrap();
            (goes, (now.opacity * 100.0).round(), now.border)
        };
        at(day, 0.0);
        at(away, 1.0);
        assert_eq!(at(away, 1.5), (true, 52.0, 1.0));
        assert_eq!(at(night, 1.5), (true, 52.0, 1.0));
        assert_eq!(at(night, 1.75), (true, 32.0, 5.0));
        assert_eq!(at(night, 2.0), (false, 12.0, 9.0));
        // While the first is on its way back, so is the second, each as its own rule says.
        at(day, 3.0);
        assert_eq!(at(day, 3.25), (true, 32.0, 5.0));
        assert_eq!(at(day, 3.5), (true, 52.0, 1.0));
        assert_eq!(at(day, 4.0), (false, 92.0, 1.0));
    }

    #[test]
    fn what_takes_no_time_is_there_at_once() {
        let text = TEXT.replace(
            "transition.time = 0.5",
            "transition = { time = 0.5, radius = 0 }",
        );
        let [with, without] = &both(&Settings::of(&text));
        let first = film(with, without, &[0.0]).remove(0);
        let wanted = Numbers {
            radius: without.numbers.radius,
            ..with.numbers.clone()
        };
        assert_eq!(first, wanted);
        let text = "[look]\ntransition = 'none'";
        let [with, without] = &both(&Settings::of(text));
        let mut turns = Turns::default();
        turns.step([(ID, with, true)], 0.0, 0.0);
        assert!(!turns.step([(ID, without, true)], 1.0, 1.0));
        assert_eq!(*turns.numbers(ID).unwrap(), without.numbers);
    }

    #[test]
    fn a_saved_file_and_other_windows_are_there_at_once() {
        let [with, without] = &both(&Settings::of(TEXT));
        let [_, other] = &both(&Settings::of(&TEXT.replace("0.12", "0.2")));
        let mut turns = Turns::default();
        turns.step([(ID, with, true), ((2, 1), with, true)], 0.0, 0.0);
        assert!(!turns.step([(ID, other, true), ((2, 1), with, true)], 1.0, 1.0));
        assert_eq!(*turns.numbers(ID).unwrap(), other.numbers);
        // One whose handle another one has got, and one that comes again.
        assert!(!turns.step([(ID, other, true), ((2, 7), without, true)], 2.0, 2.0));
        assert_eq!(turns.numbers((2, 1)), None);
        assert_eq!(*turns.numbers((2, 7)).unwrap(), without.numbers);
        turns.step([(ID, other, true)], 3.0, 3.0);
        assert_eq!(turns.windows.len(), 1);
        assert!(!turns.step([(ID, other, true), ((2, 7), with, true)], 4.0, 4.0));
        // To and from what DWM draws.
        let [drawn, plain] = &both(&Settings::of(&format!("{TEXT}\nplain = true")));
        turns.step([(ID, drawn, true)], 5.0, 5.0);
        assert!(!turns.step([(ID, plain, true)], 6.0, 6.0));
        assert!(!turns.step([(ID, drawn, true)], 7.0, 7.0));
        assert_eq!(*turns.numbers(ID).unwrap(), drawn.numbers);
    }

    fn path(file: &'static str) -> Option<&'static Path> {
        Some(Path::new(file))
    }

    #[test]
    fn a_file_gives_way_to_another_one() {
        let settings = Settings::of(
            "
            [look]
            curve = 'M0,1 L1,0'
            transition.time = 1
            saturation = 1
            [[rule]]
            match = 'hour == 1'
            shader = 'a.hlsl'
            [[rule]]
            match = 'hour == 2'
            shader = 'b.hlsl'
            [[rule]]
            match = 'hour == 3'
            shader = [0, 0, 0]
        ",
        );
        let [none, a, b, dark] = &[0, 1, 2, 3].map(|hour| settings.choice(&facts(true, hour)));
        let (file_a, file_b) = (path("a.hlsl"), path("b.hlsl"));
        let mut turns = Turns::default();
        let mut now = 0.0;
        let mut after = |time: f64, to| {
            now += time;
            let goes = turns.step([(ID, to, true)], now, now);
            let Recipe { files, part, .. } = turns.recipe(ID, Numbers::colours);
            assert_eq!(goes, part < 1.0);
            (files, part)
        };
        assert_eq!(after(0.0, none), ([None, None], 1.0));
        assert_eq!(after(0.0, a), ([None, file_a], 0.0));
        assert_eq!(after(0.25, a), ([None, file_a], 0.25));
        // Back from where it is, in the whole time.
        assert_eq!(after(0.0, none), ([file_a, None], 0.75));
        assert_eq!(after(0.5, none), ([file_a, None], 0.875));
        // And there again.
        assert_eq!(after(0.0, a), ([None, file_a], 0.125));
        assert_eq!(after(1.0, a), ([None, file_a], 1.0));
        assert_eq!(after(0.0, b), ([file_a, file_b], 0.0));
        // A third one comes after the one that is seen more.
        assert_eq!(after(0.25, none), ([file_a, None], 0.0));
        assert_eq!(after(0.75, b), ([None, file_b], 0.0));
        assert_eq!(after(1.0, b), ([None, file_b], 1.0));
        // Colours that change by themselves are no file.
        assert_eq!(after(0.0, dark), ([file_b, None], 0.0));
        assert_eq!(after(0.5, none), ([file_b, None], 0.5));
        assert_eq!(after(0.5, none), ([file_b, None], 0.75));
        assert_eq!(after(0.5, none), ([None, None], 1.0));
    }

    #[test]
    fn files_begin_when_there_is_something_to_be_seen_of_them() {
        let text = "
            [look]
            curve = 'M0,1 L1,0'
            transition = { style = 'own.hlsl', time = 1 }
            saturation = 1
            shader = 'warm'
            [[rule]]
            match.focused = false
            shader = 'a.hlsl'
            saturation = 0
            opacity = 0
        ";
        let [with, without] = &both(&Settings::of(text));
        let mut turns = Turns::default();
        turns.step([(ID, with, true)], 0.0, 0.0);
        let mut at = |now: f64, waits| {
            assert!(turns.step([(ID, without, false)], now, now));
            if waits {
                turns.hold(ID);
            }
            (
                turns.numbers(ID).unwrap().clone(),
                turns.recipe(ID, Numbers::colours),
            )
        };
        for i in 0..4 {
            let (numbers, recipe) = at(1.0 + i as f64 / 8.0, i < 3);
            assert_eq!(numbers.colours(), with.numbers.colours());
            assert_eq!((recipe.part, recipe.active), (0.0, 1.0));
            assert_eq!(recipe.own.unwrap().progress, 0.0);
            // All others go on meanwhile.
            assert_eq!(numbers.opacity < with.numbers.opacity, i > 0);
        }
        let (numbers, recipe) = at(1.625, false);
        assert_eq!((numbers.saturation, recipe.active), (0.75, 0.75));
        assert_eq!((recipe.files, recipe.part), ([None, path("a.hlsl")], 0.25));
        let own = recipe.own.unwrap();
        assert_eq!((Some(own.file), own.progress), (path("own.hlsl"), 0.25));
        assert_eq!(own.old, (None, with.numbers.colours()));
        assert_eq!(own.colours, without.numbers.colours());
        // One that is on its way is not held.
        let (_, recipe) = at(1.75, true);
        assert_eq!(recipe.own.unwrap().progress, 0.375);
        let (_, recipe) = at(1.875, false);
        assert_eq!(
            recipe.own.unwrap(),
            Own {
                progress: 0.5,
                ..own
            }
        );
        // Back from there, it is another change.
        let goes = turns.step([(ID, with, true)], 2.0, 2.0);
        let back = turns.recipe(ID, Numbers::colours).own.unwrap();
        assert!(goes && back.seed != own.seed && back.progress == 0.0);
        assert_eq!(
            (back.old.0, back.colours),
            (path("a.hlsl"), with.numbers.colours())
        );
        assert!(!turns.step([(ID, with, true)], 3.0, 3.0));
        assert_eq!(turns.recipe(ID, Numbers::colours).own, None);
    }

    #[test]
    fn a_change_has_the_same_seed_on_every_monitor() {
        let text = "
            [look]
            transition = { style = 'own.hlsl', time = 1 }
            [[rule]]
            match.focused = false
            opacity = 0.5
        ";
        let [with, without] = &both(&Settings::of(text));
        // One of them shows each frame a little later than the other.
        let mut monitors = [(Turns::default(), 0.0), (Turns::default(), 0.012)];
        let mut seeds = |to, now| {
            let seeds = monitors.each_mut().map(|(turns, later)| {
                turns.step([(ID, to, true)], now, now + *later);
                let own = turns.recipe(ID, Numbers::colours).own;
                own.map(|own| own.seed)
            });
            assert_eq!(seeds[0], seeds[1]);
            seeds[0]
        };
        assert_eq!(seeds(with, 0.0), None);
        let first = seeds(without, 1.0);
        assert!(first.is_some() && seeds(without, 1.5) == first);
        // Back from there, and once more, each is another change.
        let back = seeds(with, 1.6);
        assert!(back.is_some() && back != first);
        assert_ne!(seeds(without, 1.7), back);
    }

    #[test]
    fn a_change_that_comes_again_before_the_first_is_over_has_another_seed() {
        // Only the way there is drawn by a file, which has not ended when the way back has.
        let text = "
            [look]
            curve = 'linear'
            transition = { style = 'fade', time = 0.1 }
            [[rule]]
            match.focused = false
            opacity = 0.5
            transition = { in = { style = 'own.hlsl', time = 1 }, out = { style = 'fade', time = 0.1 } }
        ";
        let [with, without] = &both(&Settings::of(text));
        let mut monitors = [Turns::default(), Turns::default()];
        let mut own = |to, now| {
            let [one, other] = monitors.each_mut().map(|turns| {
                turns.step([(ID, to, true)], now, now);
                let own = turns.recipe(ID, Numbers::colours).own;
                own.map(|own| (own.seed, own.progress))
            });
            assert_eq!(one, other);
            one
        };
        own(with, 0.0);
        let first = own(without, 1.0).unwrap();
        own(with, 1.3);
        own(with, 1.5);
        let again = own(without, 1.6).unwrap();
        assert_eq!((first.1, again.1), (0.0, 0.0));
        assert_ne!(first.0, again.0);
    }

    /// Those of which pictures are made.
    fn picture(now: &Numbers) -> Numbers {
        Numbers {
            opacity: 0.0,
            xray: 0.0,
            blur: 0.0,
            blur_saturation: 0.0,
            saturation: 0.0,
            shader: Mixture::SAME,
            ..now.clone()
        }
    }

    #[test]
    fn a_window_that_loses_the_focus_and_one_that_gets_it_share_their_pictures() {
        for (time, steps) in [
            (0.05, 64),
            (0.25, 64),
            (0.5, 72),
            (0.81, 117),
            (1.0, 144),
            (9.0, 256),
        ] {
            let text = format!(
                "
                [look]
                transition.time = {time}
                radius = [13, 0, 7.7, 3]
                corner = ['M0,1 C0,0.3 0.3,0 1,0', 'notch', 'square', 3]
                [[rule]]
                match.focused = false
                radius = [1.3, 20, 5, 9]
                corner = ['round', 0.7, 'M0,1 L1,1 1,0', 2.1]
                border = 4.4
                border_color = ['#12345678', '#fedcba98']
                shadow_opacity = 0.1
                opacity = 0.1
            "
            );
            let [with, without] = &both(&Settings::of(&text));
            // Many more than there are frames, so that none of the steps is left out.
            let times: Vec<f64> = (0..=4000).map(|i| time * i as f64 / 4000.0).collect();
            let [loses, gets] = [film(with, without, &times), film(without, with, &times)];
            let pictures = |film: &[Numbers]| {
                let mut all: Vec<_> = film.iter().map(picture).collect();
                all.dedup();
                all
            };
            let (there, mut back) = (pictures(&loses), pictures(&gets));
            back.reverse();
            assert_eq!(there.len(), steps + 1, "{time}");
            assert!(there == back, "{time}");
            assert!(matches!(there[1].corner[0], Corner::Between(_)));
            // The others go with every frame.
            let mut opacity: Vec<f32> = loses.iter().map(|now| now.opacity).collect();
            opacity.dedup();
            assert!(opacity.len() > 1000 && opacity.is_sorted_by(|a, b| a > b));
        }
    }

    #[test]
    fn nothing_goes_beyond_its_end_whatever_the_curve_is() {
        for curve in [
            "'overshoot'",
            "'bounce'",
            "'spring'",
            "{ stiffness = 90, damping = 0.2 }",
        ] {
            let text = TEXT.replace("'M0,1 L1,0'", curve);
            let text = text.replace("transition.time = 0.5", "");
            let [with, without] = &both(&Settings::of(&text));
            let times: Vec<f64> = (0..=500).map(|i| i as f64 / 100.0).collect();
            let film = film(with, without, &times);
            let opacity = film.iter().map(|now| now.opacity);
            assert!(opacity.is_sorted_by(|a, b| a >= b), "{curve}");
            assert_eq!([&film[0], &film[500]], [&with.numbers, &without.numbers]);
        }
    }
}
