//! The app's icon: a bent screen that glows, over its drag bar, on dark glass.

use super::draw::{with, Canvas, Rect, Rgba};
use super::theme::{Rgb, Theme};
use tiny_skia::*;

const SIDE: u32 = 256;
/// The glass, and the roundness of its corners.
const TILE: Rect = Rect::new(8.0, 8.0, 240.0, 240.0);
const ROUND: f32 = 58.0;

fn stops(list: &[(f32, Rgba)]) -> Vec<GradientStop> {
    list.iter().map(|&(at, [r, g, b, a])| GradientStop::new(at, Color::from_rgba8(r, g, b, a))).collect()
}

fn line(from: (f32, f32), to: (f32, f32), list: &[(f32, Rgba)]) -> Paint<'static> {
    let shader = LinearGradient::new(from.into(), to.into(), stops(list), SpreadMode::Pad, Transform::identity());
    Paint { shader: shader.expect("the ends are apart"), ..Paint::default() }
}

/// Light around a point, squeezed to `flat` of its height.
fn light(at: (f32, f32), radius: f32, flat: f32, list: &[(f32, Rgba)]) -> Paint<'static> {
    let squeeze = Transform::from_row(1.0, 0.0, 0.0, flat, 0.0, at.1 * (1.0 - flat));
    let shader = RadialGradient::new(at.into(), at.into(), radius, stops(list), SpreadMode::Pad, squeeze);
    Paint { shader: shader.expect("the radius is not zero"), ..Paint::default() }
}

/// The screen: tall at its sides, which come toward the viewer, with round corners.
fn screen() -> Path {
    const MID: (f32, f32) = (128.0, 119.5);
    const HALF: f32 = 82.5;
    const TALL: f32 = 50.0;
    const BEND: f32 = 18.5;
    const CORNER: f32 = 9.5;
    let slope = CORNER * 2.0 * BEND / HALF * 0.93;
    let (l, r, t, b) = (MID.0 - HALF, MID.0 + HALF, MID.1 - TALL, MID.1 + TALL);
    let mut p = PathBuilder::new();
    p.move_to(l, t + CORNER);
    p.quad_to(l, t, l + CORNER, t + slope);
    p.quad_to(MID.0, t + 2.0 * BEND, r - CORNER, t + slope);
    p.quad_to(r, t, r, t + CORNER);
    p.line_to(r, b - CORNER);
    p.quad_to(r, b, r - CORNER, b - slope);
    p.quad_to(MID.0, b - 2.0 * BEND, l + CORNER, b - slope);
    p.quad_to(l, b, l, b - CORNER);
    p.close();
    p.finish().expect("the screen has a size")
}

fn pill(r: Rect) -> Path {
    let round = r.h / 2.0;
    let mut p = PathBuilder::new();
    p.push_circle(r.x + round, r.y + round, round);
    p.push_circle(r.x + r.w - round, r.y + round, round);
    if let Some(middle) = tiny_skia::Rect::from_xywh(r.x + round, r.y, r.w - r.h, r.h) {
        p.push_rect(middle);
    }
    p.finish().expect("the bar has a size")
}

/// A shape's glow: the shape in one color, blurred by averaging each pixel with
/// its neighbours, three times in both directions.
fn glow(shape: &Path, c: Rgb, reach: usize) -> Pixmap {
    let mut map = Pixmap::new(SIDE, SIDE).expect("the size is not zero");
    map.fill_path(shape, &line((0.0, 0.0), (0.0, 1.0), &[(0.0, with(c, 255)), (1.0, with(c, 255))]), FillRule::Winding, Transform::identity(), None);
    let side = SIDE as usize;
    let mut now: Vec<f32> = map.data().iter().map(|&v| v as f32).collect();
    let mut next = now.clone();
    for pass in 0..6 {
        let (step, across) = if pass % 2 == 0 { (4, side * 4) } else { (side * 4, 4) };
        for row in 0..side {
            for channel in 0..4 {
                let at = |i: usize| row * across + i * step + channel;
                let mut sum: f32 = (0..reach).map(|i| now[at(i)]).sum();
                for i in 0..side {
                    sum += if i + reach < side { now[at(i + reach)] } else { 0.0 };
                    sum -= if i > reach { now[at(i - reach - 1)] } else { 0.0 };
                    next[at(i)] = sum / (2 * reach + 1) as f32;
                }
            }
        }
        std::mem::swap(&mut now, &mut next);
    }
    for (px, v) in map.pixels_mut().iter_mut().zip(now.chunks_exact(4)) {
        let a = v[3].round().clamp(0.0, 255.0) as u8;
        let [r, g, b] = [v[0], v[1], v[2]].map(|v| (v.round().max(0.0) as u8).min(a));
        *px = PremultipliedColorU8::from_rgba(r, g, b, a).expect("no color is above its alpha");
    }
    map
}

pub fn app_icon(theme: &Theme) -> Pixmap {
    let mut c = Canvas::new(SIDE, SIDE, theme);
    c.glass(TILE, ROUND);
    let mut map = c.finish();
    // Light stays on the glass.
    let mut glass = Mask::new(SIDE, SIDE).expect("the size is not zero");
    for (to, from) in glass.data_mut().iter_mut().zip(map.pixels()) {
        *to = from.alpha();
    }
    // Every color is the accent, lighter or darker and a little warmer or colder.
    let hue = |light, strength, warmer| theme.shade(light, strength, warmer);
    let (accent, bright, deep) = (theme.accent, hue(0.09, 0.7, 0.28), hue(-0.09, 1.05, -0.15));
    let (warm, hot, white) = (hue(0.19, 0.55, 0.75), hue(0.28, 0.2, 0.9), [255; 3]);
    let still = Transform::identity();
    let (screen, bar) = (screen(), Rect::new(95.0, 187.5, 66.0, 13.0));

    let around = light((128.0, 123.0), 122.0, 1.0, &[(0.0, with(accent, 128)), (0.5, with(accent, 36)), (1.0, with(accent, 0))]);
    let all = tiny_skia::Rect::from_xywh(0.0, 0.0, SIDE as f32, SIDE as f32).expect("the size is not zero");
    map.fill_rect(all, &around, still, Some(&glass));
    let bar_shape = pill(bar);
    for (shape, c, reach, opacity) in [(&screen, accent, 12, 0.85), (&screen, bright, 4, 0.6), (&bar_shape, accent, 4, 0.8)] {
        let how = PixmapPaint { opacity, ..PixmapPaint::default() };
        map.draw_pixmap(0, 0, glow(shape, c, reach).as_ref(), &how, still, Some(&glass));
    }

    let mut inside = Mask::new(SIDE, SIDE).expect("the size is not zero");
    inside.fill_path(&screen, FillRule::Winding, true, still);
    let (top, bottom) = ((0.0, 69.5), (0.0, 169.5));
    let sides = [(0.0, with(warm, 56)), (0.15, with(warm, 0)), (0.85, with(warm, 0)), (1.0, with(warm, 56))];
    let sunrise = [(0.0, with(hot, 255)), (0.25, with(warm, 230)), (0.65, with(bright, 90)), (1.0, with(bright, 0))];
    for ink in [
        line(top, bottom, &[(0.0, with(bright, 255)), (0.45, with(accent, 255)), (1.0, with(deep, 255))]),
        line((45.5, 0.0), (210.5, 0.0), &sides),
        light((128.0, 145.0), 77.0, 0.62, &sunrise),
    ] {
        map.fill_rect(all, &ink, still, Some(&inside));
    }
    let mut shine = PathBuilder::new();
    shine.move_to(40.0, 60.0);
    shine.line_to(216.0, 60.0);
    shine.line_to(216.0, 102.0);
    shine.quad_to(128.0, 132.0, 40.0, 102.0);
    shine.close();
    if let Some(shine) = shine.finish() {
        let ink = line((0.0, 62.0), (0.0, 118.0), &[(0.0, with(white, 87)), (1.0, with(white, 10))]);
        map.fill_path(&shine, &ink, FillRule::Winding, still, Some(&inside));
    }
    let rim = line(top, bottom, &[(0.0, with(white, 255)), (1.0, with(hue(0.19, 0.3, 0.0), 255))]);
    let stroke = Stroke { width: 3.2, line_join: LineJoin::Round, ..Stroke::default() };
    map.stroke_path(&screen, &rim, &stroke, still, None);

    let ink = line((0.0, bar.y), (0.0, bar.y + bar.h), &[(0.0, with(bright, 255)), (0.4, with(accent, 255)), (1.0, with(deep, 255))]);
    map.fill_path(&bar_shape, &ink, FillRule::Winding, still, None);
    let edge = line((0.0, 0.0), (0.0, 1.0), &[(0.0, with(white, 140)), (1.0, with(white, 140))]);
    map.fill_path(&pill(Rect::new(bar.x + 6.0, bar.y + 1.2, bar.w - 12.0, 1.2)), &edge, FillRule::Winding, still, None);
    map
}

/// The icon in a smaller size. Halving first keeps every pixel's share.
pub fn shrunk(icon: &Pixmap, side: u32) -> Pixmap {
    let mut from = icon.clone();
    loop {
        let to = if from.width() >= side * 2 { from.width() / 2 } else { side };
        let mut map = Pixmap::new(to, to).expect("the size is not zero");
        let k = to as f32 / from.width() as f32;
        let how = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        map.draw_pixmap(0, 0, from.as_ref(), &how, Transform::from_scale(k, k), None);
        if to == side {
            return map;
        }
        from = map;
    }
}
