//! Taking pictures: the two-handed framing gesture, and which part of the
//! headset's view the frame covers.

use crate::pointer::Fresh;
use crate::space::{hit_plane, Pose, Ray};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use std::collections::VecDeque;

/// Seconds the gesture must be held before the frame opens.
const HOLD: f32 = 0.35;
/// Seconds the hands may lose the gesture before the frame closes.
const GRACE: f32 = 0.25;
/// Seconds a frame waits with a finger on the trigger.
const PATIENCE: f32 = 1.0;
/// Seconds before the gesture can open another frame.
const REST: f32 = 1.0;
/// The same after a picture, to leave time to look at it.
const REST_AFTER: f32 = 2.2;
/// Seconds to look back when the trigger is pulled, because pulling it shakes
/// the hand.
const LOOK_BACK: f32 = 0.12;
/// Seconds to wait for hands after being asked to take a picture.
const ARMED: f32 = 8.0;
const LAG: f32 = 0.05;
const MIN_SIDE: f32 = 0.05;
/// The gesture opens nothing smaller than this.
const OPEN_SIDE: f32 = 0.07;
/// Room left between a hand and the corner it holds, in metres.
const MARGIN: f32 = 0.015;
/// A head tilted less than this still takes a level picture.
const LEVEL: f32 = 0.2;

/// The frame turns with the hands up to this far from facing the eyes.
const MOST_TURN: f32 = 1.13;

/// The flat of a hand. Framing fingers lie in it, whichever way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palm {
    /// Between the thumb and the index finger: the corner of the L.
    pub corner: Vec3,
    /// Straight out of the hand, to either side.
    pub normal: Vec3,
    /// The way straight fingers point, and the way a thumb held out does.
    pub fingers: Vec3,
    pub thumb: Vec3,
}

impl Palm {
    /// From the joints where the thumb and two fingers meet the hand. Those
    /// stay put while the fingers move.
    pub fn new(wrist: Vec3, thumb: Vec3, index: Vec3, little: Vec3) -> Option<Palm> {
        let normal = (index - wrist).cross(little - wrist).try_normalize()?;
        let fingers = ((index + little) / 2.0 - wrist).try_normalize()?;
        let side = index - little;
        let out = (side - fingers * side.dot(fingers)).try_normalize()?;
        Some(Palm { corner: (thumb + index) / 2.0, normal, fingers, thumb: out })
    }

    /// The same, for a hand whose joints were given relative to `at`.
    pub fn seen_from(self, at: Pose) -> Palm {
        Palm { corner: at.offset(self.corner).pos, normal: at.rot * self.normal, fingers: at.rot * self.fingers, thumb: at.rot * self.thumb }
    }

    /// How well the L of thumb and index finger opens towards `other`, the
    /// opposite corner of a frame: 1 or more anywhere between the two, 0 for
    /// hands that merely point ahead side by side.
    fn opens_to(&self, other: Vec3) -> f32 {
        let across = (other - self.corner).normalize_or_zero();
        let (a, b) = (self.fingers.dot(across), self.thumb.dot(across));
        // Past either edge of the L is not inside it, but hands are not exact.
        if a.min(b) < -0.3 { 0.0 } else { a + b }
    }
}

/// What the camera knows about one hand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    /// The pointing pose: along the index finger.
    pub pose: Option<Pose>,
    /// Thumb to little finger, 0 straight to 1 curled. None if the
    /// controller does not sense fingers.
    pub fingers: Option<[f32; 5]>,
    /// None if the controller does not sense hands.
    pub palm: Option<Palm>,
    pub shutter: bool,
    pub cancel: bool,
}

/// A rectangle in the room, facing the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub pose: Pose,
    pub size: Vec2,
}

impl Frame {
    /// A point on the frame. 0,0 is the top left and 1,1 the bottom right.
    pub fn at(&self, uv: Vec2) -> Vec3 {
        self.pose.offset(Vec3::new((uv.x - 0.5) * self.size.x, (0.5 - uv.y) * self.size.y, 0.0)).pos
    }

    /// Its size as it looks from `eye`: a side that runs away looks shorter.
    pub fn seen_size(&self, eye: Vec3) -> Vec2 {
        let away = (self.pose.pos - eye).normalize_or_zero();
        let seen = |side: Vec3| (1.0 - (self.pose.rot * side).dot(away).powi(2)).max(0.0).sqrt();
        self.size * Vec2::new(seen(Vec3::X), seen(Vec3::Y))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Opened,
    Closed,
    /// Take this picture. The frame has closed.
    Snap(Frame),
}

#[derive(Default)]
pub struct Framer {
    /// The frame as shown.
    frame: Option<Frame>,
    recent: VecDeque<(f32, Frame)>,
    held: f32,
    lost: f32,
    rest: f32,
    /// Seconds left to raise both hands, when opened from a button.
    armed: Option<f32>,
    fresh: [Fresh; 2],
}

impl Framer {
    pub fn frame(&self) -> Option<Frame> {
        self.frame
    }

    /// True while waiting for hands after `arm`.
    pub fn armed(&self) -> bool {
        self.armed.is_some()
    }

    /// While this is true the camera needs the triggers.
    pub fn busy(&self) -> bool {
        self.frame.is_some() || self.armed()
    }

    /// Opens a frame as soon as both hands are up, whatever the fingers do.
    /// This is the way in for controllers that do not sense fingers.
    pub fn arm(&mut self) {
        self.close();
        self.rest = 0.0;
        self.armed = Some(ARMED);
        self.fresh.iter_mut().for_each(Fresh::arrive);
    }

    pub fn close(&mut self) {
        *self = Framer { rest: REST, ..Framer::default() };
    }

    /// One frame. `eye` is the eye the picture is taken from; `gesture` is
    /// whether the fingers alone may open a frame.
    pub fn update(&mut self, head: Pose, eye: Pose, hands: &[Hand; 2], gesture: bool, dt: f32) -> Option<Event> {
        self.rest = (self.rest - dt).max(0.0);
        let wanted = raised(head, hands).then(|| between(head, eye, hands)).flatten();

        if !self.busy() {
            let ready = gesture && self.rest == 0.0 && wanted.is_some_and(|f| f.size.min_element() > OPEN_SIDE) && hands.iter().all(|h| framing(h, head)) && paired(head, hands, 0.7);
            self.held = if ready { self.held + dt } else { 0.0 };
            if self.held < HOLD {
                return None;
            }
            self.held = 0.0;
            self.lost = 0.0;
            self.frame = wanted;
            self.fresh.iter_mut().for_each(Fresh::arrive);
            return Some(Event::Opened);
        }

        let (mut shutter, mut cancel) = (false, false);
        for (h, fresh) in hands.iter().zip(&mut self.fresh) {
            let [s, c, ..] = fresh.filter([h.shutter, h.cancel, false, false]);
            shutter |= s;
            cancel |= c;
        }
        if cancel {
            self.close();
            return Some(Event::Closed);
        }

        if let Some(left) = &mut self.armed {
            *left -= dt;
            if let (None, Some(f)) = (self.frame, wanted) {
                self.frame = Some(f);
                return Some(Event::Opened);
            }
            if self.frame.is_none() && *left > 0.0 {
                return None;
            }
        }

        let by_hand = self.armed.is_none();
        // A finger settling on the trigger holds the frame still.
        let on_trigger = by_hand && hands.iter().any(|h| h.fingers.is_some_and(|f| f[1] > 0.4));
        let kept = wanted.is_some() && (!by_hand || hands.iter().all(still_framing) && paired(head, hands, 0.3));
        self.lost = if kept && !on_trigger { 0.0 } else { self.lost + dt };
        if shutter {
            if let Some(f) = self.recent.front().map(|r| r.1).or(self.frame) {
                self.close();
                self.rest = REST_AFTER;
                return Some(Event::Snap(f));
            }
        }
        if self.lost > if kept { PATIENCE } else { GRACE } || self.frame.is_none() {
            self.close();
            return Some(Event::Closed);
        }
        if let (Some(now), Some(next), true) = (self.frame, wanted, kept && !on_trigger) {
            let t = 1.0 - (-dt / LAG).exp();
            self.frame = Some(Frame { pose: now.pose.glide(next.pose, dt, LAG), size: now.size.lerp(next.size, t) });
        }
        self.recent.iter_mut().for_each(|r| r.0 += dt);
        while self.recent.front().is_some_and(|r| r.0 > LOOK_BACK) {
            self.recent.pop_front();
        }
        self.recent.extend(self.frame.map(|f| (0.0, f)));
        None
    }
}

/// Whether both hands are held up in view.
fn raised(head: Pose, hands: &[Hand; 2]) -> bool {
    let ahead = head.rot * Vec3::NEG_Z;
    hands.iter().filter_map(|h| h.pose).filter(|p| {
        let to = p.pos - head.pos;
        (0.12..1.1).contains(&to.length()) && to.normalize().dot(ahead) > 0.6
    }).count() == 2
}

/// Thumb and index finger out, the rest curled, and the index finger running
/// across the view. That last part sets it apart from pointing at something or
/// aiming a gun, where the finger runs away from the eyes.
fn framing(h: &Hand, head: Pose) -> bool {
    let (Some([thumb, index, middle, ring, little]), Some(p)) = (h.fingers, h.pose) else { return false };
    let across = (p.rot * Vec3::NEG_Z).dot((p.pos - head.pos).normalize_or_zero()).abs() < 0.6;
    thumb < 0.4 && index < 0.25 && (middle + ring + little) / 3.0 > 0.6 && across
}

/// Whether the two Ls make a rectangle: each opens towards the other hand, by
/// at least `least`, and lies flat to the eyes. Relaxed hands, and hands holding
/// things in a game, can have the same fingers out but not this.
fn paired(head: Pose, hands: &[Hand; 2], least: f32) -> bool {
    let [Some(a), Some(b)] = hands.map(|h| h.palm) else { return false };
    [(a, b), (b, a)].iter().all(|(p, other)| {
        let flat = p.normal.dot((head.pos - p.corner).normalize_or_zero()).abs();
        p.opens_to(other.corner) > least && flat > least / 2.0
    })
}

/// Looser, so that the frame does not flicker, and blind to the finger that
/// is about to pull the trigger.
fn still_framing(h: &Hand) -> bool {
    h.fingers.is_none_or(|[thumb, _, middle, ring, little]| thumb < 0.8 && (middle + ring + little) / 3.0 > 0.35)
}

/// Which way a frame between two corners faces: the way the hands are turned.
/// A hand held edge-on to the eyes says little, so it counts for less, and
/// without hands to go by the frame faces the eyes.
fn facing(eyes: Vec3, corners: [Vec3; 2], palms: [Option<Palm>; 2]) -> Option<Vec3> {
    let to_eyes = (eyes - (corners[0] + corners[1]) / 2.0).try_normalize()?;
    let (mut z, mut sure) = (Vec3::ZERO, 0.0f32);
    for p in palms.into_iter().flatten() {
        let side = p.normal.dot(to_eyes);
        let t = ((side.abs() - 0.2) / 0.45).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t);
        z += p.normal * side.signum() * weight;
        sure = sure.max(weight);
    }
    z = (z + to_eyes * (1.0 - sure)).try_normalize()?;
    // Both hands belong on the frame. Close together, a small difference in
    // depth would swing it about, so there it counts for less.
    let across = corners[1] - corners[0];
    let along = across.normalize_or_zero();
    z = (z - along * z.dot(along) * (across.length() / 0.25).min(1.0)).try_normalize()?;
    if z.dot(to_eyes) < MOST_TURN.cos() {
        let aside = (z - to_eyes * z.dot(to_eyes)).try_normalize()?;
        z = to_eyes * MOST_TURN.cos() + aside * MOST_TURN.sin();
    }
    Some(z)
}

/// The rectangle whose opposite corners are at the two hands, as seen by `eye`.
fn between(head: Pose, eye: Pose, hands: &[Hand; 2]) -> Option<Frame> {
    let corner = |h: &Hand| h.palm.map(|p| p.corner).or(h.pose.map(|p| p.pos));
    let hands_at = [corner(&hands[0])?, corner(&hands[1])?];
    let mid = (hands_at[0] + hands_at[1]) / 2.0;
    let z = facing(head.pos, hands_at, [hands[0].palm, hands[1].palm])?;
    let rot = upright(head, z)?;
    let plane = Pose { pos: mid, rot };
    // The hands may be at different depths; what matters is where they appear.
    let spot = |p: Vec3| {
        let ray = Ray { origin: eye.pos, dir: (p - eye.pos).normalize_or_zero() };
        hit_plane(ray, plane, Vec2::ONE).map(|h| Vec2::new(h.uv.x - 0.5, 0.5 - h.uv.y))
    };
    let (a, b) = (spot(hands_at[0])?, spot(hands_at[1])?);
    let size = ((a - b).abs() - 2.0 * MARGIN).max(Vec2::splat(MIN_SIDE));
    Some(Frame { pose: plane.offset(((a + b) / 2.0).extend(0.0)), size })
}

/// Faces along `z`, turned with the head but level when the head nearly is.
fn upright(head: Pose, z: Vec3) -> Option<Quat> {
    let flat = |v: Vec3| (v - z * v.dot(z)).try_normalize();
    let tilted = flat(head.rot * Vec3::X)?;
    let steep = z.y.abs();
    let x = match Vec3::Y.cross(z).try_normalize() {
        Some(level) => {
            let roll = f32::atan2(level.cross(tilted).dot(z), level.dot(tilted));
            // Looking straight up or down there is no level to keep to.
            let dead = LEVEL * ((0.95 - steep) / 0.2).clamp(0.0, 1.0);
            Quat::from_axis_angle(z, roll.clamp(-dead, dead)).inverse() * tilted
        }
        None => tilted,
    };
    Some(Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)).normalize())
}

/// One eye of the headset.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub pose: Pose,
    /// From eye space to the picture SteamVR makes for this eye.
    pub projection: Mat4,
}

/// Where a frame lies in an eye's picture. `Window * (s, t, 1)`, divided by
/// its third part, takes a point of the photo to a point of the eye's picture;
/// both count from 0,0 at the top left to 1,1 at the bottom right.
pub type Window = Mat3;

pub fn window(frame: Frame, eye: Eye) -> Option<Window> {
    let back = eye.pose.inverse();
    let see = |s: f32, t: f32| {
        let p = back.offset(frame.at(Vec2::new(s, t))).pos;
        let c: Vec4 = eye.projection * p.extend(1.0);
        Vec3::new((c.x + c.w) / 2.0, (c.w - c.y) / 2.0, c.w)
    };
    let (origin, right, down) = (see(0.0, 0.0), see(1.0, 0.0), see(0.0, 1.0));
    let ahead = [origin, right, down, see(1.0, 1.0)].iter().all(|c| c.z > 1e-4);
    ahead.then(|| Mat3::from_cols(right - origin, down - origin, origin))
}

/// Photo size in pixels that keeps the detail of an eye picture of `eye` pixels.
pub fn pixels(w: &Window, eye: (u32, u32), shape: Vec2) -> (u32, u32) {
    let scale = Vec2::new(eye.0 as f32, eye.1 as f32);
    let at = |s: f32, t: f32| {
        let p = *w * Vec3::new(s, t, 1.0);
        Vec2::new(p.x, p.y) / p.z * scale
    };
    let (a, b, c, d) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0));
    // Pixels per metre, by the sharpest side.
    let wide = a.distance(b).max(c.distance(d)) / shape.x;
    let tall = a.distance(c).max(b.distance(d)) / shape.y;
    let most = 4096.0 / shape.max_element();
    let side = |m: f32| ((m * wide.max(tall).min(most)).round() as u32).clamp(16, 4096);
    (side(shape.x), side(shape.y))
}

/// A picture the way Windows' clipboard wants it: a header, then the rows from
/// the bottom up in blue, green, red, each filled up to four bytes.
pub fn dib((w, h): (u32, u32), rgba: &[u8]) -> Vec<u8> {
    let row = (w as usize * 3).next_multiple_of(4);
    let pixels = row * h as usize;
    let mut out = Vec::with_capacity(40 + pixels);
    // Size of the header, width, height, one plane of 24 bits, not packed.
    for n in [40, w, h, 1 | 24 << 16, 0, pixels as u32, 0, 0, 0, 0] {
        out.extend(n.to_le_bytes());
    }
    for line in rgba.chunks_exact(w as usize * 4).rev() {
        out.extend(line.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]));
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    const DT: f32 = 1.0 / 90.0;
    const L: [f32; 5] = [0.0, 0.05, 1.0, 1.0, 0.9];
    const HEAD: Pose = Pose { pos: Vec3::new(0.0, 1.7, 0.0), rot: Quat::IDENTITY };

    /// A hand at `pos`, its index finger pointing up.
    fn hand(pos: Vec3, fingers: [f32; 5]) -> Hand {
        Hand { pose: Some(Pose { pos, rot: Quat::from_rotation_x(FRAC_PI_2) }), fingers: Some(fingers), ..Hand::default() }
    }

    /// A palm flat to the eyes, at the lower left (1) or the upper right (-1).
    fn flat_palm(corner: Vec3, side: f32) -> Option<Palm> {
        Some(Palm { corner, normal: Vec3::Z, fingers: Vec3::Y * side, thumb: Vec3::X * side })
    }

    fn pair(half: Vec2) -> [Hand; 2] {
        [-1.0, 1.0].map(|s| {
            let at = Vec3::new(half.x * s, 1.7 + half.y * s, -0.4);
            Hand { palm: flat_palm(at, -s), ..hand(at, L) }
        })
    }

    fn turn_palms(hands: [Hand; 2], turn: [Quat; 2]) -> [Hand; 2] {
        std::array::from_fn(|i| {
            let p = hands[i].palm.unwrap();
            let palm = Palm { normal: turn[i] * p.normal, fingers: turn[i] * p.fingers, thumb: turn[i] * p.thumb, ..p };
            Hand { palm: Some(palm), ..hands[i] }
        })
    }

    fn run(f: &mut Framer, hands: &[Hand; 2], seconds: f32) -> Vec<Event> {
        (0..(seconds / DT) as usize).filter_map(|_| f.update(HEAD, HEAD, hands, true, DT)).collect()
    }

    #[test]
    fn hands_apart_make_it_bigger_and_together_smaller() {
        let mut f = Framer::default();
        assert_eq!(run(&mut f, &pair(Vec2::new(0.1, 0.08)), 0.3), []);
        assert_eq!(run(&mut f, &pair(Vec2::new(0.1, 0.08)), 0.2), [Event::Opened]);
        let first = f.frame().unwrap();
        assert!((first.size - Vec2::new(0.17, 0.13)).abs().max_element() < 1e-3, "{first:?}");
        run(&mut f, &pair(Vec2::new(0.2, 0.15)), 0.5);
        let big = f.frame().unwrap().size;
        run(&mut f, &pair(Vec2::new(0.06, 0.05)), 0.5);
        let small = f.frame().unwrap().size;
        assert!(big.cmpgt(first.size).all() && small.cmplt(first.size).all());
    }

    #[test]
    fn ordinary_play_never_opens_it() {
        let half = Vec2::new(0.15, 0.1);
        let aiming = pair(half).map(|h| Hand { pose: h.pose.map(|p| Pose { rot: Quat::IDENTITY, ..p }), ..h });
        let with = |fingers| pair(half).map(|h| Hand { fingers: Some(fingers), ..h });
        let low = pair(half).map(|h| Hand { pose: h.pose.map(|p| Pose { pos: p.pos - Vec3::Y * 0.7, ..p }), ..h });
        let mut one = pair(half);
        one[0].fingers = Some([1.0; 5]);
        let wands = pair(half).map(|h| Hand { fingers: None, ..h });
        for hands in [aiming, with([0.0; 5]), with([1.0; 5]), with([1.0, 0.0, 1.0, 1.0, 1.0]), low, one, wands] {
            assert_eq!(run(&mut Framer::default(), &hands, 3.0), []);
        }
        let mut off = Framer::default();
        assert!((0..300).all(|_| off.update(HEAD, HEAD, &pair(half), false, DT).is_none()));
    }

    /// The fingers of the gesture, but the hands do not make a rectangle:
    /// what used to pop up a frame when looking down at resting hands.
    #[test]
    fn the_right_fingers_are_not_enough() {
        let base = pair(Vec2::new(0.15, 0.1));
        // Controllers held as usual, pointing ahead with the thumbs up, seen
        // from above so that the fingers run across the view.
        let resting = {
            let head = Pose { rot: Quat::from_rotation_x(-1.1), ..HEAD };
            let hands = [-1.0f32, 1.0].map(|s| {
                let at = Vec3::new(0.12 * s, 1.3, -0.2 - 0.05 * s);
                let palm = Palm { corner: at, normal: Vec3::X, fingers: Vec3::NEG_Z, thumb: Vec3::Y };
                Hand { pose: Some(Pose { pos: at, rot: Quat::IDENTITY }), palm: Some(palm), fingers: Some(L), ..Hand::default() }
            });
            // Palms down as well, as over a table.
            let down = hands.map(|h| Hand { palm: h.palm.map(|p| Palm { normal: Vec3::Y, thumb: Vec3::X * p.corner.x.signum() * -1.0, ..p }), ..h });
            [(head, hands), (head, down)]
        };
        for (head, hands) in resting {
            let mut f = Framer::default();
            assert!((0..300).all(|_| f.update(head, head, &hands, true, DT).is_none()), "{hands:?}");
        }
        let half_turn = Quat::from_rotation_z(std::f32::consts::PI);
        for turn in [[half_turn, Quat::IDENTITY], [half_turn; 2]] {
            assert_eq!(run(&mut Framer::default(), &turn_palms(base, turn), 3.0), []);
        }
    }

    #[test]
    fn a_copied_picture_has_its_rows_from_the_bottom_up() {
        let d = dib((1, 2), &[1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(d.len(), 48);
        assert_eq!(d[..16], [40, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0]);
        assert_eq!(d[20], 8);
        assert_eq!(d[40..], [6, 5, 4, 0, 3, 2, 1, 0]);
    }

    #[test]
    fn a_sloppy_gesture_still_opens_it() {
        for half in [Vec2::new(0.15, 0.1), Vec2::new(0.25, 0.07), Vec2::new(0.07, 0.15)] {
            for (z, x) in [(0.35, 0.0), (-0.35, 0.0), (0.0, 0.5), (0.2, -0.5)] {
                for other in [1.0, -1.0] {
                    let q = |s: f32| Quat::from_rotation_z(z * s) * Quat::from_rotation_x(x * s);
                    let hands = turn_palms(pair(half), [q(1.0), q(other)]);
                    assert_eq!(run(&mut Framer::default(), &hands, 0.5), [Event::Opened], "{half} {z} {x} {other}");
                }
            }
        }
    }

    /// Fingers unchanged, only the hands lowered into an ordinary hold.
    #[test]
    fn turning_the_hands_away_closes_it_at_once() {
        let hands = pair(Vec2::new(0.15, 0.1));
        let mut f = Framer::default();
        run(&mut f, &hands, 1.0);
        let ahead = Palm { corner: Vec3::ZERO, normal: Vec3::X, fingers: Vec3::NEG_Z, thumb: Vec3::Y };
        let away = hands.map(|h| Hand { palm: h.palm.map(|p| Palm { corner: p.corner, ..ahead }), ..h });
        assert_eq!(run(&mut f, &away, 0.3), [Event::Closed]);
    }

    #[test]
    fn trigger_takes_the_frame_from_before_the_hand_shook() {
        let mut f = Framer::default();
        let hands = pair(Vec2::new(0.15, 0.1));
        run(&mut f, &hands, 1.0);
        let steady = f.frame().unwrap();
        // The finger comes down on the trigger, which moves the hand.
        let mut pulling = pair(Vec2::new(0.16, 0.12));
        run(&mut f, &pulling, 0.05);
        pulling[1].fingers = Some([0.0, 0.7, 1.0, 1.0, 1.0]);
        run(&mut f, &pulling, 0.05);
        pulling[1].shutter = true;
        let events = run(&mut f, &pulling, 0.3);
        let [Event::Snap(shot)] = events[..] else { panic!("{events:?}") };
        assert!((shot.size - steady.size).abs().max_element() < 0.002, "{shot:?} {steady:?}");
        assert!(!f.busy());
    }

    #[test]
    fn relaxing_the_hands_or_pressing_cancel_closes_it() {
        let hands = pair(Vec2::new(0.15, 0.1));
        let mut f = Framer::default();
        run(&mut f, &hands, 1.0);
        let open = hands.map(|h| Hand { fingers: Some([0.0; 5]), ..h });
        assert_eq!(run(&mut f, &open, 0.2), []);
        assert_eq!(run(&mut f, &open, 0.1), [Event::Closed]);
        run(&mut f, &hands, 2.0);
        assert!(f.frame().is_some());
        let mut cancel = hands;
        cancel[0].cancel = true;
        assert_eq!(run(&mut f, &cancel, 0.2), [Event::Closed]);
    }

    #[test]
    fn a_button_opens_it_for_controllers_without_finger_sensing() {
        let up = pair(Vec2::new(0.15, 0.1)).map(|h| Hand { fingers: None, ..h });
        let down = up.map(|h| Hand { pose: None, shutter: true, ..h });
        let mut f = Framer::default();
        f.arm();
        // The trigger that pressed the button is still down: not a picture.
        assert_eq!(run(&mut f, &down, 0.5), []);
        let held = up.map(|h| Hand { shutter: true, ..h });
        assert_eq!(run(&mut f, &held, 0.5), [Event::Opened]);
        assert_eq!(run(&mut f, &up, 0.5), []);
        assert!(matches!(run(&mut f, &held, 0.2)[..], [Event::Snap(_)]));
        f.arm();
        assert_eq!(run(&mut f, &[Hand::default(); 2], ARMED + 1.0), [Event::Closed]);
    }

    #[test]
    fn pictures_are_level_unless_the_head_is_really_tilted() {
        let hands = pair(Vec2::new(0.15, 0.1));
        let roll = |r: f32| {
            let head = Pose { rot: Quat::from_rotation_z(r), ..HEAD };
            let x = between(head, head, &hands).unwrap().pose.rot * Vec3::X;
            x.y.atan2(x.x)
        };
        assert!(roll(0.1).abs() < 1e-4);
        assert!((roll(0.8) - 0.6).abs() < 1e-3, "{}", roll(0.8));
        assert!((roll(-0.8) + 0.6).abs() < 1e-3);
    }

    /// Hands held low, both turned by `turn` from upright and facing back.
    fn turned(turn: Quat, one_palm_out: bool) -> [Hand; 2] {
        let mid = Vec3::new(0.05, 1.45, -0.4);
        [(-1.0, 1.0), (1.0, if one_palm_out { -1.0 } else { 1.0 })].map(|(s, face)| {
            let corner = mid + turn * Vec3::new(0.15 * s, 0.1 * s, 0.0);
            Hand { palm: Some(Palm { corner, normal: turn * Vec3::Z * face, fingers: turn * Vec3::Y * -s, thumb: turn * Vec3::X * -s }), ..hand(corner, L) }
        })
    }

    /// It once always faced the right eye: leaning back below eye height, and
    /// deaf to how the hands were turned.
    #[test]
    fn the_frame_faces_the_way_the_hands_are_turned() {
        let right_eye = HEAD.offset(Vec3::X * 0.032);
        for (yaw, pitch) in [(0.0, 0.0), (0.5, 0.0), (-0.5, 0.0), (0.0, -0.4), (0.3, 0.2), (-0.4, -0.5)] {
            for one_palm_out in [false, true] {
                let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
                let hands = turned(turn, one_palm_out);
                let f = between(HEAD, right_eye, &hands).unwrap();
                assert!((f.pose.rot * Vec3::Z).angle_between(turn * Vec3::Z) < 0.01, "yaw {yaw} pitch {pitch}: {f:?}");
                // The corners are at the hands, give or take the margin.
                assert!(f.at(Vec2::new(0.0, 1.0)).distance(hands[0].palm.unwrap().corner) < 0.025);
                assert!(f.at(Vec2::new(1.0, 0.0)).distance(hands[1].palm.unwrap().corner) < 0.025);
            }
        }
    }

    #[test]
    fn hands_seen_edge_on_do_not_flip_or_fold_the_frame() {
        let mut last: Option<Vec3> = None;
        for step in 0..=400 {
            // Every way round, a little at a time.
            let turn = Quat::from_rotation_y(step as f32 / 400.0 * std::f32::consts::TAU);
            let mut hands = turned(Quat::IDENTITY, false);
            hands.iter_mut().for_each(|h| h.palm.as_mut().unwrap().normal = turn * Vec3::Z);
            let f = between(HEAD, HEAD, &hands).unwrap();
            let z = f.pose.rot * Vec3::Z;
            assert!(z.angle_between(HEAD.pos - f.pose.pos) < MOST_TURN + 0.05);
            assert!(last.is_none_or(|l| l.angle_between(z) < 0.1), "jumped at {step}: {:?}", last.map(|l| l.angle_between(z)));
            last = Some(z);
        }
    }

    #[test]
    fn a_palm_is_flat_through_the_knuckles_and_moves_with_the_controller() {
        // A right hand pointing ahead with its palm to the left, thumb on top.
        let (wrist, index, little) = (Vec3::ZERO, Vec3::new(0.0, 0.03, -0.09), Vec3::new(0.0, -0.03, -0.08));
        let p = Palm::new(wrist, Vec3::new(0.0, 0.05, -0.05), index, little).unwrap();
        assert!(p.normal.dot(Vec3::X).abs() > 0.999);
        assert!(p.fingers.dot(Vec3::NEG_Z) > 0.99 && p.thumb.dot(Vec3::Y) > 0.99, "{p:?}");
        let at = Pose { pos: Vec3::Y, rot: Quat::from_rotation_y(FRAC_PI_2) };
        let q = p.seen_from(at);
        assert!(q.normal.dot(Vec3::Z).abs() > 0.999);
        assert!(q.corner.distance(Vec3::new(-0.07, 1.04, 0.0)) < 1e-4, "{q:?}");
        assert!(Palm::new(wrist, wrist, wrist, wrist).is_none());
    }

    /// An off-centre, turned eye like a real headset's. A spot in the room must
    /// come out at the same place whichever way it is worked out.
    #[test]
    fn the_window_matches_what_the_eye_sees() {
        let (l, r, down, up) = (-1.3f32, 1.0f32, -1.1f32, 1.2f32);
        let (n, f) = (0.1f32, 100.0f32);
        let projection = Mat4::from_cols_array_2d(&[
            [2.0 / (r - l), 0.0, 0.0, 0.0],
            [0.0, 2.0 / (up - down), 0.0, 0.0],
            [(r + l) / (r - l), (up + down) / (up - down), -f / (f - n), -1.0],
            [0.0, 0.0, -f * n / (f - n), 0.0],
        ]);
        let eye = Eye { pose: Pose { pos: Vec3::new(0.03, 1.7, 0.0), rot: Quat::from_rotation_y(-0.1) }, projection };
        let frame = Frame { pose: Pose { pos: Vec3::new(0.1, 1.6, -0.5), rot: Quat::from_euler(glam::EulerRot::YXZ, 0.3, -0.2, 0.1) }, size: Vec2::new(0.4, 0.3) };
        let w = window(frame, eye).unwrap();
        for uv in [Vec2::ZERO, Vec2::ONE, Vec2::new(0.3, 0.8)] {
            let p = eye.pose.inverse().offset(frame.at(uv)).pos;
            let (tx, ty) = (p.x / -p.z, p.y / -p.z);
            let want = Vec2::new((tx - l) / (r - l), (up - ty) / (up - down));
            let got = w * uv.extend(1.0);
            assert!((Vec2::new(got.x, got.y) / got.z).distance(want) < 1e-4);
        }
        let (pw, ph) = pixels(&w, (2000, 2000), frame.size);
        assert!((pw as f32 / ph as f32 - 4.0 / 3.0).abs() < 0.01 && (500..1200).contains(&pw), "{pw}x{ph}");
        let behind = Frame { pose: Pose { pos: Vec3::new(0.0, 1.7, 1.0), ..frame.pose }, ..frame };
        assert!(window(behind, eye).is_none());
    }
}
