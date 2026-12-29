//! Shows the zoom: takes SteamVR's picture of one eye and lays part of it,
//! enlarged, before both or before the other one. Costs nothing while it is closed.

use crate::camera::Mirror;
use crate::gfx::{Gfx, Target};
use crate::vr::{Overlay, Vr};
use glam::{Quat, Vec3};
use luma_ovr::photo::Eye;
use luma_ovr::scope::{lens, Look, Steady, Where, Wish};
use luma_ovr::space::Pose;
use luma_ovr::stage::ZOOM_SORT;
use luma_ovr::ui::gesture::{spot, tag};
use luma_ovr::ui::Theme;

/// Frames SteamVR gets to fill its picture after it is first asked for.
const FILL: u32 = 3;
const FADE: f32 = 0.12;
/// Seconds the strength shows after it changed.
const TAG_STAYS: f32 = 1.2;

struct Open {
    /// Asked for once and kept: asking every frame makes SteamVR pile up copies.
    mirror: Mirror,
    from: Eye,
    /// The only eye that sees the window, if it is for one, and where from.
    only: Option<bool>,
    eye: Vec3,
    steady: Steady,
    frames: u32,
    fade: f32,
    placed: Option<Look>,
}

pub struct Spyglass {
    window: Overlay,
    /// The window when only one eye sees it.
    single: Overlay,
    frame: Overlay,
    tag: Overlay,
    target: Option<Target>,
    open: Option<Open>,
    framed: Option<Theme>,
    tagged: Option<(String, Theme)>,
    tag_left: f32,
}

impl Spyglass {
    pub fn new(vr: &Vr) -> Result<Spyglass, String> {
        let window = vr.create_overlay("luma-ovr.zoom", "Luma OVR zoom")?;
        window.sort(ZOOM_SORT);
        let single = vr.create_overlay("luma-ovr.zoom.single", "Luma OVR zoom")?;
        single.sort(ZOOM_SORT);
        single.each_eye_its_half();
        let frame = vr.create_overlay("luma-ovr.zoom.frame", "Luma OVR zoom")?;
        frame.sort(ZOOM_SORT);
        let tag = vr.create_overlay("luma-ovr.zoom.tag", "Luma OVR zoom")?;
        tag.sort(ZOOM_SORT + 1);
        Ok(Spyglass { window, single, frame, tag, target: None, open: None, framed: None, tagged: None, tag_left: 0.0 })
    }

    fn close(&mut self) {
        if self.open.take().is_some() {
            self.hide();
            self.target = None;
        }
    }

    fn hide(&self) {
        for o in [&self.window, &self.single, &self.frame, &self.tag] {
            o.show(false);
        }
    }

    /// One frame. Without a `head` it stays away for now.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, vr: &Vr, gfx: &Gfx, wish: &Wish, head: Option<Pose>, hands: [Option<Pose>; 2], theme: &Theme, dt: f32) {
        let (Some(look), Some(head)) = (wish.look.get(), head) else { return self.close() };
        if let Err(e) = self.show(vr, gfx, look, head, hands, theme, dt) {
            crate::log_once("zoom", &format!("zoom: {e}"));
            self.close();
            wish.failed.set(true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show(&mut self, vr: &Vr, gfx: &Gfx, look: Look, head: Pose, hands: [Option<Pose>; 2], theme: &Theme, dt: f32) -> Result<(), String> {
        let only = look.only();
        // Another eye's picture has to be asked for anew.
        if self.open.as_ref().is_some_and(|o| o.only != only) {
            self.close();
        }
        let o = match &mut self.open {
            Some(o) => o,
            None => {
                // From the eye that does not see the window.
                let left = only == Some(false);
                let mirror = Mirror::open(vr, gfx, left)?;
                let (_, size, light) = mirror.look()?;
                crate::log(&format!("zoom opened: a view of {size:?}, light {light}, {look:?}"));
                self.tag_left = TAG_STAYS;
                self.open.insert(Open {
                    mirror,
                    from: vr.eye(Pose::IDENTITY, left),
                    only,
                    eye: only.map_or(Vec3::ZERO, |left| vr.eye(Pose::IDENTITY, left).pose.pos),
                    steady: Steady::default(),
                    frames: 0,
                    fade: 0.0,
                    placed: None,
                })
            }
        };
        let seen = hands.map(|h| h.map(|h| head.inverse().then(h).pos));
        let Some((at, far)) = look.hang(o.eye, seen) else {
            // The hand is not tracked. Wait for it.
            (o.steady, o.placed) = (Steady::default(), None);
            self.hide();
            return Ok(());
        };
        let by_hand = look.place == Where::Hand;
        let aim = head.rot * if by_hand { at.rot } else { Quat::IDENTITY };
        let off = o.steady.update(head.rot, aim, look.steady, dt);
        o.frames += 1;
        if o.frames <= FILL {
            return Ok(());
        }
        let l = lens(&look, o.from, far, off).ok_or("the view could not be worked out")?;
        let mut pixels = look.pixels();
        if only.is_some() {
            pixels.0 *= 2;
        }
        if self.target.as_ref().is_none_or(|t| t.size != pixels) {
            // The other eye's half stays empty: that eye sees the plain view.
            let target = gfx.target(pixels).map_err(|e| e.to_string())?;
            gfx.clear(&target);
            self.target = Some(target);
        }
        let Some(target) = &self.target else { return Ok(()) };
        let (view, size, light) = o.mirror.look()?;
        gfx.magnify(target, only, &view, size, light, &l.part);
        gfx.finish();
        let (window, unused) = if only.is_some() { (&self.single, &self.window) } else { (&self.window, &self.single) };
        window.texture(target.raw())?;

        let tag_at = at.offset(Vec3::new(0.0, l.size.y * -0.42, 0.01));
        if o.placed.is_none_or(|p| (p.size, p.place) != (look.size, look.place)) {
            window.width(l.size.x);
            self.tag.width(l.size.x * 0.16);
            if !by_hand {
                window.ride_head(at);
                self.tag.ride_head(tag_at);
            }
        }
        if by_hand {
            window.place(head.then(at));
            self.tag.place(head.then(tag_at));
        }
        if o.placed.is_some_and(|p| p.zoom != look.zoom) {
            self.tag_left = TAG_STAYS;
        }
        o.placed = Some(look);
        if o.fade < 1.0 {
            o.fade = (o.fade + dt / FADE).min(1.0);
            window.opacity(o.fade);
            self.frame.opacity(o.fade);
        }
        window.show(true);
        unused.show(false);
        // A window over the spot shows by itself what it enlarges.
        let framed = look.frame && only.is_none();
        if framed {
            if self.framed.as_ref() != Some(theme) {
                self.frame.picture(&spot(theme))?;
                self.framed = Some(*theme);
            }
            self.frame.width(l.frame_width);
            self.frame.ride_head(l.frame);
        }
        self.frame.show(framed);

        self.tag_left -= dt;
        if self.tag_left > 0.0 {
            let now = (format!("{:.1}", look.zoom), *theme);
            if self.tagged.as_ref() != Some(&now) {
                self.tag.picture(&tag(look.zoom, theme))?;
                self.tagged = Some(now);
            }
        }
        self.tag.show(self.tag_left > 0.0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr::fake::{self, seen};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    #[test]
    fn the_window_shows_the_view_enlarged_and_goes_away_when_asked() {
        let _alone = fake::alone();
        let gfx = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let vr = fake::vr();
        let mut s = Spyglass::new(&vr).unwrap();
        let wish = Wish::default();
        let head = Some(Pose::IDENTITY);
        let theme = &Theme::default();
        let shown = |part: &str| seen(|s| s.visible.iter().any(|h| s.names[h] == format!("luma-ovr.zoom{part}")));

        // SteamVR has no picture to give: say so, and do not try for ever.
        wish.look.set(Some(Look::default()));
        s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011);
        assert!(wish.failed.take() && !shown(""));

        fake::with_mirror(|| {
            for place in [Where::Below, Where::Above] {
                wish.look.set(Some(Look { place, ..Look::default() }));
                (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
                assert!(shown("") && shown(".frame") && !wish.failed.get());
                let t = s.target.as_ref().unwrap();
                let (w, h) = t.size;
                let px = crate::gfx::tests::read(&gfx, t);
                let at = |x: f32, y: f32| px[(y * h as f32) as usize * w as usize + (x * w as f32) as usize];
                // The pretend view is green for the right eye.
                for (x, y) in [(0.5, 0.5), (0.1, 0.8), (0.9, 0.2)] {
                    assert_eq!(at(x, y), [0, 255, 0, 255]);
                }
                assert_eq!(at(0.0, 0.0)[3], 0, "round corners");
            }
            wish.look.set(Some(Look { frame: false, ..Look::default() }));
            s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011);
            assert!(shown("") && !shown(".frame"));
            // For one eye: the other's view in its half, and nothing in the rest.
            let hand = Some(Pose { pos: Vec3::new(0.1, -0.2, -0.5), ..Pose::IDENTITY });
            for (place, left, hands) in [(Where::Center, false, [None; 2]), (Where::Center, true, [None; 2]), (Where::Hand, false, [None, hand]), (Where::Hand, true, [hand, None])] {
                wish.look.set(Some(Look { place, left_eye: left, left_hand: left, ..Look::default() }));
                (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, hands, theme, 0.011));
                assert!(shown(".single") && !shown("") && !shown(".frame") && !wish.failed.get(), "{place:?}");
                let t = s.target.as_ref().unwrap();
                let (w, h) = (t.size.0 as usize, t.size.1 as usize);
                let px = crate::gfx::tests::read(&gfx, t);
                let mine = |x: usize| (x < w / 2) == left;
                // Red is the left eye's pretend view, in BGRA.
                let view = if left { [0, 255, 0, 255] } else { [0, 0, 255, 255] };
                assert_eq!(px[h / 2 * w + if left { w / 4 } else { w * 3 / 4 }], view);
                assert!(px.iter().enumerate().all(|(i, p)| mine(i % w) || *p == [0; 4]), "the other eye sees the plain view");
            }
            s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011);
            assert!(!shown(".single") && !shown(".tag") && s.open.is_some(), "it waits for a hand that is lost");
            s.tick(&vr, &gfx, &wish, head, [hand, None], theme, 0.011);
            assert!(shown(".single"));
            wish.look.set(Some(Look::default()));
            (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
            assert!(shown("") && !shown(".single"));
            // What the app itself spends on each frame. Drawing is up to the
            // graphics card, which a build machine does not have.
            let t = std::time::Instant::now();
            (0..20).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
            println!("captured (zoom): {:?} a frame while open", t.elapsed() / 20);
            // Away while the head is not known or the dashboard is open.
            s.tick(&vr, &gfx, &wish, None, [None; 2], theme, 0.011);
            assert!(!shown("") && s.open.is_none() && s.target.is_none());
        });
        wish.look.set(None);
        (0..100).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
        assert!(s.open.is_none());
    }
}
