//! Reads notifications from Windows' own list: Discord's, and those of other
//! apps the person chose. The words of the rest are never looked at. Discord
//! itself is never touched, and no Discord account or token is involved.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use luma_ovr::messages::{is_discord, sender, Access, Inbox, Message, SharedInbox};
use luma_ovr::wrist::Clock;
use windows::core::{Result, PCWSTR};
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_ITIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Status};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// Windows announces new notifications only to installed apps, so an unzipped
/// one has to look. Discord can withdraw a notification within seconds.
const EVERY: Duration = Duration::from_millis(500);

/// Starts looking in the background, for as long as someone holds the inbox.
pub fn watch() -> SharedInbox {
    let inbox = SharedInbox::default();
    let theirs = std::sync::Arc::downgrade(&inbox);
    let spawned = std::thread::Builder::new().name("notifications".into()).spawn(move || {
        let mut listener = None;
        let mut others = HashMap::new();
        while let Some(inbox) = theirs.upgrade() {
            let access = look(&mut listener, &mut others, &inbox).unwrap_or_else(|e| {
                crate::log_once("discord", &format!("notifications could not be read: {}", e.code()));
                listener = None;
                Access::Unavailable
            });
            let asked = inbox.lock().is_ok_and(|mut b| {
                b.access = access;
                std::mem::take(&mut b.open_settings)
            });
            drop(inbox);
            if asked && std::process::Command::new("explorer.exe").arg("ms-settings:privacy-notifications").spawn().is_err() {
                crate::log_once("privacy", "Windows' settings could not be opened");
            }
            // Windows may be asked again later: access can be switched on any time.
            std::thread::sleep(if access == Access::Ready { EVERY } else { Duration::from_secs(1) });
        }
    });
    if spawned.is_err() {
        if let Ok(mut b) = inbox.lock() {
            b.access = Access::Unavailable;
        }
    }
    inbox
}

/// `others` are those nobody wants, with their app. Asking again who sent them
/// is slow.
fn look(kept: &mut Option<UserNotificationListener>, others: &mut HashMap<(u32, SystemTime), String>, inbox: &SharedInbox) -> Result<Access> {
    let listener = match kept {
        Some(l) => l.clone(),
        None => kept.insert(UserNotificationListener::Current()?).clone(),
    };
    let mut status = listener.GetAccessStatus()?;
    if status == Status::Unspecified {
        status = listener.RequestAccessAsync()?.join()?;
    }
    if status != Status::Allowed {
        return Ok(Access::Denied);
    }
    let list = listener.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut new = Vec::new();
    let mut still = HashMap::new();
    for n in &list {
        // One odd notification must not hide the others.
        let Ok((id, at)) = stamp(&n) else { continue };
        if inbox.lock().is_ok_and(|b| b.knows(id, at)) {
            continue;
        }
        let fresh = !others.contains_key(&(id, at));
        // If Windows cannot say, it is asked again next time.
        let Some(app) = others.remove(&(id, at)).or_else(|| app_name(&n).ok()) else { continue };
        let Ok((wanted, covered)) = inbox.lock().map(|mut b| {
            if !b.apps.contains(&app) {
                b.apps.insert(app.clone());
            }
            // Discord itself should tell about these.
            let covered = is_discord(&app) && b.covers(at);
            (b.choice.wants(&app) && !covered, covered && b.choice.wants(&app))
        }) else {
            continue;
        };
        if covered && fresh {
            // But it is read now, as it may be gone from Windows' list soon.
            match (words(&n), inbox.lock()) {
                (Ok((title, text)), Ok(mut b)) => b.hold(Message { id, from: sender(&title), app: app.clone(), text, at, chat: 0 }, Instant::now()),
                // Another try next time.
                _ => continue,
            }
        }
        if !wanted {
            still.insert((id, at), app);
            continue;
        }
        let read = words(&n);
        if is_discord(&app) {
            match &read {
                Ok(_) => crate::direct::note("Discord notified"),
                // It is tried again and again.
                Err(e) => crate::log_once("unread", &format!("a notification from Discord could not be read: {}", e.code())),
            }
        }
        if let Ok((title, text)) = read {
            let from = if is_discord(&app) { sender(&title) } else { title };
            new.push(Message { id, from, app, text, at, chat: 0 });
        }
    }
    *others = still;
    if let Ok(mut b) = inbox.lock() {
        let b: &mut Inbox = &mut b;
        b.add(new);
        if b.release(Instant::now()) > 0 {
            crate::direct::note("Windows had a message that Discord did not tell about");
        }
    }
    Ok(Access::Ready)
}

fn stamp(n: &UserNotification) -> Result<(u32, SystemTime)> {
    // Windows counts in 100 ns steps from the year 1601.
    let ticks = n.CreationTime()?.UniversalTime - 116_444_736_000_000_000;
    let at = SystemTime::UNIX_EPOCH + Duration::from_nanos(ticks.max(0) as u64 * 100);
    Ok((n.Id()?, at))
}

fn app_name(n: &UserNotification) -> Result<String> {
    Ok(n.AppInfo()?.DisplayInfo()?.DisplayName()?.to_string())
}

/// The title, then everything else on one line.
fn words(n: &UserNotification) -> Result<(String, String)> {
    let binding = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let mut lines = Vec::new();
    for t in &binding.GetTextElements()? {
        lines.push(t.Text()?.to_string());
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    let text = lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    Ok((title, text))
}

/// The PC's own clock, written the way its Windows is set to.
pub fn clock() -> Clock {
    // The same setting the taskbar follows. Asked now and then, not each frame.
    static HOURS24: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let t = unsafe { GetLocalTime() };
    let hours24 = HOURS24.lock().map_or(true, |mut kept| match *kept {
        Some((when, on)) if when.elapsed() < Duration::from_secs(30) => on,
        _ => {
            let mut text = [0u16; 8];
            let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_ITIME, Some(&mut text)) };
            let on = n == 0 || text[0] == b'1' as u16;
            *kept = Some((Instant::now(), on));
            on
        }
    });
    Clock {
        hour: t.wHour as u32,
        minute: t.wMinute as u32,
        weekday: t.wDayOfWeek as usize,
        month: t.wMonth as usize,
        day: t.wDay as u32,
        hours24,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{h, HSTRING};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    #[test]
    fn the_clock_makes_sense() {
        let c = clock();
        assert!(c.hour < 24 && c.minute < 60 && c.weekday < 7 && (1..=12).contains(&c.month) && (1..=31).contains(&c.day));
    }

    /// Sends real notifications from a pretend Discord and another app, and
    /// expects each in the inbox once it is wanted. Ignored because it shows up on the desktop and leaves a registry
    /// entry: `cargo test -- --ignored a_real_notification`.
    #[test]
    #[ignore]
    fn a_real_notification_arrives() {
        let key = |id: &str| format!("HKCU\\Software\\Classes\\AppUserModelId\\{id}");
        let apps = [("LumaOvr.Test.Discord", "Discord test"), ("LumaOvr.Test.Other", "Other test")];
        for (id, name) in apps {
            let ok = std::process::Command::new("reg").args(["add", &key(id), "/v", "DisplayName", "/d", name, "/f"]).status();
            assert!(ok.unwrap().success());
        }
        println!("status at first: {:?}", UserNotificationListener::Current().unwrap().GetAccessStatus());
        let inbox = watch();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(250));
            if inbox.lock().unwrap().access != Access::Starting {
                break;
            }
        }
        println!("access: {:?}", inbox.lock().unwrap().access);
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(h!("<toast><visual><binding template='ToastGeneric'><text>Jules (#vr-night, Text Channels)</text><text>we moved to the rooftop map</text></binding></visual></toast>")).unwrap();
        for (id, _) in apps {
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id)).unwrap();
            println!("sending allowed: {:?}", notifier.Setting());
            notifier.Show(&ToastNotification::CreateToastNotification(&xml).unwrap()).unwrap();
        }
        std::thread::sleep(Duration::from_secs(4));
        let listener = UserNotificationListener::Current().unwrap();
        println!("status {:?}", listener.GetAccessStatus());
        let all = listener.GetNotificationsAsync(NotificationKinds::Toast).unwrap().join().unwrap();
        println!("Windows lists {:?}: {:?}", all.Size(), all.into_iter().map(|n| (app_name(&n), words(&n))).collect::<Vec<_>>());
        let b = inbox.lock().unwrap().clone();
        println!("{b:?}");
        inbox.lock().unwrap().choose(luma_ovr::messages::Choice { all: true, ..Default::default() });
        std::thread::sleep(Duration::from_secs(2));
        let all = inbox.lock().unwrap().clone();
        for (id, _) in apps {
            let _ = std::process::Command::new("reg").args(["delete", &key(id), "/f"]).status();
        }
        assert!(b.apps.contains("Other test"), "seen, but not read");
        let other = all.messages.iter().find(|m| m.app == "Other test").expect("it is listed once wanted");
        assert_eq!((other.from.as_str(), all.arrived), ("Jules (#vr-night, Text Channels)", 1));
        assert_eq!((b.arrived, b.messages.len()), (1, 1));
        assert_eq!(b.messages[0].from, "Jules in #vr-night");
        assert_eq!(b.messages[0].text, "we moved to the rooftop map");
    }
}
