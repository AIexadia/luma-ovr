//! The part of a Discord reply that is typed on the PC. What is typed when is
//! in the library.

use crate::{typing, window};
use luma_ovr::config::Source;
use luma_ovr::reply::{Desk, Press};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows' number for plain text on the clipboard.
const TEXT: u32 = 13;
/// More than this on the clipboard is not kept.
const MOST: usize = 256 << 20;

/// Everything on the clipboard, by the numbers of the formats.
type Copies = Vec<(u32, Vec<u8>)>;

pub struct DiscordDesk {
    find: fn(u32) -> Option<HWND>,
    /// The Discord app that is connected.
    process: u32,
    window: HWND,
    before: HWND,
    /// Its window goes out of the way again, as it was.
    minimize: bool,
    kept: Option<Copies>,
}

// Only numbers for windows, which any thread may use.
unsafe impl Send for DiscordDesk {}

impl DiscordDesk {
    pub fn new() -> DiscordDesk {
        DiscordDesk { find, process: 0, window: HWND::default(), before: HWND::default(), minimize: false, kept: None }
    }

    pub fn is_for(&mut self, process: u32) {
        self.process = process;
    }
}

/// Discord's main window, not a call that was popped out of it.
fn find(process: u32) -> Option<HWND> {
    let popout = |s: &Source| matches!(s, Source::Window { title, .. } if title.contains("Popout"));
    window::all().into_iter().find(|(w, s)| window::process(*w) == process && !popout(s)).map(|(w, _)| w)
}

fn front() -> HWND {
    unsafe { GetForegroundWindow() }
}

impl Desk for DiscordDesk {
    fn remember(&mut self) {
        self.before = front();
        self.window = (self.find)(self.process).unwrap_or_default();
        self.minimize = self.window.is_invalid() || unsafe { IsIconic(self.window) }.as_bool();
    }

    fn come_forward(&mut self, link: &str) -> bool {
        let start = Instant::now();
        self.window = (self.find)(self.process).unwrap_or_default();
        if self.window.is_invalid() {
            // It only has an icon next to the clock. Its own link opens it.
            unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL) };
            while self.window.is_invalid() && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(100));
                self.window = (self.find)(self.process).unwrap_or_default();
            }
            if self.window.is_invalid() {
                return false;
            }
        }
        for n in 0..75 {
            if self.in_front() {
                return true;
            }
            if n % 15 == 0 {
                window::activate(self.window);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn in_front(&self) -> bool {
        !self.window.is_invalid() && front() == self.window
    }

    fn press(&mut self, key: Press) {
        let (vk, ctrl) = match key {
            Press::SelectAll => (VK_A, true),
            Press::Cut => (VK_X, true),
            Press::Copy => (VK_C, true),
            Press::Paste => (VK_V, true),
            Press::End => (VK_END, true),
            Press::Enter => (VK_RETURN, false),
        };
        typing::chord(vk, ctrl);
    }

    fn copies(&self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn copied(&mut self) -> Option<String> {
        let _open = Clipboard::open()?;
        let units: Vec<u16> = read(TEXT)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|u| *u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }

    fn copy(&mut self, text: &str) -> bool {
        let Some(_open) = Clipboard::open() else { return false };
        if self.kept.is_none() {
            self.kept = Some(keep());
        }
        fill(&[(TEXT, text_bytes(text))])
    }

    fn leave(&mut self, text: &str) {
        self.kept = Some(vec![(TEXT, text_bytes(text))]);
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }

    fn give_back(&mut self) {
        if let Some(kept) = self.kept.take() {
            if !Clipboard::open().is_some_and(|_open| fill(&kept)) {
                crate::log_once("clipboard", "what was on the clipboard could not be put back");
            }
        }
        // If the person went somewhere else meanwhile, they stay there.
        if self.in_front() && self.before != self.window && !self.before.is_invalid() {
            for n in 0..50 {
                if front() == self.before {
                    break;
                }
                if n % 15 == 0 {
                    window::activate(self.before);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if self.minimize && !self.window.is_invalid() && self.before != self.window {
            let _ = unsafe { ShowWindowAsync(self.window, SW_SHOWMINNOACTIVE) };
        }
    }
}

/// Closes it when dropped.
struct Clipboard;

impl Clipboard {
    fn open() -> Option<Clipboard> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Clipboard);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn text_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// One format from the open clipboard.
fn read(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let m = HGLOBAL(GetClipboardData(format).ok()?.0);
        let len = GlobalSize(m);
        let at = GlobalLock(m) as *const u8;
        if at.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(at, len).to_vec();
        let _ = GlobalUnlock(m);
        Some(bytes)
    }
}

/// All that is on the open clipboard, pictures and files too.
fn keep() -> Copies {
    let mut all = Copies::new();
    let mut size = 0;
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            return all;
        }
        // These are not memory. Windows makes them again from the others.
        if matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x8e | 0x200..=0x3ff) {
            continue;
        }
        if let Some(b) = read(format).filter(|b| size + b.len() <= MOST) {
            size += b.len();
            all.push((format, b));
        }
    }
}

/// Replaces what is on the open clipboard.
fn fill(all: &[(u32, Vec<u8>)]) -> bool {
    let put = |format: u32, bytes: &[u8]| unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { return false };
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(m) as *mut u8, bytes.len());
        let _ = GlobalUnlock(m);
        let given = SetClipboardData(format, Some(HANDLE(m.0))).is_ok();
        if !given {
            let _ = GlobalFree(Some(m));
        }
        given
    };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    let done = all.iter().fold(true, |ok, (f, b)| put(*f, b) && ok);
    // Keeps it out of Windows' clipboard history.
    put(unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) }, &[0]);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_ovr::reply::{write, Typed};
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Controls::EM_SETSEL;

    static BOX: AtomicIsize = AtomicIsize::new(0);

    fn text_of(w: HWND) -> String {
        let mut text = [0u16; 256];
        let len = unsafe { SendMessageW(w, WM_GETTEXT, Some(WPARAM(256)), Some(LPARAM(text.as_mut_ptr() as isize))) }.0 as usize;
        String::from_utf16_lossy(&text[..len])
    }

    /// Replaces the clipboard and takes over the keyboard, so it runs on
    /// build machines only.
    #[test]
    fn a_reply_goes_into_the_window_behind_and_all_comes_back() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = window::DESK.lock();
        let open = |x: i32| unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, 100, 400, 300, None, None, None, None)
        };
        let (discord, game) = (open(100).unwrap(), open(550).unwrap());
        BOX.store(discord.0 as isize, Relaxed);
        unsafe { SetWindowTextW(discord, w!("half a thought")) }.unwrap();
        let odd = unsafe { RegisterClipboardFormatW(w!("Luma OVR test")) };
        {
            let _open = Clipboard::open().unwrap();
            assert!(fill(&[(TEXT, text_bytes("mine")), (odd, vec![1, 2, 3])]));
        }
        window::activate(game);
        let mut sent = Vec::new();
        // Does what Discord does with Enter.
        let mut pump = || unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_KEYDOWN && m.hwnd == discord {
                    if m.wParam.0 == VK_RETURN.0 as usize {
                        sent.push(text_of(discord));
                        SetWindowTextW(discord, w!("")).unwrap();
                        continue;
                    }
                    if m.wParam.0 == VK_A.0 as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                        SendMessageW(discord, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                        continue;
                    }
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        (0..60).for_each(|_| pump());
        assert_eq!(front(), game);
        let typing = std::thread::spawn(|| {
            let mut d = DiscordDesk { find: |_| Some(HWND(BOX.load(Relaxed) as _)), ..DiscordDesk::new() };
            d.remember();
            write(&mut d, "", "on my way")
        });
        while !typing.is_finished() {
            pump();
        }
        (0..60).for_each(|_| pump());
        assert_eq!(typing.join().unwrap(), (Typed::Gone, false));
        assert_eq!(sent, ["on my way "]);
        assert_eq!(text_of(discord), "half a thought");
        assert_eq!(front(), game);
        {
            let _open = Clipboard::open().unwrap();
            assert_eq!(read(TEXT).unwrap()[..10], text_bytes("mine")[..]);
            assert_eq!(read(odd).unwrap()[..3], [1, 2, 3]);
        }
        unsafe {
            DestroyWindow(discord).unwrap();
            DestroyWindow(game).unwrap();
        }
    }
}
