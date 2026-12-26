use super::draw::*;
use super::{Action, Panel, Touch, View, ACCENTS};
use tiny_skia::Pixmap;

/// The app's tab in the SteamVR dashboard. It is always reachable, so a lost
/// or hidden screen can be fetched back from here.
pub struct Dashboard;

impl Panel for Dashboard {
    const SIZE: (u32, u32) = (1400, 800);

    fn targets(&self, _: &View) -> Vec<(Action, Rect)> {
        let key = |i: usize| Rect::new(90.0 + i as f32 * 247.0, 300.0, 223.0, 220.0);
        let mut t = vec![
            (Action::BringHere, key(0)),
            (Action::ToggleVisible, key(1)),
            (Action::ToggleLock, key(2)),
            (Action::NextMonitor, key(3)),
            (Action::TakePicture, key(4)),
            (Action::Quit, Rect::new(1098.0, 604.0, 200.0, 96.0)),
        ];
        t.extend((0..ACCENTS.len()).map(|i| (Action::Accent(i), Rect::new(330.0 + i as f32 * 108.0, 604.0, 96.0, 96.0))));
        t
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let mut c = Canvas::new(Self::SIZE.0, Self::SIZE.1);
        c.glass(Rect::new(24.0, 24.0, 1352.0, 752.0), 72.0);
        c.text(Face::Title(400.0), 64.0, (90.0, 130.0), INK, &format!("Desktop {}", view.monitor + 1));
        let status = match &view.notice {
            Some(n) => n.clone(),
            None if !view.config.visible => "Hidden".into(),
            None if view.config.locked => format!("Locked in place, {:.1} m wide. Close this menu to see it.", view.config.width),
            None => format!("Ready, {:.1} m wide. Close this menu to see it.", view.config.width),
        };
        c.text(Face::Body(400.0), 34.0, (90.0, 210.0), SOFT, &status);
        c.text(Face::Body(500.0), 34.0, (90.0, 652.0), INK, "Accent color");
        for (action, r) in self.targets(view) {
            if let Action::Accent(i) = action {
                let (x, y) = r.center();
                let [cr, cg, cb] = ACCENTS[i];
                let big = if touch.hover == Some(action) { 3.0 } else { 0.0 };
                if view.config.accent == ACCENTS[i] {
                    c.circle(x, y, 44.0, INK);
                    c.circle(x, y, 38.0, [0x1a, 0x1c, 0x20, 255]);
                }
                c.circle(x, y, 30.0 + big, [cr, cg, cb, 255]);
                continue;
            }
            let on = (action == Action::ToggleLock && view.config.locked).then_some(view.config.accent);
            let ink = on.map_or(INK, ink_on);
            let face = c.key(r, 40.0, key_state(touch, action, on));
            let (cx, cy) = face.center();
            let (path, label) = match action {
                Action::BringHere => (icon::HERE, "Bring it here"),
                Action::ToggleVisible if view.config.visible => (icon::HIDE, "Hide"),
                Action::ToggleVisible => (icon::SHOW, "Show"),
                Action::ToggleLock if view.config.locked => (icon::LOCK, "Unlock"),
                Action::ToggleLock => (icon::UNLOCK, "Lock in place"),
                Action::NextMonitor => (icon::SWITCH, "Next monitor"),
                Action::TakePicture => (icon::CAMERA, "Take a picture"),
                _ => {
                    c.icon(icon::QUIT, (cx - 46.0, cy), 40.0, ink);
                    c.text(Face::Body(600.0), 32.0, (cx - 14.0, cy), ink, "Quit");
                    continue;
                }
            };
            c.icon(path, (cx, cy - 26.0), 68.0, ink);
            c.text_centered(Face::Body(600.0), 29.0, (cx, cy + 56.0), ink, label);
        }
        c.finish()
    }
}
