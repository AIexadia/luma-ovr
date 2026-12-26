//! Discord messages as the wrist menu shows them. Nothing here is ever written
//! to disk or to the log.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Older messages are forgotten.
const KEEP: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// Windows' number for the notification.
    pub id: u32,
    /// Who wrote, and where: "Jules in #vr-night".
    pub from: String,
    pub text: String,
    pub at: SystemTime,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Access {
    #[default]
    Starting,
    Ready,
    /// Switched off in Windows' privacy settings.
    Denied,
    /// This Windows cannot share notifications.
    Unavailable,
}

/// The messages seen since the app started, newest first.
#[derive(Clone, Debug, Default)]
pub struct Inbox {
    pub access: Access,
    pub messages: VecDeque<Message>,
    /// Goes up with every message that arrives while the app runs.
    pub arrived: u64,
    /// Set to have Windows' page for notification access opened on the desktop.
    pub open_settings: bool,
    started: bool,
}

/// Shared between the thread that asks Windows and the wrist menu.
pub type SharedInbox = Arc<Mutex<Inbox>>;

impl Inbox {
    pub fn knows(&self, id: u32, at: SystemTime) -> bool {
        self.messages.iter().any(|m| m.id == id && m.at == at)
    }

    /// Takes the new messages of one look at Windows' list. Messages stay after
    /// Windows drops them, because Discord withdraws its notifications quickly.
    pub fn add(&mut self, mut new: Vec<Message>) {
        new.sort_by_key(|m| m.at);
        for m in new {
            if self.knows(m.id, m.at) {
                continue;
            }
            // What was waiting before the app started is not news.
            self.arrived += self.started as u64;
            self.messages.push_front(m);
        }
        self.messages.truncate(KEEP);
        self.started = true;
    }
}

/// Discord titles server messages "Jules (#vr-night, Text Channels)".
pub fn sender(title: &str) -> String {
    let title = title.trim();
    if let Some((name, rest)) = title.strip_suffix(')').and_then(|t| t.rsplit_once(" (#")) {
        let channel = rest.split(", ").next().unwrap_or(rest);
        return format!("{name} in #{channel}");
    }
    title.to_string()
}

/// "now", "4 min", "2 h", "3 d".
pub fn age(at: SystemTime, now: SystemTime) -> String {
    let minutes = now.duration_since(at).unwrap_or(Duration::ZERO).as_secs() / 60;
    match minutes {
        0 => "now".into(),
        1..=59 => format!("{minutes} min"),
        60..=1439 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: u32, seconds: u64) -> Message {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        Message { id, from: format!("p{id}"), text: String::new(), at }
    }

    #[test]
    fn titles_read_naturally() {
        assert_eq!(sender("Mika"), "Mika");
        assert_eq!(sender("Jules (#vr-night, Text Channels)"), "Jules in #vr-night");
        assert_eq!(sender("Jules (she) (#vr-night)"), "Jules (she) in #vr-night");
        assert_eq!(sender("Ren (Movie group)"), "Ren (Movie group)");
    }

    #[test]
    fn only_messages_after_the_start_are_news() {
        let mut b = Inbox::default();
        b.add(vec![message(2, 20), message(1, 10)]);
        assert_eq!((b.arrived, b.messages[0].id), (0, 2));
        b.add(vec![message(2, 20), message(3, 30)]);
        assert_eq!((b.arrived, b.messages.len(), b.messages[0].id), (1, 3, 3));
        b.add(vec![]);
        assert_eq!(b.messages.len(), 3);
        b.add((10..100).map(|i| message(i, 100 + i as u64)).collect());
        assert_eq!((b.messages.len(), b.messages[0].id), (KEEP, 99));
    }

    #[test]
    fn an_empty_first_look_still_counts_as_the_start() {
        let mut b = Inbox::default();
        b.add(vec![]);
        b.add(vec![message(1, 1)]);
        assert_eq!(b.arrived, 1);
    }

    #[test]
    fn ages_are_short() {
        let t = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert_eq!(age(t(0), t(59)), "now");
        assert_eq!(age(t(0), t(250)), "4 min");
        assert_eq!(age(t(0), t(7300)), "2 h");
        assert_eq!(age(t(0), t(260_000)), "3 d");
        // Clocks can be adjusted.
        assert_eq!(age(t(9), t(0)), "now");
    }
}
