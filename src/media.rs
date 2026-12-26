//! What is playing on the PC, and the buttons that control it.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Sides of the cover picture, in pixels.
pub const COVER: u32 = 96;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_skip: bool,
    pub can_go_back: bool,
    /// `COVER` by `COVER` pixels, RGBA, solid.
    pub cover: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Plays or pauses.
    Toggle,
    Next,
    Previous,
}

#[derive(Default)]
struct State {
    song: Option<Song>,
    presses: Vec<Press>,
}

/// Between the wrist menu and the thread that talks to Windows.
#[derive(Default)]
pub struct Deck {
    state: Mutex<State>,
    pressed: Condvar,
}

pub type SharedDeck = Arc<Deck>;

impl Deck {
    pub fn song(&self) -> Option<Song> {
        self.state.lock().ok()?.song.clone()
    }

    pub fn set_song(&self, song: Option<Song>) {
        if let Ok(mut s) = self.state.lock() {
            s.song = song;
        }
    }

    pub fn press(&self, p: Press) {
        if let Ok(mut s) = self.state.lock() {
            s.presses.push(p);
        }
        self.pressed.notify_all();
    }

    /// Waits until something is pressed, or for `most`.
    pub fn presses(&self, most: Duration) -> Vec<Press> {
        let Ok(s) = self.state.lock() else { return Vec::new() };
        match self.pressed.wait_timeout_while(s, most, |s| s.presses.is_empty()) {
            Ok((mut s, _)) => std::mem::take(&mut s.presses),
            Err(_) => Vec::new(),
        }
    }
}

impl Song {
    /// One line for VRChat's chatbox.
    pub fn line(&self) -> String {
        let most = crate::chatbox::LIMIT - 2;
        let by = if self.artist.is_empty() { String::new() } else { format!(" \u{b7} {}", self.artist) };
        let line: Vec<char> = format!("{}{by}", self.title).chars().collect();
        let cut = if line.len() > most { line[..most - 1].iter().chain(&['\u{2026}']).collect() } else { line.iter().collect::<String>() };
        format!("\u{266a} {cut}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_fits_the_chatbox() {
        let mut s = Song { title: "Nightcall".into(), artist: "Kavinsky".into(), ..Default::default() };
        assert_eq!(s.line(), "♪ Nightcall · Kavinsky");
        s.artist.clear();
        assert_eq!(s.line(), "♪ Nightcall");
        s.title = "ナ".repeat(300);
        assert_eq!(s.line().chars().count(), crate::chatbox::LIMIT);
    }

    #[test]
    fn a_press_wakes_the_waiting_thread() {
        let deck = SharedDeck::default();
        let theirs = deck.clone();
        let t = std::thread::spawn(move || theirs.presses(Duration::from_secs(20)));
        deck.press(Press::Next);
        assert_eq!(t.join().unwrap(), [Press::Next]);
        assert!(deck.presses(Duration::ZERO).is_empty());
    }
}
