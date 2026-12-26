//! A window that is not active has another border and another shadow. DWM runs the change by itself.
use crate::look::{Look, State};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::Performance::*;
use windows::core::Result;

/// How many straight lines a change is made of.
const LINES: usize = 64;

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
