use super::draw::*;
use super::Theme;
use crate::widget::Edge;
use tiny_skia::Pixmap;

/// The drag bar of a screen on its own, when it is not on the toolbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub theme: Theme,
    pub edge: Edge,
    pub locked: bool,
    /// Pointed at or held.
    pub live: bool,
}

const LONG: f32 = 300.0;
const SHORT: f32 = 120.0;

impl Grip {
    /// As large as the bar on the toolbar, in the same pixels.
    pub fn size(edge: Edge) -> (u32, u32) {
        if edge.upright() { (SHORT as u32, LONG as u32) } else { (LONG as u32, SHORT as u32) }
    }

    pub fn draw(&self) -> Pixmap {
        let (w, h) = Self::size(self.edge);
        // `long` along the edge and `short` across it, around the middle.
        let part = |long: f32, short: f32| {
            let (a, b) = if self.edge.upright() { (short, long) } else { (long, short) };
            Rect::new((w as f32 - a) / 2.0, (h as f32 - b) / 2.0, a, b)
        };
        let mut c = Canvas::plates(w, h, &self.theme, &[(part(256.0, 72.0), 36.0, true)]);
        let live = self.live && !self.locked;
        let bar = part(if live { 176.0 } else { 150.0 }, 14.0);
        if self.locked {
            c.well(bar, 7.0);
        } else {
            c.pill(bar, self.theme.accent);
        }
        c.finish()
    }
}
