//! What is seen of windows that go from one look to another: for each window, where each setting comes from, where it
//! goes to, since when and how.
use crate::look::{Change, Numbers, SETTINGS};
use crate::settings::Choice;
use std::collections::HashMap;

/// The handle of a window and its thread, for the same handle can come again.
pub type Id = (isize, u32);

#[derive(Default)]
pub struct Turns {
    windows: HashMap<Id, Turn>,
}

struct Turn {
    to: &'static Choice,
    /// Where each setting was when it began to go to where it is on its way to.
    from: Numbers,
    /// Of each one in `SETTINGS`. None for those that are there.
    ways: [Option<Way>; SETTINGS.len()],
    /// As it is in the last step.
    now: Numbers,
}

struct Way {
    begin: f64,
    change: Change,
}

impl Turns {
    /// Finds out what is seen at the time `now`, in seconds, from what each window is to look like. These have to be
    /// all windows that there are: one that was not among them before is as it is to be at once, and so is every one after
    /// another file has been read. True as long as anything is on its way.
    pub fn step(
        &mut self,
        windows: impl IntoIterator<Item = (Id, &'static Choice)>,
        now: f64,
    ) -> bool {
        let mut known = std::mem::take(&mut self.windows);
        let mut goes = false;
        for (id, to) in windows {
            let turn = known.remove(&id).filter(|turn| turn.to.leads_to(to));
            let mut turn = turn.unwrap_or_else(|| Turn::new(to));
            goes |= turn.step(to, now);
            self.windows.insert(id, turn);
        }
        goes
    }

    /// What was found out about a window in the last step.
    pub fn numbers(&self, id: Id) -> Option<&Numbers> {
        self.windows.get(&id).map(|turn| &turn.now)
    }
}

impl Turn {
    /// Of a window that is there already.
    fn new(to: &'static Choice) -> Self {
        Self {
            to,
            from: to.numbers,
            ways: [const { None }; SETTINGS.len()],
            now: to.numbers,
        }
    }

    fn step(&mut self, to: &'static Choice, now: f64) -> bool {
        if !std::ptr::eq(self.to, to) {
            let here = self.at(now);
            for (setting, way) in SETTINGS.iter().zip(&mut self.ways) {
                // One with the same aim as before is not disturbed.
                if !(setting.is_same)(&self.to.numbers, &to.numbers) {
                    (setting.go)(&mut self.from, &here, &here, 0.0);
                    let change = self.to.change(to, setting.name);
                    let goes = !(setting.is_same)(&here, &to.numbers);
                    *way = goes.then_some(Way { begin: now, change });
                }
            }
            self.to = to;
        }
        for way in &mut self.ways {
            way.take_if(|way| way.is_over(now));
        }
        self.now = self.at(now);
        self.ways.iter().any(Option::is_some)
    }

    fn at(&self, now: f64) -> Numbers {
        let to = &self.to.numbers;
        let mut all = *to;
        for (setting, way) in SETTINGS.iter().zip(&self.ways) {
            if let Some(way) = way {
                (setting.go)(&mut all, &self.from, to, way.part(now, setting.in_steps));
            }
        }
        all
    }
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

/// The nearest of as many even steps as there are frames in that time, but not so few that they are seen, nor more
/// pictures than are worth it.
fn stepped(done: f32, time: f32) -> f32 {
    let steps = (time * 60.0).round().clamp(16.0, 64.0);
    // What is left of 1 has to be exactly a step as well, for whoever comes from the other side. No part of a power of
    // two is rounded when it is taken from 1.
    const FINE: f32 = 65536.0;
    ((done * steps).round() / steps * FINE).round() / FINE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::Facts;
    use crate::look::Corner;
    use crate::mixture::Mixture;
    use crate::settings::Settings;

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
    fn both(settings: &Settings) -> [&'static Choice; 2] {
        [true, false].map(|focused| settings.choice(&facts(focused, 12)))
    }

    /// What is seen of a window that begins to go from one to the other at 0, at these times.
    fn film(from: &'static Choice, to: &'static Choice, times: &[f64]) -> Vec<Numbers> {
        let mut turns = Turns::default();
        turns.step([(ID, from)], -1.0);
        turns.step([(ID, to)], 0.0);
        let mut at = |time: &f64| {
            turns.step([(ID, to)], *time);
            *turns.numbers(ID).unwrap()
        };
        times.iter().map(&mut at).collect()
    }

    /// With an even curve.
    const TEXT: &str = "
        [look]
        curve = 'M0,1 L1,0'
        transition.time = 0.5
        [[rule]]
        match.focused = false
        opacity = 0.12
        radius = [3, 13, 13, 13]
        shadow = false
        transition.blur = 2
        blur = 100
        shader = [0, 1, 0.5]
    ";

    #[test]
    fn windows_go_from_one_look_to_another() {
        let [with, without] = both(&Settings::of(TEXT));
        let mut turns = Turns::default();
        // One that is new is there at once.
        assert!(!turns.step([(ID, with)], 7.0));
        assert_eq!(*turns.numbers(ID).unwrap(), with.numbers);
        assert_eq!(turns.numbers((2, 1)), None);
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice)], time);
            (goes, *turns.numbers(ID).unwrap())
        };
        assert_eq!(at(without, 10.0), (true, with.numbers));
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
            ..without.numbers
        };
        assert_eq!((goes, almost), (true, wanted));
        assert_eq!(at(without, 12.0), (false, without.numbers));
        assert_eq!(at(without, 99.0), (false, without.numbers));
    }

    #[test]
    fn a_window_turns_back_from_where_it_is() {
        let [with, without] = both(&Settings::of(TEXT));
        let mut turns = Turns::default();
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice)], time);
            (goes, *turns.numbers(ID).unwrap())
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
        assert_eq!(at(with, 3.25), (false, with.numbers));
        // And back at once, before anything has moved.
        at(without, 4.0);
        assert_eq!(at(with, 4.0), (false, with.numbers));
    }

    #[test]
    fn a_change_does_not_disturb_the_others() {
        let text = "
            [look]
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
        let [day, away, night] = [(true, 1), (false, 1), (false, 22)]
            .map(|(focused, hour)| settings.choice(&facts(focused, hour)));
        let mut turns = Turns::default();
        let mut at = |choice, time| {
            let goes = turns.step([(ID, choice)], time);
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
        let [with, without] = both(&Settings::of(&text));
        let first = film(with, without, &[0.0])[0];
        let wanted = Numbers {
            radius: without.numbers.radius,
            ..with.numbers
        };
        assert_eq!(first, wanted);
        let text = "[look]\ntransition = 'none'";
        let [with, without] = both(&Settings::of(text));
        let mut turns = Turns::default();
        turns.step([(ID, with)], 0.0);
        assert!(!turns.step([(ID, without)], 1.0));
        assert_eq!(*turns.numbers(ID).unwrap(), without.numbers);
    }

    #[test]
    fn a_saved_file_and_other_windows_are_there_at_once() {
        let [with, without] = both(&Settings::of(TEXT));
        let [_, other] = both(&Settings::of(&TEXT.replace("0.12", "0.2")));
        let mut turns = Turns::default();
        turns.step([(ID, with), ((2, 1), with)], 0.0);
        assert!(!turns.step([(ID, other), ((2, 1), with)], 1.0));
        assert_eq!(*turns.numbers(ID).unwrap(), other.numbers);
        // One whose handle another one has got, and one that comes again.
        assert!(!turns.step([(ID, other), ((2, 7), without)], 2.0));
        assert_eq!(turns.numbers((2, 1)), None);
        assert_eq!(*turns.numbers((2, 7)).unwrap(), without.numbers);
        turns.step([(ID, other)], 3.0);
        assert_eq!(turns.windows.len(), 1);
        assert!(!turns.step([(ID, other), ((2, 7), with)], 4.0));
        // To and from what DWM draws.
        let [drawn, plain] = both(&Settings::of(&format!("{TEXT}\nplain = true")));
        turns.step([(ID, drawn)], 5.0);
        assert!(!turns.step([(ID, plain)], 6.0));
        assert!(!turns.step([(ID, drawn)], 7.0));
        assert_eq!(*turns.numbers(ID).unwrap(), drawn.numbers);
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
            ..*now
        }
    }

    #[test]
    fn a_window_that_loses_the_focus_and_one_that_gets_it_share_their_pictures() {
        for (time, steps) in [
            (0.05, 16),
            (0.25, 16),
            (0.3, 18),
            (0.81, 49),
            (1.0, 60),
            (9.0, 64),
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
            let [with, without] = both(&Settings::of(&text));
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
            let [with, without] = both(&Settings::of(&text));
            let times: Vec<f64> = (0..=500).map(|i| i as f64 / 100.0).collect();
            let film = film(with, without, &times);
            let opacity = film.iter().map(|now| now.opacity);
            assert!(opacity.is_sorted_by(|a, b| a >= b), "{curve}");
            assert_eq!((film[0], film[500]), (with.numbers, without.numbers));
        }
    }
}
