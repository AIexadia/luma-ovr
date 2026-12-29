//! The zoom: a window before the eyes that shows part of the headset's view
//! enlarged.
//!
//! SteamVR only hands out the finished picture of an eye, with every overlay
//! in it. A window over the very spot it enlarges would show itself without
//! end. So it hangs just below that spot, or above it. A window for one eye
//! that covers the spot was tried: with both eyes open they fight.

use crate::photo::{window, Eye, Frame, Window};
use crate::space::Pose;
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::rc::Rc;

pub const ZOOMS: (f32, f32) = (2.0, 10.0);
/// Width of the window in degrees.
pub const SIZES: (f32, f32) = (20.0, 50.0);
/// The thickness of the frame's lines, as a share of its width.
pub const FRAME_LINE: f32 = 0.025;
/// Its height as a share of its width.
pub const SHAPE: f32 = 0.75;
/// Metres to the window.
const AWAY: f32 = 2.0;
/// Metres to the frame around the spot. Far, so that it is not seen double
/// against what lies in it.
const FAR: f32 = 10.0;
/// The spot is this share of the way up, and the window hangs the rest down.
const UP: f32 = 0.35;
/// How far a steadied view may lag behind the head, in radians.
const MOST_OFF: f32 = 0.026;
/// Seconds a steadied view stays behind a head that shakes, and one that turns.
const LAG: (f32, f32) = (0.3, 0.02);
/// Kept clear around the enlarged spot, in radians.
const MARGIN: f32 = 0.012;
/// Between the spot and the outside of its frame, in radians.
const FRAME: f32 = 0.0175;

/// How the wearer wants it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub zoom: f32,
    pub size: f32,
    /// The window is above the spot instead of below it.
    pub above: bool,
    /// Draw a frame around the spot.
    pub frame: bool,
    pub steady: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { zoom: 3.0, size: 40.0, above: false, frame: true, steady: true }
    }
}

fn within(v: f32, (lo, hi): (f32, f32), or: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { or }
}

impl Look {
    pub fn checked(mut self) -> Look {
        self.zoom = within(self.zoom, ZOOMS, Look::default().zoom);
        self.size = within(self.size, SIZES, Look::default().size);
        self
    }

    /// Where the slider for the zoom sits, 0 to 1. Each bit of travel enlarges
    /// by the same share.
    pub fn zoom_knob(&self) -> f32 {
        (self.zoom / ZOOMS.0).log(ZOOMS.1 / ZOOMS.0).clamp(0.0, 1.0)
    }

    pub fn set_zoom_knob(&mut self, t: f32) {
        self.zoom = ZOOMS.0 * (ZOOMS.1 / ZOOMS.0).powf(t.clamp(0.0, 1.0));
    }

    pub fn size_knob(&self) -> f32 {
        ((self.size - SIZES.0) / (SIZES.1 - SIZES.0)).clamp(0.0, 1.0)
    }

    pub fn set_size_knob(&mut self, t: f32) {
        self.size = SIZES.0 + t.clamp(0.0, 1.0) * (SIZES.1 - SIZES.0);
    }

    /// Width and height of the window in metres.
    pub fn metres(&self) -> Vec2 {
        let w = 2.0 * AWAY * (self.size.to_radians() / 2.0).tan();
        Vec2::new(w, w * SHAPE)
    }

    /// How far to look up to the middle of the spot, and to that of the window,
    /// in radians. Neither moves when the zoom changes.
    fn turns(&self) -> (f32, f32) {
        let half = (self.size.to_radians() / 2.0).tan() * SHAPE;
        let apart = half.atan() + (half / ZOOMS.0).atan() + MARGIN + MOST_OFF;
        let side = if self.above { -1.0 } else { 1.0 };
        (apart * UP * side, apart * (UP - 1.0) * side)
    }

    /// Pixels: about as fine as today's headsets show.
    pub fn pixels(&self) -> (u32, u32) {
        let w = (self.size as u32).div_ceil(8) * 256;
        (w, (w as f32 * SHAPE) as u32)
    }
}

/// How the menu tells the part that draws what to do, and hears back.
#[derive(Default)]
pub struct Wish {
    /// None while it is closed, and then nothing is done at all.
    pub look: Cell<Option<Look>>,
    /// Set when SteamVR would not hand over its picture.
    pub failed: Cell<bool>,
}
pub type SharedWish = Rc<Wish>;

/// Where everything goes, all seen from the head.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    /// The window's middle.
    pub at: Pose,
    pub size: Vec2,
    /// The enlarged part of the eye's picture.
    pub part: Window,
    /// The frame around that part, and how wide it is.
    pub frame: Pose,
    pub frame_width: f32,
}

/// `from` is the eye whose picture is used, as seen from the head. `off` is
/// where the steadied view points. Both eyes get the same picture, so that it
/// is as easy to look at as any screen, however strong the zoom.
pub fn lens(look: &Look, from: Eye, off: Quat) -> Option<Lens> {
    let size = look.metres();
    let (spot, window_at) = look.turns();
    let rot = (off * Quat::from_rotation_x(spot)).normalize();
    let seen = |far: f32| Pose { pos: from.pose.pos + rot * Vec3::NEG_Z * far, rot };
    let part = window(Frame { pose: seen(AWAY), size: size / look.zoom }, from)?;
    let turned = Quat::from_rotation_x(window_at);
    let frame_width = size.x / look.zoom * FAR / AWAY + 2.0 * FAR * FRAME;
    Some(Lens { at: Pose { pos: turned * Vec3::NEG_Z * AWAY, rot: turned }, size, part, frame: seen(FAR), frame_width })
}

/// Takes the shake out of the view, as a head never keeps still enough for a
/// strong zoom.
#[derive(Default)]
pub struct Steady {
    held: Option<Quat>,
    /// The head in the picture SteamVR made last, one frame ago.
    pictured: Option<Quat>,
}

impl Steady {
    /// Which way to look, as seen from the head in SteamVR's last picture.
    pub fn update(&mut self, head: Quat, on: bool, dt: f32) -> Quat {
        let pictured = self.pictured.replace(head).unwrap_or(head);
        if !on {
            self.held = None;
            return Quat::IDENTITY;
        }
        let held = self.held.unwrap_or(head);
        let far = (held.angle_between(head) / MOST_OFF).min(1.0);
        let lag = LAG.0 + (LAG.1 - LAG.0) * far * far;
        let mut held = held.slerp(head, 1.0 - (-dt / lag).exp()).normalize();
        let off = held.angle_between(pictured);
        if off > MOST_OFF {
            held = pictured.slerp(held, MOST_OFF / off).normalize();
        }
        self.held = Some(held);
        (pictured.inverse() * held).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::{hit_panel, Ray};
    use glam::Mat4;

    const DT: f32 = 1.0 / 90.0;

    /// Tangents 1.2 to every side, 32 mm aside and turned out a little.
    fn eye(side: f32) -> Eye {
        let projection = Mat4::from_cols_array_2d(&[
            [1.0 / 1.2, 0.0, 0.0, 0.0],
            [0.0, 1.0 / 1.2, 0.0, 0.0],
            [0.0, 0.0, -1.0, -1.0],
            [0.0, 0.0, -0.05, 0.0],
        ]);
        Eye { pose: Pose { pos: Vec3::new(0.032 * side, 0.0, 0.0), rot: Quat::from_rotation_y(-0.08 * side) }, projection }
    }

    fn at(l: &Lens, uv: Vec2) -> Vec2 {
        let p = l.part * uv.extend(1.0);
        Vec2::new(p.x, p.y) / p.z
    }

    /// Where the eye sees a direction, given from the head.
    fn sees(e: Eye, dir: Vec3) -> Vec2 {
        let c = e.projection * (e.pose.rot.inverse() * dir).extend(1.0);
        Vec2::new(c.x / c.w + 1.0, 1.0 - c.y / c.w) / 2.0
    }

    #[test]
    fn it_enlarges_the_spot_its_frame_is_around() {
        for above in [false, true] {
            for side in [-1.0, 1.0] {
                let l = lens(&Look { above, zoom: 4.0, ..Look::default() }, eye(side), Quat::IDENTITY).unwrap();
                let ahead = l.frame.rot * Vec3::NEG_Z;
                assert!(at(&l, Vec2::splat(0.5)).distance(sees(eye(side), ahead)) < 1e-4);
                assert_eq!(ahead.y > 0.0, !above);
                assert_eq!(l.at.pos.y < 0.0, !above);
                // The window's edge is 20 degrees aside and shows a quarter of that.
                let edge = l.frame.rot * Vec3::new(20f32.to_radians().tan() / 4.0, 0.0, -1.0);
                assert!(at(&l, Vec2::new(1.0, 0.5)).distance(sees(eye(side), edge)) < 1e-4);
            }
        }
    }

    /// Otherwise it would show itself.
    #[test]
    fn neither_the_window_nor_the_frame_covers_the_spot() {
        for (above, zoom, size) in [false, true].into_iter().flat_map(|a| [2.0, 3.0, 10.0].into_iter().flat_map(move |z| [20.0, 40.0, 50.0].map(|s| (a, z, s)))) {
            for (yaw, pitch) in [(0.0, 0.0), (MOST_OFF, 0.0), (-MOST_OFF, 0.0), (0.0, MOST_OFF), (0.0, -MOST_OFF)] {
                let look = Look { zoom, size, above, ..Look::default() };
                let off = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
                let from = eye(1.0);
                let l = lens(&look, from, off).unwrap();
                let half = look.metres() / zoom / AWAY / 2.0;
                for i in 0..=40 {
                    let t = i as f32 / 20.0 - 1.0;
                    for v in [Vec2::new(t, 1.0), Vec2::new(t, -1.0), Vec2::new(1.0, t), Vec2::new(-1.0, t)] {
                        let dir = l.frame.rot * (v * half).extend(-1.0);
                        let ray = Ray { origin: from.pose.pos, dir: dir.normalize() };
                        assert!(hit_panel(ray, l.at, l.size).is_none(), "{look:?}");
                        // The frame's lines take up this much of its picture.
                        let uv = hit_panel(ray, l.frame, Vec2::new(l.frame_width, l.frame_width * SHAPE)).unwrap().uv;
                        let line = Vec2::new(FRAME_LINE, FRAME_LINE / SHAPE);
                        assert!(uv.cmpgt(line).all() && uv.cmplt(1.0 - line).all(), "{look:?} {uv}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_shaking_head_gives_a_steady_picture_and_a_turning_one_is_followed() {
        let mut s = Steady::default();
        let (mut last, mut shown) = (None::<Quat>, 0.0f32);
        for i in 0..180 {
            // A third of a degree, three times a second.
            let head = Quat::from_rotation_y((i as f32 * DT * 3.0 * std::f32::consts::TAU).sin() * 0.006);
            let was = last.unwrap_or(head);
            let aim = was * s.update(head, true, DT);
            if i > 60 {
                shown = shown.max(aim.angle_between(Quat::IDENTITY));
            }
            last = Some(head);
        }
        assert!(shown < 0.003, "{shown}");
        let mut s = Steady::default();
        for i in 0..90 {
            let head = Quat::from_rotation_y(i as f32 * DT);
            assert!(s.update(head, true, DT).to_axis_angle().1 <= MOST_OFF + 1e-3);
        }
        for _ in 0..180 {
            s.update(Quat::from_rotation_y(1.0), true, DT);
        }
        assert!(s.update(Quat::from_rotation_y(1.0), true, DT).to_axis_angle().1 < 1e-3, "it arrives");
        assert_eq!(s.update(Quat::from_rotation_y(2.0), false, DT), Quat::IDENTITY);
    }

    #[test]
    fn sliders_read_back_what_they_set_and_odd_settings_are_put_right() {
        let mut l = Look::default();
        for t in [0.0, 0.4, 1.0] {
            l.set_zoom_knob(t);
            l.set_size_knob(t);
            assert!((l.zoom_knob() - t).abs() < 1e-4 && (l.size_knob() - t).abs() < 1e-4);
        }
        let l = Look { zoom: f32::NAN, size: 900.0, ..l }.checked();
        assert_eq!((l.zoom, l.size), (3.0, 50.0));
    }
}
