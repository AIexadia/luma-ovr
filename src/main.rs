#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod camera;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod clip;
#[cfg(windows)]
mod ears;
#[cfg(windows)]
mod fetch;
#[cfg(windows)]
mod game;
#[cfg(windows)]
mod gauge;
#[cfg(windows)]
mod game_view;
#[cfg(windows)]
mod direct;
#[cfg(windows)]
mod desk;
#[cfg(windows)]
mod drag;
#[cfg(windows)]
mod gfx;
#[cfg(windows)]
mod touch;
#[cfg(windows)]
mod typing;
#[cfg(windows)]
mod mouse;
#[cfg(windows)]
mod notify;
#[cfg(windows)]
#[allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code)]
mod openvr_sys;
#[cfg(windows)]
mod player;
#[cfg(windows)]
mod renew;
#[cfg(windows)]
mod spyglass;
#[cfg(windows)]
mod vr;
#[cfg(windows)]
mod window;

#[cfg(not(windows))]
fn main() {
    eprintln!("Luma OVR runs on Windows. Try `cargo run --example preview` to see its panels.");
}

#[cfg(windows)]
mod start {
    use crate::vr::{StartError, Vr};
    use std::collections::HashSet;
    use std::io::Write;
    use std::panic::AssertUnwindSafe;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows::core::{w, HSTRING};
    use luma_ovr::config::Config;
    use luma_ovr::update::{self, SharedUpdates, Start, Version};
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows::Win32::UI::WindowsAndMessaging::*;

    static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

    pub fn log(line: &str) {
        if let Ok(mut f) = LOG.lock() {
            if let Some(f) = f.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    /// For problems that repeat many times a second.
    pub fn log_once(kind: &'static str, line: &str) {
        if SEEN.lock().is_ok_and(|mut s| s.get_or_insert_default().insert(kind)) {
            log(line);
        }
    }

    fn say(message: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Luma OVR"), style | MB_SETFOREGROUND) }
    }

    fn folder() -> PathBuf {
        std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
    }

    /// The app was called VR Overlay up to 0.6.0. Clears what a new version put
    /// over an old one leaves behind.
    fn tidy(folder: &Path) {
        for old in ["VR Overlay.exe", "licenses/VR Overlay.txt"] {
            let _ = std::fs::remove_file(folder.join(old));
        }
    }

    pub fn main() {
        let folder = folder();
        // One small log, replaced on every start.
        *LOG.lock().expect("nothing else is running yet") = std::fs::File::create(folder.join("log.txt")).ok();
        log(&format!("Luma OVR {}", env!("CARGO_PKG_VERSION")));
        std::panic::set_hook(Box::new(|p| log(&format!("crash: {p}"))));
        let one = unsafe {
            // The first name, so that it also notices a copy from before the new one.
            let one = CreateMutexW(None, true, w!("VrOverlayIsRunning"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                say("Luma OVR is already running. Look for its tab in the SteamVR dashboard.", MB_ICONINFORMATION);
                return;
            }
            // Without this, scaled monitors report the wrong size.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // For reading single windows.
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            one.unwrap_or_default()
        };
        let updates = SharedUpdates::default();
        updates.set_auto(Config::load(&folder.join("settings.json")).auto_update);
        match update::start(&folder, Version::current(), updates.auto()) {
            Start::Nothing => {}
            Start::Updated => updates.change(|n| n.updated = true),
            Start::Again => {
                log("a new version was put in place");
                return start_again(&folder, one);
            }
            Start::Trouble(e) => {
                log(&format!("the new version could not be put in place: {e}"));
                updates.change(|n| n.trouble = true);
            }
        }
        if !folder.join("input").join("actions.json").exists() {
            say("Some of the app's files are missing. Unzip the whole folder first, then start Luma OVR from there.", MB_ICONWARNING);
            return;
        }
        tidy(&folder);
        crate::renew::watch(&folder, updates.clone());
        run(&folder, &updates);
        let (again, done) = updates.finish(&folder);
        match done {
            Ok(Some(v)) => log(&format!("version {v} was put in place")),
            Ok(None) => {}
            Err(e) => log(&format!("the new version could not be put in place: {e}")),
        }
        if again {
            start_again(&folder, one);
        }
    }

    /// `one` is what keeps a second copy from running.
    fn start_again(folder: &Path, one: HANDLE) {
        let _ = unsafe { CloseHandle(one) };
        if let Err(e) = crate::renew::start_again(folder) {
            log(&format!("the new version did not start: {e}"));
            say("Luma OVR was updated. Please start it again.", MB_ICONINFORMATION);
        }
    }

    /// Until the person or SteamVR closes the app, or it cannot go on.
    fn run(folder: &Path, updates: &SharedUpdates) {
        let inbox = crate::notify::watch();
        crate::direct::watch(&inbox, folder);
        let deck = crate::player::watch();
        let gauge = crate::gauge::watch();
        let voice = crate::ears::open(folder);
        let mut recent = Vec::new();
        loop {
            let result = match Vr::start(&folder.join("openvr_api.dll")) {
                Ok(vr) => std::panic::catch_unwind(AssertUnwindSafe(|| crate::app::App::new(vr, folder, inbox.clone(), deck.clone(), gauge.clone(), voice.clone(), updates.clone()).and_then(|mut a| a.run())))
                    .unwrap_or_else(|_| Err("the app crashed".into())),
                Err(StartError::NotRunning) => {
                    if say("Start SteamVR, then press Retry.", MB_RETRYCANCEL | MB_ICONINFORMATION) == IDRETRY {
                        continue;
                    }
                    return;
                }
                Err(StartError::Other(e)) => Err(e),
            };
            let Err(e) = result else { return };
            log(&format!("restarting: {e}"));
            // Recover by itself, unless it keeps failing.
            recent.retain(|t: &Instant| t.elapsed() < Duration::from_secs(60));
            recent.push(Instant::now());
            if recent.len() >= 3 {
                say(&format!("Luma OVR had to stop.\n\n{e}\n\nDetails are in log.txt next to the app."), MB_ICONERROR);
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

#[cfg(windows)]
use start::{log, log_once};

#[cfg(windows)]
fn main() {
    start::main()
}
