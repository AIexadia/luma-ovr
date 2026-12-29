//! Types a reply into the Discord app: bring it forward, put what already
//! stands in its message box aside, paste, look whether the right words are
//! there, press Enter, and put everything back.

use crate::picture::Grab;
use std::time::Duration;

/// Discord needs a moment to draw the chat it was told to open.
const SETTLE: Duration = Duration::from_millis(350);
/// And to do what a key says.
const MOMENT: Duration = Duration::from_millis(120);
/// To fetch a picture from the clipboard, and then to show it as attached.
const FETCH: Duration = Duration::from_secs(4);
const ATTACH: Duration = Duration::from_millis(900);
/// A busy PC may need this long to copy something.
const SLOW: Duration = Duration::from_millis(1200);
/// Without an answer for this long, the box is taken to be empty.
const QUIET: Duration = Duration::from_millis(500);
const STEP: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    SelectAll,
    Cut,
    Copy,
    Paste,
    /// To the end of the text, so that nothing is selected.
    End,
    Enter,
    /// `LETTER`. It does nothing in Discord but go into the message box.
    Letter,
    Escape,
}

pub const LETTER: char = 'x';

/// What it takes from the PC.
pub trait Desk {
    /// Notes what is in front now, to go back to.
    fn remember(&mut self);
    /// Brings the Discord app forward. The
    /// link opens it if it has no window. False if it did not come.
    fn come_forward(&mut self, link: &str) -> bool;
    /// Whether keys go to the Discord app.
    fn in_front(&self) -> bool;
    fn press(&mut self, key: Press);
    /// Goes up whenever something is copied.
    fn copies(&self) -> u32;
    fn copied(&mut self) -> Option<String>;
    /// Puts text on the clipboard. The first time, it keeps what was there.
    fn copy(&mut self, text: &str) -> bool;
    /// Takes what is on the clipboard for a reply. A picture stays here until
    /// it is dropped.
    fn grab(&mut self) -> Grab;
    fn drop_picture(&mut self);
    /// Puts that picture on the clipboard.
    fn offer(&mut self) -> bool;
    /// Whether Discord fetched it from there.
    fn fetched(&self) -> bool;
    fn pause(&mut self, time: Duration);
    /// Has this on the clipboard in the end, instead of what was there.
    fn leave(&mut self, text: &str);
    /// Gives the clipboard and the front of the desktop back.
    fn give_back(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Discord took it from its message box.
    Gone,
    /// Enter was pressed, and what came of it could not be seen.
    Unsure,
    /// Windows or the person kept Discord from being in front.
    NoFront,
    /// The message box did not take the text.
    NotTaken,
    /// It did, but still had it after Enter.
    Kept,
    /// It did not take the picture. The text was not sent either.
    NoPicture,
    /// The clipboard could not be used.
    NoClipboard,
}

/// How it went.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub typed: Typed,
    /// Something the person had begun to write in Discord could not be put
    /// back, and is on the clipboard now.
    pub left: bool,
    /// For the log: what was seen, never what it says.
    pub seen: String,
}

/// The text may be empty if a picture goes along.
pub fn write(desk: &mut dyn Desk, link: &str, text: &str, picture: bool) -> Report {
    let (mut draft, mut seen) = (None, String::new());
    let typed = if desk.come_forward(link) { fill(desk, text.trim(), picture, &mut draft, &mut seen).err().unwrap_or(Typed::Gone) } else { Typed::NoFront };
    let mut left = false;
    if let Some(draft) = draft {
        // Worth another try if something else came forward.
        let back = (desk.in_front() || desk.come_forward(link)) && paste(desk, &draft).is_ok();
        if !back {
            desk.leave(&draft);
            left = true;
        }
    }
    desk.give_back();
    Report { typed, left, seen }
}

fn press(desk: &mut dyn Desk, key: Press) -> Result<(), Typed> {
    // Never types into anything else.
    if !desk.in_front() {
        return Err(Typed::NoFront);
    }
    desk.press(key);
    Ok(())
}

/// Copies or cuts all that is in the message box. None if nothing comes in
/// that time: the box is empty, or Discord is busy. Also how long it took.
fn lift(desk: &mut dyn Desk, key: Press, patience: Duration) -> Result<(Option<String>, Duration), Typed> {
    let before = desk.copies();
    press(desk, Press::SelectAll)?;
    desk.pause(STEP);
    press(desk, key)?;
    let mut left = patience;
    while left > Duration::ZERO && desk.copies() == before {
        desk.pause(STEP);
        left = left.saturating_sub(STEP);
    }
    if desk.copies() == before {
        return Ok((None, patience));
    }
    // An empty box may give a mark that nobody sees.
    let text = desk.copied().unwrap_or_default().replace(['\u{feff}', '\u{200b}'], "");
    Ok((Some(text).filter(|t| !t.trim().is_empty()), patience - left))
}

fn paste(desk: &mut dyn Desk, text: &str) -> Result<(), Typed> {
    if !desk.copy(text) {
        return Err(Typed::NoClipboard);
    }
    press(desk, Press::Paste)?;
    desk.pause(MOMENT);
    Ok(())
}

fn fill(desk: &mut dyn Desk, text: &str, picture: bool, draft: &mut Option<String>, seen: &mut String) -> Result<(), Typed> {
    desk.pause(SETTLE);
    let mut quiet = QUIET;
    if text.is_empty() {
        // Keeps what is on the clipboard before anything is cut onto it.
        if !desk.copy("") {
            return Err(Typed::NoClipboard);
        }
        *draft = lift(desk, Press::Cut, SLOW)?.0;
    } else {
        quiet = quiet.max(put(desk, text, draft, seen)? * 3);
    }
    let done = send(desk, picture, quiet, seen);
    if done.is_err_and(|e| e != Typed::Unsure) {
        // Nothing of it stays behind.
        let _ = lift(desk, Press::Cut, quiet);
    }
    done
}

/// Gets the text into the message box, and nothing else. What was there is the
/// draft. The reply goes in first: only a box with something in it answers, so
/// this shows that Discord listens before anything is taken away. Gives how
/// long Discord takes for an answer.
fn put(desk: &mut dyn Desk, text: &str, draft: &mut Option<String>, seen: &mut String) -> Result<Duration, Typed> {
    // The space after it closes Discord's suggestions, which would take the
    // Enter. The one before it keeps it apart from a draft.
    let mine = format!(" {text} ");
    let count = |t: &Option<String>| t.as_ref().map_or(0, |t| t.trim().chars().count());
    let wanted = text.chars().count();
    let mut typed = 0;
    // If the box does not have the keyboard, a letter takes it there, and Esc
    // closes what is in front of it.
    for way in [&[][..], &[Press::Letter], &[Press::Escape, Press::Letter]] {
        for key in way {
            press(desk, *key)?;
            desk.pause(MOMENT);
            typed += (*key == Press::Letter) as usize;
        }
        press(desk, Press::End)?;
        paste(desk, &mine)?;
        let (there, took) = look(desk)?;
        *seen += &format!("the box had {} of {wanted} characters after {} ms; ", count(&there), took.as_millis());
        let Some(before) = there.as_deref().and_then(|t| ahead(t, text)) else { continue };
        if !before.is_empty() {
            if lift(desk, Press::Cut, SLOW)?.0.is_none() {
                *seen += "a draft stayed; ";
                return Err(Typed::NotTaken);
            }
            *draft = without(before, text, typed);
            paste(desk, &mine)?;
            let (there, _) = look(desk)?;
            *seen += &format!("then {}; ", count(&there));
            if there.as_deref().and_then(|t| ahead(t, text)) != Some("") {
                let _ = lift(desk, Press::Cut, SLOW);
                return Err(Typed::NotTaken);
            }
        }
        press(desk, Press::End)?;
        desk.pause(STEP);
        return Ok(took);
    }
    // It may have come after all. Only a box can be cut from.
    if let (Some(there), _) = lift(desk, Press::Cut, SLOW)? {
        *draft = without(&there, text, typed);
    }
    Err(Typed::NotTaken)
}

/// A draft without what was typed after it to get at the box.
fn without(there: &str, text: &str, mut letters: usize) -> Option<String> {
    let mut draft = there.trim_end();
    loop {
        let shorter = match draft.strip_suffix(text) {
            Some(d) => d,
            None if letters > 0 => {
                letters -= 1;
                draft.strip_suffix(LETTER).unwrap_or(draft)
            }
            None => break,
        };
        draft = shorter.trim_end();
    }
    (!draft.is_empty()).then(|| draft.into())
}

/// What is in the box, which should not be empty, and how long that took.
fn look(desk: &mut dyn Desk) -> Result<(Option<String>, Duration), Typed> {
    let first = lift(desk, Press::Copy, SLOW)?;
    if first.0.is_some() {
        return Ok(first);
    }
    let (there, took) = lift(desk, Press::Copy, SLOW)?;
    Ok((there, first.1 + took))
}

/// What stands before the text. None if the text is not at the end.
fn ahead<'a>(there: &'a str, text: &str) -> Option<&'a str> {
    let there = there.trim();
    if let Some(before) = there.strip_suffix(text) {
        return Some(before.trim());
    }
    if same(there, text) {
        return Some("");
    }
    let (a, b) = (words(there), words(text));
    let start = there.rfind(b.first()?)?;
    (a.ends_with(&b) && same(&there[start..], text)).then(|| there[..start].trim())
}

fn send(desk: &mut dyn Desk, picture: bool, quiet: Duration, seen: &mut String) -> Result<(), Typed> {
    if picture {
        // Last, as only the person can take it out of the box again.
        if !desk.offer() {
            return Err(Typed::NoClipboard);
        }
        press(desk, Press::Paste)?;
        let mut left = FETCH;
        while !desk.fetched() {
            if left.is_zero() {
                return Err(Typed::NoPicture);
            }
            desk.pause(STEP);
            left -= STEP;
        }
        desk.pause(ATTACH);
    }
    press(desk, Press::Enter)?;
    // Discord may take a while to empty the box, or keeps the text if the
    // person cannot write in this chat.
    for _ in 0..5 {
        desk.pause(MOMENT * 2);
        match lift(desk, Press::Copy, quiet) {
            Ok((None, _)) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(Typed::Unsure),
        }
    }
    *seen += "it kept them after Enter";
    Err(Typed::Kept)
}

/// Whether Discord's box or message holds this text. It may turn ":)" into a
/// picture and give that back in its own way, so only the words count.
pub fn same(there: &str, text: &str) -> bool {
    let (a, b) = (words(there), words(text));
    a == b && (!a.is_empty() || !there.trim().is_empty())
}

fn words(t: &str) -> Vec<&str> {
    let plain = |w: &&str| w.chars().any(char::is_alphanumeric) && w.chars().all(|c| c.is_alphanumeric() || ".,!?'\"-".contains(c));
    t.split_whitespace().filter(plain).collect()
}

/// A pretend Discord app on a pretend desktop.
#[cfg(test)]
pub mod tests {
    use super::*;

    #[derive(Default)]
    pub struct Pretend {
        pub text: String,
        pub all: bool,
        pub clipboard: String,
        pub kept: Option<String>,
        pub copies: u32,
        pub front: bool,
        pub sent: Vec<String>,
        /// Does not come forward, does not take Enter, or loses the front
        /// after so many keys.
        pub shy: bool,
        pub stubborn: bool,
        pub leave_after: Option<usize>,
        pub keys: Vec<Press>,
        /// The box is not the one that gets the keys, unless a letter is typed.
        pub elsewhere: bool,
        pub deaf: bool,
        /// A picture is on the clipboard, is in the box, or was sent.
        pub offered: bool,
        pub attached: bool,
        pub pictures: u32,
        pub no_pictures: bool,
        pub grabs: Option<Grab>,
        /// Copying takes so many pauses, emptying the box after Enter too.
        pub slow: u32,
        pub coming: Option<(String, u32)>,
        pub clearing: u32,
        /// An empty box gives a mark that nobody sees.
        pub mark: bool,
    }

    impl Desk for Pretend {
        fn remember(&mut self) {}
        fn come_forward(&mut self, _: &str) -> bool {
            self.front = !self.shy;
            self.front
        }
        fn in_front(&self) -> bool {
            self.front && self.leave_after.is_none_or(|n| self.keys.len() < n)
        }
        fn press(&mut self, key: Press) {
            assert!(self.in_front(), "types into something else");
            self.keys.push(key);
            if key == Press::Letter && !self.deaf {
                self.elsewhere = false;
            }
            if self.elsewhere {
                return;
            }
            match key {
                Press::SelectAll => self.all = true,
                Press::Cut | Press::Copy => {
                    if self.all && (self.mark || !self.text.is_empty()) {
                        let text = if self.text.is_empty() { "\u{feff}".into() } else { self.text.clone() };
                        self.coming = Some((text, self.slow));
                        self.tick();
                        if key == Press::Cut {
                            self.text.clear();
                        }
                    }
                }
                Press::Paste if self.offered => self.attached = !self.no_pictures,
                Press::Paste => {
                    if std::mem::take(&mut self.all) {
                        self.text.clear();
                    }
                    self.text += &self.clipboard;
                }
                Press::End => self.all = false,
                Press::Enter if !self.stubborn => {
                    assert!(!self.all || self.text.is_empty());
                    self.pictures += std::mem::take(&mut self.attached) as u32;
                    self.sent.push(self.text.trim().into());
                    if self.slow == 0 { self.text.clear() } else { self.clearing = self.slow }
                }
                Press::Enter | Press::Escape => {}
                Press::Letter => self.text.push(LETTER),
            }
        }
        fn copies(&self) -> u32 {
            self.copies
        }
        fn copied(&mut self) -> Option<String> {
            Some(self.clipboard.clone())
        }
        fn copy(&mut self, text: &str) -> bool {
            self.kept.get_or_insert(std::mem::replace(&mut self.clipboard, text.into()));
            self.copies += 1;
            self.offered = false;
            true
        }
        fn grab(&mut self) -> Grab {
            self.grabs.take().unwrap_or(Grab::Nothing)
        }
        fn drop_picture(&mut self) {}
        fn offer(&mut self) -> bool {
            self.copies += 1;
            self.offered = true;
            true
        }
        fn fetched(&self) -> bool {
            self.attached
        }
        fn leave(&mut self, text: &str) {
            self.kept = Some(text.into());
        }
        fn pause(&mut self, _: Duration) {
            self.tick();
        }
        fn give_back(&mut self) {
            if let Some(k) = self.kept.take() {
                self.clipboard = k;
            }
            self.front = false;
        }
    }

    impl Pretend {
        fn tick(&mut self) {
            match self.coming.take() {
                Some((text, 0)) => {
                    self.clipboard = text;
                    self.copies += 1;
                }
                Some((text, n)) => self.coming = Some((text, n - 1)),
                None => {}
            }
            if self.clearing > 0 {
                self.clearing -= 1;
                if self.clearing == 0 {
                    self.text.clear();
                }
            }
        }
    }

    fn pretend(draft: &str) -> Pretend {
        Pretend { text: draft.into(), clipboard: "mine".into(), ..Pretend::default() }
    }

    /// How it went, without the words for the log.
    fn went(d: &mut Pretend, text: &str, picture: bool) -> (Typed, bool) {
        let r = write(d, "", text, picture);
        assert!(!r.seen.contains("way") && !r.seen.contains("hi"), "{}", r.seen);
        (r.typed, r.left)
    }

    #[test]
    fn a_reply_leaves_everything_as_it_was() {
        for (draft, slow, mark) in [("", 0, false), ("half a thought", 0, false), ("", 30, true), ("half a thought", 30, true), (":)", 3, false)] {
            let mut d = Pretend { slow, mark, ..pretend(draft) };
            assert_eq!(went(&mut d, " on my way! ", false), (Typed::Gone, false), "{draft} {slow}");
            assert_eq!(d.sent, ["on my way!"]);
            assert_eq!((d.text.trim(), d.clipboard.as_str(), d.front), (draft, "mine", false));
        }
    }

    #[test]
    fn a_letter_finds_the_box() {
        for draft in ["", "half a box"] {
            let mut d = Pretend { elsewhere: true, ..pretend(draft) };
            assert_eq!(went(&mut d, "on my way", false), (Typed::Gone, false));
            assert_eq!((d.sent.as_slice(), d.text.as_str()), (&["on my way".to_string()][..], draft));
        }
    }

    #[test]
    fn it_sends_nothing_unless_all_is_well() {
        let mut d = Pretend { shy: true, ..pretend("draft") };
        assert_eq!(went(&mut d, "hi", false), (Typed::NoFront, false));
        assert!(d.keys.is_empty());
        let mut d = Pretend { stubborn: true, ..pretend("draft") };
        assert_eq!(went(&mut d, "hi", false), (Typed::Kept, false));
        assert_eq!((d.text.as_str(), d.sent.len()), ("draft", 0), "nothing of it stays");
        let mut d = Pretend { elsewhere: true, deaf: true, ..pretend("") };
        assert_eq!(went(&mut d, "hi", false), (Typed::NotTaken, false));
        assert!(!d.keys.contains(&Press::Enter));
        // The person goes to another window at any moment.
        let before = {
            let mut d = pretend("draft");
            write(&mut d, "", "hi", false);
            d.keys.iter().position(|k| *k == Press::Enter).unwrap()
        };
        for n in 0..=before {
            let mut d = Pretend { leave_after: Some(n), ..pretend("draft") };
            let (typed, left) = went(&mut d, "hi", false);
            assert_eq!((typed, d.sent.len()), (Typed::NoFront, 0));
            // The draft is either still in Discord or on the clipboard.
            assert_eq!(d.clipboard, if left { "draft" } else { "mine" });
            assert!(left || d.text.starts_with("draft"), "{n}");
        }
    }

    #[test]
    fn a_picture_goes_along() {
        for text in ["look at that", ""] {
            let mut d = pretend("draft");
            assert_eq!(went(&mut d, text, true), (Typed::Gone, false));
            assert_eq!((d.sent.len(), d.sent[0].as_str(), d.pictures), (1, text, 1));
            assert_eq!((d.text.as_str(), d.clipboard.as_str()), ("draft", "mine"));
            // Without the picture the text does not go either.
            let mut d = Pretend { no_pictures: true, ..pretend("draft") };
            assert_eq!(went(&mut d, text, true), (Typed::NoPicture, false));
            assert_eq!((d.sent.len(), d.text.as_str()), (0, "draft"));
        }
    }

    #[test]
    fn a_draft_is_told_apart() {
        assert_eq!(ahead("half a thought on my way ", "on my way"), Some("half a thought"));
        assert_eq!(ahead(" on my way", "on my way"), Some(""));
        assert_eq!(ahead("so on my way :slight_smile:", "on my way :)"), Some("so"));
        assert_eq!(ahead("something else", "on my way"), None);
        assert_eq!(ahead("on my way, a page around it", "on my way"), None);
    }

    #[test]
    fn only_the_words_have_to_match() {
        assert!(same("on my way :slight_smile: ", "on my way :)"));
        assert!(same("\u{1f642}", ":)"));
        assert!(!same("half a thought on my way", "on my way"));
        assert!(!same("", ":)") && !same("", "hi"));
    }
}
