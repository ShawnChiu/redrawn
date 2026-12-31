//! When a monitor shows what is drawn. DWM keeps to the time of only one of them, the fastest as far as anybody has seen.
//! Any other one shows the newest frame that is ready whenever it refreshes. What moves evenly from frame to frame does not
//! do so there, unless it is drawn for the time of that refresh.
use std::cell::Cell;
use std::sync::LazyLock;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::System::Performance::*;

/// How long DWM needs, in seconds, from the start of a frame until a monitor can show it. Measured: up to 3.4 ms.
const READY: f64 = 0.002;
/// Two rates are the same if they differ by less than this part.
const SAME: f64 = 0.02;

/// When redrawn began.
pub static START: LazyLock<f64> = LazyLock::new(now);

/// The present, in seconds, on the clock that DWM goes by.
pub fn now() -> f64 {
    let mut now = 0;
    // Never fails.
    let _ = unsafe { QueryPerformanceCounter(&mut now) };
    seconds(now as u64)
}

pub fn seconds(ticks: u64) -> f64 {
    static A_SECOND: LazyLock<f64> = LazyLock::new(|| {
        let mut ticks = 1;
        // Never fails.
        let _ = unsafe { QueryPerformanceFrequency(&mut ticks) };
        ticks as f64
    });
    ticks as f64 / *A_SECOND
}

/// For files that go by the time. The same for all of them, or the two halves of a window on two monitors would not fit. It
/// begins again after each hour: after three days, a number of this kind could only tell every second frame from the last.
pub fn since_start(time: f64) -> f32 {
    ((time - *START) % 3600.0) as f32
}

/// Of one monitor.
#[derive(Clone)]
pub struct Refresh {
    name: [u16; 32],
    /// How DWM calls it, once that is known.
    source: Cell<Option<Source>>,
}

type Source = (LUID, u32);

impl Refresh {
    /// Of the one with this name.
    pub fn of(name: [u16; 32]) -> Self {
        let source = Cell::default();
        Self { name, source }
    }

    /// When it shows a frame that the monitor that DWM keeps to shows at the time `next`. That is told how long DWM has for each
    /// frame. None if it is the only monitor, or nothing is known.
    pub fn shows(&self, next: impl Fn(f64) -> f64) -> Option<f64> {
        let source = self.source.get().or_else(|| find(&self.name));
        self.source.set(source);
        let mut frame = COMPOSITION_FRAME_STATS::default();
        let mut targets = [COMPOSITION_TARGET_ID::default(); 16];
        let mut count = 0;
        let is_own = |target: &&COMPOSITION_TARGET_ID| {
            source == Some((target.displayAdapterLuid, target.vidPnSourceId))
        };
        let own = unsafe {
            let id = DCompositionGetFrameId(COMPOSITION_FRAME_ID_COMPLETED).ok()?;
            let (max, to) = (targets.len() as u32, targets.as_mut_ptr());
            DCompositionGetStatistics(id, &mut frame, max, Some(to), Some(&mut count)).ok()?;
            if count < 2 {
                return None;
            }
            let Some(own) = targets.iter().take(count as usize).find(is_own) else {
                self.source.set(None); // It may be called otherwise by now.
                return None;
            };
            DCompositionGetTargetStatistics(id, own).ok()?
        };
        let period = seconds(frame.framePeriod);
        let last = (own.presentedStats.time, own.vblankDuration);
        shown(next(period), period, (seconds(last.0), seconds(last.1)))
    }
}

/// How DWM calls the monitor with this name.
fn find(name: &[u16; 32]) -> Option<Source> {
    let (mut paths, mut modes) = (vec![], vec![]);
    let (mut path_count, mut mode_count) = (0, 0);
    unsafe {
        let which = QDC_ONLY_ACTIVE_PATHS;
        let sizes = GetDisplayConfigBufferSizes(which, &mut path_count, &mut mode_count);
        sizes.ok().ok()?;
        paths.resize(path_count as usize, DISPLAYCONFIG_PATH_INFO::default());
        modes.resize(mode_count as usize, DISPLAYCONFIG_MODE_INFO::default());
        let (to, modes) = (paths.as_mut_ptr(), modes.as_mut_ptr());
        let read = QueryDisplayConfig(which, &mut path_count, to, &mut mode_count, modes, None);
        read.ok().ok()?;
    }
    paths.truncate(path_count as usize);
    let mut sources = paths
        .iter()
        .map(|path| (path.sourceInfo.adapterId, path.sourceInfo.id));
    sources.find(|&(adapter, id)| {
        let mut asked = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: adapter,
                id,
            },
            ..Default::default()
        };
        let error = unsafe { DisplayConfigGetDeviceInfo(&mut asked.header) };
        error == ERROR_SUCCESS.0 as i32 && asked.viewGdiDeviceName == *name
    })
}

/// See `Refresh::shows`. DWM has a frame every `period`. The monitor has refreshed at the time `last`, and does so again after
/// each `every`.
fn shown(next: f64, period: f64, (last, every): (f64, f64)) -> Option<f64> {
    if last <= 0.0 || every <= 0.0 || period <= 0.0 {
        return None;
    }
    if (every - period).abs() < SAME * period {
        return Some(next); // Or it would jump between two refreshes that are as near.
    }
    // DWM begins one frame before.
    let ready = next - period + READY;
    Some(last + ((ready - last) / every).ceil() * every)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitor_of_any_rate_shows_what_was_drawn_for_that_time() {
        for (rate, other) in [(85.0, 60.0), (144.0, 60.0), (60.0, 24.0), (60.0, 50.0)] {
            let (period, every) = (1.0 / rate, 1.0 / other);
            let last = 99.0 + 0.3 * every;
            // When each frame is ready, and for which time it was drawn.
            let frames = (0..200).map(|i| 100.0 + i as f64 * period);
            let frames = frames.map(|next| {
                let drawn_for = shown(next, period, (last, every)).unwrap();
                (next - period + READY, drawn_for)
            });
            let frames: Vec<_> = frames.collect();
            let refreshes = (0..200).map(|i| last + i as f64 * every);
            for at in refreshes.filter(|at| (100.1..101.0).contains(at)) {
                let (_, drawn_for) = frames.iter().rfind(|(ready, _)| *ready <= at).unwrap();
                assert!((drawn_for - at).abs() < 1e-6, "{rate} and {other}: {at}");
            }
        }
    }

    #[test]
    fn files_are_told_every_frame_apart_after_a_month() {
        let begin = *START + 30.0 * 24.0 * 3600.0 + 1800.0;
        for rate in [60.0, 85.0, 240.0] {
            let times = (0..1000).map(|i| since_start(begin + i as f64 / rate));
            let times: Vec<_> = times.collect();
            for pair in times.windows(2) {
                let step = (pair[1] - pair[0]) as f64;
                assert!((step - 1.0 / rate).abs() < 0.0003, "{rate}: {step}");
            }
        }
    }

    #[test]
    fn a_monitor_as_fast_as_dwm_has_every_frame() {
        for last in [99.0, 99.005, 99.01] {
            for next in [100.0, 100.01, 100.02] {
                assert_eq!(shown(next, 0.01, (last, 0.0101)), Some(next));
            }
        }
    }

    #[test]
    fn nothing_is_said_of_a_monitor_that_dwm_does_not_know() {
        assert_eq!(shown(5.0, 0.01, (0.0, 0.016)), None);
        assert_eq!(shown(5.0, 0.01, (4.9, 0.0)), None);
        assert_eq!(shown(5.0, 0.0, (4.9, 0.016)), None);
    }
}
