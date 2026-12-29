//! Shows the zoom: takes SteamVR's picture of one eye and lays part of it,
//! enlarged, before both. Costs nothing while it is closed.

use crate::camera::Mirror;
use crate::gfx::{Gfx, Target};
use crate::vr::{Overlay, Vr};
use glam::Vec3;
use luma_ovr::photo::Eye;
use luma_ovr::scope::{lens, Look, Steady, Wish};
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
    steady: Steady,
    frames: u32,
    fade: f32,
    placed: Option<Look>,
}

pub struct Spyglass {
    window: Overlay,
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
        let frame = vr.create_overlay("luma-ovr.zoom.frame", "Luma OVR zoom")?;
        frame.sort(ZOOM_SORT);
        let tag = vr.create_overlay("luma-ovr.zoom.tag", "Luma OVR zoom")?;
        tag.sort(ZOOM_SORT + 1);
        Ok(Spyglass { window, frame, tag, target: None, open: None, framed: None, tagged: None, tag_left: 0.0 })
    }

    fn close(&mut self) {
        if self.open.take().is_some() {
            self.window.show(false);
            self.frame.show(false);
            self.tag.show(false);
            self.target = None;
        }
    }

    /// One frame. Without a `head` it stays away for now.
    pub fn tick(&mut self, vr: &Vr, gfx: &Gfx, wish: &Wish, head: Option<Pose>, theme: &Theme, dt: f32) {
        let (Some(look), Some(head)) = (wish.look.get(), head) else { return self.close() };
        if let Err(e) = self.show(vr, gfx, look, head, theme, dt) {
            crate::log_once("zoom", &format!("zoom: {e}"));
            self.close();
            wish.failed.set(true);
        }
    }

    fn show(&mut self, vr: &Vr, gfx: &Gfx, look: Look, head: Pose, theme: &Theme, dt: f32) -> Result<(), String> {
        let o = match &mut self.open {
            Some(o) => o,
            None => {
                let mirror = Mirror::open(vr, gfx, false)?;
                let (_, size, light) = mirror.look()?;
                crate::log(&format!("zoom opened: a view of {size:?}, light {light}, {look:?}"));
                self.tag_left = TAG_STAYS;
                self.open.insert(Open {
                    mirror,
                    from: vr.eye(Pose::IDENTITY, false),
                    steady: Steady::default(),
                    frames: 0,
                    fade: 0.0,
                    placed: None,
                })
            }
        };
        let off = o.steady.update(head.rot, look.steady, dt);
        o.frames += 1;
        if o.frames <= FILL {
            return Ok(());
        }
        let l = lens(&look, o.from, off).ok_or("the view could not be worked out")?;
        let pixels = look.pixels();
        if self.target.as_ref().is_none_or(|t| t.size != pixels) {
            self.target = Some(gfx.target(pixels).map_err(|e| e.to_string())?);
        }
        let Some(target) = &self.target else { return Ok(()) };
        let (view, size, light) = o.mirror.look()?;
        gfx.magnify(target, &view, size, light, &l.part);
        gfx.finish();
        self.window.texture(target.raw())?;

        if o.placed.is_none_or(|p| (p.size, p.above) != (look.size, look.above)) {
            self.window.width(l.size.x);
            self.window.ride_head(l.at);
            self.tag.width(l.size.x * 0.16);
            self.tag.ride_head(l.at.offset(Vec3::new(0.0, l.size.y * -0.42, 0.01)));
        }
        if o.placed.is_some_and(|p| p.zoom != look.zoom) {
            self.tag_left = TAG_STAYS;
        }
        o.placed = Some(look);
        if o.fade < 1.0 {
            o.fade = (o.fade + dt / FADE).min(1.0);
            self.window.opacity(o.fade);
            self.frame.opacity(o.fade);
        }
        self.window.show(true);
        if look.frame {
            if self.framed.as_ref() != Some(theme) {
                self.frame.picture(&spot(theme))?;
                self.framed = Some(*theme);
            }
            self.frame.width(l.frame_width);
            self.frame.ride_head(l.frame);
        }
        self.frame.show(look.frame);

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
        s.tick(&vr, &gfx, &wish, head, theme, 0.011);
        assert!(wish.failed.take() && !shown(""));

        fake::with_mirror(|| {
            for above in [false, true] {
                wish.look.set(Some(Look { above, ..Look::default() }));
                (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, theme, 0.011));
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
            s.tick(&vr, &gfx, &wish, head, theme, 0.011);
            assert!(shown("") && !shown(".frame"));
            // What the app itself spends on each frame. Drawing is up to the
            // graphics card, which a build machine does not have.
            let t = std::time::Instant::now();
            (0..20).for_each(|_| s.tick(&vr, &gfx, &wish, head, theme, 0.011));
            println!("captured (zoom): {:?} a frame while open", t.elapsed() / 20);
            // Away while the head is not known or the dashboard is open.
            s.tick(&vr, &gfx, &wish, None, theme, 0.011);
            assert!(!shown("") && s.open.is_none() && s.target.is_none());
        });
        wish.look.set(None);
        (0..100).for_each(|_| s.tick(&vr, &gfx, &wish, head, theme, 0.011));
        assert!(s.open.is_none());
    }
}
