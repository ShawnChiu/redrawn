//! A window that is not active loses some of its colour, and gets it back later. DWM runs the change by itself.
use crate::look::{Look, State};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::Performance::*;
use windows::core::{Interface, Result};

/// The colour of one window's picture, from 0 for grey to 1 for all of it.
pub struct Fade {
    /// None while the picture has all of its colour: an effect costs GPU time even when it does nothing.
    pub effect: Option<IDCompositionSaturationEffect>,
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
            look: state.look,
            from: to,
            to,
            begin: 0,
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
        if to == self.to || keeps && !state.active {
            return Ok(());
        }
        let now = now()?;
        let from = self.at(now);
        let (long, curve) = (state.look.focus.time(), &state.look.focus.curve);
        self.look = state.look;
        (self.from, self.to, self.begin) = (from, to, now);
        if long == 0.0 {
            return unsafe { self.effect(dcomp, picture)?.SetSaturation2(to) };
        }
        unsafe {
            let change = dcomp.CreateAnimation()?;
            change.SetAbsoluteBeginTime(now)?;
            for piece in curve.pieces() {
                let ([done, line, square, cube], all) = (piece.of, to - from);
                change.AddCubic(
                    (piece.begin * long) as f64,
                    from + all * done,
                    all * line / long,
                    all * square / long.powi(2),
                    all * cube / long.powi(3),
                )?;
            }
            change.End(long as f64, to)?;
            self.effect(dcomp, picture)?.SetSaturation(&change)
        }
    }

    /// Takes the effect off once all of the colour is back. True when it did.
    pub fn settle(&mut self, picture: &IDCompositionVisual) -> Result<bool> {
        // A little later, so that DWM has drawn the end of it.
        let over = |fade: &Self| {
            Ok::<_, windows::core::Error>(
                seconds(fade.begin, now()?) > fade.look.focus.time() + 0.1,
            )
        };
        if self.effect.is_none() || self.to < 1.0 || !over(self)? {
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
        now().map_or(self.to, |now| self.at(now))
    }

    fn at(&self, time: i64) -> f32 {
        let done = self.look.focus.faded(seconds(self.begin, time));
        self.from + (self.to - self.from) * done
    }
}

fn colour(state: State, keeps: bool) -> f32 {
    if state.active || keeps {
        1.0
    } else {
        state.look.inactive_saturation
    }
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
        State {
            look: &LOOK,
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
        let before = fade.at(now().unwrap());
        fade.turn(&dcomp, &picture, state(true), false).unwrap();
        let after = fade.at(now().unwrap());
        assert!(before < 0.95 && before > 0.5, "{before}");
        assert!((before - after).abs() < 0.02, "from {before} to {after}");
    }
}
