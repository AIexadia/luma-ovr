//! Types on the PC.

use vr_overlay::widget::{Key, Mods};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

fn input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// The keyboard layout of the app that will get the keys.
fn layout() -> HKL {
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) }
}

fn extended(vk: VIRTUAL_KEY) -> bool {
    matches!(vk, VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_LWIN)
}

/// One key going down, and coming up again.
fn stroke(vk: VIRTUAL_KEY, hkl: HKL) -> [INPUT; 2] {
    // Games read the scan code, other programs the virtual key.
    let scan = unsafe { MapVirtualKeyExW(vk.0 as u32, MAPVK_VK_TO_VSC, Some(hkl)) } as u16;
    let flags = if extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    [input(vk, scan, flags), input(vk, scan, flags | KEYEVENTF_KEYUP)]
}

/// A key press with its modifiers, as one burst nothing can get in between.
fn press(vk: VIRTUAL_KEY, mods: Mods) -> Vec<INPUT> {
    let hkl = layout();
    let one = |vk: VIRTUAL_KEY, up: bool| stroke(vk, hkl)[up as usize];
    let held = [(mods.ctrl, VK_CONTROL), (mods.alt, VK_MENU), (mods.shift, VK_SHIFT), (mods.win, VK_LWIN)];
    let held: Vec<_> = held.into_iter().filter(|(on, _)| *on).map(|(_, k)| k).collect();
    let down = held.iter().map(|k| one(*k, false));
    let up = held.iter().rev().map(|k| one(*k, true));
    down.chain([one(vk, false), one(vk, true)]).chain(up).collect()
}

fn unicode(c: char) -> Vec<INPUT> {
    let mut units = [0u16; 2];
    let send = |u: &u16| [input(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE), input(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)];
    c.encode_utf16(&mut units).iter().flat_map(send).collect()
}

fn for_char(c: char, mods: Mods) -> Vec<INPUT> {
    let shortcut = mods.ctrl || mods.alt || mods.win;
    let caps = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
    // Plain letters go as real keys, which more programs understand. Anything
    // that depends on the layout goes as the character itself.
    let plain = c == ' ' || c.is_ascii_digit() || c.is_ascii_alphabetic() && !caps;
    let mut unit = [0u16; 2];
    if (shortcut || plain) && c.len_utf16() == 1 {
        let found = unsafe { VkKeyScanExW(c.encode_utf16(&mut unit)[0], layout()) };
        let (vk, state) = ((found & 0xff) as u16, (found >> 8) as u8);
        if found != -1 && (shortcut || state <= 1) {
            return press(VIRTUAL_KEY(vk), Mods { shift: mods.shift || state & 1 != 0, ..mods });
        }
    }
    unicode(c)
}

fn send(keys: &[INPUT]) {
    unsafe { SendInput(keys, size_of::<INPUT>() as i32) };
}

/// Holds a key down, or lets it go, for programs that need a moment to see it.
pub fn hold(vk: VIRTUAL_KEY, down: bool) {
    let [press, release] = stroke(vk, layout());
    send(&[if down { press } else { release }]);
}

pub fn char(c: char, mods: Mods) {
    send(&for_char(c, mods));
}

pub fn key(k: Key, mods: Mods) {
    let vk = match k {
        Key::Enter => VK_RETURN,
        Key::Backspace => VK_BACK,
        Key::Tab => VK_TAB,
        Key::Escape => VK_ESCAPE,
        Key::Delete => VK_DELETE,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Win => VK_LWIN,
        Key::F(n) => VIRTUAL_KEY(VK_F1.0 + u16::from(n.clamp(1, 12)) - 1),
    };
    send(&press(vk, mods));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(keys: &[INPUT]) -> Vec<(u16, u16, bool)> {
        let k = keys.iter().map(|i| unsafe { i.Anonymous.ki });
        k.map(|k| (k.wVk.0, k.wScan, k.dwFlags.contains(KEYEVENTF_KEYUP))).collect()
    }

    #[test]
    fn shortcuts_wrap_the_key_and_let_go_in_reverse() {
        let k = told(&press(VK_V, Mods { ctrl: true, shift: true, ..Mods::default() }));
        let (c, s, v) = (VK_CONTROL.0, VK_SHIFT.0, VK_V.0);
        let order: Vec<_> = k.iter().map(|k| (k.0, k.2)).collect();
        assert_eq!(order, [(c, false), (s, false), (v, false), (v, true), (s, true), (c, true)]);
    }

    #[test]
    fn letters_of_any_script_arrive_as_themselves() {
        assert_eq!(told(&for_char('é', Mods::default())), [(0, 0xe9, false), (0, 0xe9, true)]);
        // Outside the basic range a character is two halves, each its own key.
        let halves: Vec<_> = told(&for_char('😀', Mods::default())).iter().map(|k| k.1).collect();
        assert_eq!(halves, [0xd83d, 0xd83d, 0xde00, 0xde00]);
    }
}
