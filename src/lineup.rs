//! Finds where a VR game's desktop window lies in the headset's view.
//!
//! SteamVR's own picture of an eye has every overlay in it, the game's window
//! has none. Games show the middle of one eye's picture there, more or less of
//! it. Which eye and how much is found by comparing the two pictures. Some
//! games show something else, such as a camera of their own. Then nothing fits.

use crate::photo::Eye;
use glam::{Mat3, Vec2, Vec3};

/// How wide the two small pictures are that get compared.
pub const WINDOW: usize = 96;
pub const EYE: usize = 160;
/// Points in a patch, each way. Patches are compared one by one, as anything
/// may hang in the headset's view that the window does not show.
const PATCH: usize = 8;
/// Patches with less contrast than this say nothing.
const DETAIL: f32 = 0.008;
/// How much of the eye's width a window may show.
const SHARES: (f32, f32) = (0.3, 1.15);
/// The two pictures are never from quite the same moment, and the head moves.
/// This far they may be apart, in points of the eye's picture.
const APART: i32 = 8;
/// Patches alike this much fit, and this share of them has to.
const ALIKE: f32 = 0.7;
const ENOUGH: f32 = 0.5;
const FEWEST: usize = 8;

/// A small picture in shades of grey.
pub struct Grey {
    size: (usize, usize),
    px: Vec<f32>,
}

impl Grey {
    /// From RGBA of `size` pixels, `wide` points wide. `part` is what to use of
    /// it: left, top, right and bottom from 0 to 1.
    pub fn new(data: &[u8], size: (u32, u32), part: [f32; 4], wide: usize) -> Grey {
        let (w, h) = (size.0 as usize, size.1 as usize);
        let edge = |t: f32, most: usize| ((t.clamp(0.0, 1.0) * most as f32).round() as usize).min(most);
        let (l, t, r, b) = (edge(part[0], w), edge(part[1], h), edge(part[2], w), edge(part[3], h));
        let (cw, ch) = (r.saturating_sub(l).max(1), b.saturating_sub(t).max(1));
        let tall = ((wide * ch) as f32 / cw as f32).round().max(1.0) as usize;
        let mut px = Vec::with_capacity(wide * tall);
        for y in 0..tall {
            for x in 0..wide {
                let span = |i: usize, n: usize, c: usize, from: usize, most: usize| {
                    let a = from + i * c / n;
                    a.min(most - 1)..(from + ((i + 1) * c).div_ceil(n)).clamp(a + 1, most.max(a + 1))
                };
                let (mut sum, mut n) = (0u32, 0u32);
                for sy in span(y, tall, ch, t, h) {
                    for sx in span(x, wide, cw, l, w) {
                        if let Some(p) = data.get((sy * w + sx) * 4..(sy * w + sx) * 4 + 3) {
                            sum += p[0] as u32 + 2 * p[1] as u32 + p[2] as u32;
                            n += 1;
                        }
                    }
                }
                px.push(sum as f32 / (n.max(1) * 4 * 255) as f32);
            }
        }
        Grey { size: (wide, tall), px }
    }

    /// Height by width.
    fn shape(&self) -> f32 {
        self.size.1 as f32 / self.size.0 as f32
    }
}

/// What a window shows: the middle of an eye's picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub left: bool,
    /// How much of the picture's width.
    pub share: f32,
}

impl Fit {
    /// Takes a point of the eye's picture to one of the window. `eye` and
    /// `window` are their heights by their widths.
    pub fn in_window(&self, eye: f32, window: f32) -> Mat3 {
        let (x, y) = (1.0 / self.share, eye / (self.share * window));
        Mat3::from_cols(Vec3::new(x, 0.0, 0.0), Vec3::new(0.0, y, 0.0), Vec3::new(0.5 - x / 2.0, 0.5 - y / 2.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Fits(Fit),
    /// The window shows something else.
    Differs,
    /// Too dark, too plain or too much in front to tell.
    Unsure,
}

/// The two pictures, and how the eyes look at them. The headset's one is the
/// left eye's. `hidden` says which of its points not to trust.
pub struct Pair<'a> {
    pub window: &'a Grey,
    pub view: &'a Grey,
    /// Left and right.
    pub eyes: [Eye; 2],
    pub hidden: &'a dyn Fn(Vec2) -> bool,
}

/// A point of the left eye's picture that sees the same far away as one of
/// another eye's picture.
fn across(eyes: &[Eye; 2], left: bool, uv: Vec2) -> Vec2 {
    if left {
        return uv;
    }
    let p = eyes[1].projection;
    let clip = Vec2::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    // Undoes the projection for a point one metre ahead.
    let ray = Vec3::new((clip.x + p.z_axis.x) / p.x_axis.x, (clip.y + p.z_axis.y) / p.y_axis.y, -1.0);
    let ray = eyes[0].pose.rot.inverse() * (eyes[1].pose.rot * ray);
    let c = eyes[0].projection * ray.extend(1.0);
    Vec2::new(c.x / c.w + 1.0, 1.0 - c.y / c.w) / 2.0
}

impl Pair<'_> {
    /// How well a fit holds: the share of patches that are alike, a mark to
    /// choose by that also counts how alike they are, and how many could be compared.
    fn compare(&self, points: &[Vec<(f32, Vec2)>], shift: Vec2) -> (f32, f32, usize) {
        let (vw, vh) = self.view.size;
        let (mut good, mut sum, mut n) = (0, 0.0, 0);
        for patch in points {
            let (mut a, mut b, mut aa, mut bb, mut ab, mut k) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0f32);
            for (p, at) in patch {
                let at = *at + shift;
                if at.x < 0.0 || at.y < 0.0 || at.x >= vw as f32 || at.y >= vh as f32 {
                    continue;
                }
                let q = self.view.px[at.y as usize * vw + at.x as usize];
                (a, b, aa, bb, ab, k) = (a + p, b + q, aa + p * p, bb + q * q, ab + p * q, k + 1.0);
            }
            if k < (PATCH * PATCH) as f32 * 0.6 {
                continue;
            }
            let (va, vb) = ((aa - a * a / k) / k, (bb - b * b / k) / k);
            if va < DETAIL * DETAIL {
                continue;
            }
            // Plain where the window is not: something is in front.
            let alike = if vb < DETAIL * DETAIL / 4.0 { 0.0 } else { (ab - a * b / k) / k / (va * vb).sqrt() };
            n += 1;
            sum += alike.max(0.0);
            good += (alike > ALIKE) as usize;
        }
        let good = good as f32 / n.max(1) as f32;
        (good, good + 0.3 * sum / n.max(1) as f32, n)
    }

    /// The window's patches, and where a fit puts their points in the view.
    fn points(&self, fit: Fit) -> Vec<Vec<(f32, Vec2)>> {
        let (w, h) = self.window.size;
        let scale = Vec2::new(self.view.size.0 as f32, self.view.size.1 as f32);
        let back = fit.in_window(self.view.shape(), self.window.shape()).inverse();
        let mut out = Vec::new();
        for py in 0..h / PATCH {
            for px in 0..w / PATCH {
                let mut patch = Vec::with_capacity(PATCH * PATCH);
                for i in 0..PATCH * PATCH {
                    let (x, y) = (px * PATCH + i % PATCH, py * PATCH + i / PATCH);
                    let uv = back.transform_point2(Vec2::new((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32));
                    let at = across(&self.eyes, fit.left, uv);
                    if !(self.hidden)(at) {
                        patch.push((self.window.px[y * w + x], at * scale));
                    }
                }
                out.push(patch);
            }
        }
        out
    }

    /// The best a fit gets when the pictures may be a moment apart.
    fn best(&self, fit: Fit, step: i32) -> (f32, f32, usize) {
        let points = self.points(fit);
        let mut best = (0.0, 0.0, 0);
        for y in -APART / step..=APART / step {
            for x in -APART / step..=APART / step {
                let now = self.compare(&points, Vec2::new((x * step) as f32, (y * step) as f32));
                // Only few patches may be left at a wide shift.
                if now.1 * (now.2.min(FEWEST * 2) as f32) > best.1 * (best.2.min(FEWEST * 2) as f32) {
                    best = now;
                }
            }
        }
        best
    }

    /// Finds the fit, or checks the one that is `known`.
    pub fn find(&self, known: Option<Fit>) -> Verdict {
        let verdict = |fit: Fit, (good, _, n): (f32, f32, usize)| match () {
            _ if n < FEWEST => Verdict::Unsure,
            _ if good >= ENOUGH => Verdict::Fits(fit),
            _ => Verdict::Differs,
        };
        if let Some(fit) = known {
            return verdict(fit, self.best(fit, 1));
        }
        let mut found: Vec<(Fit, f32)> = Vec::new();
        for left in [true, false] {
            let mut share = SHARES.0;
            while share < SHARES.1 {
                let fit = Fit { left, share };
                found.push((fit, self.best(fit, 2).1));
                share *= 1.03;
            }
        }
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut top = (Fit { left: true, share: 1.0 }, (0.0, 0.0, 0));
        for (fit, _) in found.into_iter().take(4) {
            for i in -4..=4 {
                let fit = Fit { share: fit.share * (1.0 + i as f32 * 0.005), ..fit };
                let now = self.best(fit, 1);
                if now.1 > top.1 .1 {
                    top = (fit, now);
                }
            }
        }
        verdict(top.0, top.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Pose;
    use glam::{Mat4, Quat};

    /// Seen further out than in, and turned out a little, as in real headsets.
    fn eyes() -> [Eye; 2] {
        [-1.0f32, 1.0].map(|side| Eye {
            pose: Pose { pos: Vec3::new(0.032 * side, 0.0, 0.0), rot: Quat::from_rotation_y(-0.08 * side) },
            projection: Mat4::from_cols_array_2d(&[[0.86, 0.0, 0.0, 0.0], [0.0, 0.87, 0.0, 0.0], [0.2 * side, -0.16, -1.0, -1.0], [0.0, 0.0, -0.05, 0.0]]),
        })
    }

    /// A made-up place: blocks of random brightness, on every side.
    fn scenery(dir: Vec3) -> u8 {
        let d = dir.normalize();
        let cell = |v: f32, n: f32| (v * n).floor() as i32 as u32;
        let shade = |n: f32, seed: u32| {
            let mut h = cell(d.x, n).wrapping_mul(0x9E37_79B1) ^ cell(d.y, n).wrapping_mul(0x85EB_CA77) ^ cell(d.z, n).wrapping_mul(0xC2B2_AE3D) ^ seed;
            h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
            (h ^ (h >> 13)) % 90
        };
        (shade(4.0, 1) + shade(9.0, 2)) as u8
    }

    /// The part of an eye's picture that a window shows, for a turned head.
    fn draw(eye: Eye, head: Quat, share: f32, size: (u32, u32)) -> Vec<u8> {
        let back = Fit { left: true, share }.in_window(1.0, size.1 as f32 / size.0 as f32).inverse();
        let undo = eye.projection.inverse();
        let mut out = Vec::new();
        for i in 0..size.0 * size.1 {
            let uv = back.transform_point2(Vec2::new((i % size.0) as f32 + 0.5, (i / size.0) as f32 + 0.5) / Vec2::new(size.0 as f32, size.1 as f32));
            let dir = undo.project_point3(Vec3::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.5));
            let g = scenery(head * (eye.pose.rot * dir));
            out.extend([g, g, g, 255]);
        }
        out
    }

    const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    fn view(head: Quat, cover: impl Fn(Vec2) -> bool) -> Grey {
        let mut px = draw(eyes()[0], head, 1.0, (320, 320));
        for (i, p) in px.chunks_mut(4).enumerate() {
            if cover(Vec2::new((i % 320) as f32, (i / 320) as f32) / 320.0) {
                p.copy_from_slice(&[200, 200, 200, 255]);
            }
        }
        Grey::new(&px, (320, 320), ALL, EYE)
    }

    fn shows(left: bool, share: f32, size: (u32, u32)) -> Grey {
        Grey::new(&draw(eyes()[!left as usize], Quat::IDENTITY, share, size), size, ALL, WINDOW)
    }

    #[test]
    fn it_finds_which_eye_a_window_shows_and_how_much_of_it() {
        let turned = Quat::from_rotation_y(0.03) * Quat::from_rotation_x(0.02);
        for (left, share, size, head) in [(true, 0.7, (384, 152), turned), (false, 0.55, (320, 180), Quat::IDENTITY), (true, 1.0, (320, 180), turned)] {
            let (window, view) = (shows(left, share, size), view(head, |_| false));
            let pair = Pair { window: &window, view: &view, eyes: eyes(), hidden: &|_| false };
            let Verdict::Fits(fit) = pair.find(None) else { panic!("{left} {share}") };
            assert!(fit.left == left && (fit.share / share - 1.0).abs() < 0.03, "{fit:?} for {left} {share}");
            assert_eq!(pair.find(Some(fit)), Verdict::Fits(fit));
        }
    }

    #[test]
    fn what_hangs_in_front_does_not_put_it_off() {
        // The zoom straight ahead, and a screen beside it that nobody mentions.
        let zoom = |p: Vec2| (p - Vec2::new(0.6, 0.42)).abs().cmplt(Vec2::new(0.16, 0.12)).all();
        let view = view(Quat::IDENTITY, |p| zoom(p) || p.x < 0.3);
        let window = shows(true, 0.8, (320, 180));
        let fit = Fit { left: true, share: 0.8 };
        assert_eq!(Pair { window: &window, view: &view, eyes: eyes(), hidden: &zoom }.find(Some(fit)), Verdict::Fits(fit));
        assert_eq!(Pair { window: &window, view: &view, eyes: eyes(), hidden: &|_| true }.find(Some(fit)), Verdict::Unsure);
    }

    #[test]
    fn a_window_that_shows_something_else_does_not_fit() {
        let away = view(Quat::from_rotation_y(1.0), |_| false);
        let window = shows(true, 0.7, (320, 180));
        let pair = Pair { window: &window, view: &away, eyes: eyes(), hidden: &|_| false };
        assert_eq!(pair.find(None), Verdict::Differs);
        assert_eq!(pair.find(Some(Fit { left: true, share: 0.7 })), Verdict::Differs);
        let dark = Grey::new(&[0, 0, 0, 255].repeat(320 * 180), (320, 180), ALL, WINDOW);
        assert_eq!(Pair { window: &dark, ..pair }.find(None), Verdict::Unsure);
    }

    #[test]
    fn a_title_bar_is_left_out_and_points_land_where_they_should() {
        // Two rows of title bar above four of picture.
        let px: Vec<u8> = (0..6u8).flat_map(|y| [if y < 2 { 255 } else { y * 10 }; 4].repeat(4)).collect();
        let g = Grey::new(&px, (4, 6), [0.0, 1.0 / 3.0, 1.0, 1.0], 4);
        assert_eq!(g.size, (4, 4));
        assert!((g.px[0] - 20.0 / 255.0).abs() < 1e-4 && (g.px[15] - 50.0 / 255.0).abs() < 1e-4);
        // The same share of a square view, for a window twice as wide as tall.
        let to = Fit { left: true, share: 0.5 }.in_window(1.0, 0.5);
        for (eye, window) in [((0.5, 0.5), (0.5, 0.5)), ((0.25, 0.375), (0.0, 0.0)), ((0.75, 0.625), (1.0, 1.0))] {
            assert!(to.transform_point2(eye.into()).distance(window.into()) < 1e-5);
        }
    }
}
