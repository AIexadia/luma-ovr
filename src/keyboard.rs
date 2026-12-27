//! The keyboard: types into Windows or into VRChat's chatbox, stands where it
//! is put, and can hold on to a hand or tracker.

use crate::chatbox::{Caption, Chatbox, LIMIT};
use crate::keys::{self, KeyDef, Line, Stroke, Typing};
use crate::osc::{Link, VRCHAT};
use crate::place::{Anchor, Leash, Placement};
use crate::space::Pose;
use crate::ui::keyboard::{hit, Board, Mode, Scene, Spot, SIZE};
use crate::widget::{Command, Key, Pointer, Widget, World};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

const MIN_WIDTH: f32 = 0.25;
const MAX_WIDTH: f32 = 1.6;
const SLACK: (f32, f32) = (0.05, 0.5);
/// Further than this from its hand or tracker, attaching fetches the keyboard.
const ARMS_REACH: f32 = 0.6;
/// A keyboard nobody holds on to is fetched when it is this far away.
const LOST: f32 = 2.5;
/// Seconds after a key press in which someone is taken to be typing.
const TYPING: f32 = 1.5;
/// How much of the line is remembered when it is not for VRChat.
const ECHO: usize = 200;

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
        }
    }
}

impl Saved {
    fn mend(mut self) -> Saved {
        let or = Saved::default();
        let within = |v: f32, (lo, hi): (f32, f32), or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.width = within(self.width, (MIN_WIDTH, MAX_WIDTH), or.width);
        self.leash.metres = within(self.leash.metres, SLACK, or.leash.metres);
        self.leash.degrees = within(self.leash.degrees, (5.0, 90.0), or.leash.degrees);
        if !self.turns {
            self.leash.degrees = or.leash.degrees;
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
    keys: Vec<KeyDef>,
    typing: Typing,
    line: Line,
    /// Hands that point at the keyboard.
    over: [bool; 2],
    /// Seconds since the last key press.
    typed: f32,
    hover: [Option<Spot>; 2],
    pressed: [Option<Spot>; 2],
    chat: bool,
    chatbox: Chatbox,
    caption: Caption,
    link: Link,
    /// Seconds until VRChat is looked for again.
    knock: f32,
    accent: [u8; 3],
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
        let mut k = Keyboard {
            known: saved.anchor.clone(),
            grip: stale.then_some(Grip::Fetch),
            unchecked: true,
            placement,
            keys: keys::layout(),
            typing: Typing::default(),
            line: Line::default(),
            over: [false; 2],
            typed: TYPING,
            hover: [None; 2],
            pressed: [None; 2],
            chat: false,
            chatbox: Chatbox::default(),
            caption: Caption::default(),
            link: Link::new(&saved.osc),
            knock: 0.0,
            accent: [0xff, 0x6a, 0x45],
            hint: String::new(),
            warn: false,
            board: Board::new(&keys::layout()),
            saved,
        };
        // Paint the capitals once now, so that shift is quick later.
        k.typing.caps = true;
        k.paint();
        k.typing.caps = false;
        k
    }

    fn paint(&mut self) -> Option<Pixmap> {
        self.board.draw(&Scene {
            accent: self.accent,
            keys: &self.keys,
            typing: &self.typing,
            line: &self.line,
            limit: self.chat.then_some(LIMIT),
            mode: self.mode(),
            device: &self.saved.device_label,
            slack: self.saved.leash.metres,
            hint: &self.hint,
            warn: self.warn,
            hover: self.hover,
            pressed: self.pressed,
        })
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
            // A place from another room or a changed setup is no use.
            if self.placement.pose().is_none_or(|p| p.pos.distance(world.head.pos) > LOST) {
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
        world.out.push(Command::Buzz { hand, strength: 0.4 });
        match spot {
            Spot::Key(i) => {
                self.typed = 0.0;
                if let Some(s) = self.typing.press(hand, &self.keys[i]) {
                    if !self.stroke(s, world.out) {
                        world.out.push(Command::Buzz { hand, strength: 0.9 });
                    }
                }
            }
            Spot::VrChat => self.set_chat(!self.chat),
            Spot::Mode(m) if m != self.mode() => self.set_mode(m, world),
            Spot::Hide => {
                self.close();
                world.out.push(Command::Save);
            }
            Spot::Paste => world.out.push(Command::PasteToGame),
            Spot::Device => self.next_device(world),
            Spot::Tighter | Spot::Looser => {
                let by = if spot == Spot::Looser { 0.05 } else { -0.05 };
                self.saved.leash.metres = (self.saved.leash.metres + by).clamp(SLACK.0, SLACK.1);
                self.placement.leash = self.saved.leash;
                world.out.push(Command::Save);
            }
            Spot::Mode(_) | Spot::Handle => {}
        }
    }

    /// Also shows this in VRChat's chatbox while nobody types, open or not.
    pub fn captioned(mut self, caption: Caption) -> Keyboard {
        self.caption = caption;
        self
    }

    fn set_chat(&mut self, on: bool) {
        self.chat = on;
        self.line.clear();
        self.chatbox.stop();
        self.knock = 0.0;
    }

    /// Carries out one key. False if there was no room for it.
    fn stroke(&mut self, s: Stroke, out: &mut Vec<Command>) -> bool {
        let mods = s.mods();
        let words = mods.ctrl && !mods.alt && !mods.win;
        let shortcut = mods.ctrl || mods.alt || mods.win;
        if self.chat {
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
                            if self.link.heard() == Some(false) {
                                // Nobody is there to get it. Keep the text.
                                return false;
                            }
                            if !self.line.text().trim().is_empty() {
                                self.chatbox.finish(self.line.text());
                                self.line.clear();
                            }
                            return true;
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
        self.hint = if unheard {
            "VRChat isn't listening. In its action menu, open Options, then OSC, and turn it on.".into()
        } else if missing {
            format!("{} is off or can't be seen, so the keyboard waits here.", self.saved.device_label)
        } else if self.chat {
            "Shows above your head in VRChat as you type. Enter finishes the message.".into()
        } else {
            match self.mode() {
                Mode::Free => "Stays where you put it. Grab the bar at the bottom to move it.",
                Mode::Locked => "Fixed to your controller or tracker, exactly as you placed it.",
                Mode::Follow => "Stays put while you type or gesture, and comes along when your hand moves away.",
            }
            .into()
        };
        if let Some((words, bad)) = world.status.paste.words() {
            (self.hint, self.warn) = (words.into(), bad);
        }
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
        hit(&self.keys, self.mode(), x, y) == Some(Spot::Handle)
    }

    fn open(&mut self, head: Pose) {
        let again = std::mem::replace(&mut self.saved.open, true);
        let near = self.placement.pose().is_some_and(|p| {
            let to = p.pos - head.pos;
            to.length() < 1.2 && to.normalize_or_zero().dot(head.rot * Vec3::NEG_Z) > 0.3
        });
        if again || self.mode() == Mode::Free && !near {
            self.placement.put(in_front(head));
            self.grip = (self.mode() != Mode::Free).then_some(Grip::Here);
            self.unchecked = false;
        }
    }

    fn close(&mut self) {
        self.saved.open = false;
        self.typing.clear();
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
        self.accent = world.accent;
        self.talk(world.dt);
        self.move_along(world);
        for s in self.typing.tick(world.dt) {
            self.stroke(s, world.out);
        }
        self.explain(world);
    }

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World) {
        self.over[hand] = event != Pointer::Leave;
        match event {
            Pointer::Hover(x, y) => {
                self.typing.release(hand);
                self.pressed[hand] = None;
                let spot = hit(&self.keys, self.mode(), x, y);
                if spot != self.hover[hand] && spot.is_some() {
                    world.out.push(Command::Buzz { hand, strength: 0.1 });
                }
                self.hover[hand] = spot;
            }
            Pointer::Down(x, y) => {
                let spot = hit(&self.keys, self.mode(), x, y);
                self.hover[hand] = spot;
                self.pressed[hand] = spot;
                if let Some(s) = spot {
                    self.press(hand, s, world);
                }
            }
            Pointer::Up(..) => {
                self.typing.release(hand);
                self.pressed[hand] = None;
            }
            Pointer::Leave => {
                self.typing.release(hand);
                self.pressed[hand] = None;
                self.hover[hand] = None;
            }
            // A key keeps its press even if the hand drifts off it.
            Pointer::Held(..) | Pointer::Scroll(_) => {}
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
    use crate::widget::{Device, Mods, Status};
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
        Device { id: id.into(), label: label.into(), pose: Some(pose), battery: None, charging: false }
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
                accent: [255, 0, 0],
                glide: 0.1,
                hands_busy: false,
                sticks: Default::default(),
                status: Status { paste: self.paste, ..Status::default() },
                out: &mut self.out,
            };
            f(&mut self.k, &mut w);
        }

        fn run(&mut self, frames: usize) {
            (0..frames).for_each(|_| self.with(|k, w| k.tick(w)));
        }

        fn tap(&mut self, spot: Spot) {
            let r = targets(&self.k.keys, self.k.mode()).into_iter().find(|(s, _)| *s == spot).expect("it is on screen").1;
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
