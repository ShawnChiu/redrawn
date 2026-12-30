//! The icon in the notification area and its menu, on a thread of their own with a hidden window of their own: a menu has
//! a message loop of its own, which would hold up the main one. Only what was chosen goes over to that.
mod menu;

use crate::events::CHANGED;
use crate::{App, Args, settings};
pub use menu::Chosen;
use menu::{Choice, Item, Words};
use redrawn_config::language::Language;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::*;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// What the shell says of the icon.
const WM_ICON: u32 = WM_APP;
/// redrawn was paused or goes on.
const WM_STATE: u32 = WM_APP + 1;
/// The icon was selected with the keyboard. The `windows` crate has no name for it.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// Of the icon, among those of this window.
const ID: u32 = 1;

/// The window that has the icon, for the handler of the console.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The main loop's end of the icon. The icon goes with it.
pub struct Tray {
    window: isize,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// What both threads have.
struct Shared {
    on: AtomicBool,
    chosen: Mutex<Vec<Chosen>>,
}

/// All that the thread of the icon knows.
struct Icon {
    shared: Arc<Shared>,
    /// redrawn-gui.exe beside this program.
    panel: PathBuf,
    pipe: Option<String>,
    config: Option<PathBuf>,
    /// The panel's own settings, which say the language.
    language: Option<PathBuf>,
    /// What Explorer says to all windows when it has made a new notification area.
    taskbar_created: u32,
}

impl Tray {
    /// None if there can be no icon.
    pub fn new(args: &Args) -> Option<Self> {
        let shared = Arc::new(Shared {
            on: AtomicBool::new(true),
            chosen: Mutex::default(),
        });
        let config = args.config.clone().or_else(|| settings::own_file(args));
        let icon = Icon {
            shared: shared.clone(),
            panel: std::env::current_exe()
                .ok()?
                .with_file_name("redrawn-gui.exe"),
            pipe: args.pipe.clone(),
            config: args.config.clone(),
            language: config.map(|file| file.with_file_name("panel.toml")),
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        };
        let (ready, window) = channel();
        let thread = std::thread::spawn(move || {
            if let Err(e) = icon.run(ready) {
                eprintln!("no icon in the notification area: {e}");
            }
        });
        // Nothing comes if there is no window.
        let window = window.recv().ok()?;
        WINDOW.store(window, SeqCst);
        let _ = unsafe { SetConsoleCtrlHandler(Some(console_ends), true) };
        Some(Self {
            window,
            shared,
            thread: Some(thread),
        })
    }

    /// Says whether redrawn is paused.
    pub fn show(&self, on: bool) {
        if self.shared.on.swap(on, SeqCst) != on {
            self.post(WM_STATE);
        }
    }

    fn take(&self) -> Vec<Chosen> {
        std::mem::take(&mut self.shared.chosen.lock().unwrap())
    }

    fn post(&self, message: u32) {
        let window = Some(HWND(self.window as _));
        let _ = unsafe { PostMessageW(window, message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

impl App {
    /// Does what was chosen in the menu, as the pipe and the hot key would.
    pub fn hear_tray(&mut self) {
        for chosen in self.tray.as_ref().map(Tray::take).into_iter().flatten() {
            match chosen {
                Chosen::On(on) => self.switch(|app| app.on = on),
                Chosen::Quit => self.quit(),
            }
        }
    }
}

impl Icon {
    /// Until the window is closed. Says which one it is as soon as it is there.
    fn run(self, ready: Sender<isize>) -> Result<()> {
        let window = window()?;
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, &raw const self as isize) };
        // Nobody waits for Explorer, which may take its time.
        let _ = ready.send(window.0 as isize);
        self.add(window);
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&message) };
        }
        Ok(())
    }

    fn on(&self) -> bool {
        self.shared.on.load(SeqCst)
    }

    /// Read every time, so that a change of the language needs no restart.
    fn words(&self) -> &'static Words {
        self.language
            .as_deref()
            .map(Language::of_file)
            .unwrap_or_default()
            .resolve_system()
            .tray()
    }

    /// The icon with its tooltip, but without its picture.
    fn data(&self, window: HWND) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ID,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_ICON,
            ..Default::default()
        };
        write_tip(&mut data.szTip, self.words().tooltip(self.on()));
        data
    }

    /// Also when there is one already, whose picture is made anew for the size of the screen.
    fn add(&self, window: HWND) {
        let mut data = self.data(window);
        data.uFlags |= NIF_ICON;
        data.hIcon = picture(window).unwrap_or_default();
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            // A busy Explorer may say no although it has added it, so the change is tried as well.
            let is_there = Shell_NotifyIconW(NIM_ADD, &data).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &data).as_bool();
            if is_there {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
            } else {
                // As when redrawn starts before the taskbar. It comes with `taskbar_created` then.
                eprintln!("no icon in the notification area yet");
            }
            // The shell has a copy of its own.
            let _ = DestroyIcon(data.hIcon);
        }
    }

    fn retitle(&self, window: HWND) {
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.data(window)) };
    }

    /// What the shell says: `at` is where the menu belongs.
    fn heard(&self, window: HWND, at: WPARAM, event: LPARAM) {
        match event.0 as u32 & 0xFFFF {
            NIN_SELECT | NIN_KEYSELECT => self.choose(window, Item::Settings, self.on()),
            WM_CONTEXTMENU => {
                // Two numbers with a sign, for screens left of the first one or above it.
                let (x, y) = (at.0 as i16, (at.0 >> 16) as i16);
                if let Some((item, on)) = self.ask(window, x.into(), y.into()) {
                    self.choose(window, item, on);
                }
            }
            _ => {}
        }
    }

    /// Shows the menu until something is chosen or it is dismissed.
    fn ask(&self, window: HWND, x: i32, y: i32) -> Option<(Item, bool)> {
        self.retitle(window);
        let on = self.on();
        let menu = menu::build(self.words(), on, self.panel.is_file()).ok()?;
        unsafe {
            // Otherwise a click elsewhere would not close it.
            let _ = SetForegroundWindow(window);
            let side = match GetSystemMetrics(SM_MENUDROPALIGNMENT) {
                0 => TPM_LEFTALIGN,
                _ => TPM_RIGHTALIGN,
            };
            let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | side;
            let chosen = TrackPopupMenuEx(menu, how.0, x, y, window, None);
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
            Item::of(chosen.0).map(|item| (item, on))
        }
    }

    fn choose(&self, window: HWND, item: Item, on: bool) {
        match item.choice(on) {
            Choice::Open => self.open(window),
            Choice::Tell(chosen) => {
                self.shared.chosen.lock().unwrap().push(chosen);
                CHANGED.set();
            }
        }
    }

    /// Starts the panel and lets it come to the front, which the click on the icon allows.
    fn open(&self, window: HWND) {
        if !self.panel.is_file() {
            return;
        }
        let _ = unsafe { SetForegroundWindow(window) };
        match menu::panel(&self.panel, self.pipe.as_deref(), self.config.as_deref()).spawn() {
            Ok(child) => {
                let _ = unsafe { AllowSetForegroundWindow(child.id()) };
            }
            Err(e) => eprintln!("the settings cannot be opened: {e}"),
        }
    }
}

/// A window that is never shown. It is a top-level one, for no other hears that the taskbar is new.
fn window() -> Result<HWND> {
    let class = w!("RedrawnTray");
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let new = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&new) == 0 {
            return Err(Error::from_thread());
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("redrawn"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // There is none yet while the window is being made. It lives as long as the messages are taken.
    let icon = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Icon).as_ref() };
    let Some(icon) = icon else {
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        WM_ICON => icon.heard(window, wparam, lparam),
        WM_STATE => icon.retitle(window),
        // Explorer was started again, or the scale of the screen changed.
        new if new == icon.taskbar_created => icon.add(window),
        WM_CLOSE => unsafe {
            let _ = EndMenu();
            let _ = DestroyWindow(window);
        },
        WM_DESTROY => unsafe {
            remove(window);
            PostQuitMessage(0);
        },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Icon 1 of this program, in the size of the notification area.
fn picture(window: HWND) -> Option<HICON> {
    unsafe {
        let dpi = GetDpiForWindow(window);
        let (width, height) = (
            GetSystemMetricsForDpi(SM_CXSMICON, dpi),
            GetSystemMetricsForDpi(SM_CYSMICON, dpi),
        );
        let instance = GetModuleHandleW(None).ok()?.into();
        let first = PCWSTR(1 as _);
        let loaded = LoadImageW(
            Some(instance),
            first,
            IMAGE_ICON,
            width,
            height,
            LR_DEFAULTCOLOR,
        );
        loaded.ok().map(|handle| HICON(handle.0))
    }
}

fn remove(window: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ID,
        ..Default::default()
    };
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

fn write_tip(to: &mut [u16; 128], text: &str) {
    let limit = to.len() - 1;
    let mut len = 0;
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let encoded = ch.encode_utf16(&mut buf);
        if len + encoded.len() > limit {
            break;
        }
        to[len..len + encoded.len()].copy_from_slice(encoded);
        len += encoded.len();
    }
    to[len] = 0;
}

/// Ctrl+C, or the end of the console, ends the program without dropping anything: the icon would stay behind.
extern "system" fn console_ends(_: u32) -> BOOL {
    remove(HWND(WINDOW.load(SeqCst) as _));
    // Windows goes on to end the program, as it did before.
    false.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_keeps_nul_terminator_and_valid_utf16() {
        let mut tip = [1u16; 128];
        write_tip(&mut tip, &"a".repeat(200));
        assert_eq!(tip[127], 0);
        assert_eq!(String::from_utf16(&tip[..127]).unwrap(), "a".repeat(127));

        let mut tip = [1u16; 128];
        let with_emoji = format!("{}😀", "a".repeat(126));
        write_tip(&mut tip, &with_emoji);
        assert_eq!(tip[126], 0);
        assert_eq!(String::from_utf16(&tip[..126]).unwrap(), "a".repeat(126));
    }
}

/// Not even there without being asked for.
#[cfg(all(test, feature = "visual"))]
mod visual_tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_RETURN};

    unsafe extern "system" fn default_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn test_window() -> HWND {
        let class = w!("RedrawnTrayMenuTest");
        unsafe {
            let instance = GetModuleHandleW(None).unwrap().into();
            let new = WNDCLASSW {
                lpfnWndProc: Some(default_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            let _ = RegisterClassW(&new);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!("redrawn-test"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap()
        }
    }

    #[test]
    #[ignore = "opens a menu on the screen and takes the focus"]
    fn pause_toggled_while_menu_is_open_does_not_invert_choice() {
        let shared = Arc::new(Shared {
            on: AtomicBool::new(true),
            chosen: Mutex::default(),
        });
        let icon = Icon {
            shared: shared.clone(),
            panel: PathBuf::new(),
            pipe: None,
            config: None,
            language: None,
            taskbar_created: 0,
        };
        let hwnd = test_window();
        let hwnd_raw = hwnd.0 as isize;
        let pid = std::process::id();
        let bg_shared = shared.clone();
        let driver = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(found) = unsafe { FindWindowW(w!("#32768"), None) } {
                    let mut menu_pid = 0;
                    unsafe { GetWindowThreadProcessId(found, Some(&mut menu_pid)) };
                    if menu_pid == pid && unsafe { IsWindowVisible(found) }.as_bool() {
                        break;
                    }
                }
                assert!(Instant::now() < deadline, "tray popup menu never appeared");
                std::thread::sleep(Duration::from_millis(10));
            }
            // Hot key pauses redrawn while the open menu is still showing "Pause".
            bg_shared.on.store(false, SeqCst);
            let owner = HWND(hwnd_raw as _);
            unsafe {
                // Item 0 (Settings) is grayed out; Down moves to Item 0, Down moves to Item 1 (Pause), Enter activates it.
                let _ = PostMessageW(
                    Some(owner),
                    WM_KEYDOWN,
                    WPARAM(VK_DOWN.0 as usize),
                    LPARAM(0),
                );
                let _ = PostMessageW(
                    Some(owner),
                    WM_KEYDOWN,
                    WPARAM(VK_DOWN.0 as usize),
                    LPARAM(0),
                );
                let _ = PostMessageW(
                    Some(owner),
                    WM_KEYDOWN,
                    WPARAM(VK_RETURN.0 as usize),
                    LPARAM(0),
                );
            }
        });

        icon.heard(hwnd, WPARAM(0), LPARAM(WM_CONTEXTMENU as isize));
        driver.join().unwrap();
        let _ = unsafe { DestroyWindow(hwnd) };

        let chosen = shared.chosen.lock().unwrap().clone();
        assert_eq!(chosen, vec![Chosen::On(false)]);
    }
}
