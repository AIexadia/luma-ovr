//! The panel beside the wrist menu, to make windows, choose what they show and
//! turn them into Lumas.

use super::draw::*;
use super::star::{self, Icon};
use super::Theme;
use crate::luma::{Leeway, Lumas, Show, Side};
use tiny_skia::Pixmap;

pub const SIZE: (u32, u32) = (760, 900);
const PLATE: Rect = Rect::new(20.0, 14.0, 720.0, 846.0);
const LEFT: f32 = 48.0;
const WIDE: f32 = 664.0;
/// Rows on one page of windows, and of apps.
pub const WINDOWS: usize = 4;
pub const APPS: usize = 6;
const DARK: Rgba = [0x17, 0x18, 0x1b, 255];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Windows,
    /// What a window shows: a new one, or the one with this number.
    Apps(Option<u64>),
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Close,
    Go(Page),
    /// One screenful up or down the list.
    Turn(bool),
    /// Makes the window a Luma, or an ordinary one again.
    Star(u64),
    Remove(u64),
    /// Something from the list of apps.
    App(usize),
    /// Whether what is picked next becomes a Luma.
    AsLuma(bool),
    Side(Side),
    Show(Show),
    Leeway(Leeway),
    /// The slider for how far a Luma can be moved.
    Tug,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: u64,
    pub title: String,
    pub icon: Option<Icon>,
    pub monitor: bool,
    pub luma: bool,
    /// It hangs in the view now.
    pub out: bool,
    /// Its program is not running.
    pub asleep: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub title: String,
    pub detail: String,
    pub icon: Option<Icon>,
    pub monitor: bool,
    /// Already on a screen.
    pub used: bool,
}

/// Everything visible. Only what is on this page of a list is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    pub theme: Theme,
    pub page: Page,
    pub windows: Vec<Window>,
    /// The number of each app in the whole list goes on from this one.
    pub first: usize,
    pub apps: Vec<App>,
    pub above: bool,
    pub below: bool,
    pub as_luma: bool,
    pub lumas: Lumas,
    /// Where the stars are now, chosen or not.
    pub side: Side,
    pub hover: [Option<Press>; 2],
    pub pressed: [Option<Press>; 2],
}

const HEAD: Rect = Rect::new(LEFT + WIDE - 64.0, 40.0, 64.0, 64.0);
const NEW: Rect = Rect::new(LEFT, 730.0, WIDE, 92.0);

fn window_row(i: usize) -> Rect {
    Rect::new(LEFT, 130.0 + i as f32 * 122.0, WIDE, 110.0)
}

/// One of `n` choices side by side in a well.
fn segment(i: usize, n: usize, y: f32) -> Rect {
    let w = (WIDE - 12.0) / n as f32;
    Rect::new(LEFT + 6.0 + i as f32 * w, y + 6.0, w, 66.0)
}

const SETS: [(&str, f32); 3] = [("Stars beside the wrist menu", 160.0), ("Animation", 316.0), ("Lumas follow your view", 472.0)];
/// The slider below those, and the radius of its knob.
const TUG: f32 = 628.0;
const R: f32 = 21.0;

/// Its position for a point on the panel, 0 to 1.
pub fn slide(x: f32) -> f32 {
    ((x - LEFT - R) / (WIDE - 2.0 * R)).clamp(0.0, 1.0)
}

impl Dock {
    fn app_row(&self, i: usize) -> Rect {
        let top = if self.page == Page::Apps(None) { 222.0 } else { 130.0 };
        Rect::new(LEFT, top + i as f32 * 84.0, WIDE, 76.0)
    }

    pub fn targets(&self) -> Vec<(Press, Rect)> {
        let mut t = Vec::new();
        let beside = HEAD.shift(-76.0, 0.0);
        match self.page {
            Page::Windows => {
                t.extend([(Press::Close, HEAD), (Press::Go(Page::Settings), beside)]);
                for (i, w) in self.windows.iter().enumerate() {
                    let r = window_row(i);
                    // Over the row, so they come first.
                    t.push((Press::Star(w.id), Rect::new(r.x + r.w - 172.0, r.y + 17.0, 76.0, 76.0)));
                    t.push((Press::Remove(w.id), Rect::new(r.x + r.w - 88.0, r.y + 17.0, 76.0, 76.0)));
                    t.push((Press::Go(Page::Apps(Some(w.id))), Rect::new(r.x, r.y, r.w - 180.0, r.h)));
                }
                t.push((Press::Go(Page::Apps(None)), NEW));
            }
            Page::Apps(of) => {
                t.push((Press::Go(Page::Windows), HEAD));
                if of.is_none() {
                    t.extend([false, true].map(|on| (Press::AsLuma(on), segment(on as usize, 2, 126.0))));
                }
                t.extend((0..self.apps.len()).map(|i| (Press::App(self.first + i), self.app_row(i))));
            }
            Page::Settings => {
                t.push((Press::Go(Page::Windows), HEAD));
                t.extend(Side::ALL.iter().enumerate().map(|(i, s)| (Press::Side(*s), segment(i, 3, SETS[0].1 + 24.0))));
                t.extend(Show::ALL.iter().enumerate().map(|(i, s)| (Press::Show(*s), segment(i, 4, SETS[1].1 + 24.0))));
                t.extend(Leeway::ALL.iter().enumerate().map(|(i, l)| (Press::Leeway(*l), segment(i, 3, SETS[2].1 + 24.0))));
                t.push((Press::Tug, Rect::new(LEFT - 20.0, TUG + 16.0, WIDE + 40.0, 68.0)));
            }
        }
        // Between the rows and the key below them.
        let y = if self.page == Page::Windows { 636.0 } else { 744.0 };
        if self.above {
            t.push((Press::Turn(false), Rect::new(LEFT, y, 160.0, 76.0)));
        }
        if self.below {
            t.push((Press::Turn(true), Rect::new(LEFT + WIDE - 160.0, y, 160.0, 76.0)));
        }
        t
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Press> {
        self.targets().into_iter().find(|(_, r)| r.contains(x, y)).map(|(p, _)| p)
    }

    fn look(&self, p: Press, on: bool) -> Key {
        match () {
            _ if self.pressed.contains(&Some(p)) => Key::Down,
            _ if on => Key::On(self.theme.accent),
            _ if self.hover.contains(&Some(p)) => Key::Hover,
            _ => Key::Idle,
        }
    }

    fn badge(&self, c: &mut Canvas, r: Rect, icon: &Option<Icon>, monitor: bool, name: &str) {
        c.well(r, r.w * 0.3);
        match icon {
            _ if monitor => c.icon(icon::MONITOR, r.center(), r.w * 0.56, with(self.theme.accent, 255)),
            Some(i) => star::icon(c, i, r.inset(r.w * 0.17)),
            None => c.text_centered(Face::Title(600.0), r.w * 0.42, r.center(), SOFT, &star::letter(name)),
        }
    }

    fn light(&self, p: Press) -> u8 {
        if self.pressed.contains(&Some(p)) { 10 } else if self.hover.contains(&Some(p)) { 36 } else { 15 }
    }

    pub fn draw(&self) -> Pixmap {
        let mut c = Canvas::plates(SIZE.0, SIZE.1, &self.theme, &[(PLATE, 56.0, true)]);
        let title = match self.page {
            Page::Windows => "Windows",
            Page::Apps(None) => "New window",
            Page::Apps(_) => "Show something else",
            Page::Settings => "Luma settings",
        };
        c.text(Face::Title(400.0), 40.0, (LEFT + 4.0, 73.0), INK, title);
        match self.page {
            Page::Windows if self.windows.is_empty() => {
                c.icon(icon::STAR, (380.0, 300.0), 84.0, [255, 255, 255, 90]);
                c.text_centered(Face::Body(600.0), 30.0, (380.0, 392.0), SOFT, "No windows yet");
                c.text_centered(Face::Body(400.0), 26.0, (380.0, 434.0), SOFT, "Make one and choose what it shows");
            }
            Page::Windows => self.windows.iter().enumerate().for_each(|(i, w)| self.window(&mut c, window_row(i), w)),
            Page::Apps(of) => {
                if of.is_none() {
                    c.well(Rect::new(LEFT, 126.0, WIDE, 78.0), 30.0);
                }
                self.apps.iter().enumerate().for_each(|(i, a)| self.app(&mut c, self.app_row(i), self.first + i, a));
            }
            Page::Settings => {
                for (label, y) in SETS {
                    c.text(Face::Body(500.0), 28.0, (LEFT + 4.0, y), INK, label);
                    c.well(Rect::new(LEFT, y + 24.0, WIDE, 78.0), 30.0);
                }
                self.tug(&mut c);
                let help = [
                    "Hold the trigger on a star for its settings.",
                    "Move or throw a Luma further than this to put it away.",
                    "Hold it and push the stick sideways to resize it.",
                ];
                for (i, l) in help.iter().enumerate() {
                    c.text(Face::Body(400.0), 25.0, (LEFT + 4.0, 756.0 + i as f32 * 34.0), SOFT, l);
                }
            }
        }
        for (p, r) in self.targets() {
            let choice = match p {
                Press::AsLuma(on) => Some((on == self.as_luma, if on { "Luma" } else { "Window" })),
                Press::Side(s) => Some((s == self.side, s.name())),
                Press::Show(s) => Some((s == self.lumas.show, s.name())),
                Press::Leeway(l) => Some((l == self.lumas.leeway, l.name())),
                _ => None,
            };
            if let Some((on, label)) = choice {
                if on {
                    c.flat(r, 24.0, INK);
                } else if self.hover.contains(&Some(p)) {
                    c.flat(r, 24.0, [255, 255, 255, 26]);
                }
                c.text_centered(Face::Body(600.0), 27.0, r.center(), if on { DARK } else { SOFT }, label);
                continue;
            }
            match p {
                Press::Go(Page::Apps(None)) => {
                    let key = self.look(p, true);
                    let ink = if let Key::On(a) = key { ink_on(a) } else { INK };
                    let (x, y) = c.key(r, 30.0, key).center();
                    c.icon(icon::PLUS, (x - 106.0, y), 32.0, ink);
                    c.text_centered(Face::Body(600.0), 30.0, (x + 16.0, y), ink, "New window");
                }
                Press::Close | Press::Turn(_) | Press::Go(Page::Settings | Page::Windows) => {
                    let face = c.key(r, 22.0, self.look(p, false));
                    let path = match p {
                        Press::Close => icon::CLOSE,
                        Press::Go(Page::Settings) => icon::SLIDERS,
                        Press::Turn(true) => icon::NEXT,
                        _ => icon::PREVIOUS,
                    };
                    c.icon(path, face.center(), 30.0, INK);
                }
                _ => {}
            }
        }
        c.finish()
    }

    fn tug(&self, c: &mut Canvas) {
        c.text(Face::Body(500.0), 28.0, (LEFT + 4.0, TUG), INK, "Move it this far to put it away");
        let value = if self.lumas.tug < 0.995 { format!("{:.0} cm", self.lumas.tug * 100.0) } else { "1 m".into() };
        let w = Canvas::text_width(Face::Body(600.0), 28.0, &value);
        c.text(Face::Body(600.0), 28.0, (LEFT + WIDE - 4.0 - w, TUG), INK, &value);
        let (x, y) = (LEFT + R + self.lumas.tug_knob() * (WIDE - 2.0 * R), TUG + 50.0);
        c.well(Rect::new(LEFT, y - 8.0, WIDE, 16.0), 8.0);
        c.pill(Rect::new(LEFT, y - 8.0, x - LEFT, 16.0), self.theme.accent);
        let live = [self.hover, self.pressed].iter().any(|h| h.contains(&Some(Press::Tug)));
        c.knob(x, y, if live { R + 3.0 } else { R });
    }

    fn window(&self, c: &mut Canvas, r: Rect, w: &Window) {
        let change = Press::Go(Page::Apps(Some(w.id)));
        c.flat(r, 30.0, [255, 255, 255, self.light(change)]);
        self.badge(c, Rect::new(r.x + 15.0, r.y + 17.0, 76.0, 76.0), &w.icon, w.monitor, &w.title);
        let (x, room) = (r.x + 110.0, r.w - 110.0 - 184.0);
        let title = Canvas::fit(Face::Body(600.0), 27.0, room, &w.title);
        c.text(Face::Body(600.0), 27.0, (x, r.y + 39.0), INK, &title);
        // Says what each button does while it is pointed at.
        let star = Press::Star(w.id);
        let on = |p: Press| self.hover.contains(&Some(p));
        let line = match () {
            _ if on(star) && w.luma => "Make it a window again",
            _ if on(star) => "Make it a Luma",
            _ if on(Press::Remove(w.id)) => "Remove it",
            _ if on(change) => "Show something else",
            _ if w.asleep => "Not open on your PC",
            _ if w.luma && w.out => "Luma, open",
            _ if w.luma => "Luma",
            _ => "Window",
        };
        c.text(Face::Body(400.0), 24.0, (x, r.y + 75.0), SOFT, &Canvas::fit(Face::Body(400.0), 24.0, room, line));
        for (p, r) in [(star, 172.0), (Press::Remove(w.id), 88.0)].map(|(p, from)| (p, Rect::new(r.x + r.w - from, r.y + 17.0, 76.0, 76.0))) {
            let key = self.look(p, p == star && w.luma);
            let ink = if let Key::On(a) = key { ink_on(a) } else { INK };
            let face = c.key(r.inset(3.0), 24.0, key);
            c.icon(if p == star { icon::STAR } else { icon::CLOSE }, face.center(), if p == star { 38.0 } else { 28.0 }, ink);
        }
    }

    fn app(&self, c: &mut Canvas, r: Rect, n: usize, a: &App) {
        c.flat(r, 26.0, [255, 255, 255, self.light(Press::App(n))]);
        self.badge(c, Rect::new(r.x + 10.0, r.y + 10.0, 56.0, 56.0), &a.icon, a.monitor, &a.detail);
        let (x, room) = (r.x + 84.0, r.w - 104.0);
        let detail = if a.used { "Already open" } else { &a.detail };
        let mid = if detail.is_empty() { r.y + 38.0 } else { r.y + 27.0 };
        c.text(Face::Body(600.0), 25.0, (x, mid), INK, &Canvas::fit(Face::Body(600.0), 25.0, room, &a.title));
        c.text(Face::Body(400.0), 21.0, (x, r.y + 54.0), SOFT, &Canvas::fit(Face::Body(400.0), 21.0, room, detail));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_never_overlap_or_leave_the_panel() {
        let window = |id| Window { id, title: "A window with a rather long title".into(), icon: None, monitor: false, luma: id % 2 == 0, out: false, asleep: false };
        let app = App { title: "An app".into(), detail: "app".into(), icon: None, monitor: false, used: false };
        for page in [Page::Windows, Page::Apps(None), Page::Apps(Some(1)), Page::Settings] {
            let lists = page != Page::Settings;
            let mut d = Dock {
                theme: Theme::default(),
                page,
                windows: (0..WINDOWS as u64).map(window).collect(),
                first: 6,
                apps: vec![app.clone(); APPS],
                above: lists,
                below: lists,
                as_luma: true,
                lumas: Lumas::default(),
                side: Side::Left,
                hover: [None; 2],
                pressed: [None; 2],
            };
            let t = d.targets();
            for (i, (a, r)) in t.iter().enumerate() {
                assert!(r.x >= PLATE.x && r.y >= PLATE.y && r.x + r.w <= PLATE.x + PLATE.w && r.y + r.h <= PLATE.y + PLATE.h, "{a:?} {r:?}");
                assert_eq!(d.hit(r.center().0, r.center().1), Some(*a));
                for (b, s) in &t[i + 1..] {
                    let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                    assert!(apart, "{a:?} and {b:?}");
                }
            }
            d.hover[1] = Some(t[0].0);
            d.draw();
        }
    }
}
