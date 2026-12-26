//! Draws the keyboard. Only what changed since the last picture is painted
//! again, because sixty keys with shadows are too slow for every frame.

use super::draw::*;
use crate::keys::{self, Cap, KeyDef, Latch, Line, Typing};
use crate::widget;
use tiny_skia::Pixmap;

pub const SIZE: (u32, u32) = (1440, 748);
const LEFT: f32 = 48.0;
const WIDE: f32 = 1344.0;
const GAP: f32 = 12.0;
const KEYS_TOP: f32 = 178.0;
const KEY_H: f32 = 84.0;
const PLATE: Rect = Rect::new(20.0, 14.0, 1400.0, 700.0);
const TEXT: Rect = Rect::new(LEFT, 42.0, 642.0, 60.0);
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

/// Whether a hint is shown whole.
pub fn hint_fits(text: &str) -> bool {
    Canvas::text_width(Face::Body(400.0), 21.0, text) <= HINT.w - 8.0
}

/// Everything on the keyboard that reacts to a pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// An index into `keys::layout()`.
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
}

/// What the keyboard shows.
pub struct Scene<'a> {
    pub accent: [u8; 3],
    pub keys: &'a [KeyDef],
    pub typing: &'a Typing,
    pub line: &'a Line,
    /// The most characters the line can hold, while typing into VRChat.
    pub limit: Option<usize>,
    pub mode: Mode,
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
    Rect::new(LEFT + k.x * unit, KEYS_TOP + k.row as f32 * (KEY_H + GAP), k.w * unit - GAP, KEY_H)
}

pub fn targets(keys: &[KeyDef], mode: Mode) -> Vec<(Spot, Rect)> {
    let mut t: Vec<_> = keys.iter().enumerate().map(|(i, k)| (Spot::Key(i), key_rect(k))).collect();
    t.push((Spot::VrChat, Rect::new(710.0, 42.0, 150.0, 60.0)));
    t.push((Spot::Hide, Rect::new(1332.0, 42.0, 60.0, 60.0)));
    t.push((Spot::Paste, Rect::new(748.0, 116.0, 172.0, 48.0)));
    let y = MODES.y + 6.0;
    t.push((Spot::Mode(Mode::Free), Rect::new(MODES.x + 6.0, y, 80.0, 48.0)));
    t.push((Spot::Mode(Mode::Locked), Rect::new(MODES.x + 92.0, y, 172.0, 48.0)));
    t.push((Spot::Mode(Mode::Follow), Rect::new(MODES.x + 270.0, y, 156.0, 48.0)));
    match mode {
        Mode::Free => {}
        Mode::Locked => t.push((Spot::Device, Rect::new(1172.0, 116.0, 220.0, 48.0))),
        Mode::Follow => {
            t.push((Spot::Device, Rect::new(932.0, 116.0, 220.0, 48.0)));
            t.push((Spot::Tighter, Rect::new(1168.0, 116.0, 56.0, 48.0)));
            t.push((Spot::Looser, Rect::new(1336.0, 116.0, 56.0, 48.0)));
        }
    }
    t.push((Spot::Handle, Rect::new(520.0, 650.0, 400.0, 64.0)));
    t
}

pub fn hit(keys: &[KeyDef], mode: Mode, x: f32, y: f32) -> Option<Spot> {
    targets(keys, mode).into_iter().find(|(_, r)| r.contains(x, y)).map(|(s, _)| s)
}

/// How something looks. Two equal looks are the same pixels.
#[derive(Clone, Debug, PartialEq)]
enum Look {
    Key { cap: Cap, letter: char, state: State, dark: bool, latch: Latch, accent: [u8; 3] },
    Icon { path: &'static str, state: State },
    Label { text: String, state: State, accent: [u8; 3] },
    Segment { text: &'static str, on: bool, hover: bool },
    Handle { live: bool, accent: [u8; 3] },
    Text { before: String, after: String, count: Option<(usize, usize)>, accent: [u8; 3] },
    Hint { text: String, warn: bool },
    Slack(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    lit: bool,
    hover: bool,
    down: bool,
}

type Cell = (Rect, Look);

fn colors(state: State, dark: bool, accent: [u8; 3]) -> (Rgba, Rgba) {
    if state.lit {
        let f = |c: u8| if state.hover && !state.down { c.saturating_add(28) } else { c };
        return key_colors(Key::On(accent.map(f)));
    }
    match state {
        State { down: true, .. } => key_colors(Key::Down),
        State { hover: true, .. } => key_colors(Key::Hover),
        _ if dark => ([0x29, 0x2b, 0x30, 255], [0x1f, 0x21, 0x25, 255]),
        _ => key_colors(Key::Idle),
    }
}

const BODY: Face = Face::Body(500.0);
const BOLD: Face = Face::Body(600.0);
const TEXT_SIZE: f32 = 26.0;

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
    let mut out: Vec<Cell> = targets(s.keys, s.mode)
        .into_iter()
        .map(|(spot, r)| {
            let look = match spot {
                Spot::Key(i) => {
                    let cap = s.typing.cap(&s.keys[i]);
                    let latch = if let Cap::Mod(m) = cap { s.typing.latch(m) } else { Latch::Off };
                    let lit = latch != Latch::Off
                        || cap == Cap::Caps && s.typing.caps
                        || cap == Cap::Key(widget::Key::Enter);
                    let letter = if let Cap::Char(a, b) = cap { s.typing.letter(a, b) } else { ' ' };
                    Look::Key { cap, letter, state: state(spot, lit), dark: !matches!(cap, Cap::Char(..)), latch, accent: if lit { s.accent } else { [0; 3] } }
                }
                Spot::VrChat => Look::Label { text: "VRChat".into(), state: state(spot, s.limit.is_some()), accent: s.accent },
                Spot::Paste => Look::Label { text: "Paste to game".into(), state: state(spot, false), accent: s.accent },
                Spot::Device => Look::Label { text: Canvas::fit(BOLD, 22.0, r.w - 28.0, s.device), state: state(spot, false), accent: s.accent },
                Spot::Mode(m) => {
                    let text = match m {
                        Mode::Free => "Free",
                        Mode::Locked => "Locked to hand",
                        Mode::Follow => "Follows hand",
                    };
                    Look::Segment { text, on: m == s.mode, hover: state(spot, false).hover }
                }
                Spot::Hide => Look::Icon { path: icon::CLOSE, state: state(spot, false) },
                Spot::Tighter => Look::Icon { path: icon::MINUS, state: state(spot, false) },
                Spot::Looser => Look::Icon { path: icon::PLUS, state: state(spot, false) },
                Spot::Handle => {
                    let st = state(spot, false);
                    Look::Handle { live: st.hover || st.down, accent: s.accent }
                }
            };
            (r, look)
        })
        .collect();
    let count = s.limit.map(|l| (s.line.chars.len(), l));
    let (before, after) = window(s.line, TEXT.w - if count.is_some() { 150.0 } else { 50.0 });
    out.push((TEXT, Look::Text { before, after, count, accent: s.accent }));
    out.push((HINT, Look::Hint { text: s.hint.to_string(), warn: s.warn }));
    if s.mode == Mode::Follow {
        out.push((SLACK, Look::Slack(format!("{:.0} cm", s.slack * 100.0))));
    }
    out
}

fn paint(c: &mut Canvas, r: Rect, look: &Look) {
    match look {
        Look::Key { cap, letter, state, dark, latch, accent } => {
            let face = c.key_face(r, 20.0, colors(*state, *dark, *accent), state.down);
            let ink = if state.lit { ink_on(*accent) } else { INK };
            let (cx, cy) = face.center();
            match *cap {
                Cap::Char(' ', _) => {}
                Cap::Char(low, high) => {
                    let mut b = [0; 4];
                    c.text_centered(BODY, 31.0, (cx, cy), ink, letter.encode_utf8(&mut b));
                    if !low.is_alphabetic() {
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
        Look::Icon { path, state } => {
            let face = c.key_face(r, 20.0, colors(*state, false, [0; 3]), state.down);
            c.icon(path, face.center(), 30.0, INK);
        }
        Look::Label { text, state, accent } => {
            let face = c.key_face(r, 20.0, colors(*state, false, *accent), state.down);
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
            let w = if *live { 270.0 } else { 220.0 };
            c.pill(Rect::new(cx - w / 2.0, cy - 6.0, w, 12.0), *accent);
        }
        Look::Text { before, after, count, accent } => {
            let cy = r.y + r.h / 2.0;
            let x = c.text(BODY, TEXT_SIZE, (r.x + 22.0, cy), INK, before);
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
        Look::Slack(text) => c.text_centered(BOLD, 21.0, r.center(), INK, text),
    }
}

/// The last picture, and how to get to the next one cheaply.
pub struct Board {
    /// The glass, the wells and the shadows of the keys that never move.
    base: Pixmap,
    /// The same with the shadows of this mode's buttons.
    bed: Option<(Mode, Pixmap)>,
    map: Pixmap,
    drawn: Vec<Cell>,
    /// Finished pictures of each key: shift changes most of them at once.
    tiles: Vec<Vec<(Look, Pixmap)>>,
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
    !matches!(spot, Spot::Key(_) | Spot::Handle | Spot::Mode(_))
}

impl Board {
    /// Takes a while, so do it before the keyboard is needed.
    pub fn new(keys: &[KeyDef]) -> Board {
        let mut c = Canvas::new(SIZE.0, SIZE.1);
        c.shadow(PLATE, 44.0, 26.0, 6.0, 120);
        c.glass(PLATE, 44.0);
        c.well(TEXT, 20.0);
        c.well(MODES, 22.0);
        keys.iter().for_each(|k| c.key_shadow(key_rect(k), 20.0));
        let base = c.finish();
        Board { map: base.clone(), base, bed: None, drawn: Vec::new(), tiles: vec![Vec::new(); keys.len()] }
    }

    /// The new picture, if it differs from the last one.
    pub fn draw(&mut self, s: &Scene) -> Option<Pixmap> {
        let cells = cells(s);
        if self.drawn == cells {
            return None;
        }
        let mut c = Canvas::over(std::mem::replace(&mut self.map, Pixmap::new(1, 1)?));
        if self.bed.as_ref().is_none_or(|(m, _)| *m != s.mode) {
            let mut bed = Canvas::over(self.base.clone());
            targets(s.keys, s.mode).into_iter().filter(|(t, _)| is_button(*t)).for_each(|(_, r)| bed.key_shadow(r, 20.0));
            let bed = bed.finish();
            // Buttons came or went above the keys; the keys, first in the
            // list, are still good.
            c.restore(Rect::new(0.0, 0.0, SIZE.0 as f32, KEYS_TOP - 1.0), &bed);
            self.drawn.truncate(s.keys.len());
            self.bed = Some((s.mode, bed));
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
    use crate::keys::Sticky;

    #[test]
    fn nothing_overlaps_or_leaves_the_plate() {
        let keys = keys::layout();
        for mode in [Mode::Free, Mode::Locked, Mode::Follow] {
            let mut all: Vec<Rect> = targets(&keys, mode).into_iter().map(|(_, r)| r).collect();
            all.extend([TEXT, HINT]);
            if mode == Mode::Follow {
                all.push(SLACK);
            }
            for (i, r) in all.iter().enumerate() {
                assert!(r.x >= PLATE.x && r.x + r.w <= PLATE.x + PLATE.w && r.y >= PLATE.y && r.y + r.h <= PLATE.y + PLATE.h, "{r:?}");
                for s in &all[i + 1..] {
                    let apart = r.x + r.w <= s.x + 1e-3 || s.x + s.w <= r.x + 1e-3 || r.y + r.h <= s.y || s.y + s.h <= r.y;
                    assert!(apart, "{r:?} and {s:?} in {mode:?}");
                }
            }
        }
    }

    #[test]
    fn repainting_a_few_keys_gives_the_same_picture_as_starting_over() {
        let keys = keys::layout();
        let mut typing = Typing::default();
        let mut line = Line::default();
        let shift = keys.iter().position(|k| k.cap == Cap::Mod(Sticky::Shift)).unwrap();
        let mut board = Board::new(&keys);
        for step in 0..4 {
            match step {
                1 => drop(typing.press(0, &keys[shift])),
                2 => "a long line that will not fit in the space there is for it at all".chars().for_each(|c| line.insert(c)),
                3 => typing.clear(),
                _ => {}
            }
            let scene = Scene {
                accent: [0xff, 0x6a, 0x45],
                keys: &keys,
                typing: &typing,
                line: &line,
                limit: (step == 2).then_some(144),
                mode: if step < 3 { Mode::Free } else { Mode::Follow },
                device: "Left hand",
                slack: 0.15,
                hint: "Hint",
                warn: step == 1,
                hover: [Some(Spot::Key(step * 9)), Some(Spot::Handle)],
                pressed: [Some(Spot::Key(step * 9)), None],
            };
            let picture = board.draw(&scene).expect("something changed");
            assert!(picture == Board::new(&keys).draw(&scene).unwrap(), "step {step}");
            assert!(board.draw(&scene).is_none());
        }
    }

    #[test]
    #[ignore = "a stopwatch, not a check"]
    fn how_long_it_takes() {
        let keys = keys::layout();
        let clock = std::time::Instant::now();
        let mut board = Board::new(&keys);
        println!("new {:?}", clock.elapsed());
        let mut typing = Typing::default();
        for (name, mode, hover, shift) in [("first", Mode::Free, 0, false), ("hover", Mode::Free, 1, false), ("shift", Mode::Free, 1, true), ("back", Mode::Free, 1, false), ("again", Mode::Free, 1, true), ("mode", Mode::Follow, 1, true)] {
            typing.clear();
            if shift {
                typing.press(0, keys.iter().find(|k| k.cap == Cap::Mod(Sticky::Shift)).unwrap());
            }
            let scene = Scene { accent: [255; 3], keys: &keys, typing: &typing, line: &Line::default(), limit: None, mode, device: "", slack: 0.1, hint: "", warn: false, hover: [Some(Spot::Key(hover)), None], pressed: [None; 2] };
            let clock = std::time::Instant::now();
            board.draw(&scene);
            println!("{name} {:?}", clock.elapsed());
        }
    }
}
