//! Voice typing without the hardware: what the keyboard and the listening
//! thread tell each other, and how a stream of sound becomes phrases.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Samples a second, and how many the speech detector looks at together.
pub const RATE: usize = 16_000;
pub const CHUNK: usize = 512;

/// How voice typing is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// This computer cannot do it.
    #[default]
    Nowhere,
    /// The speech model has not been downloaded.
    Missing,
    /// From 0 to 1.
    Fetching(f32),
    /// Installed and not listening. Costs nothing.
    Off,
    Starting,
    Listening {
        /// Somebody is speaking.
        speech: bool,
    },
    /// In words the person can act on.
    Failed(String),
}

/// What was said.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// The phrase so far. The next one replaces it.
    Sofar(String),
    Phrase(String),
}

/// What the listening thread should be doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wish {
    #[default]
    Rest,
    /// Listens, and first downloads the model if `Phase::Missing`.
    Listen,
    /// Deletes the model.
    Remove,
}

#[derive(Default)]
struct State {
    wish: Wish,
    phase: Phase,
    heard: Vec<Heard>,
}

/// Between the keyboard and the listening thread.
#[derive(Default)]
pub struct Voice {
    state: Mutex<State>,
    wished: Condvar,
}

pub type SharedVoice = Arc<Voice>;

impl Voice {
    pub fn phase(&self) -> Phase {
        self.state.lock().map(|s| s.phase.clone()).unwrap_or_default()
    }

    pub fn wish(&self) -> Wish {
        self.state.lock().map(|s| s.wish).unwrap_or_default()
    }

    /// From the keyboard.
    pub fn want(&self, wish: Wish) {
        if let Ok(mut s) = self.state.lock() {
            s.wish = wish;
            s.heard.clear();
        }
        self.wished.notify_all();
    }

    /// What was heard since the last call.
    pub fn take(&self) -> Vec<Heard> {
        self.state.lock().map(|mut s| std::mem::take(&mut s.heard)).unwrap_or_default()
    }

    /// From the listening thread.
    pub fn set(&self, phase: Phase) {
        if let Ok(mut s) = self.state.lock() {
            s.phase = phase;
        }
    }

    /// Gives up until asked again.
    pub fn fail(&self, why: &str) {
        if let Ok(mut s) = self.state.lock() {
            s.phase = Phase::Failed(why.into());
            s.wish = Wish::Rest;
        }
    }

    pub fn tell(&self, heard: Heard) {
        if let Ok(mut s) = self.state.lock() {
            // Anything said after it was switched off is nobody's business.
            if s.wish == Wish::Listen {
                s.heard.push(heard);
            }
        }
    }

    /// Sleeps until something is wished for, at most this long.
    pub fn wait(&self, at_most: Duration) -> Wish {
        let Ok(s) = self.state.lock() else { return Wish::Rest };
        self.wished.wait_timeout_while(s, at_most, |s| s.wish == Wish::Rest).map(|(s, _)| s.wish).unwrap_or_default()
    }
}

/// Turns sound into words.
pub trait Ear {
    /// Whether someone speaks in the next `CHUNK` samples.
    fn speech(&mut self, chunk: &[f32]) -> bool;
    /// The words in a stretch of speech, and how many seconds that took.
    fn words(&mut self, sound: &[f32]) -> (String, f32);
}

/// Sound kept from before speech was noticed, so that no first word is lost.
const LEAD: usize = RATE / 2;
/// Seconds of silence that end a phrase, and that do once it has grown long.
const PAUSE: f32 = 0.6;
const SHORT_PAUSE: f32 = 0.2;
const LONG: f32 = 7.0;
/// A phrase is never longer than this.
const LONGEST: f32 = 14.0;
/// Seconds between looks at an unfinished phrase, and how many times as long
/// as such a look takes to rest after it. This caps the load.
const LOOK: f32 = 0.8;
const REST: f32 = 6.0;

/// Cuts the sound into phrases and has them read, now and then before they
/// are finished so that the words show while someone speaks.
#[derive(Default)]
pub struct Listener {
    waiting: Vec<f32>,
    sound: Vec<f32>,
    speaking: bool,
    quiet: f32,
    since: f32,
    rest: f32,
    said: String,
}

impl Listener {
    pub fn speaking(&self) -> bool {
        self.speaking
    }

    pub fn hear(&mut self, ear: &mut impl Ear, sound: &[f32], mut out: impl FnMut(Heard)) {
        self.waiting.extend_from_slice(sound);
        let waiting = std::mem::take(&mut self.waiting);
        let mut chunks = waiting.chunks_exact(CHUNK);
        for chunk in &mut chunks {
            self.chunk(ear, chunk, &mut out);
        }
        self.waiting = chunks.remainder().to_vec();
        // One look for all that came in, however far behind this is.
        if self.speaking && self.since > LOOK.max(self.rest) {
            let (words, took) = ear.words(&self.sound);
            self.since = 0.0;
            self.rest = took * REST;
            if words != self.said && !words.is_empty() {
                self.said.clone_from(&words);
                out(Heard::Sofar(words));
            }
        }
    }

    fn chunk(&mut self, ear: &mut impl Ear, chunk: &[f32], out: &mut impl FnMut(Heard)) {
        let time = CHUNK as f32 / RATE as f32;
        let speech = ear.speech(chunk);
        self.sound.extend_from_slice(chunk);
        if !self.speaking {
            if !speech {
                let old = self.sound.len().saturating_sub(LEAD);
                self.sound.drain(..old);
                return;
            }
            self.speaking = true;
            (self.quiet, self.since, self.rest) = (0.0, 0.0, 0.0);
        }
        self.since += time;
        self.quiet = if speech { 0.0 } else { self.quiet + time };
        let long = self.sound.len() as f32 / RATE as f32;
        if self.quiet > if long > LONG { SHORT_PAUSE } else { PAUSE } || long > LONGEST {
            self.finish(ear, out);
        }
    }

    fn finish(&mut self, ear: &mut impl Ear, out: &mut impl FnMut(Heard)) {
        let (words, _) = ear.words(&self.sound);
        self.speaking = false;
        self.sound.clear();
        let shown = !std::mem::take(&mut self.said).is_empty();
        // An empty phrase takes back words that turned out to be noise.
        if shown || !words.is_empty() {
            out(Heard::Phrase(words));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hears "speech" in loud chunks, and one word for each half second of it.
    #[derive(Default)]
    struct Fake {
        slow: f32,
        looks: usize,
        read: f32,
    }

    impl Ear for Fake {
        fn speech(&mut self, chunk: &[f32]) -> bool {
            assert_eq!(chunk.len(), CHUNK);
            chunk[0] > 0.5
        }
        fn words(&mut self, sound: &[f32]) -> (String, f32) {
            let loud = sound.iter().filter(|s| **s > 0.5).count();
            self.looks += 1;
            self.read += sound.len() as f32 / RATE as f32;
            (vec!["la"; loud / (RATE / 2)].join(" "), self.slow * sound.len() as f32 / RATE as f32)
        }
    }

    fn sound(parts: &[(f32, bool)]) -> Vec<f32> {
        parts.iter().flat_map(|&(t, loud)| vec![loud as u8 as f32; (t * RATE as f32) as usize]).collect()
    }

    fn run(ear: &mut Fake, sound: &[f32]) -> Vec<Heard> {
        let (mut l, mut out) = (Listener::default(), Vec::new());
        // As Windows hands it over: in pieces that fit nothing.
        sound.chunks(480).for_each(|c| l.hear(ear, c, |h| out.push(h)));
        out
    }

    #[test]
    fn words_grow_while_someone_speaks_and_end_with_the_pause() {
        let mut ear = Fake::default();
        let out = run(&mut ear, &sound(&[(2.0, false), (3.1, true), (1.0, false), (1.1, true), (0.3, false), (1.0, true), (2.0, false)]));
        let phrases: Vec<_> = out.iter().filter(|h| matches!(h, Heard::Phrase(_))).collect();
        assert_eq!(phrases, [&Heard::Phrase(["la"; 6].join(" ")), &Heard::Phrase(["la"; 4].join(" "))], "a short stop does not end it");
        assert_eq!(out[0], Heard::Sofar("la".into()));
        assert!(matches!(&out[2], Heard::Sofar(s) if s.len() > 5), "{out:?}");
    }

    #[test]
    fn silence_is_never_read() {
        let mut ear = Fake::default();
        assert!(run(&mut ear, &sound(&[(60.0, false)])).is_empty());
        assert_eq!(ear.looks, 0);
    }

    #[test]
    fn someone_who_never_stops_is_cut_and_nothing_is_lost() {
        let mut ear = Fake::default();
        let out = run(&mut ear, &sound(&[(40.0, true), (1.0, false)]));
        let words: usize = out.iter().map(|h| if let Heard::Phrase(p) = h { p.split(' ').count() } else { 0 }).sum();
        assert!((76..=80).contains(&words), "{words}");
    }

    #[test]
    fn a_slow_computer_looks_less_often() {
        // Reading takes a tenth of the time the speech took.
        let mut ear = Fake { slow: 0.1, ..Fake::default() };
        run(&mut ear, &sound(&[(120.0, true), (1.0, false)]));
        let load = ear.read * ear.slow / 120.0;
        assert!(load < 0.3, "{load}");
    }

    #[test]
    fn nothing_arrives_after_it_was_switched_off() {
        let v = Voice::default();
        v.want(Wish::Listen);
        v.tell(Heard::Phrase("yes".into()));
        assert_eq!(v.take().len(), 1);
        v.tell(Heard::Phrase("no".into()));
        v.want(Wish::Rest);
        v.tell(Heard::Phrase("no".into()));
        assert!(v.take().is_empty());
    }
}
