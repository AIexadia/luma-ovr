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
    /// The phrase is final. More may follow without a break.
    Phrase(String),
    /// Whoever spoke is done, as far as anyone can tell.
    Pause,
    /// They were not: the last phrase goes on. What comes next replaces it.
    Again,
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

/// How long to wait for more, which depends on where the words go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manner {
    /// Seconds of silence after a whole sentence that end it. A sentence that
    /// seems unfinished gets longer.
    pub wait: f32,
    /// Seconds after that in which someone can still go on with it. 0 if what
    /// was said cannot be taken back any more.
    pub join: f32,
    /// Another number starts over: what was said before is dealt with.
    pub turn: u32,
}

#[derive(Default)]
struct State {
    manner: Manner,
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

    pub fn manner(&self) -> Manner {
        self.state.lock().map(|s| s.manner).unwrap_or_default()
    }

    /// From the keyboard.
    pub fn be(&self, wait: f32, join: f32) {
        if let Ok(mut s) = self.state.lock() {
            (s.manner.wait, s.manner.join) = (wait, join);
        }
    }

    /// Lets go of the phrase that is being said. The rest of it is a new one.
    pub fn start_over(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.manner.turn = s.manner.turn.wrapping_add(1);
            s.heard.clear();
        }
    }

    /// `turn` is from the manner in which it was heard.
    pub fn tell(&self, turn: u32, heard: Heard) {
        if let Ok(mut s) = self.state.lock() {
            // Anything said after it was switched off is nobody's business.
            if s.wish == Wish::Listen && s.manner.turn == turn {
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
/// The model puts a full stop after more than half of all pauses, wherever
/// they are in a sentence, unless it reads both sides together with no more
/// than this much silence between them.
const GAP: usize = RATE * 3 / 10;
/// Seconds of silence after which it is worth a look at what was said.
const HUSH: f32 = 0.5;
/// How many times longer to wait when a sentence is not over.
const UNFINISHED: f32 = 2.0;
/// Seconds after which a phrase ends at the next short stop, as reading it
/// again and again gets slow, and after which it ends anyway.
const LONG: f32 = 10.0;
const SHORT_STOP: f32 = 0.4;
const LONGEST: f32 = 18.0;
/// Seconds between looks at an unfinished phrase, and how many times as long
/// as such a look takes to rest after it. This caps the load.
const LOOK: f32 = 0.8;
const REST: f32 = 6.0;

/// Whether these words cannot be all of it. A full stop alone says little.
fn unfinished(words: &str) -> bool {
    const LEADS_ON: [&str; 40] = [
        "a", "an", "the", "and", "but", "or", "because", "to", "of", "for", "with", "from", "than", "if", "when", "while", "which", "my", "your", "our", "their", "i",
        "i'm", "you're", "we're", "they're", "it's", "that's", "there's", "i'll", "i've", "gonna", "wanna", "um", "uh", "very", "every", "into", "also", "maybe",
    ];
    if !words.ends_with(['.', '?', '!']) {
        return true;
    }
    let last = words.rsplit(' ').next().unwrap_or_default().trim_end_matches(['.', '?', '!']).to_lowercase();
    LEADS_ON.contains(&last.as_str()) || words.ends_with("...")
}

/// Cuts the sound into phrases and has them read, now and then before they
/// are finished so that the words show while someone speaks.
#[derive(Default)]
pub struct Listener {
    waiting: Vec<f32>,
    /// The phrase, with long silences shortened.
    sound: Vec<f32>,
    speaking: bool,
    /// Seconds since the last speech.
    quiet: f32,
    since: f32,
    rest: f32,
    said: String,
    /// `said` is all there is in the sound.
    read: bool,
    /// Phrases were finished, but not yet followed by a pause.
    open: bool,
    /// The phrase is over but could go on.
    kept: bool,
    turn: u32,
}

impl Listener {
    pub fn speaking(&self) -> bool {
        self.speaking && self.quiet < HUSH
    }

    pub fn hear(&mut self, ear: &mut impl Ear, sound: &[f32], manner: Manner, mut out: impl FnMut(Heard)) {
        if manner.turn != self.turn {
            *self = Listener { turn: manner.turn, waiting: std::mem::take(&mut self.waiting), ..Listener::default() };
        }
        self.waiting.extend_from_slice(sound);
        let waiting = std::mem::take(&mut self.waiting);
        let mut chunks = waiting.chunks_exact(CHUNK);
        for chunk in &mut chunks {
            self.chunk(ear, chunk, manner, &mut out);
        }
        self.waiting = chunks.remainder().to_vec();
        // One look for all that came in, however far behind this is.
        if self.speaking && !self.read && self.since > LOOK.max(self.rest) {
            self.look(ear, &mut out);
        }
    }

    fn look(&mut self, ear: &mut impl Ear, out: &mut impl FnMut(Heard)) {
        let (words, took) = ear.words(&self.sound);
        (self.since, self.rest) = (0.0, took * REST);
        // Until there is more speech, another look would find the same.
        self.read = self.quiet > HUSH;
        if words != self.said && (!words.is_empty() || self.read) {
            self.said.clone_from(&words);
            out(Heard::Sofar(words));
        }
    }

    /// Keeps only the newest sound.
    fn forget(&mut self, keep: usize) {
        let old = self.sound.len().saturating_sub(keep);
        self.sound.drain(..old);
        self.kept = false;
        self.said.clear();
    }

    fn chunk(&mut self, ear: &mut impl Ear, chunk: &[f32], manner: Manner, out: &mut impl FnMut(Heard)) {
        let time = CHUNK as f32 / RATE as f32;
        let speech = ear.speech(chunk);
        self.sound.extend_from_slice(chunk);
        self.quiet = if speech { 0.0 } else { self.quiet + time };
        if (self.speaking || self.kept) && self.quiet * RATE as f32 > (GAP + CHUNK) as f32 {
            // The newest part stays whole: the next word may begin in it.
            let end = self.sound.len() - GAP;
            self.sound.drain(end - CHUNK..end);
        }
        if !self.speaking {
            if self.open && self.quiet > manner.wait {
                self.open = false;
                out(Heard::Pause);
            }
            self.since += time;
            if self.kept && self.since > manner.join {
                self.forget(GAP);
            }
            if !speech {
                if !self.kept {
                    self.forget(LEAD);
                }
                return;
            }
            if self.kept {
                self.kept = false;
                out(Heard::Again);
            }
            self.speaking = true;
            (self.since, self.rest) = (0.0, 0.0);
        }
        self.since += time;
        self.read &= !speech;
        let long = self.sound.len() as f32 / RATE as f32;
        if long > LONGEST || long > LONG && self.quiet > SHORT_STOP {
            self.look(ear, out);
            self.finish(out);
            self.open = true;
            self.forget(GAP);
            return;
        }
        if self.quiet > HUSH && !self.read {
            self.look(ear, out);
        }
        if self.quiet > manner.wait * if unfinished(&self.said) { UNFINISHED } else { 1.0 } {
            let something = !self.said.is_empty() || self.open;
            self.finish(out);
            self.open = false;
            if something {
                out(Heard::Pause);
            }
            self.kept = something;
        }
    }

    fn finish(&mut self, out: &mut impl FnMut(Heard)) {
        out(Heard::Phrase(self.said.clone()));
        (self.speaking, self.since) = (false, 0.0);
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
        /// What the words end with.
        end: &'static str,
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
            (vec!["la"; loud / (RATE / 2)].join(" ") + self.end, self.slow * sound.len() as f32 / RATE as f32)
        }
    }

    fn sound(parts: &[(f32, bool)]) -> Vec<f32> {
        parts.iter().flat_map(|&(t, loud)| vec![loud as u8 as f32; (t * RATE as f32) as usize]).collect()
    }

    const MANNER: Manner = Manner { wait: 2.0, join: 3.0, turn: 0 };

    fn run(ear: &mut Fake, sound: &[f32]) -> Vec<Heard> {
        let (mut l, mut out) = (Listener::default(), Vec::new());
        // As Windows hands it over: in pieces that fit nothing.
        sound.chunks(480).for_each(|c| l.hear(ear, c, MANNER, |h| out.push(h)));
        out
    }

    fn phrase(n: usize, end: &str) -> Heard {
        Heard::Phrase(vec!["la"; n].join(" ") + end)
    }

    /// What is final, without the looks in between.
    fn finals(out: &[Heard]) -> Vec<Heard> {
        out.iter().filter(|h| !matches!(h, Heard::Sofar(_))).cloned().collect()
    }

    #[test]
    fn words_grow_while_someone_speaks_and_end_with_the_pause() {
        let mut ear = Fake { end: ".", ..Fake::default() };
        let out = run(&mut ear, &sound(&[(2.0, false), (3.1, true), (1.5, false), (2.1, true), (9.0, false), (1.1, true), (3.0, false)]));
        assert_eq!(finals(&out), [phrase(10, "."), Heard::Pause, phrase(2, "."), Heard::Pause], "a stop to think does not end it");
        assert_eq!(out[0], Heard::Sofar("la.".into()));
        assert!(ear.looks < 14, "{} looks", ear.looks);
    }

    #[test]
    fn a_sentence_that_is_not_over_gets_more_time() {
        let talk = sound(&[(2.1, true), (3.0, false), (2.1, true), (4.5, false)]);
        for end in ["", " and.", ","] {
            let out = run(&mut Fake { end, ..Fake::default() }, &talk);
            assert_eq!(finals(&out), [phrase(8, end), Heard::Pause], "{end}");
        }
        for (words, is) in [("I think so.", false), ("Really?", false), ("I went to the", true), ("We could go to.", true), ("Because...", true), ("So I'm.", true)] {
            assert_eq!(unfinished(words), is, "{words}");
        }
    }

    #[test]
    fn someone_can_go_on_right_after_the_end() {
        let mut ear = Fake { end: ".", ..Fake::default() };
        let out = run(&mut ear, &sound(&[(2.1, true), (3.5, false), (2.1, true), (6.0, false), (1.1, true), (3.0, false)]));
        let expected = [phrase(4, "."), Heard::Pause, Heard::Again, phrase(8, "."), Heard::Pause, phrase(2, "."), Heard::Pause];
        assert_eq!(finals(&out), expected);
    }

    #[test]
    fn starting_over_leaves_out_what_was_said_before() {
        let (mut ear, mut l, mut out) = (Fake::default(), Listener::default(), Vec::new());
        l.hear(&mut ear, &sound(&[(3.0, true)]), MANNER, |_| ());
        l.hear(&mut ear, &sound(&[(1.1, true), (5.0, false)]), Manner { turn: 1, ..MANNER }, |h| out.push(h));
        assert_eq!(finals(&out), [phrase(2, ""), Heard::Pause]);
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
        let out = run(&mut ear, &sound(&[(60.0, true), (5.0, false)]));
        let words: usize = out.iter().map(|h| if let Heard::Phrase(p) = h { p.split(' ').count() } else { 0 }).sum();
        assert!((114..=122).contains(&words), "{words}");
        assert_eq!(finals(&out).last(), Some(&Heard::Pause));
        // Silence right after a cut still ends it.
        let out = run(&mut ear, &sound(&[(LONG + 1.0, true), (5.0, false)]));
        assert_eq!(finals(&out).iter().filter(|h| **h == Heard::Pause).count(), 1, "{out:?}");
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
        v.tell(0, Heard::Phrase("yes".into()));
        assert_eq!(v.take().len(), 1);
        v.tell(0, Heard::Phrase("no".into()));
        v.want(Wish::Rest);
        v.tell(0, Heard::Phrase("no".into()));
        assert!(v.take().is_empty());
    }
}
