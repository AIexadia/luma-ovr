//! Everything that happens in the headset, frame by frame: screens, their
//! controls, the pointers, and the keyboard and wrist menu. It knows nothing
//! about Windows or SteamVR. Those are behind `Desktop` and the list of layers
//! this produces, so the whole app can be run in a test.

mod lumas;

use crate::click::Click;
use crate::config::{Config, Knob, ScreenConfig, Source, MAX_WIDTH, MIN_WIDTH};
use crate::paste::News;
use crate::place::{Anchor, Placement};
use crate::pointer::{Calm, ClickSteady, Fresh, Squeeze, Wheel};
use crate::snap::snap;
use crate::space::{beam_pose, hit_curved, hit_panel, hit_plane, Hit, Pose, Ray};
use crate::update::{Now, Phase, SharedUpdates, Wish};
use crate::ui::drag::{self, Label};
use crate::ui::dock;
use crate::ui::star::Icon;
use crate::ui::{self, mixing, Action, Mix, Mixer, Theme, Choice, Dashboard, Grip, Panel, Picker, Release, Settings, Stays, Toolbar, Touch, View};
use crate::widget::{Command, Device, Edge, Key, Mods, Pointer, Status, Widget, World};
use glam::{Quat, Vec2, Vec3, Vec3Swizzles};
use std::collections::HashMap;
use tiny_skia::Pixmap;

const TOOLBAR_WIDTH: f32 = 0.74;
const SETTINGS_WIDTH: f32 = 0.44;
/// How far to the right of the toolbar's middle the button for the settings
/// is, as a part of its width.
const SETTINGS_ASIDE: f32 = 0.24;
const PICKER_WIDTH: f32 = 0.56;
const REACH: f32 = 12.0;
/// How far in front of the head new things appear.
const AWAY: f32 = 1.4;
/// A screen saved further off than this is from another room or setup.
const LOST: f32 = 6.0;
/// Someone this far to the side of a screen's home, or this much higher or
/// lower, is somewhere else, and places things for that spot instead.
const ELSEWHERE: (f32, f32) = (0.75, 0.3);
/// Degrees from straight ahead past which nothing is in front any more, and
/// within which it is.
const BESIDE_ME: f32 = 75.0;
const BEFORE_ME: f32 = 60.0;
/// Metres and degrees too small to recenter for.
const SAME_SPOT: (f32, f32) = (0.05, 5.0);
/// Seconds the remembered heading trails behind the head, and how many degrees
/// off it may be. Someone who has turned further has really turned.
const HEADING_LAG: f32 = 0.5;
const GLANCE_ASIDE: f32 = 45.0;
/// Seconds without pointing before the toolbar fades away.
const BAR_STAYS: f32 = 1.5;
/// Degrees off the middle of the view past which nothing can be seen, in any
/// headset, with some room for a fast turn.
const OUT_OF_VIEW: f32 = 72.0;
/// Pictures a second for a screen out of view. Enough not to lose the window.
const RESTING: u32 = 2;
/// Degrees from the middle of the view to a screen that is seen but not looked
/// at, and the most pictures a second it then gets.
const GLANCE: f32 = 25.0;
const BESIDE: u32 = 15;
/// Degrees between where the head points and the edge of a screen that hides
/// itself: it shows within the first and leaves past the second, after a moment.
const LOOKED_AT: (f32, f32) = (12.0, 25.0);
const LOOK_AWAY: f32 = 1.0;
/// Seconds over another screen before the toolbar moves there.
const BAR_MOVES: f32 = 0.25;
/// Seconds the second trigger may come after the first to make a pinch.
const PINCH_WAIT: f32 = 0.15;
/// Hands closer together than this count as this far apart, in metres.
const CLOSE: f32 = 0.12;
/// Seconds of pointing below a screen before its hidden toolbar comes out.
const BAR_PEEKS: f32 = 0.3;
/// How far beside the button that ends Block Input a hand brings it out, as a
/// share of its width.
const NEARBY: f32 = 0.6;
/// Metres past the edge of a screen that still count as on it, for something
/// that is carried.
const BRINK: f32 = 0.03;
/// Seconds over a screen before its window comes to the front for what is
/// carried, and over nothing before that goes back to where it was taken.
const PASSING: f32 = 0.04;
const NOWHERE: f32 = 0.25;
/// Seconds a program gets to notice what is held over it before it is dropped,
/// and the longest a drop may take.
const NOTICE: f32 = 0.2;
const DROPPED: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// One controller this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandInput {
    pub aim: Option<Pose>,
    pub click: bool,
    pub right: bool,
    pub middle: bool,
    pub grab: bool,
    /// Grip force on Index controllers, 0 to 1.
    pub squeeze: f32,
    pub stick: Vec2,
    /// How curled each finger is, thumb first, 0 to 1. None if not sensed.
    pub fingers: Option<[f32; 5]>,
}

/// SteamVR's own pointer on the dashboard tab, in pixels from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Move(Vec2),
    Down(Vec2),
    Up,
    Leave,
}

pub struct Frame {
    pub dt: f32,
    pub head: Option<Pose>,
    pub hands: [HandInput; 2],
    pub devices: Vec<Device>,
    pub dashboard_open: bool,
    /// Both hands are holding the camera's picture frame.
    pub framing: bool,
    pub tab: Vec<Tab>,
}

/// What happens to something carried that is let go of now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Ready,
    /// Windows lets nothing be dropped there.
    Refused,
    /// The window cannot be reached, at least not yet.
    Blocked,
}

/// The PC the screens show. Screens are named by the number `Stage` gave them.
pub trait Desktop {
    /// Height over width of the screen's picture, or None while there is none.
    fn aspect(&self, screen: u64) -> Option<f32>;
    /// Every monitor, then every open window, with its program.
    fn choices(&mut self) -> Vec<(Source, String)>;
    fn point(&mut self, screen: u64, uv: Vec2);
    /// Presses or releases where the mouse was last pointed.
    fn button(&mut self, screen: u64, button: Button, down: bool);
    /// The held button carries something that other windows may take: a file,
    /// a tab, text. Not a selection, a slider or the like.
    fn carries(&mut self) -> bool;
    /// Moves what is carried over a screen, not always the one it came from.
    /// Told every frame.
    fn carry_to(&mut self, screen: u64, uv: Vec2) -> Landing;
    /// Lets go of what is carried without a drop. It was taken from `uv`.
    fn put_back(&mut self, screen: u64, uv: Vec2);
    /// What it looks like: the picture around the spot where it was taken.
    fn carried_picture(&mut self) -> Option<Pixmap>;
    /// What a screen's window calls itself now.
    fn name(&self, screen: u64) -> Option<String>;
    /// The icon of its program, once it is known. Asked every frame.
    fn icon(&mut self, source: &Source) -> Option<Icon>;
    /// Gives a screen's window the keyboard.
    fn focus(&mut self, screen: u64);
    /// Hands the keyboard on to the window of another screen, or to whatever
    /// had it first. Not if it went elsewhere by itself since.
    fn unfocus(&mut self, next: Option<u64>);
    fn wheel(&mut self, screen: u64, amount: i32, sideways: bool);
    /// Two fingers on the screen, told every frame, then None to lift them.
    fn pinch(&mut self, screen: u64, fingers: Option<[Vec2; 2]>);
    fn char(&mut self, c: char, mods: Mods);
    fn key(&mut self, key: Key, mods: Mods);
    /// Taps a key, by Windows' number for it.
    fn shortcut(&mut self, key: u16, mods: Mods);
    fn buzz(&mut self, hand: usize, strength: f32);
    fn note(&mut self, hand: usize, note: crate::melody::Note);
    fn click(&mut self, click: Click);
    /// Opens the camera's picture frame.
    fn take_picture(&mut self);
    /// Pastes the clipboard into the running game, over the next moments.
    fn paste_to_game(&mut self);
    fn paste_news(&self) -> News;
    fn start_with_steamvr(&mut self, on: bool) -> Result<(), String>;
    /// Writes a line to log.txt.
    fn log(&mut self, line: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Screen(u64),
    Toolbar,
    /// The drag bar of the same screen, when it is not on the toolbar.
    Grip,
    Settings,
    Picker,
    Widget(usize),
    /// The panel of windows beside the wrist menu.
    Dock,
    /// The star of a Luma, and the name of the one that is pointed at.
    Star(u64),
    Tip,
    /// The flash of a window that bursts, and the sparks it leaves.
    Flare(usize),
    Cloud(usize),
    /// The button on a screen that ignores its pointers.
    Release,
    /// The frame around the screen that something carried will land on.
    Landing,
    /// What is carried, beside the pointer.
    Carried,
    Beam(usize),
    Dot(usize),
    Dashboard,
}

/// Something to show this frame. Layers that are not listed are hidden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub layer: Layer,
    pub pose: Pose,
    pub width: f32,
    /// Set for the beam, whose picture is stretched.
    pub height: Option<f32>,
    pub curve: f32,
    pub alpha: f32,
    /// Higher is drawn over lower.
    pub sort: u32,
}

struct Screen {
    id: u64,
    c: ScreenConfig,
    at: Placement,
    aspect: f32,
    /// There is a picture to show.
    live: bool,
    /// Pick a comfortable width once the picture's shape is known.
    fit: bool,
    fade: f32,
    /// Degrees from the middle of the view to the nearest edge.
    off: f32,
    /// Seen from the corner of the eye at most, and not being used.
    beside: bool,
    /// Hidden because the head is turned elsewhere, and how long it has been.
    away: bool,
    away_for: f32,
    /// How wide it is now, compared to what is asked for. Only Lumas differ.
    grown: f32,
    star: lumas::Star,
}

impl Screen {
    fn wide(&self) -> f32 {
        self.c.width * self.grown
    }

    fn size(&self) -> Vec2 {
        Vec2::new(self.wide(), self.wide() * self.aspect)
    }

    fn look(&mut self, head: Pose, used: bool, dt: f32) {
        let Some(p) = self.at.pose() else { return };
        let to = p.pos - head.pos;
        let radius = f32::atan2(self.size().length() / 2.0, to.length());
        self.off = ((head.rot * Vec3::NEG_Z).angle_between(to) - radius).to_degrees().max(0.0);
        self.beside = !used && self.aside(p, head) > GLANCE;
        let stay = !self.c.auto_hide || self.c.luma || used || self.off < LOOKED_AT.0 || !self.away && self.off < LOOKED_AT.1;
        self.away_for = if stay { 0.0 } else { self.away_for + dt };
        self.away = !stay && (self.away || self.away_for > LOOK_AWAY);
    }

    fn rate(&self) -> u32 {
        match self.c.fps {
            _ if self.c.luma && !self.star.out() => RESTING,
            _ if self.away || self.c.save_power && self.off > OUT_OF_VIEW => RESTING,
            0 if self.c.save_power && self.beside => BESIDE,
            fps if self.c.save_power && self.beside => fps.min(BESIDE),
            fps => fps,
        }
    }

    /// Degrees from the middle of the view to the nearest spot on the screen.
    fn aside(&self, at: Pose, head: Pose) -> f32 {
        let ahead = head.rot * Vec3::NEG_Z;
        let back = at.rot.inverse();
        let (from, dir) = (back * (head.pos - at.pos), back * ahead);
        // Where the view meets the screen's plane, or else its middle.
        let t = if dir.z < -1e-3 { -from.z / dir.z } else { 0.0 };
        let half = self.size() / 2.0;
        let met = if t > 0.0 { (from + dir * t).truncate().clamp(-half, half) } else { Vec2::ZERO };
        ahead.angle_between(at.offset(met.extend(0.0)).pos - head.pos).to_degrees()
    }
}

/// What a pointer can be on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Thing {
    Screen(u64),
    Toolbar,
    Grip,
    Settings,
    Picker,
    Widget(usize),
    Dock,
    /// The star of this Luma.
    Star(u64),
    /// The button that lets this screen take input again.
    Release(u64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Held {
    #[default]
    Nothing,
    /// `offset` is the thing's pose as seen from the hand. `trigger` if the
    /// trigger holds it and not the grip.
    Carry { thing: Thing, offset: Pose, trigger: bool },
    Mouse { screen: u64, button: Button },
    /// Pressed while the other hand points at the same screen: a click, or the
    /// start of a pinch? `left` is how long until it is a click.
    Wait { screen: u64, uv: Vec2, left: f32 },
    /// One of two fingers on a screen.
    Pinch { screen: u64, uv: Vec2 },
    Key { thing: Thing, action: Action },
    /// The trigger on a star, and for how long.
    Star { screen: u64, time: f32 },
    Slider(Knob),
    /// The slider on the panel of windows.
    Tug,
    Widget(usize),
}

/// Something from a screen that the mouse carries, on its way to another.
struct Carry {
    hand: usize,
    button: Button,
    /// The screen it was taken from, and where there.
    from: u64,
    home: Vec2,
    /// The screen it is over, where there, and for how long. None is nowhere.
    on: Option<u64>,
    uv: Vec2,
    since: f32,
    /// Where the mouse was last sent, and what that said.
    sent: u64,
    landing: Landing,
    /// Seconds since the button was let go.
    dropping: Option<f32>,
}

/// Something held by both hands, which grows as they move apart.
struct Stretch {
    thing: Thing,
    /// At the start: how far apart the hands were, their middle, and the thing.
    gap: f32,
    middle: Vec3,
    pose: Pose,
    /// Times as large as at the start.
    grown: f32,
    /// Where it is headed now.
    goal: Pose,
}

#[derive(Default)]
struct Hand {
    held: Held,
    last: HandInput,
    pointing: bool,
    /// The game gets the buttons as well.
    shares: bool,
    /// What the pointer is on, and which button there.
    over: Option<(Thing, Option<Action>)>,
    fresh: Fresh,
    squeeze: Squeeze,
    steady: ClickSteady,
    calm: Calm,
    wheel: (Wheel, Wheel),
}

/// A panel that fades in and out.
#[derive(Default)]
struct Fade {
    open: bool,
    amount: f32,
}

fn ease(amount: &mut f32, up: bool, dt: f32) {
    let step = dt / 0.16;
    *amount = (*amount + if up { step } else { -step }).clamp(0.0, 1.0);
}

/// Whether someone at `here` has left the spot `home`.
fn left(home: Pose, here: Pose) -> bool {
    let by = here.pos - home.pos;
    by.xz().length() > ELSEWHERE.0 || by.y.abs() > ELSEWHERE.1
}

/// Degrees between where a level pose faces and a spot, seen from above.
fn bearing(from: Pose, to: Vec3) -> f32 {
    let to = (to - from.pos) * Vec3::new(1.0, 0.0, 1.0);
    (from.rot * Vec3::NEG_Z).angle_between(to.normalize_or(Vec3::NEG_Z)).to_degrees()
}

fn panel_size<P: Panel>(width: f32) -> Vec2 {
    Vec2::new(width, width * P::SIZE.1 as f32 / P::SIZE.0 as f32)
}

fn seen(devices: &[Device]) -> impl Fn(&str) -> Option<Pose> + '_ {
    |id| devices.iter().find(|d| d.id == id).and_then(|d| d.pose)
}

pub struct Stage {
    config: Config,
    screens: Vec<Screen>,
    next_id: u64,
    /// The screen the toolbar and settings belong to.
    focus: Option<u64>,
    focus_wait: f32,
    bar: Fade,
    bar_idle: f32,
    /// The screen whose hidden toolbar is pointed at, and for how long.
    peek: Option<(u64, f32)>,
    /// The button that ends Block Input, on the screen it was last on.
    release: Fade,
    release_on: Option<u64>,
    release_drawn: Option<Release>,
    settings: Fade,
    /// How far the settings stand before the toolbar.
    settings_ahead: f32,
    picker: Fade,
    picker_at: Placement,
    choices: Vec<(Source, String)>,
    page: usize,
    replacing: Option<u64>,
    widgets: Vec<Box<dyn Widget>>,
    /// Closed by "Hide all", to be opened again by "Show all".
    put_away: Vec<usize>,
    sky: lumas::Sky,
    hands: [Hand; 2],
    stretch: Option<Stretch>,
    /// The screen with fingers on it.
    pinching: Option<u64>,
    carry: Option<Carry>,
    /// What is carried, and the label it was last drawn with.
    cutout: Option<Pixmap>,
    label: Option<(Label, Theme)>,
    carried: Fade,
    carried_at: Pose,
    carried_width: f32,
    /// The screen in the frame. The frame's own look: height over width in
    /// thousandths, whether things can land, and the theme.
    landing: Fade,
    landing_on: Option<u64>,
    frame: Option<(u32, bool, Theme)>,
    /// The hand that moves the mouse.
    active: usize,
    tab_at: Option<Action>,
    tab_pressed: Option<Action>,
    /// Set while the dashboard shows the page of colors.
    mixer: Option<Mixer>,
    updates: SharedUpdates,
    /// Set while the dashboard shows the page about new versions.
    updates_page: Option<usize>,
    hidden: bool,
    saving: bool,
    notice: Option<(String, f32)>,
    autostart: bool,
    head: Pose,
    /// Which way the person faces, not counting glances at the wrist.
    heading: Option<Quat>,
    /// Everything makes way for SteamVR's dashboard. How far it is back.
    way: Fade,
    /// SteamVR's dashboard or the camera has the hands.
    hands_taken: bool,
    dt: f32,
    devices: Vec<Device>,
    started: bool,
    save_in: Option<f32>,
    drawn: HashMap<Layer, (View, Touch)>,
    grip_drawn: Option<Grip>,
    pictures: Vec<(Layer, Pixmap)>,
    quit: bool,
}

impl Stage {
    pub fn new(config: Config, widgets: Vec<Box<dyn Widget>>, autostart: bool) -> Stage {
        let mut s = Stage {
            screens: Vec::new(),
            next_id: 0,
            focus: None,
            focus_wait: 0.0,
            bar: Fade::default(),
            bar_idle: 0.0,
            peek: None,
            release: Fade::default(),
            release_on: None,
            release_drawn: None,
            settings: Fade::default(),
            settings_ahead: 0.0,
            picker: Fade::default(),
            picker_at: Placement::new(None, Anchor::Room),
            choices: Vec::new(),
            page: 0,
            replacing: None,
            widgets,
            put_away: Vec::new(),
            sky: lumas::Sky::default(),
            stretch: None,
            pinching: None,
            carry: None,
            cutout: None,
            label: None,
            carried: Fade::default(),
            carried_at: Pose::IDENTITY,
            carried_width: 0.0,
            landing: Fade::default(),
            landing_on: None,
            frame: None,
            hands: Default::default(),
            active: 1,
            tab_at: None,
            tab_pressed: None,
            mixer: None,
            updates: SharedUpdates::default(),
            updates_page: None,
            hidden: false,
            saving: false,
            notice: None,
            autostart,
            head: Pose::IDENTITY,
            heading: None,
            way: Fade { open: true, amount: 1.0 },
            hands_taken: false,
            dt: 0.0,
            devices: Vec::new(),
            started: false,
            save_in: None,
            drawn: HashMap::new(),
            grip_drawn: None,
            pictures: Vec::new(),
            quit: false,
            config,
        };
        for c in std::mem::take(&mut s.config.screens) {
            s.add(c);
        }
        for i in 0..2 {
            s.pictures.push((Layer::Beam(i), ui::beam()));
            s.pictures.push((Layer::Dot(i), ui::dot(&s.config.theme)));
        }
        s
    }

    /// Lets the dashboard show and steer updates of the app.
    pub fn updating(mut self, updates: SharedUpdates) -> Stage {
        self.updates = updates;
        self
    }

    fn add(&mut self, c: ScreenConfig) -> u64 {
        self.next_id += 1;
        let mut at = Placement::new(c.place, c.anchor.clone());
        at.home = c.home;
        self.screens.push(Screen { id: self.next_id, c, at, aspect: 0.5625, live: false, fit: false, fade: 0.0, off: 0.0, beside: false, away: false, away_for: 0.0, grown: 1.0, star: lumas::Star::settled() });
        self.next_id
    }

    // What the shell around it reads.

    /// Which hands take their buttons away from the game.
    pub fn wants_buttons(&self) -> [bool; 2] {
        [0, 1].map(|i| self.hands[i].pointing && !self.hands[i].shares)
    }

    /// Which hands' buttons are needed, whether or not the game gets them too.
    pub fn reads_buttons(&self) -> [bool; 2] {
        [0, 1].map(|i| self.hands[i].pointing)
    }

    /// Every screen, and the most pictures a second it needs now. 0 is as many
    /// as there are, None is not to bother.
    pub fn screens(&self) -> impl Iterator<Item = (u64, &ScreenConfig, Option<u32>)> {
        // Behind the dashboard just often enough to be there again at once.
        let rate = |s: &Screen| if self.way.amount > 0.0 { s.rate() } else { RESTING };
        self.screens.iter().map(move |s| (s.id, &s.c, (!self.hidden || s.c.luma).then(|| rate(s))))
    }

    /// Pictures that changed since the last call.
    pub fn pictures(&mut self) -> Vec<(Layer, Pixmap)> {
        std::mem::take(&mut self.pictures)
    }

    /// Neither hand holds or presses anything.
    pub fn hands_free(&self) -> bool {
        self.hands.iter().all(|h| h.held == Held::Nothing)
    }

    pub fn settings(&self) -> &Config {
        &self.config
    }

    pub fn quit(&self) -> bool {
        self.quit || self.updates.restart_due()
    }

    /// The settings to write now, if something changed a little while ago.
    pub fn save_due(&mut self) -> Option<Config> {
        let due = self.save_in.is_some_and(|t| t <= 0.0);
        due.then(|| {
            self.save_in = None;
            self.config()
        })
    }

    pub fn config(&self) -> Config {
        let mut c = self.config.clone();
        c.screens = self.screens.iter().map(kept).collect();
        for w in &self.widgets {
            let v = w.save();
            if !v.is_null() {
                c.widgets.insert(w.name().into(), v);
            }
        }
        c
    }

    fn changed(&mut self) {
        self.save_in = Some(1.0);
    }

    fn say(&mut self, words: impl Into<String>) {
        self.notice = Some((words.into(), 5.0));
    }

    // The frame.

    pub fn tick(&mut self, mut frame: Frame, pc: &mut dyn Desktop) {
        self.dt = frame.dt;
        self.devices = frame.devices;
        self.way.open = !frame.dashboard_open;
        ease(&mut self.way.amount, self.way.open, self.dt);
        if let Some(t) = &mut self.save_in {
            *t -= frame.dt;
        }
        if let Some((_, t)) = &mut self.notice {
            *t -= frame.dt;
        }
        self.notice.take_if(|(_, t)| *t <= 0.0);
        for s in &mut self.screens {
            let aspect = pc.aspect(s.id).filter(|a| a.is_finite() && *a > 0.0);
            s.live = aspect.is_some();
            s.aspect = aspect.unwrap_or(s.aspect);
            if s.live && std::mem::take(&mut s.fit) {
                // The same area as a 1.6 metre wide monitor, whatever the shape.
                // Less for one that stays in the view.
                let (area, most) = if s.c.luma { (lumas::AREA, 1.2) } else { (1.44, 2.4) };
                s.c.width = (area / s.aspect).sqrt().clamp(0.4, most);
            }
        }
        let Some(head) = frame.head else {
            // The headset is not tracked: let go of everything until it is.
            self.stand_down(pc);
            return;
        };
        self.head = head;
        self.watch_heading();
        if !std::mem::replace(&mut self.started, true) {
            self.settle_in();
        }
        self.hands_taken = frame.dashboard_open || frame.framing;
        self.tick_widgets(pc);
        self.tick_lumas(pc);
        self.handle_tab(&frame.tab, pc);
        // SteamVR's own pointer is in charge while its dashboard is open.
        if self.hands_taken {
            self.release.open = false;
            self.stand_down(pc);
        } else {
            // Everything uses the steadied aim, so a click is where the dot is.
            for (h, now) in self.hands.iter_mut().zip(&mut frame.hands) {
                now.aim = h.calm.filter(now.aim, self.config.pointer_smoothing, self.dt);
            }
            let below = (0..2).find_map(|i| self.below(i, frame.hands[i].aim?));
            let waited = self.peek.filter(|p| Some(p.0) == below).map_or(0.0, |p| p.1);
            self.peek = below.map(|id| (id, waited + self.dt));
            self.offer_release(frame.hands.map(|h| h.aim));
            for (i, now) in frame.hands.into_iter().enumerate() {
                self.handle_hand(i, now, pc);
            }
            self.use_both(pc);
        }
        self.show_carried(&*pc);
        self.follow_focus();
        self.glide();
        self.note_widget_homes();
        self.draw(frame.dashboard_open);
        self.draw_lumas(&*pc);
    }

    /// Screens from last time go back where they were, if that is in this room.
    fn settle_in(&mut self) {
        for i in (0..self.screens.len()).filter(|i| !self.screens[*i].c.luma).collect::<Vec<_>>() {
            let there = self.screens[i].at.pose().is_some_and(|p| p.pos.distance(self.head.pos) < LOST);
            if !there {
                self.screens[i].at = Placement::new(None, self.screens[i].c.anchor.clone());
                if self.screens[i].c.anchor == Anchor::Room {
                    self.fetch(i);
                }
            }
        }
        self.guess_homes();
    }

    // Where the person is, and what was placed for where they were.

    /// Follows the way the person faces, but not down to the wrist menu, where
    /// everyone looks who presses a button on it.
    fn watch_heading(&mut self) {
        let look = self.head.rot * Vec3::NEG_Z;
        let at = |p: Pose| look.angle_between(p.pos - self.head.pos).to_degrees() < 35.0;
        let glancing = look.y < -0.5 || self.widgets.iter().any(|w| w.worn_on().is_some() && w.pose().is_some_and(at));
        let now = self.head.level().rot;
        self.heading = Some(match self.heading {
            Some(h) if glancing => h,
            Some(h) => h.slerp(now, 1.0 - (-self.dt / HEADING_LAG).exp()).normalize(),
            None => now,
        });
    }

    /// Where the person is, upright and facing the way their body most likely
    /// does.
    fn here(&self) -> Pose {
        let now = self.head.level();
        let rot = self.heading.filter(|h| h.angle_between(now.rot).to_degrees() < GLANCE_ASIDE);
        Pose { rot: rot.unwrap_or(now.rot), ..now }
    }

    /// The spot that something now put at `at` is meant for. Usually that
    /// stays what it was, so that turning to one screen to move it does not
    /// make that side the front.
    fn home_for(&self, old: Option<Pose>, at: Pose) -> Pose {
        let here = self.here();
        // From afar, a screen can still be put right for where it was.
        let kept = |h: &Pose| !left(*h, here) || at.pos.distance(h.pos) < at.pos.distance(here.pos);
        let shared = || {
            let homes = self.screens.iter().filter(|s| s.at.anchor == Anchor::Room && !s.c.luma).filter_map(|s| s.at.home);
            homes.filter(|h| !left(*h, here)).min_by(|a, b| a.pos.distance(here.pos).total_cmp(&b.pos.distance(here.pos)))
        };
        old.filter(kept).or_else(shared).unwrap_or(here)
    }

    /// Notes what spot a screen is meant for after it was put somewhere.
    fn rehome(&mut self, i: usize) {
        let at = &self.screens[i].at;
        let Some(rest) = at.rest().filter(|_| at.anchor == Anchor::Room) else { return };
        let (home, here) = (self.home_for(at.home, rest), self.here());
        self.screens[i].at.home = Some(home);
        if left(home, here) {
            return;
        }
        // Once nothing is left ahead of the old front and all of it is ahead
        // now, the person has turned for good.
        let same: Vec<_> = self.screens.iter_mut().filter(|s| !s.c.luma).map(|s| &mut s.at).filter(|p| p.anchor == Anchor::Room && p.home == Some(home)).collect();
        let turned = |p: Pose| bearing(home, p.pos) > BESIDE_ME && bearing(here, p.pos) < BEFORE_ME;
        if same.iter().all(|p| p.rest().is_some_and(turned)) {
            same.into_iter().for_each(|p| p.home = Some(here));
        }
    }

    /// Screens saved by older versions do not say what spot they are meant
    /// for. Most likely the first one was in front.
    fn guess_homes(&mut self) {
        let mut lost: Vec<_> = self.screens.iter_mut().filter(|s| s.at.anchor == Anchor::Room && s.at.home.is_none() && !s.c.luma).collect();
        let Some((p, width)) = lost.iter().find_map(|s| Some((s.at.rest()?, s.c.width))) else { return };
        let home = p.level().offset(Vec3::new(0.0, -0.15, AWAY.max(width * 0.75)));
        lost.iter_mut().for_each(|s| s.at.home = Some(home));
    }

    /// Menus and the keyboard, once they have been opened within reach.
    fn note_widget_homes(&mut self) {
        for i in 0..self.widgets.len() {
            let reach = self.head.pos;
            let open = self.widgets[i].is_open();
            let place = self.widgets[i].placement().filter(|p| open && p.anchor == Anchor::Room && p.home.is_none() && !p.carried());
            let Some(at) = place.and_then(|p| p.rest()).filter(|p| p.pos.distance(reach) < 1.2) else { continue };
            let home = self.home_for(None, at);
            if let Some(p) = self.widgets[i].placement() {
                p.home = Some(home);
            }
        }
    }

    /// Moves everything in the room along to where the person is and faces
    /// now, so that each thing is again where they had it around them.
    fn recenter(&mut self) {
        let here = self.here();
        let there = |h: Pose| h.pos.distance(here.pos) < SAME_SPOT.0 && h.rot.angle_between(here.rot).to_degrees() < SAME_SPOT.1;
        let moves = |p: &Placement| p.anchor == Anchor::Room && !p.carried() && p.rest().is_some();
        let away = &self.put_away;
        let mut others = Vec::new();
        for (i, w) in self.widgets.iter_mut().enumerate() {
            let shown = w.is_open() || away.contains(&i);
            // A closed keyboard comes along too, to be there when it is opened.
            let known = w.name() == "keyboard" && w.placement().is_some_and(|p| p.home.is_some());
            others.extend(w.placement().filter(|_| shown || known));
        }
        others.extend(self.picker.open.then_some(&mut self.picker_at));
        others.retain(|p| moves(p));
        let screens = || self.screens.iter().filter(|s| !s.c.luma).map(|s| &s.at).filter(|p| moves(p));
        // Pressing it twice must not make anything twitch.
        if screens().chain(others.iter().map(|p| &**p)).all(|p| p.home.is_some_and(there)) {
            return;
        }
        others.into_iter().for_each(|p| p.recenter(here));
        for s in self.screens.iter_mut().filter(|s| moves(&s.at) && !s.c.luma) {
            s.at.recenter(here);
            // It fades in there, rather than flying past the face.
            s.fade = 0.0;
        }
        self.changed();
    }

    /// Puts a screen in front of the person, beside others already there.
    fn fetch(&mut self, i: usize) {
        let spot = self.free_spot(i);
        let s = &mut self.screens[i];
        s.at.put(spot);
        s.at.attach(Anchor::Room, |_| None);
        s.c.anchor = Anchor::Room;
        self.rehome(i);
        self.changed();
    }

    fn free_spot(&self, i: usize) -> Pose {
        let width = self.screens[i].c.width;
        let away = AWAY.max(width * 0.75);
        let others = self.screens.iter().enumerate().filter(|(j, s)| *j != i && !s.c.luma && !(waiting(s) && !s.fit)).filter_map(|(_, s)| {
            let p = s.at.rest()?;
            Some((p.pos, s.c.width))
        });
        let others: Vec<_> = others.collect();
        let here = self.here();
        let spots = [0.0f32, 65.0, -65.0, 130.0, -130.0].map(|turn| {
            let head = Pose { rot: Quat::from_rotation_y(turn.to_radians()) * here.rot, ..here };
            // A little high, so that a hand can point at the toolbar over the keyboard.
            Pose::in_front_of(head, away).offset(Vec3::Y * 0.15)
        });
        let free = |p: &Pose| others.iter().all(|(o, w)| o.distance(p.pos) > (w + width) * 0.42);
        // With no room left, a little nearer than the one in front.
        let near = spots[0].offset(Vec3::Z * 0.05 * others.len() as f32);
        spots.into_iter().find(free).unwrap_or(near)
    }

    fn stand_down(&mut self, pc: &mut dyn Desktop) {
        for i in 0..2 {
            self.leave(i, pc);
        }
        self.use_both(pc);
    }

    /// The hand no longer points at anything.
    fn leave(&mut self, i: usize, pc: &mut dyn Desktop) {
        self.let_go(i, pc);
        self.move_over(i, None, pc);
        self.hands[i].pointing = false;
        self.hands[i].last = HandInput::default();
    }

    fn move_over(&mut self, i: usize, to: Option<(Thing, Option<Action>)>, pc: &mut dyn Desktop) {
        let from = std::mem::replace(&mut self.hands[i].over, to);
        if let Some((Thing::Widget(w), _)) = from {
            if to.map(|t| t.0) != Some(Thing::Widget(w)) {
                self.tell(w, i, Pointer::Leave, pc);
            }
        }
    }

    // Widgets.

    fn with_world<R>(&mut self, pc: &mut dyn Desktop, f: impl FnOnce(&mut [Box<dyn Widget>], &mut World) -> R) -> R {
        let mut out = Vec::new();
        let mut world = World {
            head: self.head,
            dt: self.dt,
            devices: &self.devices,
            theme: self.config.theme,
            glide: self.config.glide,
            hands_busy: self.hands_taken || !self.hands_free(),
            beside: !self.hands_taken && self.beside_menu(),
            bars: self.config.bars(),
            status: Status { paste: pc.paste_news(), ..self.status() },
            out: &mut out,
        };
        let r = f(&mut self.widgets, &mut world);
        for c in out {
            self.command(c, pc);
        }
        r
    }

    fn tick_widgets(&mut self, pc: &mut dyn Desktop) {
        self.with_world(pc, |widgets, world| widgets.iter_mut().for_each(|w| w.tick(world)));
    }

    fn tell(&mut self, w: usize, hand: usize, event: Pointer, pc: &mut dyn Desktop) {
        self.with_world(pc, |widgets, world| widgets[w].pointer(hand, event, world));
    }

    fn command(&mut self, c: Command, pc: &mut dyn Desktop) {
        match c {
            Command::Buzz { hand, strength } => pc.buzz(hand, strength),
            Command::Note { hand, note } => pc.note(hand, note),
            Command::Click(c) => pc.click(c),
            Command::Char { c, mods } => pc.char(c, mods),
            Command::Key { key, mods } => pc.key(key, mods),
            Command::Shortcut { key, mods } => pc.shortcut(key, mods),
            Command::PasteToGame => pc.paste_to_game(),
            Command::Save => self.changed(),
            Command::Log(line) => pc.log(&line),
            Command::ToggleWristBar => {
                self.config.wrist_bar = !self.config.wrist_bar;
                self.changed();
            }
            Command::PlaceWindowBars(edge) => {
                self.config.bar_edge = edge;
                self.changed();
            }
            Command::ToggleWindowBars => {
                self.config.window_bars = !self.config.window_bars;
                self.changed();
            }
            Command::ToggleDock => self.toggle_dock(),
            Command::ToggleKeyboard => self.act(Action::ToggleKeyboard, None, pc),
            Command::OpenKeyboard => {
                let head = self.head;
                if let Some(k) = self.widgets.iter_mut().find(|w| w.name() == "keyboard" && !w.is_open()) {
                    k.open(head);
                    self.put_away.clear();
                }
            }
            Command::TakePicture => self.act(Action::TakePicture, None, pc),
            Command::ToggleLockAll => self.act(Action::ToggleLockAll, None, pc),
            Command::ToggleHideAll => self.act(Action::ToggleHideAll, None, pc),
            Command::Recenter => {
                self.recenter();
                if self.hidden {
                    self.toggle_hidden(pc);
                }
            }
            Command::Smooth(v) => self.config.pointer_smoothing = v.clamp(0.0, 1.0),
            Command::ToggleAutoRecenter => {
                self.config.auto_recenter = !self.config.auto_recenter;
                self.changed();
            }
        }
    }

    // Where things are.

    fn screen(&self, id: u64) -> Option<&Screen> {
        self.screens.iter().find(|s| s.id == id)
    }

    fn screen_mut(&mut self, id: u64) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|s| s.id == id)
    }

    /// The screen under the toolbar, if it can be seen.
    fn focused(&self) -> Option<&Screen> {
        self.focus.and_then(|id| self.screen(id)).filter(|s| s.live && !s.away && !self.stowed(s))
    }

    /// The toolbar hangs under its screen, slightly forward so it is easy to hit.
    fn toolbar_pose(s: &Screen) -> Option<Pose> {
        let bar = panel_size::<Toolbar>(TOOLBAR_WIDTH);
        Some(s.at.pose()?.offset(Vec3::new(0.0, -(s.size().y + bar.y) / 2.0 - 0.01, 0.02)))
    }

    /// The settings stand over the toolbar, above the button that opens them.
    fn settings_pose(&self, s: &Screen) -> Option<Pose> {
        if s.c.luma {
            return self.sky.settings_at.as_ref()?.pose();
        }
        let up = (panel_size::<Toolbar>(TOOLBAR_WIDTH).y + panel_size::<Settings>(SETTINGS_WIDTH).y) / 2.0;
        Some(Self::toolbar_pose(s)?.offset(Vec3::new(self.aside(s), up, self.settings_ahead)))
    }

    /// How far to the right of the screen's middle the settings open.
    fn aside(&self, s: &Screen) -> f32 {
        TOOLBAR_WIDTH * (SETTINGS_ASIDE - Toolbar::shift(self.bar_inside(s)))
    }

    /// Whether a screen's drag bar is a part of its toolbar.
    fn bar_inside(&self, s: &Screen) -> bool {
        self.config.bars().on(s.c.bar_edge) == Some(Edge::Bottom)
    }

    /// Where a screen's drag bar stands on its own, and its size.
    fn grip(&self, s: &Screen) -> Option<(Edge, Pose, Vec2)> {
        // A Luma has no toolbar that the bar could be on.
        let edge = self.config.bars().on(s.c.bar_edge).filter(|e| *e != Edge::Bottom || s.c.luma)?;
        let (w, h) = Grip::size(edge);
        let size = Vec2::new(w as f32, h as f32) * (TOOLBAR_WIDTH / Toolbar::SIZE.0 as f32);
        let p = s.at.pose()?;
        let side = match edge {
            Edge::Left => -1.0,
            Edge::Right => 1.0,
            Edge::Bottom => return Some((edge, p.offset(Vec3::new(0.0, -(s.size().y + size.y) / 2.0, 0.02)), size)),
            Edge::Top => return Some((edge, p.offset(Vec3::new(0.0, (s.size().y + size.y) / 2.0, 0.02)), size)),
        };
        let brim = p.then(along(s.wide(), s.c.curve, side));
        Some((edge, brim.offset(Vec3::new(side * size.x / 2.0, 0.0, 0.01)), size))
    }

    /// Where the button that ends Block Input lies: in the bottom right corner.
    fn release_place(s: &Screen) -> Option<(Pose, Vec2)> {
        let (w, h) = Release::SIZE;
        let size = Vec2::new(1.0, h as f32 / w as f32) * (s.wide() * 0.24).clamp(0.22, 0.9);
        let at = s.at.pose()?.then(along(s.wide(), s.c.curve, 1.0 - size.x / s.wide()));
        // A flat button on a bent screen needs more room before it.
        let ahead = 0.02 + bulge(size.x, s.c.curve * size.x / s.wide(), -size.x, size.x);
        Some((at.offset(Vec3::new(0.0, (size.y - s.size().y) / 2.0, ahead)), size))
    }

    /// Shows that button while a hand points at it or close by.
    fn offer_release(&mut self, aims: [Option<Pose>; 2]) {
        let near = |id: u64| {
            let s = self.screen(id).filter(|s| s.c.block_input)?;
            self.shape(Thing::Screen(id))?;
            let (pose, size) = Self::release_place(s)?;
            (0..2).any(|i| {
                let Some(ray) = aims[i].map(Ray::from_pose) else { return false };
                if !matches!(self.hands[i].held, Held::Nothing | Held::Key { thing: Thing::Release(_), .. }) {
                    return false;
                }
                let Some(hit) = hit_plane(ray, pose, size).filter(|h| h.distance < REACH) else { return false };
                let past = ((hit.uv - hit.uv.clamp(Vec2::ZERO, Vec2::ONE)) * size).length();
                // Not through something else.
                let first = self.cast(i, ray).is_none_or(|(t, h)| t == Thing::Screen(id) || t == Thing::Release(id) || h.distance > hit.distance);
                past < size.x * NEARBY && first
            })
            .then_some(id)
        };
        // Both hands have to meet at one, so it does not jump to another.
        let now = self.release_on.and_then(near).or_else(|| self.screens.iter().find_map(|s| near(s.id)));
        self.release.open = now.is_some();
        self.release_on = now.or(self.release_on);
    }

    /// Whether the trigger drags this widget by its bar.
    fn has_bar(&self, w: usize) -> bool {
        let bars = self.config.bars();
        if self.widgets[w].name() == "wrist" { bars.wrist } else { bars.windows }
    }

    /// How far before the toolbar the settings must stand to clear the sides of
    /// a bent screen, which come forward past its middle.
    fn clear_of(&self, s: &Screen) -> f32 {
        let aside = self.aside(s);
        0.05 + bulge(s.c.width, s.c.curve, aside - SETTINGS_WIDTH / 2.0, aside + SETTINGS_WIDTH / 2.0)
    }

    /// Pose, size and curve of a thing that can be seen.
    fn shape(&self, t: Thing) -> Option<(Pose, Vec2, f32)> {
        match t {
            Thing::Screen(id) => {
                let s = self.screen(id).filter(|s| s.live && !s.away && !self.stowed(s))?;
                Some((s.at.pose()?, s.size(), s.c.curve))
            }
            Thing::Toolbar => {
                let s = self.focused().filter(|s| self.bar.open && !s.c.luma)?;
                Some((Self::toolbar_pose(s)?, panel_size::<Toolbar>(TOOLBAR_WIDTH), 0.0))
            }
            Thing::Grip => {
                let s = self.focused().filter(|_| self.bar.open)?;
                self.grip(s).map(|(_, pose, size)| (pose, size, 0.0))
            }
            Thing::Settings => {
                let s = self.tuned().filter(|_| self.settings.open)?;
                Some((self.settings_pose(s)?, panel_size::<Settings>(SETTINGS_WIDTH), 0.0))
            }
            Thing::Picker => {
                let p = self.picker_at.pose().filter(|_| self.picker.open)?;
                Some((p, panel_size::<Picker>(PICKER_WIDTH), 0.0))
            }
            Thing::Widget(i) => {
                let w = self.widgets.get(i)?;
                let (x, y) = w.pixels();
                Some((w.pose()?, Vec2::new(w.width(), w.width() * y as f32 / x as f32), 0.0))
            }
            Thing::Dock => {
                let (pose, size) = self.dock_shape().filter(|_| self.sky.dock.open)?;
                Some((pose, size, 0.0))
            }
            Thing::Star(id) => {
                let (pose, size) = self.star_shape(id).filter(|_| self.star_shows(id))?;
                // Without most of its glow.
                Some((pose, size * 0.86, 0.0))
            }
            Thing::Release(id) => {
                self.shape(Thing::Screen(id)).filter(|_| self.release.open && self.release_on == Some(id))?;
                let (pose, size) = Self::release_place(self.screen(id).filter(|s| s.c.block_input)?)?;
                Some((pose, size, 0.0))
            }
        }
    }

    fn things(&self) -> impl Iterator<Item = Thing> + '_ {
        let screens = self.screens.iter().map(|s| Thing::Screen(s.id));
        let panels = [Thing::Toolbar, Thing::Grip, Thing::Settings, Thing::Picker, Thing::Dock];
        let stars = self.screens.iter().filter(|s| s.c.luma).map(|s| Thing::Star(s.id));
        screens.chain(stars).chain(panels).chain(self.release_on.map(Thing::Release)).chain((0..self.widgets.len()).map(Thing::Widget))
    }

    /// The nearest thing a hand points at. Menus and widgets come before
    /// screens, just as they are drawn.
    fn cast(&self, hand: usize, ray: Ray) -> Option<(Thing, Hit)> {
        let worn = |t: &Thing| match t {
            Thing::Widget(i) => self.widgets[*i].worn_on() == Some(hand),
            Thing::Dock | Thing::Star(_) => self.widgets.iter().any(|w| w.worn_on() == Some(hand)),
            _ => false,
        };
        let mut hits: Vec<(Thing, Hit)> = self
            .things()
            .filter(|t| !worn(t))
            .filter_map(|t| {
                let (pose, size, curve) = self.shape(t)?;
                Some((t, hit_curved(ray, pose, size, curve)?))
            })
            .filter(|(_, h)| h.distance < REACH)
            .filter(|(t, h)| *t != Thing::Toolbar || Toolbar::covers(self.focused().is_some_and(|s| self.bar_inside(s)), h.uv.x))
            .collect();
        let first = |hits: &[(Thing, Hit)], of: &dyn Fn(Thing) -> bool| hits.iter().filter(|h| of(h.0)).min_by(|a, b| a.1.distance.total_cmp(&b.1.distance)).copied();
        let above = first(&hits, &|t| !matches!(t, Thing::Screen(_) | Thing::Toolbar | Thing::Grip | Thing::Release(_)));
        // Then Lumas, which are drawn over all other screens.
        let luma = |t: Thing| match t {
            Thing::Screen(id) | Thing::Release(id) => self.screen(id).is_some_and(|s| s.c.luma),
            Thing::Grip => self.focus.and_then(|id| self.screen(id)).is_some_and(|s| s.c.luma),
            _ => false,
        };
        if hits.iter().any(|h| luma(h.0)) {
            hits.retain(|h| luma(h.0));
        }
        let nearest = |of: &dyn Fn(Thing) -> bool| first(&hits, of);
        above.or_else(|| match nearest(&|_| true)? {
            first @ (Thing::Screen(id), _) if self.release.open && self.release_on == Some(id) => nearest(&|t| t == Thing::Release(id)).or(Some(first)),
            // A bent screen reaches past its own toolbar.
            first if self.focus.is_some_and(|id| first.0 == Thing::Screen(id)) => nearest(&|t| matches!(t, Thing::Toolbar | Thing::Grip)).or(Some(first)),
            first => Some(first),
        })
    }

    /// Like `cast`, but something held stays under the pointer wherever it goes.
    fn aim(&self, hand: usize, ray: Ray) -> Option<(Thing, Hit)> {
        let plane = |t: Thing| {
            let (pose, size, curve) = self.shape(t)?;
            // A drag may run past the edge without dropping.
            let hit = hit_curved(ray, pose, size, curve).or_else(|| hit_plane(ray, pose, size))?;
            Some((t, hit))
        };
        if let Some(c) = self.carry.as_ref().filter(|c| c.hand == hand) {
            let (on, hit) = self.carry_aim(c, ray);
            return Some((Thing::Screen(on.unwrap_or(c.from)), hit));
        }
        match self.hands[hand].held {
            Held::Nothing | Held::Key { .. } | Held::Star { .. } => self.cast(hand, ray),
            Held::Mouse { screen, .. } | Held::Wait { screen, .. } | Held::Pinch { screen, .. } => plane(Thing::Screen(screen)),
            Held::Slider(_) => plane(Thing::Settings),
            Held::Tug => plane(Thing::Dock),
            Held::Widget(i) => plane(Thing::Widget(i)),
            Held::Carry { thing, .. } => {
                // Held from any side: it may be turned edge-on or away.
                let (pose, size, curve) = self.shape(thing)?;
                let distance = ray.origin.distance(pose.pos);
                let loose = Hit { uv: Vec2::splat(0.5), distance, point: ray.origin + ray.dir * distance };
                Some((thing, hit_curved(ray, pose, size, curve).or_else(|| hit_plane(ray, pose, size)).unwrap_or(loose)))
            }
        }
    }

    /// The nearest screen a hand points at, through any menus before it.
    fn screen_at(&self, ray: Ray) -> Option<(u64, Hit)> {
        let hits = self.screens.iter().filter_map(|s| {
            let (pose, size, curve) = self.shape(Thing::Screen(s.id))?;
            Some((s.id, hit_curved(ray, pose, size, curve)?))
        });
        hits.filter(|h| h.1.distance < REACH).min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))
    }

    /// The screen that something carried is over, if any.
    fn carry_aim(&self, c: &Carry, ray: Ray) -> (Option<u64>, Hit) {
        if let Some((id, hit)) = self.screen_at(ray) {
            if self.screen(id).is_none_or(|s| !s.c.block_input) {
                return (Some(id), hit);
            }
            return (None, Hit { uv: c.home, ..hit });
        }
        // Just past the edge is still on it.
        let near = c.on.and_then(|id| {
            let (pose, size, _) = self.shape(Thing::Screen(id))?;
            let hit = hit_plane(ray, pose, size)?;
            let past = ((hit.uv - hit.uv.clamp(Vec2::ZERO, Vec2::ONE)) * size).length();
            (past < BRINK).then_some((Some(id), hit))
        });
        near.unwrap_or_else(|| {
            let distance = ray.origin.distance(self.carried_at.pos);
            (None, Hit { uv: c.home, distance, point: ray.origin + ray.dir * distance })
        })
    }

    /// The screen whose hidden toolbar a free hand points at.
    fn below(&self, hand: usize, aim: Pose) -> Option<u64> {
        if self.hands[hand].held != Held::Nothing {
            return None;
        }
        let ray = Ray::from_pose(aim);
        let size = panel_size::<Toolbar>(TOOLBAR_WIDTH);
        let hidden = self.screens.iter().filter(|s| s.c.hide_bar && !s.c.luma && !s.c.block_input && s.live && !s.away && !self.hidden);
        // Pointing at the place of the drag bar brings both out as well.
        let hits = hidden.filter_map(|s| {
            let bar = Self::toolbar_pose(s).and_then(|p| hit_panel(ray, p, size));
            let grip = || self.grip(s).and_then(|(_, p, size)| hit_panel(ray, p, size));
            Some((s.id, bar.or_else(grip)?.distance))
        });
        let (id, distance) = hits.filter(|h| h.1 < REACH).min_by(|a, b| a.1.total_cmp(&b.1))?;
        // Not through something else.
        self.cast(hand, ray).is_none_or(|(t, h)| matches!(t, Thing::Toolbar | Thing::Grip) || h.distance > distance).then_some(id)
    }

    /// The button at a spot on one of the app's own panels.
    fn button_at(&self, t: Thing, uv: Vec2) -> Option<Action> {
        fn at<P: Panel>(p: P, v: &View, uv: Vec2) -> Option<Action> {
            p.hit(v, uv.x * P::SIZE.0 as f32, uv.y * P::SIZE.1 as f32)
        }
        match t {
            Thing::Toolbar => at(Toolbar, &self.view(), uv),
            Thing::Grip => Some(Action::Grab),
            Thing::Release(_) => Some(Action::Release),
            Thing::Dock => self.dock_hit(uv),
            Thing::Settings => at(Settings, &self.view(), uv),
            Thing::Picker => at(Picker, &self.view(), uv),
            _ => None,
        }
    }

    fn pixel(&self, w: usize, uv: Vec2) -> (f32, f32) {
        let (x, y) = self.widgets[w].pixels();
        (uv.x * x as f32, uv.y * y as f32)
    }

    // Hands.

    fn handle_hand(&mut self, i: usize, mut now: HandInput, pc: &mut dyn Desktop) {
        let found = now.aim.and_then(|a| self.aim(i, Ray::from_pose(a)).map(|(t, h)| (a, t, h)));
        // A screen that blocks input is as good as air.
        let air = |t: Thing| matches!(t, Thing::Screen(id) if self.hands[i].held == Held::Nothing && self.screen(id).is_some_and(|s| s.c.block_input));
        let Some((aim, thing, hit)) = found.filter(|f| !air(f.1)) else { return self.leave(i, pc) };
        let arrives = !std::mem::replace(&mut self.hands[i].pointing, true);
        if arrives {
            // Buttons already down when the hand arrives are ignored until
            // released: a shot fired in a game must not click the desktop.
            self.hands[i].fresh.arrive();
            pc.buzz(i, 0.15);
        }
        now.grab |= self.hands[i].squeeze.update(now.squeeze, self.config.grip_force);
        let down = now.click || now.right || now.middle || now.grab;
        if let Thing::Release(_) = thing {
            // One hand here may just be playing. Two are here for the button.
            self.hands[i].shares = self.hands[1 - i].over.map(|o| o.0) != Some(thing);
        } else if arrives || !down && self.hands[i].held == Held::Nothing {
            // Never in the middle of a press, or the game would see half of it.
            self.hands[i].shares = matches!(thing, Thing::Screen(id) if self.screen(id).is_some_and(|s| s.c.passthrough));
        }
        [now.click, now.right, now.middle, now.grab] =
            self.hands[i].fresh.filter([now.click, now.right, now.middle, now.grab]);
        let last = std::mem::replace(&mut self.hands[i].last, now);
        let action = self.button_at(thing, hit.uv);
        self.move_over(i, Some((thing, action)), pc);

        match self.hands[i].held {
            Held::Nothing => self.press(i, now, last, aim, (thing, action, hit), pc),
            Held::Mouse { button, .. } => {
                let down = match button {
                    Button::Left => now.click,
                    Button::Right => now.right,
                    Button::Middle => now.middle,
                };
                if down && self.carry.is_none() {
                    self.start_carrying(i, Ray::from_pose(aim), pc);
                }
                if self.carry.as_ref().is_some_and(|c| c.hand == i) {
                    return self.carry_on(i, aim, down, now.stick, pc);
                }
                if !down {
                    self.let_go(i, pc);
                }
            }
            Held::Wait { screen, uv, left } => {
                let left = left - self.dt;
                self.hands[i].held = Held::Wait { screen, uv, left };
                if !now.click || left <= 0.0 {
                    self.click(i, screen, uv, Button::Left, pc);
                    if !now.click {
                        self.let_go(i, pc);
                    }
                }
            }
            Held::Pinch { screen, uv } => {
                // Steadied a little, as small shakes are large on a far screen.
                let uv = uv.lerp(hit.uv, 1.0 - (-self.dt / 0.05).exp());
                self.hands[i].held = if now.click { Held::Pinch { screen, uv } } else { Held::Nothing };
            }
            Held::Key { thing: on, action: a } => {
                let resizes = matches!(a, Action::Smaller | Action::Bigger);
                if !now.click {
                    self.hands[i].held = Held::Nothing;
                    if (on, Some(a)) == (thing, action) && !resizes {
                        self.act(a, Some(i), pc);
                    }
                } else if resizes {
                    // Smoothly, for as long as the key is held.
                    let grow = if a == Action::Bigger { 0.9 } else { -0.9 };
                    let factor = 1.0 + grow * self.dt;
                    self.adjust(|c| c.width *= factor);
                }
            }
            Held::Star { screen, time } => {
                let time = time + self.dt;
                if thing != Thing::Star(screen) {
                    self.hands[i].held = Held::Nothing;
                } else if !now.click {
                    self.hands[i].held = Held::Nothing;
                    self.press_star(screen, pc);
                } else if self.hold_star(screen, time) {
                    self.hands[i].held = Held::Nothing;
                    self.hands[i].fresh.arrive();
                    pc.buzz(i, 0.7);
                } else {
                    self.hands[i].held = Held::Star { screen, time };
                }
            }
            Held::Tug => {
                if now.click {
                    self.slide_tug(hit);
                } else {
                    self.let_go(i, pc);
                    pc.buzz(i, 0.25);
                }
            }
            Held::Slider(k) => {
                if now.click {
                    self.slide(k, hit);
                } else {
                    self.let_go(i, pc);
                    pc.buzz(i, 0.25);
                }
            }
            Held::Carry { thing, offset, trigger } => {
                if if trigger { now.click } else { now.grab } {
                    self.carry(i, aim, thing, offset, trigger, now.stick);
                } else {
                    self.let_go(i, pc);
                    pc.buzz(i, 0.25);
                }
            }
            Held::Widget(w) => {
                let (x, y) = self.pixel(w, hit.uv);
                if now.click {
                    self.tell(w, i, Pointer::Held(x, y), pc);
                } else {
                    self.hands[i].held = Held::Nothing;
                    self.tell(w, i, Pointer::Up(x, y), pc);
                }
            }
        }
        match thing {
            Thing::Screen(id) if self.active == i => self.steer_mouse(i, id, hit, now, pc),
            Thing::Widget(w) if self.hands[i].held == Held::Nothing && w < self.widgets.len() => {
                let (x, y) = self.pixel(w, hit.uv);
                self.tell(w, i, Pointer::Hover(x, y), pc);
                if now.stick.y.abs() > 0.2 {
                    let rows = now.stick.y * now.stick.y.abs() * 14.0 * self.dt;
                    self.tell(w, i, Pointer::Scroll(rows), pc);
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, i: usize, now: HandInput, last: HandInput, aim: Pose, at: (Thing, Option<Action>, Hit), pc: &mut dyn Desktop) {
        let (thing, action, hit) = at;
        let clicked = now.click && !last.click;
        let grabbed = now.grab && !last.grab;
        let other = &self.hands[1 - i];
        let other_has_mouse = matches!(other.held, Held::Mouse { .. });
        let other_on_screen = matches!(other.over, Some((Thing::Screen(_), _)));
        if let Thing::Screen(id) = thing {
            let pressed = clicked || grabbed || now.right && !last.right;
            if !other_has_mouse && (pressed || !other_on_screen) {
                self.active = i;
            }
            if pressed {
                self.set_focus(id);
            }
        }
        let on_handle = match thing {
            Thing::Toolbar | Thing::Grip => action == Some(Action::Grab),
            Thing::Widget(w) => {
                let (x, y) = self.pixel(w, hit.uv);
                clicked && self.has_bar(w) && self.widgets[w].is_handle(x, y)
            }
            _ => false,
        };
        if grabbed && !matches!(thing, Thing::Release(_)) || clicked && on_handle {
            return self.pick_up(i, thing, aim, !grabbed, pc);
        }
        match (thing, action) {
            (Thing::Widget(w), _) if clicked => {
                let (x, y) = self.pixel(w, hit.uv);
                self.hands[i].held = Held::Widget(w);
                self.tell(w, i, Pointer::Down(x, y), pc);
            }
            (Thing::Star(screen), _) if clicked => {
                self.hands[i].held = Held::Star { screen, time: 0.0 };
                pc.buzz(i, 0.4);
            }
            (_, Some(Action::Dock(dock::Press::Tug))) if clicked => {
                self.hands[i].held = Held::Tug;
                self.slide_tug(hit);
                pc.buzz(i, 0.4);
            }
            (_, Some(Action::Slide(k))) if clicked => {
                self.hands[i].held = Held::Slider(k);
                self.slide(k, hit);
                pc.buzz(i, 0.4);
            }
            (_, Some(action)) if clicked => {
                self.hands[i].held = Held::Key { thing, action };
                pc.buzz(i, 0.4);
            }
            (Thing::Screen(screen), _) if self.active == i => {
                let pressed = [
                    (clicked, Button::Left),
                    (now.right && !last.right, Button::Right),
                    (now.middle && !last.middle, Button::Middle),
                ];
                if let Some((_, button)) = pressed.into_iter().find(|(p, _)| *p) {
                    let other = &mut self.hands[1 - i];
                    let both = button == Button::Left && matches!(other.over, Some((Thing::Screen(o), _)) if o == screen);
                    match other.held {
                        Held::Wait { screen: o, uv, .. } if both && o == screen => {
                            other.held = Held::Pinch { screen, uv };
                            self.hands[i].held = Held::Pinch { screen, uv: hit.uv };
                            (0..2).for_each(|h| pc.buzz(h, 0.4));
                        }
                        Held::Nothing if both => self.hands[i].held = Held::Wait { screen, uv: hit.uv, left: PINCH_WAIT },
                        _ => self.click(i, screen, hit.uv, button, pc),
                    }
                }
            }
            _ => {}
        }
    }

    /// Follows a drag off its screen, if it carries something. A selection or
    /// a slider stays on its screen however far the hand goes.
    fn start_carrying(&mut self, i: usize, ray: Ray, pc: &mut dyn Desktop) {
        let Held::Mouse { screen: from, button } = self.hands[i].held else { return };
        let Some(home) = self.hands[i].steady.dragged_from() else { return };
        let left = self.screen_at(ray).is_none_or(|(id, _)| id != from);
        if !left || !pc.carries() {
            return;
        }
        if let Some((pose, size, _)) = self.shape(Thing::Screen(from)) {
            self.carried_at = Pose { pos: hit_plane(ray, pose, size).map_or(pose.pos, |h| h.point), ..pose };
        }
        self.cutout = pc.carried_picture();
        self.label = None;
        self.carry = Some(Carry { hand: i, button, from, home, on: Some(from), uv: home, since: 0.0, sent: from, landing: Landing::Ready, dropping: None });
    }

    fn carry_on(&mut self, i: usize, aim: Pose, down: bool, stick: Vec2, pc: &mut dyn Desktop) {
        let Some(mut c) = self.carry.take() else { return };
        if self.screen(c.from).is_none_or(|s| !s.live) {
            // Its window is gone, and with it what was carried.
            self.carry = Some(c);
            return self.let_go(i, pc);
        }
        c.since += self.dt;
        if let Some(t) = &mut c.dropping {
            // Where it was let go. The hand may already be elsewhere.
            *t += self.dt;
        } else {
            let (on, hit) = self.carry_aim(&c, Ray::from_pose(aim));
            if on != c.on {
                (c.on, c.since) = (on, 0.0);
                if on.is_some_and(|id| id != c.sent) {
                    c.landing = Landing::Ready;
                    pc.buzz(i, 0.3);
                }
            }
            c.uv = hit.uv;
            self.follow_pointer(hit);
            c.dropping = (!down).then_some(0.0);
        }
        match c.on {
            Some(id) if id == c.sent || c.since > PASSING => (c.sent, c.landing) = (id, pc.carry_to(id, c.uv)),
            None if c.since > NOWHERE => {
                c.sent = c.from;
                pc.carry_to(c.from, c.home);
            }
            _ => {}
        }
        let (on, landing, dropping, there) = (c.on, c.landing, c.dropping, c.on == Some(c.sent));
        let (button, since) = (c.button, c.since);
        self.carry = Some(c);
        if there && dropping.is_none() {
            self.roll(i, on.unwrap_or_default(), stick, pc);
        }
        let Some(waited) = dropping else { return };
        match on {
            Some(id) if there && landing == Landing::Ready => {
                if since > NOTICE {
                    self.carry = None;
                    self.hands[i].held = Held::Nothing;
                    self.hands[i].steady.release();
                    pc.button(id, button, false);
                    pc.buzz(i, 0.5);
                    self.set_focus(id);
                }
            }
            Some(_) if landing != Landing::Refused && waited < DROPPED => {}
            _ => {
                self.let_go(i, pc);
                pc.buzz(i, 0.2);
            }
        }
    }

    /// Hangs what is carried by the pointer, facing the head.
    fn follow_pointer(&mut self, hit: Hit) {
        let z = (self.head.pos - hit.point).normalize_or(Vec3::Z);
        let x = Vec3::Y.cross(z).normalize_or(self.head.rot * Vec3::X);
        let rot = Quat::from_mat3(&glam::Mat3::from_cols(x, z.cross(x), z));
        // The same apparent size near and far.
        self.carried_width = (0.34 * hit.distance).clamp(0.12, 1.4);
        self.carried_at = Pose { pos: hit.point, rot };
    }

    /// What the label beside the pointer says, once it has left its screen.
    fn label(&self, pc: &dyn Desktop) -> Option<Label> {
        let c = self.carry.as_ref().filter(|c| c.on != Some(c.from))?;
        let name = |id: u64| pc.name(id).or_else(|| Some(self.screen(id)?.c.source.title())).unwrap_or_default();
        Some(match (c.on, c.landing) {
            (None, _) => Label::Nowhere,
            (Some(_), Landing::Refused) => Label::Refused,
            (Some(id), Landing::Blocked) => Label::Blocked(name(id)),
            (Some(id), Landing::Ready) => Label::Onto(name(id)),
        })
    }

    fn show_carried(&mut self, pc: &dyn Desktop) {
        let label = self.label(pc);
        self.carried.open = label.is_some();
        let on = self.carry.as_ref().and_then(|c| c.on.filter(|id| *id != c.from));
        self.landing.open = on.is_some();
        self.landing_on = on.or(self.landing_on);
        let theme = self.config.theme;
        if let Some(shape) = on.and_then(|id| self.screen(id)).map(|s| (s.aspect * 1000.0).round() as u32) {
            let look = (shape, matches!(label, Some(Label::Onto(_))), theme);
            if self.frame != Some(look) {
                self.frame = Some(look);
                self.pictures.push((Layer::Landing, drag::frame(shape as f32 / 1000.0, look.1, &theme)));
            }
        }
        if let Some(now) = label.map(|l| (l, theme)) {
            if self.label.as_ref() != Some(&now) {
                self.pictures.push((Layer::Carried, drag::carried(&now.0, self.cutout.as_ref(), &theme)));
                self.label = Some(now);
            }
        }
    }

    fn click(&mut self, i: usize, screen: u64, uv: Vec2, button: Button, pc: &mut dyn Desktop) {
        // Land exactly where the pointer is before pressing.
        pc.point(screen, uv);
        pc.button(screen, button, true);
        self.hands[i].steady.press(uv);
        self.hands[i].held = Held::Mouse { screen, button };
        pc.buzz(i, 0.3);
    }

    /// The thing both hands hold.
    fn held_by_both(&self) -> Option<Thing> {
        match (self.hands[0].held, self.hands[1].held) {
            (Held::Carry { thing, .. }, Held::Carry { thing: other, .. }) if thing == other => Some(thing),
            _ => None,
        }
    }

    /// What two hands do together: pinch what is on a screen, or stretch the
    /// screen itself.
    fn use_both(&mut self, pc: &mut dyn Desktop) {
        let presses = |h: &Hand| match (h.held, h.over) {
            (Held::Key { thing: Thing::Release(id), .. }, Some((Thing::Release(at), _))) if id == at => Some(id),
            _ => None,
        };
        if let Some(id) = presses(&self.hands[0]).filter(|id| presses(&self.hands[1]) == Some(*id)) {
            for i in 0..2 {
                self.hands[i].held = Held::Nothing;
                pc.buzz(i, 0.7);
            }
            if let Some(s) = self.screen_mut(id) {
                s.c.block_input = false;
            }
            // It says so while it fades away.
            let done = Release { theme: self.config.theme, over: [true; 2], pressed: [true; 2] };
            self.pictures.push((Layer::Release, done.draw()));
            self.release_drawn = Some(done);
            self.release.open = false;
            self.changed();
        }

        match (self.hands[0].held, self.hands[1].held) {
            (Held::Pinch { screen, uv: a }, Held::Pinch { uv: b, .. }) => {
                self.pinching = Some(screen);
                pc.pinch(screen, Some([a, b]));
            }
            _ => {
                if let Some(screen) = self.pinching.take() {
                    pc.pinch(screen, None);
                }
                for h in self.hands.iter_mut().filter(|h| matches!(h.held, Held::Pinch { .. })) {
                    h.held = Held::Nothing;
                }
            }
        }

        let (Some(thing), [Some(a), Some(b)]) = (self.held_by_both(), [0, 1].map(|i| self.hands[i].last.aim)) else {
            self.stretch = None;
            return;
        };
        let (gap, middle) = (a.pos.distance(b.pos).max(CLOSE), (a.pos + b.pos) / 2.0);
        let mut s = match self.stretch.take().filter(|s| s.thing == thing) {
            Some(s) => s,
            None => {
                let Some((pose, ..)) = self.shape(thing) else { return };
                Stretch { thing, gap, middle, pose, grown: 1.0, goal: pose }
            }
        };
        let grown = s.grown + (gap / s.gap - s.grown) * (1.0 - (-self.dt / (self.config.glide * 0.5).max(1e-3)).exp());
        s.goal.pos = s.pose.pos + middle - s.middle;
        match thing {
            Thing::Screen(id) => {
                if let Some(screen) = self.screen_mut(id) {
                    screen.c.width = (screen.c.width * grown / s.grown).clamp(MIN_WIDTH, MAX_WIDTH);
                    if screen.c.luma {
                        self.stretched(id);
                    } else {
                        screen.at.carry_to(s.goal);
                    }
                }
            }
            Thing::Widget(w) => {
                self.widgets[w].resize(grown / s.grown);
                if let Some(p) = self.widgets[w].placement() {
                    p.carry_to(s.goal);
                }
            }
            _ => {}
        }
        s.grown = grown;
        self.stretch = Some(s);
    }

    /// Takes hold of a thing, or of the screen its controls belong to.
    fn pick_up(&mut self, i: usize, thing: Thing, aim: Pose, trigger: bool, pc: &mut dyn Desktop) {
        let thing = match thing {
            Thing::Settings if self.tuned().is_some_and(|s| s.c.luma) => thing,
            Thing::Toolbar | Thing::Grip | Thing::Settings => self.focus.map_or(thing, Thing::Screen),
            Thing::Dock => self.widgets.iter().position(|w| w.name() == "wrist").map_or(thing, Thing::Widget),
            t => t,
        };
        let stuck = match thing {
            Thing::Screen(id) => self.screen(id).is_none_or(|s| s.c.locked),
            Thing::Widget(w) => self.widgets[w].placement().is_none(),
            Thing::Star(_) => true,
            _ => false,
        };
        let taken = matches!(self.hands[1 - i].held, Held::Carry { thing: t, .. } if t == thing);
        match self.shape(thing) {
            // A second hand stretches it. The list of windows has one size.
            Some((pose, ..)) if !stuck && !(taken && matches!(thing, Thing::Picker | Thing::Settings)) => {
                self.hands[i].held = Held::Carry { thing, offset: aim.inverse().then(pose), trigger };
                pc.buzz(i, 0.4);
            }
            _ => pc.buzz(i, 0.6),
        }
    }

    /// Moves a thing with the hand. The stick pushes, pulls and resizes.
    fn carry(&mut self, i: usize, aim: Pose, thing: Thing, mut offset: Pose, trigger: bool, stick: Vec2) {
        if self.held_by_both().is_some() {
            return;
        }
        let distance = offset.pos.length().max(0.01);
        let mut factor = 1.0;
        if stick.y.abs() > 0.2 && stick.y.abs() >= stick.x.abs() {
            let next = (distance * (1.0 + stick.y * 1.4 * self.dt)).clamp(0.15, 10.0);
            offset.pos *= next / distance;
        } else if stick.x.abs() > 0.2 {
            factor = 1.0 + stick.x * 0.9 * self.dt;
        }
        self.hands[i].held = Held::Carry { thing, offset, trigger };
        let to = aim.then(offset);
        match thing {
            Thing::Screen(id) if self.screen(id).is_some_and(|s| s.c.luma) => self.pull(id, to, factor),
            Thing::Settings => {
                if let Some(p) = &mut self.sky.settings_at {
                    p.carry_to(to);
                }
            }
            Thing::Screen(id) => {
                let others: Vec<_> = self
                    .screens
                    .iter()
                    .filter(|s| s.id != id && s.live && !s.c.luma)
                    .filter_map(|s| Some((s.at.rest()?, s.size())))
                    .collect();
                if let Some(s) = self.screen_mut(id) {
                    s.c.width = (s.c.width * factor).clamp(MIN_WIDTH, MAX_WIDTH);
                    let to = if s.c.snap { snap(to, s.size(), &others) } else { to };
                    s.at.carry_to(to);
                }
            }
            Thing::Picker => self.picker_at.carry_to(to),
            Thing::Widget(w) => {
                if factor != 1.0 {
                    self.widgets[w].resize(factor);
                }
                if let Some(p) = self.widgets[w].placement() {
                    p.carry_to(to);
                }
            }
            Thing::Toolbar | Thing::Grip | Thing::Release(_) | Thing::Dock | Thing::Star(_) => {}
        }
    }

    fn let_go(&mut self, i: usize, pc: &mut dyn Desktop) {
        if let Some(c) = self.carry.take_if(|c| c.hand == i) {
            pc.put_back(c.from, c.home);
            self.hands[i].held = Held::Nothing;
        }
        match std::mem::replace(&mut self.hands[i].held, Held::Nothing) {
            Held::Mouse { screen, button } => pc.button(screen, button, false),
            Held::Widget(w) => self.tell(w, i, Pointer::Leave, pc),
            Held::Carry { thing, .. } => {
                // The other hand may still have it, and takes over from here.
                let goal = self.stretch.take().map(|s| s.goal);
                let other = &mut self.hands[1 - i];
                if let Held::Carry { thing: t, offset, .. } = &mut other.held {
                    if *t == thing {
                        if let (Some(aim), Some(goal)) = (other.last.aim, goal) {
                            *offset = aim.inverse().then(goal);
                        }
                        return;
                    }
                }
                let devices = &self.devices;
                match thing {
                    Thing::Settings => {
                        if let Some(p) = &mut self.sky.settings_at {
                            p.drop_it(seen(devices));
                        }
                    }
                    Thing::Screen(id) => {
                        if let Some(i) = self.screens.iter().position(|s| s.id == id && !s.c.luma) {
                            self.screens[i].at.drop_it(seen(devices));
                            self.rehome(i);
                        }
                    }
                    Thing::Picker => self.picker_at.drop_it(seen(devices)),
                    Thing::Widget(w) => {
                        let dropped = self.widgets[w].placement().and_then(|p| {
                            p.drop_it(seen(devices));
                            Some((p.home, p.rest()?))
                        });
                        let home = dropped.map(|(old, at)| self.home_for(old, at));
                        if let Some(p) = self.widgets[w].placement() {
                            p.home = home;
                        }
                    }
                    _ => {}
                }
                self.changed();
            }
            _ => {}
        }
        self.hands[i].steady.release();
    }

    fn steer_mouse(&mut self, i: usize, id: u64, hit: Hit, now: HandInput, pc: &mut dyn Desktop) {
        if !matches!(self.hands[i].held, Held::Nothing | Held::Mouse { .. }) {
            return;
        }
        let Some(size) = self.screen(id).map(Screen::size) else { return };
        let uv = self.hands[i].steady.filter(hit.uv, size);
        pc.point(id, uv);
        self.roll(i, id, now.stick, pc);
    }

    /// Scrolls with the stick.
    fn roll(&mut self, i: usize, id: u64, stick: Vec2, pc: &mut dyn Desktop) {
        let (up, side) = (self.hands[i].wheel.0.step(stick.y, self.dt), self.hands[i].wheel.1.step(stick.x, self.dt));
        // One direction at a time, or diagonal thumbs scroll pages sideways.
        if stick.y.abs() >= stick.x.abs() {
            if up != 0 {
                pc.wheel(id, up, false);
            }
        } else if side != 0 {
            pc.wheel(id, side, true);
        }
    }

    fn slide(&mut self, k: Knob, hit: Hit) {
        let t = Settings::slide(hit.uv.x * Settings::SIZE.0 as f32);
        self.adjust(|c| c.set_knob(k, t));
    }

    /// Changes the focused screen while its bottom edge stays where it is, so
    /// the controls do not slide away from under the pointer.
    fn adjust(&mut self, change: impl FnOnce(&mut ScreenConfig)) {
        if let Some(s) = self.screens.iter_mut().find(|s| Some(s.id) == self.focus) {
            let before = s.size().y;
            change(&mut s.c);
            s.c.width = s.c.width.clamp(MIN_WIDTH, MAX_WIDTH);
            let rise = (s.size().y - before) / 2.0;
            if rise != 0.0 && !s.c.luma {
                s.at.nudge(Vec3::Y * rise);
                s.at.settle(seen(&self.devices));
            }
        }
        self.changed();
    }

    // The toolbar goes to the screen that is being used.

    fn set_focus(&mut self, id: u64) {
        if self.focus != Some(id) {
            self.focus = Some(id);
            self.bar.amount = 0.0;
        }
        self.focus_wait = 0.0;
    }

    fn follow_focus(&mut self) {
        if self.focus.is_some_and(|id| self.screen(id).is_none()) {
            self.focus = None;
        }
        let over = |h: &Hand| match h.held {
            Held::Carry { thing, .. } => Some(thing),
            _ => h.over.map(|o| o.0),
        };
        let quiet: Vec<u64> = self.screens.iter().filter(|s| s.c.hide_bar).map(|s| s.id).collect();
        let hides = |id: u64| quiet.contains(&id);
        // Using a screen brings out its toolbar, unless that is to stay hidden.
        let mine = |t: Thing| self.focus.is_some_and(|id| t == Thing::Screen(id));
        let used = |t: Thing| matches!(t, Thing::Toolbar | Thing::Grip | Thing::Settings) || mine(t);
        let calls = |t: Thing| used(t) && !(mine(t) && self.focus.is_some_and(hides));
        let calling = self.hands.iter().filter_map(over).any(calls);
        let on_it = self.hands.iter().filter_map(over).any(used);
        let elsewhere = match over(&self.hands[self.active]) {
            Some(Thing::Screen(id)) if Some(id) != self.focus => Some(id),
            _ => None,
        };
        self.bar_idle = if calling { 0.0 } else { self.bar_idle + self.dt };
        match elsewhere {
            // Not for something carried, which only passes.
            Some(id) if !on_it && !self.settings.open && self.carry.is_none() => {
                self.focus_wait += self.dt;
                if self.focus_wait > BAR_MOVES || !self.bar.open {
                    self.bar_idle = if hides(id) { BAR_STAYS } else { 0.0 };
                    self.set_focus(id);
                }
            }
            _ => self.focus_wait = 0.0,
        }
        if let Some((id, _)) = self.peek.filter(|p| p.1 > BAR_PEEKS && (!self.settings.open || Some(p.0) == self.focus)) {
            self.set_focus(id);
            self.bar_idle = 0.0;
        }
        let there = self.focused().is_some();
        self.settings.open &= self.tuned().is_some();
        let busy = self.settings.open || self.picker.open && self.replacing.is_some();
        self.bar.open = there && (busy || self.bar_idle < BAR_STAYS);
    }

    fn glide(&mut self) {
        let (dt, lag) = (self.dt, self.config.glide);
        let find = seen(&self.devices);
        let settings = self.focus.filter(|_| self.settings.open);
        for s in &mut self.screens {
            let id = s.id;
            let holder = s.at.anchor.device().and_then(|d| ["left", "right"].iter().position(|h| *h == d));
            // Pointing at a screen that follows that same hand must not turn it away.
            s.at.aimed_at = holder.and_then(|h| self.hands[h].over).is_some_and(|(t, _)| match t {
                Thing::Screen(o) | Thing::Release(o) => o == id,
                Thing::Toolbar | Thing::Grip | Thing::Settings => self.focus == Some(id),
                _ => false,
            });
            if !s.c.luma {
                s.at.update(dt, lag, &find);
            }
            let used = settings == Some(id)
                || self.hands.iter().any(|h| match h.held {
                    Held::Carry { thing, .. } => thing == Thing::Screen(id),
                    _ => matches!(h.over, Some((Thing::Screen(o) | Thing::Release(o), _)) if o == id),
                });
            s.look(self.head, used, dt);
            if !s.c.luma {
                ease(&mut s.fade, s.live && !s.away && !self.hidden, dt);
            }
        }
        if let Some(clear) = self.focus.and_then(|id| self.screen(id)).map(|s| self.clear_of(s)) {
            // Softly while the curve is being changed from there.
            let t = if self.settings.amount > 0.0 { 1.0 - (-dt / 0.1).exp() } else { 1.0 };
            self.settings_ahead += (clear - self.settings_ahead) * t;
        }
        self.picker_at.update(dt, lag, &find);
        if let Some(p) = &mut self.sky.settings_at {
            p.update(dt, lag, &find);
        }
        for f in [&mut self.bar, &mut self.settings, &mut self.picker, &mut self.release, &mut self.carried, &mut self.landing] {
            ease(&mut f.amount, f.open, dt);
        }
    }

    // Buttons.

    fn handle_tab(&mut self, events: &[Tab], pc: &mut dyn Desktop) {
        for e in events {
            match *e {
                Tab::Move(p) => match self.tab_pressed {
                    Some(Action::Mix(m)) => self.mix(m, p.x),
                    _ => self.tab_at = Dashboard.hit(&self.view(), p.x, p.y),
                },
                Tab::Down(p) => {
                    self.tab_at = Dashboard.hit(&self.view(), p.x, p.y);
                    self.tab_pressed = self.tab_at;
                    if let Some(Action::Mix(m)) = self.tab_at {
                        self.mix(m, p.x);
                    }
                }
                Tab::Up => {
                    if let Some(a) = self.tab_pressed.take().filter(|a| Some(*a) == self.tab_at) {
                        self.act(a, None, pc);
                        self.point_out(a);
                    }
                }
                Tab::Leave => {
                    self.tab_at = None;
                    if let Some(a @ Action::Mix(_)) = self.tab_pressed.take() {
                        self.act(a, None, pc);
                    }
                }
            }
        }
    }

    /// Says where to look for what a button on the dashboard has just opened.
    fn point_out(&mut self, a: Action) {
        let what = match a {
            Action::AddScreen => "Close the dashboard to choose what to add",
            Action::OpenGesture if self.menu_open("gesture") => "Close the dashboard to set up your wrist tap",
            Action::ToggleKeyboard if self.menu_open("keyboard") => "Close the dashboard to use the keyboard",
            Action::TakePicture => "Close the dashboard and hold up both hands",
            _ => return,
        };
        self.say(what);
    }

    /// Does what a button says. `hand` is the one that pressed it.
    fn act(&mut self, a: Action, hand: Option<usize>, pc: &mut dyn Desktop) {
        match a {
            Action::Grab | Action::Smaller | Action::Bigger | Action::Slide(_) | Action::Release => return,
            Action::ToggleSettings => {
                self.settings.open = !self.settings.open;
                return;
            }
            Action::Choose => {
                let beside = self.focused().and_then(|s| self.settings_pose(s));
                self.settings.open = false;
                return self.open_picker(self.focus, beside, pc);
            }
            Action::ToggleLock => self.adjust(|c| c.locked = !c.locked),
            Action::ToggleSnap => self.adjust(|c| c.snap = !c.snap),
            Action::ToggleSavePower => self.adjust(|c| c.save_power = !c.save_power),
            Action::ToggleAutoHide => self.adjust(|c| c.auto_hide = !c.auto_hide),
            Action::ToggleHideBar => self.adjust(|c| c.hide_bar = !c.hide_bar),
            Action::TogglePassthrough => self.adjust(|c| {
                c.passthrough = !c.passthrough;
                c.block_input &= c.passthrough;
            }),
            Action::ToggleBlockInput => self.adjust(|c| {
                c.block_input = !c.block_input;
                c.passthrough |= c.block_input;
            }),
            Action::PlaceBar(e) => self.adjust(|c| c.bar_edge = e),
            Action::Rate(n) => self.adjust(|c| c.fps = n),
            Action::CloseScreen => {
                self.settings.open = false;
                if let Some(id) = self.focus {
                    self.remove_screen(id, pc);
                }
            }
            Action::ToggleLuma => {
                if let Some(id) = self.focus {
                    self.toggle_luma(id, pc);
                }
            }
            Action::Leeway(l) => self.config.lumas.leeway = l,
            Action::Dock(p) => return self.press_dock(p, pc),
            Action::Stay(how) => self.stay(how, hand),
            Action::NextDevice => self.next_device(),
            Action::Pick(n) => drop(self.pick(n, false, pc)),
            Action::PreviousPage => self.page = self.page.saturating_sub(1),
            Action::NextPage => self.page += 1,
            Action::ClosePicker => self.picker.open = false,
            Action::BringHere => self.bring_all(pc),
            Action::ToggleHideAll => self.toggle_hidden(pc),
            Action::ToggleLockAll => {
                let on = !self.status().all_locked;
                self.screens.iter_mut().filter(|s| !s.c.luma).for_each(|s| s.c.locked = on);
            }
            Action::AddScreen => return self.open_picker(None, None, pc),
            Action::ToggleKeyboard => {
                let head = self.head;
                if let Some(k) = self.widgets.iter_mut().find(|w| w.name() == "keyboard") {
                    if k.is_open() { k.close() } else { k.open(head) }
                }
                self.put_away.clear();
            }
            Action::TakePicture => return pc.take_picture(),
            Action::OpenGesture => {
                let head = self.head;
                if let Some(g) = self.widgets.iter_mut().find(|w| w.name() == "gesture") {
                    if g.is_open() { g.close() } else { g.open(head) }
                }
                return;
            }
            Action::SaveLayout => {
                self.saving = !self.saving;
                return;
            }
            Action::Layout(n) if self.saving => {
                self.saving = false;
                self.config.layouts[n] = Some(self.screens.iter().map(kept).collect());
                self.say(format!("Saved as layout {}", n + 1));
            }
            Action::Layout(n) => match self.config.layouts[n].clone() {
                Some(l) => self.load_layout(l),
                None => self.say("Nothing is saved there yet. Press Save layout first."),
            },
            Action::ToggleAutostart => {
                match pc.start_with_steamvr(!self.autostart) {
                    Ok(()) => self.autostart = !self.autostart,
                    Err(e) => self.say(e),
                }
                return;
            }
            Action::ToggleTheme => {
                self.mixer = self.mixer.is_none().then(|| Mixer::new(self.config.theme));
                return;
            }
            Action::ReadyTheme(n) => self.wear(ui::READY[n].1),
            Action::OwnTheme => match self.config.own_theme {
                Some(t) => self.wear(t),
                None => return,
            },
            // The slider was let go.
            Action::Mix(_) => {
                let Some(m) = self.mixer.filter(|m| m.theme != self.config.theme) else { return };
                self.config.own_theme = Some(m.theme);
                self.dress(m.theme);
            }
            Action::ToggleUpdates => {
                self.updates_page = self.updates_page.is_none().then_some(0);
                self.updates.change(|n| n.updated = false);
                return;
            }
            Action::MoreNews => {
                self.updates_page = self.updates_page.map(|p| p + 1);
                return;
            }
            Action::ToggleAutoUpdate => {
                self.config.auto_update = !self.config.auto_update;
                self.updates.set_auto(self.config.auto_update);
                if self.config.auto_update {
                    self.updates.ask(Wish::Look);
                }
            }
            Action::UpdateNow => {
                match self.updates.now().phase {
                    Phase::Looking | Phase::Fetching(_) => {}
                    Phase::Found | Phase::Ready => self.updates.get_now(),
                    _ => self.updates.ask(Wish::Look),
                }
                return;
            }
            Action::Quit => self.quit = true,
        }
        self.changed();
    }

    fn mix(&mut self, m: Mix, x: f32) {
        if let Some(mixer) = &mut self.mixer {
            mixer.set(m, mixing::slide(x));
        }
    }

    fn wear(&mut self, theme: Theme) {
        self.mixer = self.mixer.map(|_| Mixer::new(theme));
        self.dress(theme);
    }

    /// Gives everything a new theme.
    fn dress(&mut self, theme: Theme) {
        self.config.theme = theme;
        self.pictures.extend((0..2).map(|i| (Layer::Dot(i), ui::dot(&theme))));
    }

    fn toggle_hidden(&mut self, pc: &mut dyn Desktop) {
        if !self.hidden {
            self.hidden = true;
            self.picker.open = false;
            self.put_away.clear();
            // The wrist menu stays: it is how everything is shown again.
            for (i, w) in self.widgets.iter_mut().enumerate().filter(|(_, w)| w.name() == "keyboard" && w.is_open()) {
                w.close();
                self.put_away.push(i);
            }
        } else {
            self.show_windows(pc);
            for i in std::mem::take(&mut self.put_away) {
                self.widgets[i].open(self.head);
            }
        }
    }

    fn menu_open(&self, name: &str) -> bool {
        self.widgets.iter().any(|w| w.name() == name && w.is_open())
    }

    fn open_picker(&mut self, replacing: Option<u64>, at: Option<Pose>, pc: &mut dyn Desktop) {
        self.choices = pc.choices();
        self.page = 0;
        self.replacing = replacing;
        self.picker.open = true;
        self.picker_at.put(at.unwrap_or_else(|| Pose::in_front_of(self.head, 0.9).offset(Vec3::Y * -0.1)));
        self.picker_at.home = Some(self.here());
    }

    /// Puts something from the list on a screen, and says on which.
    fn pick(&mut self, n: usize, luma: bool, pc: &mut dyn Desktop) -> Option<u64> {
        let (source, _) = self.choices.get(n).cloned()?;
        self.picker.open = false;
        let known = self.screens.iter().position(|s| s.c.source.same(&source));
        let changed = self.replacing.and_then(|id| self.screens.iter().position(|s| s.id == id));
        if !luma && !known.or(changed).is_some_and(|i| self.screens[i].c.luma) {
            self.show_windows(pc);
        }
        if let Some(i) = known {
            let id = self.screens[i].id;
            if self.screens[i].c.luma {
                self.open_luma(id, self.config.lumas.show, true, pc);
                return Some(id);
            }
            self.fetch(i);
            self.set_focus(id);
            return Some(id);
        }
        if let Some(i) = changed {
            // A new number, so that nothing of the old picture is kept.
            self.next_id += 1;
            let s = &mut self.screens[i];
            // One that never got a picture has no size of its own yet.
            if !s.fit {
                s.c.remember_width();
            }
            if s.c.luma {
                s.c.learn(&self.config.luma_widths);
            }
            (s.id, s.live, s.fit) = (self.next_id, false, !s.c.show(source));
            (s.star, s.grown) = (lumas::Star::settled(), 1.0);
            self.set_focus(self.next_id);
            return Some(self.next_id);
        }
        let id = self.add(ScreenConfig { source, ..ScreenConfig::default() });
        let i = self.screens.len() - 1;
        self.screens[i].fit = true;
        self.fetch(i);
        self.set_focus(id);
        Some(id)
    }

    fn bring_all(&mut self, pc: &mut dyn Desktop) {
        self.show_windows(pc);
        let head = self.head;
        let near = |p: Pose| p.pos.distance(head.pos) < 1.0;
        // Something worn within reach is where it should be.
        let lost: Vec<u64> = self
            .screens
            .iter()
            .filter(|s| !s.c.luma && (s.at.anchor == Anchor::Room || !s.at.pose().is_some_and(near)))
            .map(|s| s.id)
            .collect();
        for s in self.screens.iter_mut().filter(|s| lost.contains(&s.id)) {
            s.at = Placement::new(None, Anchor::Room);
        }
        let mut order = lost;
        order.sort_by_key(|id| Some(*id) != self.focus);
        for id in order {
            if let Some(i) = self.screens.iter().position(|s| s.id == id) {
                self.fetch(i);
            }
        }
        for w in self.widgets.iter_mut().filter(|w| w.is_open()) {
            w.open(head);
        }
    }

    fn load_layout(&mut self, layout: Vec<ScreenConfig>) {
        self.hidden = false;
        self.settings.open = false;
        let mut old = std::mem::take(&mut self.screens);
        for c in layout {
            let known = old.iter().position(|s| s.c.source.same(&c.source)).map(|i| old.swap_remove(i));
            self.add(c);
            if let (Some(k), Some(s)) = (known, self.screens.last_mut()) {
                // Already showing: keep its picture going.
                (s.id, s.aspect, s.live, s.fade) = (k.id, k.aspect, k.live, k.fade);
                // The sizes for other things are newer than the layout's.
                s.c.widths = k.c.widths;
                if s.c.luma && k.c.luma {
                    (s.star, s.at, s.grown) = (k.star, k.at, k.grown);
                } else if s.c.luma || k.c.luma {
                    s.fade = 0.0;
                }
            }
        }
        self.sky.aside = false;
        self.tidy_sky();
        self.settle_in();
    }

    fn status(&self) -> Status {
        Status {
            screens: self.screens.len(),
            all_locked: self.screens.iter().any(|s| !s.c.luma) && self.screens.iter().all(|s| s.c.locked || s.c.luma),
            all_hidden: self.hidden,
            keyboard_open: self.menu_open("keyboard"),
            dock_open: self.sky.dock.open,
            auto_recenter: self.config.auto_recenter,
            smoothing: self.config.pointer_smoothing,
            paste: News::Nothing,
        }
    }

    fn stay(&mut self, how: Stays, hand: Option<usize>) {
        let Some(s) = self.screens.iter_mut().find(|s| Some(s.id) == self.focus) else { return };
        let device = s.at.anchor.device().map(String::from).unwrap_or_else(|| {
            // The hand that is not pressing the button.
            (if hand == Some(0) { "right" } else { "left" }).into()
        });
        let offset = Pose::IDENTITY;
        let anchor = match how {
            Stays::InRoom => Anchor::Room,
            Stays::Locked => Anchor::Locked { device, offset },
            Stays::Follows => Anchor::Follow { device, offset },
        };
        if anchor.device().is_some_and(|d| seen(&self.devices)(d).is_none()) {
            return self.say("That controller is off. Turn it on first.");
        }
        s.at.attach(anchor, seen(&self.devices));
        s.at.home = None;
        if let Some(i) = self.screens.iter().position(|s| Some(s.id) == self.focus) {
            self.rehome(i);
        }
    }

    fn next_device(&mut self) {
        let find = seen(&self.devices);
        let on: Vec<&str> = self.devices.iter().filter(|d| d.pose.is_some()).map(|d| d.id.as_str()).collect();
        let Some(s) = self.screens.iter_mut().find(|s| Some(s.id) == self.focus) else { return };
        let mut anchor = s.at.anchor.clone();
        if let Anchor::Locked { device, .. } | Anchor::Follow { device, .. } = &mut anchor {
            let i = on.iter().position(|d| d == device).map_or(0, |i| i + 1);
            if let Some(next) = on.get(i % on.len().max(1)) {
                *device = next.to_string();
                s.at.attach(anchor, find);
            }
        }
    }

    // Drawing.

    fn view(&self) -> View {
        let round = |v: f32, step: f32| (v / step).round() * step;
        let focus = self.focus.and_then(|id| self.screen(id));
        let mut screen = focus.map(|s| s.c.clone()).unwrap_or_default();
        (screen.place, screen.home) = (None, None);
        screen.widths.clear();
        screen.anchor = Anchor::Room;
        screen.width = round(screen.width, 0.01);
        screen.curve = round(screen.curve, 0.001);
        screen.opacity = round(screen.opacity, 0.01);
        let anchor = focus.map(|s| &s.at.anchor);
        let device = anchor.and_then(Anchor::device);
        let label = device.map(|id| match (self.devices.iter().find(|d| d.id == id), id) {
            (Some(d), _) => d.label.clone(),
            (None, "left") => "Left hand (off)".into(),
            (None, "right") => "Right hand (off)".into(),
            _ => "Tracker (off)".into(),
        });
        let missing = self.screens.iter().filter(|s| waiting(s) && !s.c.luma).count();
        let notice = match &self.notice {
            Some((n, _)) => Some(n.clone()),
            None if self.saving => None,
            None if self.picker.open => Some("Close this menu to choose what to show".into()),
            None if self.menu_open("gesture") => Some("Close this menu to set up your wrist tap".into()),
            None if missing > 0 && !self.hidden => {
                Some(format!("{missing} of {} screens will show once the window is open again", self.screens.len()))
            }
            None => None,
        };
        View {
            // While a slider is held only this page changes, as it is quick.
            theme: self.mixer.map_or(self.config.theme, |m| m.theme),
            mixer: self.mixer,
            own_theme: self.config.own_theme,
            screen,
            stays: anchor.map(Stays::from).unwrap_or_default(),
            device: label.unwrap_or_default(),
            settings_open: self.settings.open,
            leeway: self.config.lumas.leeway,
            bars: self.config.bars(),
            choices: self
                .choices
                .iter()
                .map(|(s, detail)| Choice {
                    title: s.title(),
                    detail: detail.clone(),
                    monitor: matches!(s, Source::Monitor(_)),
                    used: self.screens.iter().any(|o| o.c.source.same(s)),
                })
                .collect(),
            page: self.page,
            replacing: self.replacing.is_some(),
            status: self.status(),
            gesture_open: self.menu_open("gesture"),
            layouts: std::array::from_fn(|i| self.config.layouts[i].is_some()),
            saving: self.saving,
            autostart: self.autostart,
            updates: self.updates_page,
            update: if self.hands_taken { self.updates.now() } else { Now::default() },
            auto_update: self.config.auto_update,
            notice,
        }
    }

    fn touch(&self, panel: Thing) -> Touch {
        let each = |f: &dyn Fn(&Hand) -> Option<Action>| [f(&self.hands[0]), f(&self.hands[1])];
        Touch {
            hover: each(&|h| h.over.filter(|(t, _)| *t == panel).and_then(|(_, a)| a)),
            pressed: each(&|h| match h.held {
                Held::Key { thing, action, .. } if thing == panel => Some(action),
                Held::Tug if panel == Thing::Dock => Some(Action::Dock(dock::Press::Tug)),
                Held::Slider(k) if panel == Thing::Settings => Some(Action::Slide(k)),
                Held::Carry { thing: Thing::Screen(id), .. } if matches!(panel, Thing::Toolbar | Thing::Grip) && self.focus == Some(id) => Some(Action::Grab),
                _ => None,
            }),
        }
    }

    fn draw(&mut self, dashboard_open: bool) {
        let view = self.view();
        let plain = ScreenConfig { source: view.screen.source.clone(), locked: view.screen.locked, bar_edge: view.screen.bar_edge, ..ScreenConfig::default() };
        // Only what the toolbar shows, or it is redrawn while a slider moves.
        let bar = View { theme: view.theme, settings_open: view.settings_open, bars: view.bars, screen: plain, ..View::default() };
        if self.bar.open && !view.screen.luma {
            self.redraw(Layer::Toolbar, Toolbar, bar, self.touch(Thing::Toolbar));
        }
        if let Some((edge, ..)) = self.focused().filter(|_| self.bar.open).and_then(|s| self.grip(s)) {
            let touch = self.touch(Thing::Grip);
            let live = touch.hovers(Action::Grab) || touch.presses(Action::Grab);
            let now = Grip { theme: view.theme, edge, locked: view.screen.locked, live };
            if self.grip_drawn != Some(now) {
                self.grip_drawn = Some(now);
                self.pictures.push((Layer::Grip, now.draw()));
            }
        }
        if self.release.open {
            let hand = |f: &dyn Fn(&Hand) -> bool| [f(&self.hands[0]), f(&self.hands[1])];
            let now = Release {
                theme: self.config.theme,
                over: hand(&|h| matches!(h.over, Some((Thing::Release(_), _)))),
                pressed: hand(&|h| matches!(h.held, Held::Key { thing: Thing::Release(_), .. })),
            };
            if self.release_drawn != Some(now) {
                self.release_drawn = Some(now);
                self.pictures.push((Layer::Release, now.draw()));
            }
        }
        if self.settings.open {
            self.redraw(Layer::Settings, Settings, view.clone(), self.touch(Thing::Settings));
        }
        if self.picker.open {
            self.redraw(Layer::Picker, Picker, view.clone(), self.touch(Thing::Picker));
        }
        if dashboard_open || !self.drawn.contains_key(&Layer::Dashboard) {
            let touch = Touch { hover: [self.tab_at, None], pressed: [self.tab_pressed, None] };
            self.redraw(Layer::Dashboard, Dashboard, view, touch);
        }
        for (i, w) in self.widgets.iter_mut().enumerate() {
            if let Some(p) = w.redraw() {
                self.pictures.push((Layer::Widget(i), p));
            }
        }
    }

    fn redraw<P: Panel>(&mut self, layer: Layer, panel: P, view: View, touch: Touch) {
        let now = (view, touch);
        if self.drawn.get(&layer) != Some(&now) {
            self.pictures.push((layer, panel.draw(&now.0, now.1)));
            self.drawn.insert(layer, now);
        }
    }

    /// What to show, where.
    pub fn layers(&self) -> Vec<Shown> {
        // SteamVR draws its dashboard below any numbered overlay, near or far.
        if !self.started || self.way.amount <= 0.0 {
            return Vec::new();
        }
        let shown = |layer, pose, width, alpha| Shown { layer, pose, width, height: None, curve: 0.0, alpha, sort: 0 };
        // A screen and its toolbar are kept together. Menus and widgets are
        // drawn over every screen, so that none can get lost behind one.
        let mut groups: Vec<Vec<Shown>> = Vec::new();
        let mut lumas: Vec<Vec<Shown>> = Vec::new();
        let mut over: Vec<Vec<Shown>> = Vec::new();
        if let Some(p) = self.tuned().filter(|s| s.c.luma && self.settings.amount > 0.0).and_then(|s| self.settings_pose(s)) {
            over.push(vec![shown(Layer::Settings, p, SETTINGS_WIDTH, self.settings.amount)]);
        }
        for s in &self.screens {
            let Some(pose) = s.at.pose().filter(|_| s.fade > 0.0) else { continue };
            let mut g = vec![Shown { curve: s.c.curve, ..shown(Layer::Screen(s.id), pose, s.wide(), s.c.opacity * s.fade) }];
            if self.landing_on == Some(s.id) && self.landing.amount > 0.0 {
                let width = s.wide() * drag::GROWN;
                // As round as the screen, so just as bent for its size.
                let curve = (s.c.curve * drag::GROWN).min(1.0);
                let frame = shown(Layer::Landing, pose.offset(Vec3::Z * 0.004), width, self.landing.amount * s.fade);
                g.push(Shown { curve, ..frame });
            }
            if let Some((p, size)) = Self::release_place(s).filter(|_| self.release_on == Some(s.id) && self.release.amount > 0.0) {
                g.push(shown(Layer::Release, p, size.x, self.release.amount * s.fade));
            }
            if self.focus == Some(s.id) {
                if let Some(p) = Self::toolbar_pose(s).filter(|_| self.bar.amount > 0.0 && !s.c.luma) {
                    g.push(shown(Layer::Toolbar, p, TOOLBAR_WIDTH, self.bar.amount * s.fade));
                }
                // Only once it has been drawn for the side it is on now.
                let grip = self.grip(s).filter(|g| self.bar.amount > 0.0 && self.grip_drawn.is_some_and(|d| d.edge == g.0));
                if let Some((_, p, size)) = grip {
                    g.push(shown(Layer::Grip, p, size.x, self.bar.amount * s.fade));
                }
                if let Some(p) = self.settings_pose(s).filter(|_| self.settings.amount > 0.0 && !s.c.luma) {
                    over.push(vec![shown(Layer::Settings, p, SETTINGS_WIDTH, self.settings.amount * s.fade)]);
                }
            }
            if s.c.luma { lumas.push(g) } else { groups.push(g) }
        }
        if let Some(p) = self.picker_at.pose().filter(|_| self.picker.amount > 0.0) {
            over.push(vec![shown(Layer::Picker, p, PICKER_WIDTH, self.picker.amount)]);
        }
        for (i, w) in self.widgets.iter().enumerate() {
            if let Some(p) = w.pose() {
                over.push(vec![shown(Layer::Widget(i), p, w.width(), w.opacity())]);
            }
        }
        let (menu, light) = self.sky_layers();
        over.extend(menu.into_iter().map(|s| vec![s]));
        // SteamVR draws by number, not by depth, so number them far to near.
        let depth = |g: &Vec<Shown>| g[0].pose.pos.distance(self.head.pos);
        for layers in [&mut groups, &mut lumas, &mut over] {
            layers.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
        }
        let mut out: Vec<Shown> = groups.into_iter().chain(lumas).chain(over).flatten().chain(light).collect();
        for (i, s) in out.iter_mut().enumerate() {
            s.sort = 10 + i as u32;
        }
        let mut top = 10 + out.len() as u32;
        if self.carried.amount > 0.0 {
            // Above the pointer: the beam comes from below.
            let w = self.carried_width;
            let p = self.carried_at.offset(Vec3::new(0.0, w * (drag::ASPECT / 2.0 + 0.06), 0.02));
            out.push(Shown { sort: top, ..shown(Layer::Carried, p, w, self.carried.amount) });
            top += 1;
        }
        for (i, h) in self.hands.iter().enumerate().filter(|(_, h)| h.pointing) {
            let Some(ray) = h.last.aim.map(Ray::from_pose) else { continue };
            let Some((thing, hit)) = self.aim(i, ray) else { continue };
            let face = self.shape(thing).map_or(self.head.rot, |(p, ..)| p.rot);
            let point = hit.point - ray.dir * 0.004;
            let length = ray.origin.distance(point).max(0.01);
            let beam = shown(Layer::Beam(i), beam_pose(ray.origin, point, self.head.pos), length, 1.0);
            out.push(Shown { height: Some(0.004), sort: top, ..beam });
            // The same apparent size near and far.
            let dot = shown(Layer::Dot(i), Pose { pos: point, rot: face }, (0.016 * hit.distance).clamp(0.008, 0.08), 1.0);
            out.push(Shown { sort: top + 1, ..dot });
        }
        out.iter_mut().for_each(|s| s.alpha *= self.way.amount);
        out
    }
}

/// A place on a screen as seen from its middle, from -1 at its left edge to 1.
/// The sides of a bent screen come forward and turn inwards.
fn along(width: f32, curve: f32, side: f32) -> Pose {
    let half = std::f32::consts::PI * curve;
    if half < 1e-3 {
        return Pose { pos: Vec3::X * side * width / 2.0, rot: Quat::IDENTITY };
    }
    let (radius, turn) = (width / (2.0 * half), side * half);
    Pose { pos: Vec3::new(radius * turn.sin(), 0.0, radius * (1.0 - turn.cos())), rot: Quat::from_rotation_y(-turn) }
}

/// How far a bent screen comes forward between two places across it, both
/// measured from its middle.
fn bulge(width: f32, curve: f32, from: f32, to: f32) -> f32 {
    let half = std::f32::consts::PI * curve;
    if half < 1e-3 {
        return 0.0;
    }
    let radius = width / (2.0 * half);
    let at = |i: i32| half * i as f32 / 40.0;
    (-40..=40).map(at).filter(|a| (from..=to).contains(&(radius * a.sin()))).map(|a| radius * (1.0 - a.cos())).fold(0.0, f32::max)
}

/// Its window is not open now.
fn waiting(s: &Screen) -> bool {
    !s.live && matches!(s.c.source, Source::Window { .. })
}

/// How a screen is written down.
fn kept(s: &Screen) -> ScreenConfig {
    if s.c.luma {
        // Its place is in the view.
        return ScreenConfig { place: None, home: None, ..s.c.clone() };
    }
    ScreenConfig { place: s.at.rest().or(s.c.place), home: s.at.home, anchor: s.at.anchor.clone(), ..s.c.clone() }
}
