//! Shows what is being typed in VRChat's chatbox, live.

use crate::osc::Arg;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The most VRChat shows, in characters.
pub const LIMIT: usize = 144;
/// Seconds between messages. VRChat mutes people for half a minute when they
/// come faster than it likes; people report trouble below about 1.5.
const GAP: f32 = 1.6;
/// Seconds after which a song is shown again. VRChat hides messages after a
/// time each person chooses, normally 30 seconds.
const AGAIN: f32 = 20.0;
/// Seconds a finished message stays before a song may replace it.
const READ: f32 = 12.0;
/// Seconds without a key after which a half typed line no longer keeps songs away.
const ABANDONED: f32 = 30.0;

/// The song to show while nobody types, from the wrist menu to the keyboard,
/// which does all the talking to VRChat.
#[derive(Debug, Default)]
pub struct Note {
    pub text: Option<String>,
    /// Whether VRChat listens, as far as the keyboard knows.
    pub heard: Option<bool>,
}

pub type Caption = Arc<Mutex<Note>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// `sound` plays VRChat's notification for others.
    Input { text: String, sound: bool },
    Typing(bool),
}

impl Message {
    pub fn address(&self) -> &'static str {
        match self {
            Message::Input { .. } => "/chatbox/input",
            Message::Typing(_) => "/chatbox/typing",
        }
    }

    pub fn args(&self) -> Vec<Arg<'_>> {
        match self {
            // The first flag shows it at once instead of opening VRChat's keyboard.
            Message::Input { text, sound } => vec![Arg::Text(text), Arg::Flag(true), Arg::Flag(*sound)],
            Message::Typing(on) => vec![Arg::Flag(*on)],
        }
    }
}

#[derive(Default)]
pub struct Chatbox {
    /// The unfinished line, if it changed since it was last sent.
    live: Option<String>,
    finished: VecDeque<String>,
    /// Seconds until the next message may go.
    wait: f32,
    /// The unfinished text friends see now; empty if they see none.
    shown: String,
    typing: bool,
    told_typing: bool,
    song: Option<String>,
    /// The song friends see now, unless something typed replaced it.
    sung: Option<String>,
    /// Seconds until the song goes out again.
    again: f32,
    /// Seconds before a song may replace what was typed.
    hold: f32,
}

impl Chatbox {
    pub fn edit(&mut self, text: String) {
        self.typing = !text.is_empty();
        self.hold = if self.typing { ABANDONED } else { 0.0 };
        self.live = Some(text);
    }

    /// The line is complete.
    pub fn finish(&mut self, text: String) {
        self.typing = false;
        self.live = None;
        self.shown.clear();
        self.finished.push_back(text);
    }

    /// A finished line goes on after all. The new text begins with it, so
    /// nobody needs time to read the old one first.
    /// True if it had gone out already.
    pub fn take_back(&mut self, text: &str) -> bool {
        let here = self.finished.back().is_some_and(|t| t == text);
        if here {
            self.finished.pop_back();
        }
        if self.finished.is_empty() {
            self.wait = self.wait.min(GAP);
        }
        !here
    }

    /// Stop typing here. What friends already see stays until VRChat hides it.
    pub fn stop(&mut self) {
        self.typing = false;
        self.live = None;
        self.shown.clear();
    }

    /// VRChat has only just started listening: tell it again.
    pub fn resend(&mut self, text: String) {
        self.shown.clear();
        self.told_typing = false;
        if !text.is_empty() {
            self.edit(text);
        }
    }

    /// What to show while nobody types. Typing always goes first.
    pub fn song(&mut self, song: Option<String>) {
        self.song = song;
    }

    /// VRChat has only just started listening: show the song again.
    pub fn repeat_song(&mut self) {
        self.again = 0.0;
    }

    /// Call once a frame. Returns what to send now.
    pub fn tick(&mut self, dt: f32) -> Vec<Message> {
        let mut out = Vec::new();
        self.wait = (self.wait - dt).max(0.0);
        self.again -= dt;
        self.hold -= dt;
        if self.typing != self.told_typing {
            self.told_typing = self.typing;
            out.push(Message::Typing(self.typing));
        }
        if self.wait > 0.0 {
            return out;
        }
        if let Some(text) = self.finished.pop_front() {
            // Leave time to read it before the next line replaces it.
            self.wait = (GAP + text.chars().count() as f32 * 0.04).min(5.0);
            self.sung = None;
            self.hold = READ;
            out.push(Message::Input { text, sound: true });
        } else if let Some(text) = self.live.take().filter(|t| *t != self.shown) {
            self.wait = GAP;
            self.shown.clone_from(&text);
            self.sung = None;
            out.push(Message::Input { text, sound: false });
        } else if self.hold <= 0.0 {
            let due = self.song.is_some() && self.again <= 0.0;
            if due || self.song != self.sung {
                self.wait = GAP;
                self.again = AGAIN;
                self.sung.clone_from(&self.song);
                self.shown.clear();
                // Without a song, this takes the last one away.
                out.push(Message::Input { text: self.song.clone().unwrap_or_default(), sound: false });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.1;

    fn run(c: &mut Chatbox, seconds: f32) -> Vec<Message> {
        (0..(seconds / DT).round() as i32).flat_map(|_| c.tick(DT)).collect()
    }

    fn live(t: &str) -> Message {
        Message::Input { text: t.into(), sound: false }
    }

    #[test]
    fn shows_text_as_it_grows_without_flooding() {
        let mut c = Chatbox::default();
        let mut sent = Vec::new();
        let mut line = String::new();
        // Ten seconds of typing, eight letters a second.
        for i in 0..100 {
            if i % 5 != 0 {
                line.push('a');
                c.edit(line.clone());
            }
            sent.extend(c.tick(DT));
        }
        sent.extend(run(&mut c, 3.0));
        assert_eq!(sent[0], Message::Typing(true));
        let texts: Vec<_> = sent.iter().filter(|m| matches!(m, Message::Input { .. })).collect();
        assert!((6..=8).contains(&texts.len()), "{}", texts.len());
        assert_eq!(texts.last(), Some(&&live(&line)));
        assert_eq!(sent.iter().filter(|m| matches!(m, Message::Typing(_))).count(), 1);
    }

    #[test]
    fn enter_sends_the_whole_line_and_leaves_time_to_read_it() {
        let mut c = Chatbox::default();
        c.edit("hi".into());
        run(&mut c, 0.1);
        c.edit("hi all".into());
        c.finish("hi all".into());
        assert_eq!(run(&mut c, 0.1), [Message::Typing(false)]);
        c.edit("n".into());
        let next = run(&mut c, 1.7);
        assert_eq!(next, [Message::Typing(true), Message::Input { text: "hi all".into(), sound: true }]);
        assert!(run(&mut c, 1.6).is_empty());
        assert_eq!(run(&mut c, 0.5), [live("n")]);
    }

    #[test]
    fn a_line_that_goes_on_after_all_shows_again_soon() {
        let mut c = Chatbox::default();
        let long = "a".repeat(80);
        c.finish(long.clone());
        run(&mut c, 0.1);
        assert!(c.take_back(&long), "too late to stop it");
        c.edit(format!("{long} b"));
        assert_eq!(run(&mut c, 1.7), [Message::Typing(true), live(&format!("{long} b"))]);
        c.finish("c".into());
        assert!(!c.take_back("c"));
        assert_eq!(run(&mut c, 10.0), [Message::Typing(false)], "never sent");
    }

    #[test]
    fn a_song_shows_only_while_nobody_types() {
        let mut c = Chatbox::default();
        c.song(Some("one".into()));
        assert_eq!(run(&mut c, 19.0), [live("one")]);
        assert_eq!(run(&mut c, 2.0), [live("one")], "shown again before it fades");
        c.edit("hi".into());
        c.song(Some("two".into()));
        assert_eq!(run(&mut c, 25.0), [Message::Typing(true), live("hi")]);
        c.finish("hi".into());
        assert_eq!(run(&mut c, 3.0), [Message::Typing(false), Message::Input { text: "hi".into(), sound: true }]);
        assert!(run(&mut c, 8.0).is_empty(), "time to read it");
        assert_eq!(run(&mut c, 3.0), [live("two")]);
        c.song(None);
        assert_eq!(run(&mut c, 30.0), [live("")]);
    }

    #[test]
    fn skipping_through_songs_does_not_flood_or_hold_up_typing() {
        let mut c = Chatbox::default();
        let mut sent = 0;
        for i in 0..100 {
            c.song(Some(format!("song {i}")));
            sent += c.tick(DT).len();
        }
        assert!((6..=7).contains(&sent), "{sent}");
        c.edit("wait".into());
        assert_eq!(run(&mut c, 1.7), [Message::Typing(true), live("wait")]);
        // Rubbing it out brings the song back.
        c.edit(String::new());
        assert_eq!(run(&mut c, 3.6), [Message::Typing(false), live(""), live("song 99")]);
    }

    #[test]
    fn an_abandoned_line_lets_the_song_back_and_can_be_picked_up() {
        let mut c = Chatbox::default();
        c.song(Some("one".into()));
        c.edit("so".into());
        assert_eq!(run(&mut c, 29.0), [Message::Typing(true), live("so")]);
        assert_eq!(run(&mut c, 2.0), [live("one")]);
        c.edit("so".into());
        assert_eq!(run(&mut c, 2.0), [live("so")]);
    }

    #[test]
    fn stopping_a_song_leaves_a_typed_message_alone() {
        let mut c = Chatbox::default();
        c.song(Some("one".into()));
        run(&mut c, 2.0);
        c.finish("hello".into());
        run(&mut c, 1.0);
        c.song(None);
        assert!(run(&mut c, 30.0).is_empty());
    }

    #[test]
    fn deleting_everything_clears_the_box_but_not_a_finished_message() {
        let mut c = Chatbox::default();
        c.edit("oops".into());
        run(&mut c, 2.0);
        c.edit(String::new());
        assert_eq!(run(&mut c, 2.0), [Message::Typing(false), live("")]);
        c.finish("done".into());
        run(&mut c, 0.1);
        c.edit("x".into());
        c.edit(String::new());
        assert!(run(&mut c, 10.0).is_empty());
    }
}
