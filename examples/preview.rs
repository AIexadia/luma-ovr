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
    ui::beam().save_png("preview/beam.png").unwrap();
}
