//! The menu for recording and tuning the wrist tap.
use super::draw::*;
use super::Theme;
use crate::tap::{Closeness, TAKES};
use crate::widget::Edge;
use tiny_skia::Pixmap;

pub const PIXELS: (u32, u32) = (840, 1284);
const LEFT: f32 = 68.0;
const WIDE: f32 = 704.0;
const GRAPH: Rect = Rect::new(LEFT, 230.0, WIDE, 210.0);
/// Where the choices for the bar are.
const PLACES: Rect = Rect::new(LEFT, 1096.0, WIDE, 90.0);
const CHOICES: [(Closeness, &str); 3] = [(Closeness::Loose, "Loose"), (Closeness::Close, "Close"), (Closeness::Exact, "Exact")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Close,
    /// Starts recording, or stops it.
    Record,
    Closeness(Closeness),
    Toggle,
    /// Where the drag bar is. None goes by the general setting.
    PlaceBar(Option<Edge>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub theme: Theme,
    /// Where the bar that drags the menu is, if there is one.
    pub bar: Option<Edge>,
    /// What this menu chose for that.
    pub edge: Option<Edge>,
    /// Examples so far, while recording.
    pub recording: Option<usize>,
    pub recorded: bool,
    pub on: bool,
    pub closeness: Closeness,
    pub note: (String, Tone),
    /// The slowest and fastest tap that matches, in metres a second.
    pub speeds: Option<(f32, f32)>,
    pub hover: [Option<Act>; 2],
    pub pressed: [Option<Act>; 2],
}

fn handle(edge: Edge) -> Rect {
    let (w, h) = (PIXELS.0 as f32, PIXELS.1 as f32);
    match edge {
        Edge::Bottom => Rect::new(w / 2.0 - 120.0, h - 70.0, 240.0, 14.0),
        Edge::Top => Rect::new(w / 2.0 - 120.0, 32.0, 240.0, 14.0),
        Edge::Left => Rect::new(36.0, h / 2.0 - 120.0, 14.0, 240.0),
        Edge::Right => Rect::new(w - 50.0, h / 2.0 - 120.0, 14.0, 240.0),
    }
}

fn targets() -> Vec<(Act, Rect)> {
    let choice = |i: usize| {
        let w = (WIDE - 16.0) / 3.0;
        (Act::Closeness(CHOICES[i].0), Rect::new(LEFT + 8.0 + i as f32 * w, 808.0, w, 74.0))
    };
    let mut t = vec![
        (Act::Close, Rect::new(696.0, 48.0, 76.0, 76.0)),
        (Act::Record, Rect::new(LEFT, 600.0, WIDE, 104.0)),
        choice(0),
        choice(1),
        choice(2),
        (Act::Toggle, Rect::new(LEFT, 914.0, WIDE, 108.0)),
    ];
    let well = PLACES;
    let w = (well.w - 16.0) / 5.0;
    t.extend((0..5).map(|i| (Act::PlaceBar(Edge::CHOICES[i]), Rect::new(well.x + 8.0 + i as f32 * w, well.y + 8.0, w, 74.0))));
    t
}

pub fn hit(x: f32, y: f32) -> Option<Act> {
    targets().into_iter().find(|(_, r)| r.contains(x, y)).map(|(a, _)| a)
}

/// The bar, and the title, carry the menu.
pub fn is_handle(edge: Edge, x: f32, y: f32) -> bool {
    hit(x, y).is_none() && (handle(edge).inset(-24.0).contains(x, y) || y < 130.0)
}

/// How high in the graph a speed is, 0 to 1. The recorded taps, once there are
/// any, sit in the upper half.
fn height(speed: f32, v: &View) -> f32 {
    let top = v.speeds.map_or(2.0, |(_, fast)| fast * 1.3);
    (speed / top).clamp(0.0, 1.0)
}

/// Everything but the moving line, which `trace` adds.
pub fn draw(v: &View) -> Pixmap {
    let (w, h) = PIXELS;
    let mut c = Canvas::plates(w, h, &v.theme, &[(Rect::new(20.0, 14.0, w as f32 - 40.0, 1238.0), 64.0, true)]);
    let accent = with(v.theme.accent, 255);
    c.text(Face::Title(400.0), 46.0, (LEFT, 88.0), INK, "Wrist tap");
    let small = Face::Body(400.0);
    c.text(small, 27.0, (LEFT, 154.0), SOFT, "Tap your wrist twice with the other controller to hide");
    c.text(small, 27.0, (LEFT, 190.0), SOFT, "your screens and keyboard. Do it again to show them.");

    c.well(GRAPH, 36.0);
    let label = |c: &mut Canvas, y: f32, text: &str| c.text(Face::Body(500.0), 22.0, (GRAPH.x + 26.0, y), [150, 153, 158, 255], text);
    if let Some((slow, fast)) = v.speeds.filter(|_| v.recording.is_none()) {
        let y = |s: f32| line_y(height(s, v));
        let area = Rect::new(GRAPH.x + 8.0, y(fast), GRAPH.w - 16.0, y(slow) - y(fast));
        c.flat(area, 10.0, with(v.theme.accent, 46));
        label(&mut c, y(fast) + 20.0, "The speed of your tap");
    } else {
        label(&mut c, GRAPH.y + 32.0, "Hand speed");
    }

    for i in 0..TAKES {
        let (x, y) = (LEFT + WIDE / 2.0 + (i as f32 - (TAKES - 1) as f32 / 2.0) * 72.0, 488.0);
        if v.recording.map_or(v.recorded, |n| i < n) {
            c.circle(x, y, 24.0, accent);
            c.icon(icon::CHECK, (x, y), 28.0, ink_on(v.theme.accent));
        } else {
            c.well(Rect::new(x - 24.0, y - 24.0, 48.0, 48.0), 24.0);
            if v.recording == Some(i) {
                c.circle(x, y, 8.0, accent);
            }
        }
    }
    let (note, tone) = &v.note;
    let color = match tone {
        Tone::Plain => SOFT,
        Tone::Good => c.look.words,
        Tone::Bad => [0xff, 0xd1, 0x66, 255],
    };
    c.text_centered(Face::Body(600.0), 29.0, (LEFT + WIDE / 2.0, 554.0), color, &Canvas::fit(Face::Body(600.0), 29.0, WIDE, note));

    c.text(Face::Body(500.0), 31.0, (LEFT, 764.0), INK, "How closely it has to match");
    c.well(Rect::new(LEFT, 800.0, WIDE, 90.0), 34.0);
    c.text(Face::Body(500.0), 31.0, (LEFT, 1064.0), INK, "Drag bar");
    c.well(PLACES, 34.0);
    if v.bar.is_none() {
        let words = "Switched off on the wrist menu";
        let end = PLACES.x + PLACES.w;
        c.text(Face::Body(500.0), 25.0, (end - Canvas::text_width(Face::Body(500.0), 25.0, words), 1064.0), SOFT, words);
    }
    for (act, r) in targets() {
        let (hovers, presses) = (v.hover.contains(&Some(act)), v.pressed.contains(&Some(act)));
        let key = |on: bool| match (presses, hovers) {
            (true, _) => Key::Down,
            _ if on => Key::On(v.theme.accent),
            (_, true) => Key::Hover,
            _ => Key::Idle,
        };
        match act {
            Act::Close => {
                let face = c.key(r, 26.0, key(false));
                c.icon(icon::CLOSE, face.center(), 36.0, INK);
            }
            Act::Record => {
                // It stands out until there is a recording.
                let on = v.recording.is_none() && !v.recorded;
                let face = c.key(r, 34.0, key(on));
                let ink = if on && !presses { ink_on(v.theme.accent) } else { INK };
                let text = match v.recording {
                    Some(_) => "Cancel",
                    None if v.recorded => "Record again",
                    None => "Record your tap",
                };
                let (x, y) = face.center();
                let w = Canvas::text_width(Face::Body(600.0), 33.0, text);
                if v.recording.is_some() {
                    c.icon(icon::CLOSE, (x - w / 2.0 - 8.0, y), 32.0, ink);
                } else {
                    c.circle(x - w / 2.0 - 8.0, y, 11.0, if on { ink } else { accent });
                }
                c.text(Face::Body(600.0), 33.0, (x - w / 2.0 + 22.0, y), ink, text);
            }
            Act::Closeness(_) | Act::PlaceBar(_) => {
                let (on, name) = match act {
                    Act::PlaceBar(e) => (v.edge == e, Edge::label(e)),
                    _ => CHOICES.iter().find(|x| act == Act::Closeness(x.0)).map_or((false, ""), |x| (v.closeness == x.0, x.1)),
                };
                if on {
                    c.flat(r, 26.0, INK);
                } else if hovers {
                    c.flat(r, 26.0, [255, 255, 255, 26]);
                }
                c.text_centered(Face::Body(600.0), 29.0, r.center(), if on { [0x17, 0x18, 0x1b, 255] } else { SOFT }, name);
            }
            Act::Toggle => {
                c.flat(r, 34.0, [255, 255, 255, if hovers { 30 } else { 15 }]);
                c.text(Face::Body(600.0), 31.0, (r.x + 28.0, r.y + 54.0), INK, "Use the wrist tap");
                c.switch(r.x + r.w - 128.0, r.y + 24.0, v.on, v.theme.accent);
            }
        }
    }
    if let Some(edge) = v.bar {
        c.pill(handle(edge), v.theme.accent);
    }
    c.finish()
}

fn line_y(height: f32) -> f32 {
    GRAPH.y + GRAPH.h - 18.0 - height * (GRAPH.h - 36.0)
}

/// Adds how fast the hands moved lately, oldest first, to a drawn menu.
pub fn trace(base: Pixmap, v: &View, speeds: impl ExactSizeIterator<Item = f32>) -> Pixmap {
    let mut c = Canvas::over(base, &v.theme);
    let step = (GRAPH.w - 52.0) / (speeds.len().max(2) - 1) as f32;
    let points: Vec<_> = speeds.enumerate().map(|(i, s)| (GRAPH.x + 26.0 + i as f32 * step, line_y(height(s, v)))).collect();
    c.graph(&points, GRAPH.y + GRAPH.h - 14.0, 4.0, v.theme.accent);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_pressed_and_nothing_overlaps() {
        for (i, (a, r)) in targets().into_iter().enumerate() {
            assert_eq!(hit(r.center().0, r.center().1), Some(a));
            assert!(Edge::ALL.iter().all(|e| !is_handle(*e, r.center().0, r.center().1)));
            assert!(Edge::ALL.iter().all(|e| handle(*e).x + handle(*e).w <= r.x || handle(*e).x >= r.x + r.w || handle(*e).y + 14.0 <= r.y || handle(*e).y >= r.y + r.h));
            for (b, s) in &targets()[i + 1..] {
                let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
        assert!(Edge::ALL.iter().all(|e| is_handle(*e, handle(*e).center().0, handle(*e).center().1)));
    }
}
