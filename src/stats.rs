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

/// A graphics card as Windows lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// From `card_name`.
    pub id: String,
    /// Bytes of its own.
    pub memory: u64,
}

/// Less than this is not worth calling video memory. Graphics inside the
/// processor set a little aside and otherwise use the PC's own.
const REAL_MEMORY: u64 = 1 << 30;

/// Which card does the work, by the start of its name in the counters, and how
/// full its memory is. `used` is each card's use in bytes, under names like
/// "luid_0x00000000_0x0000C2F1_phys_0".
///
/// Windows can list one card several times, under numbers that nothing ever
/// runs on. So this goes by the card whose memory is in use, not the largest.
pub fn working_card(cards: &[Card], used: &[(String, f64)]) -> Option<(String, Option<u32>)> {
    // Nothing in use anywhere means Windows does not tell.
    let (name, bytes) = used.iter().filter(|(_, b)| *b > 0.0).max_by(|a, b| a.1.total_cmp(&b.1))?;
    let name = name.to_lowercase();
    let id = name.strip_prefix("luid_")?.split("phys_").next()?;
    // If Windows lists it under yet another number, its size is only certain
    // when all it lists are the same.
    let mut large = cards.iter().map(|c| c.memory).filter(|m| *m >= REAL_MEMORY);
    let first = large.next();
    let same = first.filter(|f| large.all(|m| m == *f));
    let memory = match cards.iter().find(|c| c.id == id) {
        Some(c) => Some(c.memory).filter(|m| *m >= REAL_MEMORY),
        None => same,
    };
    Some((id.into(), memory.and_then(|m| percent(*bytes, m as f64))))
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
    fn a_card_listed_twice_is_read_where_it_works() {
        const GB: f64 = (1u64 << 30) as f64;
        let card = |low, gb: u64| Card { id: card_name(0, low), memory: gb << 30 };
        // Built into the processor, the real one, and its idle double.
        let cards = [card(0x11bf6, 0), card(0xfca0, 24), card(0x1b89e, 24)];
        let used = |low: u32, bytes: f64| (format!("luid_0x00000000_0x{low:08X}_phys_0"), bytes);
        let all = [used(0x11bf6, 0.1 * GB), used(0xfca0, 18.0 * GB), used(0x1b89e, 0.0)];
        let real = Some((card_name(0, 0xfca0), Some(75)));
        assert_eq!(working_card(&cards, &all), real);
        assert_eq!(working_card(&cards, &all[1..2]), real, "the double is not counted at all");
        assert_eq!(working_card(&[card(0x1b89e, 24), card(0x1c000, 24)], &all), real, "only its doubles are listed");
        // With two sizes to choose from there is no telling which it is.
        assert_eq!(working_card(&[card(0x1b89e, 24), card(0x1c000, 8)], &all), Some((card_name(0, 0xfca0), None)));
        // Only graphics inside the processor: its load, but no made-up memory.
        assert_eq!(working_card(&cards[..1], &all[..1]), Some((card_name(0, 0x11bf6), None)));
        assert_eq!(working_card(&cards, &[]), None);
        assert_eq!(working_card(&cards, &all[2..]), None);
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
