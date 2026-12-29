//! A thin, safe layer over the parts of SteamVR the app uses.

use crate::openvr_sys::{self as sys, EVRInputError, EVROverlayError, VROverlayFlags};
use glam::{Vec2, Vec3};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::time::Instant;
use sys::ETrackedDeviceProperty as Prop;
use luma_ovr::photo::Palm;
use luma_ovr::space::Pose;
use luma_ovr::stage::{HandInput, Shown, Tab};
use luma_ovr::widget::{tracker_label, Device};

/// Positions are kept in the tracking system's own room coordinates. Those do
/// not change when the play space is recentred or dragged, so screens stay put.
const ROOM: sys::ETrackingUniverseOrigin::Type = sys::ETrackingUniverseOrigin::ETrackingUniverseOrigin_TrackingUniverseRawAndUncalibrated;

const DEVICES: usize = 64;
/// Still the app's first name. SteamVR remembers by it whether to start the
/// app, and nobody gets to see it.
const APP_KEY: &str = "aiexadia.vr-overlay";

pub type Handle = u64;

/// Calls a function from one of the SteamVR tables.
macro_rules! call {
    ($table:expr, $f:ident $(, $arg:expr)*) => {
        ($table.$f.expect("SteamVR interface is complete"))($($arg),*)
    };
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("nul bytes were removed")
}

fn rows(p: Pose) -> sys::HmdMatrix34_t {
    sys::HmdMatrix34_t { m: p.to_rows() }
}

#[derive(Debug)]
pub enum StartError {
    /// SteamVR is not running yet.
    NotRunning,
    Other(String),
}

pub struct Vr {
    lib: libloading::Library,
    system: &'static sys::VR_IVRSystem_FnTable,
    overlay: &'static sys::VR_IVROverlay_FnTable,
    input: &'static sys::VR_IVRInput_FnTable,
    settings: &'static sys::VR_IVRSettings_FnTable,
    apps: &'static sys::VR_IVRApplications_FnTable,
    restore_priority: bool,
    /// Devices by their number in SteamVR, without their poses.
    known: Vec<(usize, Device)>,
    looked_at: Option<Instant>,
}

impl Vr {
    pub fn start(dll: &Path) -> Result<Vr, StartError> {
        type Init = unsafe extern "C" fn(*mut i32, i32) -> isize;
        type Get = unsafe extern "C" fn(*const c_char, *mut i32) -> isize;
        type Describe = unsafe extern "C" fn(i32) -> *const c_char;
        let other = |e: String| StartError::Other(e);
        unsafe {
            let lib = libloading::Library::new(dll).map_err(|e| other(format!("openvr_api.dll could not be loaded: {e}")))?;
            let init: Init = *lib.get(b"VR_InitInternal\0").map_err(|e| other(e.to_string()))?;
            let get: Get = *lib.get(b"VR_GetGenericInterface\0").map_err(|e| other(e.to_string()))?;
            let describe: Describe = *lib.get(b"VR_GetVRInitErrorAsEnglishDescription\0").map_err(|e| other(e.to_string()))?;
            let mut err = 0;
            // A background app connects only if SteamVR is already up, and never starts it.
            init(&mut err, sys::EVRApplicationType::EVRApplicationType_VRApplication_Background);
            if err == sys::EVRInitError::EVRInitError_VRInitError_Init_NoServerForBackgroundApp {
                return Err(StartError::NotRunning);
            }
            if err == 0 {
                shutdown(&lib);
                init(&mut err, sys::EVRApplicationType::EVRApplicationType_VRApplication_Overlay);
            }
            if err != 0 {
                return Err(other(CStr::from_ptr(describe(err)).to_string_lossy().into_owned()));
            }
            let table = |version: &[u8]| -> Result<isize, StartError> {
                let version = CStr::from_bytes_with_nul(version).expect("version strings end in nul").to_string_lossy();
                let mut err = 0;
                let p = get(c(&format!("FnTable:{version}")).as_ptr(), &mut err);
                if p == 0 || err != 0 {
                    shutdown(&lib);
                    return Err(other(format!("This version of SteamVR is too old ({version} is missing). Update SteamVR and try again.")));
                }
                Ok(p)
            };
            Ok(Vr {
                system: &*(table(sys::IVRSystem_Version)? as *const _),
                overlay: &*(table(sys::IVROverlay_Version)? as *const _),
                input: &*(table(sys::IVRInput_Version)? as *const _),
                settings: &*(table(sys::IVRSettings_Version)? as *const _),
                apps: &*(table(sys::IVRApplications_Version)? as *const _),
                lib,
                restore_priority: false,
                known: Vec::new(),
                looked_at: None,
            })
        }
    }

    /// Lets a pointed-at screen take the trigger away from the game. SteamVR
    /// has this off by default; it is put back when the app closes.
    pub fn take_input_priority(&mut self) {
        let (section, key) = (c("steamvr"), c("globalActionSetPriority"));
        unsafe {
            let mut err = 0;
            let on = call!(self.settings, GetBool, section.as_ptr() as _, key.as_ptr() as _, &mut err);
            if !on {
                call!(self.settings, SetBool, section.as_ptr() as _, key.as_ptr() as _, true, &mut err);
                self.restore_priority = err == 0;
            }
        }
    }

    /// Which graphics adapter the headset is plugged into.
    pub fn adapter(&self) -> u32 {
        let mut index = -1;
        unsafe { call!(self.system, GetDXGIOutputInfo, &mut index) };
        index.max(0) as u32
    }

    /// The eye pictures are taken from, for a head at `head`.
    pub fn eye(&self, head: Pose, left: bool) -> luma_ovr::photo::Eye {
        let eye = if left { sys::EVREye::EVREye_Eye_Left } else { sys::EVREye::EVREye_Eye_Right };
        unsafe {
            let at = call!(self.system, GetEyeToHeadTransform, eye);
            let p = call!(self.system, GetProjectionMatrix, eye, 0.05, 100.0);
            luma_ovr::photo::Eye { pose: head.then(Pose::from_rows(&at.m)), projection: glam::Mat4::from_cols_array_2d(&p.m).transpose() }
        }
    }

    /// Looks up a SteamVR interface that the app can do without.
    pub fn interface(&self, version: &CStr) -> Option<*const c_void> {
        #[cfg(test)]
        if let Some(p) = fake::compositor() {
            return Some(p);
        }
        type Get = unsafe extern "C" fn(*const c_char, *mut i32) -> isize;
        let mut err = 0;
        let p = unsafe {
            let get: Get = *self.lib.get(b"VR_GetGenericInterface\0").ok()?;
            get(c(&format!("FnTable:{}", version.to_string_lossy())).as_ptr(), &mut err)
        };
        (p != 0 && err == 0).then_some(p as *const c_void)
    }

    /// Where everything will be when the next frame reaches the eyes.
    fn poses(&self) -> [sys::TrackedDevicePose_t; DEVICES] {
        unsafe {
            let float = |p| {
                let mut err = 0;
                let v = call!(self.system, GetFloatTrackedDeviceProperty, 0, p, &mut err);
                if err == 0 { v } else { 0.0 }
            };
            let rate = float(Prop::ETrackedDeviceProperty_Prop_DisplayFrequency_Float).max(60.0);
            let delay = float(Prop::ETrackedDeviceProperty_Prop_SecondsFromVsyncToPhotons_Float);
            let (mut since, mut frame) = (0.0, 0);
            call!(self.system, GetTimeSinceLastVsync, &mut since, &mut frame);
            let ahead = (1.0 / rate - since + delay).clamp(0.0, 0.05);
            let mut p: [sys::TrackedDevicePose_t; DEVICES] = std::mem::zeroed();
            call!(self.system, GetDeviceToAbsoluteTrackingPose, ROOM, ahead, p.as_mut_ptr(), DEVICES as u32);
            p
        }
    }

    /// The head, and every controller and tracker that is on.
    pub fn tracked(&mut self) -> (Option<Pose>, Vec<Device>) {
        if self.looked_at.is_none_or(|t| t.elapsed().as_millis() > 1000) {
            self.known = self.look_for_devices();
            self.looked_at = Some(Instant::now());
        }
        let poses = self.poses();
        let pose = |i: usize| poses[i].bPoseIsValid.then(|| Pose::from_rows(&poses[i].mDeviceToAbsoluteTracking.m));
        (pose(0), self.known.iter().map(|(i, d)| Device { pose: pose(*i), ..d.clone() }).collect())
    }

    /// Names and batteries change slowly and are asked for once a second.
    fn look_for_devices(&self) -> Vec<(usize, Device)> {
        use sys::{ETrackedControllerRole as Role, ETrackedDeviceClass as Class};
        let text = |i: u32, p| unsafe {
            let (mut buf, mut err) = ([0u8; 256], 0);
            call!(self.system, GetStringTrackedDeviceProperty, i, p, buf.as_mut_ptr() as _, buf.len() as u32, &mut err);
            CStr::from_bytes_until_nul(&buf).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        };
        let mut found = Vec::new();
        let mut nameless = 0;
        for i in 1..DEVICES as u32 {
            let (on, class, role) = unsafe {
                (
                    call!(self.system, IsTrackedDeviceConnected, i),
                    call!(self.system, GetTrackedDeviceClass, i),
                    call!(self.system, GetControllerRoleForTrackedDeviceIndex, i),
                )
            };
            let (id, label) = match (class, role) {
                _ if !on => continue,
                (_, Role::ETrackedControllerRole_TrackedControllerRole_LeftHand) => ("left".into(), "Left hand".into()),
                (_, Role::ETrackedControllerRole_TrackedControllerRole_RightHand) => ("right".into(), "Right hand".into()),
                (Class::ETrackedDeviceClass_TrackedDeviceClass_GenericTracker, _) => {
                    nameless += 1;
                    let kind = text(i, Prop::ETrackedDeviceProperty_Prop_ControllerType_String);
                    (text(i, Prop::ETrackedDeviceProperty_Prop_SerialNumber_String), tracker_label(&kind, nameless))
                }
                _ => continue,
            };
            let (battery, charging) = unsafe {
                let mut err = 0;
                let has = call!(self.system, GetBoolTrackedDeviceProperty, i, Prop::ETrackedDeviceProperty_Prop_DeviceProvidesBatteryStatus_Bool, &mut err);
                let level = call!(self.system, GetFloatTrackedDeviceProperty, i, Prop::ETrackedDeviceProperty_Prop_DeviceBatteryPercentage_Float, &mut err);
                let known = has && err == 0;
                let charging = call!(self.system, GetBoolTrackedDeviceProperty, i, Prop::ETrackedDeviceProperty_Prop_DeviceIsCharging_Bool, &mut err);
                (known.then_some(level.clamp(0.0, 1.0)), charging && err == 0)
            };
            found.push((i as usize, Device { id, label, pose: None, battery, charging }));
        }
        found
    }

    pub fn autostart(&self) -> Autostart {
        Autostart { apps: self.apps }
    }

    pub fn scene(&self) -> Scene {
        Scene { apps: self.apps }
    }

    /// True once SteamVR asks the app to close.
    pub fn should_quit(&self) -> bool {
        unsafe {
            let mut e: sys::VREvent_t = std::mem::zeroed();
            let mut quit = false;
            while call!(self.system, PollNextEvent, &mut e, size_of::<sys::VREvent_t>() as u32) {
                quit |= e.eventType == sys::EVREventType::EVREventType_VREvent_Quit as u32;
            }
            if quit {
                call!(self.system, AcknowledgeQuit_Exiting);
            }
            quit
        }
    }

    /// Waits for the headset's next frame. False if SteamVR did not answer.
    pub fn wait_frame(&self) -> bool {
        unsafe { call!(self.overlay, WaitFrameSync, 40) == 0 }
    }

    pub fn create_overlay(&self, key: &str, name: &str) -> Result<Overlay, String> {
        let mut h = 0;
        let (key, name) = (c(key), c(name));
        check("CreateOverlay", unsafe { call!(self.overlay, CreateOverlay, key.as_ptr() as _, name.as_ptr() as _, &mut h) })?;
        let o = Overlay { api: self.overlay, handle: h, visible: Cell::new(None) };
        o.flag(VROverlayFlags::VROverlayFlags_IsPremultiplied);
        o.flag(VROverlayFlags::VROverlayFlags_NoBackside);
        Ok(o)
    }

    /// Returns the tab's panel and its small icon.
    pub fn create_dashboard(&self, key: &str, name: &str, size: (u32, u32)) -> Result<(Overlay, Overlay), String> {
        let (mut main, mut thumb) = (0, 0);
        let (key, name) = (c(key), c(name));
        check("CreateDashboardOverlay", unsafe {
            call!(self.overlay, CreateDashboardOverlay, key.as_ptr() as _, name.as_ptr() as _, &mut main, &mut thumb)
        })?;
        let main = Overlay { api: self.overlay, handle: main, visible: Cell::new(None) };
        let thumb = Overlay { api: self.overlay, handle: thumb, visible: Cell::new(None) };
        main.flag(VROverlayFlags::VROverlayFlags_IsPremultiplied);
        thumb.flag(VROverlayFlags::VROverlayFlags_IsPremultiplied);
        unsafe {
            call!(self.overlay, SetOverlayInputMethod, main.handle, sys::VROverlayInputMethod::VROverlayInputMethod_Mouse);
            let mut scale = sys::HmdVector2_t { v: [size.0 as f32, size.1 as f32] };
            call!(self.overlay, SetOverlayMouseScale, main.handle, &mut scale);
        }
        main.width(2.6);
        Ok((main, thumb))
    }

    /// Whether the headset is on somebody's head.
    pub fn worn(&self) -> bool {
        use sys::EDeviceActivityLevel::*;
        let level = unsafe { call!(self.system, GetTrackedDeviceActivityLevel, 0) };
        // The second is the first seconds of holding still.
        [EDeviceActivityLevel_k_EDeviceActivityLevel_UserInteraction, EDeviceActivityLevel_k_EDeviceActivityLevel_UserInteraction_Timeout].contains(&level)
    }

    pub fn dashboard_open(&self) -> bool {
        unsafe { call!(self.overlay, IsDashboardVisible) }
    }

    pub fn load_input(&self, manifest: &Path) -> Result<Input, String> {
        let path = c(&manifest.to_string_lossy());
        check_input("SetActionManifestPath", unsafe { call!(self.input, SetActionManifestPath, path.as_ptr() as _) })?;
        let set = |name: &str| {
            let mut h = 0;
            let n = c(name);
            check_input(name, unsafe { call!(self.input, GetActionSetHandle, n.as_ptr() as _, &mut h) }).map(|_| h)
        };
        let action = |name: &str| {
            let mut h = 0;
            let n = c(name);
            check_input(name, unsafe { call!(self.input, GetActionHandle, n.as_ptr() as _, &mut h) }).map(|_| h)
        };
        let source = |name: &str| {
            let mut h = 0;
            let n = c(name);
            check_input(name, unsafe { call!(self.input, GetInputSourceHandle, n.as_ptr() as _, &mut h) }).map(|_| h)
        };
        Ok(Input {
            api: self.input,
            base: set("/actions/base")?,
            pointer: set("/actions/pointer")?,
            hands: [source("/user/hand/left")?, source("/user/hand/right")?],
            aim: action("/actions/base/in/aim")?,
            fingers: [action("/actions/base/in/fingers_left")?, action("/actions/base/in/fingers_right")?],
            haptic: action("/actions/base/out/haptic")?,
            click: action("/actions/pointer/in/click")?,
            right_click: action("/actions/pointer/in/right_click")?,
            middle_click: action("/actions/pointer/in/middle_click")?,
            grab: action("/actions/pointer/in/grab")?,
            squeeze: action("/actions/pointer/in/squeeze")?,
            stick: action("/actions/pointer/in/stick")?,
        })
    }
}

unsafe fn shutdown(lib: &libloading::Library) {
    if let Ok(f) = lib.get::<unsafe extern "C" fn()>(b"VR_ShutdownInternal\0") {
        f();
    }
}

impl Drop for Vr {
    fn drop(&mut self) {
        unsafe {
            if self.restore_priority {
                let (section, key) = (c("steamvr"), c("globalActionSetPriority"));
                let mut err = 0;
                call!(self.settings, SetBool, section.as_ptr() as _, key.as_ptr() as _, false, &mut err);
            }
            shutdown(&self.lib);
        }
    }
}

fn check(what: &str, e: EVROverlayError::Type) -> Result<(), String> {
    if e == 0 { Ok(()) } else { Err(format!("{what} failed with SteamVR overlay error {e}")) }
}

fn check_input(what: &str, e: EVRInputError::Type) -> Result<(), String> {
    if e == 0 { Ok(()) } else { Err(format!("{what} failed with SteamVR input error {e}")) }
}

pub struct Overlay {
    api: &'static sys::VR_IVROverlay_FnTable,
    handle: Handle,
    /// What was last asked for. Every call takes time from SteamVR, and so
    /// from the game, so nothing is asked twice.
    visible: Cell<Option<bool>>,
}

impl Overlay {
    fn flag(&self, f: VROverlayFlags::Type) {
        unsafe { call!(self.api, SetOverlayFlag, self.handle, f, true) };
    }

    pub fn width(&self, metres: f32) {
        unsafe { call!(self.api, SetOverlayWidthInMeters, self.handle, metres) };
    }

    pub fn place(&self, p: Pose) {
        unsafe { call!(self.api, SetOverlayTransformAbsolute, self.handle, ROOM, &mut rows(p)) };
    }

    /// Keeps it in one place before the eyes. SteamVR moves it with the head,
    /// so it never trails behind. Device 0 is always the headset.
    pub fn ride_head(&self, p: Pose) {
        unsafe { call!(self.api, SetOverlayTransformTrackedDeviceRelative, self.handle, 0, &mut rows(p)) };
    }

    /// The left half of the picture is for the left eye and the right half for
    /// the right eye. The width is that of one half.
    pub fn each_eye_its_half(&self) {
        self.flag(VROverlayFlags::VROverlayFlags_SideBySide_Parallel);
    }

    pub fn opacity(&self, amount: f32) {
        unsafe { call!(self.api, SetOverlayAlpha, self.handle, amount) };
    }

    pub fn sort(&self, order: u32) {
        unsafe { call!(self.api, SetOverlaySortOrder, self.handle, order) };
    }

    /// Below 1, pixels are drawn taller than wide.
    fn pixel_aspect(&self, a: f32) {
        unsafe { call!(self.api, SetOverlayTexelAspect, self.handle, a) };
    }

    pub fn show(&self, on: bool) {
        if self.visible.replace(Some(on)) == Some(on) {
            return;
        }
        unsafe {
            if on {
                call!(self.api, ShowOverlay, self.handle);
            } else {
                call!(self.api, HideOverlay, self.handle);
            }
        }
    }

    /// Shows it as asked. `last` is what was asked before, to skip repeats.
    pub fn present(&self, s: &Shown, last: Option<&Shown>, pixels: (u32, u32)) {
        let new = |same: fn(&Shown, &Shown) -> bool| last.is_none_or(|l| !same(l, s));
        if new(|a, b| a.width == b.width && a.height == b.height) {
            self.width(s.width);
            let square = pixels.1 as f32 / pixels.0 as f32;
            let stretch = s.height.map_or(1.0, |h| s.width * square / h);
            self.pixel_aspect(stretch);
        }
        if new(|a, b| a.curve == b.curve) {
            unsafe { call!(self.api, SetOverlayCurvature, self.handle, s.curve) };
        }
        if new(|a, b| a.alpha == b.alpha) {
            self.opacity(s.alpha);
        }
        if new(|a, b| a.sort == b.sort) {
            self.sort(s.sort);
        }
        if new(|a, b| a.pose == b.pose) {
            self.place(s.pose);
        }
        if last.is_none() {
            // Said again even if it should be showing already.
            self.visible.set(None);
            self.show(true);
        }
    }

    pub fn destroy(&self) {
        unsafe { call!(self.api, DestroyOverlay, self.handle) };
    }

    /// `texture` is an ID3D11Texture2D pointer.
    pub fn texture(&self, texture: *mut c_void) -> Result<(), String> {
        let mut t = sys::Texture_t {
            handle: texture,
            eType: sys::ETextureType::ETextureType_TextureType_DirectX,
            eColorSpace: sys::EColorSpace::EColorSpace_ColorSpace_Gamma,
        };
        check("SetOverlayTexture", unsafe { call!(self.api, SetOverlayTexture, self.handle, &mut t) })
    }

    /// For small pictures that rarely change. Premultiplied RGBA.
    pub fn picture(&self, p: &tiny_skia::Pixmap) -> Result<(), String> {
        let mut data = p.data().to_vec();
        check("SetOverlayRaw", unsafe {
            call!(self.api, SetOverlayRaw, self.handle, data.as_mut_ptr() as _, p.width(), p.height(), 4)
        })
    }

    /// Mouse events SteamVR sends to a dashboard panel, y counted from the top.
    pub fn mouse(&self, height: f32) -> Vec<Tab> {
        let mut out = Vec::new();
        unsafe {
            let mut e: sys::VREvent_t = std::mem::zeroed();
            while call!(self.api, PollNextOverlayEvent, self.handle, &mut e, size_of::<sys::VREvent_t>() as u32) {
                use sys::EVREventType as T;
                let at = || {
                    let m = e.data.mouse;
                    Vec2::new(m.x, height - m.y)
                };
                match e.eventType as i32 {
                    T::EVREventType_VREvent_MouseMove => out.push(Tab::Move(at())),
                    T::EVREventType_VREvent_MouseButtonDown => out.push(Tab::Down(at())),
                    T::EVREventType_VREvent_MouseButtonUp => out.push(Tab::Up),
                    T::EVREventType_VREvent_MouseLeave => out.push(Tab::Leave),
                    _ => {}
                }
            }
        }
        out
    }
}

/// The VR game that is running.
#[derive(Clone, Copy)]
pub struct Scene {
    apps: &'static sys::VR_IVRApplications_FnTable,
}

impl Scene {
    pub fn process_id(&self) -> Option<u32> {
        Some(unsafe { call!(self.apps, GetCurrentSceneProcessId) }).filter(|id| *id != 0)
    }
}

/// SteamVR's own list of apps to start.
#[derive(Clone, Copy)]
pub struct Autostart {
    apps: &'static sys::VR_IVRApplications_FnTable,
}

impl Autostart {
    /// Whether SteamVR starts the app by itself.
    pub fn is_on(&self) -> bool {
        let key = c(APP_KEY);
        unsafe { call!(self.apps, IsApplicationInstalled, key.as_ptr() as _) && call!(self.apps, GetApplicationAutoLaunch, key.as_ptr() as _) }
    }

    /// `manifest` tells SteamVR where the app is. Switched off, SteamVR
    /// forgets the app again.
    pub fn set(&self, manifest: &Path, on: bool) -> Result<(), String> {
        let (key, path) = (c(APP_KEY), c(&manifest.to_string_lossy()));
        let e = unsafe {
            if on {
                match call!(self.apps, AddApplicationManifest, path.as_ptr() as _, false) {
                    0 => call!(self.apps, SetApplicationAutoLaunch, key.as_ptr() as _, true),
                    e => e,
                }
            } else {
                call!(self.apps, SetApplicationAutoLaunch, key.as_ptr() as _, false);
                call!(self.apps, RemoveApplicationManifest, path.as_ptr() as _)
            }
        };
        if e == 0 { Ok(()) } else { Err(format!("SteamVR refused that (error {e})")) }
    }
}

pub struct Input {
    api: &'static sys::VR_IVRInput_FnTable,
    base: u64,
    pointer: u64,
    hands: [u64; 2],
    aim: u64,
    fingers: [u64; 2],
    haptic: u64,
    click: u64,
    right_click: u64,
    middle_click: u64,
    grab: u64,
    squeeze: u64,
    stick: u64,
}

impl Input {
    /// Reads both hands. Only a hand in `pointing` takes its buttons from the game.
    pub fn read(&self, pointing: [bool; 2]) -> [HandInput; 2] {
        let set = |id, hand, priority| sys::VRActiveActionSet_t {
            ulActionSet: id,
            ulRestrictedToDevice: hand,
            ulSecondaryActionSet: 0,
            unPadding: 0,
            nPriority: priority,
        };
        let mut sets = vec![set(self.base, 0, 0)];
        for (hand, on) in self.hands.into_iter().zip(pointing) {
            if on {
                sets.push(set(self.pointer, hand, sys::k_nActionSetOverlayGlobalPriorityMin));
            }
        }
        unsafe {
            call!(self.api, UpdateActionState, sets.as_mut_ptr(), size_of::<sys::VRActiveActionSet_t>() as u32, sets.len() as u32);
        }
        [0, 1].map(|i| HandInput { fingers: self.fingers(self.fingers[i]), ..self.hand(self.hands[i]) })
    }

    fn fingers(&self, action: u64) -> Option<[f32; 5]> {
        unsafe {
            let mut a: sys::InputSkeletalActionData_t = std::mem::zeroed();
            let e = call!(self.api, GetSkeletalActionData, action, &mut a, size_of_val(&a) as u32);
            if e != 0 || !a.bActive {
                return None;
            }
            let mut s: sys::VRSkeletalSummaryData_t = std::mem::zeroed();
            let e = call!(self.api, GetSkeletalSummaryData, action, sys::EVRSummaryType::EVRSummaryType_VRSummaryType_FromDevice, &mut s);
            (e == 0).then_some(s.flFingerCurl)
        }
    }

    /// The flat of a hand as the controller senses it, relative to that
    /// controller's own pose.
    pub fn palm(&self, hand: usize) -> Option<Palm> {
        // Joints in the order of SteamVR's hand skeleton.
        const BONES: usize = 31;
        let [wrist, thumb, index, little] = [1, 3, 7, 22];
        self.fingers(self.fingers[hand])?;
        let mut b: [sys::VRBoneTransform_t; BONES] = unsafe { std::mem::zeroed() };
        let e = unsafe {
            call!(
                self.api,
                GetSkeletalBoneData,
                self.fingers[hand],
                sys::EVRSkeletalTransformSpace::EVRSkeletalTransformSpace_VRSkeletalTransformSpace_Model,
                sys::EVRSkeletalMotionRange::EVRSkeletalMotionRange_VRSkeletalMotionRange_WithoutController,
                b.as_mut_ptr(),
                BONES as u32
            )
        };
        let at = |i: usize| Vec3::from_slice(&b[i].position.v);
        (e == 0).then(|| Palm::new(at(wrist), at(thumb), at(index), at(little))).flatten()
    }

    fn hand(&self, hand: u64) -> HandInput {
        unsafe {
            let digital = |action| {
                let mut d: sys::InputDigitalActionData_t = std::mem::zeroed();
                let e = call!(self.api, GetDigitalActionData, action, &mut d, size_of_val(&d) as u32, hand);
                e == 0 && d.bActive && d.bState
            };
            let mut pose: sys::InputPoseActionData_t = std::mem::zeroed();
            let e = call!(self.api, GetPoseActionDataForNextFrame, self.aim, ROOM, &mut pose, size_of_val(&pose) as u32, hand);
            let aim = (e == 0 && pose.bActive && pose.pose.bPoseIsValid)
                .then(|| Pose::from_rows(&pose.pose.mDeviceToAbsoluteTracking.m));
            let analog = |action| {
                let mut s: sys::InputAnalogActionData_t = std::mem::zeroed();
                let e = call!(self.api, GetAnalogActionData, action, &mut s, size_of_val(&s) as u32, hand);
                if e == 0 && s.bActive { Vec2::new(s.x, s.y) } else { Vec2::ZERO }
            };
            HandInput {
                aim,
                click: digital(self.click),
                right: digital(self.right_click),
                middle: digital(self.middle_click),
                grab: digital(self.grab),
                squeeze: analog(self.squeeze).x,
                stick: analog(self.stick),
                fingers: None,
            }
        }
    }

    pub fn buzz(&self, hand: usize, strength: f32) {
        unsafe { call!(self.api, TriggerHapticVibrationAction, self.haptic, 0.0, 0.01, 160.0, strength, self.hands[hand]) };
    }
}

/// Lays a line texture between two points, `thickness` metres across.
pub fn lay_beam(o: &Overlay, from: Vec3, to: Vec3, eye: Vec3, thickness: f32) {
    let length = from.distance(to).max(0.01);
    o.width(length);
    // The picture is 16 times as long as it is tall.
    o.pixel_aspect(length / 16.0 / thickness);
    o.place(luma_ovr::space::beam_pose(from, to, eye));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the bundled library loads and answers. SteamVR itself is not
    /// there on a build machine, so it must report that, not crash.
    #[test]
    fn library_loads_without_steamvr() {
        let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party/openvr/openvr_api.dll");
        match Vr::start(&dll) {
            Err(StartError::Other(e)) => assert!(!e.contains("could not be loaded"), "{e}"),
            Err(StartError::NotRunning) | Ok(_) => {}
        }
    }
}

/// A stand-in for SteamVR with a headset and one pointing hand, which only
/// notes what it is asked to show.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Seen {
        pub names: HashMap<Handle, String>,
        pub visible: HashSet<Handle>,
        pub textures: HashMap<Handle, u32>,
        pub hand: Option<Pose>,
    }

    pub static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

    pub fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
        f(SEEN.lock().unwrap().get_or_insert_default())
    }

    /// Held by each test that uses this SteamVR. One measures time and calls,
    /// which another drawing beside it would spoil.
    pub fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        ONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Everything asked of SteamVR, which costs the game time.
    pub static CALLS: AtomicU32 = AtomicU32::new(0);

    extern "C" fn nothing() -> usize {
        CALLS.fetch_add(1, Relaxed);
        0
    }

    /// A table where every call does nothing and reports success.
    fn table<T>() -> Box<T> {
        let slots = vec![nothing as extern "C" fn() -> usize as usize; size_of::<T>() / size_of::<usize>()];
        // Every table is a plain list of functions.
        unsafe { Box::new(std::ptr::read(slots.as_ptr() as *const T)) }
    }

    fn valid(p: Pose) -> sys::TrackedDevicePose_t {
        let mut t: sys::TrackedDevicePose_t = unsafe { std::mem::zeroed() };
        t.mDeviceToAbsoluteTracking = rows(p);
        t.bPoseIsValid = true;
        t
    }

    unsafe extern "C" fn create(key: *mut c_char, _: *mut c_char, out: *mut Handle) -> i32 {
        let key = CStr::from_ptr(key).to_string_lossy().into_owned();
        *out = seen(|s| {
            let h = s.names.len() as u64 + 1;
            s.names.insert(h, key);
            h
        });
        0
    }
    unsafe extern "C" fn dashboard(key: *mut c_char, name: *mut c_char, main: *mut Handle, thumb: *mut Handle) -> i32 {
        create(key, name, main);
        create(c"thumb".as_ptr() as _, name, thumb)
    }
    unsafe extern "C" fn show(h: Handle) -> i32 {
        CALLS.fetch_add(1, Relaxed);
        seen(|s| s.visible.insert(h));
        0
    }
    unsafe extern "C" fn hide(h: Handle) -> i32 {
        CALLS.fetch_add(1, Relaxed);
        seen(|s| s.visible.remove(&h));
        0
    }
    unsafe extern "C" fn texture(h: Handle, _: *mut sys::Texture_t) -> i32 {
        CALLS.fetch_add(1, Relaxed);
        seen(|s| *s.textures.entry(h).or_default() += 1);
        0
    }
    unsafe extern "C" fn poses(_: i32, _: f32, out: *mut sys::TrackedDevicePose_t, _: u32) {
        *out = valid(Pose { pos: glam::Vec3::new(0.0, 1.6, 0.0), rot: glam::Quat::IDENTITY });
    }
    unsafe extern "C" fn aim(_: u64, _: i32, out: *mut sys::InputPoseActionData_t, _: u32, hand: u64) -> i32 {
        if let Some(p) = seen(|s| s.hand).filter(|_| hand == 2) {
            (*out).bActive = true;
            (*out).pose = valid(p);
        }
        0
    }
    unsafe extern "C" fn source(path: *mut c_char, out: *mut u64) -> i32 {
        *out = if CStr::from_ptr(path).to_bytes().ends_with(b"right") { 2 } else { 1 };
        0
    }
    unsafe extern "C" fn eye(_: i32) -> sys::HmdMatrix34_t {
        rows(Pose::IDENTITY)
    }
    unsafe extern "C" fn projection(_: i32, _: f32, _: f32) -> sys::HmdMatrix44_t {
        sys::HmdMatrix44_t { m: glam::Mat4::IDENTITY.to_cols_array_2d() }
    }

    thread_local!(static MIRROR: Cell<bool> = const { Cell::new(false) });

    /// Has SteamVR hand out eye pictures: red for the left eye, green for the right.
    pub fn with_mirror(f: impl FnOnce()) {
        MIRROR.set(true);
        f();
        MIRROR.set(false);
    }

    pub fn compositor() -> Option<*const c_void> {
        use crate::camera::CompositorTable;
        static TABLE: CompositorTable = CompositorTable { unused: [0; 35], get_mirror: Some(mirror), release_mirror: Some(release) };
        MIRROR.get().then_some(&TABLE as *const _ as _)
    }

    unsafe extern "C" fn mirror(eye: i32, device: *mut c_void, out: *mut *mut c_void) -> i32 {
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        let device = ID3D11Device::from_raw_borrowed(&device).unwrap();
        let data = if eye == 0 { [255u8, 0, 0, 255] } else { [0, 255, 0, 255] }.repeat(64 * 64);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 64,
            Height: 64,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr() as _, SysMemPitch: 256, SysMemSlicePitch: 0 };
        let (mut texture, mut view) = (None, None);
        device.CreateTexture2D(&desc, Some(&init), Some(&mut texture)).unwrap();
        device.CreateShaderResourceView(&texture.unwrap(), None, Some(&mut view)).unwrap();
        *out = view.unwrap().into_raw();
        0
    }
    unsafe extern "C" fn release(view: *mut c_void) {
        use windows::core::Interface;
        drop(windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView::from_raw(view));
    }

    pub fn vr() -> Vr {
        let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party/openvr/openvr_api.dll");
        let mut system = table::<sys::VR_IVRSystem_FnTable>();
        system.GetDeviceToAbsoluteTrackingPose = Some(poses);
        system.GetEyeToHeadTransform = Some(eye);
        system.GetProjectionMatrix = Some(projection);
        let mut overlay = table::<sys::VR_IVROverlay_FnTable>();
        overlay.CreateOverlay = Some(create);
        overlay.CreateDashboardOverlay = Some(dashboard);
        overlay.ShowOverlay = Some(show);
        overlay.HideOverlay = Some(hide);
        overlay.SetOverlayTexture = Some(texture);
        let mut input = table::<sys::VR_IVRInput_FnTable>();
        input.GetPoseActionDataForNextFrame = Some(aim);
        input.GetInputSourceHandle = Some(source);
        Vr {
            lib: unsafe { libloading::Library::new(dll) }.unwrap(),
            system: Box::leak(system),
            overlay: Box::leak(overlay),
            input: Box::leak(input),
            settings: Box::leak(table()),
            apps: Box::leak(table()),
            restore_priority: false,
            known: Vec::new(),
            looked_at: None,
        }
    }
}
