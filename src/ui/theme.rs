//! The colors a person picks, and everything worked out from them. Whatever is
//! picked, words stay readable: accents are never dark and glass never bright.

use super::draw::{Key, Rgba};
use serde::{Deserialize, Serialize};

pub type Rgb = [u8; 3];

/// Everything needed to color the app.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub accent: Rgb,
    pub glass: Glass,
}

/// The glass that panels and keys are made of. All three run from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Glass {
    /// Once around the color wheel.
    pub hue: f32,
    /// 0 is the plain smoked glass.
    pub tint: f32,
    pub light: f32,
}

impl Default for Glass {
    fn default() -> Self {
        Glass { hue: 0.0, tint: 0.0, light: 0.8 }
    }
}

impl Default for Theme {
    fn default() -> Self {
        READY[0].1
    }
}

const fn theme(accent: Rgb, hue: f32, tint: f32, light: f32) -> Theme {
    Theme { accent, glass: Glass { hue, tint, light } }
}

/// The ones to choose from. The first is how the app looks out of the box.
pub const READY: [(&str, Theme); 8] = [
    ("Ember", theme([0xff, 0x6a, 0x45], 0.0, 0.0, 0.8)),
    ("Amethyst", theme([0xb5, 0x83, 0xff], 0.83, 0.62, 0.8)),
    ("Ocean", theme([0x4c, 0xc4, 0xff], 0.68, 0.55, 0.74)),
    ("Aurora", theme([0x4f, 0xe0, 0xa6], 0.50, 0.5, 0.72)),
    ("Sakura", theme([0xff, 0x9c, 0xc6], 0.97, 0.42, 0.835)),
    ("Ruby", theme([0xff, 0x5c, 0x6c], 0.045, 0.52, 0.7)),
    ("Gold", theme([0xff, 0xd1, 0x66], 0.20, 0.3, 0.7)),
    ("Moonlight", theme([0xf2, 0xf2, 0xee], 0.74, 0.12, 0.2)),
];

/// The accent's brightness, between which any color stands out on the glass.
const ACCENT_L: (f32, f32) = (0.7, 0.95);

impl Theme {
    /// The accent made lighter, `strength` times as strong, and turned along the
    /// wheel toward the yellow of warm light, never past it (in radians).
    pub fn shade(&self, lighter: f32, strength: f32, warmer: f32) -> Rgb {
        const YELLOW: f32 = 1.55;
        let a = Tone::of(self.accent);
        let away = (YELLOW - a.h).sin().atan2((YELLOW - a.h).cos());
        let h = a.h + warmer.min(away.abs()) * away.signum();
        Tone { l: (a.l + lighter).min(0.97), c: a.c * strength, h }.rgb()
    }

    /// Made safe, for one that comes from a file.
    pub fn checked(self) -> Theme {
        let unit = |v: f32, or: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { or };
        let (g, fresh) = (self.glass, Glass::default());
        let glass = Glass { hue: unit(g.hue, fresh.hue), tint: unit(g.tint, fresh.tint), light: unit(g.light, fresh.light) };
        let a = Tone::of(self.accent);
        let accent = if a.l < ACCENT_L.0 - 0.01 { Tone { l: ACCENT_L.0, ..a }.rgb() } else { self.accent };
        Theme { accent, glass }
    }

    /// Which of the ready ones this is.
    pub fn ready(&self) -> Option<usize> {
        READY.iter().position(|(_, t)| t == self)
    }
}

/// A color by how it looks: lightness, strength, and the angle on the wheel in
/// radians (Oklch). Equal lightness looks equally light in every hue.
#[derive(Clone, Copy, Debug)]
struct Tone {
    l: f32,
    c: f32,
    h: f32,
}

fn to_light(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

impl Tone {
    fn of(c: Rgb) -> Tone {
        let [r, g, b] = c.map(to_light);
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let (x, y) = (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
        Tone { l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, c: x.hypot(y), h: y.atan2(x) }
    }

    /// Red, green and blue in light, outside 0 to 1 if no screen can show it.
    fn light(self) -> [f32; 3] {
        let (a, b) = (self.c * self.h.cos(), self.c * self.h.sin());
        let l = (self.l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (self.l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (self.l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    }

    fn shows(self) -> bool {
        self.light().iter().all(|v| (-0.0005..=1.0005).contains(v))
    }

    /// The strongest this lightness and hue get on a screen.
    fn strongest(self) -> f32 {
        let (mut lo, mut hi) = (0.0, 0.4);
        for _ in 0..12 {
            let c = (lo + hi) / 2.0;
            if (Tone { c, ..self }).shows() { lo = c } else { hi = c }
        }
        lo
    }

    fn rgb(self) -> Rgb {
        let c = if self.shows() { self.c } else { self.strongest() };
        Tone { c, ..self }.light().map(|v| {
            let v = v.clamp(0.0, 1.0);
            let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (v * 255.0).round() as u8
        })
    }
}

fn turn(hue: f32) -> f32 {
    hue * std::f32::consts::TAU
}

impl Glass {
    fn scale(self) -> f32 {
        0.5 + 0.625 * self.light
    }

    /// One of the plain glass's greys, in this glass's color.
    fn stain(self, grey: Rgb, scale: f32) -> Rgb {
        if self.tint == 0.0 && (scale - 1.0).abs() < 1e-3 {
            return grey;
        }
        let t = Tone::of(grey);
        let full = Tone { l: t.l * scale, c: 0.0, h: turn(self.hue) };
        // Mixed as places on the wheel, so that a faint tint is a faint change.
        let strong = (full.strongest() * 0.9).min(0.13) * self.tint;
        let x = t.c * t.h.cos() * (1.0 - self.tint) + strong * full.h.cos();
        let y = t.c * t.h.sin() * (1.0 - self.tint) + strong * full.h.sin();
        Tone { l: full.l, c: x.hypot(y), h: y.atan2(x) }.rgb()
    }
}

/// How well one color shows on another, 1 to 21. Words need 4.5.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let shine = |c: Rgb| {
        let [r, g, b] = c.map(to_light);
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (shine(a), shine(b));
    a.max(b) / a.min(b)
}

/// The greys of panels and keys, in a theme's color.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// From top to bottom, as are the others.
    pub glass: [Rgb; 3],
    pub well: [Rgb; 3],
    idle: [Rgb; 2],
    hover: [Rgb; 2],
    down: [Rgb; 2],
    /// Keys that are not letters.
    dark: [Rgb; 2],
    /// The lower edge of a key.
    pub under: Rgb,
    /// The accent, light enough for words on glass.
    pub words: Rgba,
}

fn solid([r, g, b]: Rgb) -> Rgba {
    [r, g, b, 255]
}

impl Palette {
    pub fn of(t: &Theme) -> Palette {
        let g = t.glass;
        let scale = g.scale();
        let plate = |c| g.stain(c, scale);
        // Keys darken less, so that they still stand out on black glass.
        let key = |c| g.stain(c, if scale < 1.0 { (1.0 + scale) / 2.0 } else { scale });
        let glass = [[0x33, 0x36, 0x3c], [0x1d, 0x1f, 0x23], [0x14, 0x15, 0x18]].map(plate);
        let mut words = Tone::of(t.accent);
        while words.l < 1.0 && contrast(words.rgb(), glass[1]) < 5.0 {
            words.l += 0.02;
        }
        let words = if contrast(t.accent, glass[1]) >= 5.0 { t.accent } else { words.rgb() };
        Palette {
            glass,
            well: [[6, 6, 7], [0x0e, 0x0f, 0x11], [0x11, 0x12, 0x14]].map(plate),
            idle: [[0x3c, 0x3f, 0x46], [0x2b, 0x2d, 0x32]].map(key),
            hover: [[0x55, 0x59, 0x62], [0x41, 0x44, 0x4b]].map(key),
            down: [[0x2a, 0x2c, 0x31], [0x33, 0x36, 0x3c]].map(key),
            dark: [[0x29, 0x2b, 0x30], [0x1f, 0x21, 0x25]].map(key),
            under: plate([0x0b, 0x0c, 0x0e]),
            words: solid(words),
        }
    }

    /// A key's top and bottom.
    pub fn key(&self, key: Key) -> (Rgba, Rgba) {
        let [top, bottom] = match key {
            Key::Idle => self.idle,
            Key::Hover => self.hover,
            Key::Down => self.down,
            Key::On(c) => [c, c.map(|c| (c as f32 * 0.88) as u8)],
        };
        (solid(top), solid(bottom))
    }

    pub fn dark_key(&self) -> (Rgba, Rgba) {
        (solid(self.dark[0]), solid(self.dark[1]))
    }
}

/// The sliders a theme is mixed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mix {
    Hue,
    Strength,
    Light,
    GlassHue,
    GlassTint,
    GlassLight,
}

/// A theme on the mixing desk. It keeps where the sliders are, because a color
/// alone forgets: grey has no hue to go back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mixer {
    pub theme: Theme,
    hue: f32,
    strength: f32,
    light: f32,
}

impl Mixer {
    pub fn new(theme: Theme) -> Mixer {
        let a = Tone::of(theme.accent);
        Mixer {
            theme,
            hue: turn(1.0).recip() * a.h.rem_euclid(turn(1.0)),
            strength: (a.c / a.strongest().max(1e-3)).min(1.0),
            light: ((a.l - ACCENT_L.0) / (ACCENT_L.1 - ACCENT_L.0)).clamp(0.0, 1.0),
        }
    }

    pub fn get(&self, m: Mix) -> f32 {
        match m {
            Mix::Hue => self.hue,
            Mix::Strength => self.strength,
            Mix::Light => self.light,
            Mix::GlassHue => self.theme.glass.hue,
            Mix::GlassTint => self.theme.glass.tint,
            Mix::GlassLight => self.theme.glass.light,
        }
    }

    pub fn set(&mut self, m: Mix, t: f32) {
        // Steps too small to see are not worth a new picture.
        let steps = if matches!(m, Mix::Hue | Mix::GlassHue) { 180.0 } else { 100.0 };
        let t = (t.clamp(0.0, 1.0) * steps).round() / steps;
        let g = &mut self.theme.glass;
        match m {
            Mix::Hue => {
                self.hue = t;
                // Picking a color for grey means wanting that color.
                if self.strength < 0.1 {
                    self.strength = 0.8;
                }
            }
            Mix::Strength => self.strength = t,
            Mix::Light => self.light = t,
            Mix::GlassHue => {
                g.hue = t;
                if g.tint < 0.05 {
                    g.tint = 0.5;
                }
            }
            Mix::GlassTint => g.tint = t,
            Mix::GlassLight => g.light = t,
        }
        if matches!(m, Mix::Hue | Mix::Strength | Mix::Light) {
            let l = ACCENT_L.0 + self.light * (ACCENT_L.1 - ACCENT_L.0);
            let tone = Tone { l, c: 0.0, h: turn(self.hue) };
            self.theme.accent = Tone { c: tone.strongest() * self.strength, ..tone }.rgb();
        }
    }

    /// The color to show for a slider if it were at `t`.
    pub fn sample(&self, m: Mix, t: f32) -> Rgb {
        let mut to = *self;
        to.set(m, t);
        match m {
            Mix::Hue | Mix::Strength | Mix::Light => to.theme.accent,
            // Much lighter than the glass, or nobody could tell the hues apart.
            Mix::GlassHue => Glass { tint: 1.0, ..to.theme.glass }.stain([0x99; 3], 1.0),
            Mix::GlassTint => to.theme.glass.stain([0x88; 3], 1.0),
            Mix::GlassLight => to.theme.glass.stain([0x70; 3], to.theme.glass.scale()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::draw::{ink_on, INK, SOFT};
    use super::*;

    const ALL: [Mix; 6] = [Mix::Hue, Mix::Strength, Mix::Light, Mix::GlassHue, Mix::GlassTint, Mix::GlassLight];

    fn rgb(c: Rgba) -> Rgb {
        [c[0], c[1], c[2]]
    }

    #[test]
    fn plain_glass_is_the_approved_design() {
        let p = Palette::of(&Theme::default());
        assert_eq!(p.glass, [[0x33, 0x36, 0x3c], [0x1d, 0x1f, 0x23], [0x14, 0x15, 0x18]]);
        assert_eq!(p.key(Key::Idle), ([0x3c, 0x3f, 0x46, 255], [0x2b, 0x2d, 0x32, 255]));
        assert_eq!(rgb(p.words), Theme::default().accent);
    }

    #[test]
    fn colors_survive_the_way_there_and_back() {
        for c in [[0, 0, 0], [255; 3], [255, 106, 69], [18, 19, 22], [0, 0, 255], [181, 131, 255]] {
            assert_eq!(Tone::of(c).rgb(), c);
        }
    }

    fn assert_readable(t: &Theme) {
        let p = Palette::of(t);
        let sees = |ink: Rgba, on: Rgb, least: f32, what: &str| {
            let c = contrast(rgb(ink), on);
            assert!(c >= least, "{what}: {c:.2} with {t:?}");
        };
        // The lightest a card on the glass gets while pointed at.
        let card = p.glass[0].map(|c| c + ((255 - c) as f32 * 0.13) as u8);
        for (ink, name) in [(INK, "text"), (SOFT, "soft text")] {
            sees(ink, p.glass[0], 4.5, name);
            sees(ink, card, 4.5, name);
        }
        sees([0xb4, 0xb7, 0xbc, 255], p.glass[0], 4.5, "faint text");
        for k in [Key::Idle, Key::Hover, Key::Down] {
            sees(INK, rgb(p.key(k).0), 4.5, "key");
            sees(INK, rgb(p.key(k).1), 4.5, "key");
        }
        let (top, bottom) = p.key(Key::On(t.accent));
        sees(ink_on(t.accent), rgb(top), 4.5, "lit key");
        sees(ink_on(t.accent), rgb(bottom), 4.5, "lit key");
        sees(p.words, p.glass[1], 4.5, "accent words");
        sees(solid(t.accent), p.glass[1], 3.0, "accent on glass");
        sees(solid(t.accent), p.well[2], 3.0, "accent in a well");
    }

    #[test]
    fn words_are_readable_with_any_color() {
        READY.iter().for_each(|(_, t)| assert_readable(t));
        let mut m = Mixer::new(Theme::default());
        for hue in 0..24 {
            for i in 0..27 {
                let at = |n: i32| (i / n % 3) as f32 / 2.0;
                m.set(Mix::Hue, hue as f32 / 24.0);
                m.set(Mix::Strength, at(1));
                m.set(Mix::Light, at(3));
                // Every glass hue comes by with every kind of accent.
                m.set(Mix::GlassHue, ((hue * 7 + i) % 24) as f32 / 24.0);
                m.set(Mix::GlassTint, at(9));
                for light in [0.0, 0.8, 1.0] {
                    m.set(Mix::GlassLight, light);
                    assert_readable(&m.theme);
                }
            }
        }
        for c in [[0, 0, 0], [20, 0, 90], [90, 0, 0]] {
            assert_readable(&Theme { accent: c, ..Theme::default() }.checked());
        }
    }

    #[test]
    fn sliders_stay_where_they_are_put_and_leave_the_rest_alone() {
        for (_, t) in READY {
            assert_eq!(t.checked(), t);
            let mut m = Mixer::new(t);
            m.set(Mix::GlassLight, 0.5);
            assert_eq!(m.theme.accent, t.accent);
            for a in ALL {
                m.set(a, 0.5);
                assert_eq!(m.get(a), 0.5);
            }
            // Through grey and back, the hue is not forgotten.
            m.set(Mix::Strength, 0.0);
            assert_eq!(m.get(Mix::Hue), 0.5);
        }
    }

    #[test]
    fn damaged_numbers_are_mended() {
        let t = Theme { glass: Glass { hue: f32::NAN, tint: 9.0, light: -1.0 }, ..Theme::default() }.checked();
        assert_eq!(t.glass, Glass { hue: 0.0, tint: 1.0, light: 0.0 });
    }
}
