//! Turns a shaky hand-held pointer into clean mouse input.

use glam::Vec2;

/// How far the pointer may wander, in metres on the panel, before a held
/// button counts as a drag.
const DRAG_START: f32 = 0.012;

/// Holds the cursor still from the press until the hand clearly moves, so that
/// clicks and double clicks land where they were aimed.
#[derive(Default)]
pub struct ClickSteady {
    pressed_at: Option<Vec2>,
    dragging: bool,
}

impl ClickSteady {
    pub fn press(&mut self, uv: Vec2) {
        self.pressed_at = Some(uv);
        self.dragging = false;
    }

    pub fn release(&mut self) {
        self.pressed_at = None;
        self.dragging = false;
    }

    /// Where the button went down, once the hand has clearly moved since.
    pub fn dragged_from(&self) -> Option<Vec2> {
        self.pressed_at.filter(|_| self.dragging)
    }

    pub fn filter(&mut self, uv: Vec2, panel_size: Vec2) -> Vec2 {
        match self.pressed_at {
            Some(start) if !self.dragging => {
                if ((uv - start) * panel_size).length() > DRAG_START {
                    self.dragging = true;
                    uv
                } else {
                    start
                }
            }
            _ => uv,
        }
    }
}

/// Ignores buttons that were already held when the pointer arrived.
#[derive(Default)]
pub struct Fresh {
    settling: u8,
    stale: [bool; 4],
}

impl Fresh {
    pub fn arrive(&mut self) {
        // SteamVR needs a moment to hand the buttons over.
        self.settling = 4;
        self.stale = [true; 4];
    }

    pub fn filter(&mut self, down: [bool; 4]) -> [bool; 4] {
        if self.settling > 0 {
            self.settling -= 1;
            return [false; 4];
        }
        std::array::from_fn(|i| {
            self.stale[i] &= down[i];
            down[i] && !self.stale[i]
        })
    }
}

/// Turns grip force into a firm grab that is not dropped by easing off a bit.
#[derive(Default)]
pub struct Squeeze {
    held: bool,
}

impl Squeeze {
    pub fn update(&mut self, force: f32, needed: f32) -> bool {
        self.held = force >= if self.held { needed * 0.45 } else { needed };
        self.held
    }
}

/// Accumulates thumbstick deflection into whole wheel steps.
#[derive(Default)]
pub struct Wheel {
    left_over: f32,
}

impl Wheel {
    /// `stick` is -1..1, `dt` in seconds. Returns Windows wheel units.
    pub fn step(&mut self, stick: f32, dt: f32) -> i32 {
        if stick.abs() < 0.15 {
            self.left_over = 0.0;
            return 0;
        }
        self.left_over += stick * stick.abs() * 1800.0 * dt;
        // Small steps scroll smoothly where apps support it.
        let whole = (self.left_over / 30.0).trunc() * 30.0;
        self.left_over -= whole;
        whole as i32
    }
}

/// Maps a spot on a monitor to the 0..65535 range Windows uses for the whole
/// virtual desktop. `monitor` and `desktop` are left, top, width, height.
pub fn to_absolute(uv: Vec2, monitor: [i32; 4], desktop: [i32; 4]) -> (i32, i32) {
    let axis = |t: f32, i: usize| {
        let px = monitor[i] as f32 + (t.clamp(0.0, 1.0) * monitor[i + 2] as f32).min(monitor[i + 2] as f32 - 1.0);
        let span = (desktop[i + 2] - 1).max(1) as f32;
        ((px - desktop[i] as f32) * 65535.0 / span).round() as i32
    };
    (axis(uv.x, 0), axis(uv.y, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_holds_still_until_it_becomes_a_drag() {
        let size = Vec2::new(1.6, 0.9);
        let mut s = ClickSteady::default();
        let start = Vec2::new(0.5, 0.5);
        s.press(start);
        assert_eq!(s.filter(Vec2::new(0.504, 0.5), size), start);
        let far = Vec2::new(0.52, 0.5);
        assert_eq!(s.filter(far, size), far);
        assert_eq!(s.filter(Vec2::new(0.504, 0.5), size), Vec2::new(0.504, 0.5));
        s.release();
        assert_eq!(s.filter(start, size), start);
    }

    #[test]
    fn a_trigger_held_on_arrival_must_be_released_first() {
        let mut f = Fresh::default();
        f.arrive();
        let trigger = [true, false, false, false];
        for _ in 0..10 {
            assert_eq!(f.filter(trigger), [false; 4]);
        }
        assert_eq!(f.filter([false; 4]), [false; 4]);
        assert_eq!(f.filter(trigger), trigger);
    }

    #[test]
    fn grabbing_needs_a_firm_squeeze_but_holding_does_not() {
        let mut s = Squeeze::default();
        assert!(!s.update(0.5, 0.7));
        assert!(s.update(0.75, 0.7));
        assert!(s.update(0.4, 0.7));
        assert!(!s.update(0.2, 0.7));
        assert!(!s.update(0.5, 0.7));
    }

    #[test]
    fn second_monitor_maps_past_the_first() {
        let desktop = [-1920, 0, 4480, 1440];
        assert_eq!(to_absolute(Vec2::ZERO, [-1920, 0, 1920, 1080], desktop), (0, 0));
        assert_eq!(to_absolute(Vec2::ONE, [0, 0, 2560, 1440], desktop), (65535, 65535));
    }

    #[test]
    fn wheel_ignores_a_resting_stick_and_adds_up_small_steps() {
        let mut w = Wheel::default();
        assert_eq!(w.step(0.1, 1.0), 0);
        let total: i32 = (0..90).map(|_| w.step(1.0, 1.0 / 90.0)).sum();
        assert!((1740..=1800).contains(&total), "{total}");
    }
}
