//! The keyboard: types into Windows or into VRChat's chatbox, stands where it
//! is put, and can hold on to a hand or tracker.

use crate::chatbox::{Caption, Chatbox, LIMIT};
use crate::click::Click;
use crate::keys::{Cap, KeyDef, Line, Stroke, Typing};
use crate::layout::{Layout, MINE, STEP};
use crate::messages::{Chat, Clip, Post, SharedInbox};
use crate::picture::{Grab, Thumb};
use crate::osc::{Link, VRCHAT};
use crate::place::{Anchor, Leash, Placement};
use crate::space::Pose;
use crate::ui::Theme;
use crate::ui::keyboard::{hit, slide, Board, Mic, Mode, Page, Scene, Spot, SIZE};
use crate::voice::{Heard, Phase, SharedVoice, Wish};
use crate::widget::{Command, Edge, Key, Mods, Pointer, Widget, World};
use glam::{Quat, Vec3};
use std::sync::Arc;
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

const MIN_WIDTH: f32 = 0.25;
const MAX_WIDTH: f32 = 1.6;
const SLACK: (f32, f32) = (0.05, 0.5);
/// Vibration at the right end of its slider, where 1 is the usual strength.
const STRONGEST: f32 = 2.0;
/// The sliders move in steps of this much of their length.
const NOTCH: f32 = 0.05;
/// Further than this from its hand or tracker, attaching fetches the keyboard.
const ARMS_REACH: f32 = 0.6;
/// A keyboard nobody holds on to is fetched when it is this far away.
const LOST: f32 = 2.5;
/// Seconds after a key press in which someone is taken to be typing.
const TYPING: f32 = 1.5;
/// How much of the line is remembered when it is not for VRChat.
const ECHO: usize = 200;
/// The choices for how many seconds of silence send what was said.
const WAIT: (f32, f32) = (1.0, 6.0);
/// Seconds of silence that end a sentence for the PC, where it is typed then.
const WAIT_PC: f32 = 1.0;
/// Seconds after a message went out by itself in which more words still join
/// it, and how much of a message has to be free for that.
const JOIN: f32 = 4.0;
const JOIN_ROOM: usize = 40;
/// Seconds a problem with voice typing is shown.
const COMPLAIN: f32 = 12.0;
/// The most characters Discord takes in one message.
const LONGEST: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    open: bool,
    width: f32,
    place: Option<Pose>,
    anchor: Anchor,
    /// What it holds on to when asked to: "left", "right" or a tracker.
    device: String,
    device_label: String,
    leash: Leash,
    /// False in settings from before following included turning.
    turns: bool,
    /// Where VRChat listens.
    osc: String,
    /// The name of the layout in use.
    layout: String,
    /// The one someone made, row by row.
    mine: Option<Vec<String>>,
    /// What was said to VRChat goes out after a pause, without Enter.
    speech_sends: bool,
    /// Seconds of silence that takes.
    speech_wait: f32,
    /// Strength of the vibration, where 1 is the usual one and 0 is none.
    haptics: f32,
    /// Keys can be heard, this loud from 0 to 1.
    clicks: bool,
    click_volume: f32,
    /// Where the drag bar is. None goes by the general setting.
    bar_edge: Option<Edge>,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            open: false,
            width: 0.56,
            place: None,
            anchor: Anchor::Room,
            device: "left".into(),
            device_label: "Left hand".into(),
            leash: Leash { metres: 0.15, degrees: 25.0 },
            turns: false,
            osc: VRCHAT.into(),
            layout: Layout::names().next().unwrap_or_default().into(),
            mine: None,
            speech_sends: true,
            speech_wait: 2.5,
            haptics: 1.0,
            clicks: false,
            click_volume: 0.5,
            bar_edge: None,
        }
    }
}

impl Saved {
    fn mend(mut self) -> Saved {
        let or = Saved::default();
        let within = |v: f32, (lo, hi): (f32, f32), or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.width = within(self.width, (MIN_WIDTH, MAX_WIDTH), or.width);
        self.speech_wait = within(self.speech_wait, WAIT, or.speech_wait);
        self.haptics = within(self.haptics, (0.0, STRONGEST), or.haptics);
        self.click_volume = within(self.click_volume, (0.0, 1.0), or.click_volume);
        self.leash.metres = within(self.leash.metres, SLACK, or.leash.metres);
        self.leash.degrees = within(self.leash.degrees, (5.0, 90.0), or.leash.degrees);
        if !self.turns {
            self.leash.degrees = or.leash.degrees;
        }
        self.mine = self.mine.filter(|m| Layout::read(m).is_some());
        if self.layout().is_none() {
            self.layout = or.layout;
        }
        self.place = self.place.filter(|p| p.is_sane());
        if let Anchor::Locked { offset, .. } | Anchor::Follow { offset, .. } = &self.anchor {
            if !offset.is_sane() || offset.pos.length() > 3.0 {
                self.anchor = Anchor::Room;
            }
        }
        self
    }
}

impl Saved {
    fn layout(&self) -> Option<Layout> {
        if self.layout == MINE { Layout::read(self.mine.as_ref()?) } else { Layout::ready(&self.layout) }
    }
}

/// How to take hold of a device once it is seen.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// Stay exactly here.
    Here,
    /// Come to the device if it is out of arm's reach.
    Fetch,
}

pub struct Keyboard {
    saved: Saved,
    placement: Placement,
    /// The anchor as this keyboard last set it, to notice when a carry changed it.
    known: Anchor,
    grip: Option<Grip>,
    /// Not looked at yet whether the saved place is still any good.
    unchecked: bool,
    /// Comes to the person when shown again, as "Recenter when shown again"
    /// says. Otherwise it stays wherever it was left, however far away.
    comes: bool,
    layout: Layout,
    /// What stands where the keys are.
    page: Page,
    /// The keys shown: the layout's, or those to choose from.
    keys: Vec<KeyDef>,
    /// The key being changed, and which page of choices is open.
    changing: (usize, usize),
    typing: Typing,
    line: Line,
    /// Hands that point at the keyboard.
    over: [bool; 2],
    /// Seconds since the last key press.
    typed: f32,
    hover: [Option<Spot>; 2],
    pressed: [Option<Spot>; 2],
    chat: bool,
    /// Writes a reply in this Discord chat. Never together with `chat`.
    reply: Option<Chat>,
    /// It typed for VRChat before that.
    was_chat: bool,
    /// What became of the last reply, and whether it is still on its way.
    outcome: Option<(&'static str, bool)>,
    sending: bool,
    /// The picture that goes along with the reply.
    picture: Option<Arc<Thumb>>,
    /// The clipboard is being looked at.
    fetching: bool,
    inbox: SharedInbox,
    chatbox: Chatbox,
    caption: Caption,
    link: Link,
    voice: SharedVoice,
    phase: Phase,
    /// The question whether to download the speech model is on show.
    asked: bool,
    /// Characters before the caret that are the unfinished phrase.
    spoken: usize,
    /// Words at the start of that phrase which already went out.
    gone: usize,
    /// The line holds something said that goes out at the next pause.
    ready: bool,
    /// The line before the last phrase, and that phrase's `gone`.
    before: (Vec<char>, usize),
    /// The message that went out by itself just now. More words join it.
    sent: Option<String>,
    /// A message that is being gone on with, as friends have it.
    reopened: Option<String>,
    /// Seconds a problem with voice typing has been on show.
    complained: f32,
    /// Seconds until VRChat is looked for again.
    knock: f32,
    theme: Theme,
    /// Where the bar that drags it is, if there is one.
    bar: Option<Edge>,
    hint: String,
    warn: bool,
    board: Board,
}

/// Below eye level at a comfortable distance, tilted towards the face.
fn in_front(head: Pose) -> Pose {
    let ahead = Pose::in_front_of(head, 0.6);
    Pose { pos: ahead.pos - Vec3::Y * 0.46, rot: tilted(ahead.rot) }
}

fn tilted(level: Quat) -> Quat {
    (level * Quat::from_rotation_x(-0.55)).normalize()
}

/// Just above and beyond a hand or tracker.
fn next_to(device: Pose, head: Pose) -> Pose {
    let level = Pose::in_front_of(head, 1.0).rot;
    Pose { pos: device.pos + level * Vec3::new(0.0, 0.14, -0.14), rot: tilted(level) }
}

impl Keyboard {
    /// `saved` is what `save` returned last time. Anything missing or damaged
    /// becomes the default.
    pub fn new(saved: &serde_json::Value) -> Keyboard {
        let mut saved = serde_json::from_value::<Saved>(saved.clone()).unwrap_or_default().mend();
        // An old offset did not count the hand's turn: take hold afresh.
        let stale = !std::mem::replace(&mut saved.turns, true) && matches!(saved.anchor, Anchor::Follow { .. });
        let mut placement = Placement::new(saved.place, saved.anchor.clone());
        placement.leash = saved.leash;
        let layout = saved.layout().unwrap_or_default();
        let keys = layout.keys();
        let mut k = Keyboard {
            known: saved.anchor.clone(),
            grip: stale.then_some(Grip::Fetch),
            unchecked: true,
            comes: false,
            placement,
            board: Board::new(&keys, &Theme::default()),
            layout,
            page: Page::Keys,
            keys,
            changing: (0, 0),
            typing: Typing::default(),
            line: Line::default(),
            over: [false; 2],
            typed: TYPING,
            hover: [None; 2],
            pressed: [None; 2],
            chat: false,
            reply: None,
            was_chat: false,
            outcome: None,
            sending: false,
            picture: None,
            fetching: false,
            inbox: SharedInbox::default(),
            chatbox: Chatbox::default(),
            caption: Caption::default(),
            link: Link::new(&saved.osc),
            voice: SharedVoice::default(),
            phase: Phase::default(),
            asked: false,
            spoken: 0,
            gone: 0,
            ready: false,
            before: (Vec::new(), 0),
            sent: None,
            reopened: None,
            complained: 0.0,
            knock: 0.0,
            theme: Theme::default(),
            bar: Some(Edge::Bottom),
            hint: String::new(),
            warn: false,
            saved,
        };
        k.warm_up();
        k
    }

    /// Paints the letters in the other case, so that shift is quick later.
    fn warm_up(&mut self) {
        let caps = self.typing.caps;
        self.typing.caps = !caps;
        self.paint();
        self.typing.caps = caps;
    }

    fn paint(&mut self) -> Option<Pixmap> {
        self.board.draw(&Scene {
            theme: self.theme,
            bar: self.bar,
            keys: &self.keys,
            typing: &self.typing,
            line: &self.line,
            limit: self.limit(),
            vrchat: self.chat,
            reply: self.reply.is_some(),
            picture: self.picture.as_ref(),
            mode: self.mode(),
            page: self.page,
            mic: Mic { on: self.listens(), speech: self.phase == Phase::Listening { speech: true } },
            device: &self.saved.device_label,
            slack: self.saved.leash.metres,
            hint: &self.hint,
            warn: self.warn,
            hover: self.hover,
            pressed: self.pressed,
        })
    }

    /// How much fits, where the line is kept until Enter.
    fn limit(&self) -> Option<usize> {
        if self.reply.is_some() { Some(LONGEST) } else { self.chat.then_some(LIMIT) }
    }

    fn mode(&self) -> Mode {
        match self.placement.anchor {
            Anchor::Room => Mode::Free,
            Anchor::Locked { .. } => Mode::Locked,
            Anchor::Follow { .. } => Mode::Follow,
        }
    }

    fn set_mode(&mut self, mode: Mode, world: &mut World) {
        let device = self.saved.device.clone();
        // The offset is worked out when the device is seen, maybe at once.
        let offset = Pose::IDENTITY;
        self.grip = (mode != Mode::Free).then_some(Grip::Fetch);
        let anchor = match mode {
            Mode::Free => Anchor::Room,
            Mode::Locked => Anchor::Locked { device, offset },
            Mode::Follow => Anchor::Follow { device, offset },
        };
        self.placement.attach(anchor, |_| None);
        self.known = self.placement.anchor.clone();
        self.settle(world);
        world.out.push(Command::Save);
    }

    fn next_device(&mut self, world: &mut World) {
        let ready: Vec<_> = world.devices.iter().filter(|d| d.pose.is_some()).collect();
        let at = ready.iter().position(|d| d.id == self.saved.device);
        let Some(next) = ready.get(at.map_or(0, |i| (i + 1) % ready.len())) else { return };
        self.saved.device = next.id.clone();
        self.saved.device_label = next.label.clone();
        let mode = self.mode();
        self.set_mode(mode, world);
    }

    fn held_pose(&self, world: &World) -> Option<Pose> {
        world.find()(self.placement.anchor.device()?)
    }

    /// Takes hold of the device if that is still to be done.
    fn settle(&mut self, world: &World) {
        let (Some(grip), Some(device)) = (self.grip, self.held_pose(world)) else { return };
        let far = self.placement.rest().is_none_or(|p| p.pos.distance(device.pos) > ARMS_REACH);
        if far && grip == Grip::Fetch {
            // Glides over rather than jumping.
            self.placement.carry_to(next_to(device, world.head));
        }
        self.placement.drop_it(|_| Some(device));
        self.known = self.placement.anchor.clone();
        self.grip = None;
    }

    fn move_along(&mut self, world: &mut World) {
        if self.saved.open && std::mem::take(&mut self.unchecked) && self.mode() == Mode::Free {
            if self.placement.pose().is_none_or(|p| self.comes && p.pos.distance(world.head.pos) > LOST) {
                self.placement.put(in_front(world.head));
            }
        }
        if self.placement.anchor != self.known && self.grip.is_none() {
            // It was carried and let go: hold on from the new place.
            self.grip = Some(Grip::Here);
        }
        self.settle(world);
        let mut device = self.held_pose(world);
        if self.saved.open && self.mode() != Mode::Free && device.is_none() {
            // Its hand or tracker is off. Wait, but always within sight.
            if self.placement.pose().is_none_or(|p| p.pos.distance(world.head.pos) > LOST) {
                self.placement.put(in_front(world.head));
            }
        }
        if self.grip.is_some() || self.mode() == Mode::Follow && self.typing.busy() {
            // Keys do not slide away while they are pressed.
            device = None;
        }
        self.typed += world.dt;
        let holder = match self.placement.anchor.device() {
            Some("left") => Some(0),
            Some("right") => Some(1),
            _ => None,
        };
        self.placement.aimed_at = holder.is_some_and(|h: usize| self.over[h]) || self.typed < TYPING;
        self.placement.update(world.dt, world.glide, |_| device);

        // Attached, only the offset matters. In the room, save once it rests.
        let rest = self.placement.rest();
        let moved = self.mode() == Mode::Free && rest == self.placement.pose() && rest != self.saved.place;
        if self.grip.is_none() && self.saved.anchor != self.placement.anchor || moved {
            self.saved.anchor = self.placement.anchor.clone();
            self.saved.place = rest;
            world.out.push(Command::Save);
        }
    }

    fn press(&mut self, hand: usize, spot: Spot, world: &mut World) {
        // The sliders and the switch let the new setting be felt or heard.
        if !matches!(spot, Spot::Haptics | Spot::Volume) {
            self.buzz(hand, 0.4, world.out);
            if spot != Spot::Clicks {
                self.click(spot, world.out);
            }
        }
        match spot {
            Spot::Key(i) if self.page != Page::Keys => self.pick(hand, i, world.out),
            Spot::Key(i) => {
                self.typed = 0.0;
                if let Some(s) = self.typing.press(hand, &self.keys[i]) {
                    if !self.stroke(s, world.out) {
                        self.buzz(hand, 0.9, world.out);
                    }
                }
            }
            Spot::VrChat => self.set_chat(!self.chat),
            Spot::Mode(m) if m != self.mode() => self.set_mode(m, world),
            Spot::Hide => {
                self.close();
                world.out.push(Command::Save);
            }
            Spot::Paste if self.reply.is_some() => {
                if !self.sending {
                    if self.picture.is_some() { self.drop_picture() } else { self.look_at_clipboard() }
                }
            }
            Spot::Paste => world.out.push(Command::PasteToGame),
            Spot::Device => self.next_device(world),
            Spot::Tighter | Spot::Looser => {
                let by = if spot == Spot::Looser { 0.05 } else { -0.05 };
                self.saved.leash.metres = (self.saved.leash.metres + by).clamp(SLACK.0, SLACK.1);
                self.placement.leash = self.saved.leash;
                world.out.push(Command::Save);
            }
            Spot::Mic => self.press_mic(),
            Spot::Setup => match self.page {
                Page::Edit { .. } | Page::Choose | Page::Settings { .. } => self.show(Page::Keys),
                Page::Keys => self.show(self.settings_page()),
            },
            Spot::Layout(_) | Spot::ChangeKeys | Spot::Change | Spot::Swap | Spot::Narrower | Spot::Wider | Spot::Split | Spot::Remove | Spot::More | Spot::Back => {
                if !self.rearrange(spot, world.out) {
                    self.buzz(hand, 0.9, world.out);
                }
            }
            Spot::Sends => {
                self.saved.speech_sends = !self.saved.speech_sends;
                self.page = self.settings_page();
                world.out.push(Command::Save);
            }
            Spot::Sooner | Spot::Later => {
                let by = if spot == Spot::Later { 0.5 } else { -0.5 };
                self.saved.speech_wait = (self.saved.speech_wait + by).clamp(WAIT.0, WAIT.1);
                self.page = self.settings_page();
                world.out.push(Command::Save);
            }
            Spot::PlaceBar(e) => {
                self.saved.bar_edge = e;
                self.page = self.settings_page();
                world.out.push(Command::Save);
            }
            Spot::DeleteModel => {
                self.keep_spoken(world.out);
                self.voice.want(Wish::Remove);
            }
            Spot::Clicks => {
                self.saved.clicks = !self.saved.clicks;
                self.page = self.settings_page();
                self.click(spot, world.out);
                world.out.push(Command::Save);
            }
            // These follow the pointer.
            Spot::Haptics | Spot::Volume => {}
            Spot::Mode(_) | Spot::Handle => {}
        }
    }

    /// As strong as asked, or as much stronger or weaker as someone set.
    fn buzz(&self, hand: usize, strength: f32, out: &mut Vec<Command>) {
        let strength = (strength * self.saved.haptics).min(1.0);
        if strength > 0.0 {
            out.push(Command::Buzz { hand, strength });
        }
    }

    fn click(&self, spot: Spot, out: &mut Vec<Command>) {
        if self.saved.clicks {
            let deep = matches!(spot, Spot::Key(i) if self.keys.get(i).is_some_and(|k| !matches!(k.cap, Cap::Char(..)) || k.w > 2.0));
            out.push(Command::Click(Click::Now { volume: self.saved.click_volume, deep }));
        }
    }

    /// Moves a slider to the pointer, and lets each step be felt or heard.
    fn drag(&mut self, hand: usize, spot: Spot, x: f32, fresh: bool, out: &mut Vec<Command>) {
        let Some(at) = slide(spot, x) else { return };
        let at = (at / NOTCH).round() * NOTCH;
        let (value, most) = match spot {
            Spot::Haptics => (&mut self.saved.haptics, STRONGEST),
            _ => (&mut self.saved.click_volume, 1.0),
        };
        if std::mem::replace(value, at * most) == at * most && !fresh {
            return;
        }
        self.page = self.settings_page();
        if spot == Spot::Haptics { self.buzz(hand, 0.4, out) } else { self.click(spot, out) }
    }

    /// The trigger was released, or the hand is gone.
    fn let_go(&mut self, hand: usize, out: &mut Vec<Command>) {
        self.typing.release(hand);
        if matches!(self.pressed[hand].take(), Some(Spot::Haptics | Spot::Volume)) {
            out.push(Command::Save);
        }
    }

    fn settings_page(&self) -> Page {
        let model = matches!(self.phase, Phase::Off | Phase::Starting | Phase::Listening { .. });
        let layout = Layout::names().position(|n| n == self.saved.layout).unwrap_or(Layout::names().count());
        Page::Settings { layout, mine: self.saved.mine.is_some(), sends: self.saved.speech_sends, wait: self.saved.speech_wait, model, haptics: self.saved.haptics, clicks: self.saved.clicks.then_some(self.saved.click_volume), edge: self.saved.bar_edge, bars: self.bar.is_some() }
    }

    /// Turns to another page, or shows the keys of this one afresh.
    fn show(&mut self, page: Page) {
        let keys = match page {
            Page::Keys | Page::Edit { .. } => self.layout.keys(),
            Page::Settings { .. } => Vec::new(),
            Page::Choose => Layout::choices(self.changing.1).keys(),
        };
        if keys != self.keys {
            self.board = Board::new(&keys, &self.theme);
            self.keys = keys;
        }
        self.typing.clear();
        self.page = page;
    }

    /// A key was pressed on a page where keys do not type.
    fn pick(&mut self, hand: usize, key: usize, out: &mut Vec<Command>) {
        match self.page {
            Page::Edit { picked: Some(from), swapping: true } => {
                self.layout.swap(from, key);
                self.changed(key, out);
            }
            Page::Edit { .. } => self.page = Page::Edit { picked: Some(key), swapping: false },
            Page::Choose => {
                let (which, page) = self.changing;
                if let Some(name) = Layout::choices(page).name(key) {
                    self.layout.change(which, name);
                }
                self.changed(which, out);
            }
            _ => self.buzz(hand, 0.9, out),
        }
    }

    /// Keeps a change to the layout and picks this key.
    fn changed(&mut self, key: usize, out: &mut Vec<Command>) {
        self.saved.layout = MINE.into();
        self.saved.mine = Some(self.layout.lines());
        self.show(Page::Edit { picked: Some(key), swapping: false });
        out.push(Command::Save);
    }

    /// Choosing and changing layouts. False if that is not possible.
    fn rearrange(&mut self, spot: Spot, out: &mut Vec<Command>) -> bool {
        let picked = if let Page::Edit { picked, .. } = self.page { picked } else { None };
        let done = match (spot, picked) {
            (Spot::Layout(i), _) => {
                self.saved.layout = Layout::names().nth(i).unwrap_or(MINE).into();
                self.layout = self.saved.layout().unwrap_or_default();
                self.page = self.settings_page();
                out.push(Command::Save);
                return true;
            }
            (Spot::ChangeKeys, _) => {
                self.show(Page::Edit { picked: None, swapping: false });
                return true;
            }
            (Spot::More, _) => {
                self.changing.1 += 1;
                self.show(Page::Choose);
                return true;
            }
            (Spot::Back, _) => {
                self.show(Page::Edit { picked: Some(self.changing.0), swapping: false });
                return true;
            }
            (Spot::Change, Some(key)) => {
                self.changing = (key, 0);
                self.show(Page::Choose);
                return true;
            }
            (Spot::Swap, Some(_)) => {
                let swapping = matches!(self.page, Page::Edit { swapping: true, .. });
                self.page = Page::Edit { picked, swapping: !swapping };
                return true;
            }
            (Spot::Narrower, Some(key)) => self.layout.widen(key, -STEP),
            (Spot::Wider, Some(key)) => self.layout.widen(key, STEP),
            (Spot::Split, Some(key)) => self.layout.split(key),
            (Spot::Remove, Some(key)) => {
                let gone = self.layout.remove(key);
                if gone {
                    self.changed(key.saturating_sub(1), out);
                    self.page = Page::Edit { picked: None, swapping: false };
                    return true;
                }
                false
            }
            _ => false,
        };
        if let (true, Some(key)) = (done, picked) {
            self.changed(key, out);
        }
        done
    }

    fn listens(&self) -> bool {
        self.voice.wish() == Wish::Listen
    }

    fn press_mic(&mut self) {
        self.complained = 0.0;
        if self.listens() {
            // What was said so far is kept by the next tick.
            self.voice.want(Wish::Rest);
        } else if self.phase == Phase::Missing && !self.asked {
            self.asked = true;
        } else if self.phase != Phase::Nowhere {
            self.asked = false;
            (self.gone, self.sent) = (0, None);
            self.voice.want(Wish::Listen);
        }
    }

    /// Types what was heard since the last frame.
    fn listen(&mut self, dt: f32, out: &mut Vec<Command>) {
        let phase = self.voice.phase();
        if phase != self.phase {
            self.phase = phase;
            self.complained = 0.0;
            if matches!(self.page, Page::Settings { .. }) {
                self.page = self.settings_page();
            }
        }
        self.complained += dt;
        for heard in self.voice.take() {
            self.hear(heard, out);
        }
        if self.listens() {
            let room = self.sent.as_ref().is_some_and(|s| s.chars().count() + JOIN_ROOM <= LIMIT);
            let wait = if self.chat || self.reply.is_some() { self.saved.speech_wait } else { WAIT_PC };
            self.voice.be(wait, if room { JOIN } else { 0.0 });
        } else {
            self.keep_spoken(out);
            self.send_spoken();
        }
    }

    fn hear(&mut self, heard: Heard, out: &mut Vec<Command>) {
        let (words, done) = match heard {
            Heard::Sofar(w) => (w, false),
            Heard::Phrase(w) => (w, true),
            Heard::Pause => return self.send_spoken(),
            Heard::Again => {
                if let Some(sent) = self.sent.take().filter(|_| self.line.chars.is_empty()) {
                    // The message was not over. Take it up where it was.
                    let (chars, gone) = std::mem::take(&mut self.before);
                    self.line = Line { caret: chars.len(), chars };
                    self.gone = gone;
                    self.ready = true;
                    self.reopened = self.chatbox.take_back(&sent).then_some(sent);
                }
                return;
            }
        };
        if self.sending {
            return;
        }
        // The new words replace the ones from the last time.
        let from = self.line.caret - self.spoken.min(self.line.caret);
        self.line.chars.drain(from..self.line.caret);
        self.line.caret = from;
        self.spoken = 0;
        let mut words: Vec<char> = words.split(' ').skip(self.gone).collect::<Vec<_>>().join(" ").chars().collect();
        if self.chat {
            self.make_room(&mut words);
        }
        if done {
            self.before = (self.line.chars.clone(), std::mem::take(&mut self.gone));
        }
        if !words.is_empty() {
            let before = self.line.caret.checked_sub(1).map(|i| self.line.chars[i]);
            if before.is_some_and(|c| c != ' ') {
                words.insert(0, ' ');
            }
            self.spoken = words.len();
            words.into_iter().for_each(|c| self.line.insert(c));
        }
        if self.chat {
            self.chatbox.edit(self.line.text());
        }
        if done {
            self.keep_spoken(out);
        }
    }

    /// Sends the start of what is there while it is too long for one message
    /// together with these words, up to the end of a sentence if there is one.
    fn make_room(&mut self, words: &mut Vec<char>) {
        loop {
            let mut all = self.line.chars.clone();
            if !all.is_empty() && !words.is_empty() {
                all.push(' ');
            }
            let own = all.len();
            all.extend(words.iter());
            if all.len() <= LIMIT {
                return;
            }
            if self.link.heard() == Some(false) || self.line.caret < self.line.chars.len() {
                // Nobody gets it, or someone is editing: what is there stays.
                return words.truncate(LIMIT.saturating_sub(own));
            }
            let ends = |marks: &[char]| (LIMIT / 4..=LIMIT).rev().find(|i| all[*i] == ' ' && marks.contains(&all[i - 1]));
            let space = || (1..=LIMIT).rev().find(|i| all[*i] == ' ');
            let cut = ends(&['.', '?', '!']).or_else(|| ends(&[',', ';', ':'])).or_else(space).unwrap_or(LIMIT);
            self.chatbox.finish(all[..cut].iter().collect());
            let after = |from: &[char]| from.iter().copied().skip_while(|c| *c == ' ').collect::<Vec<char>>();
            if cut < own {
                self.line.chars = after(&self.line.chars[cut.min(self.line.chars.len())..]);
            } else {
                self.line.chars.clear();
                self.gone += words[..cut - own].split(|c| *c == ' ').count();
                *words = after(&words[cut - own..]);
            }
            self.line.caret = self.line.chars.len();
        }
    }

    /// Whoever spoke is done: that sends the message, if they want it so.
    fn send_spoken(&mut self) {
        if !std::mem::take(&mut self.ready) || !self.chat || !self.saved.speech_sends {
            return;
        }
        let text = self.line.text();
        if self.reopened.take().is_some_and(|t| t == text) {
            // It was only a noise. Nobody needs to get the same again.
            self.line.clear();
            self.chatbox.stop();
            self.sent = Some(text);
        } else if self.finish_line() {
            self.sent = Some(text);
        }
    }

    /// The words of the phrase on show are final now.
    fn keep_spoken(&mut self, out: &mut Vec<Command>) {
        let n = std::mem::take(&mut self.spoken);
        if n == 0 {
            return;
        }
        if self.reply.is_some() {
            // Only Enter sends to a person.
            self.line.chars.truncate(LONGEST);
            self.line.caret = self.line.caret.min(LONGEST);
        } else if self.chat {
            self.ready = true;
        } else {
            let said = &self.line.chars[self.line.caret - n..self.line.caret];
            out.extend(said.iter().map(|c| Command::Char { c: *c, mods: Mods::default() }));
            self.line.trim_front(ECHO);
        }
    }

    /// Sends the line to VRChat. False if nobody is there to get it, which
    /// keeps the text.
    fn finish_line(&mut self) -> bool {
        if self.link.heard() == Some(false) {
            return false;
        }
        if !self.line.text().trim().is_empty() {
            self.chatbox.finish(self.line.text());
        }
        self.line.clear();
        true
    }

    /// Also shows this in VRChat's chatbox while nobody types, open or not.
    pub fn captioned(mut self, caption: Caption) -> Keyboard {
        self.caption = caption;
        self
    }

    /// Types what this hears.
    pub fn hearing(mut self, voice: SharedVoice) -> Keyboard {
        // Never listens unasked, also not after the app had to start over.
        voice.want(Wish::Rest);
        self.phase = voice.phase();
        self.voice = voice;
        self
    }

    /// Writes the replies that the wrist menu asks for in here.
    pub fn replying(mut self, inbox: SharedInbox) -> Keyboard {
        self.inbox = inbox;
        self
    }

    /// Starts a reply if one is asked for, and follows one on its way.
    fn answer(&mut self, world: &World) {
        let Ok(mut b) = self.inbox.lock() else { return };
        let (wanted, post) = (b.reply_to.take(), if self.sending { b.posted() } else { Post::None });
        let clip = if self.fetching { b.clipped() } else { Clip::None };
        drop(b);
        if self.sending {
            self.sending = matches!(post, Post::Waiting { .. } | Post::Sending);
            self.outcome = match post {
                Post::Sent(words) => {
                    self.line.clear();
                    self.drop_picture();
                    Some((words, false))
                }
                Post::Half(words) => {
                    self.line.clear();
                    Some((words, true))
                }
                Post::Unsent(words) => Some((words, true)),
                _ => None,
            };
        }
        self.fetching &= clip == Clip::None;
        match clip {
            Clip::Here(Grab::Picture(p)) => self.picture = Some(p),
            Clip::Here(Grab::Text(t)) => {
                // A message may have several lines, but this has one.
                let room = LONGEST.saturating_sub(self.line.chars.len());
                let words = t.split_whitespace().collect::<Vec<_>>().join(" ");
                words.chars().take(room).for_each(|c| self.line.insert(c));
            }
            Clip::Lost(why) => self.outcome = Some((why, true)),
            _ => {}
        }
        let Some(chat) = wanted.filter(|_| !self.sending) else { return };
        self.show(Page::Keys);
        if self.reply.as_ref().is_none_or(|r| r.id != chat.id) {
            let was = self.chat || self.reply.is_some() && self.was_chat;
            self.set_chat(false);
            self.was_chat = was;
        }
        self.reply = Some(chat);
        self.outcome = None;
        if self.saved.open && self.comes && self.mode() == Mode::Free && !self.is_near(world.head) {
            self.placement.put(in_front(world.head));
        }
    }

    /// Hands the reply over. False if there is nothing to send.
    fn send_reply(&mut self) -> bool {
        let text = self.line.text().trim().to_string();
        let picture = self.picture.is_some();
        let Some(chat) = self.reply.as_ref().filter(|_| !self.fetching && (picture || !text.is_empty())) else { return false };
        let Ok(mut b) = self.inbox.lock() else { return false };
        b.send(chat.id, text, picture);
        self.sending = true;
        self.outcome = None;
        true
    }

    /// Adds what is on the clipboard to the reply, a picture or text.
    fn look_at_clipboard(&mut self) {
        if let Ok(mut b) = self.inbox.lock() {
            b.want_clip();
            self.fetching = true;
            self.outcome = None;
        }
    }

    fn drop_picture(&mut self) {
        self.outcome = None;
        if self.picture.take().is_some() || std::mem::take(&mut self.fetching) {
            if let Ok(mut b) = self.inbox.lock() {
                b.clip = Clip::Drop;
            }
        }
    }

    /// Goes back to what the keyboard did before the reply.
    fn end_reply(&mut self) {
        if self.reply.is_some() {
            self.set_chat(self.was_chat);
        }
    }

    fn is_near(&self, head: Pose) -> bool {
        self.placement.pose().is_some_and(|p| {
            let to = p.pos - head.pos;
            to.length() < 1.2 && to.normalize_or_zero().dot(head.rot * Vec3::NEG_Z) > 0.3
        })
    }

    fn set_chat(&mut self, on: bool) {
        if std::mem::take(&mut self.sending) {
            if let Ok(mut b) = self.inbox.lock() {
                b.call_back();
            }
        }
        self.drop_picture();
        self.fetching = false;
        self.reply = None;
        self.voice.start_over();
        (self.spoken, self.gone, self.ready, self.sent, self.reopened) = (0, 0, false, None, None);
        self.chat = on;
        self.line.clear();
        self.chatbox.stop();
        self.knock = 0.0;
    }

    /// Carries out one key. False if there was no room for it.
    fn stroke(&mut self, s: Stroke, out: &mut Vec<Command>) -> bool {
        if self.spoken > 0 {
            self.keep_spoken(out);
            self.voice.start_over();
            self.gone = 0;
        }
        // Whoever types also decides when to send.
        (self.ready, self.sent, self.reopened) = (false, None, None);
        let mods = s.mods();
        let words = mods.ctrl && !mods.alt && !mods.win;
        let shortcut = mods.ctrl || mods.alt || mods.win;
        if self.reply.is_some() {
            if self.sending {
                return false;
            }
            match s {
                Stroke::Char { c: 'v' | 'V', .. } if words => {
                    self.look_at_clipboard();
                    return true;
                }
                Stroke::Char { c, .. } if !shortcut => {
                    if self.line.chars.len() >= LONGEST {
                        return false;
                    }
                    self.line.insert(c);
                    self.outcome = None;
                    return true;
                }
                Stroke::Key { key, .. } if !shortcut || words => {
                    if self.line.edit(key, words) {
                        self.outcome = None;
                        return true;
                    }
                    match key {
                        Key::Enter => return self.send_reply(),
                        Key::Escape if self.line.chars.is_empty() && self.picture.is_none() => {
                            self.end_reply();
                            return true;
                        }
                        Key::Escape => {
                            self.line.clear();
                            self.drop_picture();
                            return true;
                        }
                        Key::Tab | Key::Up | Key::Down => return true,
                        _ => {}
                    }
                }
                _ => {}
            }
        } else if self.chat {
            match s {
                Stroke::Char { c, .. } if !shortcut => {
                    if self.line.chars.len() >= LIMIT {
                        return false;
                    }
                    self.line.insert(c);
                    self.chatbox.edit(self.line.text());
                    return true;
                }
                Stroke::Key { key, .. } if !shortcut || words => {
                    let before = self.line.chars.len();
                    if self.line.edit(key, words) {
                        if self.line.chars.len() != before {
                            self.chatbox.edit(self.line.text());
                        }
                        return true;
                    }
                    match key {
                        Key::Enter => {
                            return self.finish_line();
                        }
                        Key::Escape => {
                            if !self.line.chars.is_empty() {
                                self.line.clear();
                                self.chatbox.edit(String::new());
                            }
                            return true;
                        }
                        // Tab and up and down mean nothing in a chat line.
                        Key::Tab | Key::Up | Key::Down => return true,
                        _ => {}
                    }
                }
                _ => {}
            }
        } else {
            // Keep a copy to show above the keys.
            match s {
                Stroke::Char { c, .. } if !shortcut => {
                    self.line.insert(c);
                    self.line.trim_front(ECHO);
                }
                Stroke::Key { key, .. } if !shortcut || words => {
                    if !self.line.edit(key, words) && matches!(key, Key::Enter | Key::Escape | Key::Tab) {
                        self.line.clear();
                    }
                }
                _ => {}
            }
        }
        out.push(match s {
            Stroke::Char { c, mods } => Command::Char { c, mods },
            Stroke::Key { key, mods } => Command::Key { key, mods },
        });
        true
    }

    fn talk(&mut self, dt: f32) {
        let before = self.link.heard();
        self.link.tick(dt);
        let song = self.caption.lock().ok().and_then(|c| c.text.clone());
        if before == Some(false) && self.link.heard() == Some(true) {
            if self.chat {
                self.chatbox.resend(self.line.text());
            }
            self.chatbox.repeat_song();
        }
        self.knock -= dt;
        if (self.chat || song.is_some()) && self.link.heard() != Some(true) && self.knock <= 0.0 {
            // Harmless, and shows whether VRChat is there.
            self.knock = 2.0;
            self.link.send("/chatbox/typing", &[crate::osc::Arg::Flag(false)]);
        }
        self.chatbox.song(song);
        if let Ok(mut c) = self.caption.lock() {
            c.heard = self.link.heard();
        }
        for m in self.chatbox.tick(dt) {
            self.link.send(m.address(), &m.args());
        }
    }

    fn explain(&mut self, world: &World) {
        let device = self.placement.anchor.device();
        if let Some(d) = device.and_then(|d| world.device(d)) {
            if d.label != self.saved.device_label && d.id == self.saved.device {
                self.saved.device_label = d.label.clone();
            }
        }
        let missing = device.is_some_and(|d| world.find()(d).is_none());
        let unheard = self.chat && self.link.heard() == Some(false);
        self.warn = missing || unheard;
        self.hint = if let Some(chat) = &self.reply {
            // Long names would push the rest out of sight.
            let name: String = if chat.name.chars().count() > 28 { chat.name.chars().take(27).chain(['\u{2026}']).collect() } else { chat.name.clone() };
            self.warn = self.outcome.is_some_and(|o| o.1);
            match self.outcome {
                Some((words, true)) => words.into(),
                Some((words, false)) => format!("{words} Keep writing to {name}, or press Esc to stop."),
                None if self.sending => format!("Sending to {name}. Discord comes to the front for a moment\u{2026}"),
                None if self.fetching => "Looking at the clipboard\u{2026}".into(),
                None if self.picture.is_some() => format!("The picture goes to {name}. Enter sends it, Esc clears."),
                None => format!("Replying to {name}. Enter sends it, Esc stops."),
            }
        } else if unheard {
            "VRChat isn't listening. In its action menu, open Options, then OSC, and turn it on.".into()
        } else if missing {
            format!("{} is off or can't be seen, so the keyboard waits here.", self.saved.device_label)
        } else if self.chat {
            "Shows above your head in VRChat as you type. Enter finishes the message.".into()
        } else {
            match self.mode() {
                Mode::Free if self.bar.is_none() => "Stays where you put it. Squeeze the grip on it to move it.",
                Mode::Free => match self.bar.unwrap_or_default() {
                    Edge::Bottom => "Stays where you put it. Grab the bar at the bottom to move it.",
                    Edge::Top => "Stays where you put it. Grab the bar at the top to move it.",
                    _ => "Stays where you put it. Grab the bar at the side to move it.",
                },
                Mode::Locked => "Fixed to your controller or tracker, exactly as you placed it.",
                Mode::Follow => "Stays put while you type or gesture, and comes along when your hand moves away.",
            }
            .into()
        };
        if let Some((words, bad)) = self.about_voice().filter(|_| !unheard && !self.sending && self.outcome.is_none()) {
            (self.hint, self.warn) = (words, bad);
        }
        match self.page {
            Page::Edit { picked: None, .. } => (self.hint, self.warn) = ("Pick a key to change. Everything is kept as you go.".into(), false),
            Page::Edit { swapping: true, .. } => (self.hint, self.warn) = ("Now pick the key to trade places with.".into(), false),
            Page::Edit { .. } => (self.hint, self.warn) = ("Change this key with the buttons on the right.".into(), false),
            Page::Choose => (self.hint, self.warn) = ("Pick what the key should type or do.".into(), false),
            _ => {}
        }
        if let Some((words, bad)) = world.status.paste.words() {
            (self.hint, self.warn) = (words.into(), bad);
        }
    }
}

impl Keyboard {
    /// What to say about voice typing, and whether that is a problem.
    fn about_voice(&self) -> Option<(String, bool)> {
        let words = match &self.phase {
            Phase::Missing if self.asked => "Voice typing needs a 140 MB download, once. Press the microphone again to get it.".into(),
            Phase::Fetching(part) if self.listens() => format!("Downloading the speech model: {:.0}%. Press the microphone to stop.", part * 100.0),
            Phase::Failed(why) if self.complained < COMPLAIN => return Some((why.clone(), true)),
            _ if !self.listens() => return None,
            Phase::Listening { .. } if self.reply.is_some() => "Listening. Press Enter to send your reply.".into(),
            Phase::Listening { .. } if !self.chat => "Listening. What you say is typed where the PC's cursor is.".into(),
            Phase::Listening { .. } if self.saved.speech_sends => "Listening. Pause for a moment to send what you said.".into(),
            Phase::Listening { .. } => "Listening. Press Enter to send what you said.".into(),
            _ => "Getting ready to listen.".into(),
        };
        Some((words, false))
    }
}

impl Widget for Keyboard {
    fn name(&self) -> &'static str {
        "keyboard"
    }

    fn pixels(&self) -> (u32, u32) {
        SIZE
    }

    fn width(&self) -> f32 {
        self.saved.width
    }

    fn pose(&self) -> Option<Pose> {
        self.placement.pose().filter(|_| self.saved.open)
    }

    fn worn_on(&self) -> Option<usize> {
        match &self.placement.anchor {
            Anchor::Locked { device, .. } if device == "left" => Some(0),
            Anchor::Locked { device, .. } if device == "right" => Some(1),
            _ => None,
        }
    }

    fn placement(&mut self) -> Option<&mut Placement> {
        Some(&mut self.placement)
    }

    fn resize(&mut self, factor: f32) {
        self.saved.width = (self.saved.width * factor).clamp(MIN_WIDTH, MAX_WIDTH);
    }

    fn is_handle(&self, x: f32, y: f32) -> bool {
        hit(&self.keys, self.mode(), self.page, self.bar.unwrap_or_default(), x, y) == Some(Spot::Handle)
    }

    fn open(&mut self, head: Pose) {
        let again = std::mem::replace(&mut self.saved.open, true);
        let stays = self.placement.pose().is_some() && (!self.comes || self.is_near(head));
        if again || self.mode() == Mode::Free && !stays {
            self.placement.put(in_front(head));
            self.grip = (self.mode() != Mode::Free).then_some(Grip::Here);
            self.unchecked = false;
        }
    }

    fn close(&mut self) {
        self.saved.open = false;
        if self.listens() {
            self.voice.want(Wish::Rest);
        }
        self.asked = false;
        (self.spoken, self.gone, self.ready, self.sent, self.reopened) = (0, 0, false, None, None);
        self.show(Page::Keys);
        self.end_reply();
        self.line.clear();
        self.chatbox.stop();
        self.over = [false; 2];
        self.hover = [None; 2];
        self.pressed = [None; 2];
    }

    fn is_open(&self) -> bool {
        self.saved.open
    }

    fn tick(&mut self, world: &mut World) {
        self.comes = world.status.auto_recenter;
        self.bar = world.bars.on(self.saved.bar_edge);
        if std::mem::replace(&mut self.theme, world.theme).glass != world.theme.glass {
            self.warm_up();
        }
        self.talk(world.dt);
        self.answer(world);
        self.move_along(world);
        for s in self.typing.tick(world.dt) {
            self.stroke(s, world.out);
        }
        self.listen(world.dt, world.out);
        self.explain(world);
    }

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World) {
        self.over[hand] = event != Pointer::Leave;
        match event {
            Pointer::Hover(x, y) => {
                self.let_go(hand, world.out);
                let spot = hit(&self.keys, self.mode(), self.page, self.bar.unwrap_or_default(), x, y);
                if spot != self.hover[hand] && spot.is_some() {
                    self.buzz(hand, 0.1, world.out);
                    if self.saved.clicks {
                        world.out.push(Command::Click(Click::Soon));
                    }
                }
                self.hover[hand] = spot;
            }
            Pointer::Down(x, y) => {
                let spot = hit(&self.keys, self.mode(), self.page, self.bar.unwrap_or_default(), x, y);
                self.hover[hand] = spot;
                self.pressed[hand] = spot;
                if let Some(s) = spot {
                    self.press(hand, s, world);
                    self.drag(hand, s, x, true, world.out);
                }
            }
            Pointer::Up(..) => {
                self.let_go(hand, world.out);
            }
            Pointer::Leave => {
                self.let_go(hand, world.out);
                self.hover[hand] = None;
            }
            // A key keeps its press even if the hand drifts off it.
            Pointer::Held(x, _) => {
                if let Some(s) = self.pressed[hand] {
                    self.drag(hand, s, x, false, world.out);
                }
            }
            Pointer::Scroll(_) => {}
        }
    }

    fn redraw(&mut self) -> Option<Pixmap> {
        if !self.saved.open {
            return None;
        }
        self.paint()
    }

    fn save(&self) -> serde_json::Value {
        serde_json::to_value(&self.saved).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paste::News;
    use crate::ui::{self, keyboard::targets};
    use crate::keys;
    use crate::widget::{Device, Status};
    use std::net::UdpSocket;

    const DT: f32 = 1.0 / 90.0;

    struct Rig {
        k: Keyboard,
        head: Pose,
        devices: Vec<Device>,
        out: Vec<Command>,
        paste: News,
    }

    fn at(x: f32, y: f32, z: f32) -> Pose {
        Pose { pos: Vec3::new(x, y, z), rot: Quat::IDENTITY }
    }

    fn device(id: &str, label: &str, pose: Pose) -> Device {
        Device { id: id.into(), label: label.into(), pose: Some(pose), battery: None, charging: false, sings: false }
    }

    impl Rig {
        fn new(saved: serde_json::Value) -> Rig {
            let devices = vec![device("left", "Left hand", at(-0.2, 1.1, -0.3)), device("LHR-1", "Hip", at(0.0, 0.9, 0.0))];
            Rig { k: Keyboard::new(&saved), head: at(0.0, 1.6, 0.0), devices, out: vec![], paste: News::Nothing }
        }

        fn with(&mut self, f: impl FnOnce(&mut Keyboard, &mut World)) {
            let mut w = World {
                head: self.head,
                dt: DT,
                devices: &self.devices,
                theme: Theme::default(),
                glide: 0.1,
                hands_busy: false,
                beside: false,
                status: Status { paste: self.paste, ..Status::default() },
                bars: Default::default(),
                out: &mut self.out,
            };
            f(&mut self.k, &mut w);
        }

        fn run(&mut self, frames: usize) {
            (0..frames).for_each(|_| self.with(|k, w| k.tick(w)));
        }

        fn tap(&mut self, spot: Spot) {
            let r = targets(&self.k.keys, self.k.mode(), self.k.page, self.k.bar.unwrap_or_default()).into_iter().find(|(s, _)| *s == spot).expect("it is on screen").1;
            let (x, y) = r.center();
            self.with(|k, w| {
                k.pointer(1, Pointer::Down(x, y), w);
                k.pointer(1, Pointer::Up(x, y), w);
                k.pointer(1, Pointer::Hover(x, y), w);
            });
        }

        fn key(&mut self, cap: keys::Cap) {
            let i = self.k.keys.iter().position(|k| k.cap == cap).unwrap();
            self.tap(Spot::Key(i));
        }

        fn write(&mut self, text: &str) {
            for c in text.chars() {
                let i = self.k.keys.iter().position(|k| matches!(k.cap, keys::Cap::Char(l, _) if l == c)).unwrap();
                self.tap(Spot::Key(i));
            }
        }

        fn place(&self) -> Vec3 {
            self.k.pose().expect("it is shown").pos
        }

        /// What the app does when a hand carries it somewhere.
        fn carry(&mut self, to: Pose) {
            for _ in 0..200 {
                self.k.placement.carry_to(to);
                self.run(1);
            }
            let raw = self.devices.clone();
            self.k.placement.drop_it(|id| raw.iter().find(|d| d.id == id).and_then(|d| d.pose));
            self.run(200);
        }

        fn typed(&mut self) -> String {
            let s = self.out.iter().filter_map(|c| if let Command::Char { c, .. } = c { Some(*c) } else { None }).collect();
            self.out.clear();
            s
        }
    }

    #[test]
    fn opens_in_view_and_types_into_windows() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.run(1);
        assert!(r.k.pose().is_none() && r.k.redraw().is_none());
        r.k.open(r.head);
        r.run(1);
        let p = r.k.pose().unwrap();
        assert!(p.pos.distance(r.head.pos) < 0.8);
        let to_eyes = (r.head.pos - p.pos).normalize();
        assert!((p.rot * Vec3::Z).dot(to_eyes) > 0.95, "faces the eyes");
        r.write("hi there");
        r.key(keys::Cap::Key(Key::Enter));
        assert!(r.out.contains(&Command::Key { key: Key::Enter, mods: Mods::default() }));
        assert_eq!(r.typed(), "hi there");
        assert!(r.k.redraw().is_some());
        r.tap(Spot::Hide);
        assert!(!r.k.is_open() && r.k.pose().is_none());
    }

    #[test]
    fn vibration_goes_by_its_slider() {
        let mut r = Rig::new(serde_json::json!({ "haptics": 7.0, "click_volume": null }));
        assert_eq!((r.k.saved.haptics, r.k.saved.click_volume), (1.0, 0.5), "damaged settings start over");
        r.k.open(r.head);
        r.run(1);
        let buzzes = |r: &mut Rig| -> Vec<f32> {
            let b = r.out.iter().filter_map(|c| if let Command::Buzz { strength, .. } = c { Some(*strength) } else { None }).collect();
            r.out.clear();
            b
        };
        r.write("a");
        assert_eq!(buzzes(&mut r), [0.4], "as it always was");
        r.tap(Spot::Setup);
        buzzes(&mut r);
        let bar = targets(&[], Mode::Free, r.k.page, Edge::Bottom).into_iter().find(|(s, _)| *s == Spot::Haptics).unwrap().1;
        let y = bar.center().1;
        r.with(|k, w| {
            k.pointer(1, Pointer::Down(bar.x + bar.w - 2.0, y), w);
            k.pointer(1, Pointer::Held(bar.x + bar.w - 1.0, y), w);
        });
        assert_eq!(buzzes(&mut r), [0.8], "felt once for each step");
        r.with(|k, w| {
            k.pointer(1, Pointer::Held(-50.0, y), w);
            k.pointer(1, Pointer::Up(-50.0, y), w);
        });
        assert!(r.out.contains(&Command::Save) && r.k.saved.haptics == 0.0);
        r.out.clear();
        r.tap(Spot::Setup);
        r.write("a");
        assert!(buzzes(&mut r).is_empty(), "all the way down is off");
    }

    #[test]
    fn a_reply_waits_for_enter_and_is_kept_if_it_fails() {
        let mut r = Rig::new(serde_json::Value::Null);
        let inbox = r.k.inbox.clone();
        let ask = |id| {
            let mut b = inbox.lock().unwrap();
            b.direct = crate::messages::Direct::On;
            b.reply_to = Some(Chat { id, name: "Mika".into() });
        };
        r.k.open(r.head);
        r.tap(Spot::VrChat);
        ask(5);
        r.run(1);
        assert!(!r.k.chat && r.k.hint.contains("Mika"));
        r.write("on my way");
        assert_eq!((r.typed().as_str(), &inbox.lock().unwrap().post), ("", &Post::None), "nothing goes anywhere yet");
        r.key(keys::Cap::Key(Key::Enter));
        assert_eq!(inbox.lock().unwrap().take_post(), Some((5, "on my way".to_string(), false)));
        r.write("x");
        r.run(1);
        assert_eq!(r.k.line.text(), "on my way");
        inbox.lock().unwrap().post = Post::Unsent("Not sent.");
        r.run(1);
        assert_eq!((r.k.line.text().as_str(), r.k.warn), ("on my way", true));
        r.key(keys::Cap::Key(Key::Enter));
        inbox.lock().unwrap().post = Post::Sent("Sent.");
        r.run(1);
        assert_eq!((r.k.line.text().as_str(), r.k.warn), ("", false));
        // Closing it, or leaving, goes back to typing for VRChat.
        r.write("b");
        r.key(keys::Cap::Key(Key::Escape));
        assert!(r.k.reply.is_some());
        r.key(keys::Cap::Key(Key::Escape));
        assert!(r.k.reply.is_none() && r.k.chat);
        ask(6);
        r.run(1);
        r.write("hi");
        r.key(keys::Cap::Key(Key::Enter));
        r.tap(Spot::Hide);
        assert_eq!(inbox.lock().unwrap().take_post(), None, "closed before it was taken, it is called back");
        assert!(r.k.reply.is_none() && r.k.line.chars.is_empty());
    }

    #[test]
    fn a_reply_can_have_a_picture() {
        let mut r = Rig::new(serde_json::Value::Null);
        let inbox = r.k.inbox.clone();
        {
            let mut b = inbox.lock().unwrap();
            b.direct = crate::messages::Direct::On;
            b.reply_to = Some(Chat { id: 5, name: "Mika".into() });
        }
        r.k.open(r.head);
        r.run(1);
        let thumb = Arc::new(Thumb(vec![9; 96 * 96 * 4]));
        let give = |r: &mut Rig, g: Clip| {
            r.tap(Spot::Paste);
            assert_eq!(std::mem::replace(&mut inbox.lock().unwrap().clip, g), Clip::Wanted);
            r.run(1);
        };
        give(&mut r, Clip::Lost("Nothing."));
        assert!(r.k.warn && r.k.picture.is_none());
        give(&mut r, Clip::Here(Grab::Text("two\nlines".into())));
        assert_eq!(r.k.line.text(), "two lines");
        give(&mut r, Clip::Here(Grab::Picture(thumb.clone())));
        assert!(r.k.picture.is_some() && !r.out.contains(&Command::PasteToGame));
        r.tap(Spot::Paste);
        assert!(r.k.picture.is_none());
        assert_eq!(inbox.lock().unwrap().clip, Clip::Drop);
        r.key(keys::Cap::Key(Key::Escape));
        give(&mut r, Clip::Here(Grab::Picture(thumb)));
        r.key(keys::Cap::Key(Key::Enter));
        assert_eq!(inbox.lock().unwrap().take_post(), Some((5, String::new(), true)));
        inbox.lock().unwrap().post = Post::Unsent("Not sent.");
        r.run(1);
        assert!(r.k.picture.is_some(), "kept for another try");
        r.key(keys::Cap::Key(Key::Enter));
        inbox.lock().unwrap().post = Post::Sent("Sent.");
        r.run(1);
        assert!(r.k.picture.is_none() && r.k.hint.starts_with("Sent."), "{}", r.k.hint);
    }

    #[test]
    fn locked_keeps_its_exact_place_on_the_hand() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.run(1);
        let before = r.place();
        r.tap(Spot::Mode(Mode::Locked));
        r.run(200);
        assert!(r.place().distance(before) < 1e-3, "within reach it stays where it is");
        assert_eq!(r.k.worn_on(), Some(0));
        let hand = Pose { pos: Vec3::new(0.3, 1.3, -0.2), rot: Quat::from_rotation_z(0.8) };
        let expected = hand.then(r.devices[0].pose.unwrap().inverse().then(r.k.pose().unwrap()));
        r.devices[0].pose = Some(hand);
        r.run(1);
        assert!(r.k.pose().unwrap().near(expected), "rigid, with no lag");
        r.carry(at(0.1, 1.0, -0.4));
        assert!(r.place().distance(Vec3::new(0.1, 1.0, -0.4)) < 1e-3);
        // The tracker on the hip is next.
        r.tap(Spot::Device);
        r.run(300);
        assert_eq!(r.k.placement.anchor.device(), Some("LHR-1"));
        assert_eq!(r.k.worn_on(), None);
    }

    #[test]
    fn following_holds_still_for_a_typing_hand_but_turns_and_comes_along() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.run(1);
        r.tap(Spot::Mode(Mode::Follow));
        r.run(100);
        let before = r.k.pose().unwrap();
        // Pointing at keys turns the hand a lot and moves it a little.
        for i in 0..200 {
            let t = i as f32 * 0.1;
            r.devices[0].pose = Some(Pose {
                pos: Vec3::new(-0.2 + 0.08 * t.sin(), 1.1 + 0.08 * t.cos(), -0.3),
                rot: Quat::from_euler(glam::EulerRot::YXZ, 0.5 * t.sin(), 0.4 * t.cos(), 0.1),
            });
            r.with(|k, w| k.pointer(0, Pointer::Hover(700.0, 300.0), w));
            r.run(1);
        }
        assert!(r.k.pose().unwrap().near(before));
        // Pointing elsewhere, the same hand turns the keyboard with it.
        r.devices[0].pose = Some(at(-0.2, 1.1, -0.3));
        r.with(|k, w| k.pointer(0, Pointer::Leave, w));
        r.run(200);
        let hand = Pose { rot: Quat::from_rotation_y(0.6), ..at(-0.2, 1.1, -0.3) };
        let expected = hand.then(at(-0.2, 1.1, -0.3).inverse().then(before));
        r.devices[0].pose = Some(hand);
        r.run(300);
        assert!(r.k.pose().unwrap().near(expected));
        // Carried elsewhere, it stays there, and keeps that place on a walk.
        r.carry(at(0.1, 1.2, -0.5));
        assert!(r.place().distance(Vec3::new(0.1, 1.2, -0.5)) < 1e-3);
        let step = Vec3::new(2.0, 0.0, 1.0);
        r.head.pos += step;
        r.devices[0].pose = Some(Pose { pos: hand.pos + step, ..hand });
        r.run(300);
        assert!(r.place().distance(Vec3::new(0.1, 1.2, -0.5) + step) < 1e-3);
    }

    #[test]
    fn settings_from_before_it_could_turn_start_afresh() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.run(1);
        r.tap(Spot::Mode(Mode::Follow));
        r.run(100);
        let mut old = r.k.save();
        assert_eq!(old["turns"], true);
        old.as_object_mut().unwrap().remove("turns");
        old["leash"]["degrees"] = 30.0.into();
        let mut again = Rig::new(old);
        again.devices[0].pose = Some(Pose { rot: Quat::from_rotation_x(-1.2), ..at(-0.2, 1.1, -0.3) });
        again.run(300);
        assert_eq!(again.k.saved.leash.degrees, 25.0);
        assert!(again.place().distance(r.place()) < 1e-3, "it stays in reach where it was");
    }

    #[test]
    fn it_never_gets_lost() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.run(1);
        r.tap(Spot::Mode(Mode::Locked));
        r.run(100);
        // The controller falls asleep, then the person walks away.
        r.devices[0].pose = None;
        r.run(10);
        assert!(r.k.warn && r.k.pose().is_some());
        r.head.pos.x += 4.0;
        r.run(10);
        assert!(r.place().distance(r.head.pos) < 1.0);
        // Restarting without the controller still shows it.
        let mut again = Rig::new(r.k.save());
        again.head = r.head;
        again.devices.clear();
        again.run(2);
        assert!(again.place().distance(again.head.pos) < 1.0);
        // Opening it once more brings it back in front, and it stays there.
        r.devices[0].pose = Some(at(0.0, 1.0, 3.0));
        r.run(50);
        r.k.open(r.head);
        r.run(50);
        assert!(r.place().distance(r.head.pos) < 1.0);
    }

    #[test]
    fn a_place_in_the_room_is_kept_between_runs() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.carry(at(0.4, 1.2, -0.7));
        assert!(r.out.contains(&Command::Save));
        let mut again = Rig::new(r.k.save());
        // Also when the person starts out across the room.
        again.head.pos.x += 5.0;
        again.run(5);
        assert!(again.place().distance(Vec3::new(0.4, 1.2, -0.7)) < 1e-3);
    }

    #[test]
    fn pastes_into_the_game_and_says_how_it_went() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.tap(Spot::Paste);
        assert_eq!(r.out.iter().filter(|c| **c == Command::PasteToGame).count(), 1);
        for (news, bad) in [(News::Done, false), (News::NoGame, true), (News::NoText, true), (News::Refused, true), (News::Nothing, false)] {
            r.paste = news;
            r.run(1);
            assert_eq!(r.k.warn, bad);
            assert!(ui::keyboard::hint_fits(&r.k.hint), "{}", r.k.hint);
        }
    }

    #[test]
    fn hints_are_never_cut_short() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        for mode in [Mode::Free, Mode::Locked, Mode::Follow] {
            r.tap(Spot::Mode(mode));
            for tracked in [true, false] {
                if !tracked {
                    r.devices.iter_mut().for_each(|d| d.pose = None);
                }
                r.run(1);
                assert!(ui::keyboard::hint_fits(&r.k.hint), "{}", r.k.hint);
            }
            r.devices[0].pose = Some(at(-0.2, 1.1, -0.3));
        }
        r.k.chat = true;
        r.run(1);
        assert!(ui::keyboard::hint_fits(&r.k.hint), "{}", r.k.hint);
    }

    /// A keyboard that listens, with this pretending to be the ears.
    fn listening(chat: bool) -> (Rig, SharedVoice, UdpSocket) {
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        let osc = serde_json::json!({ "osc": vrchat.local_addr().unwrap().to_string() });
        let voice = SharedVoice::default();
        voice.set(Phase::Off);
        let mut r = Rig::new(serde_json::Value::Null);
        r.k = Keyboard::new(&osc).hearing(voice.clone());
        r.k.open(r.head);
        if chat {
            r.tap(Spot::VrChat);
        }
        r.run(1);
        r.tap(Spot::Mic);
        assert_eq!(voice.wish(), Wish::Listen);
        voice.set(Phase::Listening { speech: true });
        (r, voice, vrchat)
    }

    fn sofar(t: &str) -> Heard {
        Heard::Sofar(t.into())
    }

    fn phrase(t: &str) -> Heard {
        Heard::Phrase(t.into())
    }

    /// Hears this in the present manner.
    fn say(r: &mut Rig, v: &SharedVoice, heard: Heard) {
        v.tell(v.manner().turn, heard);
        r.run(1);
    }

    #[test]
    fn what_is_said_to_vrchat_shows_as_it_is_said_and_goes_after_a_pause() {
        let (mut r, v, _vrchat) = listening(true);
        say(&mut r, &v, sofar("Hello their"));
        assert_eq!(r.k.line.text(), "Hello their");
        say(&mut r, &v, sofar("Hello there, how"));
        say(&mut r, &v, phrase("Hello there, how are you?"));
        say(&mut r, &v, sofar("Good"));
        assert_eq!(r.k.line.text(), "Hello there, how are you? Good", "mistakes are put right, and phrases join up");
        r.run(2000);
        assert!(!r.k.line.chars.is_empty(), "only a pause ends it");
        say(&mut r, &v, phrase("Good to see you."));
        say(&mut r, &v, Heard::Pause);
        assert!(r.k.line.chars.is_empty(), "sent");
        assert_eq!(r.k.sent.as_deref(), Some("Hello there, how are you? Good to see you."));
        assert!(r.typed().is_empty(), "nothing goes to the PC");
        // Without that setting it waits for Enter.
        r.k.saved.speech_sends = false;
        say(&mut r, &v, phrase("And now?"));
        say(&mut r, &v, Heard::Pause);
        assert_eq!(r.k.line.text(), "And now?");
        r.key(keys::Cap::Key(Key::Enter));
        assert!(r.k.line.chars.is_empty());
    }

    #[test]
    fn more_words_soon_after_join_the_message_that_went_out() {
        let (mut r, v, _vrchat) = listening(true);
        assert_eq!(v.manner().join, 0.0, "nothing to join yet");
        for h in [phrase("Hi."), phrase("I was thinking."), Heard::Pause] {
            say(&mut r, &v, h);
        }
        assert!(r.k.line.chars.is_empty() && v.manner().join == JOIN);
        say(&mut r, &v, Heard::Again);
        say(&mut r, &v, sofar("I was thinking we could"));
        assert_eq!(r.k.line.text(), "Hi. I was thinking we could");
        say(&mut r, &v, phrase("I was thinking we could go."));
        say(&mut r, &v, Heard::Pause);
        assert_eq!(r.k.sent.as_deref(), Some("Hi. I was thinking we could go."));
        // A cough does not send it twice.
        r.run(1000);
        say(&mut r, &v, Heard::Again);
        say(&mut r, &v, phrase("I was thinking we could go."));
        say(&mut r, &v, Heard::Pause);
        assert!(r.k.line.chars.is_empty() && r.k.reopened.is_none() && r.k.chatbox.tick(100.0).iter().all(|m| !matches!(m, crate::chatbox::Message::Input { .. })));
        // Nothing joins what someone has typed after.
        r.write("x");
        assert_eq!(r.k.sent, None);
        r.run(1);
        assert_eq!(v.manner().join, 0.0);
    }

    #[test]
    fn typing_into_a_phrase_keeps_it_as_it_is() {
        let (mut r, v, _vrchat) = listening(true);
        say(&mut r, &v, sofar("so bet"));
        let turn = v.manner().turn;
        r.key(keys::Cap::Key(Key::Backspace));
        v.tell(turn, sofar("so bet it"));
        v.tell(turn, Heard::Pause);
        r.run(1);
        assert_eq!(r.k.line.text(), "so be", "what was heard before the key is dealt with");
        say(&mut r, &v, Heard::Pause);
        assert_eq!(r.k.line.text(), "so be", "whoever types decides when to send");
        say(&mut r, &v, phrase("Next."));
        assert_eq!(r.k.line.text(), "so be Next.");
    }

    #[test]
    fn long_speech_is_cut_between_sentences() {
        let (mut r, v, _vrchat) = listening(true);
        let first = "This is the first thing I wanted to say, and it is not short at all.";
        let second = "This is the second thing, which is just as long as the one before it.";
        say(&mut r, &v, sofar(&format!("{first} {second}")));
        assert_eq!(r.k.gone, 0);
        say(&mut r, &v, sofar(&format!("{first} {second} And there")));
        assert_eq!(r.k.line.text(), "And there");
        say(&mut r, &v, phrase(&format!("{first} {second} And there is more.")));
        assert_eq!((r.k.line.text().as_str(), r.k.gone), ("And there is more.", 0));
        // What stands in the line already is cut the same way.
        say(&mut r, &v, sofar(&format!("{first} {second}")));
        assert_eq!(r.k.line.text(), second);
        say(&mut r, &v, phrase(&format!("{first} {second}")));
        assert_eq!(r.k.line.text(), second);
        // Someone who never ends a sentence is cut between words.
        say(&mut r, &v, phrase("word ".repeat(100).trim()));
        let left = r.k.line.text();
        assert!(left.starts_with("word") && left.ends_with("word") && left.len() <= LIMIT, "{left}");
    }

    #[test]
    fn speech_for_the_pc_is_typed_once_it_is_certain() {
        let (mut r, v, _vrchat) = listening(false);
        r.run(1);
        assert_eq!(v.manner().wait, WAIT_PC);
        v.tell(v.manner().turn, sofar("Open"));
        r.run(1);
        assert_eq!((r.k.line.text().as_str(), r.typed().as_str()), ("Open", ""));
        v.tell(v.manner().turn, phrase("Open the door."));
        v.tell(v.manner().turn, phrase("Now."));
        v.tell(v.manner().turn, sofar("Please"));
        r.run(1);
        assert_eq!(r.typed(), "Open the door. Now.");
        // Switching off keeps what was on show.
        r.tap(Spot::Mic);
        r.run(1);
        assert_eq!(r.typed(), " Please");
        r.k.close();
        assert_eq!(v.wish(), Wish::Rest);
    }

    #[test]
    fn the_model_is_only_downloaded_after_asking() {
        let (mut r, v, _vrchat) = listening(false);
        r.k.close();
        r.k.open(r.head);
        v.set(Phase::Missing);
        r.run(1);
        r.tap(Spot::Mic);
        r.run(1);
        assert!(v.wish() == Wish::Rest && r.k.hint.contains("140 MB"));
        r.tap(Spot::Mic);
        assert_eq!(v.wish(), Wish::Listen);
        v.set(Phase::Fetching(0.42));
        r.run(1);
        assert!(r.k.hint.contains("42%"));
        r.tap(Spot::Mic);
        assert_eq!(v.wish(), Wish::Rest);
        v.set(Phase::Off);
        r.run(1);
        r.tap(Spot::Setup);
        r.tap(Spot::DeleteModel);
        assert_eq!(v.wish(), Wish::Remove);
    }

    #[test]
    fn voice_hints_fit() {
        let (mut r, v, _vrchat) = listening(false);
        for chat in [false, true] {
            r.k.chat = chat;
            for sends in [true, false] {
                r.k.saved.speech_sends = sends;
                for p in [Phase::Fetching(1.0), Phase::Starting, Phase::Listening { speech: false }] {
                    v.set(p);
                    r.run(1);
                    assert!(ui::keyboard::hint_fits(&r.k.hint), "{}", r.k.hint);
                }
            }
        }
        r.k.asked = true;
        v.want(Wish::Rest);
        for p in [Phase::Missing, Phase::Nowhere] {
            v.set(p);
            r.run(1);
            assert!(ui::keyboard::hint_fits(&r.k.hint), "{}", r.k.hint);
        }
        // Written where Windows is, so out of reach here.
        for text in include_str!("ears.rs").split("Err(\"").skip(1).chain(include_str!("ears.rs").split("            \"").skip(1)) {
            let text = text.split('"').next().unwrap();
            assert!(text.is_empty() || ui::keyboard::hint_fits(text), "{text}");
        }
    }

    #[test]
    fn a_layout_can_be_chosen_and_changed_and_is_kept() {
        let mut r = Rig::new(serde_json::Value::Null);
        r.k.open(r.head);
        r.run(1);
        r.tap(Spot::Setup);
        let dvorak = Layout::names().position(|n| n == "Dvorak").unwrap();
        r.tap(Spot::Layout(dvorak));
        r.tap(Spot::Setup);
        assert_eq!(r.k.page, Page::Keys);
        r.write("aoeu");
        assert_eq!(r.typed(), "aoeu");
        // Turn the first key of its middle row into another one.
        r.tap(Spot::Setup);
        r.tap(Spot::ChangeKeys);
        let i = r.k.keys.iter().position(|k| k.cap == keys::Cap::Char('a', 'A')).unwrap();
        r.tap(Spot::Key(i));
        assert!(r.typed().is_empty(), "keys do not type here");
        r.tap(Spot::Change);
        r.tap(Spot::More);
        r.key(keys::Cap::Char('é', 'É'));
        assert_eq!(r.k.page, Page::Edit { picked: Some(i), swapping: false });
        r.tap(Spot::Swap);
        r.tap(Spot::Key(i + 1));
        let space = r.k.keys.iter().position(|k| k.w > 6.0).unwrap();
        r.tap(Spot::Key(space));
        for s in [Spot::Split, Spot::Wider, Spot::Narrower] {
            r.tap(s);
        }
        let n = r.k.keys.len();
        r.tap(Spot::Key(space + 1));
        r.tap(Spot::Remove);
        assert_eq!(r.k.keys.len(), n - 1);
        assert!(r.out.contains(&Command::Save));
        r.tap(Spot::Setup);
        r.out.clear();
        r.write("oé");
        assert_eq!(r.typed(), "oé");
        assert!(r.k.redraw().is_some());

        let saved = r.k.save();
        let k = Keyboard::new(&saved);
        assert_eq!((k.keys.clone(), k.saved.layout.as_str()), (r.k.keys.clone(), MINE));
        let mut broken = saved;
        broken["mine"][2] = "Caps:99".into();
        assert_eq!(Keyboard::new(&broken).keys, Layout::default().keys());
    }

    #[test]
    fn copes_with_damaged_settings() {
        for bad in [serde_json::json!("x"), serde_json::json!({"width": "wide"}), serde_json::json!({"width": 99.0, "leash": {"metres": -4.0, "degrees": 1e9}})] {
            let k = Keyboard::new(&bad);
            assert!((MIN_WIDTH..=MAX_WIDTH).contains(&k.width()));
            assert!(k.placement.leash.metres >= SLACK.0);
        }
    }

    #[test]
    fn a_song_reaches_vrchat_while_the_keyboard_is_closed() {
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        vrchat.set_nonblocking(true).unwrap();
        let mut r = Rig::new(serde_json::Value::Null);
        let caption = Caption::default();
        let saved = serde_json::json!({ "osc": vrchat.local_addr().unwrap().to_string() });
        r.k = Keyboard::new(&saved).captioned(caption.clone());
        let mut b = [0; 1024];
        r.run(100);
        assert!(vrchat.recv(&mut b).is_err(), "nothing goes out unasked");
        caption.lock().unwrap().text = Some("one".into());
        r.run(100);
        let mut songs = 0;
        while let Ok(n) = vrchat.recv(&mut b) {
            songs += (&b[..n] == b"/chatbox/input\0\0,sTF\0\0\0\0one\0") as i32;
        }
        assert_eq!(songs, 1);
        assert_eq!(caption.lock().unwrap().heard, Some(true));
    }

    #[test]
    fn vrchat_gets_the_text_live_and_windows_gets_nothing() {
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        vrchat.set_nonblocking(true).unwrap();
        let mut r = Rig::new(serde_json::json!({ "osc": vrchat.local_addr().unwrap().to_string() }));
        r.k.open(r.head);
        r.tap(Spot::VrChat);
        // Listens for long enough to pass the pause between messages.
        let hear = |r: &mut Rig, seconds: f32| {
            let mut got = Vec::new();
            for _ in 0..(seconds / DT) as usize {
                r.run(1);
                let mut b = [0; 1024];
                while let Ok(n) = vrchat.recv(&mut b) {
                    let m = &b[..n];
                    if m.starts_with(b"/chatbox/input") {
                        let sound = !m[16..].starts_with(b",sTF");
                        let text = m[24..].split(|c| *c == 0).next().unwrap();
                        got.push((String::from_utf8(text.to_vec()).unwrap(), sound));
                    }
                }
            }
            got
        };
        hear(&mut r, 0.5);
        r.write("hel");
        assert_eq!(hear(&mut r, 2.0), [("hel".to_string(), false)]);
        r.write("lo");
        assert_eq!(hear(&mut r, 2.0), [("hello".to_string(), false)]);
        r.key(keys::Cap::Key(Key::Enter));
        assert_eq!(hear(&mut r, 2.0), [("hello".to_string(), true)]);
        assert!(r.k.line.chars.is_empty());
        assert_eq!(r.typed(), "");
        // The limit holds, and a shortcut still reaches Windows.
        r.write(&"a".repeat(150));
        assert_eq!(r.k.line.chars.len(), LIMIT);
        r.key(keys::Cap::Mod(keys::Sticky::Ctrl));
        r.write("v");
        assert_eq!(r.typed(), "v");
        // VRChat closes: say so, and keep the text.
        drop(vrchat);
        for _ in 0..30 {
            r.write("b");
            r.key(keys::Cap::Key(Key::Backspace));
            r.run(10);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert!(r.k.warn, "{}", r.k.hint);
        let kept = r.k.line.clone();
        r.key(keys::Cap::Key(Key::Enter));
        assert_eq!(r.k.line, kept);
    }
}
