use super::draw::*;
use super::{Action, Panel, Touch, View};
use tiny_skia::Pixmap;

/// The strip under a screen.
pub struct Toolbar;

const KEY: f32 = 84.0;
const TOP: f32 = 36.0;
const NAME: f32 = 300.0;

impl Panel for Toolbar {
    const SIZE: (u32, u32) = (1116, 168);

    fn targets(&self, _: &View) -> Vec<(Action, Rect)> {
        let key = |i: usize| Rect::new(272.0 + NAME + 14.0 + i as f32 * (KEY + 14.0), TOP, KEY, KEY);
        vec![
            (Action::Grab, Rect::new(24.0, 18.0, 240.0, 120.0)),
            (Action::Choose, Rect::new(272.0, TOP, NAME, KEY)),
            (Action::Smaller, key(0)),
            (Action::Bigger, key(1)),
            (Action::ToggleSettings, key(2)),
            (Action::ToggleLock, key(3)),
            (Action::CloseScreen, key(4)),
        ]
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let mut c = Canvas::new(Self::SIZE.0, Self::SIZE.1);
        let body = Rect::new(20.0, 14.0, 1076.0, 128.0);
        c.shadow(body, 42.0, 26.0, 6.0, 120);
        c.glass(body, 42.0);
        for (action, r) in self.targets(view) {
            match action {
                Action::Grab => {
                    let (cx, cy) = r.center();
                    let live = !view.screen.locked && (touch.hovers(action) || touch.presses(action));
                    let w = if live { 176.0 } else { 150.0 };
                    let bar = Rect::new(cx - w / 2.0, cy - 7.0, w, 14.0);
                    if view.screen.locked {
                        c.well(bar, 7.0);
                    } else {
                        c.pill(bar, view.accent);
                    }
                }
                Action::Choose => {
                    let face = c.key(r, 26.0, key_state(touch, action, None));
                    let title = Canvas::fit(Face::Body(600.0), 28.0, r.w - 40.0, &view.screen.source.title());
                    c.text_centered(Face::Body(600.0), 28.0, face.center(), INK, &title);
                }
                _ => {
                    let lit = action == Action::ToggleLock && view.screen.locked
                        || action == Action::ToggleSettings && view.settings_open;
                    let on = lit.then_some(view.accent);
                    let face = c.key(r, 26.0, key_state(touch, action, on));
                    let path = match action {
                        Action::Smaller => icon::MINUS,
                        Action::Bigger => icon::PLUS,
                        Action::ToggleSettings => icon::SLIDERS,
                        Action::ToggleLock if view.screen.locked => icon::LOCK,
                        Action::ToggleLock => icon::UNLOCK,
                        _ => icon::CLOSE,
                    };
                    c.icon(path, face.center(), 38.0, on.map_or(INK, ink_on));
                }
            }
        }
        c.finish()
    }
}
