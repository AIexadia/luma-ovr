//! The running VR game's window, for pasting into it.

use crate::vr::Scene;
use crate::{typing, window};
use vr_overlay::paste::{Game, News, PasteKey, Paster};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_V};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Windows' number for plain text on the clipboard.
const TEXT: u32 = 13;

struct GameWindow {
    search: Box<dyn Fn() -> Option<HWND>>,
    window: Option<HWND>,
}

impl Game for GameWindow {
    fn find(&mut self) -> bool {
        self.window = (self.search)();
        self.window.is_some()
    }

    fn clipboard_has_text(&self) -> bool {
        unsafe { IsClipboardFormatAvailable(TEXT) }.is_ok()
    }

    fn bring_to_front(&mut self) {
        if let Some(w) = self.window {
            window::activate(w);
        }
    }

    fn in_front(&self) -> bool {
        self.window == Some(unsafe { GetForegroundWindow() })
    }

    fn press(&mut self, key: PasteKey, down: bool) {
        typing::hold(if key == PasteKey::Ctrl { VK_CONTROL } else { VK_V }, down);
    }
}

pub struct PasteToGame {
    paster: Paster,
    game: GameWindow,
}

impl PasteToGame {
    pub fn new(scene: Scene) -> PasteToGame {
        PasteToGame::into(move || scene.process_id().and_then(window::of_process))
    }

    fn into(search: impl Fn() -> Option<HWND> + 'static) -> PasteToGame {
        PasteToGame { paster: Paster::default(), game: GameWindow { search: Box::new(search), window: None } }
    }

    pub fn start(&mut self) {
        self.paster.start(&mut self.game);
    }

    pub fn tick(&mut self, dt: f32) {
        let before = self.paster.news();
        self.paster.tick(dt, &mut self.game);
        if self.paster.news() == News::Refused && before != News::Refused {
            crate::log_once("paste", "Windows did not let the game's window come to the front for a paste");
        }
    }

    pub fn news(&self) -> News {
        self.paster.news()
    }
}

impl Drop for PasteToGame {
    fn drop(&mut self) {
        self.paster.release(&mut self.game);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn pump() {
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    fn copy(text: &str) {
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            OpenClipboard(None).unwrap();
            EmptyClipboard().unwrap();
            let m = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).unwrap();
            std::ptr::copy_nonoverlapping(units.as_ptr(), GlobalLock(m) as *mut u16, units.len());
            let _ = GlobalUnlock(m);
            SetClipboardData(TEXT, Some(HANDLE(m.0))).unwrap();
            CloseClipboard().unwrap();
        }
    }

    /// Replaces the clipboard and takes over the keyboard, so it runs on
    /// build machines only.
    #[test]
    fn pastes_into_the_window_behind() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = window::DESK.lock();
        let open = || unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 400, 300, None, None, None, None)
        };
        let (game, other) = (open().unwrap(), open().unwrap());
        window::activate(other);
        copy("https://example.com/world");
        (0..20).for_each(|_| pump());
        assert_ne!(unsafe { GetForegroundWindow() }, game, "the game starts in the background");
        let mut p = PasteToGame::into(move || Some(game));
        p.start();
        for _ in 0..200 {
            p.tick(0.01);
            pump();
        }
        assert_eq!(p.news(), News::Done);
        let mut text = [0u16; 128];
        let len = unsafe { SendMessageW(game, WM_GETTEXT, Some(WPARAM(128)), Some(LPARAM(text.as_mut_ptr() as isize))) }.0 as usize;
        assert_eq!(String::from_utf16_lossy(&text[..len]), "https://example.com/world");
        unsafe {
            DestroyWindow(game).unwrap();
            DestroyWindow(other).unwrap();
        }
    }
}
