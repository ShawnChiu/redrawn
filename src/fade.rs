//! A window that is not active loses some of its colour and has another border and another shadow, and gets all of that back
//! later. DWM runs the change by itself.
use crate::look::{Look, State};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::Performance::*;
use windows::core::{Interface, Result};

/// How many straight lines a change is made of.
const LINES: usize = 64;

/// The colour of one window's picture, from 0 for grey to 1 for all of it.
pub struct Fade {
    /// None while the picture has all of its colour: an effect costs GPU time even when it does nothing.
    pub effect: Option<IDCompositionSaturationEffect>,
    colour: Going,
}

/// Two visuals in the same place, the first for a window that is not active, the second for one that is. Each gives way to the
/// other.
pub struct Pair {
    both: [IDCompositionVisual3; 2],
    /// How much there is of the second one.
    active: Option<Going>,
    /// How opaque that is, more or less.
    opaque: f32,
}

/// A number that changes with the focus.
#[derive(Clone)]
struct Going {
    /// Says how it changes.
    look: &'static Look,
    from: f32,
    to: f32,
    /// When the change began, in ticks of the performance counter, by which DWM goes too.
    begin: i64,
}

impl Fade {
    /// As it is without any change. `keeps` tells whether something else shows that it is not active.
    pub fn new(
        dcomp: &IDCompositionDesktopDevice,
        picture: &IDCompositionVisual,
        state: State,
        keeps: bool,
    ) -> Result<Self> {
        let to = colour(state, keeps);
        let mut fade = Self {
            effect: None,
            colour: Going::at_rest(to, state.look),
        };
        if to < 1.0 {
            unsafe { fade.effect(dcomp, picture)?.SetSaturation2(to)? };
        }
        Ok(fade)
    }

    /// Starts from the colour that the picture has right now. If something else is going to show that it is not active, it
    /// stays as it is until then.
    pub fn turn(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        picture: &IDCompositionVisual,
        state: State,
        keeps: bool,
    ) -> Result<()> {
        let to = colour(state, keeps);
        if to == self.colour.to || keeps && !state.active {
            return Ok(());
        }
        self.colour.go(to, state.look)?;
        let change = self.colour.change(dcomp, |colour| colour)?;
        let effect = self.effect(dcomp, picture)?;
        match change {
            Some(change) => unsafe { effect.SetSaturation(&change) },
            None => unsafe { effect.SetSaturation2(to) },
        }
    }

    /// Takes the effect off once all of the colour is back. True when it did.
    pub fn settle(&mut self, picture: &IDCompositionVisual) -> Result<bool> {
        if self.effect.is_none() || self.colour.to < 1.0 || !self.colour.is_over()? {
            return Ok(false);
        }
        unsafe { picture.SetEffect(None::<&IDCompositionEffect>)? };
        self.effect = None;
        Ok(true)
    }

    fn effect(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        picture: &IDCompositionVisual,
    ) -> Result<&IDCompositionSaturationEffect> {
        let effect = match self.effect.take() {
            Some(effect) => effect,
            None => unsafe {
                let new = dcomp
                    .cast::<IDCompositionDevice3>()?
                    .CreateSaturationEffect()?;
                picture.SetEffect(&new)?;
                new
            },
        };
        Ok(self.effect.insert(effect))
    }

    /// How much colour there is right now.
    pub fn now(&self) -> f32 {
        now().map_or(self.colour.to, |now| self.colour.at(now))
    }
}

impl Pair {
    pub fn new(both: [IDCompositionVisual3; 2]) -> Self {
        Self {
            both,
            active: None,
            opaque: 0.0,
        }
    }

    /// From what is seen right now to what a window looks like in this state. `opaque` is how opaque the second one is, more
    /// or less, which has to lie above the first.
    pub fn turn(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        state: State,
        opaque: f32,
    ) -> Result<()> {
        let to = state.active as u8 as f32;
        self.opaque = opaque;
        match &mut self.active {
            Some(active) if active.to == to => return Ok(()),
            Some(active) => active.go(to, state.look)?,
            none => *none = Some(Going::at_rest(to, state.look)),
        }
        self.show(dcomp)
    }

    /// Goes on from what is seen of another one, to the same end as now. True if that takes time.
    pub fn go_on(&mut self, dcomp: &IDCompositionDesktopDevice, other: &Self) -> Result<bool> {
        let (Some(active), Some(before)) = (&mut self.active, &other.active) else {
            return Ok(false);
        };
        let (to, look) = (active.to, active.look);
        *active = before.clone();
        if active.to != to {
            active.go(to, look)?;
        }
        let goes = active.from != active.to && !active.is_over()?;
        if goes {
            self.show(dcomp)?;
        }
        Ok(goes)
    }

    fn show(&self, dcomp: &IDCompositionDesktopDevice) -> Result<()> {
        let Some(active) = &self.active else {
            return Ok(());
        };
        // As the second one covers the first, there has to be more of that. Or what is behind both would shine through.
        let of = |active: f32| {
            let first = (1.0 - active) / (1.0 - active * self.opaque);
            [if active < 1.0 { first } else { 0.0 }, active]
        };
        for (i, visual) in self.both.iter().enumerate() {
            match active.change(dcomp, |active| of(active)[i])? {
                Some(change) => unsafe { visual.SetOpacity(&change)? },
                None => unsafe { visual.SetOpacity2(of(active.to)[i])? },
            }
        }
        Ok(())
    }

    /// Whether each of them can be seen.
    pub fn seen(&self) -> [bool; 2] {
        let Some(active) = &self.active else {
            return [true; 2];
        };
        let changes = !active.is_over().unwrap_or(false);
        [changes || active.to == 0.0, changes || active.to == 1.0]
    }
}

impl Going {
    fn at_rest(at: f32, look: &'static Look) -> Self {
        Self {
            look,
            from: at,
            to: at,
            begin: 0,
        }
    }

    /// Starts from where it is right now.
    fn go(&mut self, to: f32, look: &'static Look) -> Result<()> {
        let now = now()?;
        *self = Self {
            look,
            from: self.at(now),
            to,
            begin: now,
        };
        Ok(())
    }

    /// The same for DWM. None if nothing changes. `of` makes what is to be changed out of the number.
    fn change(
        &self,
        dcomp: &IDCompositionDesktopDevice,
        of: impl Fn(f32) -> f32,
    ) -> Result<Option<IDCompositionAnimation>> {
        let long = self.look.focus.time();
        if long == 0.0 || self.from == self.to {
            return Ok(None);
        }
        let step = long / LINES as f32;
        let at = |i: usize| of(self.after(step * i as f32));
        unsafe {
            let change = dcomp.CreateAnimation()?;
            change.SetAbsoluteBeginTime(self.begin)?;
            for i in 0..LINES {
                let (from, to) = (at(i), at(i + 1));
                change.AddCubic((step * i as f32) as f64, from, (to - from) / step, 0.0, 0.0)?;
            }
            change.End(long as f64, of(self.to))?;
            Ok(Some(change))
        }
    }

    /// A little later, so that DWM has drawn the end of it.
    fn is_over(&self) -> Result<bool> {
        Ok(seconds(self.begin, now()?) > self.look.focus.time() + 0.1)
    }

    fn at(&self, time: i64) -> f32 {
        self.after(seconds(self.begin, time))
    }

    fn after(&self, time: f32) -> f32 {
        self.from + (self.to - self.from) * self.look.focus.faded(time)
    }
}

fn colour(state: State, keeps: bool) -> f32 {
    state.with_focus(state.active || keeps).saturation
}

fn now() -> Result<i64> {
    let mut ticks = 0;
    unsafe { QueryPerformanceCounter(&mut ticks)? };
    Ok(ticks)
}

fn seconds(from: i64, to: i64) -> f32 {
    let mut a_second = 1;
    let _ = unsafe { QueryPerformanceFrequency(&mut a_second) };
    ((to - from) as f64 / a_second as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LOOK;
    use std::time::Duration;
    use windows::Win32::Graphics::DirectComposition::DCompositionCreateDevice3;
    use windows::core::IUnknown;

    fn state(active: bool) -> State {
        let grey = Look {
            saturation: 0.5,
            ..LOOK.clone()
        };
        let mut looks = [Box::leak(grey.into()), &LOOK];
        if active {
            looks.reverse();
        }
        let [look, other] = looks;
        State {
            look,
            other,
            dark: false,
            active,
            dpi: 96,
            line: 1,
        }
    }

    fn visual() -> (IDCompositionDesktopDevice, IDCompositionVisual) {
        unsafe {
            let dcomp: IDCompositionDesktopDevice =
                DCompositionCreateDevice3(None::<&IUnknown>).unwrap();
            let visual = dcomp.CreateVisual().unwrap();
            (dcomp, visual.cast().unwrap())
        }
    }

    #[test]
    fn has_an_effect_only_as_long_as_it_needs_one() {
        let (dcomp, picture) = visual();
        let mut fade = Fade::new(&dcomp, &picture, state(true), false).unwrap();
        assert!(fade.effect.is_none());
        fade.turn(&dcomp, &picture, state(false), false).unwrap();
        assert!(fade.effect.is_some());
        std::thread::sleep(Duration::from_millis(400));
        assert!(!fade.settle(&picture).unwrap());
        fade.turn(&dcomp, &picture, state(true), false).unwrap();
        assert!(!fade.settle(&picture).unwrap());
        assert!(fade.effect.is_some());
        std::thread::sleep(Duration::from_millis(400));
        assert!(fade.settle(&picture).unwrap());
        assert!(fade.effect.is_none());
        assert!(!fade.settle(&picture).unwrap());
    }

    #[test]
    fn turns_back_from_where_it_is() {
        let (dcomp, picture) = visual();
        let mut fade = Fade::new(&dcomp, &picture, state(true), false).unwrap();
        fade.turn(&dcomp, &picture, state(false), false).unwrap();
        std::thread::sleep(Duration::from_millis(40));
        let before = fade.now();
        fade.turn(&dcomp, &picture, state(true), false).unwrap();
        let after = fade.now();
        assert!(before < 0.95 && before > 0.5, "{before}");
        assert!((before - after).abs() < 0.02, "from {before} to {after}");
    }
}
