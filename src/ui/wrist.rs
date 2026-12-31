//! Draws the wrist menu. Sizes are those of the approved design, times `S`.

use super::draw::*;
use super::theme::{Glass, Theme};
use crate::media::{Press, Song, COVER};
use crate::messages::{Access, Direct};
use crate::shortcuts::{Kind, Shortcut, KEYS as PICKS, MOST};
use crate::stats::Stats;
use crate::widget::{Bars, Edge, Status};
use tiny_skia::Pixmap;

/// Picture pixels for each unit of the design, so it stays sharp up close.
const S: f32 = 1.5;
/// Room around the panel for its shadow.
const EDGE: f32 = 14.0;
const PAD: f32 = 32.0;
const SIZE: (f32, f32) = (880.0, 493.0);
/// What hangs under the menu: the shortcuts, then what plays.
const STRIP: Rect = Rect::new(0.0, SIZE.1 + 14.0, SIZE.0, 84.0);
const STRIPS: f32 = 2.0;
const LEFT: f32 = 372.0;
const RIGHT_X: f32 = PAD + LEFT + 32.0;
const RIGHT_W: f32 = SIZE.0 - PAD - RIGHT_X;
const ROWS_Y: f32 = PAD + 56.0;
const ROW: f32 = 70.0;
pub const ROWS: usize = 3;
/// Messages and settings share this area.
const LIST: Rect = Rect::new(RIGHT_X, ROWS_Y, RIGHT_W, 3.0 * ROW + 2.0 * 12.0);

/// The button on an open message.
const REPLY: Rect = Rect::new(LIST.x + LIST.w - 14.0 - 104.0, LIST.y + 12.0, 104.0, 46.0);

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
const RECENTER: &str = "M12 5a7 7 0 1 0 0 14a7 7 0 1 0 0-14M12 2v5.5M12 16.5V22M2 12h5.5M16.5 12H22";
const PREVIOUS: &str = "M15 5l-7 7l7 7";
const MICROPHONE: &str = "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M4 4l16 16";
const HEADPHONES: &str = "M4 14v-2a8 8 0 0 1 16 0v2M4 14h3v6H4zM17 14h3v6h-3z";
const CLIP: &str = "M6 15.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5M18 15.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5M7.5 16L17 3.5M16.5 16L7 3.5";
const RECORD: &str = "M12 3.5a8.5 8.5 0 1 0 0 17a8.5 8.5 0 1 0 0-17M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6";
const VIDEO: &str = "M3 6h12v12H3zM15 10.5l6-3.5v10l-6-3.5";
const LAYERS: &str = "M12 3l9 5l-9 5l-9-5zM3 12.5l9 5l9-5M3 17l9 5l9-5";
const BOLT: &str = "M13 3L6 13h5l-1 8l7-10h-5z";

pub const PIXELS: (u32, u32) = (((SIZE.0 + 2.0 * EDGE) * S) as u32, ((SIZE.1 + STRIPS * (STRIP.h + 14.0) + 2.0 * EDGE) * S) as u32);

/// How wide the picture is in units of the design.
pub const UNITS: f32 = SIZE.0 + 2.0 * EDGE;

/// Where the menu's own edges are, in those units from the middle of the
/// picture: how far to each side, and how far up.
pub const EDGES: (f32, f32) = (SIZE.0 / 2.0, (SIZE.1 + STRIPS * (STRIP.h + 14.0)) / 2.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Switches between 12 and 24 hours.
    Clock,
    Mute,
    Settings,
    /// A visible message, counted from the top.
    Open(usize),
    Close,
    /// Writes back to whoever sent the message that is open.
    Reply,
    /// Opens Windows' page for notification access.
    Allow,
    Turn(Tab),
    Hand(usize),
    Always(bool),
    /// Shows or hides the PC's load.
    Stats,
    Reset,
    /// Shows or hides the drag bar of this menu.
    MenuBar,
    /// The same for screens, the keyboard and other menus.
    WindowBars,
    /// Where the bar of this menu is, and where the others are.
    PlaceBar(Edge),
    PlaceWindowBars(Edge),
    /// How new messages make themselves felt.
    Cue(Cue),
    /// Lists every app's notifications, or only Discord's.
    AllApps,
    /// Connects to the Discord app itself, or stops that.
    Direct,
    /// One of the apps on this page of the list.
    App(usize),
    MoreApps,
    /// Presses a shortcut's keys.
    Fire(usize),
    /// Changes a shortcut. The number after the last one makes a new one.
    Edit(usize),
    /// What the shortcut is for: the next one, or the one before.
    Kind(isize),
    /// Ctrl, Shift, Alt or Windows.
    Mod(usize),
    /// A key from `shortcuts::KEYS`.
    Pick(usize),
    Remove,
    Done,
    Media(Press),
    /// Shows the song in VRChat's chatbox.
    Share,
    /// Shows the panel of windows beside the menu.
    Windows,
    Keyboard,
    Paste,
    Recenter,
    LockAll,
    HideAll,
    /// Recenters whenever everything is shown again.
    AutoRecenter,
    /// The slider that steadies the pointer.
    Smooth,
}

/// What the controller does for a new message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Melody,
    Buzz,
    Off,
}

impl Cue {
    /// The choices, where only some controllers can play a melody.
    fn all(sings: bool) -> &'static [Cue] {
        &[Cue::Melody, Cue::Buzz, Cue::Off][!sings as usize..]
    }

    fn name(self) -> &'static str {
        match self {
            Cue::Melody => "Melody",
            Cue::Buzz => "Buzz",
            Cue::Off => "Off",
        }
    }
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
    /// It can be answered.
    pub reply: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Side {
    Messages { rows: Vec<Row>, above: bool, below: bool },
    Message(Row),
    /// How pasting into the game went.
    Paste(&'static str),
    Settings(Page),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Menu,
    Bars,
    Alerts,
    Shortcuts,
}

/// The settings, by tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Menu { hand: usize, always: bool },
    /// `edge` is where the bar of this menu is.
    Bars { bars: Bars, edge: Edge },
    /// Some of the apps, and whether each may notify. `more` leads to the rest.
    /// `sings` is whether the controller can play a melody.
    Alerts { cue: Cue, sings: bool, all: bool, direct: (bool, Direct), apps: Vec<(String, bool)>, more: bool },
    Shortcuts,
}

impl Page {
    fn tab(&self) -> Tab {
        match self {
            Page::Menu { .. } => Tab::Menu,
            Page::Bars { .. } => Tab::Bars,
            Page::Alerts { .. } => Tab::Alerts,
            Page::Shortcuts => Tab::Shortcuts,
        }
    }
}

/// Apps on one page of the list, if they do not all fit.
pub const APPS: usize = 4;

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
    /// None while the PC's load is switched off.
    pub stats: Option<Stats>,
    /// Lists other apps too, not only Discord.
    pub others: bool,
    /// Discord does not tell about the chat that is open yet.
    pub unlearned: bool,
    pub side: Side,
    pub shortcuts: Vec<Shortcut>,
    /// The shortcut being changed, which takes the whole menu.
    pub editing: Option<usize>,
    pub status: Status,
    pub song: Option<Song>,
    /// The song goes to VRChat's chatbox.
    pub share: bool,
    /// VRChat was asked and is not listening.
    pub unheard: bool,
    /// Where the bar that drags the menu is, and whether it is pointed at or
    /// held.
    pub bar: Option<(Edge, bool)>,
    pub theme: Theme,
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

/// The rows of the menu's own settings, which reach down to the big keys.
fn line(i: usize) -> Rect {
    Rect::new(LIST.x, LIST.y + i as f32 * 56.0, LIST.w, 50.0)
}

/// The groove of the slider that steadies the pointer.
fn groove() -> Rect {
    let r = line(4);
    Rect::new(r.x + 180.0, r.y + r.h / 2.0 - 7.0, r.w - 256.0, 14.0)
}

/// Where the slider goes for a pointer at `x` in the picture, in steps of 5%.
pub fn slider_at(x: f32) -> f32 {
    let g = px(groove());
    (((x - g.x) / g.w).clamp(0.0, 1.0) * 20.0).round() / 20.0
}

/// The big keys along the bottom, from the left.
const KEYS: [Act; 6] = [Act::Windows, Act::Keyboard, Act::Paste, Act::Recenter, Act::LockAll, Act::HideAll];

fn key_rect(i: usize) -> Rect {
    let w = (SIZE.0 - 2.0 * PAD - 5.0 * 14.0) / 6.0;
    Rect::new(PAD + i as f32 * (w + 14.0), SIZE.1 - PAD - 84.0, w, 84.0)
}

/// Beside the time.
const STATS: Rect = Rect::new(PAD + LEFT - 104.0, PAD - 2.0, 104.0, 108.0);

/// How much of the menu's rim is kept free for its drag bar: along the top,
/// the bottom, and the sides.
const RIM: (f32, f32, f32) = (26.0, 18.0, 24.0);

/// The part of the rim where the bar is.
fn rim(edge: Edge) -> Rect {
    let long = 270.0;
    let (x, y) = ((SIZE.0 - long) / 2.0, (SIZE.1 - long) / 2.0);
    match edge {
        Edge::Top => Rect::new(x, 0.0, long, RIM.0),
        Edge::Bottom => Rect::new(x, SIZE.1 - RIM.1, long, RIM.1),
        Edge::Left => Rect::new(0.0, y, RIM.2, long),
        Edge::Right => Rect::new(SIZE.0 - RIM.2, y, RIM.2, long),
    }
}

/// The bar itself, `long` along the edge.
fn bar_rect(edge: Edge, long: f32) -> Rect {
    let (x, y) = ((SIZE.0 - long) / 2.0, (SIZE.1 - long) / 2.0);
    match edge {
        Edge::Top => Rect::new(x, 11.0, long, 9.0),
        Edge::Bottom => Rect::new(x, SIZE.1 - 17.0, long, 9.0),
        Edge::Left => Rect::new(11.0, y, 9.0, long),
        Edge::Right => Rect::new(SIZE.0 - 20.0, y, 9.0, long),
    }
}

const CUE: f32 = 82.0;

const HEAD_RIGHT: Rect = Rect::new(RIGHT_X + RIGHT_W - 44.0, PAD, 44.0, 44.0);

fn half(i: usize, y: f32, h: f32) -> Rect {
    let w = (RIGHT_W - 12.0) / 2.0;
    Rect::new(RIGHT_X + (i % 2) as f32 * (w + 12.0), y, w, h)
}

fn app_rect(i: usize) -> Rect {
    half(i, line(3 + i / 2).y, line(0).h)
}

/// A choice of what new messages do, counted from the right.
fn cue_rect(i: usize) -> Rect {
    let r = line(0);
    Rect::new(r.x + r.w - 8.0 - (i + 1) as f32 * CUE, r.y + 5.0, CUE, 40.0)
}

/// Where a shortcut is listed in the settings.
fn slot(i: usize) -> Rect {
    half(i, row(i / 2).y, ROW)
}

fn shortcuts_strip(v: &View) -> Option<Rect> {
    let n = v.shortcuts.len().min(MOST);
    (n > 0 && v.editing.is_none()).then(|| Rect::new(0.0, STRIP.y, 28.0 + n as f32 * FIRE + (n - 1) as f32 * 10.0, STRIP.h))
}

fn song_strip(v: &View) -> Option<Rect> {
    let down = if v.shortcuts.is_empty() { 0.0 } else { STRIP.h + 14.0 };
    v.song.as_ref().map(|_| STRIP.shift(0.0, down))
}

/// The width of a shortcut's button.
const FIRE: f32 = 132.0;

fn fire_rect(i: usize) -> Rect {
    Rect::new(14.0 + i as f32 * (FIRE + 10.0), STRIP.y + 14.0, FIRE, 56.0)
}

/// Keys to choose from, 13 to a row, across the menu.
fn pick_rect(i: usize) -> Rect {
    let step = (SIZE.0 - 2.0 * PAD + 6.0) / 13.0;
    Rect::new(PAD + (i % 13) as f32 * step, PAD + 64.0 + (i / 13) as f32 * 46.0, step - 6.0, 40.0)
}

const EDIT_NAME: Rect = Rect::new(PAD + 52.0, PAD, 176.0, 48.0);
const EDIT_HELP: Rect = Rect::new(PAD, 382.0, 560.0, 84.0);

/// The buttons around the keys while a shortcut is changed.
fn edit_targets() -> Vec<(Act, Rect)> {
    let side = |x: f32| Rect::new(x, PAD, 44.0, 48.0);
    let mut t = vec![(Act::Kind(-1), side(PAD)), (Act::Kind(1), side(EDIT_NAME.x + EDIT_NAME.w + 8.0))];
    t.extend((0..4).map(|i| (Act::Mod(i), Rect::new(PAD + 306.0 + i as f32 * 94.0, PAD, 86.0, 48.0))));
    t.push((Act::Done, Rect::new(SIZE.0 - PAD - 110.0, PAD, 110.0, 48.0)));
    let low = |right: f32| Rect::new(SIZE.0 - PAD - right, 392.0, 110.0, 60.0);
    t.extend([(Act::Remove, low(230.0)), (Act::Fire(0), low(110.0))]);
    t
}

fn targets(v: &View) -> Vec<(Act, Rect)> {
    let mut t = Vec::new();
    if let Some(n) = v.editing {
        t.extend(edit_targets().into_iter().map(|(a, r)| (if a == Act::Fire(0) { Act::Fire(n) } else { a }, r)));
        t.extend((0..PICKS.len()).map(|i| (Act::Pick(i), pick_rect(i))));
    } else {
        t.extend([
            (Act::Clock, Rect::new(PAD, PAD, LEFT, 137.0)),
            (Act::Mute, HEAD_RIGHT),
            (Act::Settings, HEAD_RIGHT.shift(-56.0, 0.0)),
        ]);
        side_targets(v, &mut t);
        t.extend(KEYS.iter().enumerate().map(|(i, a)| (*a, key_rect(i))));
        t.extend((0..v.shortcuts.len()).map(|i| (Act::Fire(i), fire_rect(i))));
    }
    if let (Some(s), Some(strip)) = (&v.song, song_strip(v)) {
        let button = |right: f32| Rect::new(strip.w - right, strip.y + 14.0, 56.0, 56.0);
        if s.can_go_back {
            t.push((Act::Media(Press::Previous), button(276.0)));
        }
        t.push((Act::Media(Press::Toggle), button(212.0)));
        if s.can_skip {
            t.push((Act::Media(Press::Next), button(148.0)));
        }
        t.push((Act::Share, button(76.0)));
    }
    t
}

fn side_targets(v: &View, t: &mut Vec<(Act, Rect)>) {
    let page = match &v.side {
        Side::Messages { rows, .. } if rows.is_empty() && v.access == Access::Denied => return t.push((Act::Allow, LIST)),
        Side::Messages { rows, .. } => return t.extend((0..rows.len()).map(|i| (Act::Open(i), row(i)))),
        Side::Message(m) => {
            if m.reply {
                t.push((Act::Reply, REPLY));
            }
            return t.push((Act::Close, LIST));
        }
        Side::Paste(_) => return,
        Side::Settings(page) => page,
    };
    let mut x = RIGHT_X + 4.0;
    for (tab, w) in [(Tab::Menu, 63.0), (Tab::Bars, 57.0), (Tab::Alerts, 71.0), (Tab::Shortcuts, 103.0)] {
        t.push((Act::Turn(tab), Rect::new(x, PAD + 4.0, w, 36.0)));
        x += w;
    }
    match page {
        Page::Menu { .. } => {
            let choice = |r: Rect, i: usize| Rect::new(r.x + r.w - 208.0 + i as f32 * 100.0, r.y + 5.0, 100.0, 40.0);
            t.extend([0, 1].map(|i| (Act::Hand(i), choice(line(0), i))));
            t.extend([false, true].map(|on| (Act::Always(on), choice(line(1), on as usize))));
            let pair = |i: usize, n: usize| half(i, line(n).y, line(n).h);
            t.push((Act::AutoRecenter, line(2)));
            t.extend([(Act::Stats, pair(0, 3)), (Act::Reset, pair(1, 3)), (Act::Smooth, line(4))]);
        }
        Page::Bars { .. } => {
            let place = |i: usize, n: usize| Rect::new(RIGHT_X + 4.0 + i as f32 * (RIGHT_W - 8.0) / 4.0, line(n).y + 5.0, (RIGHT_W - 8.0) / 4.0, 40.0);
            t.extend([(Act::MenuBar, line(0)), (Act::WindowBars, line(2))]);
            t.extend((0..4).map(|i| (Act::PlaceBar(Edge::ALL[i]), place(i, 1))));
            t.extend((0..4).map(|i| (Act::PlaceWindowBars(Edge::ALL[i]), place(i, 3))));
        }
        Page::Alerts { sings, apps, more, .. } => {
            let cues = Cue::all(*sings);
            t.extend(cues.iter().enumerate().map(|(i, c)| (Act::Cue(*c), cue_rect(cues.len() - 1 - i))));
            t.extend([(Act::AllApps, line(1)), (Act::Direct, line(2))]);
            t.extend((0..apps.len()).map(|i| (Act::App(i), app_rect(i))));
            if *more {
                t.push((Act::MoreApps, app_rect(APPS - 1)));
            }
        }
        Page::Shortcuts => t.extend((0..(v.shortcuts.len() + 1).min(MOST)).map(|i| (Act::Edit(i), slot(i)))),
    }
}

/// How it goes with the connection to Discord, in a few words.
fn connection(d: Direct) -> &'static str {
    match d {
        Direct::Off => "Connect to Discord",
        Direct::Asking => "Press Authorize in Discord",
        Direct::On => "Connected to Discord",
        Direct::Closed => "Waiting for the Discord app",
        Direct::Refused => "Ask for an invite first",
        Direct::Failed => "Discord said no, try again",
    }
}

/// What is under a point of the picture.
pub fn hit(v: &View, x: f32, y: f32) -> Option<Act> {
    targets(v).into_iter().find(|(_, r)| px(*r).contains(x, y)).map(|(a, _)| a)
}

/// Whether a point of the picture is on the bar, or near enough to take it.
pub fn on_bar(edge: Edge, x: f32, y: f32) -> bool {
    px(rim(edge)).contains(x, y)
}

/// The panel's own frame, which carries it when dragged.
pub fn is_frame(v: &View, x: f32, y: f32) -> bool {
    let menu = Some(Rect::new(0.0, 0.0, SIZE.0, SIZE.1));
    let on = [menu, shortcuts_strip(v), song_strip(v)].into_iter().flatten().any(|r| px(r).contains(x, y));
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

fn picture(k: Kind) -> &'static str {
    match k {
        Kind::Mute => MICROPHONE,
        Kind::Deafen => HEADPHONES,
        Kind::Clip => CLIP,
        Kind::Record => RECORD,
        Kind::Screenshot => icon::CAMERA,
        Kind::Camera => VIDEO,
        Kind::Music => NOTE,
        Kind::Scene => LAYERS,
        Kind::Keys => KEYBOARD,
    }
}

/// Whether a key is the one the shortcut being changed presses.
fn picked(v: &View, i: usize) -> bool {
    v.editing.and_then(|n| v.shortcuts.get(n)).is_some_and(|s| s.key == PICKS[i].0)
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
        let color = if low { LOW } else { with(self.v.theme.accent, 255) };
        let w = (r.w * b.percent as f32 / 100.0).clamp(r.h, r.w);
        self.c.pill(px(Rect { w, ..r }), [color[0], color[1], color[2]]);
    }

    fn bar(&mut self) {
        let Some((edge, live)) = self.v.bar else { return };
        self.c.pill(px(bar_rect(edge, if live { 182.0 } else { 150.0 })), self.v.theme.accent);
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

    fn stats(&mut self) {
        let Some(s) = self.v.stats else { return };
        let r = STATS;
        for (i, (label, value)) in [("CPU", s.cpu), ("GPU", s.gpu), ("VRAM", s.vram), ("RAM", s.ram)].into_iter().enumerate() {
            let y = r.y + 12.0 + i as f32 * 27.0;
            self.text(Face::Body(400.0), 15.0, r.x, y, SOFT, label);
            let words = value.map_or("\u{2013}".into(), |p| format!("{p}%"));
            self.text_right(Face::Body(600.0), 15.0, r.x + r.w, y, INK, &words);
            let line = Rect::new(r.x, y + 9.5, r.w, 4.0);
            self.c.flat(px(line), 2.0 * S, [255, 255, 255, 22]);
            if let Some(p) = value {
                let color = if p >= 95 { LOW } else { with(self.v.theme.accent, 255) };
                let w = (line.w * p as f32 / 100.0).clamp(line.h, line.w);
                self.c.flat(px(Rect { w, ..line }), 2.0 * S, color);
            }
        }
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
        let reply = m.reply && matches!(self.v.side, Side::Message(_));
        let room = if reply { REPLY.x } else { r.x + r.w } - 14.0 - x;
        let top = r.y + 23.0;
        let aw = self.text_right(Face::Body(400.0), 16.0, x + room, top, FAINT, &m.age);
        let from = Canvas::fit(Face::Body(600.0), 18.0 * S, (room - aw - 10.0) * S, &m.from);
        self.text(Face::Body(600.0), 18.0, x, top, INK, &from);
        if matches!(self.v.side, Side::Message(_)) {
            for (i, l) in wrap(Face::Body(400.0), 18.0 * S, (r.w - 36.0) * S, 6, &m.text).iter().enumerate() {
                self.text(Face::Body(400.0), 18.0, r.x + 18.0, r.y + 84.0 + i as f32 * 26.0, SOFT, l);
            }
            self.text(Face::Body(400.0), 15.0, x, r.y + 47.0, FAINT, "Press to go back");
            if reply {
                let light = if self.hover(Act::Reply) { 72 } else { 38 };
                self.c.flat(px(REPLY), 16.0 * S, [255, 255, 255, light]);
                let (x, y) = REPLY.center();
                self.c.text_centered(Face::Body(600.0), 18.0 * S, at(x, y), INK, "Reply");
            }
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
        let words = if self.v.unlearned {
            "Silent? Open another chat in Discord until one shows"
        } else if self.v.others { "They show here when an app notifies you" } else { "They show here when Discord notifies you" };
        self.icon(BUBBLE, x, y - 44.0, 40.0, [255, 255, 255, 90]);
        self.c.text_centered(Face::Body(600.0), 19.0 * S, at(x, y + 8.0), SOFT, "No new messages");
        self.c.text_centered(Face::Body(400.0), 16.0 * S, at(x, y + 38.0), FAINT, words);
    }

    fn side(&mut self) {
        let v = self.v;
        let open = matches!(v.side, Side::Settings(_));
        if !open {
            let title = if v.others { "Notifications" } else { "Discord" };
            self.text(Face::Body(600.0), 21.0, RIGHT_X, PAD + 22.0, INK, title);
        }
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
            Side::Settings(page) => self.settings(page),
        }
    }

    /// One of a few choices side by side, in a well of their own.
    fn option(&mut self, a: Act, r: Rect, on: bool, label: &str) {
        if on {
            self.c.flat(px(r), 14.0 * S, INK);
        } else if self.hover(a) {
            self.c.flat(px(r), 14.0 * S, [255, 255, 255, 26]);
        }
        let (x, y) = r.center();
        self.c.text_centered(Face::Body(600.0), 17.0 * S, at(x, y), if on { DARK } else { SOFT }, label);
    }

    /// A card that is switched on and off, with its state at the right.
    fn switch(&mut self, a: Act, r: Rect, on: bool, label: &str) {
        self.card(r, Some(a));
        let label = Canvas::fit(Face::Body(600.0), 17.0 * S, (r.w - 108.0) * S, label);
        self.text(Face::Body(600.0), 17.0, r.x + 18.0, r.y + r.h / 2.0, INK, &label);
        let (x, y) = at(r.x + r.w - 82.0, r.y + r.h / 2.0 - 20.0);
        self.c.switch(x, y, on, self.v.theme.accent);
    }

    fn settings(&mut self, page: &Page) {
        let v = self.v;
        self.c.well(px(Rect::new(RIGHT_X, PAD, 302.0, 44.0)), 18.0 * S);
        match page {
            Page::Menu { .. } => {
                for (i, label) in ["Worn on", "Shows"].iter().enumerate() {
                    let r = line(i);
                    self.card(r, None);
                    self.text(Face::Body(600.0), 17.0, r.x + 18.0, r.y + r.h / 2.0, INK, label);
                    self.c.well(px(Rect::new(r.x + r.w - 212.0, r.y + 1.0, 208.0, 48.0)), 18.0 * S);
                }
            }
            Page::Bars { .. } => {
                for i in [1, 3] {
                    self.c.well(px(Rect::new(RIGHT_X, line(i).y + 1.0, RIGHT_W, 48.0)), 18.0 * S);
                }
                let words = ["Each window can have its own place in its settings.", "The grip moves everything, with or without a bar."];
                for (i, l) in words.iter().enumerate() {
                    self.text(Face::Body(400.0), 15.0, RIGHT_X + 4.0, line(4).y + 14.0 + i as f32 * 22.0, SOFT, l);
                }
            }
            Page::Alerts { sings, .. } => {
                let r = line(0);
                self.card(r, None);
                self.text(Face::Body(600.0), 17.0, r.x + 18.0, r.y + r.h / 2.0, INK, "New message");
                let w = Cue::all(*sings).len() as f32 * CUE + 8.0;
                self.c.well(px(Rect::new(r.x + r.w - 4.0 - w, r.y + 1.0, w, 48.0)), 18.0 * S);
            }
            Page::Shortcuts if v.shortcuts.is_empty() => {
                let lines = ["Buttons that press keys for you, such as", "muting yourself in Discord. They hang", "under this menu."];
                for (i, l) in lines.iter().enumerate() {
                    self.text(Face::Body(400.0), 18.0, RIGHT_X + 4.0, row(1).y + 20.0 + i as f32 * 27.0, SOFT, l);
                }
            }
            _ => {}
        }
        let mut all = Vec::new();
        side_targets(v, &mut all);
        for (a, r) in all {
            match (a, page) {
                (Act::Turn(t), _) => self.option(a, r, t == page.tab(), ["Menu", "Bars", "Alerts", "Shortcuts"][t as usize]),
                (Act::Hand(i), Page::Menu { hand, .. }) => self.option(a, r, i == *hand, ["Left", "Right"][i]),
                (Act::Always(on), Page::Menu { always, .. }) => self.option(a, r, on == *always, if on { "Always" } else { "On look" }),
                (Act::AutoRecenter, _) => self.switch(a, r, v.status.auto_recenter, "Recenter when shown again"),
                (Act::Smooth, _) => {
                    self.card(r, Some(a));
                    let y = r.y + r.h / 2.0;
                    let at = v.status.smoothing;
                    self.text(Face::Body(600.0), 17.0, r.x + 18.0, y, INK, "Pointer smoothing");
                    let g = groove();
                    self.c.well(px(g), 7.0 * S);
                    if at > 0.0 {
                        self.c.pill(px(Rect::new(g.x, g.y, (g.w * at).max(g.h), g.h)), v.theme.accent);
                    }
                    let (x, mid) = self::at(g.x + g.w * at, y);
                    self.c.knob(x, mid, if self.hover(a) { 16.0 } else { 14.0 } * S);
                    let words = if at == 0.0 { "Off".into() } else { format!("{:.0}%", at * 100.0) };
                    let w = Canvas::text_width(Face::Body(600.0), 16.0 * S, &words) / S;
                    self.text(Face::Body(600.0), 16.0, r.x + r.w - 18.0 - w, y, SOFT, &words);
                }
                (Act::Stats, _) => self.switch(a, r, v.stats.is_some(), "PC stats"),
                (Act::Reset, _) => {
                    self.card(r, Some(a));
                    self.text(Face::Body(600.0), 17.0, r.x + 18.0, r.y + 16.0, INK, "Put it back");
                    self.text(Face::Body(400.0), 15.0, r.x + 18.0, r.y + 35.0, SOFT, "Undoes moving the menu");
                }
                (Act::MenuBar, Page::Bars { bars, .. }) => self.switch(a, r, bars.wrist, "Drag bar on this menu"),
                (Act::WindowBars, Page::Bars { bars, .. }) => self.switch(a, r, bars.windows, "Drag bars on other windows"),
                (Act::PlaceBar(e), Page::Bars { edge, .. }) => self.option(a, r, e == *edge, e.name()),
                (Act::PlaceWindowBars(e), Page::Bars { bars, .. }) => self.option(a, r, e == bars.edge, e.name()),
                (Act::Cue(c), Page::Alerts { cue, .. }) => self.option(a, r, c == *cue, c.name()),
                (Act::AllApps, Page::Alerts { all, .. }) => self.switch(a, r, *all, "All apps, not only Discord"),
                (Act::Direct, Page::Alerts { direct: (on, state), .. }) => self.switch(a, r, *on, connection(*state)),
                (Act::App(i), Page::Alerts { apps, .. }) => {
                    let (name, on) = &apps[i];
                    self.card(r, Some(a));
                    let y = r.y + r.h / 2.0;
                    let ink = if *on { INK } else { FAINT };
                    let name = Canvas::fit(Face::Body(600.0), 17.0 * S, (r.w - 70.0) * S, name);
                    self.text(Face::Body(600.0), 17.0, r.x + 18.0, y, ink, &name);
                    let x = r.x + r.w - 28.0;
                    let mark = if *on { with(self.v.theme.accent, 255) } else { [255, 255, 255, 22] };
                    self.c.circle(at(x, y).0, at(x, y).1, 13.0 * S, mark);
                    if *on {
                        self.icon(icon::CHECK, x, y, 18.0, ink_on(v.theme.accent));
                    }
                }
                (Act::MoreApps, _) => {
                    self.card(r, Some(a));
                    self.text(Face::Body(600.0), 17.0, r.x + 18.0, r.y + r.h / 2.0, SOFT, "More apps");
                    self.icon(icon::NEXT, r.x + r.w - 28.0, r.y + r.h / 2.0, 20.0, SOFT);
                }
                (Act::Edit(i), _) => {
                    self.card(r, Some(a));
                    let y = r.y + r.h / 2.0;
                    let Some(s) = v.shortcuts.get(i) else {
                        self.icon(icon::PLUS, r.x + 32.0, y, 24.0, INK);
                        self.text(Face::Body(600.0), 17.0, r.x + 58.0, y, INK, "Add a shortcut");
                        continue;
                    };
                    self.icon(picture(s.kind), r.x + 32.0, y, 26.0, INK);
                    let line = |size: f32, text: &str| Canvas::fit(Face::Body(600.0), size * S, (r.w - 70.0) * S, text);
                    self.text(Face::Body(600.0), 17.0, r.x + 58.0, r.y + 24.0, INK, &line(17.0, s.kind.name()));
                    self.text(Face::Body(400.0), 15.0, r.x + 58.0, r.y + 48.0, SOFT, &line(15.0, &s.keys()));
                }
                _ => {}
            }
        }
    }

    /// The shortcuts' own strip.
    fn shortcuts(&mut self) {
        let v = self.v;
        for (i, s) in v.shortcuts.iter().enumerate().take(MOST) {
            let r = fire_rect(i);
            let (x, y) = self.c.key(px(r), 18.0 * S, self.key_look(Act::Fire(i), false)).center();
            let name = Canvas::fit(Face::Body(600.0), 16.0 * S, (FIRE - 50.0) * S, &s.name());
            // Picture and name together sit in the middle.
            let w = Canvas::text_width(Face::Body(600.0), 16.0 * S, &name) + 30.0 * S;
            self.c.icon(picture(s.kind), (x - w / 2.0 + 11.0 * S, y), 22.0 * S, INK);
            self.c.text(Face::Body(600.0), 16.0 * S, (x - w / 2.0 + 30.0 * S, y), INK, &name);
        }
    }

    /// Everything about a shortcut but the keys to pick from.
    fn edit(&mut self) {
        let v = self.v;
        let Some((n, s)) = v.editing.and_then(|n| Some((n, v.shortcuts.get(n)?))) else { return };
        self.c.well(px(EDIT_NAME), 16.0 * S);
        let (x, y) = EDIT_NAME.center();
        self.icon(picture(s.kind), EDIT_NAME.x + 28.0, y, 24.0, INK);
        self.c.text_centered(Face::Body(600.0), 18.0 * S, at(x + 16.0, y), INK, s.kind.name());
        for (a, r) in edit_targets() {
            let a = if a == Act::Fire(0) { Act::Fire(n) } else { a };
            let on = matches!(a, Act::Mod(i) if [s.ctrl, s.shift, s.alt, s.win][i]);
            let key = self.key_look(a, on);
            let ink = if let Key::On(c) = key { ink_on(c) } else { INK };
            let (x, y) = self.c.key(px(r), 16.0 * S, key).center();
            let label = match a {
                Act::Kind(-1) => {
                    self.c.icon(PREVIOUS, (x, y), 22.0 * S, ink);
                    continue;
                }
                Act::Kind(_) => {
                    self.c.icon(icon::NEXT, (x, y), 22.0 * S, ink);
                    continue;
                }
                Act::Mod(i) => ["Ctrl", "Shift", "Alt", "Win"][i],
                Act::Done => "Done",
                Act::Remove => "Remove",
                _ => "Try",
            };
            self.c.text_centered(Face::Body(600.0), 17.0 * S, (x, y), ink, label);
        }
        self.text(Face::Body(600.0), 17.0, EDIT_HELP.x, EDIT_HELP.y + 9.0, INK, &format!("Presses {}", s.keys()));
        for (i, l) in wrap(Face::Body(400.0), 15.0 * S, EDIT_HELP.w * S, 3, s.kind.help()).iter().enumerate() {
            self.text(Face::Body(400.0), 15.0, EDIT_HELP.x, EDIT_HELP.y + 34.0 + i as f32 * 21.0, SOFT, l);
        }
    }

    fn pick(&mut self, i: usize) {
        let r = pick_rect(i);
        let on = picked(self.v, i);
        let color = match self.hover(Act::Pick(i)) {
            _ if on => with(self.v.theme.accent, 255),
            true => [255, 255, 255, 48],
            false => [255, 255, 255, 18],
        };
        self.c.flat(px(r), 12.0 * S, color);
        let (x, y) = r.center();
        let ink = if on { ink_on(self.v.theme.accent) } else { INK };
        self.c.text_centered(Face::Body(600.0), 16.0 * S, at(x, y), ink, PICKS[i].0);
    }

    fn playing(&mut self) {
        let v = self.v;
        let (Some(s), Some(strip)) = (&v.song, song_strip(v)) else { return };
        let tile = Rect::new(strip.x + 14.0, strip.y + 14.0, 56.0, 56.0);
        match &s.cover {
            Some(c) => self.c.cover(px(tile), 16.0 * S, COVER, c),
            None => {
                self.c.well(px(tile), 16.0 * S);
                let (x, y) = tile.center();
                self.icon(NOTE, x, y, 26.0, SOFT);
            }
        }
        let x = tile.x + tile.w + 18.0;
        let room = strip.w - 292.0 - x;
        let title = Canvas::fit(Face::Body(600.0), 20.0 * S, room * S, &s.title);
        self.text(Face::Body(600.0), 20.0, x, strip.y + 30.0, INK, &title);
        // Pointing at the bubble explains it, where the artist was.
        let (line, ink) = match (self.hover(Act::Share), v.share) {
            (true, true) if v.unheard => ("VRChat isn't listening. Turn on OSC in its menu.", LOW),
            (true, true) => ("Showing the song in VRChat's chatbox", SOFT),
            (true, false) => ("Show the song in VRChat's chatbox", SOFT),
            _ => (s.artist.as_str(), SOFT),
        };
        let line = Canvas::fit(Face::Body(400.0), 17.0 * S, room * S, line);
        self.text(Face::Body(400.0), 17.0, x, strip.y + 57.0, ink, &line);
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
            Key::On(self.v.theme.accent)
        } else if self.v.hover.contains(&Some(a)) {
            Key::Hover
        } else {
            Key::Idle
        }
    }

    fn key(&mut self, i: usize) {
        let a = KEYS[i];
        let (icon, label, on) = face(a, self.v.status);
        let key = self.key_look(a, on);
        let ink = if let Key::On(c) = key { ink_on(c) } else { INK };
        let (x, y) = self.c.key(px(key_rect(i)), 22.0 * S, key).center();
        self.c.icon(icon, (x, y - 14.0 * S), 26.0 * S, ink);
        self.c.text_centered(Face::Body(600.0), 17.0 * S, (x, y + 19.0 * S), ink, label);
    }
}

/// What is on a big key, and whether it is lit.
fn face(a: Act, s: Status) -> (&'static str, &'static str, bool) {
    match a {
        Act::Windows => (icon::WINDOW, "Windows", s.dock_open),
        Act::Keyboard => (KEYBOARD, "Keyboard", s.keyboard_open),
        Act::Paste => (PASTE, "Paste to game", false),
        Act::Recenter => (RECENTER, "Recenter", false),
        Act::LockAll if s.all_locked => (icon::LOCK, "Unlock all", true),
        Act::LockAll => (icon::UNLOCK, "Lock all", false),
        Act::HideAll if s.all_hidden => (icon::SHOW, "Show all", true),
        _ => (icon::HIDE, "Hide all", false),
    }
}

/// The parts of the picture that change independently, none over another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The edge along the top.
    Bar,
    Clock,
    Stats,
    Batteries,
    Side,
    /// One of the big keys along the bottom, counted from the left.
    Key(usize),
    Shortcuts,
    Strip,
    /// Above and below the keys to pick from.
    Edit,
    Pick(usize),
}

/// What the picture is made of. If this changes, all of it is drawn anew.
fn frame(v: &View) -> (usize, Option<Edge>, bool, bool, Glass) {
    (v.shortcuts.len(), v.bar.map(|b| b.0), v.song.is_some(), v.editing.is_some(), v.theme.glass)
}

impl Part {
    fn all(v: &View) -> Vec<Part> {
        let mut all = match v.editing {
            Some(_) => vec![Part::Edit],
            None => vec![Part::Clock, Part::Stats, Part::Batteries, Part::Side, Part::Shortcuts],
        };
        match v.editing {
            Some(_) => all.extend((0..PICKS.len()).map(Part::Pick)),
            None => all.extend((0..KEYS.len()).map(Part::Key)),
        }
        all.extend([Part::Bar, Part::Strip]);
        all
    }

    fn areas(self, v: &View) -> Vec<Rect> {
        let (bars, keys, side) = (PAD + 146.0, SIZE.1 - PAD - 84.0 - 6.0, RIGHT_X - 12.0);
        let (top, low, rim_w) = RIM;
        let end = SIZE.1 - low;
        let one = match self {
            Part::Bar => return v.bar.map(|b| rim(b.0)).into_iter().collect(),
            // Around the numbers beside it.
            Part::Clock => {
                let low = STATS.y + STATS.h;
                return vec![Rect::new(rim_w, top, STATS.x - 4.0 - rim_w, bars - top), Rect::new(STATS.x - 4.0, low, side - STATS.x + 4.0, bars - low)];
            }
            Part::Stats => Rect::new(STATS.x - 4.0, top, side - STATS.x + 4.0, STATS.y + STATS.h - top),
            Part::Edit => {
                let (picks, low) = (pick_rect(0).y - 3.0, pick_rect(PICKS.len() - 1).y + 43.0);
                return vec![Rect::new(rim_w, top, SIZE.0 - 2.0 * rim_w, picks - top), Rect::new(rim_w, low, SIZE.0 - 2.0 * rim_w, end - low)];
            }
            Part::Pick(i) => pick_rect(i).inset(-2.0),
            Part::Shortcuts => return shortcuts_strip(v).into_iter().collect(),
            Part::Strip => return song_strip(v).into_iter().collect(),
            Part::Batteries => Rect::new(rim_w, bars, side - rim_w, keys - bars),
            Part::Side => Rect::new(side, top, SIZE.0 - rim_w - side, keys - top),
            // Halfway to its neighbors, past the end of its shadow.
            Part::Key(i) => {
                let r = key_rect(i);
                Rect::new(r.x - 7.0, keys, r.w + 14.0, end - keys)
            }
        };
        vec![one]
    }

    /// Where a button is drawn. The clock looks the same when pointed at.
    fn of(a: Act, editing: bool) -> Part {
        match a {
            Act::Fire(_) if !editing => Part::Shortcuts,
            Act::Fire(_) | Act::Kind(_) | Act::Mod(_) | Act::Remove | Act::Done => Part::Edit,
            Act::Pick(i) => Part::Pick(i),
            Act::Clock => Part::Clock,
            Act::Media(_) | Act::Share => Part::Strip,
            Act::Windows | Act::Keyboard | Act::Paste | Act::Recenter | Act::LockAll | Act::HideAll => {
                Part::Key(KEYS.iter().position(|k| *k == a).unwrap_or(0))
            }
            Act::Mute | Act::Settings | Act::Open(_) | Act::Close | Act::Reply | Act::Allow => Part::Side,
            Act::Cue(_) | Act::AllApps | Act::Direct | Act::App(_) | Act::MoreApps | Act::Edit(_) => Part::Side,
            Act::Turn(_) | Act::Hand(_) | Act::Always(_) | Act::Stats | Act::Reset => Part::Side,
            Act::AutoRecenter | Act::Smooth | Act::MenuBar | Act::WindowBars | Act::PlaceBar(_) | Act::PlaceWindowBars(_) => Part::Side,
        }
    }

    /// Whether it looks the same in both views.
    fn same(self, a: &View, b: &View) -> bool {
        let touch = |v: &View| [v.hover, v.pressed].map(|t| t.map(|a| a.filter(|a| Part::of(*a, v.editing.is_some()) == self)));
        match self {
            Part::Bar => (a.bar, a.theme.accent) == (b.bar, b.theme.accent),
            Part::Clock => (&a.time, a.half, &a.date) == (&b.time, b.half, &b.date),
            Part::Stats => a.stats == b.stats && a.theme.accent == b.theme.accent,
            Part::Batteries => a.bars == b.bars && a.theme.accent == b.theme.accent,
            Part::Side => {
                let seen = |v: &View| (v.access, v.muted, (v.others, v.unlearned), v.stats.is_some(), (v.status.auto_recenter, v.status.smoothing), v.theme.accent);
                a.side == b.side && a.shortcuts == b.shortcuts && seen(a) == seen(b) && touch(a) == touch(b)
            }
            Part::Shortcuts => a.shortcuts == b.shortcuts && touch(a) == touch(b),
            Part::Edit => (&a.shortcuts, a.editing, a.theme.accent) == (&b.shortcuts, b.editing, b.theme.accent) && touch(a) == touch(b),
            Part::Pick(i) => picked(a, i) == picked(b, i) && a.theme.accent == b.theme.accent && touch(a) == touch(b),
            Part::Key(i) => (face(KEYS[i], a.status), a.theme.accent) == (face(KEYS[i], b.status), b.theme.accent) && touch(a) == touch(b),
            Part::Strip => {
                (&a.song, a.share, a.unheard, a.theme.accent) == (&b.song, b.share, b.unheard, b.theme.accent) && touch(a) == touch(b)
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
        plates.extend([shortcuts_strip(v), song_strip(v)].into_iter().flatten().map(|r| (px(r), 30.0 * S, true)));
        let empty = Canvas::kept_plates(PIXELS.0, PIXELS.1, &v.theme, &plates);
        let last = self.last.take().filter(|(old, _)| frame(old) == frame(v));
        let parts = Part::all(v);
        let (old, c) = match last {
            Some((old, map)) => {
                let mut c = Canvas::over(map, &v.theme);
                let stale = parts.iter().filter(|p| !p.same(&old, v)).flat_map(|p| p.areas(v));
                stale.for_each(|r| c.restore(px(r), &empty));
                (Some(old), c)
            }
            None => (None, Canvas::over(Pixmap::clone(&empty), &v.theme)),
        };
        let mut pen = Pen { c, v };
        for part in parts {
            if old.as_ref().is_some_and(|old| part.same(old, v)) {
                continue;
            }
            match part {
                Part::Bar => pen.bar(),
                Part::Clock => pen.clock(),
                Part::Stats => pen.stats(),
                Part::Shortcuts => pen.shortcuts(),
                Part::Edit => pen.edit(),
                Part::Pick(i) => pen.pick(i),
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
            stats: None,
            others: false,
            unlearned: false,
            side: Side::Messages { rows: Vec::new(), above: false, below: false },
            shortcuts: Vec::new(),
            editing: None,
            status: Status::default(),
            song: None,
            share: false,
            unheard: false,
            bar: Some((Edge::Top, false)),
            theme: Theme::default(),
            hover: [None; 2],
            pressed: [None; 2],
        }
    }

    /// Redrawing only what changed must look like drawing everything, or old
    /// bits stay behind. Each step changes the view a little further.
    #[test]
    fn a_changed_part_looks_like_a_whole_new_picture() {
        let row = |from: &str| Row { from: from.into(), text: "we moved to the rooftop map, come over ".repeat(6), age: "59 min".into(), reply: from == "Mika" };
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
            Box::new(|v| v.theme.accent = [90, 160, 255]),
            Box::new(|v| v.theme.glass.tint = 0.6),
            Box::new(|v| (v.share, v.unheard) = (true, true)),
            Box::new(|v| v.bar = Some((Edge::Top, true))),
            Box::new(|v| v.bar = Some((Edge::Bottom, false))),
            Box::new(|v| v.bar = Some((Edge::Bottom, true))),
            Box::new(|v| v.muted = true),
            Box::new(|v| v.bar = None),
            Box::new(|v| v.bar = Some((Edge::Left, false))),
            Box::new(|v| v.bar = Some((Edge::Left, true))),
            Box::new(move |v| v.side = Side::Message(row("Mika"))),
            Box::new(|v| v.side = Side::Settings(Page::Menu { hand: 0, always: true })),
            Box::new(|v| v.status.smoothing = 0.35),
            Box::new(|v| v.pressed[1] = Some(Act::Smooth)),
            Box::new(|v| (v.status.smoothing, v.pressed[1]) = (1.0, None)),
            Box::new(|v| v.bar = Some((Edge::Right, true))),
            Box::new(|v| v.side = Side::Settings(Page::Bars { bars: Bars::default(), edge: Edge::Top })),
            Box::new(|v| v.status.auto_recenter = true),
            Box::new(|v| v.stats = Some(Stats { cpu: Some(100), gpu: Some(7), vram: Some(100), ram: None })),
            Box::new(|v| v.side = Side::Settings(Page::Alerts { cue: Cue::Melody, sings: true, all: false, direct: (true, Direct::On), apps: (0..3).map(|i| (format!("A long app name {i}"), i < 2)).collect(), more: true })),
            Box::new(|v| (v.side, v.others) = (Side::Settings(Page::Shortcuts), true)),
            Box::new(|v| v.shortcuts = (0..MOST).fold(Vec::new(), |mut all, _| { all.push(Shortcut::new(&all)); all })),
            Box::new(|v| v.shortcuts[5].kind = Kind::Keys),
            Box::new(|v| v.editing = Some(1)),
            Box::new(|v| v.bar = Some((Edge::Bottom, false))),
            Box::new(|v| v.bar = Some((Edge::Bottom, true))),
            Box::new(|v| (v.shortcuts[1].key, v.shortcuts[1].ctrl) = ("M".into(), true)),
            Box::new(|v| v.editing = None),
            Box::new(|v| v.song = None),
            Box::new(|v| v.side = Side::Paste("Pasted.")),
            Box::new(|v| v.side = view().side),
            Box::new(|v| (v.others, v.unlearned) = (false, true)),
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
            // The many keys of a shortcut are all alike.
            let some = |(a, _): &(Act, Rect)| !matches!(a, Act::Pick(i) if i % 9 != 0);
            for (n, (a, _)) in targets(&v).into_iter().filter(some).enumerate() {
                v.hover[1] = Some(a);
                v.pressed[1] = ((n + i) % 3 == 0).then_some(a);
                check(&v, &format!("step {i}, at {a:?}"));
            }
        }
    }
}
