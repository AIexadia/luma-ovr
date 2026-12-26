//! Settings, kept in one file next to the app.

use crate::space::Pose;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MIN_WIDTH: f32 = 0.2;
pub const MAX_WIDTH: f32 = 6.0;
/// Flat, gentle, strong: how much of a full circle the screen wraps.
pub const CURVES: [f32; 3] = [0.0, 0.11, 0.2];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub accent: [u8; 3],
    pub monitor: usize,
    pub width: f32,
    pub curve: f32,
    /// How hard to squeeze an Index controller to grab, 0 to 1.
    pub grip_force: f32,
    /// Seconds a carried screen trails behind the hand. 0 follows exactly.
    pub glide: f32,
    pub locked: bool,
    pub visible: bool,
    /// Where the screen was left, in room coordinates.
    pub place: Option<Pose>,
}

impl Default for Config {
    fn default() -> Self {
        Config { accent: [0xff, 0x6a, 0x45], monitor: 0, width: 1.6, curve: CURVES[1], grip_force: 0.7, glide: 0.16, locked: false, visible: true, place: None }
    }
}

impl Config {
    /// Reads the file. A missing or damaged one gives the defaults, never an error.
    pub fn load(path: &Path) -> Config {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut c: Config = serde_json::from_str(&text).unwrap_or_default();
        c.width = if c.width.is_finite() { c.width.clamp(MIN_WIDTH, MAX_WIDTH) } else { 1.6 };
        let within = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        c.curve = within(c.curve, 0.0, 0.5, CURVES[1]);
        c.grip_force = within(c.grip_force, 0.05, 0.95, 0.7);
        c.glide = within(c.glide, 0.0, 1.0, 0.16);
        c.place = c.place.filter(|p| p.is_sane());
        c
    }

    /// The step in `CURVES` closest to the current curve.
    pub fn curve_step(&self) -> usize {
        let off = |i: &usize| (CURVES[*i] - self.curve).abs();
        (0..CURVES.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0)
    }

    /// Writes to a second file first, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_missing_damaged_and_partial_files() {
        let dir = std::env::temp_dir().join(format!("vr-overlay-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(Config::load(&file), Config::default());
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Config::load(&file), Config::default());
        std::fs::write(&file, r#"{"width": 900.0, "locked": true}"#).unwrap();
        let c = Config::load(&file);
        assert_eq!((c.width, c.locked), (MAX_WIDTH, true));
        let c = Config { place: Some(Pose::IDENTITY), ..Config::default() };
        c.save(&file).unwrap();
        assert_eq!(Config::load(&file), c);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
