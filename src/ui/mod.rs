//! Everything the app draws itself: glass, raised keys, one accent, in the colors a
//! person picks.

mod dashboard;
pub mod dock;
mod draw;
pub mod drag;
pub mod gesture;
mod grip;
pub mod keyboard;
mod mark;
pub mod mixing;
mod picker;
mod release;
pub mod photo;
mod settings;
pub mod star;
pub mod theme;
mod toolbar;
pub mod updates;
pub mod wrist;

pub use dashboard::Dashboard;
pub use draw::{Canvas, Rect};
pub use grip::Grip;
pub use mark::{app_icon, shrunk};
pub use picker::{Picker, PER_PAGE};
pub use release::Release;
pub use settings::Settings;
pub use theme::{Mix, Mixer, Theme, READY};
pub use toolbar::Toolbar;

use crate::config::{Knob, ScreenConfig, LAYOUTS};
use crate::luma::Leeway;
use crate::place::Anchor;
use crate::update::Now;
use crate::widget::{Bars, Edge, Status};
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
    TogglePassthrough,
    ToggleBlockInput,
    /// Ends the last one, pressed with both hands.
    Release,
    /// Where the drag bar is. None goes by the general setting.
    PlaceBar(Option<Edge>),
    /// Makes a Luma of the screen, or an ordinary one again.
    ToggleLuma,
    /// How closely all Lumas follow the view.
    Leeway(Leeway),
    /// Something on the panel beside the wrist menu.
    Dock(dock::Press),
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
    Layout(usize),
    SaveLayout,
    ToggleAutostart,
    /// Opens the page of colors, and leads back.
    ToggleTheme,
    ReadyTheme(usize),
    OwnTheme,
    Mix(Mix),
    /// Opens the page about new versions, and leads back.
    ToggleUpdates,
    ToggleAutoUpdate,
    /// Looks for a new version, gets it or restarts into it, whatever comes next.
    UpdateNow,
    MoreNews,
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
    pub theme: Theme,
    /// While the page of colors is open.
    pub mixer: Option<Mixer>,
    /// The last theme the person mixed.
    pub own_theme: Option<Theme>,
    /// The screen the toolbar and settings belong to. Rounded, and without its
    /// position, so that changes too small to see do not cause a redraw.
    pub screen: ScreenConfig,
    pub stays: Stays,
    /// The hand or tracker the screen is attached to.
    pub device: String,
    pub settings_open: bool,
    pub leeway: Leeway,
    pub bars: Bars,
    pub choices: Vec<Choice>,
    pub page: usize,
    /// The picker changes a screen instead of adding one.
    pub replacing: bool,
    pub status: Status,
    pub gesture_open: bool,
    /// Which layouts have something saved.
    pub layouts: [bool; LAYOUTS],
    /// The next layout pressed is saved over.
    pub saving: bool,
    pub autostart: bool,
    /// While the page about new versions is open: how far its text was turned.
    pub updates: Option<usize>,
    /// Only filled in while the dashboard is open.
    pub update: Now,
    pub auto_update: bool,
    /// Something that went wrong, in words the person can act on.
    pub notice: Option<String>,
}

impl View {
    /// Whether the drag bar is a part of the toolbar.
    pub fn bar_inside(&self) -> bool {
        self.bars.on(self.screen.bar_edge) == Some(Edge::Bottom)
    }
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
pub fn dot(theme: &Theme) -> Pixmap {
    let mut c = Canvas::new(64, 64, theme);
    c.circle(32.0, 32.0, 28.0, draw::with(theme.accent, 90));
    c.circle(32.0, 32.0, 17.0, [20, 21, 24, 200]);
    c.circle(32.0, 32.0, 14.0, [255, 255, 255, 255]);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Offer, Phase};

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
            check(Toolbar, &View { bars: Bars { windows: false, ..Bars::default() }, ..v.clone() });
            check(Settings, &v);
            check(Settings, &View { screen: ScreenConfig { luma: true, ..Default::default() }, ..v.clone() });
            check(Picker, &v);
            check(Dashboard, &v);
            check(Dashboard, &View { mixer: Some(Mixer::new(Theme::default())), own_theme: Some(Theme::default()), ..View::default() });
            for update in [Now::default(), Now { offer: Some(Offer::example()), phase: Phase::Ready, ..Now::default() }] {
                check(Dashboard, &View { updates: Some(1), update: update.clone(), ..View::default() });
                check(Dashboard, &View { update, ..View::default() });
            }
            v = View::default();
        }
    }

    #[test]
    #[ignore = "a stopwatch, not a check"]
    fn how_long_the_colors_take() {
        let mut m = Mixer::new(READY[1].1);
        let touch = |a| Touch { hover: [Some(a), None], ..Touch::default() };
        for step in 0..6 {
            if step > 1 {
                m.set(if step < 4 { Mix::Hue } else { Mix::GlassHue }, 0.1 * step as f32);
            }
            let v = View { theme: m.theme, mixer: Some(m), own_theme: Some(m.theme), ..View::default() };
            let clock = std::time::Instant::now();
            Dashboard.draw(&v, touch(Action::Mix(Mix::Hue)));
            println!("page {step} {:?}", clock.elapsed());
            let clock = std::time::Instant::now();
            Toolbar.draw(&v, Touch::default());
            println!("toolbar {step} {:?}", clock.elapsed());
            let main = View { mixer: None, ..v };
            Dashboard.draw(&main, Touch::default());
            let clock = std::time::Instant::now();
            Dashboard.draw(&main, touch(Action::BringHere));
            println!("main {step} {:?}", clock.elapsed());
        }
    }
}
