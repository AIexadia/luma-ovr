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
    ui::photo::corner(ui::ACCENTS[0]).save_png("preview/photo-corner.png").unwrap();
    for h in [ui::photo::Hint::RaiseHands, ui::photo::Hint::PullTrigger, ui::photo::Hint::Saved, ui::photo::Hint::Failed] {
        ui::photo::hint(h, ui::ACCENTS[0]).save_png(format!("preview/photo-{h:?}.png")).unwrap();
    }
    ui::beam().save_png("preview/beam.png").unwrap();
}
