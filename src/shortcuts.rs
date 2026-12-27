//! Buttons on the wrist that press keys, for programs that react to a key
//! wherever it is pressed, such as Discord.

use crate::widget::Mods;
use serde::{Deserialize, Serialize};

/// As many as fit under the menu.
pub const MOST: usize = 6;

/// The keys to choose from, 13 to a row, with Windows' numbers for them.
pub const KEYS: [(&str, u16); 78] = [
    ("A", 0x41), ("B", 0x42), ("C", 0x43), ("D", 0x44), ("E", 0x45), ("F", 0x46), ("G", 0x47),
    ("H", 0x48), ("I", 0x49), ("J", 0x4a), ("K", 0x4b), ("L", 0x4c), ("M", 0x4d),
    ("N", 0x4e), ("O", 0x4f), ("P", 0x50), ("Q", 0x51), ("R", 0x52), ("S", 0x53), ("T", 0x54),
    ("U", 0x55), ("V", 0x56), ("W", 0x57), ("X", 0x58), ("Y", 0x59), ("Z", 0x5a),
    ("1", 0x31), ("2", 0x32), ("3", 0x33), ("4", 0x34), ("5", 0x35), ("6", 0x36), ("7", 0x37),
    ("8", 0x38), ("9", 0x39), ("0", 0x30), ("Space", 0x20), ("Enter", 0x0d), ("Tab", 0x09),
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75), ("F7", 0x76),
    ("F8", 0x77), ("F9", 0x78), ("F10", 0x79), ("F11", 0x7a), ("F12", 0x7b), ("Esc", 0x1b),
    ("F13", 0x7c), ("F14", 0x7d), ("F15", 0x7e), ("F16", 0x7f), ("F17", 0x80), ("F18", 0x81), ("F19", 0x82),
    ("F20", 0x83), ("F21", 0x84), ("F22", 0x85), ("F23", 0x86), ("F24", 0x87), ("Del", 0x2e),
    ("Ins", 0x2d), ("Home", 0x24), ("End", 0x23), ("PgUp", 0x21), ("PgDn", 0x22), ("Left", 0x25), ("Right", 0x27),
    ("Up", 0x26), ("Down", 0x28), ("Pause", 0x13), ("PrtSc", 0x2c), ("Back", 0x08), ("`", 0xc0),
];

/// What a shortcut is for: its name, its picture and how to set it up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Mute,
    Deafen,
    Clip,
    Record,
    Screenshot,
    Camera,
    Music,
    Scene,
    /// Named after its keys.
    Keys,
}

impl Kind {
    pub const ALL: [Kind; 9] =
        [Kind::Mute, Kind::Deafen, Kind::Clip, Kind::Record, Kind::Screenshot, Kind::Camera, Kind::Music, Kind::Scene, Kind::Keys];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Mute => "Mute",
            Kind::Deafen => "Deafen",
            Kind::Clip => "Clip",
            Kind::Record => "Record",
            Kind::Screenshot => "Screenshot",
            Kind::Camera => "Camera",
            Kind::Music => "Music",
            Kind::Scene => "Scene",
            Kind::Keys => "Keys",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Kind::Mute => "In Discord, open User Settings, then Keybinds. Add a keybind for Toggle Mute, click its box and press Try here. Leave that page to switch it on.",
            Kind::Deafen => "In Discord, open User Settings, then Keybinds. Add a keybind for Toggle Deafen, click its box and press Try here. Leave that page to switch it on.",
            _ => "Set the same keys in the program that should react. F13 to F24 are on no ordinary keyboard, so they rarely clash with anything.",
        }
    }

    /// The one some steps further along, round and round.
    pub fn step(self, by: isize) -> Kind {
        let i = Kind::ALL.iter().position(|k| *k == self).unwrap_or(0) as isize;
        Kind::ALL[(i + by).rem_euclid(Kind::ALL.len() as isize) as usize]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub kind: Kind,
    /// A name from `KEYS`.
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

impl Shortcut {
    /// A new one, unlike the others and on a key nothing else uses.
    pub fn new(others: &[Shortcut]) -> Shortcut {
        let kind = Kind::ALL.into_iter().find(|k| others.iter().all(|o| o.kind != *k)).unwrap_or(Kind::Keys);
        let free = |k: &String| others.iter().all(|o| o.key != *k);
        let key = (13..=24).map(|n| format!("F{n}")).find(free).unwrap_or_else(|| "F13".into());
        Shortcut { kind, key, ..Shortcut::default() }
    }

    pub fn is_sane(&self) -> bool {
        self.number().is_some()
    }

    /// Windows' number for the key.
    pub fn number(&self) -> Option<u16> {
        KEYS.iter().find(|(name, _)| *name == self.key).map(|k| k.1)
    }

    pub fn mods(&self) -> Mods {
        Mods { ctrl: self.ctrl, alt: self.alt, shift: self.shift, win: self.win }
    }

    /// "Ctrl+Shift+M".
    pub fn keys(&self) -> String {
        let held = [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+"), (self.win, "Win+")];
        held.iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect::<String>() + &self.key
    }

    pub fn name(&self) -> String {
        if self.kind == Kind::Keys { self.keys() } else { self.kind.name().into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_all_different() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(KEYS[..i].iter().all(|b| a.0 != b.0 && a.1 != b.1), "{a:?}");
        }
    }

    #[test]
    fn new_ones_do_not_clash() {
        let mut all = Vec::new();
        for _ in 0..MOST {
            all.push(Shortcut::new(&all));
        }
        assert_eq!((all[0].name().as_str(), all[0].keys().as_str()), ("Mute", "F13"));
        assert_eq!((all[1].name().as_str(), all[1].keys().as_str()), ("Deafen", "F14"));
        assert!(all.iter().all(Shortcut::is_sane));
    }

    #[test]
    fn it_is_named_after_its_keys_if_nothing_else() {
        let s = Shortcut { kind: Kind::Keys, key: "M".into(), ctrl: true, shift: true, ..Default::default() };
        assert_eq!(s.name(), "Ctrl+Shift+M");
        assert_eq!((s.number(), s.kind.step(1), Kind::Mute.step(-1)), (Some(0x4d), Kind::Mute, Kind::Keys));
        assert!(!Shortcut::default().is_sane());
    }
}
