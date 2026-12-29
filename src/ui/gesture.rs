//! The menus for recording and tuning a tap. The one for the zoom has its
//! settings on a second half.
use super::draw::*;
use super::Theme;
use crate::scope::{Look, Where, FRAME_LINE, SHAPE};
use crate::tap::{Closeness, TAKES};
use crate::widget::Edge;
use tiny_skia::Pixmap;

const LEFT: f32 = 68.0;
const WIDE: f32 = 704.0;
const GRAPH: Rect = Rect::new(LEFT, 230.0, WIDE, 210.0);
/// Where the second half starts, and how wide it is.
const RIGHT: f32 = 836.0;
const ASIDE: f32 = 620.0;
const SLIDERS: [(Act, &str, f32); 2] = [(Act::Zoom, "Zoom", 188.0), (Act::Size, "Size of the window", 318.0)];
/// Knob radius; its centre stays this far inside the track.
const R: f32 = 24.0;
const PLACES: [(Where, &str); 4] = [(Where::Below, "Below"), (Where::Center, "Center"), (Where::Above, "Above"), (Where::Hand, "Hand")];
/// What the first is called depends on where the window is.
const SWITCHES: [(Act, &str); 3] =
    [(Act::Own, ""), (Act::Steady, "Steady the picture"), (Act::Lower, "Close when I lower my hands")];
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
    // Only for the zoom.
    Zoom,
    Size,
    Where(Where),
    /// The switch that goes with where the window is.
    Own,
    Steady,
    Lower,
    /// Opens the zoom, or closes it.
    Look,
}

/// The zoom as its menu shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zoom {
    pub look: Look,
    pub lower: bool,
    pub open: bool,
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
    /// Set for the zoom's menu.
    pub zoom: Option<Zoom>,
    pub hover: [Option<Act>; 2],
    pub pressed: [Option<Act>; 2],
}

pub fn pixels(zoom: bool) -> (u32, u32) {
    (if zoom { 1524 } else { 840 }, 1284)
}

fn handle(zoom: bool, edge: Edge) -> Rect {
    let (w, h) = pixels(zoom);
    let (w, h) = (w as f32, h as f32);
    match edge {
        Edge::Bottom => Rect::new(w / 2.0 - 120.0, h - 70.0, 240.0, 14.0),
        Edge::Top => Rect::new(w / 2.0 - 120.0, 32.0, 240.0, 14.0),
        Edge::Left => Rect::new(36.0, h / 2.0 - 120.0, 14.0, 240.0),
        Edge::Right => Rect::new(w - 50.0, h / 2.0 - 120.0, 14.0, 240.0),
    }
}

/// Where the choices for the bar are, across the whole menu.
fn places(zoom: bool) -> Rect {
    Rect::new(LEFT, 1096.0, pixels(zoom).0 as f32 - 2.0 * LEFT, 90.0)
}

/// The slider position for a spot on the menu, 0 to 1.
pub fn slide(x: f32) -> f32 {
    ((x - RIGHT - R) / (ASIDE - 2.0 * R)).clamp(0.0, 1.0)
}

/// `place` is where the zoom's window is, if this is the zoom's menu.
fn targets(place: Option<Where>) -> Vec<(Act, Rect)> {
    let zoom = place.is_some();
    let choice = |i: usize| {
        let w = (WIDE - 16.0) / 3.0;
        (Act::Closeness(CHOICES[i].0), Rect::new(LEFT + 8.0 + i as f32 * w, 808.0, w, 74.0))
    };
    let mut t = vec![
        (Act::Close, Rect::new(pixels(zoom).0 as f32 - 144.0, 48.0, 76.0, 76.0)),
        (Act::Record, Rect::new(LEFT, 600.0, WIDE, 104.0)),
        choice(0),
        choice(1),
        choice(2),
        (Act::Toggle, Rect::new(LEFT, 914.0, WIDE, 108.0)),
    ];
    let well = places(zoom);
    let w = (well.w - 16.0) / 5.0;
    t.extend((0..5).map(|i| (Act::PlaceBar(Edge::CHOICES[i]), Rect::new(well.x + 8.0 + i as f32 * w, well.y + 8.0, w, 74.0))));
    if zoom {
        t.extend(SLIDERS.map(|(a, _, y)| (a, Rect::new(RIGHT, y + 28.0, ASIDE, 60.0))));
        let w = (ASIDE - 16.0) / 4.0;
        t.extend((0..4).map(|i| (Act::Where(PLACES[i].0), Rect::new(RIGHT + 8.0 + i as f32 * w, 488.0, w, 74.0))));
        // Straight ahead there is nothing to choose, and a hint takes the last row.
        let switches = SWITCHES.iter().filter(|s| s.0 != Act::Own || place != Some(Where::Center));
        t.extend(switches.enumerate().map(|(i, s)| (s.0, Rect::new(RIGHT, 594.0 + i as f32 * 104.0, ASIDE, 94.0))));
        t.push((Act::Look, Rect::new(RIGHT, 914.0, ASIDE, 108.0)));
    }
    t
}

pub fn hit(place: Option<Where>, x: f32, y: f32) -> Option<Act> {
    targets(place).into_iter().find(|(_, r)| r.contains(x, y)).map(|(a, _)| a)
}

/// The bar, and the title, carry the menu.
pub fn is_handle(zoom: bool, edge: Edge, x: f32, y: f32) -> bool {
    hit(zoom.then_some(Where::Below), x, y).is_none() && (handle(zoom, edge).inset(-24.0).contains(x, y) || y < 130.0)
}

/// How high in the graph a speed is, 0 to 1. The recorded taps, once there are
/// any, sit in the upper half.
fn height(speed: f32, v: &View) -> f32 {
    let top = v.speeds.map_or(2.0, |(_, fast)| fast * 1.3);
    (speed / top).clamp(0.0, 1.0)
}

/// Everything but the moving line, which `trace` adds.
pub fn draw(v: &View) -> Pixmap {
    let zoom = v.zoom.is_some();
    let (w, h) = pixels(zoom);
    let mut c = Canvas::plates(w, h, &v.theme, &[(Rect::new(20.0, 14.0, w as f32 - 40.0, 1238.0), 64.0, true)]);
    let accent = with(v.theme.accent, 255);
    c.text(Face::Title(400.0), 46.0, (LEFT, 88.0), INK, if zoom { "Zoom" } else { "Wrist tap" });
    let about = if zoom {
        ["Hold the controllers up to your eyes like binoculars and", "tap them together twice. Do it again to put it away."]
    } else {
        ["Tap your wrist twice with the other controller to hide", "your screens and keyboard. Do it again to show them."]
    };
    for (line, y) in about.into_iter().zip([154.0, 190.0]) {
        c.text(Face::Body(400.0), 27.0, (LEFT, y), SOFT, line);
    }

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
    c.well(places(zoom), 34.0);
    if v.bar.is_none() {
        let words = "Switched off on the wrist menu";
        let end = places(zoom).x + places(zoom).w;
        c.text(Face::Body(500.0), 25.0, (end - Canvas::text_width(Face::Body(500.0), 25.0, words), 1064.0), SOFT, words);
    }
    if let Some(z) = &v.zoom {
        draw_zoom(&mut c, v, z);
    }
    for (act, r) in targets(v.zoom.map(|z| z.look.place)) {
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
                c.text(Face::Body(600.0), 31.0, (r.x + 28.0, r.y + 54.0), INK, if zoom { "Use this tap" } else { "Use the wrist tap" });
                c.switch(r.x + r.w - 128.0, r.y + 24.0, v.on, v.theme.accent);
            }
            Act::Look => {
                let open = v.zoom.is_some_and(|z| z.open);
                let face = c.key(r, 34.0, key(open));
                let ink = if open && !presses { ink_on(v.theme.accent) } else { INK };
                let text = if open { "Close the zoom" } else { "Look through it now" };
                let (x, y) = face.center();
                let w = Canvas::text_width(Face::Body(600.0), 33.0, text);
                c.icon(if open { icon::CLOSE } else { icon::ZOOM }, (x - w / 2.0 - 10.0, y), 36.0, ink);
                c.text(Face::Body(600.0), 33.0, (x - w / 2.0 + 22.0, y), ink, text);
            }
            // Drawn with the rest of the zoom's half.
            Act::Zoom | Act::Size | Act::Where(_) | Act::Own | Act::Steady | Act::Lower => {}
        }
    }
    if let Some(edge) = v.bar {
        c.pill(handle(zoom, edge), v.theme.accent);
    }
    c.finish()
}

fn draw_zoom(c: &mut Canvas, v: &View, z: &Zoom) {
    let label = Face::Body(500.0);
    let strong = Face::Body(600.0);
    let live = |a: Act| v.hover.contains(&Some(a)) || v.pressed.contains(&Some(a));
    for (act, name, y) in SLIDERS {
        c.text(label, 31.0, (RIGHT, y), INK, name);
        let (value, t) = match act {
            Act::Zoom => (times(z.look.zoom), z.look.zoom_knob()),
            _ => (format!("{:.0}°", z.look.size), z.look.size_knob()),
        };
        c.text(strong, 31.0, (RIGHT + ASIDE - Canvas::text_width(strong, 31.0, &value), y), INK, &value);
        let (mid, x) = (y + 58.0, RIGHT + R + t * (ASIDE - 2.0 * R));
        c.well(Rect::new(RIGHT, mid - 9.0, ASIDE, 18.0), 9.0);
        c.pill(Rect::new(RIGHT, mid - 9.0, (x - RIGHT).max(18.0), 18.0), v.theme.accent);
        c.knob(x, mid, if live(act) { R + 4.0 } else { R });
    }
    c.text(label, 31.0, (RIGHT, 444.0), INK, "Where the window is");
    c.well(Rect::new(RIGHT, 480.0, ASIDE, 90.0), 34.0);
    if z.look.place == Where::Center {
        c.text(label, 25.0, (RIGHT + 28.0, 849.0), SOFT, "Keep the game's window open on your desktop");
    }
    for (act, r) in targets(Some(z.look.place)) {
        if let Act::Where(place) = act {
            let on = z.look.place == place;
            if on {
                c.flat(r, 26.0, INK);
            } else if live(act) {
                c.flat(r, 26.0, [255, 255, 255, 26]);
            }
            let name = PLACES.iter().find(|p| p.0 == place).map_or("", |p| p.1);
            c.text_centered(strong, 29.0, r.center(), if on { [0x17, 0x18, 0x1b, 255] } else { SOFT }, name);
        }
        if let Some((_, name)) = SWITCHES.iter().find(|s| s.0 == act) {
            let on = match act {
                Act::Own => z.look.own(),
                Act::Steady => z.look.steady,
                _ => z.lower,
            };
            c.flat(r, 30.0, [255, 255, 255, if live(act) { 30 } else { 15 }]);
            let name = match (act, z.look.place) {
                (Act::Own, Where::Hand) => "Hold it in my left hand",
                (Act::Own, _) => "Frame what is enlarged",
                _ => name,
            };
            c.text(strong, 29.0, (r.x + 28.0, r.y + 47.0), INK, name);
            c.switch(r.x + r.w - 128.0, r.y + 17.0, on, v.theme.accent);
        }
    }
}

fn times(zoom: f32) -> String {
    format!("{zoom:.1}×")
}

/// Corners around the spot that is enlarged. Nothing may be drawn further in
/// than their lines, or it would show up in the zoom.
pub fn spot(theme: &Theme) -> Pixmap {
    let (w, h) = (512.0, 512.0 * SHAPE);
    let (line, long) = (w * FRAME_LINE, w * 0.13);
    let mut c = Canvas::new(w as u32, h as u32, theme);
    let [r, g, b] = theme.accent;
    for (inset, color) in [(0.0, [0, 0, 0, 120]), (3.0, [r, g, b, 255])] {
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let piece = |pw: f32, ph: f32| Rect::new(x * (w - pw), y * (h - ph), pw, ph).inset(inset);
            c.flat(piece(long, line), 2.0, color);
            c.flat(piece(line, long), 2.0, color);
        }
    }
    c.finish()
}

/// Shows how strong the zoom is, under its window, while that changes.
pub const TAG: (u32, u32) = (256, 112);
pub fn tag(zoom: f32, theme: &Theme) -> Pixmap {
    let text = times(zoom);
    let face = Face::Body(600.0);
    let wide = Canvas::text_width(face, 40.0, &text) + 64.0;
    let mut c = Canvas::new(TAG.0, TAG.1, theme);
    let r = Rect::new((TAG.0 as f32 - wide) / 2.0, 18.0, wide, 72.0);
    c.shadow(r, 36.0, 16.0, 4.0, 110);
    c.glass(r, 36.0);
    c.text_centered(face, 40.0, r.center(), c.look.words, &text);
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
        for place in [None, Some(Where::Below), Some(Where::Center), Some(Where::Hand)] {
            let zoom = place.is_some();
            for (i, (a, r)) in targets(place).into_iter().enumerate() {
                assert_eq!(hit(place, r.center().0, r.center().1), Some(a));
                assert!(Edge::ALL.iter().all(|e| !is_handle(zoom, *e, r.center().0, r.center().1)));
                assert!(Edge::ALL.iter().all(|e| handle(zoom, *e).x + handle(zoom, *e).w <= r.x || handle(zoom, *e).x >= r.x + r.w || handle(zoom, *e).y + 14.0 <= r.y || handle(zoom, *e).y >= r.y + r.h));
                for (b, s) in &targets(place)[i + 1..] {
                    let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                    assert!(apart, "{a:?} and {b:?}");
                }
            }
            assert!(Edge::ALL.iter().all(|e| is_handle(zoom, *e, handle(zoom, *e).center().0, handle(zoom, *e).center().1)));
        }
        assert!((slide(RIGHT + R + 0.4 * (ASIDE - 2.0 * R)) - 0.4).abs() < 1e-5);
    }
}
