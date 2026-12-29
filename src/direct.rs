//! The connection to the Discord app on this PC. What is said over it is in
//! the library.

use crate::desk::DiscordDesk;
use crate::fetch;
use luma_ovr::discord::{form, frame, talk, End, Frames, Host, Keys, Line};
use luma_ovr::messages::{Direct, SharedInbox};
use luma_ovr::reply::Desk;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Cryptography::{
    BCryptGenRandom, CryptProtectData, CryptUnprotectData, BCRYPT_USE_SYSTEM_PREFERRED_RNG, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe};

/// For finding out why a message did not show. It says when things happened,
/// and never what a message says or who it is from.
pub fn note(what: &str) {
    static LEFT: AtomicI32 = AtomicI32::new(200);
    static START: OnceLock<Instant> = OnceLock::new();
    let at = START.get_or_init(Instant::now).elapsed().as_secs();
    if LEFT.load(Relaxed) > 0 && LEFT.fetch_sub(1, Relaxed) > 0 {
        crate::log(&format!("{at} s: {what}"));
    }
}

/// Keeps the connection for as long as the person wants it.
pub fn watch(inbox: &SharedInbox, folder: &Path) {
    let theirs = std::sync::Arc::downgrade(inbox);
    let mut pc = Pc { file: folder.join("discord.key"), desk: DiscordDesk::new() };
    let spawned = std::thread::Builder::new().name("discord".into()).spawn(move || {
        let mut keys = pc.kept();
        while let Some(inbox) = theirs.upgrade() {
            let wait = once(&mut pc, &mut keys, &inbox);
            drop(inbox);
            std::thread::sleep(wait);
        }
    });
    if spawned.is_err() {
        crate::log("the connection to Discord could not be started");
    }
}

/// Gives how long to wait before the next try.
fn once(pc: &mut Pc, keys: &mut Keys, inbox: &SharedInbox) -> Duration {
    const SOON: Duration = Duration::from_millis(500);
    let set = |d: Direct| {
        if let Ok(mut b) = inbox.lock() {
            b.direct = d;
        }
    };
    let Ok((wanted, now)) = inbox.lock().map(|b| (b.direct_wanted, b.direct)) else { return SOON };
    if !wanted {
        if !keys.is_empty() {
            keys.revoke(pc);
            *keys = Keys::default();
            let _ = std::fs::remove_file(&pc.file);
            note("the permission for Discord was given back");
        }
        // Why it was switched off stays to be read.
        if !matches!(now, Direct::Refused | Direct::Failed) {
            set(Direct::Off);
        }
        return SOON;
    }
    let Some(mut pipe) = (0..10).find_map(|n| Pipe::open(&format!(r"\\?\pipe\discord-ipc-{n}")).ok()) else {
        set(Direct::Closed);
        return Duration::from_secs(3);
    };
    pc.desk.is_for(pipe.owner());
    match talk(&mut pipe, pc, keys, inbox) {
        End::Unwanted => SOON,
        End::Lost(why) => {
            note(&format!("the connection to Discord was lost: {why}"));
            set(Direct::Closed);
            Duration::from_secs(5)
        }
        End::Refused => {
            note("Discord refused: this account is not invited as a tester of Luma OVR");
            set(Direct::Refused);
            SOON
        }
        End::Failed(why) => {
            note(&format!("the connection to Discord was given up: {why}"));
            set(Direct::Failed);
            SOON
        }
    }
}

struct Pipe {
    file: File,
    frames: Frames,
}

impl Pipe {
    fn open(path: &str) -> io::Result<Pipe> {
        Ok(Pipe { file: OpenOptions::new().read(true).write(true).open(path)?, frames: Frames::default() })
    }

    /// The process at the other end, 0 if Windows does not say.
    fn owner(&self) -> u32 {
        let mut id = 0;
        let _ = unsafe { GetNamedPipeServerProcessId(HANDLE(self.file.as_raw_handle()), &mut id) };
        id
    }
}

impl Line for Pipe {
    fn send(&mut self, op: u32, text: &str) -> io::Result<()> {
        self.file.write_all(&frame(op, text))
    }

    fn receive(&mut self, wait: Duration) -> io::Result<Option<(u32, String)>> {
        let start = Instant::now();
        loop {
            if let Some(m) = self.frames.next()? {
                return Ok(Some(m));
            }
            // Reading would wait for something to come, and nothing could be
            // sent meanwhile.
            let mut there = 0;
            unsafe { PeekNamedPipe(HANDLE(self.file.as_raw_handle()), None, 0, None, Some(&mut there), None) }?;
            if there > 0 {
                let mut part = vec![0; there as usize];
                let n = self.file.read(&mut part)?;
                self.frames.push(&part[..n]);
            } else if start.elapsed() >= wait {
                return Ok(None);
            } else {
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    }
}

struct Pc {
    file: PathBuf,
    desk: DiscordDesk,
}

impl Pc {
    fn kept(&self) -> Keys {
        let read = std::fs::read(&self.file).ok().and_then(|b| locked(&b, false).ok());
        read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

impl Host for Pc {
    fn post(&mut self, path: &str, fields: &[(&str, &str)]) -> io::Result<(u32, String)> {
        fetch::post("discord.com", &format!("/api/{path}"), &form(fields))
    }

    fn keep(&mut self, keys: &Keys) {
        let saved = serde_json::to_vec(keys).map_err(io::Error::from).and_then(|b| locked(&b, true)).and_then(|b| std::fs::write(&self.file, b));
        if let Err(e) = saved {
            crate::log_once("discord key", &format!("the permission for Discord could not be kept: {e}"));
        }
    }

    fn random(&mut self) -> [u8; 32] {
        let mut b = [0; 32];
        let ok = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        assert!(ok.is_ok(), "Windows gives random numbers");
        b
    }

    fn note(&mut self, what: &str) {
        note(what);
    }

    fn desk(&mut self) -> &mut dyn Desk {
        &mut self.desk
    }
}

/// Locks or unlocks something so that only this Windows user can read it.
fn locked(bytes: &[u8], lock: bool) -> io::Result<Vec<u8>> {
    let given = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
    let mut made = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock {
            CryptProtectData(&given, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made)?;
        } else {
            CryptUnprotectData(&given, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made)?;
        }
        let out = std::slice::from_raw_parts(made.pbData, made.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(made.pbData as _)));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE};

    #[test]
    fn keys_are_locked_and_come_back() {
        let secret = b"refresh me";
        let closed = locked(secret, true).unwrap();
        assert!(!closed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(locked(&closed, false).unwrap(), secret);
        assert!(locked(b"nonsense", false).is_err());
    }

    /// Over a real pipe, with a pretend Discord at the other end.
    #[test]
    fn messages_come_over_a_pipe() {
        let path = format!(r"\\.\pipe\luma-ovr-test-{}", std::process::id());
        let server = unsafe { CreateNamedPipeW(&HSTRING::from(&path), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0, None) };
        assert!(!server.is_invalid());
        let mut line = Pipe::open(&path).unwrap();
        let mut app = unsafe { <File as std::os::windows::io::FromRawHandle>::from_raw_handle(server.0) };
        assert_eq!(line.owner(), std::process::id());
        assert_eq!(line.receive(Duration::from_millis(50)).unwrap(), None);
        line.send(1, "hello").unwrap();
        let mut got = [0; 13];
        app.read_exact(&mut got).unwrap();
        assert_eq!(got[..], frame(1, "hello"));
        let answer = frame(1, &"x".repeat(3000));
        app.write_all(&answer[..5]).unwrap();
        assert_eq!(line.receive(Duration::from_millis(50)).unwrap(), None);
        app.write_all(&answer[5..]).unwrap();
        assert_eq!(line.receive(Duration::from_secs(1)).unwrap().unwrap().1.len(), 3000);
        drop(app);
        assert!(line.receive(Duration::from_secs(1)).is_err(), "it notices when Discord closes");
    }

    /// Ignored because it asks Discord's website.
    #[test]
    #[ignore]
    fn the_website_refuses_a_wrong_code() {
        let fields = [("grant_type", "refresh_token"), ("client_id", luma_ovr::discord::APP), ("refresh_token", "wrong")];
        let (status, answer) = Pc { file: PathBuf::new(), desk: DiscordDesk::new() }.post("oauth2/token", &fields).unwrap();
        println!("{status} {answer}");
        assert!((400..404).contains(&status) && answer.contains("invalid_grant"));
    }
}
