//! The dashboard tab's page of colors: ready themes, and sliders to mix one.
//! The page wears the theme being mixed, so it shows what everything will be.

use super::draw::*;
use super::theme::{Mix, Mixer, Palette, Theme, READY};
use super::{Action, Touch, View};

const LEFT: f32 = 90.0;
const HALF: f32 = 620.0;
const RIGHT: f32 = 790.0;
/// Knob radius; its centre stays this far inside the track.
const R: f32 = 22.0;
/// Where each slider's name is; its track is below.
const SLIDERS: [(Mix, &str, f32); 6] = [
    (Mix::Hue, "Color", 288.0),
    (Mix::Strength, "Strength", 380.0),
    (Mix::Light, "Brightness", 472.0),
    (Mix::GlassHue, "Color", 622.0),
    (Mix::GlassTint, "Tint", 714.0),
    (Mix::GlassLight, "Brightness", 806.0),
];
const BACK: Rect = Rect::new(1250.0, 74.0, 160.0, 88.0);
const SAMPLE: Rect = Rect::new(LEFT, 748.0, HALF, 116.0);

fn tile(i: usize) -> Rect {
    Rect::new(LEFT + (i % 3) as f32 * 210.0, 266.0 + (i / 3) as f32 * 144.0, 200.0, 128.0)
}

/// The slider position for a point on the page, 0 to 1.
pub fn slide(x: f32) -> f32 {
    ((x - RIGHT - R) / (HALF - 2.0 * R)).clamp(0.0, 1.0)
}

pub fn targets(view: &View) -> Vec<(Action, Rect)> {
    let mut t = vec![(Action::ToggleTheme, BACK)];
    t.extend((0..READY.len()).map(|i| (Action::ReadyTheme(i), tile(i))));
    if view.own_theme.is_some() {
        t.push((Action::OwnTheme, tile(READY.len())));
    }
    t.extend(SLIDERS.map(|(m, _, y)| (Action::Mix(m), Rect::new(RIGHT - 20.0, y + 14.0, HALF + 40.0, 58.0))));
    t
}

/// A theme's glass with its accent on it.
fn swatch(c: &mut Canvas, r: Rect, theme: &Theme, name: &str, chosen: bool, hover: bool) {
    let page = std::mem::replace(&mut c.look, Palette::of(theme));
    if chosen {
        c.flat(r.inset(-7.0), 37.0, INK);
    }
    c.glass(r, 30.0);
    // The glass lets a little of the ring through.
    c.glass(r, 30.0);
    if hover {
        c.flat(r, 30.0, [255, 255, 255, 22]);
    }
    let (x, y) = r.center();
    c.circle(x - 46.0, y - 20.0, 19.0, with(theme.accent, 255));
    c.pill(Rect::new(x - 14.0, y - 27.0, 76.0, 14.0), theme.accent);
    c.text_centered(Face::Body(600.0), 26.0, (x, y + 32.0), INK, name);
    c.look = page;
}

/// A few pieces of the other panels.
fn sample(c: &mut Canvas, theme: &Theme) {
    let r = SAMPLE;
    c.shadow(r, 40.0, 26.0, 6.0, 120);
    c.glass(r, 40.0);
    let mid = r.y + r.h / 2.0;
    c.pill(Rect::new(r.x + 30.0, mid - 6.0, 96.0, 12.0), theme.accent);
    let face = c.key(Rect::new(r.x + 156.0, r.y + 20.0, 140.0, 74.0), 24.0, Key::Idle);
    c.text_centered(Face::Body(600.0), 27.0, face.center(), INK, "Button");
    let face = c.key(Rect::new(r.x + 310.0, r.y + 20.0, 74.0, 74.0), 24.0, Key::On(theme.accent));
    c.icon(icon::LOCK, face.center(), 34.0, ink_on(theme.accent));
    let face = c.key(Rect::new(r.x + 398.0, r.y + 20.0, 74.0, 74.0), 24.0, Key::Idle);
    c.icon(icon::SLIDERS, face.center(), 34.0, INK);
    c.switch(r.x + r.w - 128.0, mid - 30.0, true, theme.accent);
}

pub fn draw(c: &mut Canvas, view: &View, mixer: &Mixer, touch: Touch) {
    let theme = &view.theme;
    c.text(Face::Title(400.0), 60.0, (LEFT, 118.0), INK, "Theme");
    c.text(Face::Body(400.0), 32.0, (LEFT, 184.0), SOFT, "Pick one, or move a slider to make your own. Every menu changes with it.");
    let (x, y) = c.key(BACK, 28.0, key_state(touch, Action::ToggleTheme, None)).center();
    c.text_centered(Face::Body(600.0), 30.0, (x, y), INK, "Done");

    let ready = theme.ready();
    for (i, (name, t)) in READY.iter().enumerate() {
        swatch(c, tile(i), t, name, ready == Some(i), touch.hovers(Action::ReadyTheme(i)));
    }
    let own = tile(READY.len());
    match &view.own_theme {
        Some(t) => swatch(c, own, t, "Yours", ready.is_none(), touch.hovers(Action::OwnTheme)),
        None => {
            c.well(own, 30.0);
            c.text_centered(Face::Body(500.0), 24.0, own.center(), SOFT, "Yours");
        }
    }
    c.text(Face::Body(500.0), 28.0, (LEFT, 716.0), SOFT, "How it looks");
    sample(c, theme);

    for (text, y) in [("Accent", 236.0), ("Glass", 570.0)] {
        c.text(Face::Title(400.0), 32.0, (RIGHT, y), INK, text);
    }
    for (mix, label, y) in SLIDERS {
        c.text(Face::Body(500.0), 28.0, (RIGHT, y), SOFT, label);
        let t = mixer.get(mix);
        if !matches!(mix, Mix::Hue | Mix::GlassHue) {
            let value = format!("{:.0}%", t * 100.0);
            let w = Canvas::text_width(Face::Body(600.0), 28.0, &value);
            c.text(Face::Body(600.0), 28.0, (RIGHT + HALF - w, y), INK, &value);
        }
        let mid = y + 43.0;
        const STOPS: i32 = 24;
        // The knob's reach is a little shorter than the track.
        let along = |i: i32| (R + i as f32 / STOPS as f32 * (HALF - 2.0 * R)) / HALF;
        c.track(Rect::new(RIGHT, mid - 10.0, HALF, 20.0), (0..=STOPS).map(|i| (along(i), mixer.sample(mix, i as f32 / STOPS as f32))));
        let x = RIGHT + R + t * (HALF - 2.0 * R);
        let live = touch.hovers(Action::Mix(mix)) || touch.presses(Action::Mix(mix));
        let r = if live { R + 4.0 } else { R };
        c.knob(x, mid, r);
        c.circle(x, mid, r - 7.0, with(mixer.sample(mix, t), 255));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_sit_where_they_are_grabbed() {
        for t in [0.0f32, 0.4, 1.0] {
            assert!((slide(RIGHT + R + t * (HALF - 2.0 * R)) - t).abs() < 1e-5);
        }
    }
}
