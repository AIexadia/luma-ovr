use super::draw::*;
use super::theme::READY;
use super::{mixing, updates, Action, Panel, Touch, View};
use crate::config::LAYOUTS;
use tiny_skia::Pixmap;

/// The app's tab in the SteamVR dashboard. It is always reachable, so anything
/// lost or hidden can be fetched back from here.
pub struct Dashboard;

const LEFT: f32 = 90.0;

impl Panel for Dashboard {
    const SIZE: (u32, u32) = (1500, 960);

    fn targets(&self, view: &View) -> Vec<(Action, Rect)> {
        if view.mixer.is_some() {
            return mixing::targets(view);
        }
        if view.updates.is_some() {
            return updates::targets(view);
        }
        let big = [Action::BringHere, Action::AddScreen, Action::ToggleKeyboard, Action::TakePicture, Action::ToggleHideAll, Action::ToggleLockAll];
        let mut t: Vec<_> =
            big.into_iter().enumerate().map(|(i, a)| (a, Rect::new(LEFT + i as f32 * 222.0, 270.0, 206.0, 210.0))).collect();
        t.extend((0..LAYOUTS).map(|i| (Action::Layout(i), Rect::new(330.0 + i as f32 * 126.0, 548.0, 112.0, 92.0))));
        t.push((Action::SaveLayout, Rect::new(708.0, 548.0, 272.0, 92.0)));
        t.push((Action::OpenGesture, Rect::new(994.0, 548.0, 226.0, 92.0)));
        t.push((Action::OpenZoom, Rect::new(1234.0, 548.0, 176.0, 92.0)));
        t.push((Action::ToggleTheme, Rect::new(330.0, 724.0, 552.0, 92.0)));
        t.push((Action::ToggleAutostart, Rect::new(906.0, 716.0, 290.0, 108.0)));
        t.push((Action::ToggleUpdates, updates::OPEN));
        t.push((Action::Quit, Rect::new(1216.0, 724.0, 194.0, 92.0)));
        t
    }

    fn draw(&self, view: &View, touch: Touch) -> Pixmap {
        let mut c = Canvas::plates(Self::SIZE.0, Self::SIZE.1, &view.theme, &[(Rect::new(24.0, 24.0, 1452.0, 900.0), 72.0, false)]);
        if let Some(m) = &view.mixer {
            mixing::draw(&mut c, view, m, touch);
            return c.finish();
        }
        if let Some(page) = view.updates {
            updates::draw(&mut c, view, page, touch);
            return c.finish();
        }
        c.text(Face::Title(400.0), 60.0, (LEFT, 118.0), INK, "Luma OVR");
        let n = view.status.screens;
        let status = match &view.notice {
            Some(n) => n.clone(),
            None if view.saving => "Pick where to save where everything is now".into(),
            None if n == 0 => "No screens yet. Press Add screen, then close this menu to see it.".into(),
            None if view.status.all_hidden => "Everything is hidden".into(),
            None => format!("{n} screen{}. Close this menu to see {}.", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" }),
        };
        c.text(Face::Body(400.0), 32.0, (LEFT, 196.0), SOFT, &Canvas::fit(Face::Body(400.0), 32.0, 1320.0, &status));
        c.text(Face::Body(500.0), 32.0, (LEFT, 594.0), INK, "Layouts");
        c.text(Face::Body(500.0), 32.0, (LEFT, 770.0), INK, "Theme");
        for (action, r) in self.targets(view) {
            let on = match action {
                Action::ToggleKeyboard => view.status.keyboard_open,
                Action::ToggleHideAll => view.status.all_hidden,
                Action::ToggleLockAll => view.status.all_locked && n > 0,
                Action::SaveLayout => view.saving,
                Action::OpenGesture => view.gesture_open,
                Action::OpenZoom => view.zoom_open,
                _ => false,
            }
            .then_some(view.theme.accent);
            let ink = on.map_or(INK, ink_on);
            match action {
                Action::ToggleTheme => {
                    let face = c.key(r, 28.0, key_state(touch, action, None));
                    let y = face.center().1;
                    let [_, glass, _] = c.look.glass;
                    // The accent on its glass.
                    c.circle(face.x + 50.0, y, 27.0, [255, 255, 255, 120]);
                    c.circle(face.x + 50.0, y, 25.0, with(glass, 255));
                    c.circle(face.x + 50.0, y, 16.0, with(view.theme.accent, 255));
                    let name = view.theme.ready().map_or("Yours", |i| READY[i].0);
                    c.text(Face::Body(600.0), 30.0, (face.x + 96.0, y), INK, name);
                    let (label, size) = ("Change colors", 27.0);
                    let w = Canvas::text_width(Face::Body(500.0), size, label);
                    c.text(Face::Body(500.0), size, (face.x + face.w - 62.0 - w, y), SOFT, label);
                    c.icon(icon::NEXT, (face.x + face.w - 36.0, y), 28.0, SOFT);
                }
                Action::Layout(i) => {
                    let face = c.key(r, 28.0, key_state(touch, action, None));
                    let there = view.layouts[i];
                    let (x, y) = face.center();
                    c.text_centered(Face::Body(600.0), 32.0, (x, y), if there || view.saving { INK } else { [150, 153, 158, 255] }, &(i + 1).to_string());
                    if there {
                        c.pill(Rect::new(x - 18.0, y + 26.0, 36.0, 6.0), view.theme.accent);
                    }
                }
                Action::SaveLayout => {
                    let face = c.key(r, 28.0, key_state(touch, action, on));
                    let (x, y) = face.center();
                    let label = if view.saving { "Cancel" } else { "Save layout" };
                    let w = Canvas::text_width(Face::Body(600.0), 30.0, label);
                    c.icon(icon::SAVE, (x - w / 2.0 - 12.0, y), 34.0, ink);
                    c.text(Face::Body(600.0), 30.0, (x - w / 2.0 + 18.0, y), ink, label);
                }
                Action::OpenGesture | Action::OpenZoom => {
                    let (path, label) = if action == Action::OpenZoom { (icon::ZOOM, "Zoom") } else { (icon::TAP, "Wrist tap") };
                    let (x, y) = c.key(r, 28.0, key_state(touch, action, on)).center();
                    let w = Canvas::text_width(Face::Body(600.0), 30.0, label);
                    c.icon(path, (x - w / 2.0 - 8.0, y), 34.0, ink);
                    c.text(Face::Body(600.0), 30.0, (x - w / 2.0 + 20.0, y), ink, label);
                }
                Action::ToggleUpdates => {
                    let (label, news) = updates::label(view);
                    let on = news.then_some(view.theme.accent);
                    let ink = on.map_or(INK, ink_on);
                    let (x, y) = c.key(r, 28.0, key_state(touch, action, on)).center();
                    let w = Canvas::text_width(Face::Body(600.0), 30.0, &label);
                    c.icon(icon::UPDATE, (x - w / 2.0 - 8.0, y), 34.0, ink);
                    c.text(Face::Body(600.0), 30.0, (x - w / 2.0 + 20.0, y), ink, &label);
                }
                Action::ToggleAutostart => {
                    c.flat(r, 34.0, [255, 255, 255, if touch.hovers(action) { 30 } else { 15 }]);
                    c.text(Face::Body(600.0), 26.0, (r.x + 22.0, r.y + 38.0), INK, "Start with");
                    c.text(Face::Body(600.0), 26.0, (r.x + 22.0, r.y + 72.0), INK, "SteamVR");
                    c.switch(r.x + r.w - 124.0, r.y + 24.0, view.autostart, view.theme.accent);
                }
                Action::Quit => {
                    let (x, y) = c.key(r, 28.0, key_state(touch, action, None)).center();
                    c.icon(icon::QUIT, (x - 44.0, y), 38.0, INK);
                    c.text(Face::Body(600.0), 30.0, (x - 14.0, y), INK, "Quit");
                }
                _ => {
                    let (cx, cy) = c.key(r, 40.0, key_state(touch, action, on)).center();
                    let (path, label) = match action {
                        Action::BringHere => (icon::HERE, "Bring all here"),
                        Action::AddScreen => (icon::PLUS, "Add screen"),
                        Action::ToggleKeyboard => (icon::KEYBOARD, "Keyboard"),
                        Action::TakePicture => (icon::CAMERA, "Take picture"),
                        Action::ToggleHideAll if view.status.all_hidden => (icon::SHOW, "Show all"),
                        Action::ToggleHideAll => (icon::HIDE, "Hide all"),
                        _ if view.status.all_locked && n > 0 => (icon::LOCK, "Unlock all"),
                        _ => (icon::UNLOCK, "Lock all"),
                    };
                    c.icon(path, (cx, cy - 26.0), 64.0, ink);
                    c.text_centered(Face::Body(600.0), 28.0, (cx, cy + 56.0), ink, label);
                }
            }
        }
        c.finish()
    }
}
