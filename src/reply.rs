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
}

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
    /// The message box did not take the text, or did not let go of it.
    NotTaken,
    /// It did not take the picture. The text was not sent either.
    NoPicture,
    /// The clipboard could not be used.
    NoClipboard,
}

/// The text may be empty if a picture goes along. Also says whether something
/// the person had begun to write in Discord could not be put back, and is on
/// the clipboard now.
pub fn write(desk: &mut dyn Desk, link: &str, text: &str, picture: bool) -> (Typed, bool) {
    let mut draft = None;
    let done = if desk.come_forward(link) { fill(desk, text, picture, &mut draft).err().unwrap_or(Typed::Gone) } else { Typed::NoFront };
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
    (done, left)
}

fn press(desk: &mut dyn Desk, key: Press) -> Result<(), Typed> {
    // Never types into anything else.
    if !desk.in_front() {
        return Err(Typed::NoFront);
    }
    desk.press(key);
    Ok(())
}

/// Copies or cuts all that is in the message box. None if it is empty.
fn lift(desk: &mut dyn Desk, key: Press) -> Result<Option<String>, Typed> {
    let before = desk.copies();
    press(desk, Press::SelectAll)?;
    desk.pause(STEP);
    press(desk, key)?;
    let mut left = MOMENT;
    while left > Duration::ZERO && desk.copies() == before {
        desk.pause(STEP);
        left -= STEP;
    }
    if desk.copies() == before {
        return Ok(None);
    }
    Ok(desk.copied().filter(|t| !t.trim().is_empty()))
}

fn paste(desk: &mut dyn Desk, text: &str) -> Result<(), Typed> {
    if !desk.copy(text) {
        return Err(Typed::NoClipboard);
    }
    press(desk, Press::Paste)?;
    desk.pause(MOMENT);
    Ok(())
}

fn fill(desk: &mut dyn Desk, text: &str, picture: bool, draft: &mut Option<String>) -> Result<(), Typed> {
    desk.pause(SETTLE);
    // Keeps what is on the clipboard before anything is cut onto it.
    if !desk.copy("") {
        return Err(Typed::NoClipboard);
    }
    *draft = lift(desk, Press::Cut)?;
    let done = send(desk, text, picture);
    if done.is_err_and(|e| e != Typed::Unsure) {
        // Nothing of it stays behind.
        let _ = lift(desk, Press::Cut);
    }
    done
}

fn send(desk: &mut dyn Desk, text: &str, picture: bool) -> Result<(), Typed> {
    if !text.trim().is_empty() {
        // The space closes Discord's suggestions, which would take the Enter.
        paste(desk, &format!("{} ", text.trim()))?;
        if !lift(desk, Press::Copy)?.is_some_and(|there| same(&there, text)) {
            return Err(Typed::NotTaken);
        }
        press(desk, Press::End)?;
        desk.pause(STEP);
    }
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
    desk.pause(MOMENT);
    // Still there if Discord does not let the person write in this chat.
    match lift(desk, Press::Cut) {
        Ok(Some(_)) => Err(Typed::NotTaken),
        Ok(None) => Ok(()),
        Err(_) => Err(Typed::Unsure),
    }
}

/// Whether Discord's box or message holds this text. It may turn ":)" into a
/// picture and give that back in its own way, so only the words count.
pub fn same(there: &str, text: &str) -> bool {
    let words = |t: &str| -> Vec<String> {
        let plain = |w: &&str| w.chars().any(char::is_alphanumeric) && w.chars().all(|c| c.is_alphanumeric() || ".,!?'\"-".contains(c));
        t.split_whitespace().filter(plain).map(String::from).collect()
    };
    let (a, b) = (words(there), words(text));
    a == b && (!a.is_empty() || !there.trim().is_empty())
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
        /// The box is not the one that gets the keys.
        pub elsewhere: bool,
        /// A picture is on the clipboard, is in the box, or was sent.
        pub offered: bool,
        pub attached: bool,
        pub pictures: u32,
        pub no_pictures: bool,
        pub grabs: Option<Grab>,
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
            if self.elsewhere {
                return;
            }
            match key {
                Press::SelectAll => self.all = true,
                Press::Cut | Press::Copy => {
                    if self.all && !self.text.is_empty() {
                        self.clipboard = self.text.clone();
                        self.copies += 1;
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
                    self.sent.push(std::mem::take(&mut self.text).trim().into());
                }
                Press::Enter => {}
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
        fn pause(&mut self, _: Duration) {}
        fn give_back(&mut self) {
            if let Some(k) = self.kept.take() {
                self.clipboard = k;
            }
            self.front = false;
        }
    }

    fn pretend(draft: &str) -> Pretend {
        Pretend { text: draft.into(), clipboard: "mine".into(), ..Pretend::default() }
    }

    #[test]
    fn a_reply_leaves_everything_as_it_was() {
        for draft in ["", "half a thought"] {
            let mut d = pretend(draft);
            assert_eq!(write(&mut d, "", " on my way! ", false), (Typed::Gone, false));
            assert_eq!(d.sent, ["on my way!"]);
            assert_eq!((d.text.trim(), d.clipboard.as_str(), d.front), (draft, "mine", false));
        }
    }

    #[test]
    fn it_sends_nothing_unless_all_is_well() {
        let mut d = Pretend { shy: true, ..pretend("draft") };
        assert_eq!(write(&mut d, "", "hi", false).0, Typed::NoFront);
        assert!(d.keys.is_empty());
        let mut d = Pretend { stubborn: true, ..pretend("draft") };
        assert_eq!(write(&mut d, "", "hi", false), (Typed::NotTaken, false));
        assert_eq!((d.text.as_str(), d.sent.len()), ("draft", 0), "nothing of it stays");
        let mut d = Pretend { elsewhere: true, ..pretend("") };
        assert_eq!(write(&mut d, "", "hi", false), (Typed::NotTaken, false));
        assert!(!d.keys.contains(&Press::Enter));
        // The person goes to another window at any moment.
        let before = {
            let mut d = pretend("draft");
            write(&mut d, "", "hi", false);
            d.keys.iter().position(|k| *k == Press::Enter).unwrap()
        };
        for n in 0..=before {
            let mut d = Pretend { leave_after: Some(n), ..pretend("draft") };
            let (typed, left) = write(&mut d, "", "hi", false);
            assert_eq!((typed, d.sent.len()), (Typed::NoFront, 0));
            // The draft is either still in Discord or on the clipboard.
            assert_eq!(d.clipboard, if left { "draft" } else { "mine" });
            assert!(left || d.text == "draft", "{n}");
        }
    }

    #[test]
    fn a_picture_goes_along() {
        for text in ["look at this", ""] {
            let mut d = pretend("draft");
            assert_eq!(write(&mut d, "", text, true), (Typed::Gone, false));
            assert_eq!((d.sent.len(), d.sent[0].as_str(), d.pictures), (1, text, 1));
            assert_eq!((d.text.as_str(), d.clipboard.as_str()), ("draft", "mine"));
            // Without the picture the text does not go either.
            let mut d = Pretend { no_pictures: true, ..pretend("draft") };
            assert_eq!(write(&mut d, "", text, true), (Typed::NoPicture, false));
            assert_eq!((d.sent.len(), d.text.as_str()), (0, "draft"));
        }
    }

    #[test]
    fn only_the_words_have_to_match() {
        assert!(same("on my way :slight_smile: ", "on my way :)"));
        assert!(same("\u{1f642}", ":)"));
        assert!(!same("half a thought on my way", "on my way"));
        assert!(!same("", ":)") && !same("", "hi"));
    }
}
