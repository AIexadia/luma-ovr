use super::draw::*;
use super::{Action, Panel, Touch, View};
use tiny_skia::Pixmap;

/// The strip under a screen.
pub struct Toolbar;

const KEY: f32 = 84.0;
const TOP: f32 = 36.0;

impl Panel for Toolbar {
    const SIZE: (u32, u32) = (986, 168);

    fn targets(&self, _: &View) -> Vec<(Action, Rect)> {
        let key = |i: usize, w: f32| Rect::new(24.0 + 432.0 + i as f32 * (KEY + 14.0), TOP, w, KEY);
        vec![
            (Action::Grab, Rect::new(24.0, 18.0, 240.0, 120.0)),
            (Action::NextMonitor, Rect::new(272.0, TOP, 170.0, KEY)),
            (Action::Smaller, key(0, KEY)),
            (Action::Bigger, key(1, KEY)),
            (Action::ToggleSettings, key(2, KEY)),
            (Action::ToggleLock, key(3, KEY)),
            (Action::ToggleVisible, key(4, KEY)),
        ]
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let mut c = Canvas::new(Self::SIZE.0, Self::SIZE.1);
        let body = Rect::new(20.0, 14.0, 946.0, 128.0);
        c.shadow(body, 42.0, 26.0, 6.0, 120);
        c.glass(body, 42.0);
        for (action, r) in self.targets(view) {
            match action {
                Action::Grab => {
                    let (cx, cy) = r.center();
                    let live = !view.config.locked && (touch.hover == Some(action) || touch.pressed == Some(action));
                    let w = if live { 176.0 } else { 150.0 };
                    let bar = Rect::new(cx - w / 2.0, cy - 7.0, w, 14.0);
                    if view.config.locked {
                        c.well(bar, 7.0);
                    } else {
                        c.pill(bar, view.config.accent);
                    }
                }
                Action::NextMonitor => {
                    let state = key_state(touch, action, None);
                    let label = format!("Desktop {}", view.monitor + 1);
                    let center = if view.monitors > 1 { c.key(r, 26.0, state).center() } else { r.center() };
                    c.text_centered(Face::Body(600.0), 29.0, center, INK, &label);
                }
                _ => {
                    let lit = action == Action::ToggleLock && view.config.locked
                        || action == Action::ToggleSettings && view.settings_open;
                    let on = lit.then_some(view.config.accent);
                    let face = c.key(r, 26.0, key_state(touch, action, on));
                    let path = match action {
                        Action::Smaller => icon::MINUS,
                        Action::Bigger => icon::PLUS,
                        Action::ToggleSettings => icon::SLIDERS,
                        Action::ToggleLock if view.config.locked => icon::LOCK,
                        Action::ToggleLock => icon::UNLOCK,
                        _ => icon::HIDE,
                    };
                    let ink = on.map_or(INK, ink_on);
                    c.icon(path, face.center(), 38.0, ink);
                }
            }
        }
        c.finish()
    }
}
