//! Everything the app draws itself: smoked glass, raised keys, one accent.

mod dashboard;
mod draw;
pub mod photo;
mod settings;
mod toolbar;

pub use dashboard::Dashboard;
pub use draw::{Canvas, Rect};
pub use settings::Settings;
pub use toolbar::Toolbar;

use crate::config::{Config, Knob};

use tiny_skia::Pixmap;

/// Things a person can press on the app's own panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Grab,
    NextMonitor,
    Smaller,
    Bigger,
    ToggleSettings,
    Slide(Knob),
    Rate(u32),
    ToggleLock,
    ToggleVisible,
    TakePicture,
    BringHere,
    Accent(usize),
    Quit,
}

pub const RATES: [u32; 4] = [15, 30, 60, 0];
pub const ACCENTS: [[u8; 3]; 5] =
    [[0xff, 0x6a, 0x45], [0x4c, 0xc4, 0xff], [0xff, 0xd1, 0x66], [0xf4, 0x8f, 0xb8], [0xf2, 0xf2, 0xee]];

/// What the panels show.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub monitor: usize,
    pub monitors: usize,
    /// The screen's settings, rounded so that changes too small to see do not
    /// cause a redraw.
    pub config: Config,
    pub settings_open: bool,
    /// Something that went wrong, in words the person can act on.
    pub notice: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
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
