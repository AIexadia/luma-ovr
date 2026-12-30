//! The tune that a controller plays for a new message. Some controllers
//! vibrate at any frequency they are asked for, which hands feel and ears hear
//! as a note.

/// Whether a controller can carry a tune, by what SteamVR calls its kind.
/// Valve's own can: "knuckles" is the Index, "frame_controller" the Steam Frame.
pub fn sings(kind: &str) -> bool {
    matches!(kind, "knuckles" | "frame_controller")
}

/// One note, as SteamVR takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub hz: f32,
    pub seconds: f32,
    /// 0 to 1.
    pub strength: f32,
}

/// Each note of the tune: as MIDI counts them, how long until the next one,
/// and how strong. The strongest are last, as higher ones are felt less.
const TUNE: [(u8, f32, f32); 5] = [(67, 0.11, 0.6), (72, 0.11, 0.65), (76, 0.11, 0.7), (74, 0.11, 0.7), (79, 0.34, 0.8)];
/// The part of its time that a note sounds, so that notes do not run together.
const HELD: f32 = 0.85;

fn hz(midi: u8) -> f32 {
    440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0)
}

/// Plays the tune once.
#[derive(Debug, Default)]
pub struct Player {
    /// The next note, and the seconds until it.
    next: Option<(usize, f32)>,
}

impl Player {
    /// A tune that is playing goes on, as starting over sounds broken.
    pub fn start(&mut self) {
        self.next.get_or_insert((0, 0.0));
    }

    pub fn stop(&mut self) {
        self.next = None;
    }

    /// The note that starts in this frame.
    pub fn tick(&mut self, dt: f32) -> Option<Note> {
        let (i, wait) = self.next?;
        if wait > 0.0 {
            self.next = Some((i, wait - dt));
            if wait - dt > 0.0 {
                return None;
            }
        }
        let late = self.next.map_or(0.0, |(_, w)| w.min(0.0));
        let Some((midi, lasts, strength)) = TUNE.get(i).copied() else {
            self.next = None;
            return None;
        };
        // Lateness is made up for, so the rhythm holds at any frame rate. After
        // a long hitch the notes still come one by one.
        self.next = Some((i + 1, lasts + late.max(-lasts / 2.0)));
        Some(Note { hz: hz(midi), seconds: lasts * HELD, strength })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When each note starts, and the note.
    fn play(dt: f32) -> Vec<(f32, Note)> {
        let mut p = Player::default();
        p.start();
        (0..(2.0 / dt) as usize).filter_map(|i| p.tick(dt).map(|n| (i as f32 * dt, n))).collect()
    }

    #[test]
    fn the_rhythm_holds_at_any_frame_rate() {
        for rate in [60.0, 72.0, 90.0, 144.0] {
            let dt = 1.0 / rate;
            let notes = play(dt);
            assert_eq!(notes.len(), TUNE.len());
            let mut due = 0.0;
            for ((at, n), t) in notes.iter().zip(TUNE) {
                assert!((at - due).abs() <= dt + 1e-3, "{rate}: {at} instead of {due}");
                assert!(n.seconds < t.1 && n.hz == hz(t.0));
                due += t.1;
            }
        }
    }

    #[test]
    fn a_long_hitch_does_not_squeeze_the_notes_together() {
        let mut p = Player::default();
        p.start();
        assert!(p.tick(0.011).is_some());
        assert!(p.tick(5.0).is_some());
        assert!(p.tick(0.011).is_none());
    }

    #[test]
    fn starting_again_does_not_interrupt_and_it_ends() {
        let mut p = Player::default();
        p.start();
        let mut n = 0;
        for _ in 0..400 {
            n += p.tick(0.011).is_some() as usize;
            if n == 2 {
                p.start();
            }
        }
        assert_eq!(n, TUNE.len());
        assert!(p.next.is_none());
        p.start();
        assert!(p.tick(0.011).is_some_and(|n| n.hz == hz(TUNE[0].0)));
    }

    #[test]
    fn notes_are_what_the_controllers_take() {
        assert!((hz(69) - 440.0).abs() < 1e-3 && (hz(57) - 220.0).abs() < 1e-3);
        for (_, n) in play(0.011) {
            assert!((100.0..1000.0).contains(&n.hz) && (0.0..=1.0).contains(&n.strength), "{n:?}");
        }
        assert!(sings("knuckles") && sings("frame_controller"));
        assert!(!sings("oculus_touch") && !sings("vive_controller") && !sings(""));
    }
}
