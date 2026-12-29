//! Discord messages, and what other apps notify about, as the wrist menu shows
//! them. Nothing here is ever written
//! to disk or to the log.

use crate::picture::Grab;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// Older messages are forgotten.
const KEEP: usize = 30;
/// For so long Discord may still tell about a message that Windows has.
const HOLD: Duration = Duration::from_secs(4);
/// The clocks of a message from Discord and from Windows differ by less.
const APART: Duration = Duration::from_secs(20);
/// A reply that Discord could not get by then is not sent anymore.
const TOO_LATE: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// Windows' number for the notification.
    pub id: u32,
    /// The app it is from.
    pub app: String,
    /// Who wrote, and where: "Jules in #vr-night".
    pub from: String,
    pub text: String,
    pub at: SystemTime,
    /// Discord's number for the chat it is in, 0 if not known.
    pub chat: u64,
}

/// A chat to write in, and how to call it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: u64,
    pub name: String,
}

/// A reply on its way.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Post {
    #[default]
    None,
    /// Nobody took it yet.
    Waiting { chat: u64, text: String, picture: bool, since: Instant },
    /// From here on it cannot be called back.
    Sending,
    Sent(&'static str),
    /// The text went without the picture.
    Half(&'static str),
    /// Why not.
    Unsent(&'static str),
}

/// What the keyboard wants from the clipboard for a reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Clip {
    #[default]
    None,
    Wanted,
    /// The picture is not needed anymore.
    Drop,
    Here(Grab),
    /// Why there is nothing.
    Lost(&'static str),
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

/// How it goes with the connection to the Discord app itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Direct {
    #[default]
    Off,
    /// Discord asks the person for permission.
    Asking,
    On,
    /// The Discord app does not run.
    Closed,
    /// Only people invited as testers may use it.
    Refused,
    /// The person said no, or it did not work out.
    Failed,
}

/// Which apps may show their notifications.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    /// Everything, not only Discord.
    pub all: bool,
    /// Apps that differ from that.
    pub picked: BTreeMap<String, bool>,
}

impl Choice {
    pub fn wants(&self, app: &str) -> bool {
        self.picked.get(app).copied().unwrap_or(self.all || is_discord(app))
    }
}

/// Also true for Discord's PTB and Canary versions.
pub fn is_discord(app: &str) -> bool {
    app.to_lowercase().starts_with("discord")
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
    pub choice: Choice,
    /// The connection to the Discord app itself.
    pub direct: Direct,
    /// Whether it should be there. None until the settings were read, which
    /// must not be taken for a no: that gives the permission back.
    pub direct_wanted: Option<bool>,
    /// Discord never told about a private chat yet. It says nothing about one
    /// that is open until it did.
    pub unlearned: bool,
    /// Set to have Discord ask the person for permission.
    pub direct_ask: bool,
    /// Set to have the keyboard write a reply.
    pub reply_to: Option<Chat>,
    pub post: Post,
    pub clip: Clip,
    /// From when to when it told about messages, so that Windows need not.
    told: Option<(SystemTime, SystemTime)>,
    /// What Windows had meanwhile, in case Discord does not tell after all.
    held: Vec<(Message, Instant)>,
    /// Every app that had a notification, wanted or not.
    pub apps: BTreeSet<String>,
    started: bool,
}

/// Shared between the thread that asks Windows and the wrist menu.
pub type SharedInbox = Arc<Mutex<Inbox>>;

impl Inbox {
    /// Discord told about this message itself.
    pub fn tell(&mut self, m: Message) {
        self.apps.insert(m.app.clone());
        if !self.knows(m.id, m.at) && self.choice.wants(&m.app) {
            self.arrived += 1;
            self.messages.push_front(m);
            self.messages.truncate(KEEP);
        }
    }

    /// Where the reply to a message goes. None if it cannot be answered.
    pub fn answers(&self, m: &Message) -> Option<Chat> {
        (self.direct == Direct::On && m.chat != 0).then(|| Chat { id: m.chat, name: m.from.clone() })
    }

    /// Hands a reply over to be sent.
    pub fn send(&mut self, chat: u64, text: String, picture: bool) {
        self.post = if self.direct == Direct::On {
            Post::Waiting { chat, text, picture, since: Instant::now() }
        } else {
            Post::Unsent("Not sent: the Discord app isn't connected right now.")
        };
    }

    /// Takes the reply that is to be sent, if there is one.
    pub fn take_post(&mut self) -> Option<(u64, String, bool)> {
        self.expire();
        if !matches!(self.post, Post::Waiting { .. }) {
            return None;
        }
        let Post::Waiting { chat, text, picture, .. } = std::mem::replace(&mut self.post, Post::Sending) else { return None };
        Some((chat, text, picture))
    }

    fn expire(&mut self) {
        if matches!(&self.post, Post::Waiting { since, .. } if since.elapsed() > TOO_LATE) {
            self.post = Post::Unsent("Not sent: Discord didn't answer. Press Enter to try again.");
        }
    }

    /// How it goes with the reply. The end of it is told once.
    pub fn posted(&mut self) -> Post {
        self.expire();
        match &self.post {
            Post::Sent(_) | Post::Half(_) | Post::Unsent(_) => std::mem::take(&mut self.post),
            other => other.clone(),
        }
    }

    /// Asks for what is on the clipboard.
    pub fn want_clip(&mut self) {
        self.clip = if self.direct == Direct::On { Clip::Wanted } else { Clip::Lost("The Discord app isn't connected right now.") };
    }

    /// What the clipboard gave, told once.
    pub fn clipped(&mut self) -> Clip {
        if matches!(self.clip, Clip::Here(_) | Clip::Lost(_)) { std::mem::take(&mut self.clip) } else { Clip::None }
    }

    /// Calls the reply back, unless it is on its way already.
    pub fn call_back(&mut self) {
        if self.post != Post::Sending {
            self.post = Post::None;
        }
    }

    /// The connection to Discord is there, from now on or still.
    pub fn connected(&mut self, now: SystemTime) {
        self.direct = Direct::On;
        self.told = Some((self.told.map_or(now, |t| t.0), now));
    }

    /// Whether Discord told about messages itself at that time.
    pub fn covers(&self, at: SystemTime) -> bool {
        self.told.is_some_and(|(from, to)| at >= from && (self.direct == Direct::On || at <= to))
    }

    /// Keeps a message that Windows has while Discord should tell about it.
    pub fn hold(&mut self, m: Message, now: Instant) {
        self.held.push((m, now));
    }

    /// Lists what was held if Discord did not tell about it in time. Gives how
    /// many that were. Rather twice than never.
    pub fn release(&mut self, now: Instant) -> usize {
        let due: Vec<_> = self.held.extract_if(.., |(_, since)| now.duration_since(*since) >= HOLD).collect();
        let before = self.arrived;
        for (m, _) in due {
            if !self.told_about(&m) && !self.knows(m.id, m.at) && self.choice.wants(&m.app) {
                self.arrived += 1;
                self.messages.push_front(m);
            }
        }
        self.messages.truncate(KEEP);
        (self.arrived - before) as usize
    }

    /// Whether Discord told about this message of Windows' itself.
    fn told_about(&self, m: &Message) -> bool {
        // The two may differ in emoji and in where they cut a long text.
        let start = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).take(24).collect::<String>();
        let apart = |a: SystemTime, b: SystemTime| a.duration_since(b).or_else(|_| b.duration_since(a)).unwrap_or_default();
        let near = self.messages.iter().filter(|d| d.chat != 0 && apart(d.at, m.at) < APART);
        // Without words, such as a file, the sender and the time have to do.
        near.into_iter().any(|d| start(&d.text) == start(&m.text) || d.from == m.from && apart(d.at, m.at) < Duration::from_secs(3))
    }

    pub fn knows(&self, id: u32, at: SystemTime) -> bool {
        self.messages.iter().any(|m| m.id == id && m.at == at)
    }

    /// Drops the messages of apps that are no longer wanted. What newly wanted
    /// ones had waiting is not news.
    pub fn choose(&mut self, choice: Choice) {
        if choice != self.choice {
            self.messages.retain(|m| choice.wants(&m.app));
            self.choice = choice;
            self.started = false;
        }
    }

    /// Takes the new messages of one look at Windows' list. Messages stay after
    /// Windows drops them, because Discord withdraws its notifications quickly.
    pub fn add(&mut self, mut new: Vec<Message>) {
        new.sort_by_key(|m| m.at);
        for m in new {
            // The choice may have changed since they were read.
            if self.knows(m.id, m.at) || !self.choice.wants(&m.app) {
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
        Message { id, app: "Discord".into(), from: format!("p{id}"), text: String::new(), at, chat: 0 }
    }

    #[test]
    fn titles_read_naturally() {
        assert_eq!(sender("Mika"), "Mika");
        assert_eq!(sender("Jules (#vr-night, Text Channels)"), "Jules in #vr-night");
        assert_eq!(sender("Jules (she) (#vr-night)"), "Jules (she) in #vr-night");
        assert_eq!(sender("Ren (Movie group)"), "Ren (Movie group)");
    }

    #[test]
    fn what_discord_tells_itself_is_not_taken_from_windows_too() {
        let mut b = Inbox::default();
        let time = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert!(!b.covers(time(10)));
        b.connected(time(10));
        b.connected(time(20));
        assert_eq!([5, 15, 25].map(|s| b.covers(time(s))), [false, true, true]);
        b.direct = Direct::Closed;
        assert_eq!([5, 15, 25].map(|s| b.covers(time(s))), [false, true, false]);
        b.tell(message(1, 15));
        b.tell(message(1, 15));
        assert_eq!((b.arrived, b.messages.len()), (1, 1));
    }

    #[test]
    fn a_message_that_only_windows_has_still_shows() {
        let mut b = Inbox::default();
        let (start, second) = (Instant::now(), Duration::from_secs(1));
        b.connected(SystemTime::UNIX_EPOCH);
        let said = |id, text: &str, chat| Message { text: text.into(), chat, ..message(id, 100) };
        b.hold(said(1, "Hi there!", 0), start);
        b.hold(said(2, "nobody told", 0), start);
        assert_eq!(b.release(start + second), 0, "Discord still has a moment");
        b.tell(said(9, "hi there :wave:", 5));
        b.tell(Message { from: "Mika".into(), ..said(8, "Hi there!", 5) });
        assert_eq!(b.release(start + HOLD), 1);
        assert_eq!((b.messages[0].id, b.messages.len(), b.arrived), (2, 3, 3));
        assert_eq!(b.release(start + HOLD * 2), 0);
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
    fn only_chosen_apps_are_listed() {
        let mut b = Inbox::default();
        let steam = |id| Message { app: "Steam".into(), ..message(id, id as u64) };
        b.add(vec![message(1, 1), steam(2)]);
        assert_eq!(b.messages.len(), 1, "only Discord to begin with");
        b.choose(Choice { all: true, ..Choice::default() });
        b.add(vec![steam(2)]);
        assert_eq!((b.messages.len(), b.arrived), (2, 0), "what was waiting does not buzz");
        b.add(vec![steam(3)]);
        assert_eq!((b.messages.len(), b.arrived), (3, 1));
        b.choose(Choice { all: true, picked: [("Steam".to_string(), false)].into() });
        assert_eq!(b.messages.len(), 1);
        b.choose(Choice { all: false, picked: [("Discord".to_string(), false)].into() });
        assert!(b.messages.is_empty());
        assert!(!b.choice.wants("Discord") && b.choice.wants("Discord PTB"));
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
