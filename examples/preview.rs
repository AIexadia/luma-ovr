//! Saves pictures of the app's panels to ./preview, no headset needed.
use vr_overlay::ui::{self, Action, Dashboard, Panel, Toolbar, Touch, View};

fn main() {
    std::fs::create_dir_all("preview").unwrap();
    let mut v = View { accent: ui::ACCENTS[0], monitor: 0, monitors: 2, width: 1.6, curve: 1, locked: false, visible: true, notice: None };
    let touch = |a| Touch { hover: Some(a), pressed: None };
    Toolbar.draw(&v, touch(Action::Bigger)).save_png("preview/toolbar.png").unwrap();
    Dashboard.draw(&v, touch(Action::BringHere)).save_png("preview/dashboard.png").unwrap();
    v.locked = true;
    v.curve = 2;
    v.accent = ui::ACCENTS[1];
    Toolbar.draw(&v, Touch::default()).save_png("preview/toolbar-locked.png").unwrap();
    Dashboard.draw(&v, Touch::default()).save_png("preview/dashboard-locked.png").unwrap();
    ui::dot(v.accent).save_png("preview/dot.png").unwrap();
    ui::beam().save_png("preview/beam.png").unwrap();
}
