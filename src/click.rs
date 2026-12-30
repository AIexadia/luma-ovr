//! The sound of the keyboard's keys, made here instead of shipped as files.

use std::f32::consts::TAU;

/// Samples a second.
pub const RATE: u32 = 48_000;
/// Slightly different sounds, as no real key sounds the same twice.
const VARIANTS: usize = 4;
/// Keys that can be heard at once. Fast typing needs two or three.
const AT_ONCE: usize = 8;
const LENGTH: usize = RATE as usize / 25;

/// What the speaker is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    /// A key may be pressed any moment: be ready, so that it sounds at once.
    Soon,
    /// Volume 0 to 1. The big keys sound deeper.
    Now { volume: f32, deep: bool },
}

/// Mixes the clicks that are sounding.
pub struct Clicks {
    /// First the normal ones, then the deep ones.
    sounds: Vec<Vec<f32>>,
    /// Which sound, how far it is, and how loud.
    playing: Vec<(usize, usize, f32)>,
    turn: usize,
}

impl Default for Clicks {
    fn default() -> Self {
        let pitch = |i: usize| (if i < VARIANTS { 1.0 } else { 0.68 }) * (0.94 + 0.04 * (i % VARIANTS) as f32);
        Clicks { sounds: (0..2 * VARIANTS).map(|i| sound(pitch(i), i as u32 + 1)).collect(), playing: Vec::new(), turn: 0 }
    }
}

impl Clicks {
    pub fn start(&mut self, click: Click) {
        let Click::Now { volume, deep } = click else { return };
        // Ears hear the lower half of a plain scale as nearly full volume.
        let gain = volume.clamp(0.0, 1.0).powi(2);
        if gain <= 0.0 {
            return;
        }
        if self.playing.len() == AT_ONCE {
            self.playing.remove(0);
        }
        self.turn = (self.turn + 1) % VARIANTS;
        self.playing.push((self.turn + if deep { VARIANTS } else { 0 }, 0, gain));
    }

    pub fn silence(&mut self) {
        self.playing.clear();
    }

    /// The next stretch of sound, the same for both ears.
    pub fn fill(&mut self, out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        for (which, at, gain) in &mut self.playing {
            let rest = &self.sounds[*which][*at..];
            for (o, s) in out.iter_mut().zip(rest) {
                *o = o.map(|v| v + s * *gain);
            }
            *at += rest.len().min(out.len());
        }
        self.playing.retain(|(which, at, _)| *at < self.sounds[*which].len());
        out.iter_mut().for_each(|o| *o = o.map(|v| v.clamp(-1.0, 1.0)));
    }
}

/// A short tick of noise on top of a small case that rings for a moment.
fn sound(pitch: f32, mut seed: u32) -> Vec<f32> {
    // Frequency, how fast it dies away, and how loud.
    const RINGS: [(f32, f32, f32); 4] = [(420.0, 0.0085, 0.55), (1150.0, 0.0045, 0.5), (2350.0, 0.0028, 0.4), (4100.0, 0.0014, 0.25)];
    let mut before = 0.0;
    let mut out: Vec<f32> = (0..LENGTH)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let hiss = noise - std::mem::replace(&mut before, noise);
            let rings: f32 = RINGS.iter().map(|(f, dies, loud)| (TAU * f * pitch * t).sin() * (-t / dies).exp() * loud).sum();
            let end = (LENGTH - i) as f32 / LENGTH as f32;
            (rings + hiss * 0.3 * (-t / 0.0011).exp()) * (t / 0.0003).min(1.0) * end
        })
        .collect();
    let peak = out.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    out.iter_mut().for_each(|s| *s *= 0.9 / peak);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(c: &mut Clicks, frames: usize) -> Vec<f32> {
        let mut out = vec![[0.0; 2]; frames];
        // In uneven pieces, as Windows asks for them.
        out.chunks_mut(441).for_each(|o| c.fill(o));
        assert!(out.iter().all(|o| o[0] == o[1] && o[0].is_finite()));
        out.into_iter().map(|o| o[0]).collect()
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0, |p, s| p.max(s.abs()))
    }

    #[test]
    fn a_click_is_short_and_as_loud_as_asked() {
        let mut c = Clicks::default();
        assert_eq!(peak(&heard(&mut c, 1000)), 0.0);
        for (volume, deep) in [(1.0, false), (1.0, true), (0.5, false)] {
            c.start(Click::Now { volume, deep });
            let s = heard(&mut c, 4800);
            assert!((peak(&s) - 0.9 * volume * volume).abs() < 1e-3);
            assert!(peak(&s[..240]) == peak(&s), "it is loudest at once");
            assert!(peak(&s[1440..]) < 0.03 * peak(&s), "and over after 30 ms");
            assert!(s[LENGTH..].iter().all(|v| *v == 0.0) && c.playing.is_empty());
        }
    }

    #[test]
    fn many_at_once_stay_within_bounds_and_none_is_silent() {
        let mut c = Clicks::default();
        c.start(Click::Soon);
        c.start(Click::Now { volume: 0.0, deep: false });
        assert!(c.playing.is_empty());
        (0..50).for_each(|_| c.start(Click::Now { volume: 9.0, deep: false }));
        assert_eq!(c.playing.len(), AT_ONCE);
        assert!(peak(&heard(&mut c, 4800)) <= 1.0);
    }
}
