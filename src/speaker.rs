//! Plays the keyboard's clicks on the device Windows plays sound on. SteamVR
//! makes that the headset while it runs. Nothing exists until the first click,
//! and nothing is open while the keyboard is not being used.

use luma_ovr::click::{Click, Clicks, RATE};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentThread, SetThreadPriority, WaitForSingleObject, THREAD_PRIORITY_ABOVE_NORMAL};

/// The device stays open this long after the last sign of typing.
const KEEP: Duration = Duration::from_secs(20);
/// How often to look whether Windows plays elsewhere now.
const LOOK: Duration = Duration::from_secs(2);
/// After trouble, clicks are skipped for this long.
const REST: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Speaker(Option<Sender<Click>>);

impl Speaker {
    pub fn tell(&mut self, click: Click) {
        let to = self.0.get_or_insert_with(|| {
            let (to, orders) = channel();
            if std::thread::Builder::new().name("clicks".into()).spawn(move || work(&orders)).is_err() {
                crate::log("the thread for key clicks did not start");
            }
            to
        });
        let _ = to.send(click);
    }
}

/// Why a device was closed again.
enum Closed {
    Unused,
    Moved,
}

/// Until the speaker is dropped.
fn work(orders: &Receiver<Click>) {
    // It does next to nothing, but late clicks are worse than none.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    let mut clicks = Clicks::default();
    let mut trouble: Option<Instant> = None;
    while let Ok(first) = orders.recv() {
        if trouble.is_some_and(|t| t.elapsed() < REST) {
            continue;
        }
        clicks.start(first);
        loop {
            let opened = Instant::now();
            match play(orders, &mut clicks) {
                Ok(Closed::Moved) => {}
                Ok(Closed::Unused) => break,
                // The device was most likely unplugged. Try the next one.
                Err(_) if opened.elapsed() > REST => {}
                Err(e) => {
                    crate::log_once("clicks", &format!("key clicks cannot be played: {e}"));
                    trouble = Some(Instant::now());
                    break;
                }
            }
        }
        clicks.silence();
    }
}

fn play(orders: &Receiver<Click>, clicks: &mut Clicks) -> Result<Closed> {
    let out = Output::open()?;
    let (mut used, mut looked) = (Instant::now(), Instant::now());
    loop {
        out.wait();
        loop {
            match orders.try_recv() {
                Ok(c) => {
                    used = Instant::now();
                    clicks.start(c);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(Closed::Unused),
            }
        }
        out.fill(clicks)?;
        if used.elapsed() > KEEP {
            return Ok(Closed::Unused);
        }
        if looked.elapsed() > LOOK {
            looked = Instant::now();
            if Output::chosen()?.1 != out.id {
                return Ok(Closed::Moved);
            }
        }
    }
}

/// An open playback device.
struct Output {
    id: String,
    client: IAudioClient,
    render: IAudioRenderClient,
    /// Set by Windows whenever it wants more sound.
    wants: Event,
    room: u32,
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Output {
    fn chosen() -> Result<(IMMDevice, String)> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let id = device.GetId()?;
            let name = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as *const _));
            Ok((device, name))
        }
    }

    fn open() -> Result<Output> {
        let (device, id) = Output::chosen()?;
        // Windows turns this into whatever the device takes.
        let format = WAVEFORMATEX {
            wFormatTag: 3, // floating point
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // No length asked for: the shortest that works, so that a click
            // is heard right after the press.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None)?;
            let wants = Event(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(wants.0)?;
            let room = client.GetBufferSize()?;
            let render = client.GetService()?;
            let out = Output { id, client, render, wants, room };
            out.fill(&mut Clicks::default())?;
            out.client.Start()?;
            Ok(out)
        }
    }

    fn wait(&self) {
        // Not forever, so that a device that went away is noticed.
        unsafe { WaitForSingleObject(self.wants.0, 200) };
    }

    fn fill(&self, clicks: &mut Clicks) -> Result<()> {
        unsafe {
            let free = self.room - self.client.GetCurrentPadding()?.min(self.room);
            if free == 0 {
                return Ok(());
            }
            let to = self.render.GetBuffer(free)?;
            clicks.fill(std::slice::from_raw_parts_mut(to as *mut [f32; 2], free as usize));
            self.render.ReleaseBuffer(free, 0)
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_or_gives_up_quietly_and_ends_with_the_app() {
        crate::window::stay_ready();
        let (to, orders) = channel();
        let worker = std::thread::spawn(move || work(&orders));
        for _ in 0..3 {
            to.send(Click::Now { volume: 0.2, deep: false }).unwrap();
            std::thread::sleep(Duration::from_millis(60));
        }
        match Output::open() {
            Ok(o) => println!("{} opened, {} frames", o.id, o.room),
            Err(e) => println!("nothing plays sound here: {e}"),
        }
        drop(to);
        worker.join().expect("it ends without a crash");
    }

    #[test]
    fn nothing_runs_before_the_first_click() {
        assert!(Speaker::default().0.is_none());
    }
}
