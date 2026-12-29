//! Shows the zoom: enlarges part of SteamVR's picture of one eye, or of the
//! game's own window where the zoom covers that part. Costs nothing while it is
//! closed.

use crate::camera::Mirror;
use crate::game_view::{GameView, Known};
use crate::gfx::{Gfx, Target};
use crate::vr::{Overlay, Vr};
use glam::{Quat, Vec3};
use luma_ovr::photo::{window, Eye, Frame};
use luma_ovr::scope::{keep_inside, lens, Look, Steady, Where, Wish};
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
    /// Left and right.
    eyes: [Eye; 2],
    /// Set where the zoom covers what it enlarges.
    game: Option<GameView>,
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
    /// What fitted the game's window last.
    known: Option<Known>,
    /// The place for which the game's window was of no use this time.
    useless: Option<Where>,
}

impl Spyglass {
    pub fn new(vr: &Vr) -> Result<Spyglass, String> {
        let window = vr.create_overlay("luma-ovr.zoom", "Luma OVR zoom")?;
        window.sort(ZOOM_SORT);
        let frame = vr.create_overlay("luma-ovr.zoom.frame", "Luma OVR zoom")?;
        frame.sort(ZOOM_SORT);
        let tag = vr.create_overlay("luma-ovr.zoom.tag", "Luma OVR zoom")?;
        tag.sort(ZOOM_SORT + 1);
        Ok(Spyglass { window, frame, tag, target: None, open: None, framed: None, tagged: None, tag_left: 0.0, known: None, useless: None })
    }

    fn close(&mut self) {
        if self.open.take().is_some() {
            self.hide();
            self.target = None;
        }
    }

    fn hide(&self) {
        for o in [&self.window, &self.frame, &self.tag] {
            o.show(false);
        }
    }

    /// One frame. Without a `head` it stays away for now.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, vr: &Vr, gfx: &Gfx, wish: &Wish, head: Option<Pose>, hands: [Option<Pose>; 2], theme: &Theme, dt: f32) {
        let (Some(look), Some(head)) = (wish.look.get(), head) else {
            self.useless = None;
            wish.instead.set(false);
            return self.close();
        };
        self.useless = self.useless.filter(|w| *w == look.place);
        let look = Look { place: if self.useless.is_some() { Where::Below } else { look.place }, ..look };
        if let Err(e) = self.show(vr, gfx, look, head, hands, theme, dt) {
            crate::log_once("zoom", &format!("zoom: {e}"));
            self.close();
            wish.failed.set(true);
        }
        wish.instead.set(self.useless.is_some());
    }

    #[allow(clippy::too_many_arguments)]
    fn show(&mut self, vr: &Vr, gfx: &Gfx, look: Look, head: Pose, hands: [Option<Pose>; 2], theme: &Theme, dt: f32) -> Result<(), String> {
        // The other source starts anew.
        if self.open.as_ref().is_some_and(|o| o.game.is_some() != look.covers()) {
            self.close();
        }
        let o = match &mut self.open {
            Some(o) => o,
            None => {
                let game = match look.covers().then(|| GameView::open(vr, gfx)).transpose() {
                    Ok(g) => g,
                    Err(e) => {
                        crate::log(&format!("zoom: {e}"));
                        self.useless = Some(look.place);
                        return Ok(());
                    }
                };
                let mirror = Mirror::open(vr, gfx, game.is_some())?;
                let (_, size, light) = mirror.look()?;
                crate::log(&format!("zoom opened: a view of {size:?}, light {light}, {look:?}"));
                self.tag_left = TAG_STAYS;
                self.open.insert(Open {
                    mirror,
                    eyes: [true, false].map(|left| vr.eye(Pose::IDENTITY, left)),
                    game,
                    steady: Steady::default(),
                    frames: 0,
                    fade: 0.0,
                    placed: None,
                })
            }
        };
        let seen = hands.map(|h| h.map(|h| head.inverse().then(h).pos));
        let Some((at, far)) = look.hang(seen) else {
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
        let source = match &mut o.game {
            None => None,
            Some(g) => {
                let cover = o.placed.and_then(|_| window(Frame { pose: at, size: look.metres() }, o.eyes[0])).map(|w| w.inverse());
                match g.tick(gfx, &o.mirror, o.eyes, cover, &mut self.known, dt) {
                    Ok(Some(s)) => Some(s),
                    // Not known yet what it shows.
                    Ok(None) => return Ok(()),
                    Err(e) => {
                        crate::log(&format!("zoom: {e}"));
                        self.useless = Some(look.place);
                        self.close();
                        return Ok(());
                    }
                }
            }
        };
        let from = o.eyes[if source.as_ref().is_some_and(|s| s.left) { 0 } else { 1 }];
        let l = match lens(&look, from, far, off) {
            Some(l) => l,
            // The hand is beside or behind the head, where no eye sees. Wait for it.
            None if by_hand => {
                (o.steady, o.placed) = (Steady::default(), None);
                self.hide();
                return Ok(());
            }
            None => return Err("the view could not be worked out".into()),
        };
        let pixels = look.pixels();
        if self.target.as_ref().is_none_or(|t| t.size != pixels) {
            self.target = Some(gfx.target(pixels).map_err(|e| e.to_string())?);
        }
        let Some(target) = &self.target else { return Ok(()) };
        match source {
            Some(s) => {
                let part = s.to * l.part;
                // A low window may not reach all of what is straight ahead.
                let part = if by_hand { part } else { keep_inside(part, s.within) };
                gfx.magnify(target, s.picture, s.size, false, &part, Some(s.within));
            }
            None => {
                let (view, size, light) = o.mirror.look()?;
                gfx.magnify(target, &view, size, light, &l.part, None);
            }
        }
        gfx.finish();
        self.window.texture(target.raw())?;

        let tag_at = at.offset(Vec3::new(0.0, l.size.y * -0.42, 0.01));
        if o.placed.is_none_or(|p| (p.size, p.place) != (look.size, look.place)) {
            self.window.width(l.size.x);
            self.tag.width(l.size.x * 0.16);
            if !by_hand {
                self.window.ride_head(at);
                self.tag.ride_head(tag_at);
            }
        }
        if by_hand {
            self.window.place(head.then(at));
            self.tag.place(head.then(tag_at));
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
        // A window over the spot shows by itself what it enlarges.
        let framed = look.frame && !look.covers();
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
            // No game to look at: it goes below, says so, and the picture is as there.
            for place in [Where::Center, Where::Hand] {
                wish.look.set(Some(Look { place, ..Look::default() }));
                (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
                assert!(shown("") && shown(".frame") && wish.instead.get() && !wish.failed.get(), "{place:?}");
            }
            wish.look.set(Some(Look::default()));
            (0..12).for_each(|_| s.tick(&vr, &gfx, &wish, head, [None; 2], theme, 0.011));
            assert!(shown("") && !wish.instead.get());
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

    /// Straight ahead and over a hand it shows the game's own window. The
    /// pretend one is plain, so what fits is told and not searched.
    #[test]
    fn over_what_it_enlarges_the_window_shows_the_games_own() {
        use crate::drag::props::Prop;
        use luma_ovr::lineup::Fit;
        use std::sync::atomic::Ordering::Relaxed;
        use windows::Graphics::Capture::GraphicsCaptureSession;
        let _desk = crate::window::DESK.lock();
        let _alone = fake::alone();
        crate::window::stay_ready();
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            println!("this Windows cannot capture windows, so that was not checked");
            return;
        }
        let gfx = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let mut game = Prop::open("takes", (100, 100));
        let area = game.area();
        fake::GAME.store(game.process(), Relaxed);
        let vr = fake::vr();
        let mut s = Spyglass::new(&vr).unwrap();
        let (wish, head, theme) = (Wish::default(), Some(Pose::IDENTITY), &Theme::default());
        let shown = |part: &str| seen(|s| s.visible.iter().any(|h| s.names[h] == format!("luma-ovr.zoom{part}")));
        let hand = Some(Pose { pos: Vec3::new(0.1, -0.2, -0.5), ..Pose::IDENTITY });
        // The window never changes, so little time passes for the app.
        let run = |s: &mut Spyglass, hands, until: &dyn Fn() -> bool| {
            (0..150).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                game.rename(if wish.look.get().is_some_and(|l| l.zoom > 3.0) { "takes" } else { "takes." });
                s.tick(&vr, &gfx, &wish, head, hands, theme, 0.004);
                until()
            })
        };
        fake::with_mirror(|| {
            wish.look.set(Some(Look { place: Where::Center, ..Look::default() }));
            // A plain view fits nothing: below, after a while.
            assert!(!run(&mut s, [None; 2], &|| shown("")), "nothing shows while it looks");
            let size = s.open.as_ref().and_then(|o| o.game.as_ref()).and_then(|g| g.size()).expect("a picture of the window");
            assert!(size.0.abs_diff(area[2] as u32) < 4, "{size:?} {area:?}");
            s.close();
            s.known = Some(Known { process: game.process(), size, fit: Fit { left: true, share: 1.0 } });
            assert!(run(&mut s, [None; 2], &|| shown("")) && !shown(".frame") && !wish.instead.get());
            let t = s.target.as_ref().unwrap();
            let px = crate::gfx::tests::read(&gfx, t);
            let middle = px[(t.size.1 / 2 * t.size.0 + t.size.0 / 2) as usize];
            println!("captured (zoom of a game): {size:?}, middle {middle:?}");
            assert!(middle != [0, 0, 255, 255] && middle != [0, 255, 0, 255], "SteamVR's picture");
            wish.look.set(Some(Look { place: Where::Hand, ..Look::default() }));
            run(&mut s, [None; 2], &|| !shown(""));
            assert!(!shown("") && !shown(".tag") && s.open.is_some(), "it waits for a hand that is lost");
            assert!(run(&mut s, [None, hand], &|| shown("")));
            for behind in [Vec3::new(0.1, -0.2, 0.5), Vec3::new(0.6, -0.2, 0.0)] {
                assert!(run(&mut s, [None, Some(Pose { pos: behind, ..Pose::IDENTITY })], &|| !shown("")), "{behind}");
                assert!(!shown(".tag") && s.open.is_some() && !wish.failed.get(), "it waits for a hand that is out of sight");
                assert!(run(&mut s, [None, hand], &|| shown("")));
            }
            // The other test looks at the same pretend SteamVR.
            wish.look.set(None);
            assert!(run(&mut s, [None; 2], &|| !shown("")));
        });
        fake::GAME.store(0, Relaxed);
    }
}
