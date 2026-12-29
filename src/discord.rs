//! Hears about new messages from the Discord app on this PC, over the local
//! connection it offers to other programs. The person allows this once, in
//! Discord. Nothing is sent to Discord except the wish to hear about messages,
//! and to open the chat that the person replies in. The reply itself is typed
//! into Discord as the person would.
//!
//! Discord tells about a message when it would notify, which it never does for
//! the chat that is open. For single chats it can be asked to tell about every
//! message, so the app asks that for each chat that has notified before.

use crate::messages::{sender, Clip, Direct, Message, Post, SharedInbox};
use crate::picture::Grab;
use crate::reply::{same, write, Desk, Report, Typed};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Luma OVR's number at Discord. It is public. There is a secret too, which
/// must never be here, and is not needed.
pub const APP: &str = "1587396592820813836";
/// One of the addresses listed for the app at Discord. Nothing runs there.
const ADDRESS: &str = "http://localhost";
const SCOPES: [&str; 3] = ["rpc", "rpc.notifications.read", "messages.read"];

const HELLO: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Longer ones are a mistake.
const LONGEST: usize = 16 << 20;

const DAY: u64 = 24 * 60 * 60;
/// Chats without a message for so long are forgotten.
const FORGET: u64 = 60 * DAY;
const MOST_CHATS: usize = 100;

/// How one message goes over the connection.
pub fn frame(op: u32, text: &str) -> Vec<u8> {
    let mut all = Vec::with_capacity(8 + text.len());
    all.extend(op.to_le_bytes());
    all.extend((text.len() as u32).to_le_bytes());
    all.extend(text.as_bytes());
    all
}

/// Puts messages together again from the pieces that arrive.
#[derive(Default)]
pub struct Frames(Vec<u8>);

impl Frames {
    pub fn push(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    pub fn next(&mut self) -> io::Result<Option<(u32, String)>> {
        let number = |at: usize| self.0.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let (Some(op), Some(len)) = (number(0), number(4)) else { return Ok(None) };
        let end = 8 + len as usize;
        if end > LONGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if self.0.len() < end {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&self.0[8..end]).into_owned();
        self.0.drain(..end);
        Ok(Some((op, text)))
    }
}

/// What lets the app in again without asking the person, and the chats to
/// listen to. Kept on this PC only, and only this Windows user can read it.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Keys {
    access: String,
    refresh: String,
    /// In seconds since 1970, like the times of the chats.
    expires: u64,
    /// The numbers of private chats, with the time of their last message.
    chats: BTreeMap<String, u64>,
}

impl Keys {
    pub fn is_empty(&self) -> bool {
        self.refresh.is_empty()
    }

    /// Gives the permission back. The numbers of the chats stay, or an open
    /// chat would be silent when the person allows it again.
    fn revoke(&mut self, host: &mut dyn Host) {
        let _ = host.post("oauth2/token/revoke", &[("client_id", APP), ("token", &self.refresh), ("token_type_hint", "refresh_token")]);
        *self = Keys { chats: std::mem::take(&mut self.chats), ..Keys::default() };
        host.keep(self);
    }

    /// Whether to connect now. Gives the permission back if the person switched
    /// it off, but not while nobody knows yet.
    pub fn check(&mut self, wanted: Option<bool>, host: &mut dyn Host) -> bool {
        if wanted == Some(false) && !self.is_empty() {
            self.revoke(host);
            host.note("the permission for Discord was given back");
        }
        wanted == Some(true)
    }
}

/// The connection to the Discord app.
pub trait Line {
    fn send(&mut self, op: u32, text: &str) -> io::Result<()>;
    /// The next message, or None if there is none in time.
    fn receive(&mut self, wait: Duration) -> io::Result<Option<(u32, String)>>;
}

/// What else it takes from the PC.
pub trait Host {
    /// Sends a form to Discord's website. Gives the status and the answer.
    fn post(&mut self, path: &str, form: &[(&str, &str)]) -> io::Result<(u32, String)>;
    fn keep(&mut self, keys: &Keys);
    fn random(&mut self) -> [u8; 32];
    /// For the log: never a name, or what a message says.
    fn note(&mut self, what: &str);
    /// For typing into the Discord app.
    fn desk(&mut self) -> &mut dyn Desk;
}

/// Why it ended.
#[derive(Debug, PartialEq)]
pub enum End {
    /// Discord closed, or something else that may pass.
    Lost(String),
    /// The person is not on the list of testers.
    Refused,
    /// It takes a new try by the person.
    Failed(String),
    /// Switched off.
    Unwanted,
}

impl From<io::Error> for End {
    fn from(e: io::Error) -> End {
        End::Lost(e.to_string())
    }
}

enum Answer {
    Data(Value),
    /// Discord's number for the mistake, and its words.
    No(i64, String),
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    Private,
    Group(String),
    Server(String),
}

struct Talk<'a> {
    line: &'a mut dyn Line,
    host: &'a mut dyn Host,
    inbox: &'a SharedInbox,
    asked: u32,
    /// What came while waiting for an answer.
    events: VecDeque<Value>,
    me: String,
    /// The chats it hears everything from.
    follows: HashMap<String, Place>,
    /// Those of them where only messages to the person count.
    quiet: HashSet<String>,
    /// Those to ask for next.
    next: VecDeque<String>,
    /// How people are called in private, by their numbers.
    names: HashMap<String, String>,
}

/// Signs in and passes messages on until something ends it.
pub fn talk(line: &mut dyn Line, host: &mut dyn Host, keys: &mut Keys, inbox: &SharedInbox) -> End {
    let mut t = Talk {
        line,
        host,
        inbox,
        asked: 0,
        events: VecDeque::new(),
        me: String::new(),
        follows: HashMap::new(),
        quiet: HashSet::new(),
        next: VecDeque::new(),
        names: HashMap::new(),
    };
    let end = t.run(keys).err().unwrap_or(End::Unwanted);
    if let Ok(mut b) = inbox.lock() {
        // Nobody is left to send it.
        if matches!(b.post, Post::Waiting { .. } | Post::Sending) {
            b.post = Post::Unsent("Not sent: the connection to Discord ended. Press Enter to try again.");
        }
        if b.clip == Clip::Wanted {
            b.clip = Clip::Lost("The Discord app isn't connected right now.");
        }
    }
    end
}

fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Talk<'_> {
    fn wanted(&self) -> bool {
        self.inbox.lock().is_ok_and(|b| b.direct_wanted == Some(true))
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Value>, End> {
        let Some((op, text)) = self.line.receive(wait)? else { return Ok(None) };
        match op {
            FRAME => serde_json::from_str(&text).map(Some).map_err(|_| End::Lost("Discord said something odd".into())),
            PING => {
                self.line.send(PONG, &text)?;
                Ok(None)
            }
            CLOSE => {
                let why: Value = serde_json::from_str(&text).unwrap_or_default();
                Err(End::Lost(format!("Discord closed the connection: {} {}", why["code"], why["message"])))
            }
            _ => Ok(None),
        }
    }

    fn ask(&mut self, cmd: &str, args: Value, evt: Option<&str>, patience: Duration) -> Result<Answer, End> {
        self.asked += 1;
        let nonce = self.asked.to_string();
        let mut body = json!({ "cmd": cmd, "args": args, "nonce": nonce });
        if let Some(evt) = evt {
            body["evt"] = evt.into();
        }
        self.line.send(FRAME, &body.to_string())?;
        let start = Instant::now();
        while start.elapsed() < patience {
            if !self.wanted() {
                return Err(End::Unwanted);
            }
            let Some(mut m) = self.receive(Duration::from_millis(250))? else { continue };
            if m["nonce"] != nonce.as_str() {
                self.events.push_back(m);
            } else if m["evt"] == "ERROR" {
                return Ok(Answer::No(m["data"]["code"].as_i64().unwrap_or(0), m["data"]["message"].as_str().unwrap_or("").into()));
            } else {
                return Ok(Answer::Data(m["data"].take()));
            }
        }
        Err(End::Lost(format!("Discord did not answer {cmd}")))
    }

    fn quick(&mut self, cmd: &str, args: Value, evt: Option<&str>) -> Result<Answer, End> {
        self.ask(cmd, args, evt, Duration::from_secs(15))
    }

    fn run(&mut self, keys: &mut Keys) -> Result<(), End> {
        self.line.send(HELLO, &json!({ "v": 1, "client_id": APP }).to_string())?;
        let start = Instant::now();
        while self.receive(Duration::from_millis(250))?.is_none_or(|m| m["evt"] != "READY") {
            if start.elapsed() > Duration::from_secs(15) {
                return Err(End::Lost("Discord did not say hello".into()));
            }
        }
        self.sign_in(keys)?;
        if let Answer::No(code, why) = self.quick("SUBSCRIBE", json!({}), Some("NOTIFICATION_CREATE"))? {
            return Err(End::Failed(format!("Discord does not tell about notifications: {code} {why}")));
        }
        self.host.note("connected to Discord");
        let now = seconds();
        keys.chats.retain(|_, last| *last + FORGET > now);
        let mut chats: Vec<_> = keys.chats.iter().collect();
        chats.sort_by_key(|(_, last)| std::cmp::Reverse(**last));
        self.next = chats.into_iter().map(|(id, _)| id.clone()).collect();
        while self.wanted() {
            if let Ok(mut b) = self.inbox.lock() {
                b.connected(SystemTime::now());
                b.unlearned = keys.chats.is_empty();
            }
            self.fetch_clip();
            self.reply(keys)?;
            if let Some(m) = self.events.pop_front() {
                self.hear(&m, keys);
            } else if let Some(chat) = self.next.pop_front() {
                self.follow(chat, keys)?;
            } else if let Some(m) = self.receive(Duration::from_millis(250))? {
                self.hear(&m, keys);
            }
        }
        Ok(())
    }

    fn sign_in(&mut self, keys: &mut Keys) -> Result<(), End> {
        if keys.is_empty() {
            self.ask_person(keys)?;
        } else if keys.expires < seconds() + DAY {
            self.renew(keys)?;
        }
        for again in [false, true] {
            match self.quick("AUTHENTICATE", json!({ "access_token": keys.access }), None)? {
                Answer::Data(d) => {
                    self.me = d["user"]["id"].as_str().unwrap_or("").into();
                    return Ok(());
                }
                Answer::No(..) if !again => self.renew(keys)?,
                Answer::No(code, why) => return Err(End::Failed(format!("Discord did not let the app in: {code} {why}"))),
            }
        }
        Ok(())
    }

    fn ask_person(&mut self, keys: &mut Keys) -> Result<(), End> {
        // Never out of the blue.
        if !self.inbox.lock().is_ok_and(|mut b| std::mem::take(&mut b.direct_ask)) {
            return Err(End::Failed("there is no permission yet".into()));
        }
        if let Ok(mut b) = self.inbox.lock() {
            b.direct = Direct::Asking;
        }
        // Proves later on that it is the same app that asked, instead of a
        // secret that everybody could read here.
        let proof: String = self.host.random().iter().map(|b| format!("{b:02x}")).collect();
        let challenge = web64(&Sha256::digest(proof.as_bytes()));
        let args = json!({ "client_id": APP, "scopes": SCOPES, "code_challenge": challenge, "code_challenge_method": "S256" });
        let code = match self.ask("AUTHORIZE", args, None, Duration::from_secs(180)) {
            Ok(Answer::Data(d)) => d["code"].as_str().unwrap_or("").to_string(),
            Ok(Answer::No(_, why)) if why.contains("scope") => return Err(End::Refused),
            Ok(Answer::No(code, why)) => return Err(End::Failed(format!("Discord gave no permission: {code} {why}"))),
            Err(End::Lost(why)) => return Err(End::Failed(why)),
            Err(e) => return Err(e),
        };
        let form = [("grant_type", "authorization_code"), ("client_id", APP), ("code", &code), ("code_verifier", &proof), ("redirect_uri", ADDRESS)];
        match self.host.post("oauth2/token", &form) {
            Ok((200, answer)) => self.take(&answer, keys),
            Ok((status, answer)) => Err(End::Failed(format!("signing in to Discord failed: {status} {}", error(&answer)))),
            Err(e) => Err(End::Failed(format!("signing in to Discord failed: {e}"))),
        }
    }

    fn renew(&mut self, keys: &mut Keys) -> Result<(), End> {
        let form = [("grant_type", "refresh_token"), ("client_id", APP), ("refresh_token", &keys.refresh)];
        match self.host.post("oauth2/token", &form)? {
            (200, answer) => self.take(&answer, keys),
            (status @ 400..=403, answer) => {
                // The person took the permission back. The chats stay known.
                *keys = Keys { chats: std::mem::take(&mut keys.chats), ..Keys::default() };
                self.host.keep(keys);
                Err(End::Failed(format!("the permission ended: {status} {}", error(&answer))))
            }
            (status, _) => Err(End::Lost(format!("Discord's website answered {status}"))),
        }
    }

    fn take(&mut self, answer: &str, keys: &mut Keys) -> Result<(), End> {
        let v: Value = serde_json::from_str(answer).unwrap_or_default();
        let (Some(access), Some(refresh)) = (v["access_token"].as_str(), v["refresh_token"].as_str()) else {
            return Err(End::Failed("Discord's website gave no key".into()));
        };
        (keys.access, keys.refresh) = (access.into(), refresh.into());
        keys.expires = seconds() + v["expires_in"].as_u64().unwrap_or(0);
        self.host.keep(keys);
        Ok(())
    }

    /// Looks at the clipboard for the keyboard, if it asks.
    fn fetch_clip(&mut self) {
        let clip = self.inbox.lock().map(|b| b.clip.clone()).unwrap_or_default();
        let next = match clip {
            Clip::Wanted => match self.host.desk().grab() {
                Grab::Nothing => Clip::Lost("There is no picture or text on the clipboard."),
                got => Clip::Here(got),
            },
            Clip::Drop => {
                self.host.desk().drop_picture();
                Clip::None
            }
            _ => return,
        };
        if let Ok(mut b) = self.inbox.lock() {
            // It may have changed its mind meanwhile.
            if b.clip == clip {
                b.clip = next;
            }
        }
    }

    /// Sends the reply that waits, if there is one.
    fn reply(&mut self, keys: &mut Keys) -> Result<(), End> {
        let Some((chat, text, picture)) = self.inbox.lock().ok().and_then(|mut b| b.take_post()) else { return Ok(()) };
        let (post, note) = self.send(&chat.to_string(), &text, picture, keys)?;
        self.host.note(note);
        if let Ok(mut b) = self.inbox.lock() {
            b.post = post;
        }
        Ok(())
    }

    fn send(&mut self, chat: &str, text: &str, picture: bool, keys: &mut Keys) -> Result<(Post, &'static str), End> {
        const CLOSED: (Post, &str) = (Post::Unsent("Not sent: Discord didn't open that chat."), "a reply was not sent: Discord did not open the chat");
        // Opening the chat may already bring Discord forward.
        self.host.desk().remember();
        // Discord stays silent about a chat that is open, which this one will
        // be. Hearing from it also tells whether the reply arrived.
        if !self.follows.contains_key(chat) {
            let loud = self.next.iter().any(|c| c == chat);
            self.follow(chat.into(), keys)?;
            if !loud && matches!(self.follows.get(chat), Some(Place::Server(_))) {
                self.quiet.insert(chat.into());
            }
        }
        let Answer::Data(d) = self.quick("GET_CHANNEL", json!({ "channel_id": chat }), None)? else { return Ok(CLOSED) };
        let link = format!("discord://-/channels/{}/{chat}", d["guild_id"].as_str().unwrap_or("@me"));
        match self.quick("SELECT_TEXT_CHANNEL", json!({ "channel_id": chat, "timeout": 5 }), None)? {
            Answer::Data(d) if d["id"] == chat => {}
            _ => return Ok(CLOSED),
        }
        let Report { typed, left, seen } = write(self.host.desk(), &link, text, picture);
        if left {
            self.host.note("a draft in Discord could not be put back, and is on the clipboard");
        }
        if !seen.is_empty() {
            self.host.note(&format!("a reply: {seen}"));
        }
        Ok(match typed {
            Typed::Gone | Typed::Unsure | Typed::Kept => match (self.arrives(chat, text, picture)?, typed) {
                (Some(false), _) => (Post::Half("Your text was sent, but Discord left the picture out."), "a reply was sent, but without its picture"),
                (Some(true), _) => (Post::Sent("Sent."), "a reply was sent, and Discord told about it"),
                (_, Typed::Gone) => (Post::Sent("Handed to Discord, which hasn't confirmed it yet."), "a reply was typed into Discord, which did not tell about it"),
                (_, Typed::Kept) => (Post::Unsent("Not sent: Discord kept it in its message box. Maybe you can't write in that chat."), "a reply was not sent: Discord's message box kept it"),
                _ => (Post::Unsent("It may not have been sent. Look in Discord before you send it again."), "a reply may not have been sent: Discord lost the front"),
            },
            Typed::NoFront => (Post::Unsent("Not sent: Discord couldn't come to the front. Press Enter to try again."), "a reply was not sent: Discord did not get or keep the front"),
            Typed::NotTaken => (Post::Unsent("Not sent: Discord's message box didn't take it. Press Enter to try again."), "a reply was not sent: Discord's message box did not take it"),
            Typed::NoPicture => (Post::Unsent("Not sent: Discord didn't take the picture. Press Enter to try again."), "a reply was not sent: Discord did not take the picture"),
            Typed::NoClipboard => (Post::Unsent("Not sent: another app is using the clipboard. Press Enter to try again."), "a reply was not sent: the clipboard was in use"),
        })
    }

    /// Waits for Discord to tell about the person's own message. Gives whether
    /// all of it is there.
    fn arrives(&mut self, chat: &str, text: &str, picture: bool) -> Result<Option<bool>, End> {
        // Pictures take a while to go up.
        let patience = if picture { 20 } else { 5 };
        let (start, mut silent) = (Instant::now(), 0);
        while silent < patience * 4 && start.elapsed() < Duration::from_secs(patience) {
            let Some(m) = self.receive(Duration::from_millis(250))? else {
                silent += 1;
                continue;
            };
            let said = &m["data"]["message"];
            let own = m["evt"] == "MESSAGE_CREATE" && m["data"]["channel_id"] == chat && said["author"]["id"] == self.me.as_str();
            let content = said["content"].as_str().unwrap_or("");
            if own && (same(content, text) || text.is_empty() && content.is_empty()) {
                return Ok(Some(!picture || said["attachments"].as_array().is_none_or(|a| !a.is_empty())));
            }
            self.events.push_back(m);
        }
        Ok(None)
    }

    /// Asks to hear everything from a chat.
    fn follow(&mut self, chat: String, keys: &mut Keys) -> Result<(), End> {
        let Answer::Data(d) = self.quick("GET_CHANNEL", json!({ "channel_id": chat }), None)? else {
            // It may be another account's, so it is not forgotten yet.
            return Ok(());
        };
        let name = d["name"].as_str().unwrap_or("").to_string();
        let place = match d["type"].as_i64() {
            Some(1) => Place::Private,
            Some(3) => Place::Group(name),
            _ => Place::Server(name),
        };
        if let Answer::No(code, _) = self.quick("SUBSCRIBE", json!({ "channel_id": chat }), Some("MESSAGE_CREATE"))? {
            self.host.note(&format!("Discord does not tell about one open chat: {code}"));
            return Ok(());
        }
        // Whether a server's channel notifies about everything can change, so
        // only private chats are remembered.
        if !matches!(place, Place::Server(_)) {
            self.used(&chat, keys);
        }
        self.follows.insert(chat, place);
        Ok(())
    }

    /// Remembers a private chat, or that it is still in use.
    fn used(&mut self, chat: &str, keys: &mut Keys) {
        let now = seconds();
        if keys.chats.get(chat).is_some_and(|last| last + DAY > now) {
            return;
        }
        keys.chats.insert(chat.into(), now);
        while keys.chats.len() > MOST_CHATS {
            let Some(oldest) = keys.chats.iter().min_by_key(|(_, last)| **last).map(|(id, _)| id.clone()) else { break };
            keys.chats.remove(&oldest);
        }
        self.host.keep(keys);
    }

    fn hear(&mut self, event: &Value, keys: &mut Keys) {
        let (d, m) = (&event["data"], &event["data"]["message"]);
        let notified = match event["evt"].as_str() {
            Some("NOTIFICATION_CREATE") => true,
            Some("MESSAGE_CREATE") => false,
            _ => return,
        };
        let (Some(chat), Some(id)) = (d["channel_id"].as_str(), m["id"].as_str().and_then(|i| i.parse::<u64>().ok())) else { return };
        let author = m["author"]["id"].as_str().unwrap_or("");
        if author == self.me || m["blocked"] == true {
            return;
        }
        let place = self.follows.get(chat).cloned();
        if self.quiet.contains(chat) && !self.is_mention(m) {
            if !notified {
                return;
            }
            self.quiet.remove(chat);
        }
        let from = if notified {
            let from = sender(d["title"].as_str().unwrap_or(""));
            if place == Some(Place::Private) {
                self.names.insert(author.into(), from.clone());
            }
            from
        } else {
            let own = [&m["nick"], &m["author"]["global_name"], &m["author"]["username"]].into_iter().filter_map(Value::as_str).find(|n| !n.is_empty());
            let name = own.unwrap_or("Someone");
            match &place {
                Some(Place::Private) => self.names.get(author).map_or(name, String::as_str).to_string(),
                Some(Place::Group(g)) if !g.is_empty() => format!("{name} in {g}"),
                Some(Place::Server(c)) => format!("{name} in #{c}"),
                _ => name.to_string(),
            }
        };
        let body = d["body"].as_str().map(str::trim).filter(|b| notified && !b.is_empty());
        let Some(text) = body.map(one_line).or_else(|| words(m)) else { return };
        // Discord's numbers begin with the time.
        let at = UNIX_EPOCH + Duration::from_millis((id >> 22) + 1_420_070_400_000);
        if let Ok(mut b) = self.inbox.lock() {
            b.tell(Message { id: id as u32, app: "Discord".into(), from, text, at, chat: chat.parse().unwrap_or(0) });
        }
        self.host.note(if notified { "Discord told about a notification" } else { "Discord told about a message" });
        match place {
            Some(Place::Server(_)) => {}
            Some(_) => self.used(chat, keys),
            // A channel that only notifies about mentions is not worth hearing
            // everything from.
            None if notified && (is_private(d) || !self.is_mention(m)) && !self.next.iter().any(|c| c == chat) => self.next.push_back(chat.into()),
            None => {}
        }
    }

    fn is_mention(&self, m: &Value) -> bool {
        let me = m["mentions"].as_array().is_some_and(|all| all.iter().any(|u| u["id"] == self.me.as_str()));
        me || m["mention_everyone"] == true || m["mention_roles"].as_array().is_some_and(|r| !r.is_empty())
    }
}

/// Titles name the channel of a server.
fn is_private(notification: &Value) -> bool {
    !notification["title"].as_str().unwrap_or("").contains("(#")
}

/// Why the website refused, without anything else it says.
fn error(answer: &str) -> String {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    v["error"].as_str().unwrap_or("").chars().take(60).collect()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a message says, as a person would read it. None if it is not one, such
/// as the note that somebody called.
fn words(m: &Value) -> Option<String> {
    let text = one_line(&plain(m["content"].as_str().unwrap_or(""), &m["mentions"]));
    let some = |what: &str| m[what].as_array().is_some_and(|a| !a.is_empty());
    if !text.is_empty() {
        Some(text)
    } else if some("attachments") {
        Some("Sent a file".into())
    } else if some("embeds") || some("stickers") || some("sticker_items") {
        Some("Sent a sticker or a link".into())
    } else {
        None
    }
}

/// Discord writes people, channels and its own emoji as numbers in brackets.
fn plain(text: &str, mentions: &Value) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else { break };
        let inside = &rest[1..end];
        let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let shown = if let Some(role) = inside.strip_prefix("@&") {
            number(role).then(|| "@role".to_string())
        } else if let Some(who) = inside.strip_prefix('@').map(|w| w.trim_start_matches('!')) {
            number(who).then(|| {
                let person = mentions.as_array().and_then(|all| all.iter().find(|u| u["id"] == who));
                let name = person.and_then(|u| [&u["global_name"], &u["username"]].into_iter().find_map(|n| n.as_str()));
                format!("@{}", name.unwrap_or("someone"))
            })
        } else if let Some(channel) = inside.strip_prefix('#') {
            number(channel).then(|| "#channel".to_string())
        } else {
            let mut parts = inside.trim_start_matches('a').split(':');
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(""), Some(name), Some(id), None) if number(id) => Some(format!(":{name}:")),
                _ => None,
            }
        };
        match shown {
            Some(s) => {
                out.push_str(&s);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Base64 the way web addresses need it.
fn web64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - three.len()));
        (0..=three.len()).for_each(|i| out.push(LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

/// A web form, as text.
pub fn form(fields: &[(&str, &str)]) -> String {
    let escape = |s: &str| {
        s.bytes().fold(String::new(), |out, b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out + &(b as char).to_string(),
            _ => out + &format!("%{b:02X}"),
        })
    };
    fields.iter().map(|(k, v)| format!("{}={}", escape(k), escape(v))).collect::<Vec<_>>().join("&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reply::tests::Pretend;

    /// A pretend Discord app. Once nothing is left to tell, it is switched off.
    #[derive(Default)]
    struct App {
        inbox: SharedInbox,
        out: VecDeque<(u32, String)>,
        /// Told one after another, each when the app has nothing else to do.
        news: VecDeque<Value>,
        heard: Vec<Value>,
        not_a_tester: bool,
        expired: bool,
        pongs: u32,
        keeps_shut: bool,
    }

    const FRIEND_CHAT: &str = "111111111111111111";

    impl Line for App {
        fn send(&mut self, op: u32, text: &str) -> io::Result<()> {
            let m: Value = serde_json::from_str(text).unwrap();
            let mut reply = |m: Value| self.out.push_back((FRAME, m.to_string()));
            match op {
                HELLO => reply(json!({ "cmd": "DISPATCH", "evt": "READY" })),
                PONG => self.pongs += 1,
                _ => {
                    let no = |code: i64, why: &str| json!({ "nonce": m["nonce"], "evt": "ERROR", "data": { "code": code, "message": why } });
                    let yes = |d: Value| json!({ "nonce": m["nonce"], "evt": null, "data": d });
                    reply(match m["cmd"].as_str().unwrap() {
                        "AUTHORIZE" if self.not_a_tester => no(5000, "OAuth2 Error: invalid_scope"),
                        "AUTHORIZE" => yes(json!({ "code": "c0de" })),
                        "AUTHENTICATE" if std::mem::take(&mut self.expired) => no(4009, "Invalid token"),
                        "AUTHENTICATE" => yes(json!({ "user": { "id": "42" } })),
                        "SELECT_TEXT_CHANNEL" if self.keeps_shut => no(4006, "no"),
                        "SELECT_TEXT_CHANNEL" => yes(json!({ "id": m["args"]["channel_id"] })),
                        "GET_CHANNEL" if m["args"]["channel_id"] == FRIEND_CHAT => yes(json!({ "type": 1, "name": "" })),
                        "GET_CHANNEL" => yes(json!({ "type": 0, "name": "vr-night" })),
                        _ => yes(json!({})),
                    });
                    self.heard.push(m);
                }
            }
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> io::Result<Option<(u32, String)>> {
            if self.out.is_empty() {
                match self.news.pop_front() {
                    Some(n) => return Ok(Some((FRAME, n.to_string()))),
                    None => self.inbox.lock().unwrap().direct_wanted = Some(false),
                }
            }
            Ok(self.out.pop_front())
        }
    }

    #[derive(Default)]
    struct Web {
        posts: Vec<String>,
        kept: Option<Keys>,
        gone: bool,
        notes: Vec<String>,
        desk: Pretend,
    }

    impl Host for Web {
        fn post(&mut self, path: &str, fields: &[(&str, &str)]) -> io::Result<(u32, String)> {
            self.posts.push(format!("{path} {}", form(fields)));
            if self.gone {
                return Ok((400, r#"{"error":"invalid_grant"}"#.into()));
            }
            let n = self.posts.len();
            Ok((200, json!({ "access_token": format!("a{n}"), "refresh_token": format!("r{n}"), "expires_in": 604800 }).to_string()))
        }
        fn keep(&mut self, keys: &Keys) {
            self.kept = Some(keys.clone());
        }
        fn random(&mut self) -> [u8; 32] {
            [7; 32]
        }
        fn note(&mut self, what: &str) {
            self.notes.push(what.into());
        }
        fn desk(&mut self) -> &mut dyn Desk {
            &mut self.desk
        }
    }

    fn event(evt: &str, chat: &str, id: u64, author: &str, title: &str, content: &str) -> Value {
        json!({ "cmd": "DISPATCH", "evt": evt, "data": {
            "channel_id": chat, "title": title, "body": if evt == "NOTIFICATION_CREATE" { content } else { "" },
            "message": { "id": (id << 22).to_string(), "content": content, "mentions": [], "author": { "id": author, "username": "mika_01" } },
        } })
    }

    fn start(app: &mut App, web: &mut Web, keys: &mut Keys, ask: bool) -> End {
        {
            let mut b = app.inbox.lock().unwrap();
            (b.direct_wanted, b.direct_ask) = (Some(true), ask);
        }
        let inbox = app.inbox.clone();
        talk(app, web, keys, &inbox)
    }

    fn ready() -> Keys {
        Keys { access: "a".into(), refresh: "r".into(), expires: u64::MAX / 2, chats: BTreeMap::new() }
    }

    fn told(app: &App) -> Vec<(String, String)> {
        app.inbox.lock().unwrap().messages.iter().rev().map(|m| (m.from.clone(), m.text.clone())).collect()
    }

    #[test]
    fn a_chat_that_notified_is_heard_while_it_is_open() {
        let (mut app, mut web, mut keys) = (App::default(), Web::default(), ready());
        app.news = [
            event("NOTIFICATION_CREATE", FRIEND_CHAT, 1, "7", "Mika", "first"),
            event("NOTIFICATION_CREATE", FRIEND_CHAT, 2, "7", "Mika", "second"),
            event("MESSAGE_CREATE", FRIEND_CHAT, 2, "7", "", "second"),
            event("MESSAGE_CREATE", FRIEND_CHAT, 3, "7", "", "it is open"),
            event("MESSAGE_CREATE", FRIEND_CHAT, 4, "42", "", "my own"),
        ]
        .into();
        assert_eq!(start(&mut app, &mut web, &mut keys, false), End::Unwanted);
        let said = |t: &str| ("Mika".to_string(), t.to_string());
        assert_eq!(told(&app), [said("first"), said("second"), said("it is open")]);
        assert_eq!(app.inbox.lock().unwrap().arrived, 3);
        assert!(web.notes.iter().all(|n| !n.contains("Mika") && !n.contains("open")), "{:?}", web.notes);
        // It is remembered, by its number alone.
        let kept = web.kept.clone().unwrap();
        assert_eq!(kept.chats.keys().collect::<Vec<_>>(), [FRIEND_CHAT]);
        assert!(!serde_json::to_string(&kept).unwrap().contains("Mika"));
        let mut later = App { news: [event("MESSAGE_CREATE", FRIEND_CHAT, 5, "7", "", "after a restart")].into(), ..App::default() };
        let mut kept = kept;
        start(&mut later, &mut web, &mut kept, false);
        assert_eq!(told(&later), [("mika_01".to_string(), "after a restart".to_string())]);
    }

    #[test]
    fn a_channel_is_heard_only_if_it_notifies_about_everything() {
        let (mut app, mut web, mut keys) = (App::default(), Web::default(), ready());
        let mut mention = event("NOTIFICATION_CREATE", "2", 1, "7", "Jules (#news, Text)", "@me");
        mention["data"]["message"]["mentions"] = json!([{ "id": "42" }]);
        app.news = [mention, event("NOTIFICATION_CREATE", "3", 2, "7", "Jules (#vr-night, Text)", "hi"), event("MESSAGE_CREATE", "3", 3, "7", "", "yo")].into();
        start(&mut app, &mut web, &mut keys, false);
        let follows: Vec<_> = app.heard.iter().filter(|m| m["evt"] == "MESSAGE_CREATE").map(|m| m["args"]["channel_id"].as_str().unwrap()).collect();
        assert_eq!(follows, ["3"]);
        assert_eq!(told(&app)[1..], [("Jules in #vr-night".to_string(), "hi".to_string()), ("mika_01 in #vr-night".to_string(), "yo".to_string())]);
        assert!(keys.chats.is_empty());
    }

    #[test]
    fn it_asks_the_person_once_and_never_out_of_the_blue() {
        let (mut app, mut web, mut keys) = (App::default(), Web::default(), Keys::default());
        assert!(matches!(start(&mut app, &mut web, &mut keys, false), End::Failed(_)));
        assert!(app.heard.is_empty());
        let mut app = App::default();
        app.out.push_back((PING, "{}".into()));
        assert_eq!(start(&mut app, &mut web, &mut keys, true), End::Unwanted);
        assert_eq!((app.pongs, keys.refresh.as_str()), (1, "r1"));
        assert!(app.heard[0]["args"].get("redirect_uri").is_none(), "Discord refuses it");
        let proof = "07".repeat(32);
        assert_eq!(app.heard[0]["args"]["code_challenge"], web64(&Sha256::digest(proof.as_bytes())));
        assert_eq!(web.posts, [format!("oauth2/token grant_type=authorization_code&client_id={APP}&code=c0de&code_verifier={proof}&redirect_uri=http%3A%2F%2Flocalhost")]);
        // From then on it just works.
        let mut app = App::default();
        assert_eq!(start(&mut app, &mut web, &mut keys, false), End::Unwanted);
        assert_eq!(app.heard[0]["cmd"], "AUTHENTICATE");
    }

    #[test]
    fn a_reply_goes_into_the_chat_it_is_for() {
        // Discord tells that it arrived, does not tell, or opens nothing.
        for (tells, shut) in [(true, false), (false, false), (false, true)] {
            let (mut app, mut web, mut keys) = (App { keeps_shut: shut, ..App::default() }, Web::default(), ready());
            if tells {
                app.news.push_back(event("MESSAGE_CREATE", "3", 9, "42", "", "on my way"));
            }
            app.news.push_back(event("MESSAGE_CREATE", "3", 10, "7", "", "chatter"));
            let mut to_me = event("MESSAGE_CREATE", "3", 11, "7", "", "great");
            to_me["data"]["message"]["mentions"] = json!([{ "id": "42" }]);
            app.news.push_back(to_me);
            {
                let mut b = app.inbox.lock().unwrap();
                b.direct = Direct::On;
                b.send(3, "on my way".into(), false);
            }
            start(&mut app, &mut web, &mut keys, false);
            let opened: Vec<_> = app.heard.iter().filter(|m| m["cmd"] == "SELECT_TEXT_CHANNEL").map(|m| m["args"]["channel_id"].as_str().unwrap()).collect();
            assert_eq!(opened, ["3"]);
            let post = app.inbox.lock().unwrap().posted();
            assert_eq!(web.desk.sent.len(), !shut as usize);
            match (tells, shut) {
                (true, _) => assert_eq!(post, Post::Sent("Sent.")),
                (_, false) => assert!(matches!(post, Post::Sent(w) if w != "Sent.")),
                _ => assert!(matches!(post, Post::Unsent(_))),
            }
            // In a busy channel only messages to the person count. (Waiting in
            // vain ends the pretend news.)
            if tells {
                assert_eq!(told(&app), [("mika_01 in #vr-night".to_string(), "great".to_string())]);
            }
            assert!(web.notes.iter().all(|n| !n.contains("way")));
        }
    }

    #[test]
    fn a_picture_is_fetched_and_checked() {
        for attached in [true, false] {
            let (mut app, mut web, mut keys) = (App::default(), Web::default(), ready());
            let mut mine = event("MESSAGE_CREATE", "3", 9, "42", "", "look");
            mine["data"]["message"]["attachments"] = if attached { json!([{}]) } else { json!([]) };
            app.news.push_back(mine);
            let thumb = std::sync::Arc::new(crate::picture::Thumb(vec![]));
            web.desk.grabs = Some(Grab::Picture(thumb.clone()));
            {
                let mut b = app.inbox.lock().unwrap();
                b.direct = Direct::On;
                b.want_clip();
                b.send(3, "look".into(), true);
            }
            start(&mut app, &mut web, &mut keys, false);
            let mut b = app.inbox.lock().unwrap();
            assert_eq!(b.clipped(), Clip::Here(Grab::Picture(thumb)));
            assert_eq!(web.desk.pictures, 1);
            assert_eq!(matches!(b.posted(), Post::Sent("Sent.")), attached);
        }
    }

    #[test]
    fn who_is_not_invited_is_told_so() {
        let mut app = App { not_a_tester: true, ..App::default() };
        assert_eq!(start(&mut app, &mut Web::default(), &mut Keys::default(), true), End::Refused);
    }

    #[test]
    fn an_old_key_is_renewed_and_a_dead_one_forgotten() {
        for old in [true, false] {
            let mut app = App { expired: !old, ..App::default() };
            let mut keys = Keys { expires: if old { 0 } else { u64::MAX / 2 }, ..ready() };
            let mut web = Web::default();
            assert_eq!(start(&mut app, &mut web, &mut keys, false), End::Unwanted);
            assert_eq!((keys.access.as_str(), web.kept.unwrap().refresh.as_str()), ("a1", "r1"));
        }
        let mut keys = Keys { expires: 0, chats: [("5".to_string(), 9)].into(), ..ready() };
        let mut web = Web { gone: true, ..Web::default() };
        assert!(matches!(start(&mut App::default(), &mut web, &mut keys, false), End::Failed(_)));
        assert!(keys.is_empty() && keys.chats.len() == 1);
    }

    #[test]
    fn a_start_does_not_give_the_permission_back() {
        let (mut web, mut keys) = (Web::default(), Keys { chats: [("5".to_string(), 9)].into(), ..ready() });
        let wanted = crate::messages::Inbox::default().direct_wanted;
        assert!(!keys.check(wanted, &mut web) && !keys.is_empty() && web.posts.is_empty());
        assert!(keys.check(Some(true), &mut web) && !keys.is_empty());
        assert!(!keys.check(Some(false), &mut web) && keys.is_empty());
        assert_eq!((web.posts.len(), web.kept.unwrap().chats.len()), (1, 1), "the chats stay known");
    }

    #[test]
    fn frames_survive_being_cut_anywhere() {
        let all = [frame(1, "héllo"), frame(3, "")].concat();
        for cut in 0..all.len() {
            let mut f = Frames::default();
            let mut got = Vec::new();
            for part in [&all[..cut], &all[cut..]] {
                f.push(part);
                got.extend(std::iter::from_fn(|| f.next().unwrap()));
            }
            assert_eq!(got, [(1, "héllo".to_string()), (3, String::new())]);
        }
        let mut f = Frames::default();
        f.push(&[1, 0, 0, 0, 255, 255, 255, 255]);
        assert!(f.next().is_err());
    }

    #[test]
    fn messages_read_naturally() {
        let people = json!([{ "id": "5", "username": "ren", "global_name": "Ren" }]);
        let cases = [
            ("hi <@5> and <@!6>", "hi @Ren and @someone"),
            ("<:wave:123> <a:party:4> a < b > c", ":wave: :party: a < b > c"),
            ("see <#12>, <@&9> <3", "see #channel, @role <3"),
        ];
        for (from, to) in cases {
            assert_eq!(plain(from, &people), to);
        }
        assert_eq!(words(&json!({ "content": "", "attachments": [{}] })).unwrap(), "Sent a file");
        assert_eq!(words(&json!({ "content": "", "type": 3 })), None);
    }

    #[test]
    fn web64_is_right() {
        // The example of RFC 7636.
        assert_eq!(web64(&Sha256::digest(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
