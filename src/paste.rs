//! Pastes the clipboard into the running game, a step at a time so that
//! nothing has to wait for it: bring the game to the front, give it a moment
//! to notice, press Ctrl+V, let go.

/// How the last paste went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum News {
    #[default]
    Nothing,
    Working,
    Done,
    NoGame,
    NoText,
    /// Windows did not let the game come to the front.
    Refused,
}

impl News {
    /// What to tell the person, and whether it is a problem.
    pub fn words(self) -> Option<(&'static str, bool)> {
        Some(match self {
            News::Nothing => return None,
            News::Working => ("Pasting into your game\u{2026}", false),
            News::Done => ("Sent to your game. If nothing appeared, select its text box and try again.", false),
            News::NoGame => ("No VR game is running, so there is nowhere to paste.", true),
            News::NoText => ("There is no text to paste. Copy a link or some text first.", true),
            News::Refused => ("Windows kept the game in the background. Click its window once, then try again.", true),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteKey {
    Ctrl,
    V,
}

/// What pasting needs from Windows.
pub trait Game {
    /// Looks for the running game's window. False if there is none.
    fn find(&mut self) -> bool;
    fn clipboard_has_text(&self) -> bool;
    /// Asks for the game's window to become the active one.
    fn bring_to_front(&mut self);
    fn in_front(&self) -> bool;
    fn press(&mut self, key: PasteKey, down: bool);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Idle,
    /// Waiting for the game to become active. How long so far.
    Focus(f32),
    /// Working through `PLAN`: the next entry, and seconds until it.
    Keys(usize, f32),
}

/// Each key change and the pause before it. Games look at the keyboard once a
/// frame, so keys have to stay down for a few.
const PLAN: [(f32, PasteKey, bool); 4] =
    [(0.15, PasteKey::Ctrl, true), (0.05, PasteKey::V, true), (0.08, PasteKey::V, false), (0.05, PasteKey::Ctrl, false)];
/// Asked again this often while the game is not in front yet, and given up after.
const ASK_EVERY: f32 = 0.3;
const GIVE_UP: f32 = 1.2;
/// Seconds the outcome stays up.
const TELL: f32 = 5.0;

pub struct Paster {
    step: Step,
    news: News,
    tell: f32,
}

impl Default for Paster {
    fn default() -> Self {
        Paster { step: Step::Idle, news: News::Nothing, tell: 0.0 }
    }
}

impl Paster {
    pub fn news(&self) -> News {
        self.news
    }

    fn end(&mut self, news: News) {
        self.step = Step::Idle;
        self.news = news;
        self.tell = TELL;
    }

    pub fn start(&mut self, game: &mut dyn Game) {
        if self.step != Step::Idle {
            return;
        }
        if !game.find() {
            return self.end(News::NoGame);
        }
        if !game.clipboard_has_text() {
            return self.end(News::NoText);
        }
        self.news = News::Working;
        self.step = Step::Focus(0.0);
        if !game.in_front() {
            game.bring_to_front();
        }
    }

    /// Call once a frame.
    pub fn tick(&mut self, dt: f32, game: &mut dyn Game) {
        match self.step {
            Step::Idle => {
                self.tell -= dt;
                if self.tell <= 0.0 {
                    self.news = News::Nothing;
                }
            }
            Step::Focus(_) if game.in_front() => self.step = Step::Keys(0, PLAN[0].0),
            Step::Focus(t) if t + dt > GIVE_UP => self.end(News::Refused),
            Step::Focus(t) => {
                if (t / ASK_EVERY).floor() != ((t + dt) / ASK_EVERY).floor() {
                    game.bring_to_front();
                }
                self.step = Step::Focus(t + dt);
            }
            Step::Keys(i, wait) if wait > dt => self.step = Step::Keys(i, wait - dt),
            Step::Keys(i, _) => {
                let (_, key, down) = PLAN[i];
                if down && !game.in_front() {
                    // Something else came in between: it must not get the paste.
                    self.release(game);
                    return self.end(News::Refused);
                }
                game.press(key, down);
                match PLAN.get(i + 1) {
                    Some(next) => self.step = Step::Keys(i + 1, next.0),
                    None => self.end(News::Done),
                }
            }
        }
    }

    /// Lets go of any key still down, for when the app closes halfway.
    pub fn release(&mut self, game: &mut dyn Game) {
        if let Step::Keys(i, _) = self.step {
            for key in [PasteKey::V, PasteKey::Ctrl] {
                if PLAN[..i].iter().rfind(|(_, k, _)| *k == key).is_some_and(|(_, _, down)| *down) {
                    game.press(key, false);
                }
            }
        }
        self.step = Step::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;

    struct Fake {
        running: bool,
        text: bool,
        /// Comes to the front at the nth time of asking.
        agrees_at: usize,
        asked: usize,
        front: bool,
        keys: Vec<(PasteKey, bool)>,
    }

    fn fake() -> Fake {
        Fake { running: true, text: true, agrees_at: 1, asked: 0, front: false, keys: vec![] }
    }

    impl Game for Fake {
        fn find(&mut self) -> bool {
            self.running
        }
        fn clipboard_has_text(&self) -> bool {
            self.text
        }
        fn bring_to_front(&mut self) {
            self.asked += 1;
            self.front |= self.asked >= self.agrees_at;
        }
        fn in_front(&self) -> bool {
            self.front
        }
        fn press(&mut self, key: PasteKey, down: bool) {
            self.keys.push((key, down));
        }
    }

    fn run(p: &mut Paster, g: &mut Fake, seconds: f32) {
        (0..(seconds / DT) as usize).for_each(|_| p.tick(DT, g));
    }

    const WHOLE: [(PasteKey, bool); 4] = [(PasteKey::Ctrl, true), (PasteKey::V, true), (PasteKey::V, false), (PasteKey::Ctrl, false)];

    #[test]
    fn brings_the_game_forward_then_pastes_once() {
        let (mut p, mut g) = (Paster::default(), Fake { agrees_at: 2, ..fake() });
        p.start(&mut g);
        assert_eq!(p.news(), News::Working);
        // Impatient presses change nothing.
        p.start(&mut g);
        run(&mut p, &mut g, 0.25);
        assert!(g.keys.is_empty(), "not before the game is in front");
        run(&mut p, &mut g, 1.0);
        assert_eq!((g.keys.as_slice(), p.news()), (WHOLE.as_slice(), News::Done));
        run(&mut p, &mut g, TELL + 0.1);
        assert_eq!(p.news(), News::Nothing);
    }

    #[test]
    fn says_why_it_could_not() {
        for (mut g, news) in [
            (Fake { running: false, ..fake() }, News::NoGame),
            (Fake { text: false, ..fake() }, News::NoText),
            (Fake { agrees_at: 99, ..fake() }, News::Refused),
        ] {
            let mut p = Paster::default();
            p.start(&mut g);
            run(&mut p, &mut g, 2.0);
            assert_eq!(p.news(), news);
            assert!(g.keys.is_empty());
            assert!(p.news().words().is_some_and(|(_, bad)| bad));
        }
    }

    #[test]
    fn never_leaves_a_key_down() {
        for stop in 0..60 {
            let (mut p, mut g) = (Paster::default(), fake());
            p.start(&mut g);
            (0..stop).for_each(|_| p.tick(DT, &mut g));
            p.release(&mut g);
            let down = |k| g.keys.iter().filter(|x| **x == (k, true)).count();
            let up = |k| g.keys.iter().filter(|x| **x == (k, false)).count();
            assert_eq!((down(PasteKey::Ctrl), down(PasteKey::V)), (up(PasteKey::Ctrl), up(PasteKey::V)), "after {stop}");
        }
        // Another window pushes in after Ctrl went down.
        let (mut p, mut g) = (Paster::default(), fake());
        p.start(&mut g);
        while g.keys.is_empty() {
            p.tick(DT, &mut g);
        }
        g.front = false;
        run(&mut p, &mut g, 1.0);
        assert_eq!(g.keys, [(PasteKey::Ctrl, true), (PasteKey::Ctrl, false)]);
        assert_eq!(p.news(), News::Refused);
    }
}
