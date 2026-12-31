//! What a panel of the app's own (keyboard, wrist menu, toolbar) must provide.
//! The app looks after overlays, textures, pointers and grabbing. Widgets know
//! nothing about Windows or SteamVR, so they can be tested anywhere.

use crate::click::Click;
use crate::paste::News;
use crate::place::Placement;
use crate::melody::Note;
use crate::space::Pose;
use crate::ui::Theme;
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

/// A controller or tracker, on or recently on.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// "left", "right" or a tracker's serial number. Stable between runs.
    pub id: String,
    /// "Left hand", "Hip" and so on.
    pub label: String,
    /// Same coordinates as everything else. None while it is not tracked. For
    /// a hand this is the controller itself, not the pointing ray.
    pub pose: Option<Pose>,
    /// 0 to 1, if the device tells.
    pub battery: Option<f32>,
    pub charging: bool,
    /// A controller that can play notes, not only vibrate.
    pub sings: bool,
}

/// A tracker's name from what SteamVR calls its kind, such as
/// "vive_tracker_waist". `n` tells apart those without a role.
pub fn tracker_label(kind: &str, n: usize) -> String {
    let role = kind.strip_prefix("vive_tracker_").unwrap_or_default().replace('_', " ");
    match role.as_str() {
        "" | "undefined" | "handed" => format!("Tracker {n}"),
        "waist" => "Hip".into(),
        r => r[..1].to_uppercase() + &r[1..],
    }
}

/// What a widget sees each frame.
pub struct World<'a> {
    pub head: Pose,
    /// Seconds since the last frame.
    pub dt: f32,
    pub devices: &'a [Device],
    pub theme: Theme,
    /// How far carried panels trail behind the hand; pass to `Placement::update`.
    pub glide: f32,
    /// A hand holds or presses something, or both hands belong to SteamVR's
    /// dashboard or the camera.
    pub hands_busy: bool,
    /// A hand points at something that belongs to the wrist menu, beside it.
    pub beside: bool,
    pub status: Status,
    pub bars: Bars,
    /// Push here to have the app do something.
    pub out: &'a mut Vec<Command>,
}

impl World<'_> {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn find(&self) -> impl Fn(&str) -> Option<Pose> + '_ {
        |id| self.device(id).and_then(|d| d.pose)
    }
}

/// Which panels show the bar that the trigger drags them by. Without it only
/// the grip moves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bars {
    /// Where the bar is on windows that do not say so themselves. The wrist
    /// menu always does.
    pub edge: Edge,
    pub wrist: bool,
    /// Screens, the keyboard and every other menu.
    pub windows: bool,
}

impl Bars {
    /// Where the bar of a window is, if it has one. `own` is its own choice.
    pub fn on(&self, own: Option<Edge>) -> Option<Edge> {
        self.windows.then_some(own.unwrap_or(self.edge))
    }
}

/// The side of a panel that its drag bar is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];
    /// What a window can choose: the general setting, or its own.
    pub const CHOICES: [Option<Edge>; 5] = [None, Some(Edge::Bottom), Some(Edge::Top), Some(Edge::Left), Some(Edge::Right)];

    pub fn name(self) -> &'static str {
        match self {
            Edge::Bottom => "Bottom",
            Edge::Top => "Top",
            Edge::Left => "Left",
            Edge::Right => "Right",
        }
    }

    pub fn label(choice: Option<Edge>) -> &'static str {
        choice.map_or("Default", Edge::name)
    }

    /// The bar runs up and down.
    pub fn upright(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

impl Default for Bars {
    fn default() -> Self {
        Bars { edge: Edge::Bottom, wrist: true, windows: true }
    }
}

/// The state of the rest of the app, for buttons that show it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub screens: usize,
    pub all_locked: bool,
    pub all_hidden: bool,
    pub keyboard_open: bool,
    /// The panel of windows beside the wrist menu.
    pub dock_open: bool,
    /// Showing everything again also recenters it.
    pub auto_recenter: bool,
    /// How much the pointer is steadied, 0 to 1.
    pub smoothing: f32,
    /// How pasting into the game is going.
    pub paste: News,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Hand 0 is left, 1 is right. Strength 0 to 1.
    Buzz { hand: usize, strength: f32 },
    /// Has the controller itself play a note.
    Note { hand: usize, note: Note },
    /// The sound of a key.
    Click(Click),
    /// The panel of windows beside the wrist menu.
    ToggleDock,
    ToggleKeyboard,
    OpenKeyboard,
    ToggleLockAll,
    ToggleHideAll,
    /// The drag bar of the wrist menu.
    ToggleWristBar,
    /// The drag bars of everything else.
    ToggleWindowBars,
    /// Where those are, unless a window has its own choice.
    PlaceWindowBars(Edge),
    /// Brings everything around to where the person is and faces now.
    Recenter,
    ToggleAutoRecenter,
    /// How much to steady the pointer, 0 to 1. Kept with the next `Save`.
    Smooth(f32),
    /// Opens a picture frame between the hands.
    TakePicture,
    /// Pastes the clipboard's text into the running VR game.
    PasteToGame,
    /// Types one character on the PC, with any modifiers held.
    Char { c: char, mods: Mods },
    /// Presses a key that is not a character.
    Key { key: Key, mods: Mods },
    /// Taps a key, by Windows' number for it, long enough for programs that
    /// listen in the background to notice.
    Shortcut { key: u16, mods: Mods },
    /// A line for log.txt.
    Log(String),
    /// The widget's settings changed; the app saves soon.
    Save,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Backspace,
    Tab,
    Escape,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    /// The Windows key on its own.
    Win,
    /// F1 to F12.
    F(u8),
}

/// What a hand's pointer does on a widget. Positions are in pixels from the
/// top left, and may lie outside the panel while the trigger is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    /// Over the panel, trigger up. Sent every frame.
    Hover(f32, f32),
    Down(f32, f32),
    /// Trigger still down since `Down`. Sent every frame.
    Held(f32, f32),
    /// Trigger released. Not sent if the press was cancelled.
    Up(f32, f32),
    /// The thumbstick while pointing here, in rows to move; up is positive.
    /// Comes in addition to `Hover`.
    Scroll(f32),
    /// No longer pointing here, or the press was cancelled.
    Leave,
}

pub trait Widget {
    /// Short and unique; its settings are saved under this name.
    fn name(&self) -> &'static str;

    /// The picture's size in pixels. Must not change.
    fn pixels(&self) -> (u32, u32);

    /// Width in metres. The height follows from the picture.
    fn width(&self) -> f32;

    /// Where to draw it, or None to hide it.
    fn pose(&self) -> Option<Pose>;

    /// 0 to 1, for fading.
    fn opacity(&self) -> f32 {
        1.0
    }

    /// The hand it is attached to, which cannot sensibly point at it.
    fn worn_on(&self) -> Option<usize> {
        None
    }

    /// Return it to let people grab the panel with the grip and carry it.
    fn placement(&mut self) -> Option<&mut Placement> {
        None
    }

    /// While carried, sideways on the stick. Factor to multiply the width by.
    fn resize(&mut self, _factor: f32) {}

    /// True if a press here should carry the panel, as if by the grip. Not
    /// asked while its bar is switched off.
    fn is_handle(&self, _x: f32, _y: f32) -> bool {
        false
    }

    /// For panels that are opened and closed. Opening an open one brings it
    /// in front of the head, so it can always be fetched back.
    fn open(&mut self, _head: Pose) {}
    fn close(&mut self) {}
    fn is_open(&self) -> bool {
        true
    }

    /// Called once a frame, before the pointer events, shown or not.
    fn tick(&mut self, world: &mut World);

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World);

    /// A new picture, if it would differ from the last one returned.
    fn redraw(&mut self) -> Option<Pixmap>;

    /// The widget's own settings, kept in settings.json under its name.
    fn save(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackers_get_readable_names() {
        assert_eq!(tracker_label("vive_tracker_waist", 1), "Hip");
        assert_eq!(tracker_label("vive_tracker_left_foot", 1), "Left foot");
        assert_eq!(tracker_label("vive_tracker", 2), "Tracker 2");
        assert_eq!(tracker_label("", 3), "Tracker 3");
    }
}
