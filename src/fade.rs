//! A window that is not active loses some of its colour, and gets it back later. DWM runs the change by itself.
use crate::look::{Look, State};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::Performance::*;
use windows::core::{Interface, Result};

/// How many cubic pieces the curve is made of.
const PIECES: usize = 8;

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
    /// As it is without any change.
    pub fn new(
        dcomp: &IDCompositionDesktopDevice,
        picture: &IDCompositionVisual,
        state: State,
    ) -> Result<Self> {
        let to = colour(state);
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

    /// Starts from the colour that the picture has right now.
    pub fn turn(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        picture: &IDCompositionVisual,
        state: State,
    ) -> Result<()> {
        let to = colour(state);
        if to == self.to {
            return Ok(());
        }
        let now = now()?;
        let from = self.at(now);
        let (long, curve) = (state.look.animation, state.look.curve);
        self.look = state.look;
        (self.from, self.to, self.begin) = (from, to, now);
        if long == 0.0 {
            return unsafe { self.effect(dcomp, picture)?.SetSaturation2(to) };
        }
        unsafe {
            let change = dcomp.CreateAnimation()?;
            change.SetAbsoluteBeginTime(now)?;
            for piece in 0..PIECES {
                let ((t0, y0, slope0), (t1, y1, slope1)) =
                    (knot(curve, piece), knot(curve, piece + 1));
                // The cubic through both ends with the right slope at each.
                let part = t1 - t0;
                let rise = (y1 - y0) / part;
                // Where the curve is upright, it would swing.
                let [slope0, slope1] = [slope0, slope1].map(|slope| slope.min(3.0 * rise));
                let square = (3.0 * rise - 2.0 * slope0 - slope1) / part;
                let cube = (slope0 + slope1 - 2.0 * rise) / (part * part);
                let all = to - from;
                change.AddCubic(
                    (t0 * long) as f64,
                    from + all * y0,
                    all * slope0 / long,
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
            Ok::<_, windows::core::Error>(seconds(fade.begin, now()?) > fade.look.animation + 0.1)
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

    fn at(&self, time: i64) -> f32 {
        self.from + (self.to - self.from) * self.look.done(seconds(self.begin, time))
    }
}

fn colour(state: State) -> f32 {
    if state.active {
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

/// A point of the Bezier curve with these two inner points: how much of the time has passed, how much of the change is done, and how steep it is there.
fn curve([x1, y1, x2, y2]: [f32; 4], s: f32) -> (f32, f32, f32) {
    let r = 1.0 - s;
    let at = |a: f32, b: f32| 3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s;
    let slope = |a: f32, b: f32| 3.0 * r * r * a + 6.0 * r * s * (b - a) + 3.0 * s * s * (1.0 - b);
    (at(x1, x2), at(y1, y2), slope(y1, y2) / slope(x1, x2))
}

fn knot(points: [f32; 4], piece: usize) -> (f32, f32, f32) {
    curve(points, piece as f32 / PIECES as f32)
}

/// How much of the change is done after this part of the time.
pub fn eased(points: [f32; 4], t: f32) -> f32 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if curve(points, middle).0 < t {
            low = middle
        } else {
            high = middle
        }
    }
    curve(points, low).1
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
    fn follows_the_curve() {
        let eased = |t: f32| LOOK.done(t * LOOK.animation);
        // Points of cubic-bezier(0.17, 0, 0.11, 1), calculated elsewhere.
        for (t, y) in [
            (0.1, 0.1481),
            (0.2, 0.4318),
            (0.3, 0.6287),
            (0.5, 0.8497),
            (0.8, 0.981),
        ] {
            assert!(
                (eased(t) - y).abs() < 0.002,
                "{t}: {} instead of {y}",
                eased(t)
            );
        }
        assert_eq!((eased(0.0), eased(1.0), eased(7.0)), (0.0, 1.0, 1.0));
    }

    #[test]
    fn has_an_effect_only_as_long_as_it_needs_one() {
        let (dcomp, picture) = visual();
        let mut fade = Fade::new(&dcomp, &picture, state(true)).unwrap();
        assert!(fade.effect.is_none());
        fade.turn(&dcomp, &picture, state(false)).unwrap();
        assert!(fade.effect.is_some());
        std::thread::sleep(Duration::from_millis(400));
        assert!(!fade.settle(&picture).unwrap());
        fade.turn(&dcomp, &picture, state(true)).unwrap();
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
        let mut fade = Fade::new(&dcomp, &picture, state(true)).unwrap();
        fade.turn(&dcomp, &picture, state(false)).unwrap();
        std::thread::sleep(Duration::from_millis(40));
        let before = fade.at(now().unwrap());
        fade.turn(&dcomp, &picture, state(true)).unwrap();
        let after = fade.at(now().unwrap());
        assert!(before < 0.95 && before > 0.5, "{before}");
        assert!((before - after).abs() < 0.02, "from {before} to {after}");
    }
}
