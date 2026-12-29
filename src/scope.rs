//! The zoom: a window before the eyes that shows part of the headset's view
//! enlarged.
//!
//! SteamVR only hands out the finished picture of an eye, with every overlay
//! in it. A window over the very spot it enlarges would show itself without
//! end. So it hangs just below that spot, or above it.
//!
//! Straight ahead or over a hand it covers the spot. Then the picture comes
//! from the game's own window on the desktop, which has no overlays in it;
//! `lineup` finds out what that shows. A window for one eye with the picture of
//! the other was tried: with both eyes open they fight.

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
/// Over a hand it is as big as it would look this far away, and it hangs this
/// far above the controller. It never comes nearer to the eye than the last.
const REACH: f32 = 0.7;
const ABOVE_HAND: f32 = 0.08;
const NEAREST: f32 = 0.25;
/// A hand further than this from straight ahead is lowered, in radians.
const IN_VIEW: f32 = 0.87;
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

/// Where the window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Where {
    /// Seen from the spot it enlarges.
    #[default]
    Below,
    /// Straight ahead, over the spot.
    Center,
    Above,
    /// Over a hand. It enlarges what is behind it, like a magnifying glass.
    Hand,
}

/// How the wearer wants it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub zoom: f32,
    pub size: f32,
    pub place: Where,
    /// Draw a frame around the spot, where the window does not cover it.
    pub frame: bool,
    /// The hand that carries the window.
    pub left_hand: bool,
    pub steady: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { zoom: 3.0, size: 40.0, place: Where::Below, frame: true, left_hand: false, steady: true }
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
        let away = if self.place == Where::Hand { REACH } else { AWAY };
        let w = 2.0 * away * (self.size.to_radians() / 2.0).tan();
        Vec2::new(w, w * SHAPE)
    }

    /// How far to look up to the middle of the spot, and to that of the window,
    /// in radians. Neither moves when the zoom changes.
    fn turns(&self) -> (f32, f32) {
        let side = match self.place {
            Where::Below => 1.0,
            Where::Above => -1.0,
            Where::Center | Where::Hand => return (0.0, 0.0),
        };
        let half = (self.size.to_radians() / 2.0).tan() * SHAPE;
        let apart = half.atan() + (half / ZOOMS.0).atan() + MARGIN + MOST_OFF;
        (apart * UP * side, apart * (UP - 1.0) * side)
    }

    /// The switch that only means something for the place it is at.
    pub fn own(&self) -> bool {
        let mut look = *self;
        *look.own_mut()
    }

    pub fn own_mut(&mut self) -> &mut bool {
        match self.place {
            Where::Below | Where::Center | Where::Above => &mut self.frame,
            Where::Hand => &mut self.left_hand,
        }
    }

    /// Whether the window covers what it enlarges.
    pub fn covers(&self) -> bool {
        matches!(self.place, Where::Center | Where::Hand)
    }

    /// The window's middle, seen from the head, and how far away it is.
    /// None while the hand it belongs to is missing.
    pub fn hang(&self, hands: [Option<Vec3>; 2]) -> Option<(Pose, f32)> {
        Some(match self.place {
            Where::Below | Where::Above => {
                let rot = Quat::from_rotation_x(self.turns().1);
                (Pose { pos: rot * Vec3::NEG_Z * AWAY, rot }, AWAY)
            }
            Where::Center => (Pose { pos: Vec3::NEG_Z * AWAY, rot: Quat::IDENTITY }, AWAY),
            Where::Hand => {
                let hand = hands[if self.left_hand { 0 } else { 1 }]?;
                let to = hand + Vec3::Y * (self.metres().y / 2.0 + ABOVE_HAND);
                let dir = to.try_normalize()?;
                let far = to.length().max(NEAREST);
                // Turned to the face, and upright however the hand is held.
                let rot = Quat::from_rotation_y(f32::atan2(-dir.x, -dir.z)) * Quat::from_rotation_x(dir.y.clamp(-1.0, 1.0).asin());
                (Pose { pos: dir * far, rot }, far)
            }
        })
    }

    /// Pixels: about as fine as today's headsets show.
    pub fn pixels(&self) -> (u32, u32) {
        let w = (self.size as u32).div_ceil(8) * 256;
        (w, (w as f32 * SHAPE) as u32)
    }
}

/// Slides the enlarged part so that it stays inside of what a picture shows:
/// left, top, right and bottom.
pub fn keep_inside(part: Window, [l, t, r, b]: [f32; 4]) -> Window {
    let at = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|p| {
        let q = part * p.extend(1.0);
        Vec2::new(q.x, q.y) / q.z
    });
    let (lo, hi) = at.iter().fold((at[0], at[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let slide = |lo: f32, hi: f32, from: f32, to: f32| match () {
        _ if hi - lo > to - from => (from + to - lo - hi) / 2.0,
        _ => (from - lo).max(0.0) + (to - hi).min(0.0),
    };
    Window::from_translation(Vec2::new(slide(lo.x, hi.x, l, r), slide(lo.y, hi.y, t, b))) * part
}

/// Whether a hand is held up where the head looks.
pub fn in_view(head: Pose, hand: Option<Pose>) -> bool {
    let Some(hand) = hand else { return false };
    (head.rot.inverse() * (hand.pos - head.pos)).angle_between(Vec3::NEG_Z) < IN_VIEW
}

/// How the menu tells the part that draws what to do, and hears back.
#[derive(Default)]
pub struct Wish {
    /// None while it is closed, and then nothing is done at all.
    pub look: Cell<Option<Look>>,
    /// Set when SteamVR would not hand over its picture.
    pub failed: Cell<bool>,
    /// It is below for now, as the game's window is of no use.
    pub instead: Cell<bool>,
}
pub type SharedWish = Rc<Wish>;

/// Where everything goes, all seen from the head.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub size: Vec2,
    /// The enlarged part of the eye's picture.
    pub part: Window,
    /// The frame around that part, and how wide it is.
    pub frame: Pose,
    pub frame_width: f32,
}

/// `from` is the eye whose picture is used, as seen from the head, and `far`
/// how far the window is from who looks at it. `off` is where the steadied view
/// points. If both eyes see it they get the same picture, so that it is as easy
/// to look at as any screen, however strong the zoom.
pub fn lens(look: &Look, from: Eye, far: f32, off: Quat) -> Option<Lens> {
    let size = look.metres();
    let rot = (off * Quat::from_rotation_x(look.turns().0)).normalize();
    let seen = |far: f32| Pose { pos: from.pose.pos + rot * Vec3::NEG_Z * far, rot };
    let part = window(Frame { pose: seen(far), size: size / look.zoom }, from)?;
    let frame_width = size.x / look.zoom * FAR / AWAY + 2.0 * FAR * FRAME;
    Some(Lens { size, part, frame: seen(FAR), frame_width })
}

/// Takes the shake out of the view, as a head never keeps still enough for a
/// strong zoom.
#[derive(Default)]
pub struct Steady {
    held: Option<Quat>,
    /// The head in the picture SteamVR made last, one frame ago, and where the
    /// view was to point then.
    pictured: Option<(Quat, Quat)>,
}

impl Steady {
    /// Which way to look, as seen from the head in SteamVR's last picture.
    /// `aim` is where the view should point: with the head, or past a hand.
    pub fn update(&mut self, head: Quat, aim: Quat, on: bool, dt: f32) -> Quat {
        let (eyes, pictured) = self.pictured.replace((head, aim)).unwrap_or((head, aim));
        if !on {
            self.held = None;
            return (eyes.inverse() * pictured).normalize();
        }
        let held = self.held.unwrap_or(aim);
        let far = (held.angle_between(aim) / MOST_OFF).min(1.0);
        let lag = LAG.0 + (LAG.1 - LAG.0) * far * far;
        let mut held = held.slerp(aim, 1.0 - (-dt / lag).exp()).normalize();
        let off = held.angle_between(pictured);
        if off > MOST_OFF {
            held = pictured.slerp(held, MOST_OFF / off).normalize();
        }
        self.held = Some(held);
        (eyes.inverse() * held).normalize()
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
        for place in [Where::Below, Where::Center, Where::Above] {
            for side in [-1.0, 1.0] {
                let look = Look { place, zoom: 4.0, ..Look::default() };
                let (hung, far) = look.hang([None; 2]).unwrap();
                let l = lens(&look, eye(side), far, Quat::IDENTITY).unwrap();
                let ahead = l.frame.rot * Vec3::NEG_Z;
                assert!(at(&l, Vec2::splat(0.5)).distance(sees(eye(side), ahead)) < 1e-4);
                let up = [(Where::Below, 1.0), (Where::Center, 0.0), (Where::Above, -1.0)].into_iter().find(|p| p.0 == place).unwrap().1;
                assert!(ahead.y * up > 0.0 || (up == 0.0 && ahead.y.abs() < 1e-6));
                assert!(hung.pos.y * up < 0.0 || (up == 0.0 && hung.pos.y == 0.0));
                // The window's edge is 20 degrees aside and shows a quarter of that.
                let edge = l.frame.rot * Vec3::new(20f32.to_radians().tan() / 4.0, 0.0, -1.0);
                assert!(at(&l, Vec2::new(1.0, 0.5)).distance(sees(eye(side), edge)) < 1e-4);
            }
        }
    }

    /// Otherwise it would show itself.
    #[test]
    fn neither_the_window_nor_the_frame_covers_the_spot() {
        for (place, zoom, size) in [Where::Below, Where::Above].into_iter().flat_map(|a| [2.0, 3.0, 10.0].into_iter().flat_map(move |z| [20.0, 40.0, 50.0].map(|s| (a, z, s)))) {
            for (yaw, pitch) in [(0.0, 0.0), (MOST_OFF, 0.0), (-MOST_OFF, 0.0), (0.0, MOST_OFF), (0.0, -MOST_OFF)] {
                let look = Look { zoom, size, place, ..Look::default() };
                let off = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
                let from = eye(1.0);
                let (hung, far) = look.hang([None; 2]).unwrap();
                let l = lens(&look, from, far, off).unwrap();
                let half = look.metres() / zoom / AWAY / 2.0;
                for i in 0..=40 {
                    let t = i as f32 / 20.0 - 1.0;
                    for v in [Vec2::new(t, 1.0), Vec2::new(t, -1.0), Vec2::new(1.0, t), Vec2::new(-1.0, t)] {
                        let dir = l.frame.rot * (v * half).extend(-1.0);
                        let ray = Ray { origin: from.pose.pos, dir: dir.normalize() };
                        assert!(hit_panel(ray, hung, l.size).is_none(), "{look:?}");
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
            let aim = was * s.update(head, head, true, DT);
            if i > 60 {
                shown = shown.max(aim.angle_between(Quat::IDENTITY));
            }
            last = Some(head);
        }
        assert!(shown < 0.003, "{shown}");
        let mut s = Steady::default();
        for i in 0..90 {
            let head = Quat::from_rotation_y(i as f32 * DT);
            assert!(s.update(head, head, true, DT).to_axis_angle().1 <= MOST_OFF + 1e-3);
        }
        for _ in 0..180 {
            s.update(Quat::from_rotation_y(1.0), Quat::from_rotation_y(1.0), true, DT);
        }
        assert!(s.update(Quat::from_rotation_y(1.0), Quat::from_rotation_y(1.0), true, DT).to_axis_angle().1 < 1e-3, "it arrives");
        let far = Quat::from_rotation_y(2.0);
        assert!(s.update(far, far, false, DT).to_axis_angle().1 < 1e-3);
        // A hand that points elsewhere: aimed at from the head one frame ago.
        let aim = far * Quat::from_rotation_x(0.4);
        s.update(far, aim, false, DT);
        for on in [false, true] {
            assert!(s.update(Quat::IDENTITY, aim, on, DT).angle_between(Quat::from_rotation_x(0.4)) < 1e-3);
            s.update(far, aim, on, DT);
        }
    }

    /// The window over a hand faces the head, stands on the hand and shows what
    /// is behind its middle.
    #[test]
    fn over_a_hand_it_works_like_a_magnifying_glass() {
        for left_hand in [false, true] {
            let look = Look { place: Where::Hand, left_hand, zoom: 4.0, ..Look::default() };
            let source = eye(-1.0);
            for hand in [Vec3::new(0.2, -0.3, -0.5), Vec3::new(-0.3, 0.1, -0.4), Vec3::new(0.0, -0.1, -0.1)] {
                let mut hands = [None; 2];
                assert!(look.hang(hands).is_none());
                hands[if left_hand { 0 } else { 1 }] = Some(hand);
                let (at, far) = look.hang(hands).unwrap();
                let dir = at.pos / far;
                assert!(far >= NEAREST - 1e-5 && (at.rot * Vec3::NEG_Z).distance(dir) < 1e-4, "{hand}");
                assert!((at.rot * Vec3::X).y.abs() < 1e-5, "upright");
                if far > NEAREST {
                    assert!((at.pos - hand).distance(Vec3::Y * (look.metres().y / 2.0 + ABOVE_HAND)) < 1e-4);
                }
                let l = lens(&look, source, far, at.rot).unwrap();
                assert!(super::tests::at(&l, Vec2::splat(0.5)).distance(sees(source, dir)) < 1e-4);
                // Its edge shows what is a quarter as far aside.
                let edge = at.rot * Vec3::new(l.size.x / 2.0 / far / 4.0, 0.0, -1.0);
                assert!(super::tests::at(&l, Vec2::new(1.0, 0.5)).distance(sees(source, edge)) < 1e-4);
            }
        }
        let head = Pose { pos: Vec3::Y * 1.6, rot: Quat::from_rotation_y(1.0) };
        let hand = |v| Some(head.then(Pose { pos: v, rot: Quat::IDENTITY }));
        assert!(in_view(head, hand(Vec3::new(0.15, -0.25, -0.45))));
        assert!(!in_view(head, hand(Vec3::new(0.2, -0.7, -0.1))) && !in_view(head, None));
    }

    #[test]
    fn the_enlarged_part_stays_inside_of_a_low_window() {
        let part = |x: f32, y: f32| Window::from_translation(Vec2::new(x, y)) * Window::from_scale(Vec2::new(0.2, 0.4));
        let at = |w: Window, p: Vec2| w.transform_point2(p);
        let bounds = [0.0, 0.1, 1.0, 1.0];
        assert_eq!(keep_inside(part(0.3, 0.3), bounds), part(0.3, 0.3));
        assert!(at(keep_inside(part(-0.1, -0.2), bounds), Vec2::ZERO).distance(Vec2::new(0.0, 0.1)) < 1e-5);
        assert!(at(keep_inside(part(0.9, 0.8), bounds), Vec2::ONE).distance(Vec2::ONE) < 1e-5);
        // One that is too large is in the middle.
        assert!(at(keep_inside(part(0.5, 0.0), [0.0, 0.4, 1.0, 0.6]), Vec2::splat(0.5)).distance(Vec2::new(0.6, 0.5)) < 1e-5);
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
