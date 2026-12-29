//! Lets Discord notify about the chat that is open, by making another window
//! active while the wearer is in VR and not using Discord. Nothing about
//! Discord itself is read or changed.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use luma_ovr::focus::{Desk, Patience};
use luma_ovr::messages::{is_discord, Access, SharedInbox};
use windows::core::{w, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Often enough for something that waits for seconds.
const EVERY: Duration = Duration::from_millis(250);

/// For finding out why a message did not show. It says when things happened,
/// and never what a message says or who it is from.
pub fn note(what: &str) {
    static LEFT: AtomicIsize = AtomicIsize::new(200);
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let at = START.get_or_init(Instant::now).elapsed().as_secs();
    if LEFT.fetch_sub(1, Relaxed) > 0 {
        crate::log(&format!("{at} s: {what}"));
    }
}

/// Whether the headset is in use, which only the rest of the app knows.
static WORN: AtomicBool = AtomicBool::new(false);
/// The app's own window for this: empty, and never seen.
static OURS: AtomicIsize = AtomicIsize::new(0);
/// The window that was active before it.
static BEFORE: AtomicIsize = AtomicIsize::new(0);

pub fn set_worn(worn: bool) {
    WORN.store(worn, Relaxed);
}

/// Starts watching in the background, for as long as someone holds the inbox.
pub fn watch(inbox: &SharedInbox) {
    let inbox = std::sync::Arc::downgrade(inbox);
    let said = std::cell::Cell::new(None);
    let wanted = move || {
        let inbox = inbox.upgrade()?;
        let b = inbox.lock().ok()?;
        let now = (WORN.load(Relaxed), b.open_chat, b.access, b.choice.wants("Discord"));
        if said.replace(Some(now)) != Some(now) {
            note(&format!("open chat: headset worn {}, switch on {}, notifications {:?}, Discord chosen {}", now.0, now.1, now.2, now.3));
        }
        Some(now.0 && now.1 && now.2 == Access::Ready && now.3)
    };
    let discord = |w: HWND| crate::window::program(w).is_some_and(|p| is_discord(&p));
    let spawned = std::thread::Builder::new().name("aside".into()).spawn(move || {
        if let Err(e) = run(wanted, discord, Patience::default()) {
            crate::log(&format!("messages of the chat that is open in Discord cannot be shown: {e}"));
        }
    });
    if spawned.is_err() {
        crate::log("messages of the chat that is open in Discord cannot be shown");
    }
}

/// `wanted` says None when it is over.
fn run(wanted: impl Fn() -> Option<bool>, discord: impl Fn(HWND) -> bool, mut patience: Patience) -> Result<()> {
    let ours = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }?;
    OURS.store(ours.0 as isize, Relaxed);
    let mut last = Instant::now();
    // The last windows asked about, as asking takes a moment.
    let (mut front, mut under) = ((HWND::default(), false), (HWND::default(), false));
    let known = |kept: &mut (HWND, bool), w: HWND| {
        if kept.0 != w {
            *kept = (w, discord(w));
        }
        kept.1
    };
    while let Some(wanted) = wanted() {
        unsafe { MsgWaitForMultipleObjects(None, false, EVERY.as_millis() as u32, QS_ALLINPUT) };
        hand_on_keys();
        // Keys can come faster than this has to look.
        let dt = last.elapsed();
        if dt < EVERY {
            continue;
        }
        last = Instant::now();
        if !wanted {
            // Back at the desk, everything is as it was left.
            give_back();
            if unsafe { GetForegroundWindow() } != ours {
                let _ = unsafe { ShowWindow(ours, SW_HIDE) };
            }
            patience = Patience::default();
            continue;
        }
        let active = unsafe { GetForegroundWindow() };
        if active != ours {
            let _ = unsafe { ShowWindow(ours, SW_HIDE) };
        }
        let mouse = crate::mouse::position();
        let desk = Desk {
            discord_active: known(&mut front, active),
            over_discord: known(&mut under, crate::window::at(mouse)),
            mouse,
            button: [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|b| unsafe { GetAsyncKeyState(b.0 as i32) } < 0),
            input: last_input(),
        };
        if patience.tick(dt.as_secs_f32(), desk) {
            BEFORE.store(active.0 as isize, Relaxed);
            // Only now, as other programs take a window that shows for the
            // app's main one, and ask that one to close.
            let _ = unsafe { ShowWindow(ours, SW_SHOWNA) };
            crate::window::activate(ours);
            note("open chat: Discord was left alone, so it was made inactive");
            if unsafe { GetForegroundWindow() } == active {
                crate::log_once("aside", "Windows kept Discord active, so the chat that is open there may not notify");
            }
        }
    }
    give_back();
    OURS.store(0, Relaxed);
    unsafe { DestroyWindow(ours) }
}

fn last_input() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let _ = unsafe { GetLastInputInfo(&mut i) };
    i.dwTime
}

/// Makes the window active that was so before. Call this before typing, or the
/// keys go nowhere. It costs nothing if there is nothing to give back.
pub fn give_back() {
    let ours = OURS.load(Relaxed);
    let active = || unsafe { GetForegroundWindow() }.0 as isize;
    if ours == 0 || active() != ours {
        return;
    }
    let before = HWND(BEFORE.load(Relaxed) as _);
    unsafe {
        if !IsWindow(Some(before)).as_bool() || IsHungAppWindow(before).as_bool() {
            return;
        }
        let _ = SetForegroundWindow(before);
    }
    // It is quick, but not always done on return. In between no window is
    // active, and keys are lost.
    for _ in 0..10 {
        if active() == before.0 as isize {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Somebody types on the PC's own keyboard: that was meant for Discord.
fn hand_on_keys() {
    let mut m = MSG::default();
    while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
        if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
            give_back();
            let key = VIRTUAL_KEY(m.wParam.0 as u16);
            // Those that are held already count for the next key.
            let held = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_CAPITAL, VK_NUMLOCK];
            if !held.contains(&key) && unsafe { GetForegroundWindow() }.0 as isize != OURS.load(Relaxed) {
                crate::typing::again(key);
            }
        }
        // Closing it would only stop this from working.
        if m.message != WM_CLOSE {
            unsafe { DispatchMessageW(&m) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_ovr::widget::Mods;
    use windows::Win32::Foundation::{LPARAM, WPARAM};

    /// Moves windows about and types, so it runs on build machines only.
    #[test]
    fn a_window_left_alone_stops_being_active_until_it_is_typed_in() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = crate::window::DESK.lock();
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let chat = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), style, 100, 100, 400, 300, None, None, None, None) }.unwrap();
        let wait = |until: &dyn Fn() -> bool, seconds: f32| {
            let start = Instant::now();
            while !until() && start.elapsed().as_secs_f32() < seconds {
                let mut m = MSG::default();
                while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    let _ = unsafe { TranslateMessage(&m) };
                    unsafe { DispatchMessageW(&m) };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (until(), start.elapsed().as_secs_f32())
        };
        let active = || unsafe { GetForegroundWindow() } == chat;
        let text = || {
            let mut t = [0u16; 32];
            let len = unsafe { SendMessageW(chat, WM_GETTEXT, Some(WPARAM(32)), Some(LPARAM(t.as_mut_ptr() as isize))) }.0 as usize;
            String::from_utf16_lossy(&t[..len])
        };
        crate::window::activate(chat);
        let _ = unsafe { SetFocus(Some(chat)) };
        assert!(wait(&active, 2.0).0);

        // 0 is not wanted, 1 is wanted, 2 is over.
        static STATE: AtomicIsize = AtomicIsize::new(0);
        let id = chat.0 as isize;
        let thread = std::thread::spawn(move || {
            let wanted = || match STATE.load(Relaxed) {
                2 => None,
                s => Some(s == 1),
            };
            run(wanted, move |w| w.0 as isize == id, Patience::default()).unwrap();
        });
        assert!(!wait(&|| !active(), 1.0).0, "not while it is not wanted");
        STATE.store(1, Relaxed);
        let (gone, after) = wait(&|| !active(), 20.0);
        println!("no longer active after {after:.1} s");
        assert!(gone && after > 8.0);
        assert_eq!(crate::window::at((250, 250)), chat, "it is still in front of the others");

        // The app's own keyboard.
        give_back();
        "hi".chars().for_each(|c| crate::typing::char(c, Mods::default()));
        wait(&|| text() == "hi", 2.0);
        assert_eq!(text(), "hi");
        assert!(active());

        // The PC's keyboard.
        assert!(wait(&|| !active(), 20.0).0, "left alone again");
        crate::typing::hold(VK_X, true);
        crate::typing::hold(VK_X, false);
        wait(&|| text() == "hix", 2.0);
        assert_eq!(text(), "hix");

        assert!(wait(&|| !active(), 20.0).0);
        STATE.store(0, Relaxed);
        assert!(wait(&active, 2.0).0, "given back when the headset is put down");
        STATE.store(2, Relaxed);
        thread.join().unwrap();
        unsafe { DestroyWindow(chat) }.unwrap();
    }
}
