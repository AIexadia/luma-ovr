//! Everything the app draws itself: smoked glass, raised keys, one accent.

mod dashboard;
mod draw;
pub mod gesture;
pub mod keyboard;
mod picker;
pub mod photo;
mod settings;
mod toolbar;
pub mod wrist;

pub use dashboard::Dashboard;
pub use draw::{Canvas, Rect};
pub use picker::{Picker, PER_PAGE};
pub use settings::Settings;
pub use toolbar::Toolbar;

use crate::config::{Knob, ScreenConfig, LAYOUTS};
use crate::place::Anchor;
use crate::widget::Status;
use tiny_skia::Pixmap;

/// Things a person can press on the app's own panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    // A screen's toolbar and settings.
    Grab,
    Choose,
    Smaller,
    Bigger,
    ToggleSettings,
    ToggleLock,
    CloseScreen,
    Slide(Knob),
    Rate(u32),
    Stay(Stays),
    NextDevice,
    ToggleSnap,
    ToggleSavePower,
    ToggleAutoHide,
    ToggleHideBar,
    // The list of monitors and windows.
    Pick(usize),
    PreviousPage,
    NextPage,
    ClosePicker,
    // The dashboard tab.
    BringHere,
    ToggleHideAll,
    ToggleLockAll,
    AddScreen,
    ToggleKeyboard,
    TakePicture,
    OpenGesture,
    OpenZoom,
    Layout(usize),
    SaveLayout,
    ToggleAutostart,
    Accent(usize),
    Quit,
}

/// What a screen holds on to, without the details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stays {
    #[default]
    InRoom,
    Locked,
    Follows,
}

impl From<&Anchor> for Stays {
    fn from(a: &Anchor) -> Stays {
        match a {
            Anchor::Room => Stays::InRoom,
            Anchor::Locked { .. } => Stays::Locked,
            Anchor::Follow { .. } => Stays::Follows,
        }
    }
}

pub const RATES: [u32; 4] = [15, 30, 60, 0];
pub const ACCENTS: [[u8; 3]; 5] =
    [[0xff, 0x6a, 0x45], [0x4c, 0xc4, 0xff], [0xff, 0xd1, 0x66], [0xf4, 0x8f, 0xb8], [0xf2, 0xf2, 0xee]];

/// One row in the picker.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub title: String,
    /// The program, for windows.
    pub detail: String,
    pub monitor: bool,
    /// Already on a screen.
    pub used: bool,
}

/// What the panels show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub accent: [u8; 3],
    /// The screen the toolbar and settings belong to. Rounded, and without its
    /// position, so that changes too small to see do not cause a redraw.
    pub screen: ScreenConfig,
    pub stays: Stays,
    /// The hand or tracker the screen is attached to.
    pub device: String,
    pub settings_open: bool,
    pub choices: Vec<Choice>,
    pub page: usize,
    /// The picker changes a screen instead of adding one.
    pub replacing: bool,
    pub status: Status,
    pub gesture_open: bool,
    pub zoom_open: bool,
    /// Which layouts have something saved.
    pub layouts: [bool; LAYOUTS],
    /// The next layout pressed is saved over.
    pub saving: bool,
    pub autostart: bool,
    /// Something that went wrong, in words the person can act on.
    pub notice: Option<String>,
}

/// What each hand's pointer is doing on a panel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: [Option<Action>; 2],
    pub pressed: [Option<Action>; 2],
}

impl Touch {
    pub fn hovers(&self, a: Action) -> bool {
        self.hover.contains(&Some(a))
    }
    pub fn presses(&self, a: Action) -> bool {
        self.pressed.contains(&Some(a))
    }
}

pub trait Panel {
    const SIZE: (u32, u32);
    fn targets(&self, view: &View) -> Vec<(Action, Rect)>;
    fn draw(&self, view: &View, touch: Touch) -> Pixmap;

    fn hit(&self, view: &View, x: f32, y: f32) -> Option<Action> {
        self.targets(view).into_iter().find(|(_, r)| r.contains(x, y)).map(|(a, _)| a)
    }
}

/// A soft white beam that fades out along its length, for the pointer.
pub fn beam() -> Pixmap {
    let mut p = Pixmap::new(256, 16).unwrap();
    for (i, px) in p.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i % 256) as f32 / 255.0, (i / 256) as f32);
        let across = 1.0 - ((y - 7.5).abs() / 7.5).powi(2);
        let along = 0.12 + 0.78 * x * x;
        let a = (255.0 * across * along) as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(a, a, a, a).unwrap();
    }
    p
}

/// The dot where the pointer lands.
pub fn dot(accent: [u8; 3]) -> Pixmap {
    let mut c = Canvas::new(64, 64);
    c.circle(32.0, 32.0, 28.0, [accent[0], accent[1], accent[2], 90]);
    c.circle(32.0, 32.0, 17.0, [20, 21, 24, 200]);
    c.circle(32.0, 32.0, 14.0, [255, 255, 255, 255]);
    c.finish()
}

/// The app's icon: a bent, glowing screen on dark glass.
pub fn app_icon(accent: [u8; 3]) -> Pixmap {
    let mut c = Canvas::new(256, 256);
    c.glass(Rect::new(8.0, 8.0, 240.0, 240.0), 58.0);
    let [r, g, b] = accent;
    c.bent_screen(Rect::new(48.0, 80.0, 160.0, 80.0), 0.6, [r, g, b, 255]);
    c.pill(Rect::new(92.0, 192.0, 72.0, 14.0), accent);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<P: Panel>(p: P, v: &View) {
        let t = p.targets(v);
        for (i, (a, r)) in t.iter().enumerate() {
            assert!(r.x >= 14.0 && r.y >= 10.0 && r.x + r.w <= P::SIZE.0 as f32 - 14.0, "{a:?} {r:?}");
            assert!(r.y + r.h <= P::SIZE.1 as f32 - 20.0, "{a:?} {r:?}");
            for (b, s) in &t[i + 1..] {
                let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
        p.draw(v, Touch::default());
    }

    #[test]
    fn buttons_never_overlap_or_leave_their_panel() {
        let c = Choice { title: "A window".into(), detail: "app.exe".into(), monitor: false, used: false };
        let mut v = View { choices: vec![c; 20], page: 1, stays: Stays::Follows, ..View::default() };
        for _ in 0..2 {
            check(Toolbar, &v);
            check(Settings, &v);
            check(Picker, &v);
            check(Dashboard, &v);
            v = View::default();
        }
    }
}
