//! Sends mouse input to Windows.

use vr_overlay::stage::Button;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn send(x: i32, y: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    let i = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
}

/// Left, top, width, height of all monitors together.
pub fn desktop() -> [i32; 4] {
    unsafe {
        [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m))
    }
}

/// Where Windows says the mouse is.
pub fn position() -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn move_to((x, y): (i32, i32)) {
    send(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK);
}

pub fn button(b: Button, down: bool) {
    // Windows swaps the buttons again for people who use a left-handed mouse.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let b = match b {
        Button::Left if swapped => Button::Right,
        Button::Right if swapped => Button::Left,
        b => b,
    };
    let flags = match (b, down) {
        (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (Button::Left, false) => MOUSEEVENTF_LEFTUP,
        (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
        (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    };
    send(0, 0, 0, flags);
}

/// Counts as input without doing anything.
pub fn nudge() {
    send(0, 0, 0, MOUSE_EVENT_FLAGS(0));
}

pub fn wheel(amount: i32) {
    send(0, 0, amount, MOUSEEVENTF_WHEEL);
}

pub fn wheel_sideways(amount: i32) {
    send(0, 0, amount, MOUSEEVENTF_HWHEEL);
}
