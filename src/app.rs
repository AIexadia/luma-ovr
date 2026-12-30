//! Joins the stage to the real world: SteamVR, the graphics card and Windows.

use crate::camera::Camera;
use crate::capture::{monitors, Capture};
use crate::drag::{self, Grip, PutBack};
use crate::game::PasteToGame;
use crate::gfx::{Cutout, Gfx, Target};
use crate::icon::Icons;
use crate::speaker::Speaker;
use crate::touch::Fingers;
use crate::vr::{Autostart, Input, Overlay, Vr};
use crate::window::{self, WindowCapture};
use crate::{mouse, typing};
use glam::Vec2;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use luma_ovr::chatbox::Caption;
use luma_ovr::config::{Config, ScreenConfig, Source};
use luma_ovr::media::SharedDeck;
use luma_ovr::stats::SharedGauge;
use luma_ovr::paste::News;
use luma_ovr::pointer::to_absolute;
use luma_ovr::stage::{Button, Desktop, Frame, Landing, Layer, Shown, Stage};
use luma_ovr::ui::{self, Dashboard, Panel};
use luma_ovr::gesture::Gesture;
use luma_ovr::keyboard::Keyboard;
use luma_ovr::messages::SharedInbox;
use luma_ovr::wrist::Wrist;
use luma_ovr::update::SharedUpdates;
use luma_ovr::click::Click;
use luma_ovr::voice::SharedVoice;
use luma_ovr::widget::{Key, Mods, Widget};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};

type Res<T> = Result<T, String>;

fn text(e: windows::core::Error) -> String {
    e.to_string()
}

enum Picture {
    Monitor(Capture),
    Window(WindowCapture),
}

/// Where one screen gets its pictures from.
struct Feed {
    source: Source,
    /// None while the monitor or window is not there.
    picture: Option<Picture>,
    retry_at: Instant,
    pictured_at: Instant,
    fresh: bool,
}

impl Feed {
    fn new(source: Source) -> Feed {
        let now = Instant::now();
        Feed { source, picture: None, retry_at: now, pictured_at: now, fresh: false }
    }

    fn target(&self) -> Option<&Target> {
        match self.picture.as_ref()? {
            Picture::Monitor(c) => c.ready().then_some(&c.target),
            Picture::Window(w) => w.target.as_ref(),
        }
    }

    fn window(&self) -> Option<HWND> {
        match &self.picture {
            Some(Picture::Window(w)) => Some(w.window),
            _ => None,
        }
    }

    /// Left, top, width, height on the virtual desktop.
    fn area(&self) -> Option<[i32; 4]> {
        match self.picture.as_ref()? {
            Picture::Monitor(c) => Some(c.area),
            Picture::Window(w) => window::area(w.window),
        }
    }
}

/// The mouse button that a hand holds down on a screen.
struct Press {
    screen: u64,
    grip: Grip,
    /// Where the screen's window was. It may move or grow along with the
    /// mouse, and must not take the mouse with it in turn.
    area: [i32; 4],
    /// The part of the screen's picture that was pressed.
    cutout: Option<Cutout>,
    /// The screen that something is held over, since when, and when its window
    /// was last brought to the front.
    over: Option<(u64, u32)>,
    raised_at: Option<Instant>,
    /// The last window asked whether it takes drops, and its answer.
    asked: Option<(HWND, bool)>,
}

/// Everything the stage may do to the PC.
struct Pc {
    // Dropped first: textures before the device.
    feeds: HashMap<u64, Feed>,
    gfx: Gfx,
    adapter: IDXGIAdapter1,
    input: Input,
    manifest: PathBuf,
    autostart: Autostart,
    speaker: Speaker,
    picture_wanted: bool,
    paste: PasteToGame,
    focus: window::Focus,
    icons: Icons,
    pointed: Option<(u64, Vec2)>,
    sent: Option<(i32, i32)>,
    press: Option<Press>,
    /// Something carried is on its way back.
    put_back: Option<PutBack>,
    fingers: Fingers,
    /// Pinching something that cannot be reached: nothing until let go.
    no_pinch: bool,
    /// The first few clicks are noted, to check that aim and mouse agree.
    clicks_logged: u32,
    /// New pictures of screens so far.
    pictures: u32,
}

impl Pc {
    fn connect(&self, source: &Source) -> Res<Option<Picture>> {
        Ok(match source {
            Source::Monitor(n) => match monitors(&self.adapter).into_iter().nth(*n) {
                Some(o) => Some(Picture::Monitor(Capture::new(&self.gfx, o).map_err(text)?)),
                None => None,
            },
            Source::Window { .. } => {
                let taken: Vec<_> = self.feeds.values().filter_map(Feed::window).collect();
                match window::find(source, &taken) {
                    Some(w) => Some(Picture::Window(WindowCapture::new(&self.gfx, w).map_err(text)?)),
                    None => None,
                }
            }
        })
    }

    /// Keeps one feed per screen and fetches the pictures that are due.
    fn update<'a>(&mut self, screens: impl Iterator<Item = (u64, &'a ScreenConfig, Option<u32>)>) {
        let screens: Vec<_> = screens.collect();
        self.feeds.retain(|id, f| screens.iter().any(|(i, c, _)| i == id && c.source == f.source));
        for (id, c, _) in &screens {
            self.feeds.entry(*id).or_insert_with(|| Feed::new(c.source.clone()));
        }
        // One new picture a frame, the longest waiting first. Several at once
        // would all land in the same frame of the game.
        let mut waiting: Vec<_> = screens.iter().filter_map(|(id, _, rate)| Some((*id, (*rate)?))).collect();
        waiting.sort_by_key(|(id, _)| self.feeds[id].pictured_at);
        for (id, fps) in waiting {
            let Some(mut f) = self.feeds.remove(&id) else { continue };
            let new = self.refresh(&mut f, fps);
            self.feeds.insert(id, f);
            if new {
                self.pictures += 1;
                break;
            }
        }
    }

    /// True if there is a new picture.
    fn refresh(&self, f: &mut Feed, fps: u32) -> bool {
        let now = Instant::now();
        if matches!(&f.picture, Some(Picture::Window(w)) if !w.open()) {
            f.picture = None;
        }
        if f.picture.is_none() {
            if now < f.retry_at {
                return false;
            }
            f.retry_at = now + Duration::from_millis(1500);
            match self.connect(&f.source) {
                Ok(p) => f.picture = p,
                Err(e) => crate::log_once("connect", &format!("a screen could not be read yet: {e}")),
            }
        }
        // A little early is fine: frames arrive in steps of the headset's rate.
        if fps != 0 && f.pictured_at.elapsed().as_secs_f32() < 0.9 / fps as f32 {
            return false;
        }
        let new = match &mut f.picture {
            Some(Picture::Monitor(c)) => c.update(&self.gfx),
            Some(Picture::Window(w)) => match w.update(&self.gfx) {
                Ok(new) => new,
                Err(e) => {
                    crate::log_once("window", &format!("a window could not be read: {e}"));
                    f.picture = None;
                    false
                }
            },
            None => false,
        };
        if new {
            f.pictured_at = now;
            f.fresh = true;
        }
        new
    }

    /// Puts the mouse where the pointer is. False if another window is in the
    /// way there, as moving would only reach that one.
    fn follow(&mut self) -> bool {
        let Some((id, uv)) = self.pointed else { return false };
        let Some(f) = self.feeds.get(&id) else { return false };
        let Some(area) = self.area(id) else { return false };
        let (x, y) = pixel(uv, area);
        let held = || self.press.as_ref().is_some_and(|p| p.screen == id && p.grip.has_mouse());
        if f.window().is_some_and(|w| !window::uncovered(w, x, y)) && !held() {
            return false;
        }
        self.move_to(to_absolute(uv, area, mouse::desktop()));
        true
    }

    fn move_to(&mut self, to: (i32, i32)) {
        if self.sent != Some(to) {
            mouse::move_to(to);
            self.sent = Some(to);
        }
    }

    /// Where a screen is on the virtual desktop, for the mouse.
    fn area(&self, screen: u64) -> Option<[i32; 4]> {
        match &self.press {
            Some(p) if p.screen == screen => Some(p.area),
            _ => self.feeds.get(&screen)?.area(),
        }
    }

    /// Lets go of what is on its way back, now if `at_once`.
    fn finish_putting_back(&mut self, at_once: bool) {
        if let Some(mut p) = self.put_back.take() {
            if at_once {
                p.finish();
            } else if !p.step() {
                self.put_back = Some(p);
            }
        }
    }

    /// Where a pinch touches the desktop. None if another window is in the way.
    fn touched(&self, screen: u64, uv: [Vec2; 2]) -> Option<[(i32, i32); 2]> {
        let f = self.feeds.get(&screen)?;
        let area = f.area()?;
        let at = uv.map(|uv| {
            let on = |i: usize, t: f32| area[i] + ((t.clamp(0.0, 1.0) * area[i + 2] as f32) as i32).clamp(1, (area[i + 2] - 2).max(1));
            (on(0, uv.x), on(1, uv.y))
        });
        // Once down, fingers belong to their window wherever they go.
        let free = self.fingers.are_down() || f.window().is_none_or(|w| at.iter().all(|p| window::uncovered(w, p.0, p.1)));
        free.then_some(at)
    }

    fn note_click(&mut self) {
        if self.clicks_logged < 8 {
            self.clicks_logged += 1;
            let Some((id, uv)) = self.pointed else { return };
            let area = self.feeds.get(&id).and_then(Feed::area);
            crate::log(&format!("click aimed at {uv} of {area:?}, Windows put the mouse at {:?}", mouse::position()));
        }
    }
}

impl Desktop for Pc {
    fn aspect(&self, screen: u64) -> Option<f32> {
        let (w, h) = self.feeds.get(&screen)?.target()?.size;
        Some(h as f32 / w as f32)
    }

    fn choices(&mut self) -> Vec<(Source, String)> {
        let screens = monitors(&self.adapter).len();
        let mut list: Vec<_> = (0..screens).map(|n| (Source::Monitor(n), String::new())).collect();
        list.extend(window::all().into_iter().map(|(w, s)| {
            let Source::Window { exe, .. } = &s else { return (s, String::new()) };
            let detail = exe.trim_end_matches(".exe").to_string();
            // Titles change. A window on a screen is known by the title it had.
            let known = self.feeds.values().find(|f| f.window() == Some(w)).map(|f| f.source.clone());
            (known.unwrap_or(s), detail)
        }));
        list
    }

    fn name(&self, screen: u64) -> Option<String> {
        let now = self.feeds.get(&screen)?.window().map(window::title);
        now.filter(|t| !t.is_empty())
    }

    fn icon(&mut self, source: &Source) -> Option<ui::star::Icon> {
        self.icons.of(source)
    }

    fn focus(&mut self, screen: u64) {
        if let Some(w) = self.feeds.get(&screen).and_then(Feed::window) {
            self.focus.give(w);
        }
    }

    fn unfocus(&mut self, next: Option<u64>) {
        self.focus.hand_on(next.and_then(|id| self.feeds.get(&id)?.window()));
    }

    fn point(&mut self, screen: u64, uv: Vec2) {
        self.pointed = Some((screen, uv));
        if self.put_back.is_none() {
            self.follow();
        }
    }

    fn carries(&mut self) -> bool {
        self.press.as_ref().is_some_and(|p| p.grip.load().is_some())
    }

    fn carry_to(&mut self, screen: u64, uv: Vec2) -> Landing {
        self.pointed = Some((screen, uv));
        let window = self.feeds.get(&screen).and_then(Feed::window);
        let area = self.area(screen);
        let Some(p) = &mut self.press else { return Landing::Blocked };
        let frames = p.over.filter(|o| o.0 == screen).map_or(0, |o| o.1 + 1);
        if frames == 0 {
            p.raised_at = None;
        }
        p.over = Some((screen, frames));
        let load = p.grip.load();
        // A window that is carried is under the mouse all the way.
        let free = |at: (i32, i32)| {
            window.is_none_or(|w| window::uncovered(w, at.0, at.1) || load == Some(drag::Load::Window(window::at(at))))
        };
        let mut spot = area.map(|a| pixel(uv, a));
        if let Some(w) = window.filter(|_| !spot.is_some_and(free)) {
            // It takes a moment, and may not work. Do not keep hammering.
            if p.raised_at.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
                p.raised_at = Some(Instant::now());
                window::raise(w);
            }
            spot = spot.filter(|s| free(*s));
        }
        let (Some(area), Some(spot)) = (area, spot) else { return Landing::Blocked };
        if load == Some(drag::Load::Item) {
            let top = window::at(spot);
            if p.asked.is_none_or(|a| a.0 != top) {
                p.asked = Some((top, drag::refuses(top)));
            }
        }
        let refused = load == Some(drag::Load::Item) && p.asked.is_some_and(|a| a.1);
        // Programs only take notice of a mouse that moves, so it trembles by a
        // pixel when it arrives.
        let mut to = uv;
        if frames < 8 && frames % 2 == 1 {
            to.x += if uv.x > 0.5 { -1.5 } else { 1.5 } / area[2] as f32;
        }
        self.move_to(to_absolute(to, area, mouse::desktop()));
        if refused { Landing::Refused } else { Landing::Ready }
    }

    fn put_back(&mut self, screen: u64, uv: Vec2) {
        self.carry_to(screen, uv);
        if let Some(p) = self.press.take() {
            self.put_back = Some(PutBack::new(p.grip));
        }
    }

    fn carried_picture(&mut self) -> Option<Pixmap> {
        let cutout = self.press.as_mut()?.cutout.take()?;
        match self.gfx.look_at(&cutout) {
            Ok(p) => p,
            Err(e) => {
                crate::log_once("cutout", &format!("no picture of what is carried: {e}"));
                None
            }
        }
    }

    fn button(&mut self, screen: u64, button: Button, down: bool) {
        self.finish_putting_back(true);
        if !down {
            self.press = None;
            return mouse::button(button, false);
        }
        if !self.follow() {
            if let Some(w) = self.feeds.get(&screen).and_then(Feed::window) {
                window::raise(w);
            }
            // Still covered: better no click than one on the wrong window.
            if !self.follow() {
                return crate::log_once("covered", "a window could not be brought to the front, so the click was dropped");
            }
        }
        self.note_click();
        if let (Some((_, uv)), Some(area)) = (self.pointed, self.area(screen)) {
            let target = self.feeds.get(&screen).and_then(Feed::target);
            let cutout = target.and_then(|t| self.gfx.cut_out(t, uv, window::scale()).ok());
            let grip = Grip::new(button, pixel(uv, area));
            self.press = Some(Press { screen, grip, area, cutout, over: None, raised_at: None, asked: None });
        }
        mouse::button(button, true);
    }

    fn wheel(&mut self, _: u64, amount: i32, sideways: bool) {
        if self.follow() {
            if sideways {
                mouse::wheel_sideways(amount);
            } else {
                mouse::wheel(amount);
            }
        }
    }

    fn pinch(&mut self, screen: u64, fingers: Option<[Vec2; 2]>) {
        let Some(uv) = fingers else {
            self.fingers.lift();
            self.no_pinch = false;
            // Touching hides the mouse; moving it brings it back.
            self.sent = None;
            return;
        };
        self.finish_putting_back(true);
        if self.no_pinch {
            return;
        }
        let mut at = self.touched(screen, uv);
        if at.is_none() {
            if let Some(w) = self.feeds.get(&screen).and_then(Feed::window) {
                window::raise(w);
                at = self.touched(screen, uv);
            }
        }
        let done = at.map(|at| self.fingers.hold(at));
        if !matches!(done, Some(Ok(()))) {
            crate::log_once("pinch", &format!("a pinch did not reach its window: {done:?}"));
            self.no_pinch = true;
        }
    }

    fn char(&mut self, c: char, mods: Mods) {
        typing::char(c, mods);
    }

    fn key(&mut self, key: Key, mods: Mods) {
        typing::key(key, mods);
    }

    fn shortcut(&mut self, key: u16, mods: Mods) {
        typing::tap(key, mods);
    }

    fn note(&mut self, hand: usize, note: luma_ovr::melody::Note) {
        self.input.note(hand, note);
    }

    fn buzz(&mut self, hand: usize, strength: f32) {
        self.input.buzz(hand, strength);
    }

    fn click(&mut self, click: Click) {
        self.speaker.tell(click);
    }

    fn take_picture(&mut self) {
        self.picture_wanted = true;
    }

    fn paste_to_game(&mut self) {
        self.paste.start();
    }

    fn paste_news(&self) -> News {
        self.paste.news()
    }

    fn log(&mut self, line: &str) {
        crate::log(line);
    }

    fn start_with_steamvr(&mut self, on: bool) -> Result<(), String> {
        self.autostart.set(&self.manifest, on)
    }
}

/// The pixel of the virtual desktop at a spot on a screen.
fn pixel(uv: Vec2, area: [i32; 4]) -> (i32, i32) {
    let at = |i: usize, t: f32| area[i] + ((t.clamp(0.0, 1.0) * area[i + 2] as f32) as i32).min(area[i + 2] - 1);
    (at(0, uv.x), at(1, uv.y))
}

/// An overlay, the texture it shows and what was last asked of it.
struct Quad {
    overlay: Overlay,
    target: Option<Target>,
    shown: Option<Shown>,
    ready: bool,
    /// When SteamVR last got the texture, and when it was last told the rest.
    sent_at: Instant,
    told_at: Instant,
}

impl Quad {
    fn new(overlay: Overlay) -> Quad {
        let now = Instant::now();
        Quad { overlay, target: None, shown: None, ready: false, sent_at: now, told_at: now }
    }
}

pub struct App {
    // Dropped in this order: textures before the connection to SteamVR.
    camera: Camera,
    quads: HashMap<Layer, Quad>,
    pc: Pc,
    stage: Stage,
    config_path: PathBuf,
    last_tick: Instant,
    failures: u32,
    load: Load,
    vr: Vr,
}

/// Once in a while everything that shows is told to SteamVR again, so that
/// nothing it forgets stays lost.
const RENEW: Duration = Duration::from_secs(5);

const SHORTEST: Duration = Duration::from_millis(4);

/// Notes now and then in the log what the app costs, for when a game runs
/// badly beside it.
struct Load {
    since: Instant,
    frames: u32,
    busy: Duration,
    worst: Duration,
    pictures: u32,
    notes: u32,
}

impl Load {
    fn new() -> Load {
        Load { since: Instant::now(), frames: 0, busy: Duration::ZERO, worst: Duration::ZERO, pictures: 0, notes: 0 }
    }

    fn add(&mut self, took: Duration, pictures: u32) {
        self.frames += 1;
        self.busy += took;
        self.worst = self.worst.max(took);
        let after = if self.notes == 0 { 30 } else { 300 };
        let seconds = self.since.elapsed().as_secs_f32();
        if seconds > after as f32 && self.notes < 24 {
            let each = self.busy.as_secs_f32() * 1000.0 / self.frames as f32;
            let worst = self.worst.as_secs_f32() * 1000.0;
            let (rate, new) = (self.frames as f32 / seconds, (pictures - self.pictures) as f32 / seconds);
            crate::log(&format!("load over {seconds:.0} s: {rate:.0} frames a second at {each:.2} ms, worst {worst:.1} ms, {new:.0} screen pictures a second"));
            *self = Load { pictures, notes: self.notes + 1, ..Load::new() };
        }
    }
}

impl App {
    pub fn new(mut vr: Vr, folder: &Path, inbox: SharedInbox, deck: SharedDeck, gauge: SharedGauge, voice: SharedVoice, updates: SharedUpdates) -> Res<App> {
        let config_path = folder.join("settings.json");
        let config = Config::load(&config_path);
        let input = vr.load_input(&folder.join("input").join("actions.json"))?;
        vr.take_input_priority();
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(text)?;
        let adapter = unsafe { factory.EnumAdapters1(vr.adapter()) }.map_err(text)?;
        let gfx = Gfx::new(&adapter).map_err(text)?;
        crate::log(&format!("{} monitor(s) on the headset's graphics card", monitors(&adapter).len()));

        let manifest = folder.join("app.vrmanifest");
        let autostart = vr.autostart();
        let starts = autostart.is_on();
        if starts {
            // The folder may have been moved since.
            if let Err(e) = autostart.set(&manifest, true) {
                crate::log(&e);
            }
        }
        let (dashboard, thumb) = vr.create_dashboard("luma-ovr.dashboard", "Luma OVR", Dashboard::SIZE)?;
        thumb.picture(&ui::app_icon(&config.theme))?;
        let quads = HashMap::from([(Layer::Dashboard, Quad::new(dashboard))]);
        // The wrist menu writes the song here, and the keyboard tells VRChat.
        let caption = Caption::default();
        let widgets: Vec<Box<dyn Widget>> = vec![
            Box::new(Keyboard::new(&saved(&config, "keyboard")).captioned(caption.clone()).hearing(voice).replying(inbox.clone())),
            Box::new(Wrist::new(&saved(&config, "wrist"), inbox, crate::notify::clock).playing(deck, caption).measured_by(gauge)),
            Box::new(Gesture::new(&saved(&config, "gesture"))),
        ];
        Ok(App {
            camera: Camera::new(&vr)?,
            quads,
            pc: Pc {
                feeds: HashMap::new(),
                gfx,
                adapter,
                input,
                manifest,
                autostart,
                speaker: Speaker::default(),
                picture_wanted: false,
                paste: PasteToGame::new(vr.scene()),
                focus: window::Focus::default(),
                icons: Icons::default(),
                pointed: None,
                sent: None,
                press: None,
                put_back: None,
                fingers: Fingers::default(),
                no_pinch: false,
                clicks_logged: 0,
                pictures: 0,
            },
            stage: Stage::new(config, widgets, starts).updating(updates),
            config_path,
            last_tick: Instant::now(),
            failures: 0,
            load: Load::new(),
            vr,
        })
    }

    /// Runs until the person or SteamVR closes the app. An error means the
    /// graphics or SteamVR state was lost and the app should start over.
    pub fn run(&mut self) -> Res<()> {
        let result = self.run_until_told();
        // Whatever happened, let go of the mouse and keep the settings.
        let frame = Frame { dt: 0.0, head: None, hands: Default::default(), devices: Vec::new(), dashboard_open: false, framing: false, tab: Vec::new() };
        self.stage.tick(frame, &mut self.pc);
        while self.pc.put_back.is_some() {
            self.pc.finish_putting_back(false);
            std::thread::sleep(Duration::from_millis(8));
        }
        self.save(&self.stage.config());
        result
    }

    fn run_until_told(&mut self) -> Res<()> {
        while !self.stage.quit() {
            if !self.vr.wait_frame() {
                std::thread::sleep(Duration::from_millis(8));
            }
            // Never faster than any headset, should SteamVR not make it wait.
            if let Some(early) = SHORTEST.checked_sub(self.last_tick.elapsed()) {
                std::thread::sleep(early);
            }
            if self.vr.should_quit() {
                break;
            }
            let start = Instant::now();
            self.tick()?;
            self.load.add(start.elapsed(), self.pc.pictures);
        }
        Ok(())
    }

    fn tick(&mut self) -> Res<()> {
        let dt = self.last_tick.elapsed().as_secs_f32().min(0.1);
        self.last_tick = Instant::now();
        self.pc.update(self.stage.screens());
        self.pc.paste.tick(dt);
        self.pc.focus.tick();
        self.pc.finish_putting_back(false);
        if !self.pc.gfx.alive() {
            return Err("the graphics driver was reset".into());
        }
        let (head, devices) = self.vr.tracked();
        let dashboard_open = self.vr.dashboard_open();
        // SteamVR keeps honouring the last request for buttons until it hears
        // otherwise, so this is asked every frame, even when nothing is wanted.
        // Skipping it once left triggers dead everywhere.
        let seeing = head.filter(|_| !dashboard_open);
        let framing = self.camera.busy();
        let wants = |hands: [bool; 2]| hands.map(|w| seeing.is_some() && (w || framing));
        let hands = self.pc.input.read(wants(self.stage.reads_buttons()), wants(self.stage.wants_buttons()));
        match seeing {
            Some(head) => {
                let free = self.stage.hands_free();
                self.camera.tick(&self.vr, &self.pc.gfx, &self.pc.input, &hands, &devices, head, free, self.stage.settings(), dt);
            }
            None => self.camera.pause(),
        }
        let framing = self.camera.busy();
        let tab = self.quads[&Layer::Dashboard].overlay.mouse(Dashboard::SIZE.1 as f32);
        self.stage.tick(Frame { dt, head, hands, devices, dashboard_open, framing, tab }, &mut self.pc);
        if std::mem::take(&mut self.pc.picture_wanted) {
            self.camera.arm();
        }
        let tab_sent = self.quads[&Layer::Dashboard].sent_at;
        if dashboard_open && tab_sent.elapsed() > RENEW {
            self.submit(Layer::Dashboard)?;
        }
        self.show()?;
        if let Some(c) = self.stage.save_due() {
            self.save(&c);
        }
        Ok(())
    }

    fn save(&self, config: &Config) {
        if let Err(e) = config.save(&self.config_path) {
            crate::log_once("save", &format!("settings were not saved: {e}"));
        }
    }

    fn quad(&mut self, layer: Layer) -> Res<&mut Quad> {
        use std::collections::hash_map::Entry;
        Ok(match self.quads.entry(layer) {
            Entry::Occupied(q) => q.into_mut(),
            Entry::Vacant(v) => {
                let key = format!("luma-ovr.{layer:?}").to_lowercase().replace(['(', ')'], "-");
                let overlay = self.vr.create_overlay(&key, "Luma OVR")?;
                v.insert(Quad::new(overlay))
            }
        })
    }

    fn draw(&mut self, layer: Layer, picture: &Pixmap) -> Res<()> {
        let size = (picture.width(), picture.height());
        if self.quad(layer)?.target.as_ref().is_none_or(|t| t.size != size) {
            let target = self.pc.gfx.target(size).map_err(text)?;
            self.quad(layer)?.target = Some(target);
        }
        if let Some(t) = &self.quads[&layer].target {
            self.pc.gfx.show(t, picture).map_err(text)?;
        }
        self.submit(layer)
    }

    /// Hands a layer's texture to SteamVR.
    fn submit(&mut self, layer: Layer) -> Res<()> {
        let feed = match layer {
            Layer::Screen(id) => self.pc.feeds.get(&id).and_then(Feed::target),
            _ => None,
        };
        let Some(q) = self.quads.get_mut(&layer) else { return Ok(()) };
        let Some(t) = feed.or(q.target.as_ref()) else { return Ok(()) };
        match q.overlay.texture(t.raw()) {
            Ok(()) => {
                q.ready = true;
                q.sent_at = Instant::now();
                self.failures = 0;
            }
            // SteamVR is sometimes busy for a moment. Only a lasting refusal
            // is worth starting over for.
            Err(e) => {
                crate::log_once("texture", &e);
                self.failures += 1;
                if self.failures > 300 {
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn show(&mut self) -> Res<()> {
        for (layer, picture) in self.stage.pictures() {
            self.draw(layer, &picture)?;
        }
        let layers = self.stage.layers();
        // One at a time: all at once is a hitch in the game.
        let due = |l: &Layer| self.quads.get(l).filter(|q| q.shown.is_some() && q.told_at.elapsed() > RENEW).map(|q| q.told_at);
        if let Some(l) = layers.iter().map(|s| s.layer).filter(|l| due(l).is_some()).min_by_key(|l| due(l)) {
            if self.quads[&l].sent_at.elapsed() > RENEW {
                self.submit(l)?;
            }
            if let Some(q) = self.quads.get_mut(&l) {
                q.shown = None;
            }
        }
        // Screens that were closed take their overlay with them.
        let open: Vec<_> = self.stage.screens().map(|s| s.0).collect();
        self.quads.retain(|l, q| {
            let keep = !matches!(l, Layer::Screen(id) | Layer::Star(id) if !open.contains(id));
            if !keep {
                q.overlay.destroy();
            }
            keep
        });
        for s in &layers {
            if let Layer::Screen(id) = s.layer {
                let new = !self.quads.contains_key(&s.layer);
                self.quad(s.layer)?;
                let fresh = self.pc.feeds.get_mut(&id).is_some_and(|f| std::mem::take(&mut f.fresh));
                if fresh || new {
                    self.submit(s.layer)?;
                }
            }
            let q = &self.quads[&s.layer];
            let back = q.shown.is_none() && q.sent_at.elapsed() > RENEW;
            if back || !q.ready && q.target.is_some() {
                // Back after being away, or refused before.
                self.submit(s.layer)?;
            }
            let q = self.quad(s.layer)?;
            if q.ready {
                let pixels = q.target.as_ref().map_or((1, 1), |t| t.size);
                q.overlay.present(s, q.shown.as_ref(), pixels);
                if q.shown.is_none() {
                    q.told_at = Instant::now();
                }
                q.shown = Some(*s);
            }
        }
        for (l, q) in &mut self.quads {
            if q.shown.is_some() && !layers.iter().any(|s| s.layer == *l) {
                q.overlay.show(false);
                q.shown = None;
            }
        }
        Ok(())
    }
}

fn saved(config: &Config, name: &str) -> serde_json::Value {
    config.widgets.get(name).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr::fake::{self, seen};
    use glam::{Quat, Vec3};
    use luma_ovr::space::Pose;

    /// A hand that drags between the windows of two other programs. It moves
    /// the real mouse, so it runs on build machines only.
    #[test]
    fn drags_a_file_from_one_program_to_another() {
        use crate::drag::props::{Prop, SLOW, SPOT};
        use luma_ovr::stage::HandInput;
        if std::env::var_os("CI").is_none() {
            return;
        }
        let (_alone, _desk) = (fake::alone(), window::DESK.lock());
        window::stay_ready();
        // The one that gives lies partly over the one that takes.
        let (mut takes, mut gives) = (Prop::open("takes", (300, 200)), Prop::open("gives", (100, 100)));
        let folder = std::env::temp_dir().join(format!("luma-ovr-drag-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut config = Config::default();
        config.screens = [(&gives, -0.7), (&takes, 0.7)].map(|(p, x)| {
            let place = Some(Pose { pos: Vec3::new(x, 1.6, -1.6), rot: Quat::IDENTITY });
            ScreenConfig { source: p.source(), place, width: 1.0, curve: 0.0, ..Default::default() }
        }).to_vec();
        config.save(&folder.join("settings.json")).unwrap();
        let mut app = App::new(fake::vr(), &folder, Default::default(), Default::default(), Default::default(), Default::default(), Default::default()).unwrap();

        let mut labels = 0;
        // Moves the hand to a spot in the room over some frames.
        let mut hand = Vec3::new(0.0, 0.5, -1.6);
        let mut go = |to: Vec3, click: bool, frames: u32| {
            let from = hand;
            for i in 1..=frames {
                hand = from.lerp(to, (i as f32 / 8.0).min(1.0));
                let pos = Vec3::new(0.1, 1.3, -0.1);
                let aim = Some(Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (hand - pos).normalize()) });
                let hands = [HandInput::default(), HandInput { aim, click, ..Default::default() }];
                let head = Some(Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot: Quat::IDENTITY });
                app.pc.update(app.stage.screens());
                app.pc.finish_putting_back(false);
                app.stage.tick(Frame { dt: 0.011, head, hands, devices: Vec::new(), dashboard_open: false, framing: false, tab: Vec::new() }, &mut app.pc);
                labels += app.stage.pictures().iter().filter(|p| p.0 == Layer::Carried).count();
                std::thread::sleep(Duration::from_millis(11));
            }
            labels
        };
        // A spot on a window, as the screens show it.
        let on = |p: &mut Prop, x: f32, px: (i32, i32)| {
            let [_, _, w, h] = p.area().map(|v| v as f32);
            let tall = h / w;
            Vec3::new(x - 0.5 + px.0 as f32 / w, 1.6 + tall / 2.0 - px.1 as f32 / h * tall, -1.6)
        };
        let (file, text) = (on(&mut gives, -0.7, SPOT.0), on(&mut gives, -0.7, SPOT.1));
        let (there, gap) = (on(&mut takes, 0.7, (200, 150)), Vec3::new(0.0, 1.6, -1.6));
        go(gap, false, 60);

        // Selecting text runs past the edge, and stays with its window.
        go(text, false, 20);
        go(text, true, 8);
        assert_eq!(go(there, true, 40), 0);
        go(there, false, 10);
        println!("captured (drag): selecting left {:?} and {:?}", gives.title(), takes.title());
        assert_eq!((gives.title(), takes.title()), ("selected".into(), "takes".into()));

        // A file is taken along, also by a program that is slow to start. The
        // first time may be slow by itself, as Windows loads what it needs.
        for (name, slow) in [("gives", false), (SLOW, true)] {
            gives.rename(name);
            takes.rename("takes");
            go(file, false, 20);
            let so_far = go(file, true, 8);
            let since = Instant::now();
            while go(there, true, 1) == so_far {
                assert!(since.elapsed() < Duration::from_secs(5), "nothing was carried");
            }
            let took = since.elapsed();
            go(there, true, 40);
            go(there, false, 40);
            println!("captured (drag): after {took:?} a file left {:?} and {:?}", gives.title(), takes.title());
            assert_eq!((gives.title(), takes.title()), ("gave 1".into(), "got props.txt".into()));
            assert!(!slow || took > Duration::from_millis(500), "it was not slow");
        }

        // Thrown quickly, as people do.
        gives.rename("gives");
        takes.rename("takes");
        go(file, false, 20);
        go(file, true, 4);
        go(there, true, 9);
        go(there, false, 40);
        println!("captured (drag): a throw left {:?} and {:?}", gives.title(), takes.title());
        assert_eq!((gives.title(), takes.title()), ("gave 1".into(), "got props.txt".into()));

        // Let go of in the gap, after it was over the other window.
        takes.rename("takes");
        for wait in [4, 40] {
            gives.rename("gives");
            go(file, false, 20);
            go(file, true, 8);
            go(there, true, 30);
            go(gap, true, 8 + wait);
            go(gap, false, 60);
            println!("captured (drag): the gap left {:?} and {:?}", gives.title(), takes.title());
            assert_eq!((gives.title(), takes.title()), ("gave 0".into(), "takes".into()));
        }

        // A window by its title bar follows, and goes back from the gap.
        // Build machines only move an outline, unless told otherwise.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, 1, None, SPIF_SENDCHANGE).unwrap();
        }
        let bar = on(&mut gives, -0.7, (200, 12));
        let before = window::area(gives.window);
        go(bar, false, 20);
        let so_far = go(bar, true, 8);
        let labels = go(there, true, 40) - so_far;
        let away = window::area(gives.window);
        go(gap, true, 40);
        go(gap, false, 60);
        println!("captured (drag): {labels} labels, a window went from {before:?} to {away:?} and back to {:?}", window::area(gives.window));
        assert_ne!(before, away);
        assert_eq!(before, window::area(gives.window));
        drop(app);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The whole app with real graphics and windows, and a pretend SteamVR.
    #[test]
    fn runs_from_start_to_finish() {
        let _alone = fake::alone();
        crate::window::stay_ready();
        let folder = std::env::temp_dir().join(format!("luma-ovr-run-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut config = Config::default();
        let windows = window::all();
        println!("windows: {}", windows.len());
        config.screens.extend(windows.into_iter().take(2).map(|(_, source)| ScreenConfig { source, ..Default::default() }));
        config.screens.push(ScreenConfig {
            source: Source::Window { exe: "none.exe".into(), class: "none".into(), title: "none".into() },
            ..Default::default()
        });
        let screens = config.screens.len();
        config.widgets.insert("keyboard".into(), serde_json::json!({ "open": true }));
        config.save(&folder.join("settings.json")).unwrap();

        let mut app = App::new(fake::vr(), &folder, Default::default(), Default::default(), Default::default(), Default::default(), Default::default()).unwrap();
        // Points at the keyboard, away from the screens: this must not move
        // the mouse of whoever runs the test.
        let down = Quat::from_rotation_x(-1.0);
        seen(|s| s.hand = Some(Pose { pos: Vec3::new(0.0, 1.5, -0.35), rot: down }));
        for _ in 0..150 {
            app.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = || -> Vec<String> { seen(|s| s.visible.iter().map(|h| format!("{} x{}", s.names[h], s.textures.get(h).unwrap_or(&0))).collect()) };
        let now = shown();
        println!("shown: {now:?}");
        let has = |list: &[String], name: &str| list.iter().any(|n| n.starts_with(name) && !n.ends_with(" x0"));
        assert!(has(&now, "luma-ovr.widget-0-"), "keyboard");
        assert!(has(&now, "luma-ovr.beam-1-") && has(&now, "luma-ovr.dot-1-"), "pointer");
        assert!(now.iter().all(|n| !n.ends_with(" x0")), "something is shown without a picture");
        assert!(seen(|s| s.textures.iter().any(|(h, n)| s.names[h] == "luma-ovr.dashboard" && *n > 0)));
        seen(|s| s.hand = None);
        (0..5).for_each(|_| app.tick().unwrap());
        assert!(!has(&shown(), "luma-ovr.beam"));

        // What it costs while someone just plays, with the screens up.
        std::thread::sleep(Duration::from_millis(300));
        (0..100).for_each(|_| app.tick().unwrap());
        fake::CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
        let (mut busy, mut worst) = (Duration::ZERO, Duration::ZERO);
        for _ in 0..600 {
            let t = Instant::now();
            app.tick().unwrap();
            busy += t.elapsed();
            worst = worst.max(t.elapsed());
            std::thread::sleep(Duration::from_millis(9));
        }
        let calls = fake::CALLS.load(std::sync::atomic::Ordering::Relaxed) as f32 / 600.0;
        println!("captured (cost): {calls:.1} calls to SteamVR a frame, {:?} a frame, at most {worst:?}", busy / 600);

        let last = Frame { dt: 0.0, head: None, hands: Default::default(), devices: Vec::new(), dashboard_open: false, framing: false, tab: Vec::new() };
        app.stage.tick(last, &mut app.pc);
        app.save(&app.stage.config());
        assert_eq!(Config::load(&folder.join("settings.json")).screens.len(), screens);
        drop(app);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
