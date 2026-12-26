//! Asks Windows what is playing, in any program that shows up in its own media
//! controls: Spotify, browsers and most players. Titles are never logged.

use std::sync::Arc;
use std::time::{Duration, Instant};
use vr_overlay::media::{Press, SharedDeck, Song, COVER};
use windows::core::{Interface, Result};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, IStream};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

const EVERY: Duration = Duration::from_millis(500);
/// How soon to look again after a press, for buttons that feel alive.
const SOON: Duration = Duration::from_millis(120);
/// Covers often turn up a little after the title.
const COVER_WAIT: Duration = Duration::from_secs(4);

/// Starts looking in the background, for as long as someone holds the deck.
pub fn watch() -> SharedDeck {
    let deck = SharedDeck::default();
    let theirs = Arc::downgrade(&deck);
    let spawned = std::thread::Builder::new().name("player".into()).spawn(move || {
        let mut look = Look::default();
        let mut hurry = 0;
        while let Some(deck) = theirs.upgrade() {
            let presses = deck.presses(if hurry > 0 { SOON } else { EVERY });
            hurry = if presses.is_empty() { hurry - 1 } else { 8 }.max(0);
            match look.once(&presses) {
                Ok(song) => deck.set_song(song),
                Err(e) => {
                    crate::log_once("player", &format!("what is playing could not be read: {}", e.code()));
                    look = Look::default();
                    deck.set_song(None);
                    drop(deck);
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        }
    });
    if spawned.is_err() {
        crate::log("the media thread did not start");
    }
    deck
}

#[derive(Default)]
struct Look {
    manager: Option<Manager>,
    /// Title and artist, and when they were first seen.
    name: (String, String),
    since: Option<Instant>,
    cover: Option<Arc<Vec<u8>>>,
}

impl Look {
    fn once(&mut self, presses: &[Press]) -> Result<Option<Song>> {
        let manager = match &self.manager {
            Some(m) => m.clone(),
            None => self.manager.insert(Manager::RequestAsync()?.join()?).clone(),
        };
        let Some(session) = pick(&manager)? else { return Ok(None) };
        for p in presses {
            // A player that refuses just carries on; the menu shows the truth.
            let _ = match p {
                Press::Toggle => session.TryTogglePlayPauseAsync(),
                Press::Next => session.TrySkipNextAsync(),
                Press::Previous => session.TrySkipPreviousAsync(),
            }
            .and_then(|done| done.join());
        }
        // Players come and go: one that just closed is not an error.
        Ok(self.read(&session).ok().flatten())
    }

    fn read(&mut self, session: &Session) -> Result<Option<Song>> {
        let p = session.TryGetMediaPropertiesAsync()?.join()?;
        let name = (one_line(&p.Title()?.to_string()), one_line(&p.Artist()?.to_string()));
        if name.0.is_empty() {
            return Ok(None);
        }
        if name != self.name || self.since.is_none() {
            self.name = name;
            self.since = Some(Instant::now());
            self.cover = None;
        }
        // The first cover may still be the last song's, so look a while longer.
        let wait = if self.cover.is_some() { COVER_WAIT } else { 5 * COVER_WAIT };
        if self.since.is_some_and(|t| t.elapsed() < wait) {
            if let Some(c) = p.Thumbnail().ok().and_then(|t| cover(&t).ok()) {
                self.cover = Some(Arc::new(c));
            }
        }
        let info = session.GetPlaybackInfo()?;
        let can = info.Controls()?;
        Ok(Some(Song {
            title: self.name.0.clone(),
            artist: self.name.1.clone(),
            playing: info.PlaybackStatus()? == Playback::Playing,
            can_skip: can.IsNextEnabled()?,
            can_go_back: can.IsPreviousEnabled()?,
            cover: self.cover.clone(),
        }))
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Playback::Playing)
}

/// The program Windows' own media keys control, unless only another one plays.
fn pick(manager: &Manager) -> Result<Option<Session>> {
    let current = match manager.GetCurrentSession() {
        Ok(s) => s,
        // "Nothing there" comes back as an error that says success.
        Err(e) if e.code().is_ok() => return Ok(None),
        Err(e) => return Err(e),
    };
    if !is_playing(&current) {
        if let Some(s) = manager.GetSessions()?.into_iter().find(is_playing) {
            return Ok(Some(s));
        }
    }
    Ok(Some(current))
}

/// The middle square of the picture, at the size the menu wants.
fn cover(from: &IRandomAccessStreamReference) -> Result<Vec<u8>> {
    let stream = from.OpenReadAsync()?.join()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let side = w.min(h);
        let middle = wic.CreateBitmapClipper()?;
        let square = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        middle.Initialize(&frame, &square)?;
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&middle, COVER, COVER, WICBitmapInterpolationModeFant)?;
        let out = wic.CreateFormatConverter()?;
        out.Initialize(&small, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0; (COVER * COVER * 4) as usize];
        out.cast::<IWICBitmapSource>()?.CopyPixels(std::ptr::null(), COVER * 4, &mut px)?;
        for p in px.chunks_exact_mut(4) {
            p[3] = 255;
        }
        Ok(px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use windows::core::{h, w};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
    };
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
    use windows::Win32::System::WinRT::{ISystemMediaTransportControlsInterop, RoInitialize, RO_INIT_MULTITHREADED};
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn pump(seconds: f32) {
        let until = Instant::now() + Duration::from_secs_f32(seconds);
        while Instant::now() < until {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A pretend music player, seen and controlled through Windows. Needs a
    /// desktop: `cargo test -- --ignored a_real_player`.
    #[test]
    #[ignore]
    fn a_real_player_is_seen_and_obeys() {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let window = CreateWindowExW(Default::default(), w!("STATIC"), w!("player"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, None, None, None, None).unwrap();
            let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().unwrap();
            let c: SystemMediaTransportControls = interop.GetForWindow(window).unwrap();
            c.SetIsEnabled(true).unwrap();
            c.SetIsPlayEnabled(true).unwrap();
            c.SetIsPauseEnabled(true).unwrap();
            c.SetIsNextEnabled(true).unwrap();
            let (tell, told) = channel();
            c.ButtonPressed(&TypedEventHandler::new(move |_, a: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let _ = tell.send(a.ok()?.Button()?);
                Ok(())
            }))
            .unwrap();
            let mut art = tiny_skia::Pixmap::new(200, 100).unwrap();
            art.fill(tiny_skia::Color::from_rgba8(200, 40, 20, 255));
            let stream = InMemoryRandomAccessStream::new().unwrap();
            let writer = DataWriter::CreateDataWriter(&stream).unwrap();
            writer.WriteBytes(&art.encode_png().unwrap()).unwrap();
            writer.StoreAsync().unwrap().join().unwrap();
            let show = c.DisplayUpdater().unwrap();
            show.SetType(MediaPlaybackType::Music).unwrap();
            show.MusicProperties().unwrap().SetTitle(h!("Night Drive")).unwrap();
            show.MusicProperties().unwrap().SetArtist(h!("The Testers")).unwrap();
            show.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream).unwrap()).unwrap();
            show.Update().unwrap();
            c.SetPlaybackStatus(MediaPlaybackStatus::Playing).unwrap();

            let deck = watch();
            for _ in 0..40 {
                pump(0.25);
                if deck.song().is_some_and(|s| s.cover.is_some()) {
                    break;
                }
            }
            let m = Manager::RequestAsync().unwrap().join().unwrap();
            println!("sessions {:?}, current {:?}", m.GetSessions().and_then(|s| s.Size()), m.GetCurrentSession().map(|_| ()));
            for s in m.GetSessions().unwrap() {
                let p = s.TryGetMediaPropertiesAsync().unwrap().join();
                println!("title {:?}, {:?}", p.as_ref().map(|p| p.Title()), s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()));
                println!("cover {:?}", p.and_then(|p| p.Thumbnail()).and_then(|t| cover(&t)).map(|c| c.len()));
            }
            let song = deck.song().expect("the song is seen");
            assert_eq!((song.title.as_str(), song.artist.as_str()), ("Night Drive", "The Testers"));
            assert_eq!((song.playing, song.can_skip, song.can_go_back), (true, true, false));
            let art = song.cover.expect("a cover");
            assert_eq!(&art[..4], [200, 40, 20, 255]);
            deck.press(Press::Next);
            deck.press(Press::Toggle);
            pump(2.0);
            let got: Vec<_> = told.try_iter().collect();
            assert_eq!(got, [SystemMediaTransportControlsButton::Next, SystemMediaTransportControlsButton::Pause]);
            c.SetPlaybackStatus(MediaPlaybackStatus::Paused).unwrap();
            pump(1.5);
            assert!(!deck.song().unwrap().playing);
            c.SetIsEnabled(false).unwrap();
            pump(1.5);
            assert_eq!(deck.song(), None);
        }
    }
}
