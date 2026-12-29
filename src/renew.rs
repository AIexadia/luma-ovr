//! The thread that looks for new versions of the app. It sleeps nearly always.

use crate::fetch::Download;
use luma_ovr::update::{tidy, SharedUpdates, Version, EXE};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};

/// Not while everything is still starting.
const FIRST: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY: Duration = Duration::from_secs(30 * 60);

pub fn watch(app: &Path, updates: SharedUpdates) {
    let app = app.to_path_buf();
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(move || {
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
        let mut due = Instant::now() + FIRST;
        // The old version may still have been closing when this one started.
        let mut untidy = true;
        loop {
            let wish = updates.wait(due.saturating_duration_since(Instant::now()));
            if std::mem::take(&mut untidy) {
                tidy(&app);
            }
            if wish.is_none() && !updates.auto() {
                due = Instant::now() + EVERY;
                continue;
            }
            let done = updates.look(&app, Version::current(), wish, Download::open);
            due = Instant::now() + if done.is_ok() { EVERY } else { RETRY };
            match (done, updates.now().offer) {
                (Err(e), _) => crate::log(&format!("no update: {e}")),
                (Ok(()), Some(o)) => crate::log(&format!("version {} is out: {:?}", o.version, updates.now().phase)),
                (Ok(()), None) => {}
            }
        }
    });
    if spawned.is_err() {
        crate::log("updates cannot be looked for");
    }
}

/// Starts the app that is in the folder now.
pub fn start_again(app: &Path) -> std::io::Result<()> {
    let mut c = std::process::Command::new(app.join(EXE));
    c.current_dir(app).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_ovr::update::{Phase, Updates, Wish};

    #[test]
    #[ignore = "needs the internet"]
    fn gets_the_newest_release_from_github() {
        let app = std::env::temp_dir().join(format!("luma-ovr-real-update-{}", std::process::id()));
        std::fs::create_dir_all(&app).unwrap();
        let u = Updates::default();
        let clock = Instant::now();
        u.look(&app, Version::parse("0.0.1").unwrap(), Some(Wish::Get), Download::open).unwrap();
        let now = u.now();
        assert_eq!(now.phase, Phase::Ready);
        let offer = now.offer.unwrap();
        println!("got {} in {:?}: {}", offer.version, clock.elapsed(), offer.news);
        u.get_now();
        assert!(u.finish(&app).1.unwrap().is_some() && app.join(EXE).is_file());
        std::fs::remove_dir_all(&app).unwrap();
    }
}
