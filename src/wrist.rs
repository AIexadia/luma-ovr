//! The wrist menu: time, batteries, Discord messages and the big switches.
//! It shows when the wearer turns the wrist to look at it.

use crate::chatbox::Caption;
use crate::media::SharedDeck;
use crate::messages::{age, SharedInbox};
use crate::place::{Anchor, Placement};
use crate::space::Pose;
use crate::ui::wrist::{self as ui, Act, Bar, Row, Side, View, ROWS};
use crate::widget::{Command, Pointer, Status, Widget, World};
use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;
use tiny_skia::Pixmap;

const MIN_WIDTH: f32 = 0.14;
const MAX_WIDTH: f32 = 0.6;
const HANDS: [&str; 2] = ["left", "right"];
/// Appears when turned within the first angle of the face, and goes away past
/// the second, so it does not flicker at the edge.
const SHOW_WITHIN: f32 = 38.0;
const HIDE_PAST: f32 = 58.0;
/// The same for how far off the middle of the view it is.
const SEEN_WITHIN: f32 = 32.0;
const UNSEEN_PAST: f32 = 50.0;
/// Seconds of looking before it appears, so passing glances do not count.
const DWELL: f32 = 0.12;
const LINGER: f32 = 0.25;
const FADE: f32 = 0.14;
/// Seconds the wrist buzzes for a new message.
const BUZZ: f32 = 0.09;
const MOST_BARS: usize = 12;

/// The local date and time, and how the person's Windows writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub hour: u32,
    pub minute: u32,
    /// 0 is Sunday.
    pub weekday: usize,
    /// 1 to 12.
    pub month: usize,
    pub day: u32,
    pub hours24: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// 0 is left, 1 is right.
    hand: usize,
    /// Shown all the time, not only when looked at.
    always: bool,
    /// None does as Windows does.
    hours24: Option<bool>,
    /// No buzz for new messages. They are still listed.
    muted: bool,
    /// Shows the song in VRChat's chatbox.
    share_song: bool,
    width: f32,
    /// Where it sits, seen from the controller.
    offset: Pose,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { hand: 0, always: false, hours24: None, muted: false, share_song: false, width: 0.24, offset: on_wrist(0) }
    }
}

/// Like a watch: over the back of the wrist, behind the controller, upright
/// when the forearm is held across the body with the palm down.
fn on_wrist(hand: usize) -> Pose {
    let rot = Quat::from_mat3(&Mat3::from_cols(Vec3::NEG_Z, Vec3::NEG_Y, Vec3::NEG_X));
    let left = Pose { pos: Vec3::new(-0.07, 0.0, 0.13), rot };
    if hand == 0 { left } else { mirror(left) }
}

/// The same place on the other arm.
fn mirror(p: Pose) -> Pose {
    let (v, q) = (p.pos, p.rot);
    Pose { pos: Vec3::new(-v.x, v.y, v.z), rot: Quat::from_xyzw(q.x, -q.y, -q.z, q.w) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Page {
    Messages,
    /// Reading one message, by its number and time.
    Message(u32, SystemTime),
    Settings,
}

pub struct Wrist {
    settings: Settings,
    place: Placement,
    inbox: SharedInbox,
    clock: fn() -> Clock,
    deck: SharedDeck,
    caption: Caption,
    page: Page,
    scroll: f32,
    heard: u64,
    buzz: f32,
    looking: f32,
    shown: bool,
    fade: f32,
    /// Seconds since a hand last pointed here.
    idle: f32,
    hover: [Option<Act>; 2],
    pressed: [Option<Act>; 2],
    view: View,
    drawn: Option<View>,
}

impl Wrist {
    /// `saved` is what `save` returned last time.
    pub fn new(saved: &serde_json::Value, inbox: SharedInbox, clock: fn() -> Clock) -> Wrist {
        let mut s: Settings = Settings::deserialize(saved).unwrap_or_default();
        s.hand = s.hand.min(1);
        s.width = if s.width.is_finite() { s.width.clamp(MIN_WIDTH, MAX_WIDTH) } else { 0.24 };
        if !s.offset.is_sane() || s.offset.pos.length() > 1.0 {
            s.offset = on_wrist(s.hand);
        }
        let view = View {
            time: String::new(),
            half: "",
            date: String::new(),
            bars: Vec::new(),
            access: Default::default(),
            muted: s.muted,
            side: Side::Messages { rows: Vec::new(), above: false, below: false },
            status: Status::default(),
            song: None,
            share: s.share_song,
            unheard: false,
            accent: [255; 3],
            hover: [None; 2],
            pressed: [None; 2],
        };
        Wrist {
            place: Placement::new(None, anchor(&s)),
            settings: s,
            inbox,
            clock,
            deck: SharedDeck::default(),
            caption: Caption::default(),
            page: Page::Messages,
            scroll: 0.0,
            heard: 0,
            buzz: 0.0,
            looking: 0.0,
            shown: false,
            fade: 0.0,
            idle: f32::MAX,
            hover: [None; 2],
            pressed: [None; 2],
            view,
            drawn: None,
        }
    }

    /// Adds media controls. The keyboard passes the caption on to VRChat.
    pub fn playing(mut self, deck: SharedDeck, caption: Caption) -> Wrist {
        self.deck = deck;
        self.caption = caption;
        self
    }

    fn update_song(&mut self) {
        self.view.song = self.deck.song();
        self.view.share = self.settings.share_song;
        let line = self.view.song.as_ref().filter(|s| s.playing && self.settings.share_song).map(|s| s.line());
        if let Ok(mut c) = self.caption.lock() {
            self.view.unheard = c.heard == Some(false);
            c.text = line;
        }
    }

    fn update_shown(&mut self, world: &World) {
        let worn = world.device(HANDS[self.settings.hand]).is_some_and(|d| d.pose.is_some());
        let want = match self.place.pose() {
            Some(p) if worn => {
                let busy = self.place.carried() || self.pressed.iter().any(Option::is_some) || self.idle < LINGER;
                self.settings.always || busy || looked_at(p, world.head, self.shown)
            }
            _ => false,
        };
        // Looking has to last a moment before it counts, and so does looking away.
        self.looking = if want == self.shown { 0.0 } else { self.looking + world.dt };
        if self.looking > if want { DWELL } else { LINGER } {
            self.shown = want;
            self.looking = 0.0;
        }
        let step = world.dt / FADE;
        self.fade = (self.fade + if self.shown { step } else { -step }).clamp(0.0, 1.0);
        if self.fade == 0.0 && !self.shown {
            // Next time it opens on the latest messages.
            self.page = Page::Messages;
            self.scroll = 0.0;
        }
    }

    fn update_view(&mut self, world: &World) {
        let c = (self.clock)();
        let hours24 = self.settings.hours24.unwrap_or(c.hours24);
        self.view.time = if hours24 {
            format!("{:02}:{:02}", c.hour, c.minute)
        } else {
            format!("{}:{:02}", (c.hour + 11) % 12 + 1, c.minute)
        };
        self.view.half = match (hours24, c.hour) {
            (true, _) => "",
            (_, 0..12) => "AM",
            _ => "PM",
        };
        self.view.date = date(&c);
        self.view.bars = bars(world);
        self.view.muted = self.settings.muted;
        self.view.status = world.status;
        self.view.accent = world.accent;
        self.update_song();
        let Ok(inbox) = self.inbox.lock() else { return };
        self.view.access = inbox.access;
        let now = SystemTime::now();
        let row = |m: &crate::messages::Message| Row { from: m.from.clone(), text: m.text.clone(), age: age(m.at, now) };
        if let Page::Message(id, at) = self.page {
            match inbox.messages.iter().find(|m| m.id == id && m.at == at) {
                Some(m) => {
                    self.view.side = Side::Message(row(m));
                    return;
                }
                None => self.page = Page::Messages,
            }
        }
        if self.page == Page::Settings {
            self.view.side = Side::Settings { hand: self.settings.hand, always: self.settings.always };
            return;
        }
        if let Some((words, _)) = world.status.paste.words() {
            self.view.side = Side::Paste(words);
            return;
        }
        let last = inbox.messages.len().saturating_sub(ROWS);
        self.scroll = self.scroll.clamp(0.0, last as f32);
        let first = self.scroll.round() as usize;
        self.view.side = Side::Messages {
            rows: inbox.messages.iter().skip(first).take(ROWS).map(row).collect(),
            above: first > 0,
            below: first < last,
        };
    }

    fn wear(&mut self, hand: usize) {
        if hand != self.settings.hand {
            self.settings.hand = hand;
            self.settings.offset = mirror(self.settings.offset);
            self.place = Placement::new(None, anchor(&self.settings));
        }
    }

    fn act(&mut self, a: Act, out: &mut Vec<Command>) {
        match a {
            Act::AddScreen => return out.push(Command::AddScreen),
            Act::Keyboard => return out.push(Command::ToggleKeyboard),
            Act::Paste => return out.push(Command::PasteToGame),
            Act::LockAll => return out.push(Command::ToggleLockAll),
            Act::HideAll => return out.push(Command::ToggleHideAll),
            Act::Media(p) => return self.deck.press(p),
            Act::Close => return self.page = Page::Messages,
            Act::Settings => {
                self.page = if self.page == Page::Settings { Page::Messages } else { Page::Settings };
                return;
            }
            Act::Open(i) => {
                let n = self.scroll.round() as usize + i;
                if let Some(m) = self.inbox.lock().ok().and_then(|b| b.messages.get(n).cloned()) {
                    self.page = Page::Message(m.id, m.at);
                }
                return;
            }
            Act::Allow => {
                if let Ok(mut b) = self.inbox.lock() {
                    b.open_settings = true;
                }
                return;
            }
            Act::Clock => {
                let shown = self.settings.hours24.unwrap_or_else(|| (self.clock)().hours24);
                self.settings.hours24 = Some(!shown);
            }
            Act::Mute => self.settings.muted = !self.settings.muted,
            Act::Share => self.settings.share_song = !self.settings.share_song,
            Act::Hand(h) => self.wear(h),
            Act::Always(on) => self.settings.always = on,
            Act::Reset => {
                self.settings.offset = on_wrist(self.settings.hand);
                self.settings.width = Settings::default().width;
                self.place = Placement::new(None, anchor(&self.settings));
            }
        }
        out.push(Command::Save);
    }
}

fn anchor(s: &Settings) -> Anchor {
    Anchor::Locked { device: HANDS[s.hand].into(), offset: s.offset }
}

fn looked_at(panel: Pose, head: Pose, already: bool) -> bool {
    let (turned, seen) = if already { (HIDE_PAST, UNSEEN_PAST) } else { (SHOW_WITHIN, SEEN_WITHIN) };
    let to_head = head.pos - panel.pos;
    let facing = (panel.rot * Vec3::Z).angle_between(to_head).to_degrees();
    let off_view = (head.rot * Vec3::NEG_Z).angle_between(-to_head).to_degrees();
    to_head.length() < 1.2 && facing < turned && off_view < seen
}

fn date(c: &Clock) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
    ];
    format!("{}, {} {}", DAYS[c.weekday % 7], MONTHS[(c.month + 11) % 12], c.day)
}

/// Hands first, then trackers by name. If there are too many, the fullest go.
fn bars(world: &World) -> Vec<Bar> {
    let mut all: Vec<(usize, Bar)> = world
        .devices
        .iter()
        .filter_map(|d| {
            let percent = (d.battery.filter(|b| b.is_finite())?.clamp(0.0, 1.0) * 100.0).round() as u32;
            let order = HANDS.iter().position(|h| *h == d.id).unwrap_or(2);
            Some((order, Bar { label: d.label.clone(), percent, charging: d.charging }))
        })
        .collect();
    if all.len() > MOST_BARS {
        all.sort_by_key(|(_, b)| b.percent);
        all.truncate(MOST_BARS);
    }
    all.sort_by(|(a, x), (b, y)| (a, &x.label).cmp(&(b, &y.label)));
    all.into_iter().map(|(_, b)| b).collect()
}

impl Widget for Wrist {
    fn name(&self) -> &'static str {
        "wrist"
    }

    fn pixels(&self) -> (u32, u32) {
        ui::PIXELS
    }

    fn width(&self) -> f32 {
        self.settings.width
    }

    fn pose(&self) -> Option<Pose> {
        self.place.pose().filter(|_| self.fade > 0.0)
    }

    fn opacity(&self) -> f32 {
        self.fade
    }

    fn worn_on(&self) -> Option<usize> {
        Some(self.settings.hand)
    }

    fn placement(&mut self) -> Option<&mut Placement> {
        Some(&mut self.place)
    }

    fn resize(&mut self, factor: f32) {
        self.settings.width = (self.settings.width * factor).clamp(MIN_WIDTH, MAX_WIDTH);
    }

    fn is_handle(&self, x: f32, y: f32) -> bool {
        ui::is_frame(&self.view, x, y)
    }

    fn tick(&mut self, world: &mut World) {
        let was_carried = self.place.carried();
        self.place.update(world.dt, world.glide, world.find());
        if let Anchor::Locked { offset, .. } = &self.place.anchor {
            if !was_carried && *offset != self.settings.offset {
                self.settings.offset = *offset;
                world.out.push(Command::Save);
            }
        }
        self.idle += world.dt;
        let arrived = self.inbox.lock().map_or(self.heard, |b| b.arrived);
        if arrived != self.heard {
            self.heard = arrived;
            self.buzz = if self.settings.muted { 0.0 } else { BUZZ };
        }
        if self.buzz > 0.0 {
            self.buzz -= world.dt;
            world.out.push(Command::Buzz { hand: self.settings.hand, strength: 0.5 });
        }
        self.update_shown(world);
        self.update_view(world);
    }

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World) {
        let hand = hand.min(1);
        self.idle = 0.0;
        match event {
            Pointer::Hover(x, y) => self.hover[hand] = ui::hit(&self.view, x, y),
            Pointer::Down(x, y) => {
                self.hover[hand] = ui::hit(&self.view, x, y);
                self.pressed[hand] = self.hover[hand];
            }
            Pointer::Held(x, y) => self.hover[hand] = ui::hit(&self.view, x, y),
            Pointer::Up(x, y) => {
                let on = ui::hit(&self.view, x, y);
                if let Some(a) = self.pressed[hand].take().filter(|a| Some(*a) == on) {
                    self.act(a, world.out);
                }
            }
            Pointer::Scroll(rows) => {
                if self.page == Page::Messages {
                    self.scroll -= rows;
                }
            }
            Pointer::Leave => {
                self.hover[hand] = None;
                self.pressed[hand] = None;
            }
        }
        self.update_view(world);
    }

    fn redraw(&mut self) -> Option<Pixmap> {
        // Hidden panels cost nothing.
        if self.fade == 0.0 {
            return None;
        }
        self.view.hover = self.hover;
        self.view.pressed = self.pressed;
        if self.drawn.as_ref() == Some(&self.view) {
            return None;
        }
        self.drawn = Some(self.view.clone());
        Some(ui::draw(&self.view))
    }

    fn save(&self) -> serde_json::Value {
        serde_json::to_value(&self.settings).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{Press, Song, COVER};
    use crate::messages::Message;
    use crate::widget::Device;
    use std::time::Duration;

    const DT: f32 = 1.0 / 90.0;

    fn evening() -> Clock {
        Clock { hour: 21, minute: 47, weekday: 6, month: 12, day: 26, hours24: true }
    }

    fn head() -> Pose {
        // Looking down at the forearms.
        Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot: Quat::from_rotation_x(-0.9) }
    }

    /// A left hand so that the menu on it faces the head, or its back does.
    fn hand(turned: bool) -> Pose {
        let panel = Pose { pos: Vec3::new(0.0, 1.6, 0.0) + head().rot * Vec3::new(0.0, 0.0, -0.4), rot: head().rot };
        let p = panel.then(on_wrist(0).inverse());
        if turned { p } else { Pose { rot: p.rot * Quat::from_rotation_z(3.0), ..p } }
    }

    fn device(id: &str, label: &str, battery: Option<f32>, pose: Option<Pose>) -> Device {
        Device { id: id.into(), label: label.into(), pose, battery, charging: false }
    }

    struct Rig {
        wrist: Wrist,
        devices: Vec<Device>,
        out: Vec<Command>,
    }

    impl Rig {
        fn new(saved: serde_json::Value) -> Rig {
            let devices = vec![device("left", "Left hand", Some(0.86), Some(hand(true)))];
            Rig { wrist: Wrist::new(&saved, SharedInbox::default(), evening), devices, out: Vec::new() }
        }

        fn with<R>(&mut self, f: impl FnOnce(&mut Wrist, &mut World) -> R) -> R {
            let mut w = World {
                head: head(),
                dt: DT,
                devices: &self.devices,
                accent: [255, 106, 69],
                glide: 0.16,
                hands_busy: false,
                status: Status::default(),
                out: &mut self.out,
            };
            f(&mut self.wrist, &mut w)
        }

        fn run(&mut self, seconds: f32) {
            for _ in 0..(seconds / DT) as usize {
                self.with(|w, world| w.tick(world));
            }
        }

        fn press(&mut self, a: Act) {
            let (w, h) = ui::PIXELS;
            let spot = (0..h).step_by(8).flat_map(|y| (0..w).step_by(8).map(move |x| (x as f32 + 4.0, y as f32 + 4.0)));
            let (x, y) = spot.into_iter().find(|p| ui::hit(&self.wrist.view, p.0, p.1) == Some(a)).expect("the button is there");
            for e in [Pointer::Hover(x, y), Pointer::Down(x, y), Pointer::Held(x, y), Pointer::Up(x, y)] {
                self.with(|w, world| w.pointer(1, e, world));
            }
        }

        fn mail(&mut self, ids: std::ops::Range<u32>) {
            let new = ids.map(|id| {
                let at = SystemTime::UNIX_EPOCH + Duration::from_secs(id as u64);
                Message { id, from: format!("p{id}"), text: "hello".into(), at }
            });
            self.wrist.inbox.lock().unwrap().add(new.collect());
        }

        fn first_row(&self) -> String {
            match &self.wrist.view.side {
                Side::Messages { rows, .. } => rows[0].from.clone(),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn shows_when_turned_to_the_face_and_hides_when_turned_away() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.05);
        assert!(r.wrist.pose().is_none(), "a glance is not enough");
        r.run(0.5);
        assert!(r.wrist.pose().is_some() && r.wrist.opacity() == 1.0);
        r.devices[0].pose = Some(hand(false));
        r.run(0.8);
        assert!(r.wrist.pose().is_none());
        r.wrist.settings.always = true;
        r.run(0.8);
        assert!(r.wrist.pose().is_some());
        r.devices[0].pose = None;
        r.run(0.8);
        assert!(r.wrist.pose().is_none(), "a sleeping controller leaves no menu behind");
    }

    #[test]
    fn does_not_flicker_at_the_edge() {
        let mut r = Rig::new(serde_json::Value::Null);
        let tilt = |deg: f32| {
            let panel = Pose { pos: hand(true).then(on_wrist(0)).pos, rot: head().rot * Quat::from_rotation_y(deg.to_radians()) };
            Some(panel.then(on_wrist(0).inverse()))
        };
        r.devices[0].pose = tilt(48.0);
        r.run(0.5);
        assert!(!r.wrist.shown);
        r.devices[0].pose = tilt(20.0);
        r.run(0.5);
        r.devices[0].pose = tilt(48.0);
        r.run(0.8);
        assert!(r.wrist.shown);
    }

    #[test]
    fn the_right_wrist_mirrors_the_left() {
        let (l, r) = (on_wrist(0), on_wrist(1));
        assert!((l.rot * Vec3::Z).distance(Vec3::NEG_X) < 1e-5 && (r.rot * Vec3::Z).distance(Vec3::X) < 1e-5);
        assert!((l.rot * Vec3::X).distance(Vec3::NEG_Z) < 1e-5 && (r.rot * Vec3::X).distance(Vec3::Z) < 1e-5);
        assert!((r.rot * Vec3::Y).distance(l.rot * Vec3::Y) < 1e-5);
        assert!(mirror(r).near(l));
    }

    #[test]
    fn a_new_message_buzzes_once_unless_muted() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.mail(1..3);
        r.run(0.3);
        assert!(r.out.is_empty(), "old messages are not news");
        r.mail(3..4);
        r.run(1.0);
        assert!((5..12).contains(&r.out.len()) && matches!(r.out[0], Command::Buzz { hand: 0, .. }), "{:?}", r.out.len());
        r.press(Act::Mute);
        r.out.clear();
        r.mail(4..5);
        r.run(0.3);
        assert!(r.out.is_empty());
        assert_eq!(r.first_row(), "p4");
    }

    #[test]
    fn messages_scroll_open_and_close() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.mail(1..8);
        r.run(0.5);
        for _ in 0..20 {
            r.with(|w, world| w.pointer(1, Pointer::Scroll(-0.5), world));
        }
        assert_eq!(r.first_row(), "p3");
        r.press(Act::Open(1));
        assert!(matches!(&r.wrist.view.side, Side::Message(m) if m.from == "p2"));
        r.press(Act::Close);
        r.with(|w, world| w.pointer(1, Pointer::Scroll(50.0), world));
        assert_eq!(r.first_row(), "p7");
    }

    #[test]
    fn buttons_reach_the_app_and_settings_are_kept() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.5);
        for (a, c) in [
            (Act::AddScreen, Command::AddScreen),
            (Act::Keyboard, Command::ToggleKeyboard),
            (Act::Paste, Command::PasteToGame),
            (Act::LockAll, Command::ToggleLockAll),
            (Act::HideAll, Command::ToggleHideAll),
        ] {
            r.press(a);
            assert_eq!(r.out.pop(), Some(c));
        }
        r.press(Act::Clock);
        assert_eq!((r.wrist.view.time.as_str(), r.wrist.view.half), ("9:47", "PM"));
        r.press(Act::Settings);
        r.press(Act::Hand(1));
        r.press(Act::Always(true));
        assert_eq!(r.wrist.worn_on(), Some(1));
        assert_eq!(r.out.last(), Some(&Command::Save));
        let again = Wrist::new(&r.wrist.save(), SharedInbox::default(), evening);
        assert_eq!(again.settings, r.wrist.settings);
        let odd = serde_json::json!({ "hand": 9, "width": 900.0, "offset": { "pos": [50.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0, 1.0] } });
        let odd = Wrist::new(&odd, SharedInbox::default(), evening).settings;
        assert_eq!((odd.hand, odd.width, odd.offset), (1, MAX_WIDTH, on_wrist(1)));
    }

    #[test]
    fn without_access_one_press_leads_to_the_switch() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.wrist.inbox.lock().unwrap().access = crate::messages::Access::Denied;
        r.run(0.5);
        r.press(Act::Allow);
        assert!(r.wrist.inbox.lock().unwrap().open_settings);
    }

    #[test]
    fn the_strip_controls_the_player_and_shares_the_song() {
        let mut r = Rig::new(serde_json::Value::Null);
        let (deck, caption) = (SharedDeck::default(), Caption::default());
        r.wrist = Wrist::new(&serde_json::Value::Null, SharedInbox::default(), evening).playing(deck.clone(), caption.clone());
        r.run(0.5);
        let low = (300.0, ui::PIXELS.1 as f32 - 60.0);
        assert!(!r.wrist.is_handle(low.0, low.1), "nothing plays, so nothing hangs there");
        let mut song = Song { title: "Night Drive".into(), artist: "The Testers".into(), playing: true, can_skip: true, ..Default::default() };
        deck.set_song(Some(song.clone()));
        r.run(0.1);
        assert!(r.wrist.is_handle(low.0, low.1));
        r.press(Act::Media(Press::Next));
        r.press(Act::Media(Press::Toggle));
        assert_eq!(deck.presses(Duration::ZERO), [Press::Next, Press::Toggle]);
        let said = || caption.lock().unwrap().text.clone();
        assert_eq!(said(), None, "off until asked for");
        r.press(Act::Share);
        assert_eq!(said().as_deref(), Some("♪ Night Drive · The Testers"));
        assert_eq!(r.out.last(), Some(&Command::Save));
        // Also while nobody looks at the wrist.
        r.devices.clear();
        r.run(1.0);
        song.playing = false;
        deck.set_song(Some(song));
        r.run(0.1);
        assert_eq!(said(), None, "a paused song is not shown");
    }

    #[test]
    fn a_press_that_slides_off_does_nothing() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.5);
        let down = Pointer::Down(100.0, 650.0);
        r.with(|w, world| w.pointer(1, down, world));
        assert_eq!(r.wrist.pressed[1], Some(Act::AddScreen));
        r.with(|w, world| w.pointer(1, Pointer::Up(-50.0, 0.0), world));
        assert!(r.out.is_empty());
    }

    #[test]
    fn carrying_it_moves_it_on_the_arm_for_good() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.5);
        let goal = r.wrist.pose().unwrap().offset(Vec3::new(0.05, 0.02, 0.0));
        for _ in 0..90 {
            r.wrist.placement().unwrap().carry_to(goal);
            r.run(DT * 1.5);
        }
        assert!(!r.out.contains(&Command::Save), "not while it is still in the hand");
        let left = r.devices[0].pose;
        r.wrist.placement().unwrap().drop_it(|_| left);
        r.run(0.1);
        assert!(r.out.contains(&Command::Save));
        assert!(left.unwrap().then(r.wrist.settings.offset).near(goal));
    }

    #[test]
    fn batteries_list_hands_first_and_keep_the_emptiest() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.devices = vec![
            device("T1", "Hip", Some(0.64), None),
            device("right", "Right hand", Some(0.72), None),
            device("left", "Left hand", Some(0.86), None),
            device("T2", "Chest", None, None),
        ];
        r.run(0.1);
        let names = |r: &Rig| r.wrist.view.bars.iter().map(|b| b.label.clone()).collect::<Vec<_>>();
        assert_eq!(names(&r), ["Left hand", "Right hand", "Hip"]);
        r.devices.extend((0..12).map(|i| device(&format!("X{i}"), &format!("Tracker {i}"), Some(i as f32 / 100.0), None)));
        r.run(0.1);
        assert_eq!(r.wrist.view.bars.len(), MOST_BARS);
        assert!(!names(&r).contains(&"Left hand".to_string()));
    }

    #[test]
    fn redraws_only_when_something_changed() {
        let mut r = Rig::new(serde_json::Value::Null);
        assert!(r.wrist.redraw().is_none(), "hidden");
        r.run(0.5);
        assert!(r.wrist.redraw().is_some());
        r.run(0.2);
        assert!(r.wrist.redraw().is_none());
        r.devices[0].battery = Some(0.5);
        r.run(0.02);
        assert!(r.wrist.redraw().is_some());
    }

    /// Saves what it looks like, for `cargo test -- --ignored pictures`.
    #[test]
    #[ignore]
    fn pictures() {
        std::fs::create_dir_all("preview").unwrap();
        let mut r = Rig::new(serde_json::Value::Null);
        let now = SystemTime::now();
        let said = |id: u32, minutes: u64, from: &str, text: &str| Message {
            id,
            from: from.into(),
            text: text.into(),
            at: now - Duration::from_secs(minutes * 60),
        };
        let shot = |r: &mut Rig, name: &str| {
            r.run(0.3);
            r.wrist.drawn = None;
            r.wrist.redraw().unwrap().save_png(format!("preview/wrist-{name}.png")).unwrap();
        };
        r.run(0.5);
        shot(&mut r, "quiet");
        for (id, l, b) in [("right", "Right hand", 0.72), ("a", "Hip", 0.64), ("b", "Left foot", 1.0), ("c", "Right foot", 0.17)] {
            r.devices.push(device(id, l, Some(b), None));
        }
        r.devices[3].charging = true;
        r.wrist.inbox.lock().unwrap().add(vec![
            said(1, 0, "Mika", "you joining the world hop?"),
            said(2, 4, "Jules in #vr-night", "we moved to the rooftop map, come over when you are done with whatever you are doing over there because we are about to start the second round and need one more"),
            said(3, 12, "Ren", "sent a picture"),
            said(4, 90, "Somebody with a very long name in #general", "hi"),
        ]);
        r.with(|w, world| w.pointer(1, Pointer::Hover(1000.0, 260.0), world));
        shot(&mut r, "messages");
        let cover = (0..COVER * COVER).flat_map(|i| [(i / COVER * 2 + 40) as u8, 60, (i % COVER * 2 + 50) as u8, 255]).collect();
        let song = Song {
            title: "Night Drive".into(),
            artist: "The Testers".into(),
            playing: true,
            can_skip: true,
            can_go_back: true,
            cover: Some(std::sync::Arc::new(cover)),
        };
        r.wrist.deck.set_song(Some(song.clone()));
        shot(&mut r, "song");
        r.run(0.1);
        r.press(Act::Share);
        r.wrist.caption.lock().unwrap().heard = Some(false);
        r.wrist.deck.set_song(Some(Song { title: "A rather long video title that somebody uploaded with many words".into(), playing: false, can_go_back: false, cover: None, ..song }));
        shot(&mut r, "song-shared");
        r.wrist.deck.set_song(None);
        r.press(Act::Open(1));
        shot(&mut r, "message");
        r.press(Act::Close);
        r.press(Act::Settings);
        r.press(Act::Clock);
        for l in ["Chest", "Left elbow", "Right elbow", "Left knee", "Right knee", "Tracker LHR-1A2B3C4D"] {
            r.devices.push(device(l, l, Some(0.4), None));
        }
        shot(&mut r, "settings");
        r.wrist.page = Page::Messages;
        *r.wrist.inbox.lock().unwrap() = Default::default();
        r.wrist.inbox.lock().unwrap().access = crate::messages::Access::Denied;
        shot(&mut r, "denied");
    }
}
