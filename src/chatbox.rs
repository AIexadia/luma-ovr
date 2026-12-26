//! Shows what is being typed in VRChat's chatbox, live.

use crate::osc::Arg;
use std::collections::VecDeque;

/// The most VRChat shows, in characters.
pub const LIMIT: usize = 144;
/// Seconds between messages. VRChat mutes people for half a minute when they
/// come faster than it likes; people report trouble below about 1.5.
const GAP: f32 = 1.6;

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
}

impl Chatbox {
    pub fn edit(&mut self, text: String) {
        self.typing = !text.is_empty();
        self.live = Some(text);
    }

    /// The line is complete.
    pub fn finish(&mut self, text: String) {
        self.typing = false;
        self.live = None;
        self.shown.clear();
        self.finished.push_back(text);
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

    /// Call once a frame. Returns what to send now.
    pub fn tick(&mut self, dt: f32) -> Vec<Message> {
        let mut out = Vec::new();
        self.wait = (self.wait - dt).max(0.0);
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
            out.push(Message::Input { text, sound: true });
        } else if let Some(text) = self.live.take().filter(|t| *t != self.shown) {
            self.wait = GAP;
            self.shown.clone_from(&text);
            out.push(Message::Input { text, sound: false });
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
