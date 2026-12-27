//! What the menu of the icon says, what each choice does, and how the settings panel is started. Nothing here is shown.
use redrawn_config::language::Language;
use std::path::Path;
use std::process::Command;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result};

/// Every word of the icon and its menu.
pub struct Words {
    settings: &'static str,
    pause: &'static str,
    resume: &'static str,
    quit: &'static str,
    running: &'static str,
    paused: &'static str,
}

const ENGLISH: Words = Words {
    settings: "Settings",
    pause: "Pause",
    resume: "Resume",
    quit: "Quit",
    running: "redrawn",
    paused: "redrawn (paused)",
};

/// As used in Taiwan.
const CHINESE: Words = Words {
    settings: "設定",
    pause: "暫停",
    resume: "繼續",
    quit: "結束",
    running: "redrawn",
    paused: "redrawn（已暫停）",
};

impl Words {
    /// `windows` is the name of the language of Windows.
    pub fn of(chosen: Language, windows: &str) -> &'static Words {
        match chosen.is_chinese(windows) {
            true => &CHINESE,
            false => &ENGLISH,
        }
    }

    pub fn tooltip(&self, on: bool) -> &'static str {
        if on { self.running } else { self.paused }
    }
}

/// An entry of the menu, by the number that Windows gives back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Settings = 1,
    Turn,
    Quit,
}

/// What the main loop has to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chosen {
    On(bool),
    Quit,
}

#[derive(Debug, PartialEq)]
pub enum Choice {
    /// Which the thread of the icon does itself.
    Open,
    Tell(Chosen),
}

impl Item {
    pub fn of(number: i32) -> Option<Self> {
        let all = [Item::Settings, Item::Turn, Item::Quit];
        all.into_iter().find(|&item| item as i32 == number)
    }

    /// `on` is what the menu showed: a hot key in the meantime must not turn "Pause" into the opposite.
    pub fn choice(self, on: bool) -> Choice {
        match self {
            Item::Settings => Choice::Open,
            Item::Turn => Choice::Tell(Chosen::On(!on)),
            Item::Quit => Choice::Tell(Chosen::Quit),
        }
    }
}

/// The caller destroys it.
pub fn build(words: &Words, on: bool, has_panel: bool) -> Result<HMENU> {
    let menu = unsafe { CreatePopupMenu() }?;
    let add = |flags, item: Item, text: &str| unsafe {
        AppendMenuW(menu, flags, item as usize, &HSTRING::from(text))
    };
    let settings = match has_panel {
        true => MF_STRING,
        false => MF_STRING | MF_GRAYED,
    };
    add(settings, Item::Settings, words.settings)?;
    let turn = if on { words.pause } else { words.resume };
    add(MF_STRING, Item::Turn, turn)?;
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) }?;
    add(MF_STRING, Item::Quit, words.quit)?;
    unsafe { SetMenuDefaultItem(menu, Item::Settings as u32, 0) }?;
    Ok(menu)
}

/// Starts the panel, which is told of the pipe and the settings that redrawn was started with.
pub fn panel(program: &Path, pipe: Option<&str>, config: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    if let Some(name) = pipe {
        command.args(["--pipe", name]);
    }
    if let Some(file) = config {
        // It is not to depend on where either of them runs.
        let file = std::path::absolute(file).unwrap_or_else(|_| file.into());
        command.arg("--settings").arg(file);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn a_choice_does_what_the_menu_said() {
        assert_eq!(Item::Settings.choice(true), Choice::Open);
        assert_eq!(Item::Turn.choice(true), Choice::Tell(Chosen::On(false)));
        assert_eq!(Item::Turn.choice(false), Choice::Tell(Chosen::On(true)));
        assert_eq!(Item::Quit.choice(false), Choice::Tell(Chosen::Quit));
        for item in [Item::Settings, Item::Turn, Item::Quit] {
            assert_eq!(Item::of(item as i32), Some(item));
        }
        // Nothing was chosen.
        assert_eq!(Item::of(0), None);
    }

    #[test]
    fn the_words_are_those_of_the_chosen_language() {
        let settings = |chosen, windows| Words::of(chosen, windows).settings;
        assert_eq!(settings(Language::System, "zh-TW"), "設定");
        assert_eq!(settings(Language::System, "en-US"), "Settings");
        assert_eq!(settings(Language::English, "zh-TW"), "Settings");
        assert_eq!(settings(Language::TraditionalChinese, "en-US"), "設定");
        assert_eq!(CHINESE.tooltip(true), "redrawn");
        assert_eq!(ENGLISH.tooltip(false), "redrawn (paused)");
    }

    /// The menu is made and read back, but never shown.
    #[test]
    fn the_menu_says_what_can_be_done() {
        for (on, has_panel, turn) in [(true, true, "暫停"), (false, false, "繼續")] {
            let menu = build(&CHINESE, on, has_panel).unwrap();
            let text = |at| {
                let mut text = [0; 64];
                let length = unsafe { GetMenuStringW(menu, at, Some(&mut text), MF_BYPOSITION) };
                String::from_utf16_lossy(&text[..length as usize])
            };
            assert_eq!([0, 1, 3].map(text), ["設定", turn, "結束"]);
            let grey = unsafe { GetMenuState(menu, 0, MF_BYPOSITION) } & MF_GRAYED.0 != 0;
            assert_eq!(grey, !has_panel);
            let first = unsafe { GetMenuDefaultItem(menu, 0, GMDI_USEDISABLED) };
            assert_eq!(first, Item::Settings as u32);
            unsafe { DestroyMenu(menu) }.unwrap();
        }
    }

    #[test]
    fn the_panel_hears_of_the_pipe_and_the_settings() {
        let program = Path::new(r"C:\Program Files\redrawn\redrawn-gui.exe");
        let plain = panel(program, None, None);
        assert_eq!(plain.get_program(), program.as_os_str());
        assert_eq!(plain.get_args().count(), 0);
        let file = Path::new(r"C:\My Settings\a.toml");
        let told = panel(program, Some("own"), Some(file));
        let args: Vec<_> = told.get_args().collect();
        let expected = ["--pipe", "own", "--settings", r"C:\My Settings\a.toml"];
        assert_eq!(args, expected.map(OsStr::new));
        // A relative file is one of where redrawn runs.
        let told = panel(program, None, Some(Path::new("a.toml")));
        let file = told.get_args().last().unwrap();
        assert!(Path::new(file).is_absolute(), "{file:?}");
    }
}
