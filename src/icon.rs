//! The icons of other programs, for the stars of Lumas and the list of windows.

use crate::window;
use luma_ovr::config::Source;
use luma_ovr::ui::star::Icon;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{HWND, PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};

/// Pixels along a side.
const SIDE: i32 = 128;
const RETRY: Duration = Duration::from_secs(5);

/// The number that Windows gives a store app's window.
const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };

#[derive(Default)]
pub struct Icons {
    known: HashMap<String, Icon>,
    asked: HashMap<String, Instant>,
    /// Windows may take long to find one, so a thread of its own asks.
    finder: Option<(Sender<Source>, Receiver<(String, Pixmap)>)>,
}

impl Icons {
    pub fn of(&mut self, source: &Source) -> Option<Icon> {
        if matches!(source, Source::Monitor(_)) {
            return None;
        }
        if let Some((_, found)) = &self.finder {
            self.known.extend(found.try_iter().map(|(name, p)| (name, Icon(Arc::new(p)))));
        }
        let name = source.program();
        if let Some(i) = self.known.get(&name) {
            return Some(i.clone());
        }
        if self.asked.get(&name).is_none_or(|t| t.elapsed() > RETRY) {
            self.asked.insert(name, Instant::now());
            let (ask, _) = self.finder.get_or_insert_with(find);
            let _ = ask.send(source.clone());
        }
        None
    }
}

fn find() -> (Sender<Source>, Receiver<(String, Pixmap)>) {
    let (ask, asked) = channel::<Source>();
    let (tell, told) = channel();
    std::thread::spawn(move || {
        // The parts of Windows that draw icons want this kind of thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for source in asked {
            let Some(w) = window::find(&source, &[]) else { continue };
            match of_window(w) {
                Ok(p) => {
                    if tell.send((source.program(), p)).is_err() {
                        return;
                    }
                }
                Err(e) => crate::log_once("icon", &format!("a program's icon could not be read: {e}")),
            }
        }
    });
    (ask, told)
}

fn of_window(w: HWND) -> Result<Pixmap> {
    let file = window::program_file(w).unwrap_or_default();
    // Store apps all run in a window of the same program.
    if file.to_lowercase().ends_with("applicationframehost.exe") {
        if let Ok(p) = app_id(w).and_then(|id| of_item(&format!("shell:AppsFolder\\{id}"))) {
            return Ok(p);
        }
    }
    of_item(&file)
}

fn app_id(w: HWND) -> Result<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(w)?;
        let value = store.GetValue(&APP_ID)?;
        let text = windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&value)?;
        let id = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        Ok(id)
    }
}

fn of_item(name: &str) -> Result<Pixmap> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(name), None)?;
        let map = item.GetImage(SIZE { cx: SIDE, cy: SIDE }, SIIGBF_ICONONLY)?;
        let picture = pixels(map);
        let _ = DeleteObject(map.into());
        picture.ok_or_else(|| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "no pixels"))
    }
}

fn pixels(map: HBITMAP) -> Option<Pixmap> {
    unsafe {
        let mut b = BITMAP::default();
        GetObjectW(map.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let mut p = Pixmap::new(u32::try_from(b.bmWidth).ok()?, b.bmHeight.unsigned_abs())?;
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: b.bmWidth,
            // Negative: from the top down.
            biHeight: -b.bmHeight.abs(),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let screen = GetDC(None);
        let rows = GetDIBits(screen, map, 0, p.height(), Some(p.data_mut().as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows == 0 {
            return None;
        }
        tidy(p.data_mut());
        Some(p)
    }
}

/// Blue, green, red to red, green, blue, with alpha the way the drawing code
/// has it. Old icons come without any alpha, others without it multiplied in.
fn tidy(data: &mut [u8]) {
    let solid = data.chunks(4).all(|p| p[3] == 0);
    let plain = data.chunks(4).any(|p| p[..3].iter().any(|c| *c > p[3]));
    for p in data.chunks_mut(4) {
        p.swap(0, 2);
        if solid {
            p[3] = 255;
        } else if plain {
            for c in 0..3 {
                p[c] = (p[c] as u16 * p[3] as u16 / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_icon_of_a_program() {
        let _alone = window::DESK.lock();
        window::stay_ready();
        let windows = std::env::var("windir").unwrap();
        let p = std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            of_item(&format!("{windows}\\explorer.exe")).unwrap()
        });
        let p = p.join().unwrap();
        assert_eq!((p.width(), p.height()), (SIDE as u32, SIDE as u32));
        let solid = p.pixels().iter().filter(|c| c.alpha() > 200).count();
        let colors: std::collections::HashSet<_> = p.pixels().iter().map(|c| (c.red(), c.green(), c.blue())).collect();
        println!("captured (icon): {solid} solid pixels in {} colors", colors.len());
        assert!(solid > 1000 && colors.len() > 20);
    }

    #[test]
    fn alpha_is_put_right() {
        let mut old = [10, 20, 30, 0];
        tidy(&mut old);
        assert_eq!(old, [30, 20, 10, 255]);
        let mut plain = [255, 0, 100, 128];
        tidy(&mut plain);
        assert_eq!(plain, [50, 0, 128, 128]);
        let mut good = [5, 6, 7, 9];
        tidy(&mut good);
        assert_eq!(good, [7, 6, 5, 9]);
    }
}
