//! Draws the keyboard. Only what changed since the last picture is painted
//! again, because sixty keys with shadows are too slow for every frame.

use super::draw::*;
use super::theme::{Glass, Palette, Theme};
use crate::layout::{Layout, MINE};
use crate::keys::{self, Cap, KeyDef, Latch, Line, Typing};
use crate::picture::{Thumb, THUMB};
use crate::widget::{self, Edge};
use std::sync::Arc;
use tiny_skia::Pixmap;

pub const SIZE: (u32, u32) = (1440, 766);
const LEFT: f32 = 48.0;
const WIDE: f32 = 1344.0;
const GAP: f32 = 12.0;
const KEYS_TOP: f32 = 178.0;
const KEY_H: f32 = 84.0;
/// The row of the space bar is taller, as that key is needed most.
const LAST_H: f32 = 102.0;
const PLATE: Rect = Rect::new(20.0, 14.0, 1400.0, 718.0);
const TEXT: Rect = Rect::new(LEFT, 42.0, 570.0, 60.0);
const MODES: Rect = Rect::new(880.0, 42.0, 432.0, 60.0);
const HINT: Rect = Rect::new(LEFT, 114.0, 690.0, 52.0);
const SLACK: Rect = Rect::new(1230.0, 116.0, 100.0, 48.0);
const DARK: Rgba = [0x17, 0x18, 0x1b, 255];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Free,
    Locked,
    Follow,
}

/// What takes up the space of the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Keys,
    Settings {
        /// The place of the layout in use, in the row of buttons.
        layout: usize,
        /// Someone made a layout of their own.
        mine: bool,
        /// What was said is sent after a pause.
        sends: bool,
        /// Seconds of silence that end a message.
        wait: f32,
        /// The speech model is installed.
        model: bool,
        /// Strength of the vibration, where 1 is the usual one.
        haptics: f32,
        /// How loud the keys click, if they do.
        clicks: Option<f32>,
        /// Where the drag bar was chosen to be.
        edge: Option<Edge>,
        /// Drag bars are switched on.
        bars: bool,
    },
    /// The keys, to pick one to change.
    Edit { picked: Option<usize>, swapping: bool },
    /// What the picked key can become.
    Choose,
}

/// How the microphone button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mic {
    pub on: bool,
    pub speech: bool,
}

/// Whether a hint is shown whole.
pub fn hint_fits(text: &str) -> bool {
    Canvas::text_width(Face::Body(400.0), 21.0, text) <= HINT.w - 8.0
}

/// Everything on the keyboard that reacts to a pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// An index into the keys shown.
    Key(usize),
    VrChat,
    Mode(Mode),
    Hide,
    /// Steps to the next hand or tracker to hold on to.
    Device,
    Tighter,
    Looser,
    Handle,
    /// Pastes the clipboard into the running game.
    Paste,
    Mic,
    /// Opens the settings page, and leads back to the keys.
    Setup,
    // On the settings page.
    Layout(usize),
    ChangeKeys,
    Sends,
    Sooner,
    Later,
    DeleteModel,
    /// These two are sliders.
    Haptics,
    Volume,
    Clicks,
    /// Where the drag bar is. None goes by the general setting.
    PlaceBar(Option<Edge>),
    // For the picked key.
    Change,
    Swap,
    Narrower,
    Wider,
    Split,
    Remove,
    // While choosing.
    More,
    Back,
}

/// What the keyboard shows.
pub struct Scene<'a> {
    pub theme: Theme,
    /// Where the bar that drags the keyboard is, if there is one.
    pub bar: Option<Edge>,
    pub keys: &'a [KeyDef],
    pub typing: &'a Typing,
    pub line: &'a Line,
    /// The most characters the line can hold, if it waits for Enter.
    pub limit: Option<usize>,
    pub vrchat: bool,
    /// It is a reply in Discord, maybe with a picture.
    pub reply: bool,
    pub picture: Option<&'a Arc<Thumb>>,
    pub mode: Mode,
    pub page: Page,
    pub mic: Mic,
    pub device: &'a str,
    /// How far it may be left behind while following, in metres.
    pub slack: f32,
    pub hint: &'a str,
    /// The hint is about something that needs fixing.
    pub warn: bool,
    pub hover: [Option<Spot>; 2],
    pub pressed: [Option<Spot>; 2],
}

fn key_rect(k: &KeyDef) -> Rect {
    let unit = (WIDE + GAP) / keys::ROW_UNITS;
    let h = if k.row + 1 == keys::ROWS { LAST_H } else { KEY_H };
    Rect::new(LEFT + k.x * unit, KEYS_TOP + k.row as f32 * (KEY_H + GAP), k.w * unit - GAP, h)
}

/// The buttons on the settings page start here, one row for each subject.
const LAYOUTS_Y: f32 = 210.0;
const CHANGE_Y: f32 = 278.0;
const VOICE_Y: f32 = 380.0;
const FEEL_Y: f32 = 482.0;
const BAR_Y: f32 = 584.0;
const ROW_H: f32 = 56.0;
/// The headings stand this far above their rows.
const HEAD: f32 = 40.0;
const WAIT: Rect = Rect::new(455.0, VOICE_Y, 100.0, ROW_H);
/// Where the click sound's switch and slider start.
const CLICKS_X: f32 = 556.5;
const HAPTICS: Rect = Rect::new(LEFT, FEEL_Y, 436.0, ROW_H);
const VOLUME: Rect = Rect::new(956.0, FEEL_Y, 436.0, ROW_H);
/// Radius of the sliders' knobs; the track sticks out this much.
const KNOB: f32 = 18.0;

/// The slider position for a point on the keyboard, 0 to 1.
pub fn slide(spot: Spot, x: f32) -> Option<f32> {
    let r = match spot {
        Spot::Haptics => HAPTICS,
        Spot::Volume => VOLUME,
        _ => return None,
    };
    Some(((x - r.x - KNOB) / (r.w - 2.0 * KNOB)).clamp(0.0, 1.0))
}

/// Where a press takes the drag bar, and the bar itself inside that.
fn handle(edge: Edge) -> Rect {
    match edge {
        Edge::Bottom => Rect::new(520.0, 668.0, 400.0, 64.0),
        Edge::Top => Rect::new(500.0, 14.0, 440.0, 28.0),
        Edge::Left => Rect::new(20.0, 234.0, 28.0, 260.0),
        Edge::Right => Rect::new(1392.0, 234.0, 28.0, 260.0),
    }
}

pub fn targets(keys: &[KeyDef], mode: Mode, page: Page, edge: Edge) -> Vec<(Spot, Rect)> {
    let mut t: Vec<_> = keys.iter().enumerate().map(|(i, k)| (Spot::Key(i), key_rect(k))).collect();
    t.push((Spot::Mic, Rect::new(630.0, 42.0, 64.0, 60.0)));
    t.push((Spot::VrChat, Rect::new(710.0, 42.0, 150.0, 60.0)));
    t.push((Spot::Hide, Rect::new(1332.0, 42.0, 60.0, 60.0)));
    let y = MODES.y + 6.0;
    t.push((Spot::Mode(Mode::Free), Rect::new(MODES.x + 6.0, y, 80.0, 48.0)));
    t.push((Spot::Mode(Mode::Locked), Rect::new(MODES.x + 92.0, y, 172.0, 48.0)));
    t.push((Spot::Mode(Mode::Follow), Rect::new(MODES.x + 270.0, y, 156.0, 48.0)));
    match page {
        Page::Edit { .. } => {
            let mut x = 1392.0;
            for (spot, w) in [(Spot::Remove, 118.0), (Spot::Split, 90.0), (Spot::Wider, 56.0), (Spot::Narrower, 56.0), (Spot::Swap, 96.0), (Spot::Change, 118.0)] {
                x -= w;
                t.push((spot, Rect::new(x, 116.0, w, 48.0)));
                x -= 12.0;
            }
        }
        Page::Choose => {
            t.push((Spot::More, Rect::new(1086.0, 116.0, 147.0, 48.0)));
            t.push((Spot::Back, Rect::new(1245.0, 116.0, 147.0, 48.0)));
        }
        Page::Keys | Page::Settings { .. } => {
            t.push((Spot::Paste, Rect::new(748.0, 116.0, 172.0, 48.0)));
            match mode {
                Mode::Free => {}
                Mode::Locked => t.push((Spot::Device, Rect::new(1172.0, 116.0, 220.0, 48.0))),
                Mode::Follow => {
                    t.push((Spot::Device, Rect::new(932.0, 116.0, 220.0, 48.0)));
                    t.push((Spot::Tighter, Rect::new(1168.0, 116.0, 56.0, 48.0)));
                    t.push((Spot::Looser, Rect::new(1336.0, 116.0, 56.0, 48.0)));
                }
            }
        }
    }
    if let Page::Settings { mine, model, sends, clicks, .. } = page {
        for i in 0..Layout::names().count() + mine as usize {
            t.push((Spot::Layout(i), Rect::new(LEFT + i as f32 * 169.5, LAYOUTS_Y, 157.5, ROW_H)));
        }
        t.push((Spot::ChangeKeys, Rect::new(LEFT, CHANGE_Y, 327.0, ROW_H)));
        t.push((Spot::Sends, Rect::new(LEFT, VOICE_Y, 327.0, ROW_H)));
        if sends {
            t.push((Spot::Sooner, Rect::new(WAIT.x - 68.0, VOICE_Y, 56.0, ROW_H)));
            t.push((Spot::Later, Rect::new(WAIT.x + WAIT.w + 12.0, VOICE_Y, 56.0, ROW_H)));
        }
        if model {
            t.push((Spot::DeleteModel, Rect::new(1065.0, VOICE_Y, 327.0, ROW_H)));
        }
        t.push((Spot::Haptics, HAPTICS));
        t.push((Spot::Clicks, Rect::new(CLICKS_X, FEEL_Y, 327.0, ROW_H)));
        if clicks.is_some() {
            t.push((Spot::Volume, VOLUME));
        }
        t.extend((0..5).map(|i| (Spot::PlaceBar(Edge::CHOICES[i]), Rect::new(LEFT + i as f32 * 169.5, BAR_Y, 157.5, ROW_H))));
    }
    t.push((Spot::Handle, handle(edge)));
    t.push((Spot::Setup, Rect::new(1242.0, 674.0, 150.0, 46.0)));
    t
}

/// The words on the settings page. `strong` ones are headings.
fn notes(page: Page) -> Vec<(Rect, Look)> {
    let Page::Settings { layout, mine, model, bars, sends, clicks, .. } = page else { return Vec::new() };
    let beside = |y: f32| Rect::new(400.0, y, 992.0, ROW_H);
    let note = |r: Rect, text: &str, strong: bool| (r, Look::Note { text: text.into(), strong });
    let ready = layout < Layout::names().count();
    let mut out = vec![
        note(Rect::new(LEFT, LAYOUTS_Y - HEAD, 800.0, 34.0), "Keys", true),
        note(
            beside(CHANGE_Y),
            match (ready, mine) {
                (true, true) => "Starts your own layout over from the one chosen above. The old one is lost.",
                (true, false) => "Changes the layout chosen above and keeps the result as your own.",
                _ => "Pick any key to change it, move it, make it wider or remove it.",
            },
            false,
        ),
        note(Rect::new(LEFT, VOICE_Y - HEAD, 327.0, 34.0), "Voice typing", true),
        if sends {
            note(Rect::new(635.0, VOICE_Y, 420.0, ROW_H), "of silence. Twice that in mid-sentence.", false)
        } else {
            note(Rect::new(400.0, VOICE_Y, 655.0, ROW_H), "In VRChat, only Enter sends what you said.", false)
        },
    ];
    out.push(note(Rect::new(LEFT, BAR_Y - HEAD, 800.0, 34.0), "Drag bar", true));
    let words = if bars { "Default follows the wrist menu's Bars page." } else { "Drag bars are switched off on the wrist menu." };
    out.push(note(Rect::new(904.0, BAR_Y, 488.0, ROW_H), words, false));
    out.push(note(Rect::new(LEFT, FEEL_Y - HEAD, 300.0, 34.0), "Haptics", true));
    out.push(note(Rect::new(CLICKS_X, FEEL_Y - HEAD, 327.0, 34.0), "Key sounds", true));
    if clicks.is_some() {
        out.push(note(Rect::new(VOLUME.x, FEEL_Y - HEAD, 300.0, 34.0), "Volume", true));
    } else {
        out.push(note(Rect::new(CLICKS_X + 352.0, FEEL_Y, 483.0, ROW_H), "Lets you hear each key, in your headset.", false));
    }
    if model {
        out.push(note(Rect::new(1065.0, VOICE_Y - HEAD, 327.0, 34.0), "Frees 170 MB, can be undone.", false));
    }
    out
}

pub fn hit(keys: &[KeyDef], mode: Mode, page: Page, edge: Edge, x: f32, y: f32) -> Option<Spot> {
    targets(keys, mode, page, edge).into_iter().find(|(_, r)| r.contains(x, y)).map(|(s, _)| s)
}

/// How something looks. Two equal looks are the same pixels.
#[derive(Clone, Debug, PartialEq)]
enum Look {
    Key { cap: Cap, letter: char, state: State, dark: bool, latch: Latch, accent: [u8; 3] },
    Icon { path: &'static str, state: State, accent: [u8; 3] },
    Note { text: String, strong: bool },
    Label { text: String, state: State, accent: [u8; 3] },
    Segment { text: &'static str, on: bool, hover: bool },
    Handle { live: bool, accent: [u8; 3] },
    Text { picture: Option<Arc<Thumb>>, before: String, after: String, count: Option<(usize, usize)>, accent: [u8; 3] },
    Hint { text: String, warn: bool },
    Slack(String),
    /// Where its knob is, 0 to 1.
    Slider { at: f32, live: bool, accent: [u8; 3] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    lit: bool,
    hover: bool,
    down: bool,
}

type Cell = (Rect, Look);

fn colors(look: &Palette, state: State, dark: bool, accent: [u8; 3]) -> (Rgba, Rgba) {
    if state.lit {
        let f = |c: u8| if state.hover && !state.down { c.saturating_add(28) } else { c };
        return look.key(Key::On(accent.map(f)));
    }
    match state {
        State { down: true, .. } => look.key(Key::Down),
        State { hover: true, .. } => look.key(Key::Hover),
        _ if dark => look.dark_key(),
        _ => look.key(Key::Idle),
    }
}

const BODY: Face = Face::Body(500.0);
const BOLD: Face = Face::Body(600.0);
const TEXT_SIZE: f32 = 26.0;
/// Room for the picture of a reply.
const SMALL: f32 = 54.0;

/// The part of the line around the caret that fits, split at the caret.
fn window(line: &Line, room: f32) -> (String, String) {
    let wide = |c: char| Canvas::text_width(BODY, TEXT_SIZE, c.encode_utf8(&mut [0; 4]));
    let mut left = room;
    let (mut from, mut to) = (line.caret, line.caret);
    while from > 0 {
        left -= wide(line.chars[from - 1]);
        if left < 0.0 {
            break;
        }
        from -= 1;
    }
    while left > 0.0 && to < line.chars.len() {
        left -= wide(line.chars[to]);
        if left < 0.0 {
            break;
        }
        to += 1;
    }
    (line.chars[from..line.caret].iter().collect(), line.chars[line.caret..to].iter().collect())
}

fn cells(s: &Scene) -> Vec<Cell> {
    let state = |spot, lit| State { lit, hover: s.hover.contains(&Some(spot)), down: s.pressed.contains(&Some(spot)) };
    let mut out: Vec<Cell> = targets(s.keys, s.mode, s.page, s.bar.unwrap_or_default())
        .into_iter()
        .filter(|(spot, _)| s.bar.is_some() || *spot != Spot::Handle)
        .map(|(spot, r)| {
            let label = |text: &str, lit: bool| Look::Label { text: text.into(), state: state(spot, lit), accent: s.theme.accent };
            let sign = |path, lit| Look::Icon { path, state: state(spot, lit), accent: if lit { s.theme.accent } else { [0; 3] } };
            let look = match spot {
                Spot::Key(i) => {
                    let picked = matches!(s.page, Page::Edit { picked: Some(p), .. } if p == i);
                    // To be changed, a key shows what it is, not what it does now.
                    let cap = if matches!(s.page, Page::Keys) { s.typing.cap(&s.keys[i]) } else { s.keys[i].cap };
                    let latch = if let Cap::Mod(m) = cap { s.typing.latch(m) } else { Latch::Off };
                    let lit = match s.page {
                        Page::Keys => latch != Latch::Off || cap == Cap::Caps && s.typing.caps || cap == Cap::Key(widget::Key::Enter),
                        _ => picked,
                    };
                    let letter = if let Cap::Char(a, b) = cap { s.typing.letter(a, b) } else { ' ' };
                    Look::Key { cap, letter, state: state(spot, lit), dark: !matches!(cap, Cap::Char(..)), latch, accent: if lit { s.theme.accent } else { [0; 3] } }
                }
                Spot::VrChat => label("VRChat", s.vrchat),
                Spot::Paste if s.picture.is_some() => label("Remove picture", false),
                Spot::Paste => label(if s.reply { "Paste" } else { "Paste to game" }, false),
                Spot::Device => label(&Canvas::fit(BOLD, 22.0, r.w - 28.0, s.device), false),
                Spot::Mic => sign(if s.mic.speech { icon::MIC_LOUD } else { icon::MIC }, s.mic.on),
                Spot::Setup => label(if s.page == Page::Keys { "Settings" } else { "Done" }, s.page != Page::Keys),
                Spot::Layout(i) => label(Layout::names().nth(i).unwrap_or(MINE), matches!(s.page, Page::Settings { layout, .. } if layout == i)),
                Spot::ChangeKeys => {
                    let over = matches!(s.page, Page::Settings { layout, mine: true, .. } if layout < Layout::names().count());
                    label(if over { "Start over from this" } else { "Change the keys" }, false)
                }
                Spot::Sends => label("Send after a pause", matches!(s.page, Page::Settings { sends: true, .. })),
                Spot::PlaceBar(e) => label(Edge::label(e), matches!(s.page, Page::Settings { edge, .. } if edge == e)),
                Spot::Clicks => label("Click with each key", matches!(s.page, Page::Settings { clicks: Some(_), .. })),
                Spot::Haptics | Spot::Volume => {
                    let at = match s.page {
                        Page::Settings { haptics, .. } if spot == Spot::Haptics => haptics / 2.0,
                        Page::Settings { clicks, .. } => clicks.unwrap_or_default(),
                        _ => 0.0,
                    };
                    let st = state(spot, false);
                    Look::Slider { at, live: st.hover || st.down, accent: s.theme.accent }
                }
                Spot::DeleteModel => label("Delete the speech model", false),
                Spot::Change => label("Change", false),
                Spot::Swap => label("Swap", matches!(s.page, Page::Edit { swapping: true, .. })),
                Spot::Split => label("Split", false),
                Spot::Remove => label("Remove", false),
                Spot::More => label("More keys", false),
                Spot::Back => label("Back", false),
                Spot::Sooner => sign(icon::MINUS, false),
                Spot::Later => sign(icon::PLUS, false),
                Spot::Narrower => sign(icon::MINUS, false),
                Spot::Wider => sign(icon::PLUS, false),
                Spot::Mode(m) => {
                    let text = match m {
                        Mode::Free => "Free",
                        Mode::Locked => "Locked to hand",
                        Mode::Follow => "Follows hand",
                    };
                    Look::Segment { text, on: m == s.mode, hover: state(spot, false).hover }
                }
                Spot::Hide => sign(icon::CLOSE, false),
                Spot::Tighter => sign(icon::MINUS, false),
                Spot::Looser => sign(icon::PLUS, false),
                Spot::Handle => {
                    let st = state(spot, false);
                    Look::Handle { live: st.hover || st.down, accent: s.theme.accent }
                }
            };
            (r, look)
        })
        .collect();
    let count = s.limit.map(|l| (s.line.chars.len(), l));
    let (before, after) = window(s.line, TEXT.w - if count.is_some() { 150.0 } else { 50.0 } - if s.picture.is_some() { SMALL } else { 0.0 });
    out.push((TEXT, Look::Text { picture: s.picture.cloned(), before, after, count, accent: s.theme.accent }));
    out.push((HINT, Look::Hint { text: s.hint.to_string(), warn: s.warn }));
    out.extend(notes(s.page));
    if let Page::Settings { sends: true, wait, .. } = s.page {
        out.push((WAIT, Look::Slack(format!("{wait:.1} s"))));
    }
    if let Page::Settings { haptics, clicks, .. } = s.page {
        let above = |r: Rect| Rect::new(r.x + r.w - 56.0, r.y - HEAD, 56.0, 34.0);
        let part = |v: f32| Look::Slack(if v == 0.0 { "Off".into() } else { format!("{:.0}%", v * 100.0) });
        out.push((above(HAPTICS), part(haptics)));
        out.extend(clicks.map(|v| (above(VOLUME), part(v))));
    }
    if s.mode == Mode::Follow && matches!(s.page, Page::Keys | Page::Settings { .. }) {
        out.push((SLACK, Look::Slack(format!("{:.0} cm", s.slack * 100.0))));
    }
    out
}

fn paint(c: &mut Canvas, r: Rect, look: &Look) {
    match look {
        Look::Key { cap, letter, state, dark, latch, accent } => {
            let face = c.key_face(r, 20.0, colors(&c.look, *state, *dark, *accent), state.down);
            let ink = if state.lit { ink_on(*accent) } else { INK };
            let (cx, cy) = face.center();
            match *cap {
                Cap::Char(' ', _) => {}
                Cap::Char(low, high) => {
                    let mut b = [0; 4];
                    c.text_centered(BODY, 31.0, (cx, cy), ink, letter.encode_utf8(&mut b));
                    if low != high && !(low.is_alphabetic() && low.to_uppercase().eq([high])) {
                        let other = if *letter == low { high } else { low };
                        c.text_centered(BODY, 19.0, (face.x + face.w - 17.0, face.y + 20.0), [0xb4, 0xb7, 0xbc, 255], other.encode_utf8(&mut b));
                    }
                }
                _ => {
                    use widget::Key as K;
                    let arrow = match cap {
                        Cap::Key(K::Left) => Some("M19 12H5M11 6l-6 6l6 6"),
                        Cap::Key(K::Right) => Some("M5 12h14M13 6l6 6l-6 6"),
                        Cap::Key(K::Up) => Some("M12 19V5M6 11l6-6l6 6"),
                        Cap::Key(K::Down) => Some("M12 5v14M6 13l6 6l6-6"),
                        _ => None,
                    };
                    let name = match cap {
                        Cap::Caps => "Caps".into(),
                        Cap::Mod(m) => format!("{m:?}"),
                        Cap::Key(K::Escape) => "Esc".into(),
                        Cap::Key(K::Backspace) => "Back".into(),
                        Cap::Key(K::Delete) => "Del".into(),
                        Cap::Key(K::PageUp) => "PgUp".into(),
                        Cap::Key(K::PageDown) => "PgDn".into(),
                        Cap::Key(K::F(n)) => format!("F{n}"),
                        Cap::Key(k) => format!("{k:?}"),
                        Cap::Char(..) => String::new(),
                    };
                    match arrow {
                        Some(a) => c.icon(a, (cx, cy), 30.0, ink),
                        None => c.text_centered(BODY, 22.0, (cx, cy), ink, &name),
                    }
                    if *latch == Latch::Locked {
                        c.flat(Rect::new(cx - 14.0, face.y + face.h - 17.0, 28.0, 5.0), 2.5, ink);
                    }
                }
            }
        }
        Look::Note { text, strong } => {
            let (face, size, ink) = if *strong { (Face::Title(600.0), 26.0, INK) } else { (Face::Body(400.0), 23.0, SOFT) };
            c.text(face, size, (r.x + 4.0, r.y + r.h / 2.0), ink, text);
        }
        Look::Icon { path, state, accent } => {
            let face = c.key_face(r, 20.0, colors(&c.look, *state, false, *accent), state.down);
            c.icon(path, face.center(), 30.0, if state.lit { ink_on(*accent) } else { INK });
        }
        Look::Label { text, state, accent } => {
            let face = c.key_face(r, 20.0, colors(&c.look, *state, false, *accent), state.down);
            c.text_centered(BOLD, 22.0, face.center(), if state.lit { ink_on(*accent) } else { INK }, text);
        }
        Look::Segment { text, on, hover } => {
            if *on {
                c.flat(r, 16.0, INK);
            } else if *hover {
                c.flat(r, 16.0, [255, 255, 255, 26]);
            }
            c.text_centered(BOLD, 21.0, r.center(), if *on { DARK } else { SOFT }, text);
        }
        Look::Handle { live, accent } => {
            let (cx, cy) = r.center();
            let (long, short) = if *live { (240.0, 12.0) } else { (200.0, 12.0) };
            let (w, h) = if r.h > r.w { (short, long) } else { (long, short) };
            c.pill(Rect::new(cx - w / 2.0, cy - h / 2.0, w, h), *accent);
        }
        Look::Text { picture, before, after, count, accent } => {
            let cy = r.y + r.h / 2.0;
            let mut x = r.x + 22.0;
            if let Some(p) = picture {
                c.cover(Rect::new(r.x + 6.0, r.y + 6.0, SMALL - 6.0, r.h - 12.0), 14.0, THUMB, &p.0);
                x += SMALL - 6.0;
            }
            let x = c.text(BODY, TEXT_SIZE, (x, cy), INK, before);
            let [cr, cg, cb] = *accent;
            c.flat(Rect::new(x + 1.0, cy - 16.0, 3.0, 32.0), 1.5, [cr, cg, cb, 255]);
            c.text(BODY, TEXT_SIZE, (x + 5.0, cy), INK, after);
            if let Some((n, limit)) = count {
                let label = format!("{n}/{limit}");
                let w = Canvas::text_width(BOLD, 20.0, &label);
                let ink = if n + 14 >= *limit { [0xff, 0xb4, 0x54, 255] } else { [0xb4, 0xb7, 0xbc, 255] };
                c.text(BOLD, 20.0, (r.x + r.w - 20.0 - w, cy), ink, &label);
            }
        }
        Look::Hint { text, warn } => {
            let ink = if *warn { [0xff, 0xb4, 0x54, 255] } else { SOFT };
            c.text(Face::Body(400.0), 21.0, (r.x + 4.0, r.y + r.h / 2.0), ink, &Canvas::fit(Face::Body(400.0), 21.0, r.w - 8.0, text));
        }
        Look::Slider { at, live, accent } => {
            let mid = r.y + r.h / 2.0;
            let x = r.x + KNOB + at * (r.w - 2.0 * KNOB);
            c.well(Rect::new(r.x, mid - 7.0, r.w, 14.0), 7.0);
            c.pill(Rect::new(r.x, mid - 7.0, x - r.x, 14.0), *accent);
            c.knob(x, mid, if *live { KNOB } else { KNOB - 2.0 });
        }
        Look::Slack(text) => c.text_centered(BOLD, 21.0, r.center(), INK, text),
    }
}

/// The last picture, and how to get to the next one cheaply.
pub struct Board {
    /// The glass, the wells and the shadows of the keys that never move.
    base: Pixmap,
    glass: Glass,
    /// The same with the shadows of the buttons that are there now.
    bed: Option<(Vec<Rect>, Pixmap)>,
    map: Pixmap,
    drawn: Vec<Cell>,
    /// Finished pictures of each key: shift changes most of them at once.
    tiles: Vec<Vec<(Look, Pixmap)>>,
    /// Where the drag bar was last drawn.
    bar: Option<Edge>,
}

/// Looks remembered for each key.
const TILES: usize = 6;

/// The pixels a cell may touch: room for the lower edge of a key, but less
/// than the gap between keys.
fn around(r: Rect) -> Rect {
    let (x, y) = ((r.x - 1.0).floor(), (r.y - 1.0).floor());
    Rect::new(x, y, (r.x + r.w + 1.0).ceil() - x, (r.y + r.h + 6.0).ceil() - y)
}

fn is_button(spot: Spot) -> bool {
    !matches!(spot, Spot::Key(_) | Spot::Handle | Spot::Mode(_) | Spot::Haptics | Spot::Volume)
}

impl Board {
    /// Takes a while, so do it before the keyboard is needed.
    pub fn new(keys: &[KeyDef], theme: &Theme) -> Board {
        let mut c = Canvas::new(SIZE.0, SIZE.1, theme);
        c.shadow(PLATE, 44.0, 26.0, 6.0, 120);
        c.glass(PLATE, 44.0);
        c.well(TEXT, 20.0);
        c.well(MODES, 22.0);
        keys.iter().for_each(|k| c.key_shadow(key_rect(k), 20.0));
        let base = c.finish();
        Board { map: base.clone(), base, glass: theme.glass, bed: None, bar: None, drawn: Vec::new(), tiles: vec![Vec::new(); keys.len()] }
    }

    /// The new picture, if it differs from the last one.
    pub fn draw(&mut self, s: &Scene) -> Option<Pixmap> {
        if self.glass != s.theme.glass {
            *self = Board::new(s.keys, &s.theme);
        }
        let cells = cells(s);
        if self.drawn == cells {
            return None;
        }
        let mut c = Canvas::over(std::mem::replace(&mut self.map, Pixmap::new(1, 1)?), &s.theme);
        let buttons: Vec<Rect> = targets(s.keys, s.mode, s.page, Edge::Bottom).into_iter().filter(|(t, _)| is_button(*t)).map(|(_, r)| r).collect();
        // Nothing may stay behind where the drag bar or a slider was either.
        let moved = std::mem::replace(&mut self.bar, s.bar) != s.bar || !self.drawn.iter().map(|c| c.0).eq(cells.iter().map(|c| c.0));
        if moved || self.bed.as_ref().is_none_or(|(b, _)| *b != buttons) {
            let mut bed = Canvas::over(self.base.clone(), &s.theme);
            buttons.iter().for_each(|r| bed.key_shadow(*r, 20.0));
            let bed = bed.finish();
            // Buttons came or went. Putting the keys back is quick, as their
            // pictures are remembered.
            c.restore(Rect::new(0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32), &bed);
            self.drawn.clear();
            self.bed = Some((buttons, bed));
        }
        let (_, bed) = self.bed.as_ref()?;
        for (i, (r, look)) in cells.iter().enumerate() {
            if self.drawn.get(i).is_some_and(|(_, old)| old == look) {
                continue;
            }
            let area = around(*r);
            let tiles = self.tiles.get_mut(i);
            if let Some((_, t)) = tiles.as_ref().and_then(|t| t.iter().find(|(l, _)| l == look)) {
                c.stamp(area, t);
                continue;
            }
            c.restore(area, bed);
            paint(&mut c, *r, look);
            if let Some(tiles) = tiles {
                if tiles.len() == TILES {
                    tiles.remove(0);
                }
                tiles.push((look.clone(), c.lift(area)));
            }
        }
        self.drawn = cells;
        self.map = c.finish();
        Some(self.map.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::theme::READY;
    use crate::keys::Sticky;

    #[test]
    fn nothing_overlaps_or_leaves_the_plate() {
        let settings = Page::Settings { layout: 0, mine: true, sends: true, wait: 2.5, model: true, haptics: 1.0, clicks: Some(0.5), edge: None, bars: true };
        let edit = Page::Edit { picked: None, swapping: false };
        let mut looks = Vec::new();
        for mode in [Mode::Free, Mode::Locked, Mode::Follow] {
            looks.extend([(Layout::default(), mode, Page::Keys), (Layout::choices(1), mode, Page::Choose), (Layout::ready("French").unwrap(), mode, edit)]);
        }
        let mut all: Vec<(Vec<KeyDef>, Mode, Page)> = looks.into_iter().map(|(l, m, p)| (l.keys(), m, p)).collect();
        all.push((Vec::new(), Mode::Follow, settings));
        for (keys, mode, page) in all {
            let mut all: Vec<Rect> = targets(&keys, mode, page, Edge::Bottom).into_iter().map(|(_, r)| r).collect();
            all.extend([Edge::Top, Edge::Left, Edge::Right].map(handle));
            all.extend([TEXT, HINT]);
            all.extend(notes(page).into_iter().map(|(r, _)| r));
            if mode == Mode::Follow && matches!(page, Page::Keys | Page::Settings { .. }) {
                all.push(SLACK);
            }
            for (i, r) in all.iter().enumerate() {
                assert!(r.x >= PLATE.x && r.x + r.w <= PLATE.x + PLATE.w + 1e-3 && r.y >= PLATE.y && r.y + r.h <= PLATE.y + PLATE.h, "{r:?}");
                for s in &all[i + 1..] {
                    let apart = r.x + r.w <= s.x + 1e-3 || s.x + s.w <= r.x + 1e-3 || r.y + r.h <= s.y || s.y + s.h <= r.y;
                    assert!(apart, "{r:?} and {s:?} in {mode:?}, {page:?}");
                }
            }
        }
    }

    #[test]
    fn words_fit_where_they_are() {
        for (layout, mine, clicks) in [(0, true, None), (0, false, Some(0.5)), (7, true, None)] {
            for (r, look) in notes(Page::Settings { layout, mine, sends: true, wait: 2.5, model: true, haptics: 1.0, clicks, edge: None, bars: true }) {
                let Look::Note { text, strong } = look else { unreachable!() };
                assert!(Canvas::text_width(if strong { Face::Title(600.0) } else { Face::Body(400.0) }, 26.0, &text) < r.w, "{text}");
            }
        }
        for name in Layout::names() {
            assert!(Canvas::text_width(BOLD, 22.0, name) < 140.0);
        }
    }

    #[test]
    fn repainting_a_few_keys_gives_the_same_picture_as_starting_over() {
        let keys = Layout::default().keys();
        let mut typing = Typing::default();
        let mut line = Line::default();
        let shift = keys.iter().position(|k| k.cap == Cap::Mod(Sticky::Shift)).unwrap();
        let mut board = Board::new(&keys, &Theme::default());
        let thumb = Arc::new(Thumb(vec![90; (THUMB * THUMB * 4) as usize]));
        for step in 0..4 {
            match step {
                1 => drop(typing.press(0, &keys[shift])),
                2 => "a long line that will not fit in the space there is for it at all".chars().for_each(|c| line.insert(c)),
                3 => typing.clear(),
                _ => {}
            }
            let scene = Scene {
                bar: [Some(Edge::Bottom), Some(Edge::Left), Some(Edge::Top), None][step],
                theme: READY[(step == 3) as usize].1,
                keys: &keys,
                typing: &typing,
                line: &line,
                limit: (step == 2).then_some(144),
                vrchat: step == 2,
                reply: step > 1,
                picture: (step == 3).then_some(&thumb),
                mode: if step < 3 { Mode::Free } else { Mode::Follow },
                page: if step == 1 { Page::Edit { picked: Some(20), swapping: false } } else { Page::Keys },
                mic: Mic { on: step == 2, speech: step == 2 },
                device: "Left hand",
                slack: 0.15,
                hint: "Hint",
                warn: step == 1,
                hover: [Some(Spot::Key(step * 9)), Some(Spot::Handle)],
                pressed: [Some(Spot::Key(step * 9)), None],
            };
            let picture = board.draw(&scene).expect("something changed");
            assert!(picture == Board::new(&keys, &Theme::default()).draw(&scene).unwrap(), "step {step}");
            assert!(board.draw(&scene).is_none());
        }
    }

    #[test]
    #[ignore = "a stopwatch, not a check"]
    fn how_long_it_takes() {
        let keys = Layout::default().keys();
        let clock = std::time::Instant::now();
        let mut board = Board::new(&keys, &Theme::default());
        println!("new {:?}", clock.elapsed());
        let mut typing = Typing::default();
        for (name, mode, hover, shift) in [("first", Mode::Free, 0, false), ("hover", Mode::Free, 1, false), ("shift", Mode::Free, 1, true), ("back", Mode::Free, 1, false), ("again", Mode::Free, 1, true), ("mode", Mode::Follow, 1, true)] {
            typing.clear();
            if shift {
                typing.press(0, keys.iter().find(|k| k.cap == Cap::Mod(Sticky::Shift)).unwrap());
            }
            let scene = Scene { theme: Theme::default(), bar: Some(Edge::Bottom), keys: &keys, typing: &typing, line: &Line::default(), limit: None, vrchat: false, reply: false, picture: None, mode, page: Page::Keys, mic: Mic::default(), device: "", slack: 0.1, hint: "", warn: false, hover: [Some(Spot::Key(hover)), None], pressed: [None; 2] };
            let clock = std::time::Instant::now();
            board.draw(&scene);
            println!("{name} {:?}", clock.elapsed());
        }
    }
}
