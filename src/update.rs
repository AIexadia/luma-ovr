//! Keeps the app up to date from its releases on GitHub.
//!
//! A new version is downloaded in the background into the folder `update` beside
//! the app and checked. It takes the place of the old one when the app closes, or
//! at once when someone asks for that. Only files that come with the app are ever
//! replaced. Whatever interrupts it, the next start finishes the job.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// By number, which stays when the repository gets another name. Someone who
/// makes their own version of the app puts their own here.
const RELEASES: &str = "https://api.github.com/repositories/1512488807/releases?per_page=30";
pub const EXE: &str = "Luma OVR.exe";
/// The folder inside a release's zip.
const INSIDE: &str = "Luma OVR";
/// Without these it is not the app.
const NEEDED: [&str; 3] = [EXE, "openvr_api.dll", "input/actions.json"];
/// The person's own, and what the app makes. No release may bring these.
const THEIRS: [&str; 8] = ["settings.json", "discord.key", "settings.tmp", "log.txt", "voice", "voice.part", "update", "update.part"];
/// Many times the size of the app.
const LARGEST: u64 = 200 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.trim().split('.').map(|p| p.parse().ok());
        let v = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Version(v))
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo's versions have three numbers")
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// What this version brought.
pub fn own_news() -> &'static str {
    static NEWS: OnceLock<String> = OnceLock::new();
    NEWS.get_or_init(|| {
        let text = include_str!("../CHANGELOG.md").replace('\r', "");
        section(&text, &Version::current().to_string()).unwrap_or_default().into()
    })
}

/// What stands under a second level heading.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let mut parts = text.split("\n## ").map(|p| p.strip_prefix("## ").unwrap_or(p));
    parts.find_map(|p| p.split_once('\n').filter(|(h, _)| h.trim() == heading)).map(|(_, rest)| rest.trim())
}

// Finding a new version.

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

/// A version that can be had.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub version: Version,
    /// What is new since the version that asks.
    pub news: Arc<str>,
    url: String,
    bytes: u64,
    sha256: String,
}

/// The newest release above `current`, from GitHub's list of them.
fn newest(list: &str, current: Version) -> Result<Option<Offer>, serde_json::Error> {
    let mut found: Vec<(Version, String, Asset)> = Vec::new();
    for r in serde_json::from_str::<Vec<Release>>(list)? {
        let Some(version) = r.tag_name.strip_prefix('v').and_then(Version::parse) else { continue };
        if r.draft || r.prerelease || version <= current {
            continue;
        }
        let name = format!("Luma-OVR-{version}.zip");
        let good = |a: &Asset| a.name == name && a.size < LARGEST && a.browser_download_url.starts_with("https://github.com/");
        let Some(mut asset) = r.assets.into_iter().find(good) else { continue };
        // GitHub's own fingerprint of the file.
        asset.digest = asset.digest.and_then(|d| Some(d.strip_prefix("sha256:")?.to_lowercase())).filter(|d| d.len() == 64);
        let body = r.body.unwrap_or_default().replace('\r', "");
        found.push((version, section(&body, "What's new").unwrap_or_default().into(), asset));
    }
    found.retain(|f| f.2.digest.is_some());
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    let news = match &found[..] {
        [(_, one, _)] => one.clone(),
        all => all.iter().map(|(v, news, _)| format!("### {v}\n\n{news}")).collect::<Vec<_>>().join("\n\n"),
    };
    Ok(found.into_iter().next().map(|(version, _, a)| Offer {
        version,
        news: news.into(),
        url: a.browser_download_url,
        bytes: a.size,
        sha256: a.digest.unwrap_or_default(),
    }))
}

impl Offer {
    /// For previews and tests.
    pub fn example() -> Offer {
        let news = "- **Updates:** new versions of Luma OVR now come by themselves and go in when you close it. Press **Updates** in the dashboard tab to see what changed, or to switch that off.\n\
            - **Something else:** a second thing that is new, described at some length so that it takes more than a single line on the page.\n\
            - **Pictures:** a third one.\n- **Keyboard:** a fourth one.\n- **Themes:** a fifth one.\n- **Zoom:** a sixth one.\n- **Layouts:** a seventh one.";
        Offer { version: Version([1, 2, 0]), news: news.into(), url: String::new(), bytes: 0, sha256: String::new() }
    }
}

// Getting it ready.

fn part(app: &Path) -> PathBuf {
    app.join("update.part")
}

fn place(app: &Path) -> PathBuf {
    app.join("update")
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Where a file of the zip goes, seen from the app's folder. None if it has no
/// business there.
fn inside(name: &str) -> Option<PathBuf> {
    if name.contains(['\\', ':']) {
        return None;
    }
    let path = Path::new(name).strip_prefix(INSIDE).ok()?;
    let mut parts = path.components();
    let Some(Component::Normal(first)) = parts.next() else { return None };
    let theirs = THEIRS.iter().any(|t| first.eq_ignore_ascii_case(t));
    (!theirs && parts.all(|p| matches!(p, Component::Normal(_)))).then(|| path.into())
}

/// Lays out a downloaded zip in `to`.
fn unpack(zip: &[u8], version: Version, to: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(to);
    let new = to.join("new");
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zip))?;
    for i in 0..archive.len() {
        let file = archive.by_index(i)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().to_string();
        let Some(path) = inside(&name) else {
            return Err(io::Error::other(format!("{name} does not belong in a release")));
        };
        let path = new.join(path);
        fs::create_dir_all(path.parent().unwrap_or(&new))?;
        let mut out = fs::File::create(path)?;
        io::copy(&mut file.take(LARGEST), &mut out)?;
        // On the disk for sure before anything is replaced.
        out.sync_all()?;
    }
    if let Some(f) = NEEDED.iter().find(|f| !new.join(f).is_file()) {
        return Err(io::Error::other(format!("{f} is missing from the release")));
    }
    fs::write(to.join("version"), version.to_string())
}

/// Every file below a folder, the app itself last: until it is replaced, what
/// starts is the old version, which then finishes the job.
fn files(folder: &Path) -> Vec<PathBuf> {
    fn walk(top: &Path, at: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(at).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(top, &path, out);
            } else if let Ok(p) = path.strip_prefix(top) {
                out.push(p.into());
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, folder, &mut out);
    out.sort_by_key(|p| (p == Path::new(EXE), p.clone()));
    out
}

/// The version that waits to be put in place.
fn staged(app: &Path) -> Option<Version> {
    let version = Version::parse(&fs::read_to_string(place(app).join("version")).ok()?)?;
    (!files(&place(app).join("new")).is_empty()).then_some(version)
}

// Putting it in place.

/// Virus scanners hold new files for a moment.
fn shift(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(e) if tries < 10 && e.kind() != io::ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// Swaps the new files in and keeps the old ones in `update/old`: Windows does
/// not let a running program be deleted, but it may be renamed. Goes on where an
/// interrupted one stopped. If a file cannot be replaced, all go back.
fn install(app: &Path) -> io::Result<()> {
    let (new, old) = (place(app).join("new"), place(app).join("old"));
    let mut added = Vec::new();
    for f in files(&new) {
        let (at, keep) = (app.join(&f), old.join(&f));
        let had = keep.exists() || at.exists();
        let away = if at.exists() && !keep.exists() { shift(&at, &keep) } else { Ok(()) };
        if let Err(e) = away.and_then(|()| shift(&new.join(&f), &at)) {
            for f in &added {
                let _ = shift(&app.join(f), &new.join(f));
            }
            // The app itself first: it matters most.
            for f in files(&old).iter().rev() {
                let at = app.join(f);
                if at.exists() && !new.join(f).exists() {
                    let _ = shift(&at, &new.join(f));
                }
                let _ = shift(&old.join(f), &at);
            }
            return Err(io::Error::new(e.kind(), format!("{}: {e}", f.display())));
        }
        if !had {
            added.push(f);
        }
    }
    let _ = fs::remove_dir_all(&new);
    Ok(())
}

/// Deletes what an update leaves behind. The old version can only go once it
/// has stopped running, so this may take a second try.
pub fn tidy(app: &Path) {
    let _ = fs::remove_dir_all(part(app));
    if staged(app).is_none() {
        let _ = fs::remove_dir_all(place(app));
    }
}

/// What a start has to do about updates.
#[derive(Debug, PartialEq)]
pub enum Start {
    Nothing,
    /// This is the first start of a new version.
    Updated,
    /// A new version was put in place just now. Start that one instead.
    Again,
    /// There is one, but it could not be put in place.
    Trouble(String),
}

/// To be called first thing. Finishes what was interrupted. `auto` is whether
/// the person wants updates without asking.
pub fn start(app: &Path, current: Version, auto: bool) -> Start {
    let old = !files(&place(app).join("old")).is_empty();
    let Some(version) = staged(app) else {
        tidy(app);
        return if old { Start::Updated } else { Start::Nothing };
    };
    // Someone has put a newer one here by hand, or wants no updates. One that
    // is half in place has to be finished, though.
    if version <= current || !(auto || old) {
        let _ = fs::remove_dir_all(place(app));
        return Start::Nothing;
    }
    match install(app) {
        Ok(()) => Start::Again,
        Err(e) => Start::Trouble(e.to_string()),
    }
}

// Between the app and the thread that does the work.

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    Looking,
    Newest,
    /// There is one, and it waits for a yes.
    Found,
    /// In percent.
    Fetching(u32),
    /// It goes in place when the app closes.
    Ready,
    Failed(&'static str),
}

/// How things stand, for the page about updates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub phase: Phase,
    pub offer: Option<Offer>,
    /// The app is new since the last start, and nobody has read what changed.
    pub updated: bool,
    /// The last try to put it in place did not work.
    pub trouble: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Look,
    /// Get it, even with automatic updates off.
    Get,
}

#[derive(Default)]
struct Inner {
    now: Now,
    wish: Option<Wish>,
    /// Restart as soon as it is ready.
    restart: bool,
    closed: bool,
}

#[derive(Default)]
pub struct Updates {
    auto: AtomicBool,
    inner: Mutex<Inner>,
    bell: Condvar,
}

pub type SharedUpdates = Arc<Updates>;

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn now(&self) -> Now {
        self.lock().now.clone()
    }

    pub fn change(&self, f: impl FnOnce(&mut Now)) {
        f(&mut self.lock().now);
    }

    pub fn auto(&self) -> bool {
        self.auto.load(Ordering::Relaxed)
    }

    pub fn set_auto(&self, on: bool) {
        self.auto.store(on, Ordering::Relaxed);
    }

    pub fn ask(&self, wish: Wish) {
        self.lock().wish = Some(wish);
        self.bell.notify_all();
    }

    /// Someone wants the new version now, whatever it takes.
    pub fn get_now(&self) {
        let mut i = self.lock();
        i.restart = true;
        if i.now.phase != Phase::Ready {
            i.wish = Some(Wish::Get);
            self.bell.notify_all();
        }
    }

    /// The app should close to let the new version in.
    pub fn restart_due(&self) -> bool {
        let i = self.lock();
        i.restart && i.now.phase == Phase::Ready
    }

    /// Sleeps until someone wants something, or the time is up.
    pub fn wait(&self, most: Duration) -> Option<Wish> {
        let waited = self.bell.wait_timeout_while(self.lock(), most, |i| i.wish.is_none());
        waited.unwrap_or_else(|e| e.into_inner()).0.wish.take()
    }

    fn phase(&self, p: Phase) {
        self.change(|n| n.phase = p);
    }

    /// Looks for a new version, and gets it if that is wanted. `open` starts a
    /// download. Says in full what went wrong, for the log.
    pub fn look<R: Read>(&self, app: &Path, current: Version, wish: Option<Wish>, open: impl Fn(&str) -> io::Result<R>) -> Result<(), String> {
        let done = self.try_look(app, current, wish, open);
        if let Err((short, _)) = &done {
            let mut i = self.lock();
            i.now.phase = Phase::Failed(short);
            i.restart = false;
        }
        done.map_err(|(_, full)| full)
    }

    fn try_look<R: Read>(&self, app: &Path, current: Version, wish: Option<Wish>, open: impl Fn(&str) -> io::Result<R>) -> Result<(), (&'static str, String)> {
        let away = |e: io::Error| ("GitHub could not be reached.", format!("releases: {e}"));
        self.phase(Phase::Looking);
        let mut list = String::new();
        open(RELEASES).map_err(away)?.take(8 << 20).read_to_string(&mut list).map_err(away)?;
        let offer = newest(&list, current).map_err(|e| away(e.into()))?;
        self.change(|n| n.offer = offer.clone());
        let Some(offer) = offer else {
            // One that was taken back is not wanted any more.
            self.unless_closed(|| gone(fs::remove_dir_all(place(app)))).map_err(|e| ("An old download could not be deleted.", e.to_string()))?;
            self.phase(Phase::Newest);
            return Ok(());
        };
        if staged(app) == Some(offer.version) {
            self.phase(Phase::Ready);
            return Ok(());
        }
        if !self.auto() && wish != Some(Wish::Get) {
            self.phase(Phase::Found);
            return Ok(());
        }
        let zip = self.download(&offer, open)?;
        let kept = unpack(&zip, offer.version, &part(app)).and_then(|()| {
            self.unless_closed(|| {
                gone(fs::remove_dir_all(place(app)))?;
                shift(&part(app), &place(app))
            })
        });
        if let Err(e) = kept {
            let _ = fs::remove_dir_all(part(app));
            return Err(("The update could not be saved in the app's folder.", e.to_string()));
        }
        self.phase(Phase::Ready);
        Ok(())
    }

    fn download<R: Read>(&self, offer: &Offer, open: impl Fn(&str) -> io::Result<R>) -> Result<Vec<u8>, (&'static str, String)> {
        let broke = |e: io::Error| ("The download stopped.", format!("{}: {e}", offer.url));
        self.phase(Phase::Fetching(0));
        let mut from = open(&offer.url).map_err(broke)?.take(offer.bytes + 1);
        let (mut zip, mut some) = (Vec::with_capacity(offer.bytes as usize), [0; 32 << 10]);
        loop {
            let n = from.read(&mut some).map_err(broke)?;
            if n == 0 {
                break;
            }
            zip.extend_from_slice(&some[..n]);
            // In steps, as each one is a new picture of the page.
            self.phase(Phase::Fetching((zip.len() as u64 * 10 / offer.bytes.max(1)).min(10) as u32 * 10));
        }
        let print: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
        if print != offer.sha256 {
            return Err(("The download was damaged, so it was thrown away.", format!("{} arrived as {print}", offer.url)));
        }
        Ok(zip)
    }

    fn unless_closed(&self, f: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let i = self.lock();
        if i.closed { Err(io::Error::other("the app is closing")) } else { f() }
    }

    /// The last thing the app does: puts a new version in place, if there is one
    /// and it is wanted. Returns whether to start the app again.
    pub fn finish(&self, app: &Path) -> (bool, io::Result<Option<Version>>) {
        let restart = {
            let mut i = self.lock();
            i.closed = true;
            i.restart
        };
        let done = match staged(app) {
            Some(v) if restart || self.auto() => install(app).map(|()| Some(v)),
            Some(_) => gone(fs::remove_dir_all(place(app))).map(|()| None),
            None => Ok(None),
        };
        (restart, done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const NOW: Version = Version([0, 7, 0]);
    const NEXT: Version = Version([0, 8, 0]);
    const ZIP: &str = "https://github.com/x/y/Luma-OVR-0.8.0.zip";

    /// An app's folder, with things of the person's in it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let app = std::env::temp_dir().join(format!("luma-ovr-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&app);
            let f = Folder(app);
            for (name, text) in [(EXE, "exe 7"), ("openvr_api.dll", "dll 7"), ("input/actions.json", "actions 7"), ("licenses/a.txt", "a")] {
                f.write(name, text);
            }
            for name in ["settings.json", "voice/model", "log.txt", "note.txt"] {
                f.write(name, "mine");
            }
            f
        }
        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap_or_default()
        }
        /// "7" or "8" if everything is of that version, and the person's things
        /// are as they were.
        fn version(&self) -> String {
            for name in ["settings.json", "voice/model", "log.txt", "note.txt"] {
                assert_eq!(self.read(name), "mine", "{name}");
            }
            assert_eq!(self.read("licenses/a.txt"), "a");
            let all = [EXE, "openvr_api.dll", "input/actions.json"].map(|n| self.read(n).split(' ').next_back().unwrap().to_string());
            assert!(all.iter().all(|v| *v == all[0]), "{all:?}");
            assert_eq!(self.0.join("licenses/new.txt").exists(), all[0] == "8");
            all[0].clone()
        }
        fn has_leftovers(&self) -> bool {
            place(&self.0).exists() || part(&self.0).exists()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    const GOOD: [(&str, &str); 4] = [
        ("Luma OVR/Luma OVR.exe", "exe 8"),
        ("Luma OVR/openvr_api.dll", "dll 8"),
        ("Luma OVR/input/actions.json", "actions 8"),
        ("Luma OVR/licenses/new.txt", "new"),
    ];

    fn good_zip() -> Vec<u8> {
        zip_of(&GOOD)
    }

    fn release(tag: &str, zip: &[u8], more: serde_json::Value) -> serde_json::Value {
        let print: String = Sha256::digest(zip).iter().map(|b| format!("{b:02x}")).collect();
        let version = tag.trim_start_matches('v');
        let mut r = serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "body": format!("## What's new\r\n\r\n- **{version}:** better\r\n\r\n## How to use it\r\n\r\nDownload"),
            "assets": [{ "name": format!("Luma-OVR-{version}.zip"), "size": zip.len(), "digest": format!("sha256:{print}"),
                "browser_download_url": format!("https://github.com/x/y/Luma-OVR-{version}.zip") }],
        });
        r.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        r
    }

    /// A pretend GitHub with one release, whose file is `sent`.
    fn web(zip: &[u8], sent: &[u8]) -> impl Fn(&str) -> io::Result<io::Cursor<Vec<u8>>> {
        let (list, sent) = (serde_json::json!([release("v0.8.0", zip, serde_json::json!({}))]).to_string(), sent.to_vec());
        move |url| match url {
            RELEASES => Ok(io::Cursor::new(list.clone().into_bytes())),
            ZIP => Ok(io::Cursor::new(sent.clone())),
            _ => Err(io::Error::other("no such page")),
        }
    }

    fn updates(auto: bool) -> Updates {
        let u = Updates::default();
        u.set_auto(auto);
        u
    }

    #[test]
    fn only_real_and_newer_releases_count() {
        let list = |r: Vec<serde_json::Value>| serde_json::Value::from(r).to_string();
        let none = || serde_json::json!({});
        let all = list(vec![
            release("test-build", b"x", none()),
            release("v0.9.0", b"x", serde_json::json!({ "draft": true })),
            release("v0.9.1", b"x", serde_json::json!({ "prerelease": true })),
            release("v0.9.2", b"x", serde_json::json!({ "assets": [] })),
            release("v0.7.0", b"x", none()),
            release("v0.7.9", b"x", none()),
            release("v0.7.10", b"x", none()),
        ]);
        let o = newest(&all, NOW).unwrap().unwrap();
        assert_eq!(o.version, Version([0, 7, 10]));
        assert_eq!(&*o.news, "### 0.7.10\n\n- **0.7.10:** better\n\n### 0.7.9\n\n- **0.7.9:** better");
        // A copy that is newer than every release stays.
        assert_eq!(newest(&all, NEXT).unwrap(), None);
        assert_eq!(&*newest(&all, Version([0, 7, 9])).unwrap().unwrap().news, "- **0.7.10:** better");
        assert!(newest("{\"message\": \"rate limit\"}", NOW).is_err());
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "a"] {
            assert_eq!(Version::parse(bad), None);
        }
    }

    #[test]
    fn arrives_in_the_background_and_goes_in_place_at_the_end() {
        let f = Folder::new("all");
        let (zip, u) = (good_zip(), updates(true));
        u.look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
        assert_eq!((u.now().phase, u.now().offer.unwrap().version), (Phase::Ready, NEXT));
        assert_eq!(f.version(), "7", "nothing changes while the app runs");
        // Looking again does not fetch it again.
        u.look(&f.0, NOW, None, web(&zip, b"")).unwrap();
        assert!(!u.restart_due());
        let (again, done) = u.finish(&f.0);
        assert_eq!((again, done.unwrap()), (false, Some(NEXT)));
        assert_eq!(f.version(), "8");
        assert_eq!(start(&f.0, NEXT, true), Start::Updated);
        assert!(!f.has_leftovers());
        assert_eq!(start(&f.0, NEXT, true), Start::Nothing);
    }

    #[test]
    fn asks_first_when_automatic_updates_are_off() {
        let f = Folder::new("off");
        let (zip, u) = (good_zip(), updates(false));
        u.look(&f.0, NOW, Some(Wish::Look), web(&zip, &zip)).unwrap();
        assert_eq!(u.now().phase, Phase::Found);
        assert!(!f.has_leftovers());
        u.get_now();
        assert!(!u.restart_due());
        let wish = u.wait(Duration::ZERO);
        assert_eq!(wish, Some(Wish::Get));
        u.look(&f.0, NOW, wish, web(&zip, &zip)).unwrap();
        assert!(u.restart_due());
        assert!(u.finish(&f.0).0);
        assert_eq!(f.version(), "8");
    }

    #[test]
    fn switching_it_off_drops_what_was_waiting() {
        let f = Folder::new("dropped");
        let zip = good_zip();
        for restarted in [false, true] {
            let u = updates(true);
            u.look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
            u.set_auto(false);
            if restarted {
                assert_eq!(start(&f.0, NOW, false), Start::Nothing);
            } else {
                assert_eq!(u.finish(&f.0).1.unwrap(), None);
            }
            assert_eq!(f.version(), "7");
            assert!(!f.has_leftovers());
        }
    }

    #[test]
    fn a_bad_download_changes_nothing_and_leaves_nothing() {
        let f = Folder::new("bad");
        let zip = good_zip();
        let mut flipped = zip.clone();
        flipped[40] ^= 1;
        let foreign = zip_of(&[("Luma OVR/Luma OVR.exe", "exe 8"), ("Luma OVR/settings.json", "yours")]);
        let short = zip_of(&[("Luma OVR/Luma OVR.exe", "exe 8")]);
        let longer = [&zip[..], b"more"].concat();
        for (promised, sent) in [(&zip, &zip[..zip.len() / 2]), (&zip, &flipped), (&zip, &longer), (&zip, b""), (&foreign, &foreign), (&short, &short)] {
            let u = updates(true);
            u.get_now();
            assert!(u.look(&f.0, NOW, Some(Wish::Get), web(promised, sent)).is_err());
            assert!(matches!(u.now().phase, Phase::Failed(_)) && !u.restart_due());
            let (again, done) = u.finish(&f.0);
            assert_eq!((again, done.unwrap()), (false, None));
            assert_eq!(f.version(), "7");
            assert!(!f.has_leftovers());
        }
        // No internet at all.
        let u = updates(true);
        let offline = |_: &str| -> io::Result<io::Empty> { Err(io::Error::other("offline")) };
        assert!(u.look(&f.0, NOW, None, offline).is_err());
        assert_eq!(f.version(), "7");
    }

    #[test]
    fn names_that_reach_elsewhere_are_refused() {
        for bad in ["x.txt", "Luma OVR/../x", "Luma OVR/a/../../x", "/x", "Luma OVR/C:/x", "Luma OVR\\..\\x", "Luma OVR/Voice/x", "Luma OVR/LOG.txt", "Luma OVR"] {
            assert_eq!(inside(bad), None, "{bad}");
        }
        assert_eq!(inside("Luma OVR/input/a.json"), Some("input/a.json".into()));
    }

    #[test]
    fn finishes_at_the_next_start_wherever_it_was_interrupted() {
        let zip = good_zip();
        // Every rename is a place to be interrupted: three files swapped with
        // two each, and a new one with one.
        for steps in 0..=7 {
            let f = Folder::new(&format!("cut-{steps}"));
            updates(true).look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
            let (new, old) = (place(&f.0).join("new"), place(&f.0).join("old"));
            let mut moves = Vec::new();
            for p in files(&new) {
                if f.0.join(&p).exists() {
                    moves.push((f.0.join(&p), old.join(&p)));
                }
                moves.push((new.join(&p), f.0.join(&p)));
            }
            assert_eq!(moves.len(), 7);
            assert!(moves[5].0.ends_with(EXE), "the app goes last");
            moves.iter().take(steps).for_each(|(a, b)| shift(a, b).unwrap());
            // Nothing can start in the instant without an exe, but should
            // someone put the old one back, it goes on too.
            let current = if steps == 7 { NEXT } else { NOW };
            // Even with updates off, half of one is not left.
            let did = start(&f.0, current, steps == 0);
            assert_eq!(did, if steps == 7 { Start::Updated } else { Start::Again }, "{steps}");
            assert_eq!(f.version(), "8", "{steps}");
            assert_ne!(start(&f.0, NEXT, true), Start::Again);
            assert!(!f.has_leftovers(), "{steps}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_replaced_brings_the_old_version_back() {
        let f = Folder::new("stuck");
        // A file stands where the new version needs a folder.
        f.write("stuck", "mine");
        let more = [("Luma OVR/stuck/x.txt", "x")];
        let zip = zip_of(&[&GOOD[..], &more[..]].concat());
        let u = updates(true);
        u.look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
        assert!(u.finish(&f.0).1.is_err());
        assert_eq!((f.version(), f.read("stuck")), ("7".into(), "mine".into()));
        assert!(matches!(start(&f.0, NOW, true), Start::Trouble(_)));
        assert_eq!(f.version(), "7");
        // Once the way is free, it still works.
        fs::remove_file(f.0.join("stuck")).unwrap();
        assert_eq!(start(&f.0, NOW, true), Start::Again);
        assert_eq!(f.version(), "8");
    }

    #[test]
    fn a_newer_copy_put_there_by_hand_stays() {
        let f = Folder::new("hand");
        let zip = good_zip();
        updates(true).look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
        assert_eq!(start(&f.0, Version([0, 9, 0]), true), Start::Nothing);
        assert_eq!(f.version(), "7");
        assert!(!f.has_leftovers());
    }

    #[test]
    fn a_release_that_was_taken_back_is_not_installed() {
        let f = Folder::new("back");
        let (zip, u) = (good_zip(), updates(true));
        u.look(&f.0, NOW, None, web(&zip, &zip)).unwrap();
        u.look(&f.0, NOW, None, |_: &str| Ok(&b"[]"[..])).unwrap();
        assert_eq!((u.now().phase, u.finish(&f.0).1.unwrap()), (Phase::Newest, None));
        assert!(!f.has_leftovers());
    }

    #[test]
    fn this_version_has_news() {
        assert!(own_news().starts_with("- **"));
    }
}
