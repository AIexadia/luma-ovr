//! Puts two fingers on the desktop, as a touch screen would, so that programs
//! zoom the way they do on a phone or tablet.

use windows::core::Result;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::Input::Pointer::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Half the width of a fingertip, in pixels.
const TIP: i32 = 4;

#[derive(Default)]
pub struct Fingers {
    ready: bool,
    down: Option<[(i32, i32); 2]>,
}

fn finger(id: u32, (x, y): (i32, i32), flags: POINTER_FLAGS) -> POINTER_TOUCH_INFO {
    POINTER_TOUCH_INFO {
        pointerInfo: POINTER_INFO {
            pointerType: PT_TOUCH,
            pointerId: id,
            pointerFlags: flags,
            ptPixelLocation: POINT { x, y },
            ..Default::default()
        },
        touchMask: TOUCH_MASK_CONTACTAREA,
        rcContact: RECT { left: x - TIP, top: y - TIP, right: x + TIP, bottom: y + TIP },
        ..Default::default()
    }
}

fn send(at: [(i32, i32); 2], flags: POINTER_FLAGS) -> Result<()> {
    unsafe { InjectTouchInput(&[finger(0, at[0], flags), finger(1, at[1], flags)]) }
}

impl Fingers {
    pub fn are_down(&self) -> bool {
        self.down.is_some()
    }

    /// Puts both fingers down, or moves them. Windows lifts fingers it has not
    /// heard of for a moment, so call this every frame.
    pub fn hold(&mut self, at: [(i32, i32); 2]) -> Result<()> {
        if !self.ready {
            unsafe { InitializeTouchInjection(2, TOUCH_FEEDBACK_NONE)? };
            self.ready = true;
        }
        let touching = POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
        let kind = if self.down.is_some() { POINTER_FLAG_UPDATE } else { POINTER_FLAG_DOWN };
        let sent = send(at, kind | touching);
        self.down = sent.is_ok().then_some(at);
        sent
    }

    pub fn lift(&mut self) {
        if let Some(at) = self.down.take() {
            let _ = send(at, POINTER_FLAG_UP);
        }
    }
}

impl Drop for Fingers {
    fn drop(&mut self) {
        self.lift();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::time::Duration;
    use windows::core::w;

    /// Touches the desktop, so it runs on build machines only.
    #[test]
    fn two_fingers_reach_the_window_under_them() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = crate::window::DESK.lock();
        let window = unsafe {
            CreateWindowExW(WS_EX_TOPMOST, w!("EDIT"), w!(""), WS_POPUP | WS_VISIBLE, 200, 200, 400, 300, None, None, None, None).unwrap()
        };
        let (mut down, mut moved, mut up) = (HashSet::new(), HashSet::new(), HashSet::new());
        let mut pump = || unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let id = m.wParam.0 & 0xffff;
                match m.message {
                    WM_POINTERDOWN => down.insert(id),
                    WM_POINTERUPDATE => moved.insert(id),
                    WM_POINTERUP => up.insert(id),
                    _ => false,
                };
                DispatchMessageW(&m);
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        (0..20).for_each(|_| pump());
        let mut f = Fingers::default();
        for i in 0..20 {
            f.hold([(380 - i * 5, 350), (420 + i * 5, 350)]).unwrap();
            pump();
        }
        assert!(f.are_down());
        f.lift();
        (0..20).for_each(|_| pump());
        unsafe { DestroyWindow(window).unwrap() };
        println!("captured (touch): {} down, {} moved, {} up", down.len(), moved.len(), up.len());
        assert_eq!((down.len(), moved.len(), up.len()), (2, 2, 2));
    }
}
