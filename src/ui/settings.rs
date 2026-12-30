use super::draw::*;
use super::{Action, Panel, Stays, Touch, View, RATES};
use crate::config::Knob;
use crate::luma::Leeway;
use crate::widget::Edge;
use tiny_skia::Pixmap;

/// Everything about one screen, opened from its toolbar.
pub struct Settings;

const LEFT: f32 = 68.0;
const WIDE: f32 = 704.0;
const SLIDERS: [(Knob, &str, f32); 3] = [(Knob::Size, "Size", 380.0), (Knob::Curve, "Curve", 500.0), (Knob::Opacity, "Opacity", 620.0)];
const STAYS: [(Stays, &str); 3] = [(Stays::InRoom, "In the room"), (Stays::Locked, "Attached"), (Stays::Follows, "Follows")];
/// What each switch is called, and a hint for those that have a row to themselves.
const SWITCHES: [(Action, &str, &str); 7] = [
    (Action::ToggleLock, "Lock", ""),
    (Action::ToggleSnap, "Snapping", ""),
    (Action::ToggleSavePower, "Save power", ""),
    (Action::ToggleAutoHide, "Auto-hide", ""),
    (Action::ToggleHideBar, "Hide toolbar", "Point just below the screen to see it"),
    (Action::TogglePassthrough, "Passthrough", "Your clicks here go to the game as well"),
    (Action::ToggleBlockInput, "Block Input", "The screen ignores you. Undo at its bottom right"),
];
/// Those of a Luma, which has its place in the view, and where they are: the
/// column, the row, and how wide.
const LUMA: [(Action, usize, usize, f32); 6] = [
    (Action::ToggleLock, 0, 0, HALF),
    (Action::ToggleSavePower, 1, 0, HALF),
    (Action::TogglePassthrough, 0, 1, WIDE),
    (Action::ToggleBlockInput, 0, 2, WIDE),
    (Action::ToggleLuma, 0, 3, HALF),
    (Action::CloseScreen, 1, 3, HALF),
];
const HALF: f32 = 344.0;
/// Knob radius; its centre stays this far inside the track.
const R: f32 = 24.0;

impl Settings {
    /// The slider position for a point on the panel, 0 to 1.
    pub fn slide(x: f32) -> f32 {
        ((x - LEFT - R) / (WIDE - 2.0 * R)).clamp(0.0, 1.0)
    }
}

/// One of `n` choices side by side in a well.
fn segment(i: usize, n: usize, y: f32) -> Rect {
    let w = (WIDE - 16.0) / n as f32;
    Rect::new(LEFT + 8.0 + i as f32 * w, y + 8.0, w, 74.0)
}

impl Panel for Settings {
    const SIZE: (u32, u32) = (840, 1902);

    fn targets(&self, view: &View) -> Vec<(Action, Rect)> {
        let mut t = vec![(Action::ToggleSettings, Rect::new(696.0, 48.0, 76.0, 76.0))];
        t.extend(SLIDERS.map(|(k, _, y)| (Action::Slide(k), Rect::new(LEFT - 24.0, y + 22.0, WIDE + 48.0, 76.0))));
        t.extend((0..4).map(|i| (Action::Rate(RATES[i]), segment(i, 4, 774.0))));
        t.extend((0..5).map(|i| (Action::PlaceBar(Edge::CHOICES[i]), segment(i, 5, 1124.0))));
        let at = |column: usize, row: usize, wide| Rect::new(LEFT + column as f32 * 360.0, 1242.0 + row as f32 * 120.0, wide, 108.0);
        if view.screen.luma {
            t.extend((0..3).map(|i| (Action::Leeway(Leeway::ALL[i]), segment(i, 3, 952.0))));
            t.extend(LUMA.map(|(a, column, row, wide)| (a, at(column, row, wide))));
            return t;
        }
        if view.stays != Stays::InRoom {
            t.push((Action::NextDevice, Rect::new(LEFT + 304.0, 882.0, 400.0, 62.0)));
        }
        t.extend((0..3).map(|i| (Action::Stay(STAYS[i].0), segment(i, 3, 952.0))));
        t.extend(SWITCHES.iter().enumerate().map(|(i, (a, ..))| {
            (*a, if i < 4 { at(i % 2, i / 2, HALF) } else { at(0, i - 2, WIDE) })
        }));
        t
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let v = &view.screen;
        let mut c = Canvas::plates(Self::SIZE.0, Self::SIZE.1, &view.theme, &[(Rect::new(20.0, 14.0, 800.0, if v.luma { 1736.0 } else { 1856.0 }), 64.0, true)]);
        let title = Canvas::fit(Face::Title(400.0), 46.0, 600.0, &v.source.title());
        c.text(Face::Title(400.0), 46.0, (LEFT, 88.0), INK, &title);

        let well = Rect::new(LEFT, 146.0, WIDE, 190.0);
        c.well(well, 36.0);
        let w = 150.0 + 260.0 * v.knob(Knob::Size);
        let h = w * 0.36;
        let (cx, cy) = well.center();
        c.bent_screen(Rect::new(cx - w / 2.0, cy - h / 2.0, w, h), v.knob(Knob::Curve), with(view.theme.accent, (v.opacity * 255.0) as u8));

        for (knob, label, y) in SLIDERS {
            c.text(Face::Body(500.0), 31.0, (LEFT, y), INK, label);
            let value = match knob {
                Knob::Size => format!("{:.1} m", v.width),
                Knob::Curve if v.curve == 0.0 => "Flat".into(),
                Knob::Curve => format!("{:.0}%", v.knob(knob) * 100.0),
                Knob::Opacity => format!("{:.0}%", v.opacity * 100.0),
            };
            let tw = Canvas::text_width(Face::Body(600.0), 31.0, &value);
            c.text(Face::Body(600.0), 31.0, (LEFT + WIDE - tw, y), INK, &value);
            let mid = y + 58.0;
            let x = LEFT + R + v.knob(knob) * (WIDE - 2.0 * R);
            c.well(Rect::new(LEFT, mid - 9.0, WIDE, 18.0), 9.0);
            c.pill(Rect::new(LEFT, mid - 9.0, (x - LEFT).max(18.0), 18.0), view.theme.accent);
            let live = touch.hovers(Action::Slide(knob)) || touch.presses(Action::Slide(knob));
            c.knob(x, mid, if live { R + 4.0 } else { R });
        }

        c.text(Face::Body(500.0), 31.0, (LEFT, 742.0), INK, "Frame rate");
        c.text(Face::Body(500.0), 31.0, (LEFT, 914.0), INK, if v.luma { "Lumas follow your view" } else { "Where it stays" });
        c.well(Rect::new(LEFT, 774.0, WIDE, 90.0), 34.0);
        c.well(Rect::new(LEFT, 952.0, WIDE, 90.0), 34.0);
        c.text(Face::Body(500.0), 31.0, (LEFT, 1086.0), INK, "Drag bar");
        c.well(Rect::new(LEFT, 1124.0, WIDE, 90.0), 34.0);
        if !view.bars.windows {
            let words = "Switched off on the wrist menu";
            let w = Canvas::text_width(Face::Body(500.0), 25.0, words);
            c.text(Face::Body(500.0), 25.0, (LEFT + WIDE - w, 1086.0), SOFT, words);
        }
        for (action, r) in self.targets(view) {
            let choice = match action {
                Action::Rate(0) => Some((v.fps == 0, "Max".to_string())),
                Action::Rate(n) => Some((v.fps == n, n.to_string())),
                Action::Stay(s) => STAYS.iter().find(|(k, _)| *k == s).map(|(_, l)| (view.stays == s, l.to_string())),
                Action::Leeway(l) => Some((view.leeway == l, l.name().to_string())),
                Action::PlaceBar(e) => Some((v.bar_edge == e, Edge::label(e).to_string())),
                _ => None,
            };
            if let Some((on, label)) = choice {
                if on {
                    c.flat(r, 26.0, INK);
                } else if touch.hovers(action) {
                    c.flat(r, 26.0, [255, 255, 255, 26]);
                }
                c.text_centered(Face::Body(600.0), 29.0, r.center(), if on { [0x17, 0x18, 0x1b, 255] } else { SOFT }, &label);
                continue;
            }
            if let Some((_, label, hint)) = SWITCHES.iter().find(|s| s.0 == action) {
                let on = match action {
                    Action::ToggleLock => v.locked,
                    Action::ToggleSnap => v.snap,
                    Action::ToggleSavePower => v.save_power,
                    Action::ToggleAutoHide => v.auto_hide,
                    Action::ToggleHideBar => v.hide_bar,
                    Action::TogglePassthrough => v.passthrough,
                    _ => v.block_input,
                };
                c.flat(r, 34.0, [255, 255, 255, if touch.hovers(action) { 30 } else { 15 }]);
                c.text(Face::Body(600.0), 31.0, (r.x + 28.0, r.y + if hint.is_empty() { 54.0 } else { 38.0 }), INK, label);
                c.text(Face::Body(500.0), 25.0, (r.x + 28.0, r.y + 74.0), SOFT, hint);
                c.switch(r.x + r.w - 128.0, r.y + 24.0, on, view.theme.accent);
                continue;
            }
            match action {
                Action::NextDevice => {
                    let face = c.key(r, 22.0, key_state(touch, action, None));
                    let name = Canvas::fit(Face::Body(600.0), 27.0, r.w - 80.0, &view.device);
                    c.text_centered(Face::Body(600.0), 27.0, (face.center().0 - 12.0, face.center().1), INK, &name);
                    c.icon(icon::NEXT, (face.x + face.w - 34.0, face.center().1), 26.0, SOFT);
                }
                Action::ToggleLuma | Action::CloseScreen => {
                    let face = c.key(r.inset(4.0), 34.0, key_state(touch, action, None));
                    let (path, label) = if action == Action::ToggleLuma { (icon::WINDOW, "Make a window") } else { (icon::CLOSE, "Remove") };
                    let w = Canvas::text_width(Face::Body(600.0), 28.0, label) + 46.0;
                    let (x, y) = face.center();
                    c.icon(path, (x - w / 2.0 + 15.0, y), 30.0, INK);
                    c.text(Face::Body(600.0), 28.0, (x - w / 2.0 + 46.0, y), INK, label);
                }
                Action::ToggleSettings => {
                    let face = c.key(r, 26.0, key_state(touch, action, None));
                    c.icon(icon::CLOSE, face.center(), 36.0, INK);
                }
                _ => {}
            }
        }
        c.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pressing the middle of a drawn knob must not move it.
    #[test]
    fn knobs_sit_where_they_are_grabbed() {
        for t in [0.0f32, 0.4, 1.0] {
            assert!((Settings::slide(LEFT + R + t * (WIDE - 2.0 * R)) - t).abs() < 1e-5);
        }
    }
}
