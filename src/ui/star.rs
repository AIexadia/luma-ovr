//! A Luma as a star with its app's icon, and the light it turns into on the way.

use super::draw::{with, Canvas, Face, Rect, Rgba, INK, SOFT};
use super::Theme;
use crate::luma::{outline, Cloud, NOTCH};
use glam::Vec2;
use std::sync::Arc;
use tiny_skia::*;

/// A program's icon. Equal only if it is the very same picture.
#[derive(Clone, Debug)]
pub struct Icon(pub Arc<Pixmap>);

impl PartialEq for Icon {
    fn eq(&self, other: &Icon) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

const SIDE: u32 = 256;
const MID: (f32, f32) = (128.0, 134.0);
/// The star's own radius in the picture. The rest is glow.
const RADIUS: f32 = 100.0;
/// The star's width as a part of the picture's.
pub const WIDE: f32 = 2.0 * RADIUS / SIDE as f32;
/// How far the star's middle lies below the picture's, as a part of its width.
pub const LOW: f32 = (MID.1 - SIDE as f32 / 2.0) / SIDE as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// In its place, full of light.
    Home,
    /// Its window is out. What is left is an empty shell.
    Out,
    /// Its program is not running.
    Asleep,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Star {
    pub theme: Theme,
    pub icon: Option<Icon>,
    /// For the letter, while there is no icon.
    pub name: String,
    pub monitor: bool,
    pub look: Look,
    /// How far the ring has closed that opens the settings, in steps of 1/24.
    pub ring: u8,
}

/// The star's outline with round points.
fn shape(radius: f32) -> Option<Path> {
    let at = |t: f32| {
        let p = outline(t) * radius;
        (MID.0 + p.x, MID.1 - p.y)
    };
    let mut p = PathBuilder::new();
    let first = at(0.028);
    p.move_to(first.0, first.1);
    for i in 1..=10 {
        // Round where it points out, softer where it goes in.
        let (corner, round) = (i as f32 / 10.0, if i % 2 == 0 { 0.028 } else { 0.02 });
        let (to, over, on) = (at(corner - round), at(corner), at(corner + round));
        p.line_to(to.0, to.1);
        p.quad_to(over.0, over.1, on.0, on.1);
    }
    p.close();
    p.finish()
}

fn color([r, g, b, a]: Rgba) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn light(at: (f32, f32), radius: f32, list: &[(f32, Rgba)]) -> Paint<'static> {
    let stops = list.iter().map(|&(p, c)| GradientStop::new(p, color(c))).collect();
    let shader = RadialGradient::new(at.into(), at.into(), radius, stops, SpreadMode::Pad, Transform::identity());
    Paint { shader: shader.unwrap_or(Shader::SolidColor(Color::TRANSPARENT)), anti_alias: true, ..Paint::default() }
}

/// An icon in a square, whatever its size, as smooth as it gets.
pub fn icon(c: &mut Canvas, icon: &Icon, r: Rect) {
    let side = r.w.round().max(1.0) as u32;
    if icon.0.width() > side * 2 {
        c.photo_plain(r, &super::shrunk(&icon.0, side));
    } else {
        c.photo_plain(r, &icon.0);
    }
}

/// What stands for a program without an icon.
pub fn letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or("?".into())
}

impl Star {
    pub fn draw(&self) -> Pixmap {
        let t = &self.theme;
        let still = Transform::identity();
        let mut map = Pixmap::new(SIDE, SIDE).expect("the size is not zero");
        let Some(star) = shape(RADIUS) else { return map };
        let accent = if self.look == Look::Asleep { [0x8c, 0x90, 0x98] } else { t.accent };
        let (hot, bright, deep) = (t.shade(0.26, 0.25, 0.8), t.shade(0.1, 0.75, 0.3), t.shade(-0.16, 1.0, -0.1));
        let all = tiny_skia::Rect::from_xywh(0.0, 0.0, SIDE as f32, SIDE as f32).expect("the size is not zero");
        let glow = match self.look {
            Look::Home => 120,
            Look::Out => 60,
            Look::Asleep => 0,
        };
        let around = light(MID, 121.0, &[(0.0, with(accent, glow)), (0.55, with(accent, glow)), (0.8, with(accent, glow / 4)), (1.0, with(accent, 0))]);
        map.fill_rect(all, &around, still, None);
        let mut c = Canvas::over(map, t);
        let [top, _, bottom] = c.look.glass;
        let body = match self.look {
            Look::Home => light((MID.0, MID.1 - 14.0), 112.0, &[(0.0, with(hot, 255)), (0.42, with(bright, 255)), (0.72, with(accent, 255)), (1.0, with(deep, 255))]),
            _ => light(MID, 105.0, &[(0.0, with(top, 245)), (1.0, with(bottom, 235))]),
        };
        c.path(&star, &body);
        // Light from above on its upper points.
        if let (Look::Home, Some(inner)) = (self.look, shape(RADIUS * 0.9)) {
            let shine = LinearGradient::new(
                (0.0, MID.1 - RADIUS).into(),
                (0.0, MID.1 + 6.0).into(),
                vec![GradientStop::new(0.0, color([255, 255, 255, 120])), GradientStop::new(1.0, color([255, 255, 255, 0]))],
                SpreadMode::Pad,
                still,
            );
            if let Some(shader) = shine {
                c.path(&inner, &Paint { shader, anti_alias: true, ..Paint::default() });
            }
        }
        let rim = match self.look {
            Look::Home => [255, 255, 255, 230],
            Look::Out => with(accent, 255),
            Look::Asleep => with(accent, 170),
        };
        c.outline(&star, if self.look == Look::Out { 4.5 } else { 3.0 }, rim);

        // A dark plate, so that icons of any color can be told apart.
        let plate = RADIUS * NOTCH * 0.82;
        if self.look == Look::Home {
            c.circle(MID.0, MID.1, plate + 2.5, [255, 255, 255, 120]);
        }
        c.circle(MID.0, MID.1, plate, with(bottom, 255));
        let half = plate * 0.68;
        let r = Rect::new(MID.0 - half, MID.1 - half, 2.0 * half, 2.0 * half);
        match &self.icon {
            _ if self.monitor => c.icon(super::draw::icon::MONITOR, MID, half * 1.8, with(if self.look == Look::Asleep { accent } else { bright }, 255)),
            Some(i) => icon(&mut c, i, r),
            None => c.text_centered(Face::Title(600.0), half * 1.5, MID, INK, &letter(&self.name)),
        }
        if self.look == Look::Asleep {
            c.circle(MID.0, MID.1, plate, with(bottom, 130));
        }
        if self.ring > 0 {
            let part = self.ring.min(24) as f32 / 24.0;
            c.arc(MID, plate + 1.0, 8.0, 1.0, [0, 0, 0, 120]);
            c.arc(MID, plate + 1.0, 6.5, part, [255, 255, 255, 255]);
        }
        c.finish()
    }
}

/// The flash when a window bursts: a star of light with long rays.
pub fn flare(theme: &Theme) -> Pixmap {
    let (hot, accent) = (theme.shade(0.26, 0.2, 0.8), theme.accent);
    let side = 384;
    let mut map = Pixmap::new(side, side).expect("the size is not zero");
    let half = side as f32 / 2.0;
    for (i, px) in map.pixels_mut().iter_mut().enumerate() {
        let p = Vec2::new((i as u32 % side) as f32 + 0.5 - half, (i as u32 / side) as f32 + 0.5 - half) / half;
        let r = p.length();
        if r >= 1.0 {
            continue;
        }
        let rays = |p: Vec2, long: f32| (1.0 - p.x.abs() / long).max(0.0).powi(2) / (1.0 + (p.y * 46.0 / (1.05 - r)).powi(2));
        let turned = Vec2::from_angle(std::f32::consts::FRAC_PI_4).rotate(p);
        let star = rays(p, 1.0) + rays(p.perp(), 1.0) + 0.7 * (rays(turned, 0.62) + rays(turned.perp(), 0.62));
        let core = 0.05 / (r * r + 0.045);
        let ring = 0.35 * (-((r - 0.6) / 0.045).powi(2)).exp();
        let a = ((star + core * (1.0 - r) + ring) * (1.0 - r.powi(6))).clamp(0.0, 1.0);
        *px = tint(hot, accent, a * a, a);
    }
    map
}

fn tint(hot: [u8; 3], cool: [u8; 3], heat: f32, a: f32) -> PremultipliedColorU8 {
    let c: [u8; 3] = std::array::from_fn(|i| ((cool[i] as f32 + (hot[i] as f32 - cool[i] as f32) * heat) * a) as u8);
    let a = (a * 255.0).ceil() as u8;
    PremultipliedColorU8::from_rgba(c[0].min(a), c[1].min(a), c[2].min(a), a).expect("no color is above its alpha")
}

/// The picture of flying sparks. Drawn anew each frame of a flight, so it is
/// not larger than it must be: they are only soft dots.
pub const CLOUD: (u32, u32) = (448, 448);

pub fn cloud(cloud: &Cloud, theme: &Theme) -> Pixmap {
    let mut map = Pixmap::new(CLOUD.0, CLOUD.1).expect("the size is not zero");
    let (hot, accent) = (theme.shade(0.26, 0.25, 0.8), theme.accent);
    let all = Vec2::new(CLOUD.0 as f32, CLOUD.1 as f32);
    let px = map.pixels_mut();
    for &(at, reach, bright, star) in &cloud.sparks {
        let (at, reach) = (at * all, (reach * all).max(Vec2::splat(1.6)));
        let (low, high) = ((at - reach).max(Vec2::ZERO), (at + reach + 1.0).min(all));
        for y in low.y as u32..high.y as u32 {
            for x in low.x as u32..high.x as u32 {
                let d = ((Vec2::new(x as f32, y as f32) + 0.5 - at) / reach).abs();
                let r = d.length();
                if r >= 1.0 {
                    continue;
                }
                let round = (1.0 - r) * (1.0 - r);
                let core = (1.5 - r * 4.0).clamp(0.0, 1.0);
                let rays = if star { (1.0 - r) * 0.9 / (1.0 + 14.0 * d.min_element() * 9.0) } else { 0.0 };
                let a = ((round * 0.7 + core + rays) * bright).min(1.0);
                let new = tint(hot, accent, core.max(rays), a);
                let p = &mut px[(y * CLOUD.0 + x) as usize];
                // Lights add up where they meet.
                let add = |a: u8, b: u8| a.saturating_add(b);
                *p = PremultipliedColorU8::from_rgba(add(p.red(), new.red()), add(p.green(), new.green()), add(p.blue(), new.blue()), add(p.alpha(), new.alpha()))
                    .expect("the sums keep their order");
            }
        }
    }
    map
}

/// The name beside a star that is pointed at.
pub const TIP: (u32, u32) = (640, 128);

/// How much of that picture the name and the hint fill.
pub fn tip_wide(name: &str, hint: &str) -> f32 {
    let name = Canvas::fit(Face::Body(600.0), 30.0, 520.0, name);
    Canvas::text_width(Face::Body(600.0), 30.0, &name).max(Canvas::text_width(Face::Body(400.0), 24.0, hint)) + 64.0
}

pub fn tip(name: &str, hint: &str, theme: &Theme) -> Pixmap {
    let name = Canvas::fit(Face::Body(600.0), 30.0, 520.0, name);
    let wide = tip_wide(&name, hint);
    let mut c = Canvas::new(TIP.0, TIP.1, theme);
    let plate = Rect::new((TIP.0 as f32 - wide) / 2.0, 14.0, wide, 94.0);
    c.shadow(plate, 34.0, 20.0, 5.0, 110);
    c.glass(plate, 34.0);
    c.text_centered(Face::Body(600.0), 30.0, (320.0, 46.0), INK, &name);
    c.text_centered(Face::Body(400.0), 24.0, (320.0, 80.0), SOFT, hint);
    c.finish()
}
