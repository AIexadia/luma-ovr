//! Saves pictures of the app's panels to ./preview, no headset needed.
//! `cargo run --example preview -- icon` rewrites the app's icon instead.
use vr_overlay::config::{Knob, ScreenConfig, Source};
use vr_overlay::ui::{self, Action, Choice, Dashboard, Panel, Picker, Settings, Stays, Toolbar, Touch, View};
use vr_overlay::widget::Status;

fn icon() {
    // An .ico file is a small table followed by ordinary PNGs.
    let big = ui::app_icon(ui::ACCENTS[0]);
    let sizes = [256u32, 64, 48, 32, 16];
    let pngs = sizes.map(|s| {
        let mut p = tiny_skia::Pixmap::new(s, s).unwrap();
        let k = s as f32 / 256.0;
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
        p.draw_pixmap(0, 0, big.as_ref(), &paint, tiny_skia::Transform::from_scale(k, k), None);
        p.encode_png().unwrap()
    });
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut at = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&pngs) {
        out.extend([*s as u8, *s as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += png.len() as u32;
    }
    pngs.iter().for_each(|p| out.extend(p));
    std::fs::write("assets/icon.ico", out).unwrap();
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("icon") {
        return icon();
    }
    std::fs::create_dir_all("preview").unwrap();
    let choice = |title: &str, detail: &str, used| Choice { title: title.into(), detail: detail.into(), monitor: detail.is_empty() || used, used };
    let mut v = View {
        accent: ui::ACCENTS[0],
        choices: vec![
            choice("Desktop 1", "", true),
            choice("Desktop 2", "", false),
            choice("Music player with a very long title that cannot fit on one line", "player.exe", false),
            choice("Notes", "notepad.exe", false),
            choice("Browser", "browser.exe", false),
            choice("Chat", "chat.exe", false),
            choice("Files", "explorer.exe", false),
        ],
        status: Status { screens: 2, keyboard_open: true, ..Status::default() },
        layouts: [true, false, false],
        ..View::default()
    };
    let touch = |a| Touch { hover: [Some(a), None], pressed: [None; 2] };
    Toolbar.draw(&v, touch(Action::Bigger)).save_png("preview/toolbar.png").unwrap();
    Dashboard.draw(&v, touch(Action::BringHere)).save_png("preview/dashboard.png").unwrap();
    Settings.draw(&v, touch(Action::Slide(Knob::Curve))).save_png("preview/settings.png").unwrap();
    Picker.draw(&v, touch(Action::Pick(3))).save_png("preview/picker.png").unwrap();
    v.settings_open = true;
    v.accent = ui::ACCENTS[1];
    v.stays = Stays::Follows;
    v.device = "Left hand".into();
    v.autostart = true;
    v.saving = true;
    let source = Source::Window { exe: "player.exe".into(), class: String::new(), title: "Music player with a long title".into() };
    v.screen = ScreenConfig { source, locked: true, curve: 0.25, opacity: 0.6, width: 3.0, ..v.screen };
    Toolbar.draw(&v, Touch::default()).save_png("preview/toolbar-2.png").unwrap();
    Dashboard.draw(&v, Touch::default()).save_png("preview/dashboard-2.png").unwrap();
    Settings.draw(&v, Touch::default()).save_png("preview/settings-2.png").unwrap();
    ui::app_icon(ui::ACCENTS[0]).save_png("preview/icon.png").unwrap();
    ui::dot(v.accent).save_png("preview/dot.png").unwrap();
    ui::photo::corner(ui::ACCENTS[0]).save_png("preview/photo-corner.png").unwrap();
    for h in [ui::photo::Hint::RaiseHands, ui::photo::Hint::PullTrigger, ui::photo::Hint::Saved, ui::photo::Hint::Failed] {
        ui::photo::hint(h, ui::ACCENTS[0]).save_png(format!("preview/photo-{h:?}.png")).unwrap();
    }
    ui::beam().save_png("preview/beam.png").unwrap();
    keyboard();
    gesture();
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

fn gesture() {
    use ui::gesture::{draw, trace, Act, Tone, View};
    let bump = |i: usize, at: f32| (-((i as f32 - at) / 2.2).powi(2)).exp();
    let speeds = (0..90).map(|i| 0.05 + 0.8 * bump(i, 22.0) + 1.1 * bump(i, 40.0) + 0.7 * bump(i, 44.5) + 1.05 * bump(i, 49.0) + 0.6 * bump(i, 56.0));
    let speeds: Vec<f32> = speeds.collect();
    let save = |name: &str, v: &View| trace(draw(v), v, speeds.iter().copied()).save_png(format!("preview/{name}.png")).unwrap();
    let mut v = View { accent: ui::ACCENTS[0], note: ("You'll do it 5 times, so it knows your tap".into(), Tone::Plain), ..View::default() };
    save("gesture", &v);
    v.recording = Some(2);
    v.note = ("Got it. 3 more, just the same.".into(), Tone::Good);
    save("gesture-recording", &v);
    v = View { accent: ui::ACCENTS[1], recorded: true, on: true, speeds: Some((0.8, 1.5)), hover: [Some(Act::Record), None], ..v };
    v.recording = None;
    v.note = ("The controllers were turned differently".into(), Tone::Bad);
    save("gesture-tuning", &v);
    let zoom = ui::gesture::Zoom::default();
    v = View { recording: None, zoom: Some(zoom), note: ("At your eyes, push a stick up or down to zoom".into(), Tone::Plain), hover: [Some(Act::Zoom), None], ..v };
    save("zoom", &v);
    v = View { accent: ui::ACCENTS[0], recorded: false, on: false, speeds: None, zoom: Some(ui::gesture::Zoom { open: true, lower: true, ..zoom }), ..v };
    save("zoom-open", &v);
    ui::gesture::tag(3.4, v.accent).save_png("preview/zoom-tag.png").unwrap();
}
