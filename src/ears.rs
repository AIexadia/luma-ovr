//! Listens to the microphone for voice typing, and fetches the speech model.
//! Between uses this is one sleeping thread. Nothing that is said is ever
//! logged, saved or sent anywhere from here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vr_overlay::speech::{self, Engine};
use vr_overlay::voice::{Listener, Phase, SharedVoice, Voice, Wish, RATE};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Media::Audio::*;
use windows::Win32::Networking::WinInet::*;
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// The model stays in memory this long after listening stops.
const KEEP: Duration = Duration::from_secs(60);
/// How often sound is fetched.
const STEP: Duration = Duration::from_millis(50);

/// Starts the thread, which lives as long as someone holds the result.
pub fn open(app: &Path) -> SharedVoice {
    let voice = SharedVoice::default();
    let folder = speech::folder(app);
    if folder.with_extension("removed").exists() && speech::remove(&folder).is_ok() {
        let _ = std::fs::remove_file(folder.with_extension("removed"));
    }
    voice.set(resting(&folder));
    let theirs = Arc::downgrade(&voice);
    let spawned = std::thread::Builder::new().name("voice".into()).spawn(move || {
        // The game always goes first.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        let mut engine: Option<(Engine, Instant)> = None;
        while let Some(voice) = theirs.upgrade() {
            match voice.wait(Duration::from_secs(5)) {
                Wish::Rest => {
                    if engine.as_ref().is_some_and(|(_, used)| used.elapsed() > KEEP) {
                        engine = None;
                    }
                }
                Wish::Remove => {
                    engine = None;
                    remove(&folder);
                    voice.want(Wish::Rest);
                    voice.set(resting(&folder));
                }
                Wish::Listen => {
                    if let Err(e) = listen(&voice, &folder, &mut engine) {
                        crate::log(&format!("voice typing stopped: {e}"));
                        voice.fail(&e);
                    } else {
                        voice.set(resting(&folder));
                    }
                    if let Some((_, used)) = &mut engine {
                        *used = Instant::now();
                    }
                }
            }
        }
    });
    if spawned.is_err() {
        crate::log("the voice thread did not start");
        voice.set(Phase::Nowhere);
    }
    voice
}

fn resting(folder: &Path) -> Phase {
    if speech::installed(folder) { Phase::Off } else { Phase::Missing }
}

fn remove(folder: &Path) {
    if let Err(e) = speech::remove(folder) {
        // Something still holds a file. The next start gets the rest.
        crate::log(&format!("the speech model goes at the next start: {e}"));
        let _ = std::fs::write(folder.with_extension("removed"), "");
    }
}

fn listen(voice: &Voice, folder: &Path, engine: &mut Option<(Engine, Instant)>) -> std::result::Result<(), String> {
    let wanted = || voice.wish() == Wish::Listen;
    if !speech::installed(folder) {
        voice.set(Phase::Fetching(0.0));
        let got = speech::install(folder, Download::open, |part| {
            voice.set(Phase::Fetching(part));
            wanted()
        });
        match got {
            Err(_) if !wanted() => return Ok(()),
            Err(e) => {
                crate::log(&format!("the speech model was not downloaded: {e}"));
                return Err("The download stopped. Check the internet connection, then try again.".into());
            }
            Ok(()) => crate::log("the speech model was downloaded"),
        }
    }
    voice.set(Phase::Starting);
    if engine.is_none() {
        let clock = Instant::now();
        let loaded = Engine::load(&plain(folder)).map_err(|e| {
            crate::log(&e);
            "The speech model didn't start. The details are in log.txt.".to_string()
        })?;
        crate::log(&format!("speech model ready in {:.1} s", clock.elapsed().as_secs_f32()));
        *engine = Some((loaded, Instant::now()));
    }
    let Some((ear, _)) = engine else { return Ok(()) };
    let mut listener = Listener::default();
    let mut failures = 0;
    let mut sound = Vec::new();
    while wanted() {
        // Opened again when the headset's microphone comes or goes.
        let mic = match Microphone::open() {
            Ok(m) => m,
            Err(e) => {
                failures += 1;
                if failures > 5 {
                    crate::log(&format!("the microphone could not be opened: {e}"));
                    return Err("No microphone found. Check which one Windows uses, and that apps may use it.".into());
                }
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        let (started, opened) = (Instant::now(), mic.id.clone());
        let mut looked = Instant::now();
        while wanted() {
            sound.clear();
            if mic.read(&mut sound).is_err() {
                break;
            }
            listener.hear(ear, &sound, |h| voice.tell(h));
            voice.set(Phase::Listening { speech: listener.speaking() });
            if looked.elapsed() > Duration::from_secs(3) {
                // The person picked another microphone in Windows.
                looked = Instant::now();
                if Microphone::chosen().is_ok_and(|(_, id)| id != opened) {
                    break;
                }
            }
            std::thread::sleep(STEP);
        }
        failures = if started.elapsed() > Duration::from_secs(5) { 0 } else { failures + 1 };
        if failures > 5 {
            return Err("The microphone keeps cutting out.".into());
        }
    }
    Ok(())
}

/// The engine opens some files the old way, which fails for folders with
/// letters from other scripts. Windows keeps a plain name for most of those.
fn plain(folder: &Path) -> PathBuf {
    if folder.to_str().is_some_and(|f| f.is_ascii()) {
        return folder.into();
    }
    let mut short = [0u16; 512];
    let n = unsafe { GetShortPathNameW(&HSTRING::from(folder), Some(&mut short)) } as usize;
    if n == 0 || n >= short.len() { folder.into() } else { PathBuf::from(String::from_utf16_lossy(&short[..n])) }
}

/// The microphone chosen in Windows.
struct Microphone {
    id: String,
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Microphone {
    fn chosen() -> Result<(IMMDevice, String)> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = all.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let id = device.GetId()?;
            let name = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as *const _));
            Ok((device, name))
        }
    }

    fn open() -> Result<Microphone> {
        let (device, id) = Microphone::chosen()?;
        // Windows turns whatever the microphone gives into this.
        let format = WAVEFORMATEX {
            wFormatTag: 3, // floating point
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // Room for four seconds, in case reading a phrase takes a while.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 40_000_000, 0, &format, None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Microphone { id, client, capture })
        }
    }

    /// Adds what was recorded since the last time.
    fn read(&self, to: &mut Vec<f32>) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    to.resize(to.len() + frames as usize, 0.0);
                } else {
                    to.extend_from_slice(std::slice::from_raw_parts(data as *const f32, frames as usize));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

/// A file on the web, read with the settings Windows has for that.
struct Download {
    session: *mut core::ffi::c_void,
    file: *mut core::ffi::c_void,
}

impl Download {
    fn open(url: &str) -> io::Result<Download> {
        unsafe {
            let session = InternetOpenW(w!("speech-model-download"), INTERNET_OPEN_TYPE_PRECONFIG.0, None, None, 0);
            if session.is_null() {
                return Err(io::Error::last_os_error());
            }
            let flags = INTERNET_FLAG_SECURE | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
            let file = InternetOpenUrlW(session, &HSTRING::from(url), None, flags, None);
            let d = Download { session, file };
            if d.file.is_null() {
                return Err(io::Error::last_os_error());
            }
            let (mut status, mut size) = (0u32, 4u32);
            HttpQueryInfoW(d.file, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut _ as *mut _), &mut size, None)?;
            if status != 200 {
                return Err(io::Error::other(format!("the server answered {status}")));
            }
            Ok(d)
        }
    }
}

impl io::Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        unsafe { InternetReadFile(self.file, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) }?;
        Ok(n as usize)
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        unsafe {
            for h in [self.file, self.session] {
                if !h.is_null() {
                    let _ = InternetCloseHandle(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vr_overlay::voice::Heard;

    #[test]
    fn waits_for_a_microphone_and_the_model_without_doing_anything() {
        let app = std::env::temp_dir().join(format!("vr-overlay-ears-{}", std::process::id()));
        let voice = open(&app);
        assert_eq!(voice.phase(), Phase::Missing);
        assert!(!app.exists(), "nothing is written until someone asks");
        crate::window::stay_ready();
        match Microphone::open() {
            Ok(m) => println!("microphone {} opened", m.id),
            Err(e) => println!("no microphone here: {e}"),
        }
    }

    /// Fetches and runs the real thing, in a folder with awkward letters.
    #[test]
    #[ignore = "downloads 140 MB"]
    fn the_real_model_arrives_and_understands() {
        crate::window::stay_ready();
        let app = std::env::temp_dir().join("Ünï côde 語");
        let folder = speech::folder(&app);
        let clock = Instant::now();
        let mut steps = 0;
        speech::install(&folder, Download::open, |_| {
            steps += 1;
            true
        })
        .unwrap();
        println!("installed in {:?}, {steps} steps, engine sees {:?}", clock.elapsed(), plain(&folder));
        let clock = Instant::now();
        let mut ear = Engine::load(&plain(&folder)).unwrap();
        println!("loaded in {:?}", clock.elapsed());
        // The first recording that comes with one of the engine's models.
        let url = "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000/resolve/main/test_wavs/0.wav";
        let mut wav = Vec::new();
        std::io::Read::read_to_end(&mut Download::open(url).unwrap(), &mut wav).unwrap();
        let mut sound: Vec<f32> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        sound.extend([0.0; RATE]);
        let (mut l, mut out) = (Listener::default(), Vec::new());
        let clock = Instant::now();
        sound.chunks(480).for_each(|c| l.hear(&mut ear, c, |h| out.push(h)));
        println!("{:.1} s took {:?}: {out:?}", sound.len() as f32 / RATE as f32, clock.elapsed());
        assert!(out.iter().any(|h| matches!(h, Heard::Phrase(p) if p.contains("portrait"))));
        drop(ear);
        remove(&app.join("voice"));
        println!("removed at once: {}", !folder.exists());
        let _ = std::fs::remove_dir_all(&app);
    }
}
