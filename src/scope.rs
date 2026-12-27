//! The zoom: a window before one eye that shows the middle of the headset's
//! view enlarged.
//!
//! SteamVR only hands out the finished picture of an eye, with every overlay
//! in it. A window before both eyes would cover the very thing it enlarges and
//! show itself without end. So it works like a telescope: one eye looks through
//! it, and the picture comes from the other, before which that spot stays clear.

use crate::photo::{window, Eye, Frame, Window};
use crate::space::Pose;
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::rc::Rc;

pub const ZOOMS: (f32, f32) = (1.5, 10.0);
/// Width of the window in degrees.
pub const SIZES: (f32, f32) = (20.0, 60.0);
/// Its height as a share of its width.
const SHAPE: f32 = 0.75;
/// Metres to the window. Far, so that both eyes have it nearly in one place.
const AWAY: f32 = 2.0;
/// How far a steadied view may lag behind the head, in radians.
const MOST_OFF: f32 = 0.026;
/// Seconds a steadied view stays behind a head that shakes, and one that turns.
const LAG: (f32, f32) = (0.3, 0.02);
/// Kept clear around the enlarged spot, in radians.
const MARGIN: f32 = 0.012;

/// How the wearer wants it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub zoom: f32,
    pub size: f32,
    /// The left eye looks through it.
    pub left_eye: bool,
    /// Darken what the other eye sees there.
    pub cover: bool,
    pub steady: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { zoom: 3.0, size: 40.0, left_eye: false, cover: true, steady: true }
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

    /// Pixels for one eye: about as fine as today's headsets show.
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
    /// The enlarged part of the other eye's picture.
    pub part: Window,
    /// What stays clear for the other eye: middle and half its size, both as
    /// shares of the window.
    pub hole: [Vec2; 2],
}

/// `through` is the eye that looks through it and `from` the one whose picture
/// is used, both as seen from the head. `off` is where the steadied view points.
pub fn lens(look: &Look, through: Eye, from: Eye, off: Quat) -> Option<Lens> {
    let size = look.metres();
    let seen = Pose { pos: from.pose.pos + off * Vec3::NEG_Z * AWAY, rot: off };
    let part = window(Frame { pose: seen, size: size / look.zoom }, from)?;
    let room = MARGIN + if look.steady { MOST_OFF } else { 0.0 };
    let aside = from.pose.pos - through.pose.pos;
    let hole = [Vec2::new(0.5 + aside.x / size.x, 0.5 - aside.y / size.y), (size / look.zoom / 2.0 + AWAY * room) / size];
    Some(Lens { at: Pose { pos: through.pose.pos + Vec3::NEG_Z * AWAY, rot: Quat::IDENTITY }, size, part, hole })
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
    fn it_enlarges_what_is_straight_ahead() {
        for left_eye in [false, true] {
            let side = if left_eye { -1.0 } else { 1.0 };
            let look = Look { left_eye, zoom: 4.0, ..Look::default() };
            let l = lens(&look, eye(side), eye(-side), Quat::IDENTITY).unwrap();
            assert!(at(&l, Vec2::splat(0.5)).distance(sees(eye(-side), Vec3::NEG_Z)) < 1e-4);
            // The window's edge is 20 degrees aside and shows a quarter of that.
            let edge = Vec3::new(20f32.to_radians().tan() / 4.0, 0.0, -1.0);
            assert!(at(&l, Vec2::new(1.0, 0.5)).distance(sees(eye(-side), edge)) < 1e-4);
            assert!((l.at.pos.x - 0.032 * side).abs() < 1e-6, "straight before the eye that looks through it");
        }
    }

    /// Otherwise it would enlarge its own cover.
    #[test]
    fn the_enlarged_spot_is_never_covered() {
        for zoom in [1.5, 3.0, 10.0] {
            for size in [20.0, 60.0] {
                for (yaw, pitch) in [(0.0, 0.0), (MOST_OFF, 0.0), (-MOST_OFF, 0.0), (0.0, MOST_OFF), (0.0, -MOST_OFF)] {
                    let look = Look { zoom, size, ..Look::default() };
                    let off = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
                    let from = eye(-1.0);
                    let l = lens(&look, eye(1.0), from, off).unwrap();
                    for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
                        // Each corner of the spot, seen on the window's plane.
                        let half = (corner - 0.5) * look.metres() / zoom;
                        let dir = off * Vec3::new(half.x, -half.y, -AWAY);
                        let on = from.pose.pos + dir * (AWAY / -dir.z) - l.at.pos;
                        let uv = Vec2::new(0.5 + on.x / l.size.x, 0.5 - on.y / l.size.y);
                        assert!((uv - l.hole[0]).abs().cmplt(l.hole[1]).all(), "zoom {zoom} size {size}");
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
        assert_eq!((l.zoom, l.size), (3.0, 60.0));
    }
}
