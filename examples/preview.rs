//! Saves pictures of the app's panels to ./preview, no headset needed.
use vr_overlay::config::{Config, Knob};
use vr_overlay::ui::{self, Action, Dashboard, Panel, Settings, Toolbar, Touch, View};

fn main() {
    std::fs::create_dir_all("preview").unwrap();
    let mut v = View { monitor: 0, monitors: 2, config: Config::default(), settings_open: false, notice: None };
    let touch = |a| Touch { hover: Some(a), pressed: None };
    Toolbar.draw(&v, touch(Action::Bigger)).save_png("preview/toolbar.png").unwrap();
    Dashboard.draw(&v, touch(Action::BringHere)).save_png("preview/dashboard.png").unwrap();
    Settings.draw(&v, touch(Action::Slide(Knob::Curve))).save_png("preview/settings.png").unwrap();
    v.settings_open = true;
    v.config = Config { locked: true, curve: 0.25, opacity: 0.6, width: 3.0, ..v.config };
    v.config.accent = ui::ACCENTS[1];
    Toolbar.draw(&v, Touch::default()).save_png("preview/toolbar-locked.png").unwrap();
    Dashboard.draw(&v, Touch::default()).save_png("preview/dashboard-locked.png").unwrap();
    ui::dot(v.config.accent).save_png("preview/dot.png").unwrap();
    Settings.draw(&v, Touch::default()).save_png("preview/settings-2.png").unwrap();
    ui::beam().save_png("preview/beam.png").unwrap();
    keyboard();
}

fn keyboard() {
    use vr_overlay::keys::{layout, Line, Typing};
    use vr_overlay::ui::keyboard::{Board, Mode, Scene, Spot};
    let (keys, mut typing, mut line) = (layout(), Typing::default(), Line::default());
    let key = |x: f32, row: usize| keys.iter().position(|k| k.row == row && k.x <= x && x < k.x + k.w).unwrap();
    "meet you on the rooftop".chars().for_each(|c| line.insert(c));
    let scene = |name: &str, mode, limit, hint, warn, typing: &Typing| {
        let mut board = Board::new(&keys);
        let s = Scene {
            accent: ui::ACCENTS[0],
            keys: &keys,
            typing,
            line: &line,
            limit,
            mode,
            device: "Left hand",
            slack: 0.15,
            hint,
            warn,
            hover: [None, Some(Spot::Key(key(6.0, 1)))],
            pressed: [None; 2],
        };
        board.draw(&s).unwrap().save_png(format!("preview/{name}.png")).unwrap();
    };
    scene("keyboard", Mode::Free, None, "Stays where you put it. Grab the bar at the bottom to move it.", false, &typing);
    let shift = key(0.0, 3);
    for _ in 0..2 {
        typing.press(0, &keys[shift]);
    }
    scene("keyboard-chat", Mode::Follow, Some(144), "Shows above your head in VRChat as you type. Enter finishes the message.", false, &typing);
    typing.clear();
    typing.press(0, &keys[key(11.5, 4)]);
    scene("keyboard-fn", Mode::Locked, Some(144), "VRChat isn't listening. In its action menu, open Options, then OSC, and turn it on.", true, &typing);
}
