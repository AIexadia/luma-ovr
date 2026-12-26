//! The keys on the keyboard, what pressing them means, and the line of text
//! they build up.

use crate::widget::{Key, Mods};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cap {
    /// Without and with shift.
    Char(char, char),
    Key(Key),
    Mod(Sticky),
    Caps,
}

/// Keys that stay on after a tap, so one pointer can type a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sticky {
    Shift,
    Ctrl,
    Alt,
    Win,
    /// Shows the F keys and other extras.
    Fn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Latch {
    #[default]
    Off,
    /// Applies to the next key.
    Once,
    /// Stays on until tapped again.
    Locked,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyDef {
    pub row: usize,
    /// Left edge and width, in units of one ordinary key. A row is 15 wide.
    pub x: f32,
    pub w: f32,
    pub cap: Cap,
    /// What it is while Fn is on, if that differs.
    pub extra: Option<Cap>,
}

pub const ROW_UNITS: f32 = 15.0;
pub const ROWS: usize = 5;

/// The whole keyboard, row by row. A number after a colon is the key's width.
pub fn layout() -> Vec<KeyDef> {
    const TABLE: [&str; ROWS] = [
        "Esc 1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) -_ =+ Back:2",
        "Tab:1.5 q w e r t y u i o p [{ ]} \\|:1.5",
        "Caps:1.75 a s d f g h j k l ;: '\" Enter:2.25",
        "Shift:2 z x c v b n m ,< .> /? Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:7 Fn:1.25 Left Down Right",
    ];
    let mut out = Vec::new();
    for (row, line) in TABLE.iter().enumerate() {
        let mut x = 0.0;
        for (i, item) in line.split(' ').enumerate() {
            let (name, w) = match item.rsplit_once(':') {
                Some((n, w)) if w.parse::<f32>().is_ok() => (n, w.parse().unwrap_or(1.0)),
                _ => (item, 1.0),
            };
            let mut extra = None;
            let cap = match name {
                "Esc" => {
                    extra = Some(Cap::Char('`', '~'));
                    Cap::Key(Key::Escape)
                }
                "Back" => Cap::Key(Key::Backspace),
                "Tab" => Cap::Key(Key::Tab),
                "Caps" => Cap::Caps,
                "Enter" => Cap::Key(Key::Enter),
                "Del" => Cap::Key(Key::Delete),
                "Shift" => Cap::Mod(Sticky::Shift),
                "Ctrl" => Cap::Mod(Sticky::Ctrl),
                "Alt" => Cap::Mod(Sticky::Alt),
                "Win" => Cap::Mod(Sticky::Win),
                "Fn" => Cap::Mod(Sticky::Fn),
                "Space" => Cap::Char(' ', ' '),
                "Up" => {
                    extra = Some(Cap::Key(Key::PageUp));
                    Cap::Key(Key::Up)
                }
                "Down" => {
                    extra = Some(Cap::Key(Key::PageDown));
                    Cap::Key(Key::Down)
                }
                "Left" => {
                    extra = Some(Cap::Key(Key::Home));
                    Cap::Key(Key::Left)
                }
                "Right" => {
                    extra = Some(Cap::Key(Key::End));
                    Cap::Key(Key::Right)
                }
                _ => {
                    let mut c = name.chars();
                    let low = c.next().unwrap_or(' ');
                    if row == 0 {
                        extra = Some(Cap::Key(Key::F(i as u8)));
                    }
                    Cap::Char(low, c.next().unwrap_or(low.to_ascii_uppercase()))
                }
            };
            out.push(KeyDef { row, x, w, cap, extra });
            x += w;
        }
    }
    out
}

/// Something typed, after shift and the rest have been worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Char { c: char, mods: Mods },
    Key { key: Key, mods: Mods },
}

impl Stroke {
    pub fn mods(&self) -> Mods {
        match *self {
            Stroke::Char { mods, .. } | Stroke::Key { mods, .. } => mods,
        }
    }

    fn repeats(&self) -> bool {
        match self {
            Stroke::Char { .. } => true,
            Stroke::Key { key, .. } => {
                matches!(key, Key::Backspace | Key::Delete | Key::Left | Key::Right | Key::Up | Key::Down)
            }
        }
    }
}

/// Seconds a key is held before it repeats, and between repeats.
const REPEAT_AFTER: f32 = 0.45;
const REPEAT_EVERY: f32 = 0.045;
/// A second tap this soon after the first locks a sticky key.
const DOUBLE_TAP: f32 = 0.5;

#[derive(Clone, Copy)]
enum Held {
    Stroke { stroke: Stroke, wait: f32 },
    /// `used` once the other hand typed with it.
    Sticky { which: Sticky, used: bool },
    Other,
}

/// Which keys are down and which modifiers are on. Each hand presses on its own.
#[derive(Default)]
pub struct Typing {
    latches: [Latch; 5],
    /// Seconds since each sticky key was turned on.
    age: [f32; 5],
    pub caps: bool,
    held: [Option<Held>; 2],
}

impl Typing {
    pub fn latch(&self, s: Sticky) -> Latch {
        self.latches[s as usize]
    }

    pub fn on(&self, s: Sticky) -> bool {
        self.latch(s) != Latch::Off
    }

    /// The meaning a key has right now.
    pub fn cap(&self, k: &KeyDef) -> Cap {
        k.extra.filter(|_| self.on(Sticky::Fn)).unwrap_or(k.cap)
    }

    /// The character a key gives right now.
    pub fn letter(&self, low: char, high: char) -> char {
        let up = self.on(Sticky::Shift) != (self.caps && low.is_alphabetic());
        if up { high } else { low }
    }

    pub fn press(&mut self, hand: usize, k: &KeyDef) -> Option<Stroke> {
        let mods = Mods {
            ctrl: self.on(Sticky::Ctrl),
            alt: self.on(Sticky::Alt),
            shift: self.on(Sticky::Shift),
            win: self.on(Sticky::Win),
        };
        let stroke = match self.cap(k) {
            Cap::Mod(s) => return self.tap(hand, s),
            Cap::Caps => {
                self.caps = !self.caps;
                self.held[hand] = Some(Held::Other);
                return None;
            }
            // A shortcut names the plain key; ordinary text has shift worked in.
            Cap::Char(low, _) if mods.ctrl || mods.alt || mods.win => Stroke::Char { c: low, mods },
            Cap::Char(low, high) => Stroke::Char { c: self.letter(low, high), mods: Mods::default() },
            Cap::Key(key) => Stroke::Key { key, mods },
        };
        self.held[hand] = Some(Held::Stroke { stroke, wait: REPEAT_AFTER });
        self.spend();
        Some(stroke)
    }

    fn tap(&mut self, hand: usize, s: Sticky) -> Option<Stroke> {
        let i = s as usize;
        let mut out = None;
        self.latches[i] = match self.latches[i] {
            Latch::Off => {
                self.age[i] = 0.0;
                Latch::Once
            }
            Latch::Once if s == Sticky::Win => {
                // Twice is the Windows key by itself.
                out = Some(Stroke::Key { key: Key::Win, mods: Mods::default() });
                Latch::Off
            }
            Latch::Once if self.age[i] < DOUBLE_TAP => Latch::Locked,
            _ => Latch::Off,
        };
        self.held[hand] = Some(Held::Sticky { which: s, used: false });
        out
    }

    /// Turns off what was only meant for one key, except while a hand is
    /// still holding it down.
    fn spend(&mut self) {
        for s in [Sticky::Shift, Sticky::Ctrl, Sticky::Alt, Sticky::Win, Sticky::Fn] {
            let mut down = false;
            for h in self.held.iter_mut().flatten() {
                if let Held::Sticky { which, used } = h {
                    if *which == s {
                        *used = true;
                        down = true;
                    }
                }
            }
            if !down && self.latches[s as usize] == Latch::Once {
                self.latches[s as usize] = Latch::Off;
            }
        }
    }

    pub fn release(&mut self, hand: usize) {
        if let Some(Held::Sticky { which, used: true }) = self.held[hand].take() {
            if self.latch(which) == Latch::Once {
                self.latches[which as usize] = Latch::Off;
            }
        }
    }

    /// Lets go of everything, for when the keyboard closes.
    pub fn clear(&mut self) {
        *self = Typing { caps: self.caps, ..Typing::default() };
    }

    pub fn busy(&self) -> bool {
        self.held.iter().any(Option::is_some)
    }

    /// Call once a frame. Returns held keys that repeat now.
    pub fn tick(&mut self, dt: f32) -> Vec<Stroke> {
        self.age.iter_mut().for_each(|a| *a += dt);
        let mut out = Vec::new();
        for h in self.held.iter_mut().flatten() {
            if let Held::Stroke { stroke, wait } = h {
                if !stroke.repeats() {
                    continue;
                }
                *wait -= dt;
                if *wait <= 0.0 {
                    // One at a time: a hitch must not pour out letters.
                    *wait = (*wait + REPEAT_EVERY).max(0.0);
                    out.push(*stroke);
                }
            }
        }
        out
    }
}

/// One line of text with a caret.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub chars: Vec<char>,
    pub caret: usize,
}

impl Line {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn clear(&mut self) {
        *self = Line::default();
    }

    pub fn insert(&mut self, c: char) {
        self.chars.insert(self.caret, c);
        self.caret += 1;
    }

    /// Forgets the start of a line that has grown past `max`.
    pub fn trim_front(&mut self, max: usize) {
        let extra = self.chars.len().saturating_sub(max);
        self.chars.drain(..extra);
        self.caret = self.caret.saturating_sub(extra);
    }

    fn word_left(&self) -> usize {
        let mut i = self.caret;
        while i > 0 && self.chars[i - 1] == ' ' {
            i -= 1;
        }
        while i > 0 && self.chars[i - 1] != ' ' {
            i -= 1;
        }
        i
    }

    fn word_right(&self) -> usize {
        let mut i = self.caret;
        while i < self.chars.len() && self.chars[i] != ' ' {
            i += 1;
        }
        while i < self.chars.len() && self.chars[i] == ' ' {
            i += 1;
        }
        i
    }

    /// Moves or deletes, by words if `words`. True if the key means something here.
    pub fn edit(&mut self, key: Key, words: bool) -> bool {
        let left = if words { self.word_left() } else { self.caret.saturating_sub(1) };
        let right = if words { self.word_right() } else { (self.caret + 1).min(self.chars.len()) };
        match key {
            Key::Backspace => {
                self.chars.drain(left..self.caret);
                self.caret = left;
            }
            Key::Delete => {
                self.chars.drain(self.caret..right);
            }
            Key::Left => self.caret = left,
            Key::Right => self.caret = right,
            Key::Home => self.caret = 0,
            Key::End => self.caret = self.chars.len(),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(cap: Cap) -> KeyDef {
        layout().into_iter().find(|k| k.cap == cap).unwrap()
    }

    fn letter(c: char) -> KeyDef {
        layout().into_iter().find(|k| matches!(k.cap, Cap::Char(l, _) if l == c)).unwrap()
    }

    fn sticky(s: Sticky) -> KeyDef {
        key(Cap::Mod(s))
    }

    fn typed(t: &mut Typing, k: KeyDef) -> Option<Stroke> {
        let s = t.press(0, &k);
        t.release(0);
        s
    }

    fn plain(c: char) -> Option<Stroke> {
        Some(Stroke::Char { c, mods: Mods::default() })
    }

    #[test]
    fn every_row_is_full_and_every_character_is_there() {
        let keys = layout();
        for row in 0..ROWS {
            let end = keys.iter().filter(|k| k.row == row).map(|k| k.x + k.w).fold(0.0, f32::max);
            assert_eq!(end, ROW_UNITS, "row {row}");
        }
        let mut chars: Vec<char> = Vec::new();
        for k in &keys {
            for c in [Some(k.cap), k.extra].into_iter().flatten() {
                if let Cap::Char(a, b) = c {
                    chars.extend([a, b]);
                }
            }
        }
        for c in ' '..='~' {
            assert!(chars.contains(&c), "{c} is missing");
        }
        let f: Vec<_> = keys.iter().filter_map(|k| if let Some(Cap::Key(Key::F(n))) = k.extra { Some(n) } else { None }).collect();
        assert_eq!(f, (1..=12).collect::<Vec<u8>>());
    }

    #[test]
    fn shift_is_for_one_key_and_a_double_tap_locks_it() {
        let mut t = Typing::default();
        typed(&mut t, sticky(Sticky::Shift));
        assert_eq!(typed(&mut t, letter('a')), plain('A'));
        assert_eq!(typed(&mut t, letter('a')), plain('a'));
        typed(&mut t, sticky(Sticky::Shift));
        typed(&mut t, sticky(Sticky::Shift));
        assert_eq!(t.latch(Sticky::Shift), Latch::Locked);
        assert_eq!(typed(&mut t, letter('1')), plain('!'));
        assert_eq!(typed(&mut t, letter('1')), plain('!'));
        typed(&mut t, sticky(Sticky::Shift));
        assert_eq!(typed(&mut t, letter('1')), plain('1'));
        // Two slow taps change your mind instead.
        typed(&mut t, sticky(Sticky::Shift));
        t.tick(1.0);
        typed(&mut t, sticky(Sticky::Shift));
        assert_eq!(t.latch(Sticky::Shift), Latch::Off);
    }

    #[test]
    fn holding_shift_with_one_hand_works_like_a_real_keyboard() {
        let mut t = Typing::default();
        t.press(0, &sticky(Sticky::Shift));
        for _ in 0..2 {
            assert_eq!(t.press(1, &letter('b')), plain('B'));
            t.release(1);
        }
        t.release(0);
        assert_eq!(t.latch(Sticky::Shift), Latch::Off);
    }

    #[test]
    fn caps_turns_letters_only() {
        let mut t = Typing::default();
        typed(&mut t, key(Cap::Caps));
        assert_eq!(typed(&mut t, letter('a')), plain('A'));
        assert_eq!(typed(&mut t, letter('1')), plain('1'));
        typed(&mut t, sticky(Sticky::Shift));
        assert_eq!(typed(&mut t, letter('a')), plain('a'));
    }

    #[test]
    fn shortcuts_carry_their_modifiers() {
        let mut t = Typing::default();
        typed(&mut t, sticky(Sticky::Ctrl));
        typed(&mut t, sticky(Sticky::Shift));
        let mods = Mods { ctrl: true, shift: true, ..Mods::default() };
        assert_eq!(typed(&mut t, letter('t')), Some(Stroke::Char { c: 't', mods }));
        assert_eq!(typed(&mut t, letter('t')), plain('t'));
        assert_eq!(typed(&mut t, sticky(Sticky::Win)), None);
        assert_eq!(typed(&mut t, sticky(Sticky::Win)), Some(Stroke::Key { key: Key::Win, mods: Mods::default() }));
        typed(&mut t, sticky(Sticky::Fn));
        assert_eq!(typed(&mut t, letter('=')), Some(Stroke::Key { key: Key::F(12), mods: Mods::default() }));
        assert_eq!(typed(&mut t, letter('=')), plain('='));
    }

    #[test]
    fn a_held_letter_repeats_but_enter_does_not() {
        let mut t = Typing::default();
        t.press(1, &letter('x'));
        let n: usize = (0..90).map(|_| t.tick(1.0 / 90.0).len()).sum();
        assert!((11..=14).contains(&n), "{n}");
        t.press(1, &key(Cap::Key(Key::Enter)));
        assert!((0..90).all(|_| t.tick(1.0 / 90.0).is_empty()));
    }

    #[test]
    fn editing_the_line() {
        let mut l = Line::default();
        "one two".chars().for_each(|c| l.insert(c));
        l.edit(Key::Left, true);
        l.insert('x');
        assert_eq!(l.text(), "one xtwo");
        l.edit(Key::Backspace, true);
        assert_eq!(l.text(), "one two");
        l.edit(Key::Backspace, true);
        assert_eq!(l.text(), "two");
        l.edit(Key::Backspace, false);
        l.edit(Key::Delete, false);
        assert_eq!(l.text(), "wo");
        l.edit(Key::End, false);
        l.edit(Key::Delete, true);
        l.trim_front(1);
        assert_eq!((l.text().as_str(), l.caret), ("o", 1));
    }
}
