//! The wrist menu: time, batteries, the PC's load, messages, shortcuts and the
//! big switches.
//! It shows when the wearer turns the wrist to look at it.

use crate::chatbox::Caption;
use crate::media::SharedDeck;
use crate::melody::Player;
use crate::messages::{age, is_discord, Access, Choice, Direct, SharedInbox};
use crate::place::{Anchor, Placement};
use crate::shortcuts::{Shortcut, KEYS, MOST};
use crate::space::Pose;
use crate::stats::SharedGauge;
use crate::ui::wrist::{self as ui, Act, Bar, Cue, Page as Panel, Row, Side, Tab, View, APPS, ROWS};
use crate::widget::{Bars, Command, Edge, Pointer, Status, Widget, World};
use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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
/// Apps to remember for the list of who may notify.
const MOST_APPS: usize = 60;
/// Seconds a half-made shortcut waits for the wearer to look again.
const PATIENCE: f32 = 60.0;
/// How far below its middle the menu used to end, as a part of its width,
/// before the shortcuts made the picture taller.
const GROWN: f32 = 49.0 / 908.0;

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
    /// 0 is from before the picture grew.
    #[serde(default)]
    version: u32,
    /// 0 is left, 1 is right.
    hand: usize,
    /// Shown all the time, not only when looked at.
    always: bool,
    /// None does as Windows does.
    hours24: Option<bool>,
    /// No buzz or melody for new messages. They are still listed.
    muted: bool,
    /// A melody instead of the buzz, on controllers that can play one.
    melody: bool,
    /// Shows the song in VRChat's chatbox.
    share_song: bool,
    /// Shows how busy the PC is.
    stats: bool,
    /// Lists every app's notifications, not only Discord's.
    all_apps: bool,
    /// Hears about messages from the Discord app itself.
    direct: bool,
    /// Apps that differ from that.
    apps: BTreeMap<String, bool>,
    /// Apps that ever notified, to choose from.
    seen: BTreeSet<String>,
    shortcuts: Vec<Shortcut>,
    width: f32,
    /// Where it sits, seen from the controller.
    offset: Pose,
    /// Where the bar that drags it is.
    bar_edge: Edge,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            hand: 0,
            always: false,
            hours24: None,
            muted: false,
            melody: true,
            share_song: false,
            stats: true,
            all_apps: false,
            direct: false,
            apps: BTreeMap::new(),
            seen: BTreeSet::new(),
            shortcuts: Vec::new(),
            width: 0.24,
            offset: on_wrist(0),
            bar_edge: Edge::Top,
        }
    }
}

/// Like a watch: over the back of the wrist, behind the controller, upright
/// when the forearm is held across the body with the palm down.
fn on_wrist(hand: usize) -> Pose {
    let rot = Quat::from_mat3(&Mat3::from_cols(Vec3::NEG_Z, Vec3::NEG_Y, Vec3::NEG_X));
    let left = Pose { pos: Vec3::new(-0.07, 0.24 * GROWN, 0.13), rot };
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
    Settings(Tab),
    /// Changing a shortcut.
    Edit(usize),
}

pub struct Wrist {
    settings: Settings,
    place: Placement,
    inbox: SharedInbox,
    /// How it goes with the connection to Discord.
    direct: Direct,
    clock: fn() -> Clock,
    deck: SharedDeck,
    gauge: SharedGauge,
    caption: Caption,
    page: Page,
    scroll: f32,
    /// The page of the list of apps.
    apps_page: usize,
    /// Seconds since it was last visible.
    away: f32,
    heard: u64,
    buzz: f32,
    melody: Player,
    /// The controller it is worn on can play a melody.
    sings: bool,
    looking: f32,
    shown: bool,
    fade: f32,
    /// Seconds since a hand last pointed here.
    idle: f32,
    hover: [Option<Act>; 2],
    pressed: [Option<Act>; 2],
    /// Which hands point at the bar.
    at_bar: [bool; 2],
    bars: Bars,
    view: View,
    board: ui::Board,
}

impl Wrist {
    /// `saved` is what `save` returned last time.
    pub fn new(saved: &serde_json::Value, inbox: SharedInbox, clock: fn() -> Clock) -> Wrist {
        let mut s: Settings = Settings::deserialize(saved).unwrap_or_default();
        s.hand = s.hand.min(1);
        s.width = if s.width.is_finite() { s.width.clamp(MIN_WIDTH, MAX_WIDTH) } else { 0.24 };
        if s.version == 0 && saved.get("offset").is_some() {
            // Keeps the menu where it was on the arm.
            s.offset = s.offset.offset(Vec3::new(0.0, -s.width * GROWN, 0.0));
        }
        s.version = 1;
        s.shortcuts.retain(Shortcut::is_sane);
        s.shortcuts.truncate(MOST);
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
            stats: None,
            others: false,
            shortcuts: Vec::new(),
            editing: None,
            side: Side::Messages { rows: Vec::new(), above: false, below: false },
            status: Status::default(),
            song: None,
            share: s.share_song,
            unheard: false,
            unlearned: false,
            bar: None,
            theme: Default::default(),
            hover: [None; 2],
            pressed: [None; 2],
        };
        if let Ok(mut b) = inbox.lock() {
            b.choose(choice(&s));
            b.direct_wanted = Some(s.direct);
        }
        Wrist {
            place: Placement::new(None, anchor(&s)),
            settings: s,
            inbox,
            direct: Direct::Off,
            clock,
            deck: SharedDeck::default(),
            gauge: SharedGauge::default(),
            caption: Caption::default(),
            page: Page::Messages,
            scroll: 0.0,
            apps_page: 0,
            away: 0.0,
            heard: 0,
            buzz: 0.0,
            melody: Player::default(),
            sings: false,
            looking: 0.0,
            shown: false,
            fade: 0.0,
            idle: f32::MAX,
            hover: [None; 2],
            pressed: [None; 2],
            at_bar: [false; 2],
            bars: Bars::default(),
            view,
            board: ui::Board::default(),
        }
    }

    /// Adds media controls. The keyboard passes the caption on to VRChat.
    pub fn playing(mut self, deck: SharedDeck, caption: Caption) -> Wrist {
        self.deck = deck;
        self.caption = caption;
        self
    }

    /// Adds the PC's load.
    pub fn measured_by(mut self, gauge: SharedGauge) -> Wrist {
        self.gauge = gauge;
        self
    }

    /// Remembers new apps, so that they can be chosen before they notify again.
    fn meet_apps(&mut self, out: &mut Vec<Command>) {
        let Ok(inbox) = self.inbox.lock() else { return };
        let seen = &mut self.settings.seen;
        for a in &inbox.apps {
            if !seen.contains(a) && seen.len() < MOST_APPS {
                seen.insert(a.clone());
                out.push(Command::Save);
            }
        }
    }

    /// A connection that Discord refused is switched off again.
    fn watch_discord(&mut self, out: &mut Vec<Command>) {
        let Ok(mut inbox) = self.inbox.lock() else { return };
        self.direct = inbox.direct;
        if self.settings.direct && matches!(self.direct, Direct::Refused | Direct::Failed) {
            self.settings.direct = false;
            inbox.direct_wanted = Some(false);
            out.push(Command::Save);
        }
    }

    /// Every app to choose from, Discord first.
    fn apps(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.settings.seen.iter().map(String::as_str).collect();
        if !all.iter().any(|a| is_discord(a)) {
            all.push("Discord");
        }
        all.sort_by_key(|a| (!is_discord(a), a.to_lowercase()));
        all
    }

    /// The apps on this page of the list, and whether there are more.
    fn apps_shown(&self) -> (Vec<&str>, bool) {
        let all = self.apps();
        if all.len() <= APPS {
            return (all, false);
        }
        // The last place leads to the next page.
        let each = APPS - 1;
        let page = self.apps_page % all.len().div_ceil(each);
        (all.into_iter().skip(page * each).take(each).collect(), true)
    }

    /// Tells the thread that reads notifications what to look for.
    fn choose(&mut self) {
        if let Ok(mut b) = self.inbox.lock() {
            b.choose(choice(&self.settings));
            b.direct_wanted = Some(self.settings.direct);
        }
    }

    /// Moves the slider to the pointer, if the hand holds it.
    fn slide(&mut self, hand: usize, x: f32, world: &mut World) {
        let to = ui::slider_at(x);
        if self.pressed[hand] == Some(Act::Smooth) && to != world.status.smoothing {
            world.status.smoothing = to;
            world.out.extend([Command::Smooth(to), Command::Buzz { hand, strength: 0.15 }]);
        }
    }

    /// The slider was let go.
    fn keep_slider(&mut self, hand: usize, out: &mut Vec<Command>) {
        if self.pressed[hand] == Some(Act::Smooth) {
            out.push(Command::Save);
        }
    }

    fn settings_page(&self, tab: Tab) -> Panel {
        let s = &self.settings;
        match tab {
            Tab::Menu => Panel::Menu { hand: s.hand, always: s.always },
            Tab::Bars => Panel::Bars { bars: self.bars, edge: s.bar_edge },
            Tab::Alerts => {
                let (apps, more) = self.apps_shown();
                let choice = choice(s);
                Panel::Alerts { cue: self.cue(), sings: self.sings, all: s.all_apps, direct: (s.direct, self.direct), apps: apps.into_iter().map(|a| (a.into(), choice.wants(a))).collect(), more }
            }
            Tab::Shortcuts => Panel::Shortcuts,
        }
    }

    /// How a new message makes itself felt.
    fn cue(&self) -> Cue {
        match &self.settings {
            s if s.muted => Cue::Off,
            s if s.melody && self.sings => Cue::Melody,
            _ => Cue::Buzz,
        }
    }

    /// Does what a new message does.
    fn alert(&mut self) {
        match self.cue() {
            Cue::Melody => self.melody.start(),
            Cue::Buzz => self.buzz = BUZZ,
            Cue::Off => {}
        }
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
                let busy = self.place.carried() || self.pressed.iter().any(Option::is_some) || self.idle < LINGER || world.beside;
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
        let hidden = self.fade == 0.0 && !self.shown;
        self.away = if hidden { self.away + world.dt } else { 0.0 };
        // Next time it opens on the latest messages. Setting up a shortcut
        // means looking at Discord in between, so that stays a while.
        if hidden && (self.away > PATIENCE || !matches!(self.page, Page::Edit(_))) {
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
        self.view.theme = world.theme;
        self.bars = world.bars;
        self.view.bar = world.bars.wrist.then(|| (self.settings.bar_edge, self.place.carried() || self.at_bar.contains(&true)));
        let stats = self.gauge.read(self.settings.stats && (self.shown || self.fade > 0.0));
        self.view.stats = self.settings.stats.then_some(stats);
        self.view.others = self.settings.all_apps || self.settings.apps.iter().any(|(a, on)| *on && !is_discord(a));
        self.view.shortcuts.clone_from(&self.settings.shortcuts);
        self.view.editing = if let Page::Edit(n) = self.page { Some(n) } else { None };
        self.update_song();
        if let Page::Settings(tab) = self.page {
            self.view.side = Side::Settings(self.settings_page(tab));
        }
        let Ok(inbox) = self.inbox.lock() else { return };
        self.view.access = if inbox.direct == Direct::On { Access::Ready } else { inbox.access };
        self.view.unlearned = inbox.direct == Direct::On && inbox.unlearned;
        let now = SystemTime::now();
        let row = |m: &crate::messages::Message| {
            let age = age(m.at, now);
            let age = if is_discord(&m.app) || m.from.is_empty() { age } else { format!("{} \u{b7} {age}", m.app) };
            Row { from: if m.from.is_empty() { m.app.clone() } else { m.from.clone() }, text: m.text.clone(), age, reply: inbox.answers(m).is_some() }
        };
        if let Page::Message(id, at) = self.page {
            match inbox.messages.iter().find(|m| m.id == id && m.at == at) {
                Some(m) => {
                    self.view.side = Side::Message(row(m));
                    return;
                }
                None => self.page = Page::Messages,
            }
        }
        if matches!(self.page, Page::Settings(_) | Page::Edit(_)) {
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

    fn hush(&mut self) {
        self.melody.stop();
        self.buzz = 0.0;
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
            Act::Windows => return out.push(Command::ToggleDock),
            Act::Keyboard => return out.push(Command::ToggleKeyboard),
            Act::Paste => return out.push(Command::PasteToGame),
            Act::LockAll => return out.push(Command::ToggleLockAll),
            Act::HideAll => return out.push(Command::ToggleHideAll),
            Act::MenuBar => return out.push(Command::ToggleWristBar),
            Act::WindowBars => return out.push(Command::ToggleWindowBars),
            Act::Recenter => return out.push(Command::Recenter),
            // The slider moves while it is held.
            Act::Smooth => return,
            Act::AutoRecenter => return out.push(Command::ToggleAutoRecenter),
            Act::PlaceWindowBars(e) => return out.push(Command::PlaceWindowBars(e)),
            Act::Media(p) => return self.deck.press(p),
            Act::Close => return self.page = Page::Messages,
            Act::Settings => {
                self.page = if matches!(self.page, Page::Settings(_)) { Page::Messages } else { Page::Settings(Tab::Menu) };
                return;
            }
            Act::Open(i) => {
                let n = self.scroll.round() as usize + i;
                if let Some(m) = self.inbox.lock().ok().and_then(|b| b.messages.get(n).cloned()) {
                    self.page = Page::Message(m.id, m.at);
                }
                return;
            }
            Act::Reply => {
                let Page::Message(id, at) = self.page else { return };
                if let Ok(mut b) = self.inbox.lock() {
                    let to = b.messages.iter().find(|m| m.id == id && m.at == at).and_then(|m| b.answers(m));
                    if to.is_some() {
                        b.reply_to = to;
                        out.push(Command::OpenKeyboard);
                    }
                }
                return;
            }
            Act::Allow => {
                if let Ok(mut b) = self.inbox.lock() {
                    b.open_settings = true;
                }
                return;
            }
            Act::Turn(tab) => {
                self.apps_page = 0;
                return self.page = Page::Settings(tab);
            }
            Act::MoreApps => return self.apps_page += 1,
            Act::Fire(i) => {
                let press = self.settings.shortcuts.get(i).and_then(|s| Some(Command::Shortcut { key: s.number()?, mods: s.mods() }));
                return out.extend(press);
            }
            Act::Done => return self.page = Page::Settings(Tab::Shortcuts),
            Act::Edit(i) => {
                self.page = Page::Edit(i);
                let all = &mut self.settings.shortcuts;
                if i < all.len() {
                    return;
                }
                all.push(Shortcut::new(all));
            }
            Act::Kind(_) | Act::Mod(_) | Act::Pick(_) | Act::Remove => {
                let Page::Edit(n) = self.page else { return };
                let Some(s) = self.settings.shortcuts.get_mut(n) else { return };
                match a {
                    Act::Kind(by) => s.kind = s.kind.step(by),
                    Act::Mod(0) => s.ctrl = !s.ctrl,
                    Act::Mod(1) => s.shift = !s.shift,
                    Act::Mod(2) => s.alt = !s.alt,
                    Act::Mod(_) => s.win = !s.win,
                    Act::Pick(i) => s.key = KEYS[i].0.into(),
                    _ => {
                        self.settings.shortcuts.remove(n);
                        self.page = Page::Settings(Tab::Shortcuts);
                    }
                }
            }
            Act::PlaceBar(e) => self.settings.bar_edge = e,
            Act::Stats => self.settings.stats = !self.settings.stats,
            Act::AllApps => {
                self.settings.all_apps = !self.settings.all_apps;
                self.settings.apps.clear();
                self.choose();
            }
            Act::Direct => {
                self.settings.direct = !self.settings.direct;
                if let Ok(mut b) = self.inbox.lock() {
                    b.direct_ask = self.settings.direct;
                    b.direct = if self.settings.direct { Direct::Closed } else { Direct::Off };
                }
                self.choose();
            }
            Act::App(i) => {
                let Some(app) = self.apps_shown().0.get(i).map(|a| a.to_string()) else { return };
                let on = choice(&self.settings).wants(&app);
                self.settings.apps.insert(app, !on);
                self.choose();
            }
            Act::Clock => {
                let shown = self.settings.hours24.unwrap_or_else(|| (self.clock)().hours24);
                self.settings.hours24 = Some(!shown);
            }
            Act::Mute => {
                self.settings.muted = !self.settings.muted;
                self.hush();
            }
            Act::Cue(c) => {
                self.settings.muted = c == Cue::Off;
                // Off says nothing about which one to come back to.
                if c != Cue::Off {
                    self.settings.melody = c == Cue::Melody;
                }
                // Lets the wearer feel what they chose.
                self.hush();
                self.alert();
            }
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

fn choice(s: &Settings) -> Choice {
    Choice { all: s.all_apps, picked: s.apps.clone() }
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
        self.meet_apps(world.out);
        self.watch_discord(world.out);
        self.sings = world.device(HANDS[self.settings.hand]).is_some_and(|d| d.sings);
        let arrived = self.inbox.lock().map_or(self.heard, |b| b.arrived);
        if arrived != self.heard {
            self.heard = arrived;
            self.alert();
        }
        if self.buzz > 0.0 {
            self.buzz -= world.dt;
            world.out.push(Command::Buzz { hand: self.settings.hand, strength: 0.5 });
        }
        if let Some(note) = self.melody.tick(world.dt) {
            world.out.push(Command::Note { hand: self.settings.hand, note });
        }
        self.update_shown(world);
        self.update_view(world);
    }

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World) {
        let hand = hand.min(1);
        self.idle = 0.0;
        match event {
            Pointer::Hover(x, y) | Pointer::Down(x, y) => self.at_bar[hand] = ui::on_bar(self.settings.bar_edge, x, y),
            Pointer::Leave => self.at_bar[hand] = false,
            _ => {}
        }
        match event {
            Pointer::Hover(x, y) => self.hover[hand] = ui::hit(&self.view, x, y),
            Pointer::Down(x, y) => {
                self.hover[hand] = ui::hit(&self.view, x, y);
                self.pressed[hand] = self.hover[hand];
                self.slide(hand, x, world);
            }
            Pointer::Held(x, y) => {
                self.hover[hand] = ui::hit(&self.view, x, y);
                self.slide(hand, x, world);
            }
            Pointer::Up(x, y) => {
                self.keep_slider(hand, world.out);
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
                self.keep_slider(hand, world.out);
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
        self.board.draw(&self.view)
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
        Device { id: id.into(), label: label.into(), pose, battery, charging: false, sings: false }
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
                theme: Default::default(),
                glide: 0.16,
                hands_busy: false,
                beside: false,
                status: Status { smoothing: 0.4, ..Status::default() },
                bars: Bars::default(),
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
                Message { id, app: "Discord".into(), from: format!("p{id}"), text: "hello".into(), at, chat: 0 }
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
    fn a_controller_that_can_plays_a_melody_instead() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.devices[0].sings = true;
        r.mail(1..3);
        r.run(0.5);
        r.mail(3..5);
        r.run(1.5);
        let notes = |r: &mut Rig| {
            let out = std::mem::take(&mut r.out);
            assert!(!out.iter().any(|c| matches!(c, Command::Buzz { .. })));
            out.iter().filter(|c| matches!(c, Command::Note { hand: 0, .. })).count()
        };
        assert_eq!(notes(&mut r), 5, "once, however many came");
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Alerts));
        assert!(matches!(&r.wrist.view.side, Side::Settings(Panel::Alerts { cue: Cue::Melody, sings: true, .. })));
        r.press(Act::Cue(Cue::Off));
        assert!(r.wrist.view.muted, "the speaker button shows the same");
        r.mail(5..6);
        r.run(1.0);
        assert_eq!(notes(&mut r), 0);
        // Back on with the speaker, silently, as it was before.
        r.press(Act::Mute);
        r.run(1.0);
        assert_eq!((r.wrist.cue(), notes(&mut r)), (Cue::Melody, 0));
        r.press(Act::Cue(Cue::Melody));
        r.run(1.0);
        assert_eq!(notes(&mut r), 5, "choosing it plays it");
        r.press(Act::Cue(Cue::Buzz));
        r.run(1.0);
        assert!(r.out.iter().any(|c| matches!(c, Command::Buzz { hand: 0, .. })));
        let saved = r.wrist.save();
        assert_eq!((&saved["melody"], &saved["muted"]), (&false.into(), &false.into()));
        assert_eq!(Wrist::new(&saved, SharedInbox::default(), evening).settings, r.wrist.settings);
    }

    #[test]
    fn a_message_from_discord_itself_can_be_answered() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.mail(1..3);
        {
            let mut b = r.wrist.inbox.lock().unwrap();
            b.messages[0].chat = 5;
            b.connected(SystemTime::now());
        }
        r.run(0.5);
        r.press(Act::Open(1));
        assert!(matches!(&r.wrist.view.side, Side::Message(m) if !m.reply), "it came from Windows, which does not say where from");
        r.press(Act::Close);
        r.press(Act::Open(0));
        r.out.clear();
        r.press(Act::Reply);
        assert!(r.out.contains(&Command::OpenKeyboard));
        assert_eq!(r.wrist.inbox.lock().unwrap().reply_to.take(), Some(crate::messages::Chat { id: 5, name: "p2".into() }));
        r.wrist.inbox.lock().unwrap().direct = Direct::Closed;
        r.run(0.1);
        assert!(matches!(&r.wrist.view.side, Side::Message(m) if !m.reply));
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
            (Act::Windows, Command::ToggleDock),
            (Act::Keyboard, Command::ToggleKeyboard),
            (Act::Paste, Command::PasteToGame),
            (Act::LockAll, Command::ToggleLockAll),
            (Act::HideAll, Command::ToggleHideAll),
            (Act::Recenter, Command::Recenter),
        ] {
            r.press(a);
            assert_eq!(r.out.pop(), Some(c));
        }
        r.press(Act::Clock);
        assert_eq!((r.wrist.view.time.as_str(), r.wrist.view.half), ("9:47", "PM"));
        r.press(Act::Settings);
        r.press(Act::Hand(1));
        r.press(Act::AutoRecenter);
        assert_eq!(r.out.pop(), Some(Command::ToggleAutoRecenter));
        r.press(Act::Smooth);
        r.out.clear();
        for e in [Pointer::Down(1050.0, 527.0), Pointer::Held(1052.0, 527.0), Pointer::Held(5000.0, 0.0), Pointer::Leave] {
            r.with(|w, world| w.pointer(1, e, world));
        }
        assert!(matches!(r.out[..], [Command::Smooth(some), .., Command::Smooth(1.0), Command::Buzz { .. }, Command::Save] if some > 0.2 && some < 0.8), "{:?}", r.out);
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
        let low = (300.0, 868.0);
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
    fn other_apps_are_listed_once_chosen() {
        let mut r = Rig::new(serde_json::Value::Null);
        let steam = |id: u64| Message { id: id as u32, app: "Steam".into(), from: String::new(), text: "Ren is online".into(), at: SystemTime::now(), chat: 0 };
        let look = |r: &Rig, id: u64| {
            // As the thread that asks Windows does.
            let mut b = r.wrist.inbox.lock().unwrap();
            b.apps.insert("Steam".into());
            let new = if b.choice.wants("Steam") { vec![steam(id)] } else { vec![] };
            b.add(new);
        };
        look(&r, 1);
        r.run(0.5);
        assert!(matches!(&r.wrist.view.side, Side::Messages { rows, .. } if rows.is_empty()));
        assert!(r.out.contains(&Command::Save), "it remembers the app");
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Alerts));
        let apps = [("Discord".to_string(), true), ("Steam".to_string(), false)];
        assert_eq!(r.wrist.view.side, Side::Settings(Panel::Alerts { cue: Cue::Buzz, sings: false, all: false, direct: (false, Direct::Off), apps: apps.into(), more: false }));
        r.press(Act::App(1));
        r.press(Act::Settings);
        look(&r, 2);
        r.run(0.1);
        assert!(r.wrist.view.others);
        assert!(matches!(&r.wrist.view.side, Side::Messages { rows, .. } if rows[0].from == "Steam" && rows[0].age == "now"));
        let again = Wrist::new(&r.wrist.save(), SharedInbox::default(), evening);
        assert!(again.inbox.lock().unwrap().choice.wants("Steam"), "and after a restart");
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Alerts));
        r.press(Act::App(1));
        r.press(Act::App(0));
        r.press(Act::Settings);
        assert!(r.wrist.inbox.lock().unwrap().messages.is_empty());
        assert!(!r.wrist.inbox.lock().unwrap().choice.wants("Discord"));
    }

    #[test]
    fn discord_is_connected_by_a_switch() {
        let mut r = Rig::new(serde_json::Value::Null);
        let wants = |w: &Wrist| w.inbox.lock().map(|b| (b.direct_wanted == Some(true), b.direct_ask)).unwrap();
        assert_eq!(wants(&r.wrist), (false, false));
        r.run(0.5);
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Alerts));
        r.press(Act::Direct);
        assert_eq!(wants(&r.wrist), (true, true));
        let again = Wrist::new(&r.wrist.save(), SharedInbox::default(), evening);
        assert_eq!(wants(&again), (true, false), "after a restart it does not ask the person again");
        // Refused, it turns itself off and says why.
        r.wrist.inbox.lock().unwrap().direct = Direct::Refused;
        r.run(0.1);
        assert!(!wants(&r.wrist).0);
        assert!(matches!(&r.wrist.view.side, Side::Settings(Panel::Alerts { direct: (false, Direct::Refused), .. })));
        r.press(Act::Direct);
        r.run(0.1);
        assert_eq!(wants(&r.wrist), (true, true), "another try");
        // Messages show although Windows' own list is closed to the app.
        r.press(Act::Settings);
        r.wrist.inbox.lock().unwrap().access = crate::messages::Access::Denied;
        r.wrist.inbox.lock().unwrap().connected(SystemTime::now());
        r.run(0.1);
        assert_eq!(r.wrist.view.access, crate::messages::Access::Ready);
    }

    #[test]
    fn many_apps_take_more_than_one_page() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.wrist.inbox.lock().unwrap().apps = (0..8).map(|i| format!("App {i}")).collect();
        r.run(0.5);
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Alerts));
        let names = |r: &Rig| match &r.wrist.view.side {
            Side::Settings(Panel::Alerts { apps, .. }) => apps.iter().map(|a| a.0.clone()).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(names(&r), ["Discord", "App 0", "App 1"]);
        r.press(Act::MoreApps);
        assert_eq!(names(&r), ["App 2", "App 3", "App 4"]);
        r.press(Act::MoreApps);
        assert_eq!(names(&r), ["App 5", "App 6", "App 7"]);
        r.press(Act::MoreApps);
        assert_eq!(names(&r)[0], "Discord");
    }

    #[test]
    fn a_shortcut_is_made_pressed_and_removed() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.5);
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Shortcuts));
        r.press(Act::Edit(0));
        assert_eq!(r.wrist.view.editing, Some(0));
        r.press(Act::Fire(0));
        assert_eq!(r.out.pop(), Some(Command::Shortcut { key: 0x7c, mods: Default::default() }), "F13");
        r.press(Act::Mod(0));
        r.press(Act::Mod(1));
        r.press(Act::Pick(12));
        // Looking away to set up Discord does not lose the page.
        r.devices[0].pose = Some(hand(false));
        r.run(3.0);
        r.devices[0].pose = Some(hand(true));
        r.run(0.5);
        r.press(Act::Done);
        r.press(Act::Settings);
        r.out.clear();
        r.press(Act::Fire(0));
        let mods = crate::widget::Mods { ctrl: true, shift: true, ..Default::default() };
        assert_eq!(r.out, [Command::Shortcut { key: 0x4d, mods }]);
        let again = Wrist::new(&r.wrist.save(), SharedInbox::default(), evening);
        assert_eq!(again.settings.shortcuts[0].keys(), "Ctrl+Shift+M");
        r.press(Act::Settings);
        r.press(Act::Turn(Tab::Shortcuts));
        r.press(Act::Edit(0));
        r.press(Act::Remove);
        assert!(r.wrist.settings.shortcuts.is_empty() && r.wrist.view.editing.is_none());
    }

    #[test]
    fn the_load_is_measured_only_while_it_shows() {
        let mut r = Rig::new(serde_json::Value::Null);
        let gauge = SharedGauge::default();
        r.wrist = Wrist::new(&serde_json::Value::Null, SharedInbox::default(), evening).measured_by(gauge.clone());
        r.run(0.02);
        assert!(!gauge.wanted());
        r.run(0.5);
        assert!(gauge.wanted() && r.wrist.view.stats.is_some());
        r.press(Act::Settings);
        r.press(Act::Stats);
        r.run(0.1);
        assert!(!gauge.wanted() && r.wrist.view.stats.is_none());
        r.press(Act::Stats);
        r.devices[0].pose = Some(hand(false));
        r.run(1.0);
        assert!(!gauge.wanted());
    }

    #[test]
    fn a_menu_from_an_older_version_stays_where_it_was() {
        let old = on_wrist(0).offset(Vec3::new(0.0, 0.24 * GROWN, 0.0));
        let mut saved = serde_json::to_value(Settings { offset: old, ..Settings::default() }).unwrap();
        saved.as_object_mut().unwrap().remove("version");
        let w = Wrist::new(&saved, SharedInbox::default(), evening);
        assert!(w.settings.offset.near(on_wrist(0)));
        assert!(Wrist::new(&w.save(), SharedInbox::default(), evening).settings.offset.near(on_wrist(0)), "only once");
    }

    #[test]
    fn a_press_that_slides_off_does_nothing() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(0.5);
        let down = Pointer::Down(100.0, 650.0);
        r.with(|w, world| w.pointer(1, down, world));
        assert_eq!(r.wrist.pressed[1], Some(Act::Windows));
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
        r.devices[0].sings = true;
        let now = SystemTime::now();
        let said = |id: u32, minutes: u64, from: &str, text: &str| Message {
            id,
            app: "Discord".into(),
            from: from.into(),
            text: text.into(),
            at: now - Duration::from_secs(minutes * 60),
            chat: 1,
        };
        let shot = |r: &mut Rig, name: &str| {
            r.run(0.3);
            r.wrist.board = ui::Board::default();
            r.wrist.redraw().unwrap().save_png(format!("preview/wrist-{name}.png")).unwrap();
        };
        r.run(0.5);
        shot(&mut r, "quiet");
        {
            let mut b = r.wrist.inbox.lock().unwrap();
            b.connected(SystemTime::now());
            b.unlearned = true;
        }
        shot(&mut r, "unlearned");
        r.wrist.inbox.lock().unwrap().direct = Direct::Off;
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
        r.with(|w, world| w.pointer(1, Pointer::Hover(660.0, 40.0), world));
        shot(&mut r, "bar");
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
        r.wrist.inbox.lock().unwrap().connected(SystemTime::now());
        shot(&mut r, "message-reply");
        r.press(Act::Close);
        r.wrist.gauge.set(crate::stats::Stats { cpu: Some(23), gpu: Some(97), vram: Some(64), ram: Some(51) });
        r.press(Act::Settings);
        r.press(Act::Clock);
        for l in ["Chest", "Left elbow", "Right elbow", "Left knee", "Right knee", "Tracker LHR-1A2B3C4D"] {
            r.devices.push(device(l, l, Some(0.4), None));
        }
        shot(&mut r, "settings");
        r.with(|w, world| w.pointer(1, Pointer::Hover(1100.0, 530.0), world));
        r.press(Act::Turn(Tab::Bars));
        r.press(Act::PlaceBar(Edge::Left));
        shot(&mut r, "bars");
        r.wrist.inbox.lock().unwrap().apps = ["Steam", "Discord", "Telegram Desktop", "Outlook", "Xbox", "Calendar", "Snipping Tool"].map(String::from).into();
        r.run(0.1);
        r.press(Act::Turn(Tab::Alerts));
        shot(&mut r, "alerts");
        r.press(Act::Turn(Tab::Shortcuts));
        shot(&mut r, "shortcuts-none");
        for i in 0..5 {
            r.press(Act::Edit(i));
            if i == 4 {
                (0..4).for_each(|_| r.press(Act::Kind(1)));
                r.press(Act::Mod(0));
                r.press(Act::Mod(1));
                r.press(Act::Pick(10));
            }
            shot(&mut r, ["edit", "edit-1", "edit-2", "edit-3", "edit-4"][i]);
            r.press(Act::Done);
        }
        shot(&mut r, "shortcuts");
        r.wrist.deck.set_song(Some(Song { title: "Night Drive".into(), artist: "The Testers".into(), playing: true, can_skip: true, ..Default::default() }));
        r.press(Act::Settings);
        shot(&mut r, "everything");
        r.wrist.deck.set_song(None);
        r.wrist.page = Page::Messages;
        *r.wrist.inbox.lock().unwrap() = Default::default();
        r.wrist.inbox.lock().unwrap().access = crate::messages::Access::Denied;
        shot(&mut r, "denied");
    }
}
