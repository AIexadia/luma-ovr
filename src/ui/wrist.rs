//! Draws the wrist menu. Sizes are those of the approved design, times `S`.

use super::draw::*;
use crate::media::{Press, Song, COVER};
use crate::messages::Access;
use crate::widget::Status;
use tiny_skia::Pixmap;

/// Picture pixels for each unit of the design, so it stays sharp up close.
const S: f32 = 1.5;
/// Room around the panel for its shadow.
const EDGE: f32 = 14.0;
const PAD: f32 = 32.0;
const SIZE: (f32, f32) = (880.0, 493.0);
/// The strip that hangs under the menu while something plays.
const STRIP: Rect = Rect::new(0.0, SIZE.1 + 14.0, SIZE.0, 84.0);
const LEFT: f32 = 372.0;
const RIGHT_X: f32 = PAD + LEFT + 32.0;
const RIGHT_W: f32 = SIZE.0 - PAD - RIGHT_X;
const ROWS_Y: f32 = PAD + 56.0;
const ROW: f32 = 70.0;
pub const ROWS: usize = 3;
/// Messages and settings share this area.
const LIST: Rect = Rect::new(RIGHT_X, ROWS_Y, RIGHT_W, 3.0 * ROW + 2.0 * 12.0);

const LOW: Rgba = [0xff, 0xb4, 0x54, 255];
const FAINT: Rgba = [0xb4, 0xb7, 0xbc, 255];
const DARK: Rgba = [0x12, 0x13, 0x16, 255];
const FACES: [Rgba; 5] =
    [[0xff, 0xc2, 0xae, 255], [0xa9, 0xdc, 0xf5, 255], [0xf1, 0xdd, 0x9a, 255], [0xc9, 0xe6, 0xb5, 255], [0xe3, 0xc6, 0xf2, 255]];

const SOUND: &str = "M6 9h3l5-4v14l-5-4H6zM18 9a4.5 4.5 0 0 1 0 6";
const MUTED: &str = "M6 9h3l5-4v14l-5-4H6zM18 9l4 6M22 9l-4 6";
const KEYBOARD: &str = "M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M8 14h8";
const BACK: &str = "M18 6v12L9 12zM6 6v12";
const SKIP: &str = "M6 6v12l9-6zM18 6v12";
const PLAY: &str = "M8 5v14l11-7z";
const PAUSE: &str = "M8.5 5v14M15.5 5v14";
const NOTE: &str = "M9 18V5l10-2v13M9 18a2.7 2.7 0 1 1-5.4 0a2.7 2.7 0 1 1 5.4 0M19 16a2.7 2.7 0 1 1-5.4 0a2.7 2.7 0 1 1 5.4 0";
const BUBBLE: &str = "M4 5h16v11h-9l-4 4v-4H4zM8 9h8M8 12h5";
const PASTE: &str = "M8 5H5v16h14V5h-3M8 3h8v4H8zM12 11v6M9 14.5l3 3l3-3";
const BOLT: &str = "M13 3L6 13h5l-1 8l7-10h-5z";

pub const PIXELS: (u32, u32) = (((SIZE.0 + 2.0 * EDGE) * S) as u32, ((STRIP.y + STRIP.h + 2.0 * EDGE) * S) as u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Switches between 12 and 24 hours.
    Clock,
    Mute,
    Settings,
    /// A visible message, counted from the top.
    Open(usize),
    Close,
    /// Opens Windows' page for notification access.
    Allow,
    Hand(usize),
    Always(bool),
    Reset,
    Media(Press),
    /// Shows the song in VRChat's chatbox.
    Share,
    AddScreen,
    Keyboard,
    Paste,
    LockAll,
    HideAll,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub label: String,
    pub percent: u32,
    pub charging: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub from: String,
    pub text: String,
    pub age: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Side {
    Messages { rows: Vec<Row>, above: bool, below: bool },
    Message(Row),
    /// How pasting into the game went.
    Paste(&'static str),
    Settings { hand: usize, always: bool },
}

/// Everything visible. Equal views give equal pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub time: String,
    /// "AM" or "PM", or empty.
    pub half: &'static str,
    pub date: String,
    pub bars: Vec<Bar>,
    pub access: Access,
    pub muted: bool,
    pub side: Side,
    pub status: Status,
    pub song: Option<Song>,
    /// The song goes to VRChat's chatbox.
    pub share: bool,
    /// VRChat was asked and is not listening.
    pub unheard: bool,
    pub accent: [u8; 3],
    pub hover: [Option<Act>; 2],
    pub pressed: [Option<Act>; 2],
}

/// From design units to picture pixels.
fn px(r: Rect) -> Rect {
    Rect::new((r.x + EDGE) * S, (r.y + EDGE) * S, r.w * S, r.h * S)
}

fn at(x: f32, y: f32) -> (f32, f32) {
    ((x + EDGE) * S, (y + EDGE) * S)
}

fn row(i: usize) -> Rect {
    Rect::new(RIGHT_X, ROWS_Y + i as f32 * (ROW + 12.0), RIGHT_W, ROW)
}

/// The big keys along the bottom, from the left.
const KEYS: [Act; 5] = [Act::AddScreen, Act::Keyboard, Act::Paste, Act::LockAll, Act::HideAll];

fn key_rect(i: usize) -> Rect {
    let w = (SIZE.0 - 2.0 * PAD - 4.0 * 14.0) / 5.0;
    Rect::new(PAD + i as f32 * (w + 14.0), SIZE.1 - PAD - 84.0, w, 84.0)
}

const HEAD_RIGHT: Rect = Rect::new(RIGHT_X + RIGHT_W - 44.0, PAD, 44.0, 44.0);

fn targets(v: &View) -> Vec<(Act, Rect)> {
    let mut t = vec![
        (Act::Clock, Rect::new(PAD, PAD, LEFT, 137.0)),
        (Act::Mute, HEAD_RIGHT),
        (Act::Settings, HEAD_RIGHT.shift(-56.0, 0.0)),
    ];
    match &v.side {
        Side::Messages { rows, .. } if rows.is_empty() && v.access == Access::Denied => t.push((Act::Allow, LIST)),
        Side::Messages { rows, .. } => t.extend((0..rows.len()).map(|i| (Act::Open(i), row(i)))),
        Side::Message(_) => t.push((Act::Close, LIST)),
        Side::Paste(_) => {}
        Side::Settings { .. } => {
            let half = |r: Rect, i: usize| Rect::new(r.x + r.w - 208.0 + i as f32 * 100.0, r.y + 13.0, 100.0, 44.0);
            t.extend([0, 1].map(|i| (Act::Hand(i), half(row(0), i))));
            t.extend([false, true].map(|on| (Act::Always(on), half(row(1), on as usize))));
            t.push((Act::Reset, row(2)));
        }
    }
    if let Some(s) = &v.song {
        let y = STRIP.y + 14.0;
        let button = |right: f32| Rect::new(STRIP.w - right, y, 56.0, 56.0);
        if s.can_go_back {
            t.push((Act::Media(Press::Previous), button(276.0)));
        }
        t.push((Act::Media(Press::Toggle), button(212.0)));
        if s.can_skip {
            t.push((Act::Media(Press::Next), button(148.0)));
        }
        t.push((Act::Share, button(76.0)));
    }
    t.extend(KEYS.iter().enumerate().map(|(i, a)| (*a, key_rect(i))));
    t
}

/// What is under a point of the picture.
pub fn hit(v: &View, x: f32, y: f32) -> Option<Act> {
    targets(v).into_iter().find(|(_, r)| px(*r).contains(x, y)).map(|(a, _)| a)
}

/// The panel's own frame, which carries it when dragged.
pub fn is_frame(v: &View, x: f32, y: f32) -> bool {
    let on = px(Rect::new(0.0, 0.0, SIZE.0, SIZE.1)).contains(x, y) || v.song.is_some() && px(STRIP).contains(x, y);
    on && hit(v, x, y).is_none()
}

/// Breaks text into lines, between words where it can.
fn wrap(face: Face, size: f32, width: f32, most: usize, text: &str) -> Vec<String> {
    let fits = |s: &str| Canvas::text_width(face, size, s) <= width;
    let mut lines = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if lines.len() + 1 == most || fits(rest) {
            lines.push(Canvas::fit(face, size, width, rest));
            break;
        }
        let mut end = 0;
        let mut space = None;
        for (i, ch) in rest.char_indices() {
            let next = i + ch.len_utf8();
            // Always take one letter, however narrow the line.
            if end > 0 && !fits(rest[..next].trim_end()) {
                break;
            }
            if ch.is_whitespace() {
                space = Some(i);
            }
            end = next;
        }
        let cut = space.filter(|i| *i > 0).unwrap_or(end);
        lines.push(rest[..cut].trim_end().to_string());
        rest = rest[cut..].trim_start();
    }
    lines
}

fn face_of(name: &str) -> (Rgba, String) {
    let sum = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let first = name.chars().find(|c| c.is_alphanumeric()).or(name.chars().next()).unwrap_or('?');
    (FACES[sum as usize % FACES.len()], first.to_uppercase().collect())
}

struct Pen<'a> {
    c: Canvas,
    v: &'a View,
}

impl Pen<'_> {
    fn text(&mut self, face: Face, size: f32, x: f32, y: f32, ink: Rgba, text: &str) -> f32 {
        self.c.text(face, size * S, at(x, y), ink, text) / S - EDGE
    }

    fn text_right(&mut self, face: Face, size: f32, x: f32, y: f32, ink: Rgba, text: &str) -> f32 {
        let w = Canvas::text_width(face, size * S, text) / S;
        self.text(face, size, x - w, y, ink, text);
        w
    }

    fn icon(&mut self, path: &str, x: f32, y: f32, size: f32, ink: Rgba) {
        self.c.icon(path, at(x, y), size * S, ink);
    }

    fn hover(&self, a: Act) -> bool {
        self.v.hover.contains(&Some(a)) || self.v.pressed.contains(&Some(a))
    }

    fn card(&mut self, r: Rect, a: Option<Act>) {
        let light = if a.is_some_and(|a| self.hover(a)) { 34 } else { 15 };
        self.c.flat(px(r), 20.0 * S, [255, 255, 255, light]);
    }

    fn meter(&mut self, r: Rect, b: &Bar) {
        self.c.well(px(r), r.h / 2.0 * S);
        let low = b.percent <= 20 && !b.charging;
        let [cr, cg, cb] = self.v.accent;
        let color = if low { LOW } else { [cr, cg, cb, 255] };
        let w = (r.w * b.percent as f32 / 100.0).clamp(r.h, r.w);
        self.c.pill(px(Rect { w, ..r }), [color[0], color[1], color[2]]);
    }

    fn clock(&mut self) {
        let v = self.v;
        let ink = INK;
        let mut x = PAD - 4.0;
        for ch in v.time.chars() {
            x = self.text(Face::Title(300.0), 104.0, x, PAD + 52.0, ink, &ch.to_string()) - 5.0;
        }
        self.text(Face::Body(500.0), 26.0, x + 16.0, PAD + 80.0, SOFT, v.half);
        self.text(Face::Body(400.0), 21.0, PAD, PAD + 125.0, SOFT, &v.date);
    }

    fn batteries(&mut self) {
        let v = self.v;
        let top = PAD + 159.0;
        if v.bars.is_empty() {
            for (i, l) in ["Turn on a controller or tracker", "to see its battery here."].iter().enumerate() {
                self.text(Face::Body(400.0), 18.0, PAD, top + 14.0 + i as f32 * 27.0, FAINT, l);
            }
            return;
        }
        if v.bars.len() <= 5 {
            for (i, b) in v.bars.iter().enumerate() {
                let y = top + 11.0 + i as f32 * 35.0;
                let label = Canvas::fit(Face::Body(400.0), 18.0 * S, 116.0 * S, &b.label);
                self.text(Face::Body(400.0), 18.0, PAD, y, SOFT, &label);
                self.meter(Rect::new(PAD + 132.0, y - 6.0, 174.0, 12.0), b);
                self.text_right(Face::Body(600.0), 18.0, PAD + LEFT, y, INK, &format!("{}%", b.percent));
                if b.charging {
                    self.icon(BOLT, PAD + 319.0, y, 18.0, INK);
                }
            }
            return;
        }
        // Full body tracking: two columns of smaller meters.
        let per = v.bars.len().div_ceil(2);
        let w = (LEFT - 28.0) / 2.0;
        for (i, b) in v.bars.iter().enumerate() {
            let x = PAD + (i / per) as f32 * (w + 28.0);
            let y = top + 6.0 + (i % per) as f32 * 28.0;
            let label = Canvas::fit(Face::Body(400.0), 15.5 * S, (w - 62.0) * S, &b.label);
            self.text(Face::Body(400.0), 15.5, x, y, SOFT, &label);
            let tw = self.text_right(Face::Body(600.0), 15.5, x + w, y, INK, &format!("{}%", b.percent));
            if b.charging {
                self.icon(BOLT, x + w - tw - 10.0, y, 15.0, INK);
            }
            self.meter(Rect::new(x, y + 10.5, w, 6.0), b);
        }
    }

    fn round_button(&mut self, r: Rect, a: Act, icon: &str, on: bool) {
        let (x, y) = r.center();
        let light = if on || self.hover(a) { 52 } else { 20 };
        self.c.circle(at(x, y).0, at(x, y).1, 22.0 * S, [255, 255, 255, light]);
        self.icon(icon, x, y, 22.0, INK);
    }

    fn message(&mut self, r: Rect, m: &Row, a: Act) {
        self.card(r, Some(a));
        let (color, letter) = face_of(&m.from);
        let (cx, cy) = (r.x + 14.0 + 23.0, r.y + 35.0);
        self.c.circle(at(cx, cy).0, at(cx, cy).1, 23.0 * S, color);
        self.c.text_centered(Face::Body(700.0), 19.0 * S, at(cx, cy), DARK, &letter);
        let x = r.x + 74.0;
        let room = r.x + r.w - 14.0 - x;
        let top = r.y + 23.0;
        let aw = self.text_right(Face::Body(400.0), 16.0, x + room, top, FAINT, &m.age);
        let from = Canvas::fit(Face::Body(600.0), 18.0 * S, (room - aw - 10.0) * S, &m.from);
        self.text(Face::Body(600.0), 18.0, x, top, INK, &from);
        if matches!(self.v.side, Side::Message(_)) {
            for (i, l) in wrap(Face::Body(400.0), 18.0 * S, (r.w - 36.0) * S, 6, &m.text).iter().enumerate() {
                self.text(Face::Body(400.0), 18.0, r.x + 18.0, r.y + 84.0 + i as f32 * 26.0, SOFT, l);
            }
            self.text(Face::Body(400.0), 15.0, x, r.y + 47.0, FAINT, "Press to go back");
        } else {
            let line = Canvas::fit(Face::Body(400.0), 18.0 * S, room * S, &m.text);
            self.text(Face::Body(400.0), 18.0, x, r.y + 47.0, SOFT, &line);
        }
    }

    fn note(&mut self, title: &str, text: &str, a: Option<Act>) {
        self.card(LIST, a);
        let x = LIST.x + 24.0;
        self.text(Face::Body(600.0), 20.0, x, LIST.y + 38.0, INK, title);
        for (i, l) in wrap(Face::Body(400.0), 18.0 * S, (LIST.w - 48.0) * S, 6, text).iter().enumerate() {
            self.text(Face::Body(400.0), 18.0, x, LIST.y + 76.0 + i as f32 * 27.0, SOFT, l);
        }
    }

    /// Nothing to list. No card and no name, so it cannot pass for a message.
    fn empty(&mut self) {
        let (x, y) = LIST.center();
        self.icon(BUBBLE, x, y - 44.0, 40.0, [255, 255, 255, 90]);
        self.c.text_centered(Face::Body(600.0), 19.0 * S, at(x, y + 8.0), SOFT, "No new messages");
        self.c.text_centered(Face::Body(400.0), 16.0 * S, at(x, y + 38.0), FAINT, "They show here when Discord notifies you");
    }

    fn side(&mut self) {
        let v = self.v;
        let open = matches!(v.side, Side::Settings { .. });
        let title = if open { "Wrist menu" } else { "Discord" };
        self.text(Face::Body(600.0), 21.0, RIGHT_X, PAD + 22.0, INK, title);
        self.round_button(HEAD_RIGHT, Act::Mute, if v.muted { MUTED } else { SOUND }, v.muted);
        self.round_button(HEAD_RIGHT.shift(-56.0, 0.0), Act::Settings, if open { icon::CLOSE } else { icon::SLIDERS }, open);
        match &v.side {
            Side::Message(m) => self.message(LIST, m, Act::Close),
            Side::Paste(words) => self.note("Paste to game", words, None),
            Side::Messages { rows, .. } if rows.is_empty() => match v.access {
                Access::Denied => self.note(
                    "Windows is not sharing notifications",
                    "Press here to open the right page of Windows settings on your desktop, then let apps access your notifications.",
                    Some(Act::Allow),
                ),
                Access::Unavailable => self.note("Notifications are not available", "Windows did not answer. The app keeps trying.", None),
                _ => self.empty(),
            },
            Side::Messages { rows, above, below } => {
                for (i, m) in rows.iter().enumerate() {
                    self.message(row(i), m, Act::Open(i));
                }
                // A hint of more, in the gaps the design leaves anyway.
                let x = LIST.x + LIST.w / 2.0;
                for (on, y) in [(*above, LIST.y - 7.0), (*below, LIST.y + LIST.h + 9.0)] {
                    if on {
                        self.c.flat(px(Rect::new(x - 22.0, y - 2.0, 44.0, 4.0)), 2.0 * S, [255, 255, 255, 90]);
                    }
                }
            }
            Side::Settings { hand, always } => {
                let (hand, always) = (*hand, *always);
                for (i, label) in ["Worn on", "Shows"].iter().enumerate() {
                    let r = row(i);
                    self.card(r, None);
                    self.text(Face::Body(600.0), 18.0, r.x + 20.0, r.y + 35.0, INK, label);
                    self.c.well(px(Rect::new(r.x + r.w - 212.0, r.y + 9.0, 208.0, 52.0)), 18.0 * S);
                }
                for (a, r) in targets(v) {
                    let (on, label) = match a {
                        Act::Hand(i) => (i == hand, ["Left", "Right"][i]),
                        Act::Always(on) => (on == always, if on { "Always" } else { "On look" }),
                        _ => continue,
                    };
                    if on {
                        self.c.flat(px(r), 14.0 * S, INK);
                    } else if self.hover(a) {
                        self.c.flat(px(r), 14.0 * S, [255, 255, 255, 26]);
                    }
                    let (x, y) = r.center();
                    self.c.text_centered(Face::Body(600.0), 17.0 * S, at(x, y), if on { DARK } else { SOFT }, label);
                }
                let r = row(2);
                self.card(r, Some(Act::Reset));
                self.text(Face::Body(600.0), 18.0, r.x + 20.0, r.y + 23.0, INK, "Put it back on the wrist");
                self.text(Face::Body(400.0), 16.0, r.x + 20.0, r.y + 48.0, SOFT, "Grab it with the other hand to move it");
            }
        }
    }

    fn playing(&mut self) {
        let v = self.v;
        let Some(s) = &v.song else { return };
        let tile = Rect::new(STRIP.x + 14.0, STRIP.y + 14.0, 56.0, 56.0);
        match &s.cover {
            Some(c) => self.c.cover(px(tile), 16.0 * S, COVER, c),
            None => {
                self.c.well(px(tile), 16.0 * S);
                let (x, y) = tile.center();
                self.icon(NOTE, x, y, 26.0, SOFT);
            }
        }
        let x = tile.x + tile.w + 18.0;
        let room = STRIP.w - 292.0 - x;
        let title = Canvas::fit(Face::Body(600.0), 20.0 * S, room * S, &s.title);
        self.text(Face::Body(600.0), 20.0, x, STRIP.y + 30.0, INK, &title);
        // Pointing at the bubble explains it, where the artist was.
        let (line, ink) = match (self.hover(Act::Share), v.share) {
            (true, true) if v.unheard => ("VRChat isn't listening. Turn on OSC in its menu.", LOW),
            (true, true) => ("Showing the song in VRChat's chatbox", SOFT),
            (true, false) => ("Show the song in VRChat's chatbox", SOFT),
            _ => (s.artist.as_str(), SOFT),
        };
        let line = Canvas::fit(Face::Body(400.0), 17.0 * S, room * S, line);
        self.text(Face::Body(400.0), 17.0, x, STRIP.y + 57.0, ink, &line);
        for (a, r) in targets(v) {
            let (icon, size) = match a {
                Act::Media(Press::Previous) => (BACK, 24.0),
                Act::Media(Press::Next) => (SKIP, 24.0),
                Act::Media(Press::Toggle) => (if s.playing { PAUSE } else { PLAY }, 28.0),
                Act::Share => (BUBBLE, 25.0),
                _ => continue,
            };
            let key = self.key_look(a, a == Act::Share && v.share);
            let ink = if let Key::On(c) = key { ink_on(c) } else { INK };
            let at = self.c.key(px(r), 18.0 * S, key).center();
            self.c.icon(icon, at, size * S, ink);
        }
    }

    fn key_look(&self, a: Act, on: bool) -> Key {
        if self.v.pressed.contains(&Some(a)) {
            Key::Down
        } else if on {
            Key::On(self.v.accent)
        } else if self.v.hover.contains(&Some(a)) {
            Key::Hover
        } else {
            Key::Idle
        }
    }

    fn key(&mut self, i: usize) {
        let s = self.v.status;
        let a = KEYS[i];
        let (icon, label, on) = match a {
            Act::AddScreen => (icon::PLUS, "Add screen", false),
            Act::Keyboard => (KEYBOARD, "Keyboard", s.keyboard_open),
            Act::Paste => (PASTE, "Paste to game", false),
            Act::LockAll if s.all_locked => (icon::LOCK, "Unlock all", true),
            Act::LockAll => (icon::UNLOCK, "Lock all", false),
            Act::HideAll if s.all_hidden => (icon::SHOW, "Show all", true),
            _ => (icon::HIDE, "Hide all", false),
        };
        let key = self.key_look(a, on);
        let ink = if let Key::On(c) = key { ink_on(c) } else { INK };
        let (x, y) = self.c.key(px(key_rect(i)), 22.0 * S, key).center();
        self.c.icon(icon, (x, y - 14.0 * S), 26.0 * S, ink);
        self.c.text_centered(Face::Body(600.0), 17.0 * S, (x, y + 19.0 * S), ink, label);
    }
}

/// The parts of the picture that change independently, none over another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Clock,
    Batteries,
    Side,
    /// One of the big keys along the bottom, counted from the left.
    Key(usize),
    Strip,
}

impl Part {
    const ALL: [Part; 9] = [
        Part::Clock,
        Part::Batteries,
        Part::Side,
        Part::Key(0),
        Part::Key(1),
        Part::Key(2),
        Part::Key(3),
        Part::Key(4),
        Part::Strip,
    ];

    fn area(self) -> Rect {
        let (bars, keys, side) = (PAD + 146.0, SIZE.1 - PAD - 84.0 - 6.0, RIGHT_X - 12.0);
        match self {
            Part::Clock => Rect::new(0.0, 0.0, side, bars),
            Part::Batteries => Rect::new(0.0, bars, side, keys - bars),
            Part::Side => Rect::new(side, 0.0, SIZE.0 - side, keys),
            // Halfway to its neighbors, past the end of its shadow.
            Part::Key(i) => {
                let r = key_rect(i);
                Rect::new(r.x - 7.0, keys, r.w + 14.0, SIZE.1 - keys)
            }
            Part::Strip => STRIP,
        }
    }

    /// Where a button is drawn. The clock looks the same when pointed at.
    fn of(a: Act) -> Part {
        match a {
            Act::Clock => Part::Clock,
            Act::Media(_) | Act::Share => Part::Strip,
            Act::AddScreen | Act::Keyboard | Act::Paste | Act::LockAll | Act::HideAll => {
                Part::Key(KEYS.iter().position(|k| *k == a).unwrap_or(0))
            }
            Act::Mute | Act::Settings | Act::Open(_) | Act::Close | Act::Allow => Part::Side,
            Act::Hand(_) | Act::Always(_) | Act::Reset => Part::Side,
        }
    }

    /// Whether it looks the same in both views.
    fn same(self, a: &View, b: &View) -> bool {
        let touch = |v: &View| [v.hover, v.pressed].map(|t| t.map(|a| a.filter(|a| Part::of(*a) == self)));
        match self {
            Part::Clock => (&a.time, a.half, &a.date) == (&b.time, b.half, &b.date),
            Part::Batteries => a.bars == b.bars && a.accent == b.accent,
            Part::Side => (&a.side, a.access, a.muted) == (&b.side, b.access, b.muted) && touch(a) == touch(b),
            Part::Key(_) => (a.status, a.accent) == (b.status, b.accent) && touch(a) == touch(b),
            Part::Strip => {
                (&a.song, a.share, a.unheard, a.accent) == (&b.song, b.share, b.unheard, b.accent) && touch(a) == touch(b)
            }
        }
    }
}

/// Draws the menu, over and over. It keeps the last picture and only draws
/// the parts that changed: a whole one takes longer than a headset frame.
#[derive(Default)]
pub struct Board {
    last: Option<(View, Pixmap)>,
}

impl Board {
    /// None when it already looks like this.
    pub fn draw(&mut self, v: &View) -> Option<Pixmap> {
        if self.last.as_ref().is_some_and(|(old, _)| old == v) {
            return None;
        }
        let mut plates = vec![(px(Rect::new(0.0, 0.0, SIZE.0, SIZE.1)), 44.0 * S, true)];
        if v.song.is_some() {
            plates.push((px(STRIP), 30.0 * S, true));
        }
        let empty = Canvas::kept_plates(PIXELS.0, PIXELS.1, &plates);
        // The strip coming or going changes what is behind it.
        let last = self.last.take().filter(|(old, _)| old.song.is_some() == v.song.is_some());
        let (old, c) = match last {
            Some((old, map)) => {
                let mut c = Canvas::over(map);
                Part::ALL.iter().filter(|p| !p.same(&old, v)).for_each(|p| c.restore(px(p.area()), &empty));
                (Some(old), c)
            }
            None => (None, Canvas::over(Pixmap::clone(&empty))),
        };
        let mut pen = Pen { c, v };
        for part in Part::ALL {
            if old.as_ref().is_some_and(|old| part.same(old, v)) {
                continue;
            }
            match part {
                Part::Clock => pen.clock(),
                Part::Batteries => pen.batteries(),
                Part::Side => pen.side(),
                Part::Key(i) => pen.key(i),
                Part::Strip => pen.playing(),
            }
        }
        let map = pen.c.finish();
        self.last = Some((v.clone(), map.clone()));
        Some(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_wrap_without_losing_words() {
        let face = Face::Body(400.0);
        let text = "we moved to the rooftop map, come over when you are done";
        let lines = wrap(face, 27.0, 300.0, 9, text);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), text);
        assert!(lines.iter().all(|l| Canvas::text_width(face, 27.0, l) <= 300.0));
        assert_eq!(wrap(face, 27.0, 300.0, 2, text).len(), 2);
        // One endless word, and a line too narrow for a single letter.
        assert_eq!(wrap(face, 27.0, 100.0, 99, &"w".repeat(40)).concat(), "w".repeat(40));
        assert_eq!(wrap(face, 27.0, 1.0, 99, "ab").concat(), "ab");
        assert!(wrap(face, 27.0, 100.0, 3, "").is_empty());
    }

    fn view() -> View {
        View {
            time: "12:58".into(),
            half: "PM",
            date: "Wednesday, September 30".into(),
            bars: Vec::new(),
            access: Access::Ready,
            muted: false,
            side: Side::Messages { rows: Vec::new(), above: false, below: false },
            status: Status::default(),
            song: None,
            share: false,
            unheard: false,
            accent: [255, 106, 69],
            hover: [None; 2],
            pressed: [None; 2],
        }
    }

    /// Redrawing only what changed must look like drawing everything, or old
    /// bits stay behind. Each step changes the view a little further.
    #[test]
    fn a_changed_part_looks_like_a_whole_new_picture() {
        let row = |from: &str| Row { from: from.into(), text: "we moved to the rooftop map, come over ".repeat(6), age: "59 min".into() };
        let bars = |n: usize| (0..n).map(|i| Bar { label: format!("A long tracker name {i}"), percent: 100 - 8 * i as u32, charging: i % 2 == 0 }).collect();
        let song = Song {
            title: "A song with a rather long title that needs cutting short".into(),
            artist: "Testers".into(),
            playing: true,
            can_skip: true,
            can_go_back: true,
            cover: None,
        };
        let rows = || Side::Messages { rows: vec![row("Mika"), row("Jules"), row("Ren")], above: true, below: true };
        let mut steps: Vec<Box<dyn Fn(&mut View)>> = vec![
            Box::new(move |v| v.bars = bars(5)),
            Box::new(move |v| v.side = rows()),
            Box::new(move |v| v.song = Some(song.clone())),
            Box::new(|v| (v.time, v.half) = ("1:07".into(), "AM")),
            Box::new(move |v| v.bars = bars(12)),
            Box::new(|v| v.status.keyboard_open = true),
            Box::new(|v| v.accent = [90, 160, 255]),
            Box::new(|v| (v.share, v.unheard) = (true, true)),
            Box::new(|v| v.muted = true),
            Box::new(move |v| v.side = Side::Message(row("Mika"))),
            Box::new(|v| v.side = Side::Settings { hand: 0, always: true }),
            Box::new(|v| v.song = None),
            Box::new(|v| v.side = Side::Paste("Pasted.")),
            Box::new(|v| (v.side, v.access) = (view().side, Access::Denied)),
        ];
        let mut v = view();
        let mut board = Board::default();
        board.draw(&v);
        let mut check = |v: &View, what: &str| {
            assert!(board.draw(v) == Board::default().draw(v), "{what}");
            assert!(board.draw(v).is_none(), "{what}");
        };
        for (i, step) in steps.drain(..).enumerate() {
            step(&mut v);
            check(&v, &format!("step {i}"));
            for (n, (a, _)) in targets(&v).into_iter().enumerate() {
                v.hover[1] = Some(a);
                v.pressed[1] = ((n + i) % 3 == 0).then_some(a);
                check(&v, &format!("step {i}, at {a:?}"));
            }
        }
    }
}
