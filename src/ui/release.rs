use super::draw::*;
use super::Theme;
use tiny_skia::Pixmap;

/// The button on a screen that ignores its pointers. Two controllers press it
/// together to end that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Release {
    pub theme: Theme,
    /// Which hands point at it, and which press it.
    pub over: [bool; 2],
    pub pressed: [bool; 2],
}

impl Release {
    pub const SIZE: (u32, u32) = (640, 176);

    pub fn draw(&self) -> Pixmap {
        let (w, h) = (Self::SIZE.0 as f32, Self::SIZE.1 as f32);
        let mut c = Canvas::plates(Self::SIZE.0, Self::SIZE.1, &self.theme, &[(Rect::new(20.0, 14.0, w - 40.0, h - 48.0), 42.0, true)]);
        let mid = 78.0;
        c.icon(icon::UNLOCK, (74.0, mid), 48.0, INK);
        let words = match self.pressed {
            [false, false] => "Press with both controllers",
            [true, true] => "Released",
            _ => "Now with the other one too",
        };
        c.text(Face::Body(600.0), 32.0, (118.0, mid - 20.0), INK, "Allow input");
        c.text(Face::Body(500.0), 24.0, (118.0, mid + 20.0), SOFT, words);
        // One lamp for each hand.
        for (i, x) in [488.0, 560.0].into_iter().enumerate() {
            let lamp = Rect::new(x - 29.0, mid - 29.0, 58.0, 58.0);
            if self.pressed[i] {
                c.pill(lamp, self.theme.accent);
            } else {
                c.well(lamp, 29.0);
                if self.over[i] {
                    c.circle(x, mid, 13.0, with(self.theme.accent, 255));
                }
            }
            let ink = if self.pressed[i] { ink_on(self.theme.accent) } else { SOFT };
            if self.pressed[i] || !self.over[i] {
                c.text_centered(Face::Body(600.0), 26.0, (x, mid), ink, ["L", "R"][i]);
            }
        }
        c.finish()
    }
}
