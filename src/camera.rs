//! Takes pictures of what the headset shows: draws the frame between the
//! hands, reads SteamVR's finished image and saves the part inside.

use crate::gfx::{Gfx, Target};
use crate::vr::{lay_beam, Input, Overlay, Vr};
use glam::{Quat, Vec2, Vec3};
use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use luma_ovr::config::Config;
use luma_ovr::photo::{pixels, window, Event, Frame, Framer, Hand};
use luma_ovr::space::Pose;
use luma_ovr::stage::HandInput;
use luma_ovr::widget::Device;
use luma_ovr::ui::photo::{self as art, Hint};
use luma_ovr::ui::Theme;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D, D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_TEXTURE2D_DESC};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Frames to wait after hiding the frame, so that it is not in the picture.
const CLEAR: u32 = 4;
const HINT_WIDTH: f32 = 0.2;
/// The finished picture shrinks to this and stays for a moment.
const PRINT_WIDTH: f32 = 0.26;
const PRINT_SECONDS: f32 = 2.6;
const FADE: f32 = 0.4;

/// The start of SteamVR's compositor table, up to the calls used here. The
/// order comes from `VR_IVRCompositor_FnTable` in openvr_capi.h.
#[repr(C)]
pub struct CompositorTable {
    pub unused: [usize; 35],
    pub get_mirror: Option<unsafe extern "C" fn(i32, *mut c_void, *mut *mut c_void) -> i32>,
    pub release_mirror: Option<unsafe extern "C" fn(*mut c_void)>,
}
const COMPOSITOR: &CStr = c"IVRCompositor_029";

/// SteamVR's own picture of one eye: the game with every overlay on top.
/// Must be dropped before the connection to SteamVR.
pub struct Mirror {
    api: &'static CompositorTable,
    view: *mut c_void,
}

impl Mirror {
    pub fn open(vr: &Vr, gfx: &Gfx, left: bool) -> Result<Mirror, String> {
        let table = vr.interface(COMPOSITOR).ok_or("this version of SteamVR is too old to take pictures")?;
        let api = unsafe { &*(table as *const CompositorTable) };
        let mut view = std::ptr::null_mut();
        let get = api.get_mirror.ok_or("SteamVR has no mirror picture")?;
        let e = unsafe { get(if left { 0 } else { 1 }, gfx.device.as_raw(), &mut view) };
        if e != 0 || view.is_null() {
            return Err(format!("GetMirrorTextureD3D11 failed with SteamVR compositor error {e}"));
        }
        Ok(Mirror { api, view })
    }

    /// The view, its size, and whether reading it gives light.
    pub fn look(&self) -> Result<(ID3D11ShaderResourceView, (u32, u32), bool), String> {
        let text = |e: windows::core::Error| e.to_string();
        unsafe {
            let view = ID3D11ShaderResourceView::from_raw_borrowed(&self.view).ok_or("no mirror picture")?;
            let (mut v, mut t) = (D3D11_SHADER_RESOURCE_VIEW_DESC::default(), D3D11_TEXTURE2D_DESC::default());
            view.GetDesc(&mut v);
            view.GetResource().and_then(|r| r.cast::<ID3D11Texture2D>()).map_err(text)?.GetDesc(&mut t);
            let light = [DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R11G11B10_FLOAT];
            Ok((view.clone(), (t.Width, t.Height), light.contains(&v.Format)))
        }
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        if let Some(release) = self.api.release_mirror {
            unsafe { release(self.view) };
        }
    }
}

struct Print {
    /// Kept for as long as SteamVR shows it. None if the picture failed.
    picture: Option<Target>,
    from: Frame,
    age: f32,
}

pub struct Camera {
    framer: Framer,
    mirror: Option<Mirror>,
    corners: [Overlay; 4],
    sides: [Overlay; 4],
    hint: Overlay,
    print: Overlay,
    printed: Option<Print>,
    /// A picture about to be taken, and frames left until then.
    shot: Option<(Frame, u32)>,
    /// Each says whether the picture was also copied.
    saving: Vec<JoinHandle<Result<bool, String>>>,
    taken: u32,
    theme: Option<Theme>,
    hinted: Option<(Hint, Theme)>,
}

impl Camera {
    pub fn new(vr: &Vr) -> Result<Camera, String> {
        // Over everything the app itself numbers.
        let make = |name: &str, sort: u32| {
            let o = vr.create_overlay(&format!("luma-ovr.photo.{name}"), "Luma OVR camera")?;
            o.sort(100 + sort);
            Ok::<_, String>(o)
        };
        let corners = [make("corner0", 31)?, make("corner1", 31)?, make("corner2", 31)?, make("corner3", 31)?];
        let sides = [make("side0", 30)?, make("side1", 30)?, make("side2", 30)?, make("side3", 30)?];
        for s in &sides {
            s.picture(&art::side())?;
        }
        Ok(Camera {
            framer: Framer::default(),
            mirror: None,
            corners,
            sides,
            hint: make("hint", 32)?,
            print: make("print", 29)?,
            printed: None,
            shot: None,
            saving: Vec::new(),
            taken: 0,
            theme: None,
            hinted: None,
        })
    }

    /// While this is true the camera needs both hands and their buttons.
    pub fn busy(&self) -> bool {
        self.framer.busy() || self.shot.is_some()
    }

    /// Opens a frame as soon as both hands are up.
    pub fn arm(&mut self) {
        self.shot = None;
        self.framer.arm();
    }

    /// Puts everything away, for when SteamVR's dashboard is open.
    pub fn pause(&mut self) {
        // A picture asked for from the dashboard waits until that closes.
        if self.framer.frame().is_some() || !self.framer.armed() {
            self.framer.close();
        }
        self.shot = None;
        self.mirror = None;
        self.printed = None;
        self.show_frame(false);
        self.hint.show(false);
        self.print.show(false);
    }

    /// One frame. `free` is false while a hand is holding something else.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, vr: &Vr, gfx: &Gfx, input: &Input, hands: &[HandInput; 2], devices: &[Device], head: Pose, free: bool, config: &Config, dt: f32) {
        if let Some((frame, left)) = self.shot {
            if left > 0 {
                self.shot = Some((frame, left - 1));
                return;
            }
            self.shot = None;
            if let Err(e) = self.take(vr, gfx, frame, head, config) {
                crate::log(&format!("picture: {e}"));
                self.printed = Some(Print { picture: None, from: frame, age: 0.0 });
                self.say(Hint::Failed, config.theme);
            }
            self.mirror = None;
            return;
        }

        let eye = vr.eye(head, config.photo_left_eye);
        let palm = |i: usize| {
            let controller = devices.iter().find(|d| d.id == ["left", "right"][i])?.pose?;
            Some(input.palm(i)?.seen_from(controller))
        };
        let seen = [0, 1].map(|i| (hands[i], palm(i))).map(|(h, palm)| Hand { pose: h.aim, palm, fingers: h.fingers, shutter: h.click, cancel: h.right || h.middle });
        match self.framer.update(head, eye.pose, &seen, config.photo_gesture && free, dt) {
            Some(Event::Opened) => {
                self.printed = None;
                // To find out why, if it opens when nobody meant it to.
                let how = if self.framer.armed() { "the button" } else { "the hands" };
                crate::log(&format!("picture frame opened by {how}, fingers {:.1?}", seen.map(|h| h.fingers)));
                // Opened now so that SteamVR has filled it by the time it is needed.
                match Mirror::open(vr, gfx, config.photo_left_eye) {
                    Ok(m) => self.mirror = Some(m),
                    Err(e) => crate::log(&format!("picture: {e}")),
                }
                (0..2).for_each(|i| input.buzz(i, 0.4));
            }
            Some(Event::Closed) => self.mirror = None,
            Some(Event::Snap(frame)) => {
                (0..2).for_each(|i| input.buzz(i, 1.0));
                // To check the hands against the frame if it seems to be off.
                let turned = |v: Vec3| head.rot.inverse() * v;
                let palms = seen.map(|h| h.palm.map(|p| turned(p.normal)));
                crate::log(&format!("frame faces {:?} from the head, palms {palms:?}", turned(frame.pose.rot * Vec3::Z)));
                self.show_frame(false);
                self.hint.show(false);
                self.print.show(false);
                self.shot = Some((frame, CLEAR));
                return;
            }
            None => {}
        }
        if self.theme != Some(config.theme) {
            let picture = art::corner(&config.theme);
            self.theme = self.corners.iter().all(|c| c.picture(&picture).is_ok()).then_some(config.theme);
        }
        match self.framer.frame() {
            Some(f) => {
                self.draw_frame(f, eye.pose.pos);
                self.say(Hint::PullTrigger, config.theme);
                self.hang_hint(f.pose, f.size.y, 1.0);
            }
            None if self.framer.armed() => {
                self.show_frame(false);
                self.say(Hint::RaiseHands, config.theme);
                self.hang_hint(Pose::in_front_of(head, 0.7), 0.2, 1.0);
            }
            None => {
                self.show_frame(false);
                self.draw_print(config.theme, dt);
            }
        }
        self.print.show(self.printed.as_ref().is_some_and(|p| p.picture.is_some()) && !self.busy());
        self.hint.show(self.busy() || self.printed.is_some());
    }

    /// Cuts the frame out of SteamVR's picture, shows it and saves it.
    fn take(&mut self, vr: &Vr, gfx: &Gfx, frame: Frame, head: Pose, config: &Config) -> Result<(), String> {
        let text = |e: windows::core::Error| e.to_string();
        let mirror = self.mirror.as_ref().ok_or("SteamVR gave no picture")?;
        let (view, size, light) = mirror.look()?;
        let eye = vr.eye(head, config.photo_left_eye);
        let part = window(frame, eye).ok_or("the frame was out of view")?;
        // Things keep their proportions when the frame is turned aside.
        let frame = Frame { size: frame.seen_size(eye.pose.pos), ..frame };
        let photo = gfx.target(pixels(&part, size, frame.size)).map_err(text)?;
        gfx.develop(&photo, &view, &part, light);
        let data = gfx.read(&photo).map_err(text)?;
        crate::log(&format!("picture of {:?} from a view of {size:?}, light {light}", photo.size));

        let picture = gfx.print(&photo, 1024).map_err(text)?;
        self.print.texture(picture.raw())?;
        self.printed = Some(Print { picture: Some(picture), from: frame, age: 0.0 });
        let (folder, size) = (config.photo_folder.clone(), photo.size);
        // Packing a large picture takes too long for one frame.
        self.taken += 1;
        let copy = config.photo_copy.then_some(self.taken);
        self.saving.push(std::thread::spawn(move || save(&folder, size, data, copy)));
        self.say(if config.photo_copy { Hint::Copied } else { Hint::Saved }, config.theme);
        Ok(())
    }

    /// The finished picture shrinks out of the way, then fades.
    fn draw_print(&mut self, theme: Theme, dt: f32) {
        while let Some(i) = self.saving.iter().position(|s| s.is_finished()) {
            match self.saving.swap_remove(i).join().unwrap_or_else(|_| Err("saving crashed".into())) {
                Ok(true) => {}
                Ok(false) => self.say(Hint::Saved, theme),
                Err(e) => {
                    crate::log(&format!("picture was not saved: {e}"));
                    self.say(Hint::Failed, theme);
                }
            }
        }
        let Some(p) = &mut self.printed else { return };
        p.age += dt;
        if p.age > PRINT_SECONDS {
            self.printed = None;
            return;
        }
        let t = 1.0 - (-p.age / 0.12).exp();
        let end = p.from.size * (PRINT_WIDTH / p.from.size.max_element()).min(1.0);
        let size = p.from.size.lerp(end, t);
        let (pose, fade) = (p.from.pose, ((PRINT_SECONDS - p.age) / FADE).min(1.0));
        self.print.width(size.x);
        self.print.place(pose);
        self.print.opacity(fade);
        self.hang_hint(pose, size.y, fade);
    }

    fn say(&mut self, hint: Hint, theme: Theme) {
        if self.hinted != Some((hint, theme)) && self.hint.picture(&art::hint(hint, &theme)).is_ok() {
            self.hinted = Some((hint, theme));
        }
    }

    /// Puts the hint under something `height` metres tall.
    fn hang_hint(&self, over: Pose, height: f32, opacity: f32) {
        self.hint.width(HINT_WIDTH);
        self.hint.opacity(opacity);
        self.hint.place(over.offset(Vec3::new(0.0, -height / 2.0 - 0.03, 0.0)));
    }

    fn draw_frame(&self, f: Frame, eye: Vec3) {
        let side = (f.size.min_element() * 0.45).clamp(0.02, 0.05);
        let inset = side * (0.5 - art::CORNER_INSET / art::CORNER as f32);
        let spots = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        for (i, uv) in spots.into_iter().enumerate() {
            let turned = Pose { pos: f.at(uv), rot: f.pose.rot * Quat::from_rotation_z(-(i as f32) * std::f32::consts::FRAC_PI_2) };
            self.corners[i].width(side);
            self.corners[i].place(turned.offset(Vec3::new(inset, -inset, 0.001)));
            // The sides run between the corner pieces, not under them.
            let (a, b) = (f.at(uv), f.at(spots[(i + 1) % 4]));
            let along = (b - a).normalize_or_zero() * side * 0.9;
            lay_beam(&self.sides[i], a + along, b - along, eye, 0.002);
        }
        self.show_frame(true);
    }

    fn show_frame(&self, on: bool) {
        self.corners.iter().chain(&self.sides).for_each(|o| o.show(on));
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // Let a picture that is still being written finish.
        for s in self.saving.drain(..) {
            let _ = s.join();
        }
    }
}

/// Writes the picture's file, and copies it if it has a number to `copy` under.
/// Returns whether it was copied.
fn save(folder: &str, (w, h): (u32, u32), data: Vec<u8>, copy: Option<u32>) -> Result<bool, String> {
    let size = tiny_skia::IntSize::from_wh(w, h).ok_or("empty picture")?;
    let picture = tiny_skia::Pixmap::from_vec(data, size).ok_or("wrong picture size")?;
    let png = picture.encode_png().map_err(|e| e.to_string())?;
    // First, so that it is there even if the disk is full.
    let copied = copy.is_some_and(|order| crate::clip::copy_picture(order, (w, h), picture.data(), &png));
    if copy.is_some() && !copied {
        crate::log("picture: the clipboard could not be used");
    }
    let folder = if folder.is_empty() { usual(&pictures()?) } else { PathBuf::from(folder) };
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let file = free_name(&folder);
    std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(copied)
}

/// Where pictures go unless told otherwise. The folder from when the app was
/// called VR Overlay gets the new name, so that they all stay together.
fn usual(pictures: &Path) -> PathBuf {
    let (old, new) = (pictures.join("VR Overlay"), pictures.join("Luma OVR"));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
    new
}

fn free_name(folder: &Path) -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let name = format!("VR {:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let mut file = folder.join(format!("{name}.png"));
    let mut n = 2;
    while file.exists() {
        file = folder.join(format!("{name} ({n}).png"));
        n += 1;
    }
    file
}

fn pictures() -> Result<PathBuf, String> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).map_err(|e| e.to_string())?;
        let path = p.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(p.0 as _));
        path.map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_saved_without_overwriting_each_other() {
        assert!(pictures().is_ok());
        let dir = std::env::temp_dir().join(format!("luma-ovr-photos-{}", std::process::id()));
        for _ in 0..3 {
            save(&dir.to_string_lossy(), (2, 1), vec![200, 100, 50, 255, 0, 0, 0, 255], None).unwrap();
        }
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files.len(), 3);
        let p = tiny_skia::Pixmap::load_png(&files[0]).unwrap();
        assert_eq!(p.data(), [200, 100, 50, 255, 0, 0, 0, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn earlier_pictures_move_along_with_the_name() {
        let dir = std::env::temp_dir().join(format!("luma-ovr-usual-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("VR Overlay")).unwrap();
        std::fs::write(dir.join("VR Overlay/a.png"), "a").unwrap();
        assert!(usual(&dir).join("a.png").is_file() && !dir.join("VR Overlay").exists());
        // With both there, neither is touched.
        std::fs::create_dir_all(dir.join("VR Overlay")).unwrap();
        assert!(usual(&dir).join("a.png").is_file() && dir.join("VR Overlay").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
