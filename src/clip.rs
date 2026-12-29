//! Pictures on the clipboard, and who has the clipboard when. A Discord reply
//! borrows it for a moment and puts back what was there; a picture taken
//! meanwhile waits and goes there instead, so that the newest always stays.

use crate::desk::{fill, keep, Clipboard, Copies};
use luma_ovr::photo::dib;
use std::sync::{Mutex, MutexGuard};
use windows::core::w;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;

/// Windows' number for a picture as plain pixels.
const DIB: u32 = 8;

struct State {
    borrowed: bool,
    waiting: Option<Copies>,
    /// The number of the newest picture. Large ones take longer to pack and
    /// may come after a later one.
    newest: u32,
}

static STATE: Mutex<State> = Mutex::new(State { borrowed: false, waiting: None, newest: 0 });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Copies a picture: as a PNG file for programs that know it, such as Discord,
/// and as pixels for the rest. `order` goes up with every picture.
pub fn copy_picture(order: u32, size: (u32, u32), rgba: &[u8], png: &[u8]) -> bool {
    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    let copies = vec![(png_format, png.to_vec()), (DIB, dib(size, rgba))];
    let mut s = state();
    if order < s.newest {
        return true;
    }
    s.newest = order;
    if s.borrowed {
        s.waiting = Some(copies);
        return true;
    }
    // Another program may be busy with it.
    (0..3).any(|_| Clipboard::open().is_some_and(|_open| fill(&copies, true)))
}

/// The clipboard as it was, given back when dropped.
pub struct Borrowed {
    kept: Copies,
}

impl Borrowed {
    /// None if the clipboard cannot be read, or is borrowed already.
    pub fn new() -> Option<Borrowed> {
        let mut s = state();
        if s.borrowed {
            return None;
        }
        let _open = Clipboard::open()?;
        s.borrowed = true;
        Some(Borrowed { kept: keep() })
    }

    /// Gives this back instead, as it is newer than all before it.
    pub fn replace(&mut self, copies: Copies) {
        state().waiting = None;
        self.kept = copies;
    }
}

impl Drop for Borrowed {
    fn drop(&mut self) {
        let mut s = state();
        s.borrowed = false;
        let picture = s.waiting.take();
        let all = picture.as_ref().unwrap_or(&self.kept);
        if !Clipboard::open().is_some_and(|_open| fill(all, picture.is_some())) {
            crate::log_once("clipboard", "what was on the clipboard could not be put back");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::read;
    use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;

    fn there(format: u32) -> Option<Vec<u8>> {
        let _open = Clipboard::open().unwrap();
        read(format)
    }

    fn put(text: &[u8]) {
        let _open = Clipboard::open().unwrap();
        assert!(fill(&[(TEXT, text.to_vec())], false));
    }

    const TEXT: u32 = 13;
    const HI: &[u8] = &[b'h', 0, b'i', 0, 0, 0];

    /// Replaces the clipboard, so it runs on build machines only.
    #[test]
    fn the_newest_picture_stays_on_the_clipboard() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = crate::window::DESK.lock();
        let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        let picture = |n: u8| (vec![n, 2, 3, 255, 4, 5, 6, 255], [n; 9]);
        let copy = |order: u32, n: u8| copy_picture(order, (2, 1), &picture(n).0, &picture(n).1);
        let shows = |n: u8| {
            assert_eq!(there(png).unwrap()[..9], picture(n).1);
            let pixels = dib((2, 1), &picture(n).0);
            assert_eq!(there(DIB).unwrap()[..pixels.len()], pixels[..]);
        };

        put(HI);
        assert!(copy(1, 10));
        shows(10);
        assert!(there(TEXT).is_none(), "the text is replaced");
        // Windows can make its own kind of picture from it.
        assert!(unsafe { IsClipboardFormatAvailable(2) }.is_ok());

        // A reply that began with a picture there gives it back.
        let b = Borrowed::new().unwrap();
        assert!(Borrowed::new().is_none());
        put(HI);
        drop(b);
        shows(10);

        // One taken during the reply waits, then stays.
        put(HI);
        let b = Borrowed::new().unwrap();
        put(b"r\0e\0\0\0");
        assert!(copy(3, 30) && copy(2, 20));
        assert_eq!(there(TEXT).unwrap()[..6], *b"r\0e\0\0\0");
        drop(b);
        shows(30);

        // Unless words that must not be lost came after it.
        let mut b = Borrowed::new().unwrap();
        assert!(copy(4, 40));
        b.replace(vec![(TEXT, HI.to_vec())]);
        drop(b);
        assert_eq!(there(TEXT).unwrap()[..6], *HI);
    }
}
