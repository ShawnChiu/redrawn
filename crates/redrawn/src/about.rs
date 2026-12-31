//! What somebody who looks into a bug needs to know of the computer, and how redrawn was started. `CONTRIBUTING.md` asks
//! for it, so each start writes it into the log.
use crate::args::Args;
use crate::desktop::{self, Monitor};
use crate::overlay::size;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::{PCWSTR, w};

/// One thing in each line. What cannot be found out is left out.
pub fn start(args: &Args) -> String {
    let mut all = vec![format!("redrawn {} starts", env!("REDRAWN_VERSION"))];
    all.extend(build().map(|build| format!("Windows build {build}")));
    all.extend(cards().iter().map(|card| format!("graphics card: {card}")));
    let monitors = desktop::monitors().unwrap_or_default();
    let monitor = |m: &Monitor| monitor(size(&m.place), dpi(m), rate(m));
    all.extend(monitors.iter().map(monitor));
    all.extend(options(args));
    all.join("\n")
}

/// Those that change what a bug report means. Not the file that `--config` names, which may tell who the user is.
fn options(args: &Args) -> Option<String> {
    let all = [
        (args.documented_only, " --documented-only"),
        (args.config.is_some(), " --config"),
    ];
    let given = all.iter().filter(|(is_given, _)| *is_given);
    let given: String = given.map(|(_, name)| *name).collect();
    (!given.is_empty()).then(|| format!("started with{given}"))
}

fn monitor((width, height): (i32, i32), dpi: Option<u32>, rate: Option<u32>) -> String {
    let scaling = dpi.map(|dpi| format!(", {} %", (dpi * 100 + 48) / 96));
    let rate = rate.map(|rate| format!(", {rate} Hz"));
    let (scaling, rate) = (scaling.unwrap_or_default(), rate.unwrap_or_default());
    format!("monitor: {width}x{height}{scaling}{rate}")
}

fn dpi(monitor: &Monitor) -> Option<u32> {
    let (mut dpi, mut same) = (0, 0);
    unsafe {
        let monitor = MonitorFromRect(&monitor.place, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).ok()?;
    }
    Some(dpi)
}

fn rate(monitor: &Monitor) -> Option<u32> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let name = PCWSTR(monitor.name.as_ptr());
    let is_known = unsafe { EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode) };
    // 0 and 1 stand for whatever the hardware does by itself.
    (is_known.as_bool() && mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency)
}

/// The names of the graphics cards, each once: Windows may list one again for a virtual display.
fn cards() -> Vec<String> {
    let mut names = vec![];
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return names;
    };
    let all = (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok());
    for card in all.filter_map(|card| unsafe { card.GetDesc1() }.ok()) {
        let name = text(&card.Description);
        // Windows always has one that is only software besides the real ones.
        let is_software = card.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        if !is_software && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Of Windows, with its revision, such as 26100.4351.
fn build() -> Option<String> {
    let mut build = [0; 32];
    value(w!("CurrentBuildNumber"), RRF_RT_REG_SZ, &mut build)?;
    let build = build.as_chunks::<2>().0.iter();
    let build: Vec<u16> = build.map(|&pair| u16::from_le_bytes(pair)).collect();
    let build = text(&build);
    let mut revision = [0; 4];
    match value(w!("UBR"), RRF_RT_REG_DWORD, &mut revision) {
        Some(()) => Some(format!("{build}.{}", u32::from_le_bytes(revision))),
        None => Some(build),
    }
}

/// Reads what Windows says of itself under `name`. None if there is no such thing, or more than `to` has room for.
fn value(name: PCWSTR, kind: REG_ROUTINE_FLAGS, to: &mut [u8]) -> Option<()> {
    let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let mut size = to.len() as u32;
    let (to, size) = (Some(to.as_mut_ptr().cast()), Some(&raw mut size));
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, name, kind, None, to, size) }
        .ok()
        .ok()
}

/// Up to the first nul.
fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitor_has_its_size_scaling_and_rate() {
        let all = monitor((2560, 1440), Some(144), Some(120));
        assert_eq!(all, "monitor: 2560x1440, 150 %, 120 Hz");
        for (dpi, percent) in [(96, 100), (120, 125), (168, 175)] {
            let line = format!("monitor: 1920x1080, {percent} %");
            assert_eq!(monitor((1920, 1080), Some(dpi), None), line);
        }
        assert_eq!(monitor((1920, 1080), None, None), "monitor: 1920x1080");
    }

    #[test]
    fn says_how_it_was_started_but_not_where_the_file_is() {
        let of = |documented_only, config: Option<&str>| {
            options(&Args {
                documented_only,
                config: config.map(Into::into),
                ..Args::default()
            })
        };
        assert_eq!(of(false, None), None);
        let both = of(true, Some("a/b.toml")).unwrap();
        assert_eq!(both, "started with --documented-only --config");
        assert_eq!(of(false, Some("b.toml")).unwrap(), "started with --config");
    }
}
