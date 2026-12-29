//! Asks Windows how busy the PC is, the way Task Manager does. Only while the
//! wrist menu shows, and on a thread that gives way to everything else.

use std::time::{Duration, Instant};
use luma_ovr::stats::{busiest_engine, card_name, percent, working_card, Card, SharedGauge, Stats};
use windows::core::{w, PCWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{FILETIME, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentThread, GetSystemTimes, SetThreadPriority, THREAD_PRIORITY_LOWEST};

/// Often enough to follow, rare enough to cost nothing.
const EVERY: Duration = Duration::from_secs(2);
/// The first numbers after the menu opens come sooner.
const FIRST: Duration = Duration::from_millis(400);

pub fn watch() -> SharedGauge {
    let gauge = SharedGauge::default();
    let theirs = std::sync::Arc::downgrade(&gauge);
    let spawned = std::thread::Builder::new().name("stats".into()).spawn(move || {
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
        let mut meter: Option<Meter> = None;
        let mut due = Instant::now();
        while let Some(gauge) = theirs.upgrade() {
            if !gauge.wanted() {
                // Windows keeps counting for as long as it is being asked.
                meter = None;
            } else if meter.is_none() {
                // Everything here is measured between two looks.
                meter = Some(Meter::new());
                due = Instant::now() + FIRST;
            } else if let Some(m) = meter.as_mut().filter(|_| Instant::now() >= due) {
                gauge.set(m.read());
                due = Instant::now() + EVERY;
            }
            drop(gauge);
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    if spawned.is_err() {
        crate::log("the PC's load cannot be shown");
    }
    gauge
}

/// Lets shares go past 100 percent. The Windows bindings lack its name,
/// PDH_FMT_NOCAP100.
const NOT_CAPPED: u32 = 0x8000;

struct Meter {
    times: Option<(u64, u64)>,
    cards: Option<Cards>,
}

impl Meter {
    fn new() -> Meter {
        Meter { times: times(), cards: Cards::open() }
    }

    fn read(&mut self) -> Stats {
        let now = times();
        let cpu = now.zip(self.times).and_then(|((idle, all), (was_idle, was_all))| {
            let all = all.saturating_sub(was_all) as f64;
            percent(all - idle.saturating_sub(was_idle) as f64, all)
        });
        self.times = now;
        let (gpu, vram) = self.cards.as_mut().map_or((None, None), Cards::read);
        Stats { cpu, gpu, vram, ram: ram() }
    }
}

/// Time all processor cores spent idle, and in total, since Windows started.
fn times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    // Kernel time includes idle time.
    Some((n(idle), n(kernel) + n(user)))
}

fn ram() -> Option<u32> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad)
}

/// The graphics cards, and what Windows counts about them.
struct Cards {
    all: Vec<Card>,
    /// The same cards, asked without Windows' counters.
    kernel: Vec<Kernel>,
    query: PDH_HQUERY,
    engines: Option<PDH_HCOUNTER>,
    used: Option<PDH_HCOUNTER>,
}

impl Cards {
    fn open() -> Option<Cards> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let found = (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok()).filter_map(|a| unsafe { a.GetDesc1() }.ok());
        let mut names = Vec::new();
        let mut kernel = Vec::new();
        let all = found
            .map(|d| {
                let card = Card { id: card_name(d.AdapterLuid.HighPart, d.AdapterLuid.LowPart), memory: d.DedicatedVideoMemory as u64 };
                kernel.push(Kernel::new(d.AdapterLuid));
                let name = String::from_utf16_lossy(&d.Description);
                names.push(format!("{} ({}, {} MB)", name.trim_end_matches('\0'), card.id, card.memory >> 20));
                card
            })
            .collect();
        crate::log_once("cards", &format!("graphics cards: {}", names.join(", ")));
        let mut query = PDH_HQUERY::default();
        let failed = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if failed != 0 {
            crate::log_once("gpu", &format!("Windows' counters cannot be opened: {failed:x}"));
            return Some(Cards { all, kernel, query, engines: None, used: None });
        }
        let add = |path: PCWSTR| {
            let mut c = PDH_HCOUNTER::default();
            let failed = unsafe { PdhAddEnglishCounterW(query, path, 0, &mut c) };
            if failed != 0 {
                crate::log_once("gpu", &format!("Windows' counters for graphics cards are missing: {failed:x}"));
            }
            (failed == 0).then_some(c)
        };
        let engines = add(w!("\\GPU Engine(*)\\Utilization Percentage"));
        let used = add(w!("\\GPU Adapter Memory(*)\\Dedicated Usage"));
        unsafe { PdhCollectQueryData(query) };
        Some(Cards { all, kernel, query, engines, used })
    }

    /// How busy the card that does the work is, and how full its memory.
    fn read(&mut self) -> (Option<u32>, Option<u32>) {
        let loads: Vec<_> = self.kernel.iter_mut().map(Kernel::load).collect();
        let failed = unsafe { PdhCollectQueryData(self.query) };
        if failed != 0 {
            crate::log_once("gpu read", &format!("Windows' counters cannot be read: {failed:x}"));
        }
        let counted = |c: Option<PDH_HCOUNTER>| c.filter(|_| failed == 0).map(values).unwrap_or_default();
        let (mut used, engines) = (counted(self.used), counted(self.engines));
        // The counters are broken or switched off on some PCs.
        let by = if used.iter().any(|u| u.1 > 0.0) { "counters" } else { "the kernel" };
        if by == "the kernel" {
            let ask = |(c, k): (&Card, &Kernel)| Some((format!("luid_{}phys_0", c.id), k.used()? as f64));
            used = self.all.iter().zip(&self.kernel).filter_map(ask).collect();
        }
        let Some((card, vram)) = working_card(&self.all, &used) else {
            crate::log_once("gpu none", &format!("Windows does not say which graphics card works: {used:?}"));
            return (None, None);
        };
        let own = self.all.iter().position(|c| c == card).and_then(|i| loads[i]);
        let gpu = busiest_engine(&engines, &card.id);
        crate::log_once("gpu first", &format!("load of {} by {by}: busy {gpu:?} or {own:?}, memory {vram:?}; in use: {used:?}", card.id));
        (gpu.or(own), vram)
    }
}

/// One card, asked the way Task Manager does. It needs none of the counters,
/// which are easily damaged, but Microsoft only documents it for drivers.
struct Kernel {
    card: LUID,
    /// How long each engine had run, when last asked.
    ran: Vec<i64>,
    asked: Instant,
}

impl Kernel {
    fn new(card: LUID) -> Kernel {
        let mut k = Kernel { card, ran: Vec::new(), asked: Instant::now() };
        k.load();
        k
    }

    fn ask(&self, what: D3DKMT_QUERYSTATISTICS_TYPE, about: D3DKMT_QUERYSTATISTICS_0) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        let mut q = D3DKMT_QUERYSTATISTICS { Type: what, AdapterLuid: self.card, Anonymous: about, ..Default::default() };
        // It writes the answer into the question.
        unsafe { D3DKMTQueryStatistics(&raw mut q) }.is_ok().then_some(q.QueryResult)
    }

    /// The numbers of memory segments and engines.
    fn parts(&self) -> Option<(u32, u32)> {
        let a = unsafe { self.ask(D3DKMT_QUERYSTATISTICS_ADAPTER, Default::default())?.AdapterInformation };
        Some((a.NbSegments, a.NodeCount))
    }

    /// Bytes in use of the card's own memory.
    fn used(&self) -> Option<u64> {
        let segment = |i: u32| {
            let about = D3DKMT_QUERYSTATISTICS_0 { QuerySegment: D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: i } };
            Some(unsafe { self.ask(D3DKMT_QUERYSTATISTICS_SEGMENT, about)?.SegmentInformation })
        };
        // An aperture is the PC's memory, seen by the card.
        let own = (0..self.parts()?.0).filter_map(segment).filter(|s| s.Aperture == 0);
        Some(own.map(|s| s.BytesResident).sum())
    }

    /// How busy the busiest engine was since this was last asked.
    fn load(&mut self) -> Option<u32> {
        let engine = |i: u32| {
            let about = D3DKMT_QUERYSTATISTICS_0 { QueryNode: D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: i } };
            Some(unsafe { self.ask(D3DKMT_QUERYSTATISTICS_NODE, about)?.NodeInformation.GlobalInformation.RunningTime })
        };
        let ran: Vec<i64> = (0..self.parts()?.1).map_while(engine).collect();
        let busiest = ran.iter().zip(&self.ran).map(|(now, was)| now - was).max();
        // Counted in steps of 100 ns.
        let passed = self.asked.elapsed().as_nanos() as f64 / 100.0;
        self.asked = Instant::now();
        self.ran = ran;
        busiest.and_then(|b| percent(b as f64, passed))
    }
}

impl Drop for Cards {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// What a counter says about each thing it counts, by name.
fn values(c: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let form = PDH_FMT(PDH_FMT_DOUBLE.0 | NOT_CAPPED);
    let (mut bytes, mut count) = (0, 0);
    unsafe { PdhGetFormattedCounterArrayW(c, form, &mut bytes, &mut count, None) };
    // The names are kept behind the list, in the same memory.
    let mut list = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1];
    bytes = size_of_val(&list[..]) as u32;
    if unsafe { PdhGetFormattedCounterArrayW(c, form, &mut bytes, &mut count, Some(list.as_mut_ptr())) } != 0 {
        return Vec::new();
    }
    // Things that just came or went have no valid value.
    let good = list.iter().take(count as usize).filter(|i| i.FmtValue.CStatus <= 1);
    good.filter_map(|i| Some((unsafe { i.szName.to_string() }.ok()?, unsafe { i.FmtValue.Anonymous.doubleValue }))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_make_sense() {
        let a = Instant::now();
        let mut m = Meter::new();
        println!("opening took {:?}", a.elapsed());
        std::thread::sleep(FIRST);
        for _ in 0..3 {
            let a = Instant::now();
            let s = m.read();
            println!("{s:?} took {:?}", a.elapsed());
            assert!(s.cpu.is_some_and(|p| p <= 100) && s.ram.is_some_and(|p| (1..=100).contains(&p)));
            std::thread::sleep(Duration::from_millis(300));
        }
        if let Some(c) = &mut m.cards {
            println!("{:?}, counters {:?} {:?}", c.all, c.engines, c.used);
            println!("{:?}", c.engines.map(values).unwrap_or_default().iter().take(4).collect::<Vec<_>>());
            println!("{:?}", c.used.map(values));
            for k in &mut c.kernel {
                println!("size {}, answer {} at {}", size_of::<D3DKMT_QUERYSTATISTICS>(), size_of::<D3DKMT_QUERYSTATISTICS_RESULT>(), std::mem::offset_of!(D3DKMT_QUERYSTATISTICS, QueryResult));
                let mut said = Vec::new();
                for t in 0..19 {
                    for n in 0..2 {
                        let node = D3DKMT_QUERYSTATISTICS_0 { QueryNode: D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: n } };
                        let mut q = D3DKMT_QUERYSTATISTICS { Type: D3DKMT_QUERYSTATISTICS_TYPE(t), AdapterLuid: k.card, Anonymous: node, ..Default::default() };
                        let r = unsafe { D3DKMTQueryStatistics(&raw mut q) };
                        let words: [u64; 6] = unsafe { std::ptr::read((&raw const q.QueryResult).cast()) };
                        said.push(format!("\n type {t} number {n}: {:x} {words:x?}", r.0));
                    }
                }
                let said = said.concat();
                println!("kernel: parts {:?}, used {:?}, load {:?}, ran {:?}, said {said}", k.parts(), k.used(), k.load(), k.ran);
            }
            // Some of the cards listed have no engines to speak of.
            assert!(c.kernel.iter().any(|k| k.used().is_some()) && c.kernel.iter_mut().any(|k| k.load().is_some()));
        }
    }

    #[test]
    fn it_measures_only_while_wanted() {
        let g = watch();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(g.read(true), Stats::default());
        std::thread::sleep(Duration::from_secs(3));
        assert!(g.read(false).cpu.is_some());
    }
}
