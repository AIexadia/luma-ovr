//! Tells whether the mouse is carrying something, so that it can be taken from
//! one screen to another, and puts it back if it is let go of nowhere.

use crate::{mouse, typing, window};
use luma_ovr::stage::Button;
use luma_ovr::widget::{Key, Mods};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a held mouse button drags along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load {
    /// Files, text, pictures: anything one program hands to another.
    Item,
    /// A window by its title bar, or a tab that became one.
    Window(HWND),
}

/// A mouse button that is down, and where it went down.
pub struct Grip {
    button: Button,
    window: HWND,
    thread: u32,
}

fn thread_state(thread: u32) -> Option<GUITHREADINFO> {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(thread, &mut g) }.ok()?;
    Some(g)
}

/// The mouse shows that a window's edge is being pulled.
fn resizing() -> bool {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let shapes: [PCWSTR; 4] = [IDC_SIZEWE, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZENESW];
    unsafe { GetCursorInfo(&mut c) }.is_ok() && shapes.iter().any(|s| unsafe { LoadCursorW(None, *s) }.is_ok_and(|h| h == c.hCursor))
}

impl Grip {
    /// For a button about to be pressed at this spot.
    pub fn new(button: Button, at: (i32, i32)) -> Grip {
        let window = window::at(at);
        Grip { button, window, thread: unsafe { GetWindowThreadProcessId(window, None) } }
    }

    pub fn load(&self) -> Option<Load> {
        // The program may drag from another thread than the window's own. The
        // one that gets the keyboard is a good second guess.
        for g in [self.thread, 0].into_iter().filter_map(thread_state) {
            if g.flags.contains(GUI_INMOVESIZE) && !resizing() {
                return Some(Load::Window(g.hwndMoveSize));
            }
            // While Windows carries something between programs, a hidden
            // window of its own takes the mouse.
            if window::class(g.hwndCapture) == "CLIPBRDWNDCLASS" {
                return Some(Load::Item);
            }
        }
        // The picture that follows the mouse, for programs that differ.
        let picture = unsafe { FindWindowW(w!("SysDragImage"), None) };
        picture.is_ok_and(|p| unsafe { IsWindowVisible(p) }.as_bool()).then_some(Load::Item)
    }

    /// The program follows the mouse wherever it goes, so windows in the way
    /// do not matter.
    pub fn has_mouse(&self) -> bool {
        thread_state(self.thread).is_some_and(|g| !g.hwndCapture.is_invalid()) && self.load() != Some(Load::Item)
    }

    fn has_keyboard(&self) -> bool {
        let front = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) };
        self.thread != 0 && front == self.thread
    }

    pub fn release(&self) {
        mouse::button(self.button, false);
    }
}

/// Ends a drag without a drop. Escape does that in every program, but only
/// reaches the one with the keyboard. Failing that, things are let go of where
/// they were taken, which changes nothing.
pub struct PutBack {
    grip: Grip,
    since: Instant,
    escaped: bool,
}

const LISTENS: Duration = Duration::from_millis(30);
const SETTLED: Duration = Duration::from_millis(60);
const ENOUGH: Duration = Duration::from_millis(400);

impl PutBack {
    /// The mouse should be back where the button went down.
    pub fn new(grip: Grip) -> PutBack {
        if grip.load().is_some() && !grip.has_keyboard() {
            window::activate(grip.window);
        }
        PutBack { grip, since: Instant::now(), escaped: false }
    }

    /// Call often. True once the button is up.
    pub fn step(&mut self) -> bool {
        let (time, load) = (self.since.elapsed(), self.grip.load());
        if load.is_some() && !self.escaped && time > LISTENS && self.grip.has_keyboard() {
            typing::key(Key::Escape, Mods::default());
            self.escaped = true;
        }
        let done = load.is_none() && time > SETTLED || time > ENOUGH;
        if done {
            self.grip.release();
        }
        done
    }

    /// Lets go right now.
    pub fn finish(self) {
        self.grip.release();
    }
}

fn elevated(process: HANDLE) -> Option<bool> {
    let (mut token, mut e, mut len) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let got = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut len);
        let _ = CloseHandle(token);
        got.ok()?;
    }
    Some(e.TokenIsElevated != 0)
}

/// The window's program runs as administrator and this one does not. Windows
/// then lets nothing be dropped there.
pub fn refuses(window: HWND) -> bool {
    if elevated(unsafe { GetCurrentProcess() }) != Some(false) {
        return false;
    }
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    let Ok(p) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }) else { return false };
    // Not even allowed to ask is how it is with an administrator's program.
    let theirs = elevated(p).unwrap_or(true);
    unsafe {
        let _ = CloseHandle(p);
    }
    theirs
}

/// Two small programs to drag between, for tests: one gives a file or lets text
/// be selected, the other takes files. Their titles say what happened.
#[cfg(test)]
pub mod props {
    use super::*;
    use luma_ovr::config::Source;
    use std::cell::Cell;
    use std::process::{Child, Command, Stdio};
    use windows::core::{implement, Ref, Result, HSTRING};
    use windows::Win32::Foundation::{E_NOTIMPL, LPARAM, LRESULT, POINTL, WPARAM};
    use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::*;
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
    use windows::Win32::UI::Shell::*;

    /// Where the file lies on the window that gives, and where the text.
    pub const SPOT: ((i32, i32), (i32, i32)) = ((300, 150), (100, 150));
    /// With this title, the window that gives takes its time to start.
    pub const SLOW: &str = "gives slowly";
    const ROLE: &str = "LUMA_OVR_TEST_PROP";

    pub struct Prop {
        child: Child,
        pub window: HWND,
    }

    impl Prop {
        pub fn open(role: &str, (x, y): (i32, i32)) -> Prop {
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["drag::props::one_of_the_windows", "--exact", "--nocapture"])
                .env(ROLE, format!("{role},{x},{y}"))
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            for _ in 0..500 {
                std::thread::sleep(Duration::from_millis(20));
                if let Some(window) = window::of_process(child.id()).filter(|w| window::class(*w) == "LumaProp" && window::area(*w).is_some()) {
                    return Prop { child, window };
                }
            }
            panic!("the window that {role} never opened: {:?}", window::of_process(child.id()).map(window::class));
        }

        pub fn area(&mut self) -> [i32; 4] {
            let (w, ended) = (self.window, self.child.try_wait());
            let seen = unsafe { (IsWindow(Some(w)).as_bool(), IsIconic(w).as_bool(), IsWindowVisible(w).as_bool()) };
            window::area(w).unwrap_or_else(|| panic!("no window: open, minimised, visible {seen:?}, ended {ended:?}"))
        }

        pub fn process(&self) -> u32 {
            self.child.id()
        }

        pub fn title(&self) -> String {
            window::title(self.window)
        }

        pub fn rename(&self, to: &str) {
            unsafe { SetWindowTextW(self.window, &HSTRING::from(to)).unwrap() };
        }

        pub fn source(&self) -> Source {
            window::all().into_iter().find(|(w, _)| *w == self.window).unwrap().1
        }
    }

    impl Drop for Prop {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn say(w: HWND, words: String) {
        unsafe { SetWindowTextW(w, &HSTRING::from(words)).unwrap() };
    }

    thread_local!(static DOWN: Cell<Option<(i32, i32)>> = const { Cell::new(None) });

    fn give(w: HWND) -> Result<u32> {
        let file = std::env::temp_dir().join("props.txt");
        std::fs::write(&file, "a file to drag").unwrap();
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_path()), None)?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            Ok(SHDoDragDrop(Some(w), &data, None, DROPEFFECT_COPY)?.0)
        }
    }

    unsafe extern "system" fn gives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let at = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        match m {
            WM_LBUTTONDOWN => {
                DOWN.set(Some(at));
                SetCapture(w);
            }
            WM_MOUSEMOVE => {
                if let Some(from) = DOWN.get().filter(|f| (f.0 - at.0).abs() + (f.1 - at.1).abs() > 4) {
                    if from.0 > 200 {
                        DOWN.set(None);
                        let _ = ReleaseCapture();
                        if window::title(w) == SLOW {
                            std::thread::sleep(Duration::from_millis(1000));
                        }
                        let done = give(w);
                        say(w, done.map_or_else(|e| e.to_string(), |d| format!("gave {d}")));
                    }
                }
            }
            WM_LBUTTONUP => {
                if DOWN.take().is_some() {
                    let _ = ReleaseCapture();
                    say(w, "selected".into());
                }
            }
            _ => return DefWindowProcW(w, m, wp, lp),
        }
        LRESULT(0)
    }

    #[implement(IDropTarget)]
    struct Takes(HWND);

    impl IDropTarget_Impl for Takes_Impl {
        fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
            unsafe { *effect = DROPEFFECT_COPY };
            Ok(())
        }
        fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
            unsafe { *effect = DROPEFFECT_COPY };
            Ok(())
        }
        fn DragLeave(&self) -> Result<()> {
            Ok(())
        }
        fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
            let wanted = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            unsafe {
                let mut got = data.as_ref().ok_or(E_NOTIMPL)?.GetData(&wanted)?;
                let mut path = [0u16; 512];
                let len = DragQueryFileW(HDROP(got.u.hGlobal.0), 0, Some(&mut path)) as usize;
                ReleaseStgMedium(&mut got);
                let path = String::from_utf16_lossy(&path[..len]);
                say(self.0, format!("got {}", path.rsplit('\\').next().unwrap_or("")));
                *effect = DROPEFFECT_COPY;
            }
            Ok(())
        }
    }

    unsafe extern "system" fn takes(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        DefWindowProcW(w, m, wp, lp)
    }

    /// Does nothing by itself: `Prop::open` runs it as a program of its own.
    #[test]
    fn one_of_the_windows() {
        let Ok(role) = std::env::var(ROLE) else { return };
        let parts: Vec<&str> = role.split(',').collect();
        let (x, y) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
        unsafe {
            OleInitialize(None).unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(if parts[0] == "gives" { gives } else { takes }),
                lpszClassName: w!("LumaProp"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(6 as _),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("LumaProp"), &HSTRING::from(parts[0]), style, x, y, 420, 320, None, None, None, None).unwrap();
            if parts[0] == "takes" {
                let target: IDropTarget = Takes(w).into();
                RegisterDragDrop(w, &target).unwrap();
            }
            // Not for ever, should whoever opened it be gone.
            SetTimer(Some(w), 1, 120_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() && (m.message, m.hwnd, m.wParam.0) != (WM_TIMER, w, 1) {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
