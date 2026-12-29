//! When to take the keyboard away from Discord. It says nothing about the chat
//! that is open while its window is the active one, even when that window is
//! on a monitor nobody sees. As soon as another window is active, it notifies
//! about that chat like about any other.

/// Seconds without a key or click before a window counts as left alone.
pub const PATIENCE: f32 = 10.0;

/// What the desktop looks like now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Desk {
    /// Discord's window is the active one.
    pub discord_active: bool,
    /// The mouse is over Discord.
    pub over_discord: bool,
    pub mouse: (i32, i32),
    /// A mouse button is held.
    pub button: bool,
    /// Windows' time of the last key, click or movement.
    pub input: u32,
}

#[derive(Debug, Default)]
pub struct Patience {
    last: Desk,
    left_alone: f32,
}

impl Patience {
    /// Whether to take the keyboard away now. `dt` is since the last call.
    pub fn tick(&mut self, dt: f32, now: Desk) -> bool {
        let changed = now.input != self.last.input;
        // Without a movement it was a key or a click. Pointing at some other
        // window is no use of Discord.
        let used = changed && (now.mouse == self.last.mouse || now.over_discord);
        let fresh = now.discord_active && !self.last.discord_active;
        self.last = now;
        if used || fresh || now.button || !now.discord_active {
            self.left_alone = 0.0;
            return false;
        }
        self.left_alone += dt;
        self.left_alone >= PATIENCE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long until it takes the keyboard, up to a minute.
    fn waits(change: impl Fn(u32, &mut Desk)) -> Option<u32> {
        let mut p = Patience::default();
        let mut d = Desk { discord_active: true, ..Desk::default() };
        (0..60).find(|s| {
            change(*s, &mut d);
            p.tick(1.0, d)
        })
    }

    #[test]
    fn only_when_left_alone() {
        assert_eq!(waits(|_, _| {}), Some(10));
        assert_eq!(waits(|_, d| d.discord_active = false), None);
        assert_eq!(waits(|_, d| d.input += 1), None, "typing");
        assert_eq!(waits(|s, d| d.input += (s < 20) as u32), Some(29), "typed for a while");
        assert_eq!(waits(|_, d| d.button = true), None, "dragging");
    }

    #[test]
    fn the_mouse_counts_only_over_discord() {
        let moves = |d: &mut Desk| {
            d.input += 1;
            d.mouse.0 += 1;
        };
        assert_eq!(waits(|_, d| moves(d)), Some(10));
        assert_eq!(
            waits(|_, d| {
                moves(d);
                d.over_discord = true;
            }),
            None
        );
    }
}
