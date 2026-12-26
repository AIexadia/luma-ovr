//! The running app: one screen, its toolbar, two pointers and a dashboard tab.

use crate::camera::Camera;
use crate::capture::{monitors, Capture};
use crate::gfx::{Gfx, Target};
use crate::mouse::{self, Button};
use crate::vr::{lay_beam, HandInput, Input, Mouse, Overlay, Vr};
use glam::{Vec2, Vec3};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vr_overlay::config::{Config, Knob, MAX_WIDTH, MIN_WIDTH};
use vr_overlay::pointer::{to_absolute, ClickSteady, Fresh, Squeeze, Wheel};
use vr_overlay::space::{hit_curved, hit_panel, hit_plane, Hit, Pose, Ray};
use vr_overlay::ui::{self, Action, Dashboard, Panel, Settings, Toolbar, Touch, View};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};

const TOOLBAR_WIDTH: f32 = 0.62;
const SETTINGS_WIDTH: f32 = 0.46;
const REACH: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Screen,
    /// The toolbar or the settings, and what is under the pointer there.
    Panel(Option<Action>),
}

#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    /// The panel's pose as seen from the hand. `trigger` if the trigger holds it.
    Panel { offset: Pose, trigger: bool },
    Mouse(Button),
    Key(Action),
    Slider(Knob),
}

struct Hand {
    beam: Overlay,
    dot: Overlay,
    held: Held,
    last: HandInput,
    pointing: bool,
    /// Buttons already down when the hand arrived are ignored until released:
    /// a shot fired in a game must not click the desktop.
    fresh: Fresh,
    squeeze: Squeeze,
    steady: ClickSteady,
    wheel: (Wheel, Wheel),
    repeat_at: Instant,
    sent: Option<(i32, i32)>,
}

pub struct App {
    // Dropped in this order: textures before the connection to SteamVR.
    camera: Camera,
    capture: Capture,
    toolbar_target: Target,
    dashboard_target: Target,
    settings_target: Target,
    gfx: Gfx,
    screen: Overlay,
    toolbar: Overlay,
    settings: Overlay,
    settings_open: bool,
    dashboard: Overlay,
    thumb: Overlay,
    hands: [Hand; 2],
    active: usize,
    adapter: IDXGIAdapter1,
    monitor_count: usize,
    config: Config,
    config_path: PathBuf,
    save_at: Option<Instant>,
    place: Option<Pose>,
    /// Where a carried screen is gliding to.
    target: Option<Pose>,
    drawn_toolbar: Option<(View, Touch)>,
    drawn_dashboard: Option<(View, Touch)>,
    drawn_settings: Option<(View, Touch)>,
    pictured_at: Instant,
    dashboard_touch: Touch,
    dashboard_at: Option<Action>,
    submitted: bool,
    /// The first few clicks are noted, to check that aim and mouse agree.
    clicks_logged: u32,
    last_tick: Instant,
    quit: bool,
    input: Input,
    vr: Vr,
}

type Res<T> = Result<T, String>;

fn text(e: windows::core::Error) -> String {
    e.to_string()
}

impl App {
    pub fn new(vr: Vr, folder: &std::path::Path) -> Res<App> {
        let mut vr = vr;
        let config_path = folder.join("settings.json");
        let mut config = Config::load(&config_path);
        // Starting the app is asking to see it.
        config.visible = true;
        let input = vr.load_input(&folder.join("input").join("actions.json"))?;
        vr.take_input_priority();

        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(text)?;
        let adapter = unsafe { factory.EnumAdapters1(vr.adapter()) }.map_err(text)?;
        let gfx = Gfx::new(&adapter).map_err(text)?;
        let outputs = monitors(&adapter);
        crate::log(&format!("{} monitor(s) on the headset's graphics card", outputs.len()));
        if outputs.is_empty() {
            return Err("No monitor is connected to the same graphics card as your headset, so there is nothing to show yet.".into());
        }
        config.monitor = config.monitor.min(outputs.len() - 1);
        let capture = Capture::new(&gfx, outputs[config.monitor].clone()).map_err(text)?;

        let screen = vr.create_overlay("vr-overlay.screen", "VR Overlay screen", 10)?;
        let toolbar = vr.create_overlay("vr-overlay.toolbar", "VR Overlay toolbar", 11)?;
        toolbar.width(TOOLBAR_WIDTH);
        let settings = vr.create_overlay("vr-overlay.settings", "VR Overlay settings", 12)?;
        settings.width(SETTINGS_WIDTH);
        let (dashboard, thumb) = vr.create_dashboard("vr-overlay.dashboard", "VR Overlay", Dashboard::SIZE)?;
        let hand = |side: &str| -> Res<Hand> {
            let beam = vr.create_overlay(&format!("vr-overlay.beam.{side}"), "VR Overlay pointer", 20)?;
            beam.picture(&ui::beam())?;
            let dot = vr.create_overlay(&format!("vr-overlay.dot.{side}"), "VR Overlay pointer", 21)?;
            dot.picture(&ui::dot(config.accent))?;
            Ok(Hand {
                beam,
                dot,
                held: Held::Nothing,
                last: HandInput::default(),
                pointing: false,
                fresh: Fresh::default(),
                squeeze: Squeeze::default(),
                steady: ClickSteady::default(),
                wheel: Default::default(),
                repeat_at: Instant::now(),
                sent: None,
            })
        };
        let hands = [hand("left")?, hand("right")?];
        thumb.picture(&ui::dot(config.accent))?;
        Ok(App {
            toolbar_target: gfx.target(Toolbar::SIZE).map_err(text)?,
            dashboard_target: gfx.target(Dashboard::SIZE).map_err(text)?,
            settings_target: gfx.target(Settings::SIZE).map_err(text)?,
            camera: Camera::new(&vr)?,
            settings,
            settings_open: false,
            capture,
            gfx,
            screen,
            toolbar,
            dashboard,
            thumb,
            hands,
            active: 1,
            adapter,
            monitor_count: outputs.len(),
            config,
            config_path,
            save_at: None,
            place: None,
            target: None,
            drawn_toolbar: None,
            drawn_dashboard: None,
            drawn_settings: None,
            pictured_at: Instant::now(),
            dashboard_touch: Touch::default(),
            dashboard_at: None,
            submitted: false,
            clicks_logged: 0,
            last_tick: Instant::now(),
            quit: false,
            input,
            vr,
        })
    }

    /// Runs until the person or SteamVR closes the app. An error means the
    /// graphics or SteamVR state was lost and the app should start over.
    pub fn run(&mut self) -> Res<()> {
        while !self.quit {
            if !self.vr.wait_frame() {
                std::thread::sleep(Duration::from_millis(8));
            }
            if self.vr.should_quit() {
                break;
            }
            self.tick()?;
        }
        self.release_all();
        self.save();
        Ok(())
    }

    fn size(&self) -> Vec2 {
        Vec2::new(self.config.width, self.config.width * self.capture.aspect())
    }

    fn toolbar_size() -> Vec2 {
        Vec2::new(TOOLBAR_WIDTH, TOOLBAR_WIDTH * Toolbar::SIZE.1 as f32 / Toolbar::SIZE.0 as f32)
    }

    /// The toolbar hangs under the screen, slightly forward so it is easy to hit.
    fn toolbar_pose(&self, screen: Pose) -> Pose {
        screen.offset(Vec3::new(0.0, -self.size().y / 2.0 - Self::toolbar_size().y / 2.0 - 0.01, 0.02))
    }

    fn settings_size() -> Vec2 {
        Vec2::new(SETTINGS_WIDTH, SETTINGS_WIDTH * Settings::SIZE.1 as f32 / Settings::SIZE.0 as f32)
    }

    /// The settings stand on the toolbar, in front of the screen, above the
    /// button that opens them.
    fn settings_pose(&self, screen: Pose) -> Pose {
        let up = (Self::toolbar_size().y + Self::settings_size().y) / 2.0;
        self.toolbar_pose(screen).offset(Vec3::new(TOOLBAR_WIDTH * 0.2, up, 0.05))
    }

    fn tick(&mut self) -> Res<()> {
        let dt = self.last_tick.elapsed().as_secs_f32().min(0.1);
        self.last_tick = Instant::now();
        let Some(head) = self.vr.head() else {
            // The headset is not tracked: let go of everything until it is.
            self.stand_down();
            self.camera.pause();
            return Ok(());
        };
        if self.place.is_none() {
            // A screen left in another room or a changed setup starts in front instead.
            let saved = self.config.place.filter(|p| p.pos.distance(head.pos) < 6.0);
            self.place = Some(saved.unwrap_or_else(|| Pose::in_front_of(head, 1.4)));
        }
        self.handle_dashboard(head);
        // SteamVR's own pointer is in charge while its dashboard is open.
        if self.vr.dashboard_open() {
            self.stand_down();
            self.camera.pause();
        } else {
            let framing = self.camera.busy();
            let inputs = self.input.read([0, 1].map(|i| framing || self.hands[i].pointing));
            let free = self.hands.iter().all(|h| h.held == Held::Nothing);
            self.camera.tick(&self.vr, &self.gfx, &self.input, &inputs, head, free, &self.config, dt);
            if self.config.visible && !self.camera.busy() {
                for (i, now) in inputs.into_iter().enumerate() {
                    self.handle_hand(i, now, head, dt);
                }
            } else {
                // Both hands are holding the picture frame, or nothing is shown.
                self.release_all();
                self.show_pointers(false);
            }
        }
        self.glide(dt);
        self.draw()?;
        if self.save_at.is_some_and(|t| Instant::now() >= t) {
            self.save();
        }
        Ok(())
    }

    /// Lets go of everything and gives the controllers back. SteamVR keeps
    /// honouring the last request for buttons until it hears otherwise, so this
    /// has to be said out loud: skipping it once left triggers dead everywhere.
    fn stand_down(&mut self) {
        self.release_all();
        self.show_pointers(false);
        self.input.read([false, false]);
    }

    fn aim(&self, ray: Ray, held: Held) -> Option<(Spot, Hit)> {
        let screen = self.place?;
        let bar = self.toolbar_pose(screen);
        match held {
            // A drag may run past the edge of the screen without dropping.
            Held::Mouse(_) => {
                let hit = self.hit_screen(ray, screen).or_else(|| hit_plane(ray, screen, self.size()));
                return hit.map(|h| (Spot::Screen, h));
            }
            Held::Panel { .. } => {
                // Held from any side: it may be turned edge-on or away.
                let distance = ray.origin.distance(screen.pos);
                let loose = Hit { uv: Vec2::splat(0.5), distance, point: ray.origin + ray.dir * distance };
                let hit = hit_plane(ray, screen, self.size()).unwrap_or(loose);
                return Some((Spot::Panel(Some(Action::Grab)), hit));
            }
            Held::Slider(_) => {
                return hit_plane(ray, self.settings_pose(screen), Self::settings_size()).map(|h| (Spot::Panel(None), h));
            }
            _ => {}
        }
        if self.settings_open {
            if let Some(h) = hit_panel(ray, self.settings_pose(screen), Self::settings_size()) {
                let (x, y) = (h.uv.x * Settings::SIZE.0 as f32, h.uv.y * Settings::SIZE.1 as f32);
                return Some((Spot::Panel(Settings.hit(&self.view(), x, y)), h));
            }
        }
        if let Some(h) = hit_panel(ray, bar, Self::toolbar_size()) {
            let (x, y) = (h.uv.x * Toolbar::SIZE.0 as f32, h.uv.y * Toolbar::SIZE.1 as f32);
            return Some((Spot::Panel(Toolbar.hit(&self.view(), x, y)), h));
        }
        self.hit_screen(ray, screen).map(|h| (Spot::Screen, h))
    }

    fn hit_screen(&self, ray: Ray, screen: Pose) -> Option<Hit> {
        hit_curved(ray, screen, self.size(), self.config.curve)
    }

    /// Eases the screen towards where the hand is taking it, and lets it come
    /// to rest after the hand lets go.
    fn glide(&mut self, dt: f32) {
        let (Some(place), Some(target)) = (self.place, self.target) else { return };
        let next = place.glide(target, dt, self.config.glide);
        let held = self.hands.iter().any(|h| matches!(h.held, Held::Panel { .. }));
        if next.near(target) && !held {
            self.place = Some(target);
            self.target = None;
        } else {
            self.place = Some(next);
        }
        self.changed();
    }

    fn handle_hand(&mut self, i: usize, mut now: HandInput, head: Pose, dt: f32) {
        let held = self.hands[i].held;
        let found = now.aim.and_then(|a| self.aim(Ray::from_pose(a), held).map(|(s, h)| (a, s, h)));
        let found = found.filter(|(_, _, h)| h.distance < REACH || held != Held::Nothing);
        let Some((aim, spot, hit)) = found else {
            self.let_go(i);
            let h = &mut self.hands[i];
            h.pointing = false;
            h.last = HandInput::default();
            h.beam.show(false);
            h.dot.show(false);
            return;
        };
        let was_pointing = std::mem::replace(&mut self.hands[i].pointing, true);
        if !was_pointing {
            self.hands[i].fresh.arrive();
            self.input.buzz(i, 0.15);
        }
        now.grab |= self.hands[i].squeeze.update(now.squeeze, self.config.grip_force);
        [now.click, now.right, now.middle, now.grab] =
            self.hands[i].fresh.filter([now.click, now.right, now.middle, now.grab]);
        let last = std::mem::replace(&mut self.hands[i].last, now);

        match held {
            Held::Nothing => self.press(i, now, last, aim, spot, hit),
            Held::Mouse(b) => {
                let down = match b {
                    Button::Left => now.click,
                    Button::Right => now.right,
                    Button::Middle => now.middle,
                };
                if !down {
                    self.let_go(i);
                }
            }
            Held::Key(a) => {
                if !now.click {
                    self.hands[i].held = Held::Nothing;
                    if spot == Spot::Panel(Some(a)) && !matches!(a, Action::Smaller | Action::Bigger) {
                        self.act(a, head);
                    }
                } else if matches!(a, Action::Smaller | Action::Bigger) && Instant::now() >= self.hands[i].repeat_at {
                    // Resizes smoothly for as long as the key is held.
                    let grow = if a == Action::Bigger { 1.0 } else { -1.0 };
                    self.keep_footing(|c| c.width *= 1.0 + grow * 0.9 * dt);
                }
            }
            Held::Slider(k) => {
                if now.click {
                    self.slide(k, hit);
                } else {
                    self.let_go(i);
                    self.input.buzz(i, 0.25);
                }
            }
            Held::Panel { offset, trigger } => {
                let still_held = if trigger { now.click } else { now.grab };
                if still_held {
                    self.carry(i, aim, offset, trigger, now.stick, dt);
                } else {
                    self.let_go(i);
                    self.input.buzz(i, 0.25);
                }
            }
        }

        if spot == Spot::Screen && self.active == i {
            self.steer_mouse(i, hit, now, dt);
        }
        self.draw_pointer(i, aim, head);
    }

    fn press(&mut self, i: usize, now: HandInput, last: HandInput, aim: Pose, spot: Spot, hit: Hit) {
        let other_busy = self.hands[1 - i].held != Held::Nothing;
        let other_on_screen = self.hands[1 - i].pointing;
        let clicked = now.click && !last.click;
        let grabbed = now.grab && !last.grab;
        if (clicked || now.right && !last.right || !other_on_screen) && !other_busy {
            self.active = i;
        }
        let on_handle = spot == Spot::Panel(Some(Action::Grab));
        if (grabbed || clicked && on_handle) && !other_busy {
            if self.config.locked {
                self.input.buzz(i, 0.6);
            } else if let Some(place) = self.place {
                self.hands[i].held = Held::Panel { offset: aim.inverse().then(place), trigger: !grabbed };
                self.input.buzz(i, 0.4);
            }
            return;
        }
        match spot {
            Spot::Panel(Some(Action::Slide(k))) if clicked => {
                self.hands[i].held = Held::Slider(k);
                self.slide(k, hit);
                self.input.buzz(i, 0.4);
            }
            Spot::Panel(Some(a)) if clicked => {
                self.hands[i].held = Held::Key(a);
                self.hands[i].repeat_at = Instant::now();
                self.input.buzz(i, 0.4);
            }
            Spot::Screen if self.active == i => {
                let pressed = [
                    (clicked, Button::Left),
                    (now.right && !last.right, Button::Right),
                    (now.middle && !last.middle, Button::Middle),
                ];
                if let Some((_, b)) = pressed.into_iter().find(|(p, _)| *p) {
                    // Land exactly where the pointer is before pressing.
                    self.send_position(i, hit.uv);
                    if self.clicks_logged < 8 {
                        self.clicks_logged += 1;
                        let [l, t, w, h] = self.capture.area;
                        let aimed = (l + (hit.uv.x * w as f32) as i32, t + (hit.uv.y * h as f32) as i32);
                        crate::log(&format!("click aimed at {aimed:?}, Windows put the mouse at {:?}, monitor {:?}, desktop {:?}", mouse::position(), self.capture.area, mouse::desktop()));
                    }
                    mouse::button(b, true);
                    self.hands[i].steady.press(hit.uv);
                    self.hands[i].held = Held::Mouse(b);
                    self.input.buzz(i, 0.3);
                }
            }
            _ => {}
        }
    }

    fn send_position(&mut self, i: usize, uv: Vec2) {
        let at = to_absolute(uv, self.capture.area, mouse::desktop());
        if self.hands[i].sent != Some(at) {
            mouse::move_to(at);
            self.hands[i].sent = Some(at);
        }
    }

    fn steer_mouse(&mut self, i: usize, hit: Hit, now: HandInput, dt: f32) {
        let size = self.size();
        let uv = self.hands[i].steady.filter(hit.uv, size);
        self.send_position(i, uv);
        let (up, side) = (self.hands[i].wheel.0.step(now.stick.y, dt), self.hands[i].wheel.1.step(now.stick.x, dt));
        // One direction at a time, or diagonal thumbs scroll pages sideways.
        if now.stick.y.abs() >= now.stick.x.abs() {
            if up != 0 {
                mouse::wheel(up);
            }
        } else if side != 0 {
            mouse::wheel_sideways(side);
        }
    }

    /// Moves the screen with the hand. The stick pushes, pulls and resizes.
    fn carry(&mut self, i: usize, aim: Pose, mut offset: Pose, trigger: bool, stick: Vec2, dt: f32) {
        let distance = offset.pos.length().max(0.01);
        if stick.y.abs() > 0.2 && stick.y.abs() >= stick.x.abs() {
            let next = (distance * (1.0 + stick.y * 1.4 * dt)).clamp(0.15, 10.0);
            offset.pos *= next / distance;
        } else if stick.x.abs() > 0.2 {
            self.resize(stick.x, dt);
        }
        self.hands[i].held = Held::Panel { offset, trigger };
        self.target = Some(aim.then(offset));
    }

    fn resize(&mut self, direction: f32, dt: f32) {
        self.config.width = (self.config.width * (1.0 + direction * 0.9 * dt)).clamp(MIN_WIDTH, MAX_WIDTH);
        self.changed();
    }

    fn slide(&mut self, k: Knob, hit: Hit) {
        let t = Settings::slide(hit.uv.x * Settings::SIZE.0 as f32);
        self.keep_footing(|c| c.set_knob(k, t));
    }

    /// Changes the size while the bottom edge stays where it is, so the
    /// controls do not slide away from under the pointer.
    fn keep_footing(&mut self, change: impl FnOnce(&mut Config)) {
        let before = self.size().y;
        change(&mut self.config);
        self.config.width = self.config.width.clamp(MIN_WIDTH, MAX_WIDTH);
        let rise = Vec3::Y * (self.size().y - before) / 2.0;
        self.place = self.place.map(|p| p.offset(rise));
        self.target = self.target.map(|p| p.offset(rise));
        self.changed();
    }

    fn draw_pointer(&mut self, i: usize, aim: Pose, head: Pose) {
        let ray = Ray::from_pose(aim);
        let h = &self.hands[i];
        match self.aim(ray, h.held) {
            Some((_, hit)) => {
                let point = hit.point - ray.dir * 0.004;
                let face = self.place.map_or(head.rot, |p| p.rot);
                lay_beam(&h.beam, ray.origin, point, head.pos, 0.004);
                // The same apparent size near and far.
                h.dot.width((0.016 * hit.distance).clamp(0.008, 0.08));
                h.dot.place(Pose { pos: point, rot: face });
                h.beam.show(true);
                h.dot.show(true);
            }
            None => {
                h.beam.show(false);
                h.dot.show(false);
            }
        }
    }

    fn show_pointers(&self, on: bool) {
        for h in &self.hands {
            h.beam.show(on);
            h.dot.show(on);
        }
    }

    fn let_go(&mut self, i: usize) {
        if let Held::Mouse(b) = self.hands[i].held {
            mouse::button(b, false);
        }
        self.hands[i].steady.release();
        self.hands[i].held = Held::Nothing;
    }

    fn release_all(&mut self) {
        self.let_go(0);
        self.let_go(1);
        self.hands[0].pointing = false;
        self.hands[1].pointing = false;
    }

    fn handle_dashboard(&mut self, head: Pose) {
        let view = self.view();
        for e in self.dashboard.mouse(Dashboard::SIZE.1 as f32) {
            match e {
                Mouse::Move(p) => self.dashboard_at = Dashboard.hit(&view, p.x, p.y),
                Mouse::Down(p) => {
                    self.dashboard_at = Dashboard.hit(&view, p.x, p.y);
                    self.dashboard_touch.pressed = self.dashboard_at;
                }
                Mouse::Up => {
                    if let Some(a) = self.dashboard_touch.pressed.take().filter(|a| Some(*a) == self.dashboard_at) {
                        self.act(a, head);
                    }
                }
                Mouse::Leave => {
                    self.dashboard_at = None;
                    self.dashboard_touch.pressed = None;
                }
            }
        }
        self.dashboard_touch.hover = self.dashboard_at;
    }

    fn act(&mut self, a: Action, head: Pose) {
        match a {
            Action::Grab | Action::Smaller | Action::Bigger | Action::Slide(_) => return,
            Action::ToggleSettings => self.settings_open = !self.settings_open,
            Action::Rate(n) => self.config.fps = n,
            Action::ToggleLock => self.config.locked = !self.config.locked,
            Action::ToggleVisible => self.config.visible = !self.config.visible,
            Action::BringHere => {
                self.place = Some(Pose::in_front_of(head, 1.4));
                self.target = None;
                self.config.visible = true;
            }
            Action::NextMonitor => self.next_monitor(),
            Action::TakePicture => self.camera.arm(),
            Action::Accent(n) => {
                self.config.accent = ui::ACCENTS[n];
                let dot = ui::dot(self.config.accent);
                for o in [self.hands[0].dot, self.hands[1].dot, self.thumb] {
                    if let Err(e) = o.picture(&dot) {
                        crate::log(&e);
                    }
                }
            }
            Action::Quit => self.quit = true,
        }
        self.changed();
    }

    fn next_monitor(&mut self) {
        let outputs = monitors(&self.adapter);
        self.monitor_count = outputs.len();
        if outputs.is_empty() {
            return;
        }
        let next = (self.config.monitor + 1) % outputs.len();
        match Capture::new(&self.gfx, outputs[next].clone()) {
            Ok(c) => {
                self.capture = c;
                self.config.monitor = next;
                self.submitted = false;
            }
            Err(e) => crate::log(&format!("could not switch monitor: {e}")),
        }
    }

    fn changed(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_secs(1));
    }

    fn save(&mut self) {
        self.save_at = None;
        self.config.place = self.place.or(self.config.place);
        if let Err(e) = self.config.save(&self.config_path) {
            crate::log_once("save", &format!("settings were not saved: {e}"));
        }
    }

    fn view(&self) -> View {
        let round = |v: f32, step: f32| (v / step).round() * step;
        let mut config = self.config.clone();
        config.place = None;
        config.width = round(config.width, 0.01);
        config.curve = round(config.curve, 0.001);
        config.opacity = round(config.opacity, 0.01);
        View {
            monitor: self.config.monitor,
            monitors: self.monitor_count,
            config,
            settings_open: self.settings_open,
            notice: (self.config.visible && self.capture.blocked()).then(|| "Waiting for Windows to share this monitor".to_string()),
        }
    }

    fn panel_touch(&self) -> Touch {
        let mut t = Touch::default();
        for h in &self.hands {
            match h.held {
                Held::Key(a) => t.pressed = Some(a),
                Held::Slider(k) => t.pressed = Some(Action::Slide(k)),
                Held::Panel { .. } => t.pressed = Some(Action::Grab),
                _ => {}
            }
            if !h.pointing {
                continue;
            }
            if let Some(aim) = h.last.aim {
                if let Some((Spot::Panel(Some(a)), _)) = self.aim(Ray::from_pose(aim), h.held) {
                    t.hover = Some(a);
                }
            }
        }
        t
    }

    fn draw(&mut self) -> Res<()> {
        // A little early is fine: frames arrive in steps of the headset's rate.
        let due = self.config.fps == 0 || self.pictured_at.elapsed().as_secs_f32() > 0.9 / self.config.fps as f32;
        let new_picture = self.config.visible && due && self.capture.update(&self.gfx);
        if !self.gfx.alive() {
            return Err("the graphics driver was reset".into());
        }
        if new_picture {
            self.screen.texture(self.capture.target.raw())?;
            self.submitted = true;
            self.pictured_at = Instant::now();
        }
        if let Some(place) = self.place {
            self.screen.width(self.config.width);
            self.screen.curve(self.config.curve);
            self.screen.opacity(self.config.opacity);
            self.settings.place(self.settings_pose(place));
            self.screen.place(place);
            self.toolbar.place(self.toolbar_pose(place));
        }
        let view = self.view();
        let now = (view.clone(), self.panel_touch());
        if self.config.visible && self.drawn_toolbar.as_ref() != Some(&now) {
            self.gfx.show(&self.toolbar_target, &Toolbar.draw(&now.0, now.1)).map_err(text)?;
            self.toolbar.texture(self.toolbar_target.raw())?;
            self.drawn_toolbar = Some(now);
        }
        let now = (view.clone(), self.panel_touch());
        if self.settings_open && self.drawn_settings.as_ref() != Some(&now) {
            self.gfx.show(&self.settings_target, &Settings.draw(&now.0, now.1)).map_err(text)?;
            self.settings.texture(self.settings_target.raw())?;
            self.drawn_settings = Some(now);
        }
        let now = (view, self.dashboard_touch);
        let wanted = self.drawn_dashboard.is_none() || self.vr.dashboard_open();
        if wanted && self.drawn_dashboard.as_ref() != Some(&now) {
            self.gfx.show(&self.dashboard_target, &Dashboard.draw(&now.0, now.1)).map_err(text)?;
            self.dashboard.texture(self.dashboard_target.raw())?;
            self.drawn_dashboard = Some(now);
        }
        self.screen.show(self.config.visible && self.submitted);
        self.toolbar.show(self.config.visible);
        self.settings.show(self.config.visible && self.settings_open);
        Ok(())
    }
}
