//! Shows the zoom: takes SteamVR's picture of one eye and lays the enlarged
//! middle before the other. Costs nothing while it is closed.

use crate::camera::Mirror;
use crate::gfx::{Gfx, Target};
use crate::vr::{Overlay, Vr};
use glam::Vec3;
use vr_overlay::photo::Eye;
use vr_overlay::scope::{lens, Look, Steady, Wish};
use vr_overlay::space::Pose;
use vr_overlay::stage::ZOOM_SORT;
use vr_overlay::ui::gesture::tag;

/// Frames SteamVR gets to fill its picture after it is first asked for.
const FILL: u32 = 3;
const FADE: f32 = 0.12;
/// Seconds the strength shows after it changed.
const TAG_STAYS: f32 = 1.2;

struct Open {
    /// Asked for once and kept: asking every frame makes SteamVR pile up copies.
    mirror: Mirror,
    /// The eye that looks through it, and the one the picture comes from.
    through: Eye,
    from: Eye,
    left_eye: bool,
    steady: Steady,
    frames: u32,
    fade: f32,
    placed: Option<Look>,
}

pub struct Spyglass {
    window: Overlay,
    tag: Overlay,
    target: Option<Target>,
    open: Option<Open>,
    tagged: Option<(String, [u8; 3])>,
    tag_left: f32,
}

impl Spyglass {
    pub fn new(vr: &Vr) -> Result<Spyglass, String> {
        let window = vr.create_overlay("vr-overlay.zoom", "VR Overlay zoom")?;
        window.each_eye_its_half();
        window.sort(ZOOM_SORT);
        let tag = vr.create_overlay("vr-overlay.zoom.tag", "VR Overlay zoom")?;
        tag.sort(ZOOM_SORT + 1);
        Ok(Spyglass { window, tag, target: None, open: None, tagged: None, tag_left: 0.0 })
    }

    fn close(&mut self) {
        if self.open.take().is_some() {
            self.window.show(false);
            self.tag.show(false);
            self.target = None;
        }
    }

    /// One frame. Without a `head` it stays away for now.
    pub fn tick(&mut self, vr: &Vr, gfx: &Gfx, wish: &Wish, head: Option<Pose>, accent: [u8; 3], dt: f32) {
        let (Some(look), Some(head)) = (wish.look.get(), head) else { return self.close() };
        if let Err(e) = self.show(vr, gfx, look, head, accent, dt) {
            crate::log_once("zoom", &format!("zoom: {e}"));
            self.close();
            wish.failed.set(true);
        }
    }

    fn show(&mut self, vr: &Vr, gfx: &Gfx, look: Look, head: Pose, accent: [u8; 3], dt: f32) -> Result<(), String> {
        if self.open.as_ref().is_some_and(|o| o.left_eye != look.left_eye) {
            self.close();
        }
        let o = match &mut self.open {
            Some(o) => o,
            None => {
                let mirror = Mirror::open(vr, gfx, !look.left_eye)?;
                let (_, size, light) = mirror.look()?;
                crate::log(&format!("zoom opened: a view of {size:?}, light {light}, {look:?}"));
                let eye = |left| vr.eye(Pose::IDENTITY, left);
                self.tag_left = TAG_STAYS;
                self.open.insert(Open {
                    mirror,
                    through: eye(look.left_eye),
                    from: eye(!look.left_eye),
                    left_eye: look.left_eye,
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
        let l = lens(&look, o.through, o.from, off).ok_or("the view could not be worked out")?;
        let (w, h) = look.pixels();
        if self.target.as_ref().is_none_or(|t| t.size != (w * 2, h)) {
            self.target = Some(gfx.target((w * 2, h)).map_err(|e| e.to_string())?);
        }
        let Some(target) = &self.target else { return Ok(()) };
        let (view, size, light) = o.mirror.look()?;
        gfx.magnify(target, &view, size, light, &l, &look);
        gfx.finish();
        self.window.texture(target.raw())?;

        if o.placed.is_none_or(|p| p.size != look.size) {
            self.window.width(l.size.x);
            self.window.ride_head(l.at);
            self.tag.width(l.size.x * 0.16);
            // Below the part that is enlarged, so that it does not show up twice.
            self.tag.ride_head(l.at.offset(Vec3::new(0.0, l.size.y * -0.42, 0.01)));
        }
        if o.placed.is_some_and(|p| p.zoom != look.zoom) {
            self.tag_left = TAG_STAYS;
        }
        o.placed = Some(look);
        if o.fade < 1.0 {
            o.fade = (o.fade + dt / FADE).min(1.0);
            self.window.opacity(o.fade);
        }
        self.window.show(true);

        self.tag_left -= dt;
        if self.tag_left > 0.0 {
            let now = (format!("{:.1}", look.zoom), accent);
            if self.tagged.as_ref() != Some(&now) {
                self.tag.picture(&tag(look.zoom, accent))?;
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
    fn one_eye_sees_the_others_view_and_the_other_a_clear_spot() {
        let _alone = fake::alone();
        let gfx = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let vr = fake::vr();
        let mut s = Spyglass::new(&vr).unwrap();
        let wish = Wish::default();
        let head = Some(Pose::IDENTITY);
        let accent = [255, 106, 69];
        let shown = || seen(|s| s.visible.iter().any(|h| s.names[h] == "vr-overlay.zoom"));

        // SteamVR has no picture to give: say so, and do not try for ever.
        wish.look.set(Some(Look::default()));
        s.tick(&vr, &gfx, &wish, head, accent, 0.011);
        assert!(wish.failed.take() && !shown());

        fake::with_mirror(|| {
            for left_eye in [false, true] {
                wish.look.set(Some(Look { left_eye, ..Look::default() }));
                (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, accent, 0.011));
                assert!(shown() && !wish.failed.get());
                let t = s.target.as_ref().unwrap();
                let (w, h) = t.size;
                let px = crate::gfx::tests::read(&gfx, t);
                let at = |eye: u32, x: f32, y: f32| {
                    let (x, y) = ((eye as f32 + x) * w as f32 / 2.0, y * h as f32);
                    px[y as usize * w as usize + x as usize]
                };
                let (through, other) = if left_eye { (0, 1) } else { (1, 0) };
                // The pretend view is red for the left eye and green for the right,
                // and the target keeps blue first.
                let want = if left_eye { [0, 255, 0, 255] } else { [0, 0, 255, 255] };
                assert_eq!(at(through, 0.5, 0.5), want);
                assert_eq!(at(through, 0.1, 0.8), want);
                assert_eq!(at(through, 0.0, 0.0)[3], 0, "round corners");
                assert_eq!(at(other, 0.5, 0.5), [0; 4], "nothing over the enlarged part");
                assert!(at(other, 0.05, 0.5)[3] > 200 && at(other, 0.05, 0.5)[..3] == [0; 3], "dark around it");
            }
            // What the app itself spends on each frame. Drawing is up to the
            // graphics card, which a build machine does not have.
            let t = std::time::Instant::now();
            (0..20).for_each(|_| s.tick(&vr, &gfx, &wish, head, accent, 0.011));
            println!("captured (zoom): {:?} a frame while open", t.elapsed() / 20);
            // Away while the head is not known or the dashboard is open.
            s.tick(&vr, &gfx, &wish, None, accent, 0.011);
            assert!(!shown() && s.open.is_none() && s.target.is_none());
        });
        wish.look.set(None);
        (0..100).for_each(|_| s.tick(&vr, &gfx, &wish, head, accent, 0.011));
        assert!(s.open.is_none());
    }
}
