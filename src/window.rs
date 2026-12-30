//! Finds other programs' windows, shows them and brings them to the front.

use crate::gfx::{Gfx, Target};
use luma_ovr::config::Source;
use std::time::{Duration, Instant};
use windows::core::{factory, h, Interface, Result, BOOL, PWSTR};
use windows::Foundation::Metadata::ApiInformation;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BOX, D3D11_TEXTURE2D_DESC};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn process(w: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(w, Some(&mut id)) };
    id
}

/// The full path of a window's program.
pub fn program_file(w: HWND) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process(w)).ok()?;
        let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        got.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..len as usize]))
}

fn program(w: HWND) -> Option<String> {
    program_file(w)?.rsplit('\\').next().map(String::from)
}

/// What its title bar says now.
pub fn title(w: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(w, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len])
}

/// The kind of window, by the name its program gave it.
pub fn class(w: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetClassNameW(w, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len])
}

fn describe(w: HWND) -> Option<Source> {
    Some(Source::Window { exe: program(w)?, class: class(w), title: title(w) })
}

/// Windows a person would recognise as such: visible, titled, and not a part
/// of the desktop or of another window.
fn is_real(w: HWND) -> bool {
    unsafe {
        // First, as asking one's own windows for anything can stall.
        if process(w) == GetCurrentProcessId() {
            return false;
        }
        let mut cloaked = 0u32;
        // Store apps keep invisible windows around that claim to be visible.
        let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        IsWindowVisible(w).as_bool()
            && cloaked == 0
            && GetWindowTextLengthW(w) > 0
            && GetWindow(w, GW_OWNER).map_or(true, |o| o.is_invalid())
            && GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
    }
}

/// Every open window, the most recently used first.
pub fn all() -> Vec<(HWND, Source)> {
    unsafe extern "system" fn add(w: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list.0 as *mut Vec<HWND>);
        list.push(w);
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut found as *mut _ as isize)) };
    let shell = |s: &Source| matches!(s, Source::Window { class, .. } if class == "Progman" || class == "Shell_TrayWnd");
    found.into_iter().filter(|w| is_real(*w)).filter_map(|w| Some((w, describe(w)?))).filter(|(_, s)| !shell(s)).collect()
}

/// The open window that `wanted` describes. Titles change, so any window of
/// the same program and kind will do if none has the same title.
pub fn find(wanted: &Source, taken: &[HWND]) -> Option<HWND> {
    let Source::Window { exe, class, title } = wanted else { return None };
    let alike: Vec<_> = all()
        .into_iter()
        .filter(|(w, _)| !taken.contains(w))
        .filter_map(|(w, s)| match s {
            Source::Window { exe: e, class: c, title: t } if e == *exe && c == *class => Some((w, t)),
            _ => None,
        })
        .collect();
    alike.iter().find(|(_, t)| t == title).or(alike.first()).map(|(w, _)| *w)
}

pub struct WindowCapture {
    pub window: HWND,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    pub target: Option<Target>,
}

impl WindowCapture {
    pub fn new(gfx: &Gfx, window: HWND) -> Result<WindowCapture> {
        unsafe {
            if IsIconic(window).as_bool() {
                // A minimised window has no picture. Bring it back without
                // taking the keyboard away from what is in front.
                let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
            }
            let dxgi: IDXGIDevice = gfx.device.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)?;
            let size = at_least_one(item.Size()?);
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            // Windows 11 can leave out the yellow frame; Windows 10 insists on it.
            let class = h!("Windows.Graphics.Capture.GraphicsCaptureSession");
            if ApiInformation::IsPropertyPresent(class, h!("IsBorderRequired")).unwrap_or(false) {
                let _ = session.SetIsBorderRequired(false);
            }
            session.StartCapture()?;
            Ok(WindowCapture { window, device, pool, session, pool_size: size, target: None })
        }
    }

    pub fn open(&self) -> bool {
        unsafe { IsWindow(Some(self.window)) }.as_bool()
    }

    /// Fetches the newest picture. True if `target` changed.
    pub fn update(&mut self, gfx: &Gfx) -> Result<bool> {
        let mut newest = None;
        // No frame waiting is reported as an error without a code.
        while let Ok(f) = self.pool.TryGetNextFrame() {
            newest = Some(f);
        }
        let Some(frame) = newest else { return Ok(false) };
        let content = at_least_one(frame.ContentSize()?);
        unsafe {
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let texture: ID3D11Texture2D = access.GetInterface()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut d);
            let size = (d.Width.min(content.Width as u32), d.Height.min(content.Height as u32));
            if self.target.as_ref().is_none_or(|t| t.size != size) {
                self.target = Some(gfx.target(size)?);
            }
            if let Some(target) = &self.target {
                if size == (d.Width, d.Height) {
                    gfx.compose(target, &texture, 0)?;
                } else {
                    // While it is being resized the picture has a blank edge.
                    let cut = gfx.source(size, DXGI_FORMAT_B8G8R8A8_UNORM, None)?;
                    let part = D3D11_BOX { left: 0, top: 0, front: 0, right: size.0, bottom: size.1, back: 1 };
                    gfx.ctx.CopySubresourceRegion(&cut.texture, 0, 0, 0, 0, &texture, 0, Some(&part));
                    gfx.compose(target, &cut.texture, 0)?;
                }
                gfx.finish();
            }
        }
        drop(frame);
        if content != self.pool_size {
            self.pool.Recreate(&self.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, content)?;
            self.pool_size = content;
        }
        Ok(true)
    }
}

impl Drop for WindowCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn at_least_one(s: SizeInt32) -> SizeInt32 {
    SizeInt32 { Width: s.Width.max(1), Height: s.Height.max(1) }
}

/// Left, top, width, height on the virtual desktop, as captured.
pub fn area(w: HWND) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.ok()?;
    let minimised = unsafe { IsIconic(w) }.as_bool();
    (!minimised && r.right > r.left && r.bottom > r.top).then_some([r.left, r.top, r.right - r.left, r.bottom - r.top])
}

/// How much larger than normal Windows draws things.
pub fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// The window the mouse would reach at a spot.
pub fn at((x, y): (i32, i32)) -> HWND {
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }
}

/// Whether the mouse would reach this window, or a menu of it, at that spot.
pub fn uncovered(w: HWND, x: i32, y: i32) -> bool {
    let top = at((x, y));
    top == w || !top.is_invalid() && process(top) == process(w) && !is_real(top)
}

/// Brings a window above the others. The click that follows makes it active.
pub fn raise(w: HWND) {
    unsafe {
        // Asking a frozen program to move would freeze this one too.
        if IsHungAppWindow(w).as_bool() {
            return;
        }
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        if GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
            return;
        }
        // Windows only lets the active program put windows in front, but lets
        // anyone pin a window on top. Unpinned again, it stays in front.
        for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
            let _ = SetWindowPos(w, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// The main window of a running program: the one used last, if it has several.
pub fn of_process(id: u32) -> Option<HWND> {
    all().into_iter().map(|(w, _)| w).find(|w| process(*w) == id)
}

/// Makes a window the one that gets the keyboard. Windows may refuse, and it
/// takes a moment, so look at the foreground window afterwards.
pub fn activate(w: HWND) {
    unsafe {
        if IsHungAppWindow(w).as_bool() {
            return;
        }
        if IsIconic(w).as_bool() {
            let _ = ShowWindowAsync(w, SW_RESTORE);
        }
        // Only the program that made the last input may do this. An empty
        // mouse movement makes that us.
        crate::mouse::nudge();
        let _ = SetForegroundWindow(w);
    }
}

/// Gives the keyboard to the window that someone opens as a Luma, and back.
#[derive(Default)]
pub struct Focus {
    /// The window that should get it, until when, and when to ask again.
    wanted: Option<(HWND, Instant, Instant)>,
    /// Whose it was before the first Luma, and those that got it since.
    before: Option<HWND>,
    given: Vec<HWND>,
}

impl Focus {
    pub fn give(&mut self, w: HWND) {
        let now = unsafe { GetForegroundWindow() };
        if self.given.is_empty() {
            self.before = (!now.is_invalid()).then_some(now);
        }
        if !self.given.contains(&w) {
            self.given.push(w);
        }
        self.want(w);
    }

    pub fn hand_on(&mut self, next: Option<HWND>) {
        let now = unsafe { GetForegroundWindow() };
        let ours = self.wanted.take().is_some() || self.given.contains(&now);
        if next.is_none() {
            self.given.clear();
        }
        let to = next.or_else(|| self.before.take());
        if let Some(w) = to.filter(|w| ours && unsafe { IsWindow(Some(*w)) }.as_bool()) {
            self.want(w);
        }
    }

    fn want(&mut self, w: HWND) {
        let now = Instant::now();
        self.wanted = Some((w, now + Duration::from_millis(1200), now));
    }

    /// Windows sometimes needs to be asked more than once. Call every frame.
    pub fn tick(&mut self) {
        let Some((w, until, next)) = self.wanted else { return };
        let now = Instant::now();
        if now < next {
            return;
        }
        if unsafe { GetForegroundWindow() } == w {
            self.wanted = None;
        } else if now > until {
            crate::log_once("focus", "Windows did not let a Luma's window have the keyboard");
            self.wanted = None;
        } else {
            activate(w);
            self.wanted = Some((w, until, now + Duration::from_millis(300)));
        }
    }
}

/// Tests that move windows about take turns.
#[cfg(test)]
pub static DESK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What `main` does with `RoInitialize`, but for the whole test program:
/// Windows would otherwise clean up when the thread of one test ends, while
/// the next still uses what was found.
#[cfg(test)]
pub fn stay_ready() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| drop(unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    fn pump() {
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    fn open(x: i32) -> HWND {
        // Any ready-made kind that the mouse can hit.
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!("Test"), style, x, 100, 400, 300, None, None, None, None) }.unwrap()
    }

    /// Takes the keyboard, so it runs on build machines only.
    #[test]
    fn the_keyboard_goes_to_a_luma_and_back() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let _alone = DESK.lock();
        stay_ready();
        let [game, one, two] = [100, 150, 200].map(open);
        let mut f = Focus::default();
        let goes_to = |f: &mut Focus, w: HWND| {
            let since = Instant::now();
            while unsafe { GetForegroundWindow() } != w || f.wanted.is_some() {
                assert!(since.elapsed() < Duration::from_secs(5), "the keyboard did not get there");
                f.tick();
                pump();
            }
        };
        f.want(game);
        goes_to(&mut f, game);
        f.give(one);
        goes_to(&mut f, one);
        f.give(two);
        goes_to(&mut f, two);
        f.hand_on(Some(one));
        goes_to(&mut f, one);
        f.hand_on(None);
        goes_to(&mut f, game);
        // Someone went elsewhere by themselves: that stays.
        f.give(one);
        goes_to(&mut f, one);
        f.want(two);
        goes_to(&mut f, two);
        f.hand_on(None);
        assert!(f.wanted.is_none());
        println!("captured (focus): the keyboard went to each window and back");
        for w in [game, one, two] {
            unsafe { DestroyWindow(w) }.unwrap();
        }
    }

    #[test]
    fn a_real_window_is_captured_and_brought_to_the_front() {
        let _alone = DESK.lock();
        stay_ready();
        let (below, above) = (open(100), open(150));
        (0..20).for_each(|_| pump());
        raise(above);
        let [x, y, w, h] = area(below).unwrap();
        assert!(w > 300 && h > 200, "{w} {h}");
        let top = || unsafe { GetAncestor(WindowFromPoint(POINT { x: x + w / 2, y: y + h / 2 }), GA_ROOT) };
        assert_eq!(top(), above, "{:?}", describe(top()));
        raise(below);
        assert_eq!(top(), below);
        assert!(uncovered(below, x + w / 2, y + h / 2));

        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            println!("this Windows cannot capture windows, so that was not checked");
            return;
        }
        let g = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let mut c = WindowCapture::new(&g, below).unwrap();
        let got = (0..300).any(|_| {
            pump();
            c.update(&g).unwrap()
        });
        assert!(got, "no picture arrived");
        let t = c.target.as_ref().unwrap();
        assert!(t.size.0.abs_diff(w as u32) < 4 && t.size.1.abs_diff(h as u32) < 4, "{:?} for {w}x{h}", t.size);
        let px = g.read(t).unwrap();
        assert!(px.chunks(4).any(|p| p[..3] != [0, 0, 0]), "the picture is black");
        println!("captured {:?}", t.size);
        unsafe {
            DestroyWindow(below).unwrap();
            DestroyWindow(above).unwrap();
        }
        assert!(!c.open());
    }
}
