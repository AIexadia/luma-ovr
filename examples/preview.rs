//! Saves pictures of the app's panels to ./preview, no headset needed.
//! `cargo run --example preview -- icon` rewrites the app's icon instead.
use luma_ovr::config::{Knob, ScreenConfig, Source};
use luma_ovr::ui::{self, Action, Choice, Dashboard, Panel, Picker, Settings, Stays, Toolbar, Touch, View};
use luma_ovr::update::{Now, Offer, Phase};
use luma_ovr::widget::{Bars, Edge, Status};

fn icon() {
    // An .ico file is a small table followed by ordinary PNGs.
    let big = ui::app_icon(&ui::READY[0].1);
    let sizes = [256u32, 64, 48, 32, 16];
    let pngs = sizes.map(|s| ui::shrunk(&big, s).encode_png().unwrap());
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
        theme: ui::READY[0].1,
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
    let bare = View { bars: Bars { windows: false, ..Bars::default() }, ..v.clone() };
    Toolbar.draw(&bare, touch(Action::Bigger)).save_png("preview/toolbar-bare.png").unwrap();
    for (name, edge) in [("side", Edge::Left), ("top", Edge::Top)] {
        ui::Grip { theme: v.theme, edge, locked: false, live: false }.draw().save_png(format!("preview/grip-{name}.png")).unwrap();
    }
    for (name, over, pressed) in [("one", [true, false], [false; 2]), ("two", [true; 2], [false, true])] {
        ui::Release { theme: v.theme, over, pressed }.draw().save_png(format!("preview/release-{name}.png")).unwrap();
    }
    v.settings_open = true;
    v.theme = ui::READY[1].1;
    v.stays = Stays::Follows;
    v.device = "Left hand".into();
    v.autostart = true;
    v.saving = true;
    let source = Source::Window { exe: "player.exe".into(), class: String::new(), title: "Music player with a long title".into() };
    v.screen = ScreenConfig { source, locked: true, passthrough: true, block_input: true, curve: 0.25, opacity: 0.6, width: 3.0, ..v.screen };
    Toolbar.draw(&v, Touch::default()).save_png("preview/toolbar-2.png").unwrap();
    Dashboard.draw(&v, Touch::default()).save_png("preview/dashboard-2.png").unwrap();
    Settings.draw(&v, Touch::default()).save_png("preview/settings-2.png").unwrap();
    for (name, theme, own) in [("ember", ui::READY[0].1, None), ("amethyst", ui::READY[1].1, Some(ui::READY[2].1))] {
        let v = View { theme, own_theme: own, mixer: Some(ui::Mixer::new(theme)), ..View::default() };
        Dashboard.draw(&v, touch(Action::Mix(ui::Mix::Hue))).save_png(format!("preview/theme-{name}.png")).unwrap();
    }
    let now = Now { phase: Phase::Ready, offer: Some(Offer::example()), ..Now::default() };
    let v = View { theme: ui::READY[1].1, update: now, auto_update: true, updates: Some(0), ..v };
    Dashboard.draw(&v, Touch::default()).save_png("preview/updates-ready.png").unwrap();
    Dashboard.draw(&View { updates: None, saving: false, ..v.clone() }, Touch::default()).save_png("preview/dashboard-update.png").unwrap();
    let v = View { theme: ui::READY[0].1, update: Now { phase: Phase::Newest, ..Now::default() }, auto_update: false, ..v };
    Dashboard.draw(&v, touch(Action::UpdateNow)).save_png("preview/updates.png").unwrap();
    for (name, theme) in ui::READY {
        ui::app_icon(&theme).save_png(format!("preview/icon-{name}.png")).unwrap();
    }
    ui::dot(&v.theme).save_png("preview/dot.png").unwrap();
    ui::photo::corner(&ui::READY[1].1).save_png("preview/photo-corner.png").unwrap();
    for h in [ui::photo::Hint::RaiseHands, ui::photo::Hint::PullTrigger, ui::photo::Hint::Saved, ui::photo::Hint::Failed] {
        ui::photo::hint(h, &ui::READY[1].1).save_png(format!("preview/photo-{h:?}.png")).unwrap();
    }
    ui::beam().save_png("preview/beam.png").unwrap();
    lumas();
    keyboard();
    gesture();
    carried();
}

fn lumas() {
    use luma_ovr::luma::{Lumas, Show, Side};
    use std::sync::Arc;
    use ui::dock::{App, Dock, Page, Press, Window};
    use ui::star::{self, Icon, Look, Star};
    let theme = ui::READY[0].1;
    let icons = [1, 2, 3].map(|n| Icon(Arc::new(ui::shrunk(&ui::app_icon(&ui::READY[n % ui::READY.len()].1), 128))));
    let window = |id: u64, title: &str, luma, out, asleep| Window { id, title: title.into(), icon: icons.get(id as usize).cloned(), monitor: id == 3, luma, out, asleep };
    let app = |n: usize, title: &str, detail: &str| App { title: title.into(), detail: detail.into(), icon: icons.get(n).cloned(), monitor: detail.is_empty(), used: n == 1 };
    let base = Dock {
        theme,
        page: Page::Windows,
        windows: vec![window(0, "Chat with a long name that does not fit", true, true, false), window(1, "Music", true, false, false), window(2, "Notes", true, false, true), window(3, "Desktop 1", false, false, false)],
        first: 0,
        apps: Vec::new(),
        above: false,
        below: true,
        as_luma: true,
        lumas: Lumas { show: Show::Normal, ..Lumas::default() },
        side: Side::Left,
        hover: [Some(Press::Star(1)), None],
        pressed: [None; 2],
    };
    let apps = vec![app(3, "Desktop 1", ""), app(0, "Chat", "chat"), app(1, "Music", "player"), app(9, "Browser", "browser")];
    let save = |name: &str, d: &Dock| d.draw().save_png(format!("preview/{name}.png")).unwrap();
    save("dock", &base);
    save("dock-apps", &Dock { page: Page::Apps(None), windows: Vec::new(), apps, hover: [Some(Press::App(2)), None], ..base.clone() });
    save("dock-settings", &Dock { page: Page::Settings, windows: Vec::new(), below: false, hover: [None; 2], ..base });
    for (name, look, ring) in [("home", Look::Home, 0), ("out", Look::Out, 0), ("asleep", Look::Asleep, 0), ("held", Look::Home, 15)] {
        Star { theme, icon: Some(icons[0].clone()), name: String::new(), monitor: false, look, ring }.draw().save_png(format!("preview/star-{name}.png")).unwrap();
    }
    star::flare(&theme).save_png("preview/flare.png").unwrap();
    star::tip("Chat", "Press to open, hold for settings", &theme).save_png("preview/star-tip.png").unwrap();
    let v = View { screen: ScreenConfig { luma: true, ..Default::default() }, ..View::default() };
    Settings.draw(&v, Touch::default()).save_png("preview/settings-luma.png").unwrap();
}

fn carried() {
    use ui::drag::{self, Label};
    let theme = ui::READY[1].1;
    let cutout = tiny_skia::Pixmap::decode_png(&ui::app_icon(&ui::READY[2].1).encode_png().unwrap()).unwrap();
    let name = "Holiday pictures - a folder with quite a long name".to_string();
    let labels = [("onto", Label::Onto(name.clone())), ("nowhere", Label::Nowhere), ("refused", Label::Refused), ("blocked", Label::Blocked(name))];
    for (i, (file, l)) in labels.iter().enumerate() {
        drag::carried(l, Some(&cutout).filter(|_| i < 2), &theme).save_png(format!("preview/carried-{file}.png")).unwrap();
    }
    drag::frame(0.5625, true, &theme).save_png("preview/landing.png").unwrap();
}

fn keyboard() {
    use luma_ovr::keys::{Line, Typing};
    use luma_ovr::layout::Layout;
    use luma_ovr::ui::keyboard::{Board, Mic, Mode, Page, Scene, Spot};
    let (keys, mut line) = (Layout::default().keys(), Line::default());
    let (typing, mut shifted, mut extras) = (Typing::default(), Typing::default(), Typing::default());
    let key = |x: f32, row: usize| keys.iter().position(|k| k.row == row && k.x <= x && x < k.x + k.w).unwrap();
    "meet you on the rooftop".chars().for_each(|c| line.insert(c));
    let base = |typing| Scene {
        bar: Some(Edge::Bottom),
        theme: ui::READY[1].1,
        keys: &keys,
        typing,
        line: &line,
        limit: Some(144),
        vrchat: true,
        reply: false,
        picture: None,
        mode: Mode::Free,
        page: Page::Keys,
        mic: Mic::default(),
        device: "Left hand",
        slack: 0.15,
        hint: "",
        warn: false,
        hover: [None, Some(Spot::Key(key(6.0, 1)))],
        pressed: [None; 2],
    };
    let save = |name: &str, s: Scene| Board::new(s.keys, &s.theme).draw(&s).unwrap().save_png(format!("preview/{name}.png")).unwrap();
    save("keyboard", Scene { limit: None, vrchat: false, hint: "Stays where you put it. Grab the bar at the bottom to move it.", ..base(&typing) });
    let shift = key(0.0, 3);
    for _ in 0..2 {
        shifted.press(0, &keys[shift]);
    }
    save("keyboard-chat", Scene { mode: Mode::Follow, hint: "Shows above your head in VRChat as you type. Enter finishes the message.", ..base(&shifted) });
    let small = std::sync::Arc::new(luma_ovr::picture::Thumb((0..96 * 96u32).flat_map(|i| [(i / 96 * 2) as u8, 90, (i % 96 * 2) as u8, 255]).collect()));
    save("keyboard-reply", Scene { limit: Some(2000), vrchat: false, reply: true, picture: Some(&small), hint: "The picture goes to Mika. Enter sends it, Esc clears.", ..base(&typing) });
    save("keyboard-voice", Scene { mic: Mic { on: true, speech: true }, hint: "Listening. Pause for a moment to send what you said.", ..base(&typing) });
    let settings = Page::Settings { layout: 0, mine: true, sends: true, wait: 2.5, model: true, haptics: 1.0, clicks: Some(0.5), edge: None, bars: true };
    save("keyboard-settings", Scene { keys: &[], page: settings, hover: [None; 2], hint: "Stays where you put it. Grab the bar at the bottom to move it.", ..base(&typing) });
    let quiet = Page::Settings { layout: 2, mine: false, sends: false, wait: 2.5, model: false, haptics: 0.0, clicks: None, edge: None, bars: true };
    save("keyboard-settings-off", Scene { keys: &[], page: quiet, hover: [None; 2], ..base(&typing) });
    let french = Layout::ready("French").unwrap().keys();
    let edit = Page::Edit { picked: Some(20), swapping: false };
    save("keyboard-side", Scene { bar: Some(Edge::Left), ..base(&typing) });
    save("keyboard-top", Scene { bar: Some(Edge::Top), ..base(&typing) });
    save("keyboard-edit", Scene { keys: &french, page: edit, hint: "Change this key with the buttons on the right.", ..base(&typing) });
    let choices = Layout::choices(1).keys();
    save("keyboard-choose", Scene { keys: &choices, page: Page::Choose, hint: "Pick what the key should type or do.", ..base(&typing) });
    extras.press(0, &keys[key(11.5, 4)]);
    save("keyboard-fn", Scene { mode: Mode::Locked, hint: "VRChat isn't listening. In its action menu, open Options, then OSC, and turn it on.", warn: true, ..base(&extras) });
}

fn gesture() {
    use ui::gesture::{draw, trace, Act, Tone, View};
    let bump = |i: usize, at: f32| (-((i as f32 - at) / 2.2).powi(2)).exp();
    let speeds = (0..90).map(|i| 0.05 + 0.8 * bump(i, 22.0) + 1.1 * bump(i, 40.0) + 0.7 * bump(i, 44.5) + 1.05 * bump(i, 49.0) + 0.6 * bump(i, 56.0));
    let speeds: Vec<f32> = speeds.collect();
    let save = |name: &str, v: &View| trace(draw(v), v, speeds.iter().copied()).save_png(format!("preview/{name}.png")).unwrap();
    let mut v = View { theme: ui::READY[0].1, bar: Some(Edge::Left), edge: Some(Edge::Left), note: ("You'll do it 5 times, so it knows your tap".into(), Tone::Plain), ..View::default() };
    save("gesture", &v);
    v.recording = Some(2);
    v.note = ("Got it. 3 more, just the same.".into(), Tone::Good);
    save("gesture-recording", &v);
    v = View { theme: ui::READY[2].1, recorded: true, on: true, speeds: Some((0.8, 1.5)), hover: [Some(Act::Record), None], ..v };
    v.recording = None;
    v.note = ("The controllers were turned differently".into(), Tone::Bad);
    save("gesture-tuning", &v);
}
