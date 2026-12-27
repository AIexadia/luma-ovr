//! Reads Discord's notifications from Windows' own notification list. Discord
//! itself is never touched, and no Discord account or token is involved.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use vr_overlay::messages::{sender, Access, Inbox, Message, SharedInbox};
use vr_overlay::wrist::Clock;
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
    let spawned = std::thread::Builder::new().name("discord".into()).spawn(move || {
        let mut listener = None;
        while let Some(inbox) = theirs.upgrade() {
            let access = look(&mut listener, &inbox).unwrap_or_else(|e| {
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

fn look(kept: &mut Option<UserNotificationListener>, inbox: &SharedInbox) -> Result<Access> {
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
    for n in &list {
        // One odd notification must not hide the others.
        let Ok((id, at)) = stamp(&n) else { continue };
        if inbox.lock().is_ok_and(|b| b.knows(id, at)) || !is_discord(&n) {
            continue;
        }
        if let Ok((title, text)) = words(&n) {
            new.push(Message { id, from: sender(&title), text, at });
        }
    }
    if let Ok(mut b) = inbox.lock() {
        let b: &mut Inbox = &mut b;
        b.add(new);
    }
    Ok(Access::Ready)
}

fn stamp(n: &UserNotification) -> Result<(u32, SystemTime)> {
    // Windows counts in 100 ns steps from the year 1601.
    let ticks = n.CreationTime()?.UniversalTime - 116_444_736_000_000_000;
    let at = SystemTime::UNIX_EPOCH + Duration::from_nanos(ticks.max(0) as u64 * 100);
    Ok((n.Id()?, at))
}

/// Also true for Discord's PTB and Canary versions.
fn is_discord(n: &UserNotification) -> bool {
    app_name(n).is_ok_and(|name| name.to_lowercase().starts_with("discord"))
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

    #[test]
    #[ignore]
    fn probe() {
        use windows::core::Interface;
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
        use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            // The way Discord's own installer introduces it to Windows.
            let id = "com.squirrel.Discord.Discord";
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(std::env::current_exe().unwrap().as_os_str())).unwrap();
            let store: IPropertyStore = link.cast().unwrap();
            store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(id)).unwrap();
            store.Commit().unwrap();
            let menu = std::env::var("APPDATA").unwrap() + "\\Microsoft\\Windows\\Start Menu\\Programs\\Discord Inc";
            std::fs::create_dir_all(&menu).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(menu + "\\Discord.lnk"), true).unwrap();
            std::thread::sleep(Duration::from_secs(8));
            let listener = UserNotificationListener::Current().unwrap();
            println!("status {:?}", listener.GetAccessStatus());
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id)).unwrap();
            for t in ["ToastText02", "ToastImageAndText02", "ToastText01", "ToastGeneric"] {
                let xml = XmlDocument::new().unwrap();
                xml.LoadXml(&HSTRING::from(format!("<toast><visual><binding template='{t}'><text id='1'>{t}</text><text id='2'>body</text></binding></visual></toast>"))).unwrap();
                println!("show {t}: {:?}", notifier.Show(&ToastNotification::CreateToastNotification(&xml).unwrap()));
                std::thread::sleep(Duration::from_millis(700));
            }
            std::thread::sleep(Duration::from_secs(2));
            for n in listener.GetNotificationsAsync(NotificationKinds::Toast).unwrap().join().unwrap() {
                let aumid = n.AppInfo().and_then(|a| a.AppUserModelId());
                let v = n.Notification().and_then(|n| n.Visual());
                let all = v.and_then(|v| v.Bindings()).map(|b| b.into_iter().map(|b| (b.Template(), b.GetTextElements().map(|t| t.into_iter().map(|t| t.Text()).collect::<Vec<_>>()))).collect::<Vec<_>>());
                println!("NAME {:?} ID {aumid:?} WORDS {:?} BINDINGS {all:?}", app_name(&n), words(&n));
            }
        }
    }

    /// Sends a real notification from a pretend Discord and expects it in the
    /// inbox. Ignored because it shows up on the desktop and leaves a registry
    /// entry: `cargo test -- --ignored a_real_notification`.
    #[test]
    #[ignore]
    fn a_real_notification_arrives() {
        let id = "VrOverlay.Test.Discord";
        let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{id}");
        let ok = std::process::Command::new("reg").args(["add", &key, "/v", "DisplayName", "/d", "Discord test", "/f"]).status();
        assert!(ok.unwrap().success());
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
        let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id)).unwrap();
        println!("sending allowed: {:?}", notifier.Setting());
        notifier.Show(&toast).unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let listener = UserNotificationListener::Current().unwrap();
        println!("status {:?}", listener.GetAccessStatus());
        let all = listener.GetNotificationsAsync(NotificationKinds::Toast).unwrap().join().unwrap();
        println!("Windows lists {:?}: {:?}", all.Size(), all.into_iter().map(|n| (app_name(&n), words(&n))).collect::<Vec<_>>());
        let b = inbox.lock().unwrap();
        println!("{b:?}");
        let _ = std::process::Command::new("reg").args(["delete", &key, "/f"]).status();
        assert_eq!((b.arrived, b.messages.len()), (1, 1));
        assert_eq!(b.messages[0].from, "Jules in #vr-night");
        assert_eq!(b.messages[0].text, "we moved to the rooftop map");
    }
}
