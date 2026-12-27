//! Which keys the keyboard has and where: the ready made layouts, and the
//! changes people make to them. A layout is written as one line of text for
//! each row, both here and in settings.json.

use crate::keys::{Cap, KeyDef, Sticky, ROWS, ROW_UNITS};
use crate::widget::Key;

/// The name of the layout someone made for themselves.
pub const MINE: &str = "Mine";

/// A number after a colon is a key's width in ordinary keys. A key of up to
/// three characters gives the first alone, the second with Shift and the third
/// with AltGr. One letter is enough for a key that only has a capital.
const READY: [(&str, [&str; ROWS]); 7] = [
    ("US", [
        "Esc 1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) -_ =+ Back:2",
        "Tab:1.5 q w e r t y u i o p [{ ]} \\|:1.5",
        "Caps:1.75 a s d f g h j k l ;: '\" Enter:2.25",
        "Shift:2 z x c v b n m ,< .> /? Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:7 Fn:1.25 Left Down Right",
    ]),
    ("UK", [
        "Esc 1! 2\" 3£ 4$€ 5% 6^ 7& 8* 9( 0) -_ =+ Back:2",
        "Tab:1.5 q w e r t y u i o p [{ ]} #~:1.5",
        "Caps:1.75 a s d f g h j k l ;: '@ Enter:2.25",
        "Shift \\| z x c v b n m ,< .> /? Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:5.75 AltGr:1.25 Fn:1.25 Left Down Right",
    ]),
    ("Dvorak", [
        "Esc 1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) [{ ]} Back:2",
        "Tab:1.5 '\" ,< .> p y f g c r l /? =+ \\|:1.5",
        "Caps:1.75 a o e u i d h t n s -_ Enter:2.25",
        "Shift:2 ;: q j k x b m w v z Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:7 Fn:1.25 Left Down Right",
    ]),
    ("Colemak", [
        "Esc 1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) -_ =+ Back:2",
        "Tab:1.5 q w f p g j l u y ;: [{ ]} \\|:1.5",
        "Caps:1.75 a r s t d h n e i o '\" Enter:2.25",
        "Shift:2 z x c v b k m ,< .> /? Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:7 Fn:1.25 Left Down Right",
    ]),
    ("German", [
        "Esc 1! 2\"² 3§³ 4$ 5% 6& 7/{ 8([ 9)] 0=} ß?\\ ´`^ Back:2",
        "Tab:1.5 qQ@ w eE€ r t z u i o p ü +*~ #':1.5",
        "Caps:1.75 a s d f g h j k l ö ä Enter:2.25",
        "Shift <>| y x c v b n m ,; .: -_ Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:5.75 AltGr:1.25 Fn:1.25 Left Down Right",
    ]),
    ("French", [
        "Esc &1 é2~ \"3# '4{ (5[ -6| è7` _8\\ ç9^ à0@ )°] =+} Back:2",
        "Tab:1.5 a z eE€ r t y u i o p ^¨ $£¤ *µ:1.5",
        "Caps:1.75 q s d f g h j k l m ù% Enter:2.25",
        "Shift <> w x c v b n ,? ;. :/ !§ Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:5.75 AltGr:1.25 Fn:1.25 Left Down Right",
    ]),
    ("Spanish", [
        "Esc 1!| 2\"@ 3·# 4$~ 5%€ 6& 7/\\ 8( 9) 0= '? ¡¿ Back:2",
        "Tab:1.5 q w eEé r t y uUú iIí oOó p `^[ +*] çÇ}:1.5",
        "Caps:1.75 aAá s d f g h j k l ñ ´¨{ Enter:2.25",
        "Shift <> z x c v b n m ,; .: -_ Shift Up Del",
        "Ctrl:1.25 Win:1.25 Alt:1.25 Space:5.75 AltGr:1.25 Fn:1.25 Left Down Right",
    ]),
];

/// What a key can be turned into, page by page.
const CHOICES: [[&str; ROWS]; 2] = [
    [
        "a b c d e f g h i j k l m n o",
        "p q r s t u v w x y z ,< .> /? ;:",
        "1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) -_ =+ [{ ]} '\"",
        "Space Tab Enter Back Del Esc Caps Shift Ctrl Alt AltGr Win Fn \\| `~",
        "Left Down Up Right Home End PgUp PgDn ! ? @ # & * €",
    ],
    [
        "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 ( ) %",
        "é è ê ë à â ä á å æ ç ñ ö ô ó",
        "ø œ ü û ú ù í î ï ß ý ã õ š ž",
        "£ $ ¥ § ° ¿ ¡ « » … – · ² ³ µ",
        "_ + = ~ ^ < > | { } [ ] \" : ;",
    ],
];

/// The least a key can be wide: its name has to fit.
const NARROWEST: f32 = 1.0;
pub const STEP: f32 = 0.25;

#[derive(Clone, Debug, PartialEq)]
struct Item {
    name: String,
    w: f32,
}

impl Item {
    fn read(text: &str) -> Option<Item> {
        let (name, w): (&str, f32) = match text.rsplit_once(':') {
            Some((n, w)) if !n.is_empty() && w.parse::<f32>().is_ok() => (n, w.parse().ok()?),
            _ => (text, 1.0),
        };
        cap(name)?;
        (w.is_finite() && w >= NARROWEST).then(|| Item { name: name.into(), w })
    }
}

/// What a name in the tables means, and what AltGr adds.
fn cap(name: &str) -> Option<(Cap, Option<char>)> {
    let special = match name {
        "Esc" => Cap::Key(Key::Escape),
        "Back" => Cap::Key(Key::Backspace),
        "Tab" => Cap::Key(Key::Tab),
        "Caps" => Cap::Caps,
        "Enter" => Cap::Key(Key::Enter),
        "Del" => Cap::Key(Key::Delete),
        "Home" => Cap::Key(Key::Home),
        "End" => Cap::Key(Key::End),
        "PgUp" => Cap::Key(Key::PageUp),
        "PgDn" => Cap::Key(Key::PageDown),
        "Up" => Cap::Key(Key::Up),
        "Down" => Cap::Key(Key::Down),
        "Left" => Cap::Key(Key::Left),
        "Right" => Cap::Key(Key::Right),
        "Shift" => Cap::Mod(Sticky::Shift),
        "Ctrl" => Cap::Mod(Sticky::Ctrl),
        "Alt" => Cap::Mod(Sticky::Alt),
        "Win" => Cap::Mod(Sticky::Win),
        "Fn" => Cap::Mod(Sticky::Fn),
        "AltGr" => Cap::Mod(Sticky::AltGr),
        "Space" => Cap::Char(' ', ' '),
        _ => {
            if let Some(n @ 1..=12) = name.strip_prefix('F').and_then(|n| n.parse().ok()) {
                return Some((Cap::Key(Key::F(n)), None));
            }
            let mut c = name.chars();
            let low = c.next().filter(|c| !c.is_control() && !c.is_whitespace())?;
            // A capital that is more than one letter, as of ß, is none.
            let mut upper = low.to_uppercase();
            let capital = upper.next().filter(|_| upper.next().is_none()).unwrap_or(low);
            let (high, third) = (c.next().unwrap_or(capital), c.next());
            return c.next().is_none().then_some((Cap::Char(low, high), third));
        }
    };
    Some((special, None))
}

/// What Fn makes of a key.
fn extra(cap: Cap, row: usize, place: usize) -> Option<Cap> {
    Some(match cap {
        Cap::Key(Key::Escape) => Cap::Char('`', '~'),
        Cap::Key(Key::Up) => Cap::Key(Key::PageUp),
        Cap::Key(Key::Down) => Cap::Key(Key::PageDown),
        Cap::Key(Key::Left) => Cap::Key(Key::Home),
        Cap::Key(Key::Right) => Cap::Key(Key::End),
        Cap::Char(..) if row == 0 && (1..=12).contains(&place) => Cap::Key(Key::F(place as u8)),
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    rows: Vec<Vec<Item>>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::of(&READY[0].1)
    }
}

impl Layout {
    fn of(rows: &[&str; ROWS]) -> Layout {
        Layout { rows: rows.iter().map(|r| r.split(' ').filter_map(Item::read).collect()).collect() }
    }

    /// The names of the ready made ones.
    pub fn names() -> impl Iterator<Item = &'static str> {
        READY.iter().map(|(n, _)| *n)
    }

    pub fn ready(name: &str) -> Option<Layout> {
        READY.iter().find(|(n, _)| *n == name).map(|(_, rows)| Layout::of(rows))
    }

    /// A page of keys to pick from, going round.
    pub fn choices(page: usize) -> Layout {
        Layout::of(&CHOICES[page % CHOICES.len()])
    }

    /// Reads what `lines` wrote. None if it is damaged in any way.
    pub fn read(lines: &[String]) -> Option<Layout> {
        let row = |l: &String| {
            let items: Option<Vec<_>> = l.split(' ').map(Item::read).collect();
            items.filter(|i| (i.iter().map(|i| i.w).sum::<f32>() - ROW_UNITS).abs() < 0.01)
        };
        let rows: Vec<_> = lines.iter().map(row).collect::<Option<_>>()?;
        (rows.len() == ROWS).then_some(Layout { rows })
    }

    pub fn lines(&self) -> Vec<String> {
        let item = |i: &Item| if i.w == 1.0 { i.name.clone() } else { format!("{}:{}", i.name, i.w) };
        self.rows.iter().map(|r| r.iter().map(item).collect::<Vec<_>>().join(" ")).collect()
    }

    /// The keys, row by row. Everything below names a key by its place here.
    pub fn keys(&self) -> Vec<KeyDef> {
        let mut out = Vec::new();
        for (row, items) in self.rows.iter().enumerate() {
            let mut x = 0.0;
            for (place, i) in items.iter().enumerate() {
                if let Some((cap, third)) = cap(&i.name) {
                    out.push(KeyDef { row, x, w: i.w, cap, extra: extra(cap, row, place), third });
                }
                x += i.w;
            }
        }
        out
    }

    fn at(&self, mut key: usize) -> Option<(usize, usize)> {
        for (r, row) in self.rows.iter().enumerate() {
            if key < row.len() {
                return Some((r, key));
            }
            key -= row.len();
        }
        None
    }

    pub fn name(&self, key: usize) -> Option<&str> {
        self.at(key).map(|(r, i)| self.rows[r][i].name.as_str())
    }

    pub fn change(&mut self, key: usize, name: &str) {
        if let (Some((r, i)), Some(_)) = (self.at(key), cap(name)) {
            self.rows[r][i].name = name.into();
        }
    }

    /// The two change places but not widths, so every row stays full.
    pub fn swap(&mut self, a: usize, b: usize) {
        if let (Some((ra, a)), Some((rb, b))) = (self.at(a), self.at(b)) {
            let name = self.rows[ra][a].name.clone();
            self.rows[ra][a].name = std::mem::replace(&mut self.rows[rb][b].name, name);
        }
    }

    /// Wider or narrower, at the cost of the key beside it. False if there is
    /// no room.
    pub fn widen(&mut self, key: usize, by: f32) -> bool {
        let Some((r, i)) = self.at(key) else { return false };
        let row = &mut self.rows[r];
        // The next key that can give or take, or else the one before.
        let fits = |j: &usize| row[*j].w - by >= NARROWEST;
        let Some(j) = (i + 1..row.len()).find(fits).or_else(|| (0..i).rev().find(fits)) else { return false };
        if row[i].w + by < NARROWEST {
            return false;
        }
        row[i].w += by;
        row[j].w -= by;
        true
    }

    /// Makes two keys of one. False if it is too narrow.
    pub fn split(&mut self, key: usize) -> bool {
        let Some((r, i)) = self.at(key) else { return false };
        let w = self.rows[r][i].w;
        if w < 2.0 * NARROWEST {
            return false;
        }
        let half = (w / 2.0 / STEP).floor() * STEP;
        self.rows[r][i].w = w - half;
        let new = Item { w: half, ..self.rows[r][i].clone() };
        self.rows[r].insert(i + 1, new);
        true
    }

    /// Takes a key away and gives its room to the one beside it. False if it
    /// is the last in its row.
    pub fn remove(&mut self, key: usize) -> bool {
        let Some((r, i)) = self.at(key) else { return false };
        let row = &mut self.rows[r];
        if row.len() < 2 {
            return false;
        }
        let gone = row.remove(i);
        row[i.saturating_sub(1)].w += gone.w;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(l: &Layout) {
        assert_eq!(Layout::read(&l.lines()).as_ref(), Some(l), "{:?}", l.lines());
        assert_eq!(l.keys().len(), l.rows.iter().map(Vec::len).sum::<usize>());
    }

    #[test]
    fn every_ready_made_layout_is_whole() {
        for name in Layout::names() {
            let l = Layout::ready(name).unwrap();
            full(&l);
            let has = |c: Cap| l.keys().iter().any(|k| k.cap == c);
            for k in [Key::Enter, Key::Backspace, Key::Escape, Key::Left, Key::Delete] {
                assert!(has(Cap::Key(k)), "{name}: {k:?}");
            }
            let mut chars = Vec::new();
            for k in l.keys() {
                for c in [Some(k.cap), k.extra, k.third.map(|c| Cap::Char(c, c))].into_iter().flatten() {
                    if let Cap::Char(a, b) = c {
                        chars.extend([a, b]);
                    }
                }
            }
            let missing: String = (' '..='~').filter(|c| !chars.contains(c)).collect();
            assert_eq!(missing, "", "{name}");
            assert!(l.keys().iter().all(|k| k.third.is_none()) || has(Cap::Mod(Sticky::AltGr)));
        }
    }

    #[test]
    fn every_choice_can_be_picked() {
        for page in 0..CHOICES.len() {
            let l = Layout::choices(page);
            full(&l);
            assert_eq!(l.keys().len(), 75);
        }
        assert_eq!(Layout::choices(2), Layout::choices(0));
    }

    #[test]
    fn changes_keep_every_row_full() {
        let mut l = Layout::default();
        let find = |l: &Layout, n: &str| (0..).find(|i| l.name(*i) == Some(n)).unwrap();
        let (q, space) = (find(&l, "q"), find(&l, "Space"));
        l.swap(q, space);
        assert_eq!((l.name(q), l.name(space)), (Some("Space"), Some("q")));
        l.swap(q, space);
        assert!(l.split(space) && l.name(space + 1) == Some("Space"));
        l.change(space + 1, "é");
        assert!(l.widen(space, 0.25) && l.widen(space + 1, -0.25));
        assert!(!l.widen(q, -0.25), "too narrow already");
        let enter = find(&l, "Enter");
        assert!(l.remove(enter));
        full(&l);
        let mut row = find(&l, "a");
        while l.remove(row) {
            row = row.saturating_sub(1).max(find(&l, "\\|") + 1);
        }
        full(&l);
        l.change(0, "nonsense");
        assert_eq!(l.name(0), Some("Esc"));
        l.widen(9999, 0.25);
        full(&l);
    }

    #[test]
    fn damaged_layouts_are_refused() {
        let good = Layout::default().lines();
        for (row, bad) in [(0, "Esc"), (1, ""), (2, "Caps:NaN a"), (3, "Shift:15 "), (4, "Space:-1 Space:16"), (4, "abcd:15")] {
            let mut l = good.clone();
            l[row] = bad.into();
            assert_eq!(Layout::read(&l), None, "{bad}");
        }
        assert_eq!(Layout::read(&good[..4]), None);
        assert!(Layout::read(&good).is_some());
    }
}
