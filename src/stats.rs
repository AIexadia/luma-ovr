//! How busy the PC is, for the wrist menu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// In percent. None is not known, or not known yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub cpu: Option<u32>,
    pub gpu: Option<u32>,
    pub vram: Option<u32>,
    pub ram: Option<u32>,
}

/// Between the wrist menu and the thread that asks Windows, which only does so
/// while somebody looks.
#[derive(Default)]
pub struct Gauge {
    wanted: AtomicBool,
    now: Mutex<Stats>,
}

pub type SharedGauge = Arc<Gauge>;

impl Gauge {
    /// The latest numbers. `looking` says whether to keep measuring.
    pub fn read(&self, looking: bool) -> Stats {
        self.wanted.store(looking, Ordering::Relaxed);
        self.now.lock().map(|s| *s).unwrap_or_default()
    }

    pub fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    pub fn set(&self, s: Stats) {
        if let Ok(mut now) = self.now.lock() {
            *now = s;
        }
    }
}

/// A share as a whole percent.
pub fn percent(part: f64, whole: f64) -> Option<u32> {
    let p = part / whole * 100.0;
    (whole > 0.0 && p.is_finite()).then(|| p.round().clamp(0.0, 100.0) as u32)
}

/// How busy a graphics card is: as busy as its busiest engine, like in Task
/// Manager. Windows counts each program's share of each engine apart, under
/// names like "pid_4_luid_0x00000000_0x0000C2F1_phys_0_eng_3_engtype_3D".
pub fn busiest_engine(counts: &[(String, f64)], card: &str) -> Option<u32> {
    let mut engines = std::collections::HashMap::new();
    for (name, share) in counts {
        let Some((_, engine)) = name.split_once("_luid_").filter(|(_, e)| e.to_lowercase().starts_with(card)) else { continue };
        *engines.entry(engine).or_insert(0.0) += share;
    }
    engines.into_values().reduce(f64::max).and_then(|p| percent(p, 100.0))
}

/// How the counters name a card.
pub fn card_name(high: i32, low: u32) -> String {
    format!("0x{high:08x}_0x{low:08x}_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_as_busy_as_its_busiest_engine() {
        let card = card_name(0, 0xc2f1);
        let count = |name: &str, share: f64| (name.to_string(), share);
        let counts = [
            count("pid_4_luid_0x00000000_0x0000C2F1_phys_0_eng_0_engtype_3D", 40.4),
            count("pid_77_luid_0x00000000_0x0000C2F1_phys_0_eng_0_engtype_3D", 21.2),
            count("pid_77_luid_0x00000000_0x0000C2F1_phys_0_eng_5_engtype_VideoEncode", 30.0),
            count("pid_77_luid_0x00000000_0x0000D000_phys_0_eng_0_engtype_3D", 99.0),
            count("nonsense", 5.0),
        ];
        assert_eq!(busiest_engine(&counts, &card), Some(62));
        assert_eq!(busiest_engine(&counts, &card_name(0, 1)), None);
    }

    #[test]
    fn shares_stay_between_0_and_100() {
        assert_eq!(percent(1.0, 3.0), Some(33));
        assert_eq!(percent(5.0, 3.0), Some(100));
        assert_eq!(percent(5.0, 0.0), None);
    }

    #[test]
    fn nothing_is_measured_unless_somebody_looks() {
        let g = Gauge::default();
        assert!(!g.wanted());
        g.set(Stats { cpu: Some(7), ..Stats::default() });
        assert_eq!(g.read(true).cpu, Some(7));
        assert!(g.wanted());
        g.read(false);
        assert!(!g.wanted());
    }
}
