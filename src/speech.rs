//! The speech engine: sherpa-onnx with NVIDIA's Parakeet 110M model. Neither
//! comes with the app. They are fetched into a folder beside it when someone
//! first wants to type by voice, and only used if they are exactly the files
//! that were tested.

use crate::voice::{Ear, CHUNK, RATE};
use libloading::Library;
use sha2::{Digest, Sha256};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::time::Instant;

struct Part {
    url: &'static str,
    bytes: u64,
    sha256: &'static str,
    /// The files to keep. A download that is no archive is one itself.
    files: &'static [&'static str],
}

const MODEL: Part = Part {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8.tar.bz2",
    bytes: 108_035_095,
    sha256: "f628312e9fdf8686374cb01a69425c41732529d540860311f16f37cbc32cfe9b",
    files: &["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"],
};

const DETECTOR: Part = Part {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
    bytes: 643_854,
    sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
    files: &["silero_vad.onnx"],
};

const ENGINE: Part = Part {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts.tar.bz2",
    bytes: 32_427_158,
    sha256: "156c0bc9d11c2e487988af145b1884e52b407930e4fbe5f0ff16fb65c7a639a8",
    files: &["onnxruntime.dll", "sherpa-onnx-c-api.dll"],
};

const PARTS: [Part; 3] = [ENGINE, DETECTOR, MODEL];

/// Where everything is kept.
pub fn folder(app: &Path) -> PathBuf {
    app.join("voice")
}

pub fn installed(folder: &Path) -> bool {
    PARTS.iter().flat_map(|p| p.files).all(|f| folder.join(f).is_file())
}

/// Reads along, for the fingerprint and the progress.
struct Watched<'a, R> {
    from: R,
    hash: Sha256,
    /// Returns false to give up.
    progress: &'a mut dyn FnMut(u64) -> bool,
}

impl<R: Read> Read for Watched<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(buf)?;
        self.hash.update(&buf[..n]);
        if !(self.progress)(n as u64) {
            return Err(io::Error::other("cancelled"));
        }
        Ok(n)
    }
}

fn unpack(part: &Part, from: impl Read, to: &Path, progress: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    let mut from = Watched { from, hash: Sha256::new(), progress };
    if part.url.ends_with(".tar.bz2") {
        let mut archive = tar::Archive::new(bzip2::read::BzDecoder::new(&mut from));
        for entry in archive.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            // Only the bare name is used, so nothing can land elsewhere.
            let name = part.files.iter().find(|f| path.file_name().is_some_and(|n| n == **f));
            if let Some(name) = name {
                io::copy(&mut entry, &mut fs::File::create(to.join(name))?)?;
            }
        }
    } else {
        io::copy(&mut from, &mut fs::File::create(to.join(part.files[0]))?)?;
    }
    // The fingerprint is of everything, down to the last byte.
    io::copy(&mut from, &mut io::sink())?;
    let found: String = from.hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if found != part.sha256 {
        return Err(io::Error::other(format!("{} is not the file that was tested", part.url)));
    }
    Ok(())
}

/// Downloads everything. Nothing is left behind unless all of it is there and
/// right. `open` starts a download; `progress` gets 0 to 1 and returns false
/// to give up.
pub fn install<R: Read>(folder: &Path, open: impl Fn(&str) -> io::Result<R>, mut progress: impl FnMut(f32) -> bool) -> io::Result<()> {
    let part = folder.with_extension("part");
    let _ = fs::remove_dir_all(&part);
    fs::create_dir_all(&part)?;
    let total: u64 = PARTS.iter().map(|p| p.bytes).sum();
    let mut done = 0;
    let result = PARTS.iter().try_for_each(|p| {
        unpack(p, open(p.url)?, &part, &mut |n| {
            done += n;
            progress((done as f32 / total as f32).min(1.0))
        })
    });
    let result = result.and_then(|()| {
        if !installed(&part) {
            return Err(io::Error::other("a file is missing from the download"));
        }
        let _ = fs::remove_dir_all(folder);
        fs::rename(&part, folder)
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    result
}

/// Deletes it all, or as much as nothing still uses. What a half finished
/// download left goes too.
pub fn remove(folder: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(folder.with_extension("part"));
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// The engine's C interface, version 2.0.4. Only what is used is spelled out;
// the rest are settings for other models, and zero means "not used". The
// layout is checked below, against numbers from the engine's own header.

#[repr(C)]
struct Recognizer {
    rate: i32,
    features: i32,
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    others: [usize; 9],
    tokens: *const c_char,
    threads: i32,
    debug: i32,
    provider: *const c_char,
    kind: *const c_char,
    more: [usize; 51],
    method: *const c_char,
    end: [usize; 11],
}

#[repr(C)]
struct Silero {
    model: *const c_char,
    threshold: f32,
    silence: f32,
    speech: f32,
    window: i32,
    longest: f32,
}

#[repr(C)]
struct Detector {
    silero: Silero,
    rate: i32,
    threads: i32,
    provider: *const c_char,
    debug: i32,
    other: Silero,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(offset_of!(Recognizer, encoder) == 8 && offset_of!(Recognizer, tokens) == 104);
    assert!(offset_of!(Recognizer, provider) == 120 && offset_of!(Recognizer, kind) == 128);
    assert!(offset_of!(Recognizer, method) == 544 && size_of::<Recognizer>() == 640);
    assert!(size_of::<Detector>() == 88);
};

type Handle = *const c_void;
type Free = unsafe extern "C" fn(Handle);

struct Calls {
    stream: unsafe extern "C" fn(Handle) -> Handle,
    free_stream: Free,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    decode: unsafe extern "C" fn(Handle, Handle),
    /// The text is the result's first field.
    result: unsafe extern "C" fn(Handle) -> *const *const c_char,
    free_result: unsafe extern "C" fn(*const *const c_char),
    free_recognizer: Free,
    detect: unsafe extern "C" fn(Handle, *const f32, i32),
    detected: unsafe extern "C" fn(Handle) -> i32,
    clear: Free,
    free_detector: Free,
}

/// Loaded and ready. Takes about 250 MB of memory until dropped.
pub struct Engine {
    recognizer: Handle,
    detector: Handle,
    calls: Calls,
    // Dropped after the calls into them, the runtime last.
    _engine: Library,
    _runtime: Library,
}

fn c(path: &Path) -> Result<CString, String> {
    let text = path.to_str().ok_or("the app's folder has a name that voice typing cannot read")?;
    CString::new(text).map_err(|e| e.to_string())
}

impl Engine {
    /// `folder` is where `install` put the files.
    pub fn load(folder: &Path) -> Result<Engine, String> {
        let windows = cfg!(windows);
        let name = |dll: &str, so: &str| folder.join(if windows { dll } else { so });
        let text = |e: libloading::Error| e.to_string();
        let [encoder, decoder, joiner, tokens, silero] =
            [MODEL.files[0], MODEL.files[1], MODEL.files[2], MODEL.files[3], DETECTOR.files[0]].map(|f| c(&folder.join(f)));
        let (encoder, decoder, joiner, tokens, silero) = (encoder?, decoder?, joiner?, tokens?, silero?);
        // Safe as far as calling into any library can be: these are the exact
        // files that were tested, called as their header says.
        unsafe {
            // First, and by its full path: Windows has an older one of its own.
            let runtime = Library::new(name("onnxruntime.dll", "libonnxruntime.so")).map_err(text)?;
            let engine = Library::new(name("sherpa-onnx-c-api.dll", "libsherpa-onnx-c-api.so")).map_err(text)?;
            macro_rules! get {
                ($name:literal) => {
                    *engine.get(concat!("SherpaOnnx", $name, "\0").as_bytes()).map_err(text)?
                };
            }
            let new_recognizer: unsafe extern "C" fn(*const Recognizer) -> Handle = get!("CreateOfflineRecognizer");
            let new_detector: unsafe extern "C" fn(*const Detector, f32) -> Handle = get!("CreateVoiceActivityDetector");
            let calls = Calls {
                stream: get!("CreateOfflineStream"),
                free_stream: get!("DestroyOfflineStream"),
                accept: get!("AcceptWaveformOffline"),
                decode: get!("DecodeOfflineStream"),
                result: get!("GetOfflineStreamResult"),
                free_result: get!("DestroyOfflineRecognizerResult"),
                free_recognizer: get!("DestroyOfflineRecognizer"),
                detect: get!("VoiceActivityDetectorAcceptWaveform"),
                detected: get!("VoiceActivityDetectorDetected"),
                clear: get!("VoiceActivityDetectorClear"),
                free_detector: get!("DestroyVoiceActivityDetector"),
            };
            let recognizer = new_recognizer(&Recognizer {
                rate: RATE as i32,
                features: 80,
                encoder: encoder.as_ptr(),
                decoder: decoder.as_ptr(),
                joiner: joiner.as_ptr(),
                others: [0; 9],
                tokens: tokens.as_ptr(),
                // One is plenty, and leaves the other cores to the game.
                threads: 1,
                debug: 0,
                provider: c"cpu".as_ptr(),
                kind: c"nemo_transducer".as_ptr(),
                more: [0; 51],
                method: c"greedy_search".as_ptr(),
                end: [0; 11],
            });
            if recognizer.is_null() {
                return Err("the speech model did not load".into());
            }
            let none = Silero { model: null(), threshold: 0.0, silence: 0.0, speech: 0.0, window: 0, longest: 0.0 };
            let silero = Silero { model: silero.as_ptr(), threshold: 0.5, silence: 0.1, speech: 0.1, window: CHUNK as i32, longest: 5.0 };
            let detector = new_detector(&Detector { silero, rate: RATE as i32, threads: 1, provider: c"cpu".as_ptr(), debug: 0, other: none }, 10.0);
            if detector.is_null() {
                (calls.free_recognizer)(recognizer);
                return Err("the speech detector did not load".into());
            }
            Ok(Engine { recognizer, detector, calls, _engine: engine, _runtime: runtime })
        }
    }
}

impl Ear for Engine {
    fn speech(&mut self, chunk: &[f32]) -> bool {
        unsafe {
            (self.calls.detect)(self.detector, chunk.as_ptr(), chunk.len() as i32);
            // It also collects what was said, which nobody needs here.
            (self.calls.clear)(self.detector);
            (self.calls.detected)(self.detector) != 0
        }
    }

    fn words(&mut self, sound: &[f32]) -> (String, f32) {
        let clock = Instant::now();
        let c = &self.calls;
        let words = unsafe {
            let stream = (c.stream)(self.recognizer);
            (c.accept)(stream, RATE as i32, sound.as_ptr(), sound.len() as i32);
            (c.decode)(self.recognizer, stream);
            let result = (c.result)(stream);
            let words = if result.is_null() || (*result).is_null() { String::new() } else { CStr::from_ptr(*result).to_string_lossy().trim().to_string() };
            (c.free_result)(result);
            (c.free_stream)(stream);
            words
        };
        (words, clock.elapsed().as_secs_f32())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            (self.calls.free_detector)(self.detector);
            (self.calls.free_recognizer)(self.recognizer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{Heard, Listener, Manner};

    #[test]
    fn a_download_that_is_not_what_was_tested_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("luma-ovr-voice-{}", std::process::id()));
        let e = install(&folder, |_| Ok(&b"not an archive"[..]), |_| true).unwrap_err();
        println!("{e}");
        assert!(!folder.exists() && !folder.with_extension("part").exists());
        assert!(!installed(&folder) && remove(&folder).is_ok());
        let part = Part { url: "https://example.org/one", bytes: 3, sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", files: &["one"] };
        fs::create_dir_all(&folder).unwrap();
        assert!(unpack(&part, &b"abc"[..], &folder, &mut |_| true).is_ok());
        assert!(unpack(&part, &b"abd"[..], &folder, &mut |_| true).is_err());
        assert!(unpack(&part, &b"abc"[..], &folder, &mut |_| false).is_err(), "cancelled");
        remove(&folder).unwrap();
    }

    /// Needs the real thing: VOICE_FOLDER as `install` leaves it, and
    /// VOICE_WAV, 16 kHz mono with a 44 byte header.
    #[test]
    #[ignore = "needs the speech model"]
    fn understands_real_speech() {
        let wav = fs::read(std::env::var("VOICE_WAV").unwrap()).unwrap();
        let mut sound: Vec<f32> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        sound.extend([0.0; 6 * RATE]);
        let manner = Manner { wait: 2.5, join: 4.0, turn: 0 };
        let clock = Instant::now();
        let mut ear = Engine::load(Path::new(&std::env::var("VOICE_FOLDER").unwrap())).unwrap();
        println!("loaded in {:?}", clock.elapsed());
        let clock = Instant::now();
        let mut out = Vec::new();
        let mut l = Listener::default();
        sound.chunks(480).for_each(|c| l.hear(&mut ear, c, manner, |h| out.push(h)));
        println!("{:.1} s of sound took {:?}\n{out:#?}", sound.len() as f32 / RATE as f32, clock.elapsed());
        let clock = Instant::now();
        vec![0.0; RATE * 60].chunks(480).for_each(|c| l.hear(&mut ear, c, manner, |_| panic!("heard something in silence")));
        println!("a minute of silence took {:?}", clock.elapsed());
        assert!(out.iter().any(|h| matches!(h, Heard::Phrase(p) if p.split(' ').count() > 3)));
    }
}
