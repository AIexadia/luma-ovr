use super::draw::*;
use super::{Action, Panel, Touch, View};
use tiny_skia::Pixmap;

/// The list of monitors and open windows to put on a screen.
pub struct Picker;

pub const PER_PAGE: usize = 6;
const LEFT: f32 = 60.0;
const WIDE: f32 = 780.0;

impl Panel for Picker {
    const SIZE: (u32, u32) = (900, 960);

    fn targets(&self, view: &View) -> Vec<(Action, Rect)> {
        let mut t = vec![(Action::ClosePicker, Rect::new(764.0, 46.0, 76.0, 76.0))];
        let start = view.page * PER_PAGE;
        let shown = view.choices.len().saturating_sub(start).min(PER_PAGE);
        t.extend((0..shown).map(|i| (Action::Pick(start + i), Rect::new(LEFT, 150.0 + i as f32 * 110.0, WIDE, 98.0))));
        if view.page > 0 {
            t.push((Action::PreviousPage, Rect::new(LEFT, 824.0, 220.0, 80.0)));
        }
        if view.choices.len() > start + PER_PAGE {
            t.push((Action::NextPage, Rect::new(LEFT + WIDE - 220.0, 824.0, 220.0, 80.0)));
        }
        t
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let mut c = Canvas::new(Self::SIZE.0, Self::SIZE.1);
        let body = Rect::new(20.0, 14.0, 860.0, 914.0);
        c.shadow(body, 64.0, 26.0, 6.0, 120);
        c.glass(body, 64.0);
        let title = if view.replacing { "Show something else" } else { "Add a screen" };
        c.text(Face::Title(400.0), 46.0, (LEFT, 86.0), INK, title);
        for (action, r) in self.targets(view) {
            match action {
                Action::Pick(i) => {
                    let item = &view.choices[i];
                    let glow = if touch.presses(action) { 8 } else if touch.hovers(action) { 38 } else { 16 };
                    c.flat(r, 30.0, [255, 255, 255, glow]);
                    let badge = Rect::new(r.x + 16.0, r.y + 15.0, 68.0, 68.0);
                    c.well(badge, 20.0);
                    let tint = if item.monitor { [view.accent[0], view.accent[1], view.accent[2], 255] } else { SOFT };
                    c.icon(if item.monitor { icon::MONITOR } else { icon::WINDOW }, badge.center(), 38.0, tint);
                    let detail = if item.used { "Already open, brings it here" } else { &item.detail };
                    let (x, w) = (r.x + 106.0, r.w - 130.0);
                    let mid = if detail.is_empty() { r.y + 49.0 } else { r.y + 34.0 };
                    let title = Canvas::fit(Face::Body(600.0), 30.0, w, &item.title);
                    c.text(Face::Body(600.0), 30.0, (x, mid), INK, &title);
                    let detail = Canvas::fit(Face::Body(400.0), 25.0, w, detail);
                    c.text(Face::Body(400.0), 25.0, (x, r.y + 68.0), SOFT, &detail);
                }
                Action::ClosePicker => {
                    let face = c.key(r, 26.0, key_state(touch, action, None));
                    c.icon(icon::CLOSE, face.center(), 36.0, INK);
                }
                _ => {
                    let face = c.key(r, 28.0, key_state(touch, action, None));
                    let label = if action == Action::NextPage { "More" } else { "Back" };
                    c.text_centered(Face::Body(600.0), 30.0, face.center(), INK, label);
                }
            }
        }
        if view.choices.len() > PER_PAGE {
            let pages = view.choices.len().div_ceil(PER_PAGE);
            c.text_centered(Face::Body(500.0), 28.0, (450.0, 864.0), SOFT, &format!("{} of {pages}", view.page + 1));
        }
        c.finish()
    }
}
