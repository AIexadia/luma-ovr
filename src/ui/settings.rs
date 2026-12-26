use super::draw::*;
use super::{Action, Panel, Touch, View, RATES};
use crate::config::Knob;
use tiny_skia::Pixmap;

/// Everything about one screen, opened from its toolbar.
pub struct Settings;

const LEFT: f32 = 68.0;
const WIDE: f32 = 704.0;
const SLIDERS: [(Knob, &str, f32); 3] = [(Knob::Size, "Size", 380.0), (Knob::Curve, "Curve", 500.0), (Knob::Opacity, "Opacity", 620.0)];
/// Knob radius; its centre stays this far inside the track.
const R: f32 = 24.0;

impl Settings {
    /// The slider position for a point on the panel, 0 to 1.
    pub fn slide(x: f32) -> f32 {
        ((x - LEFT - R) / (WIDE - 2.0 * R)).clamp(0.0, 1.0)
    }
}

impl Panel for Settings {
    const SIZE: (u32, u32) = (840, 1080);

    fn targets(&self, _: &View) -> Vec<(Action, Rect)> {
        let mut t = vec![(Action::ToggleSettings, Rect::new(696.0, 48.0, 76.0, 76.0))];
        t.extend(SLIDERS.map(|(k, _, y)| (Action::Slide(k), Rect::new(LEFT - 24.0, y + 22.0, WIDE + 48.0, 76.0))));
        let w = (WIDE - 16.0) / 4.0;
        t.extend((0..4).map(|i| (Action::Rate(RATES[i]), Rect::new(LEFT + 8.0 + i as f32 * w, 786.0, w, 74.0))));
        t.push((Action::ToggleLock, Rect::new(LEFT, 900.0, WIDE, 112.0)));
        t
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let v = &view.config;
        let mut c = Canvas::new(Self::SIZE.0, Self::SIZE.1);
        let body = Rect::new(20.0, 14.0, 800.0, 1034.0);
        c.shadow(body, 64.0, 26.0, 6.0, 120);
        c.glass(body, 64.0);
        c.text(Face::Title(400.0), 48.0, (LEFT, 88.0), INK, &format!("Desktop {}", view.monitor + 1));

        let well = Rect::new(LEFT, 146.0, WIDE, 190.0);
        c.well(well, 36.0);
        let w = 150.0 + 260.0 * v.knob(Knob::Size);
        let h = w * 0.36;
        let (cx, cy) = well.center();
        let [r, g, b] = v.accent;
        c.bent_screen(Rect::new(cx - w / 2.0, cy - h / 2.0, w, h), v.knob(Knob::Curve), [r, g, b, (v.opacity * 255.0) as u8]);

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
            c.pill(Rect::new(LEFT, mid - 9.0, (x - LEFT).max(18.0), 18.0), v.accent);
            let live = [touch.hover, touch.pressed].contains(&Some(Action::Slide(knob)));
            c.knob(x, mid, if live { R + 4.0 } else { R });
        }

        c.text(Face::Body(500.0), 31.0, (LEFT, 744.0), INK, "Frame rate");
        c.well(Rect::new(LEFT, 778.0, WIDE, 90.0), 34.0);
        for (action, r) in self.targets(view) {
            match action {
                Action::Rate(n) => {
                    let on = v.fps == n;
                    if on {
                        c.flat(r, 26.0, INK);
                    } else if touch.hover == Some(action) {
                        c.flat(r, 26.0, [255, 255, 255, 26]);
                    }
                    let label = if n == 0 { "Max".to_string() } else { n.to_string() };
                    c.text_centered(Face::Body(600.0), 30.0, r.center(), if on { [0x17, 0x18, 0x1b, 255] } else { SOFT }, &label);
                }
                Action::ToggleLock => {
                    let glow = if touch.hover == Some(action) { 30 } else { 15 };
                    c.flat(r, 34.0, [255, 255, 255, glow]);
                    c.text(Face::Body(600.0), 31.0, (r.x + 28.0, r.y + 38.0), INK, "Lock in place");
                    c.text(Face::Body(400.0), 26.0, (r.x + 28.0, r.y + 76.0), SOFT, "Ignores grabs until you unlock it");
                    let s = Rect::new(r.x + r.w - 132.0, r.y + 26.0, 104.0, 60.0);
                    if v.locked {
                        c.pill(s, v.accent);
                    } else {
                        c.well(s, 30.0);
                    }
                    c.knob(if v.locked { s.x + s.w - 30.0 } else { s.x + 30.0 }, s.y + 30.0, 23.0);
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
    use crate::config::Config;

    /// Pressing the middle of a drawn knob must not move it.
    #[test]
    fn knobs_sit_where_they_are_grabbed() {
        for t in [0.0f32, 0.4, 1.0] {
            assert!((Settings::slide(LEFT + R + t * (WIDE - 2.0 * R)) - t).abs() < 1e-5);
        }
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_panel() {
        let v = View { monitor: 0, monitors: 1, config: Config::default(), settings_open: true, notice: None };
        let t = Settings.targets(&v);
        for (i, (a, r)) in t.iter().enumerate() {
            assert!(r.x >= 20.0 && r.x + r.w <= 820.0 && r.y + r.h <= 1048.0, "{a:?}");
            for (b, s) in &t[i + 1..] {
                let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
    }
}
