//! The dashboard tab's page about new versions of the app.

use super::draw::*;
use super::{Action, Touch, View};
use crate::update::{own_news, Phase, Version};

const LEFT: f32 = 90.0;
const BACK: Rect = Rect::new(1250.0, 74.0, 160.0, 88.0);
const NEWS: Rect = Rect::new(LEFT, 232.0, 1320.0, 452.0);
const MORE: Rect = Rect::new(1236.0, 250.0, 156.0, 66.0);
const AUTO: Rect = Rect::new(LEFT, 716.0, 900.0, 108.0);
const GO: Rect = Rect::new(1016.0, 724.0, 394.0, 92.0);
const SIZE: f32 = 28.0;
const STEP: f32 = 41.0;
const LINES: usize = 8;

/// The button on the dashboard tab's first page that leads here.
pub const OPEN: Rect = Rect::new(1090.0, 74.0, 320.0, 88.0);

/// What that button says, and whether it is worth a look.
pub fn label(view: &View) -> (String, bool) {
    let u = &view.update;
    match (&u.phase, &u.offer) {
        (Phase::Ready, Some(o)) => (format!("{} is ready", o.version), true),
        (Phase::Found, Some(o)) => (format!("{} is out", o.version), true),
        _ if u.updated => ("What's new".into(), true),
        _ => ("Updates".into(), false),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Heading,
    /// The first line of a point.
    Point,
    Text,
}

/// Some words that are bold or not, one after the other.
type Line = (Kind, Vec<(bool, String)>);

/// Breaks the little Markdown of a changelog into lines that fit.
fn lines(text: &str, width: f32) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for row in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (kind, row) = match (row.trim_start_matches('#'), row.strip_prefix("- ")) {
            (title, _) if title.len() < row.len() => (Kind::Heading, title.trim()),
            (_, Some(point)) => (Kind::Point, point),
            _ => (Kind::Text, row),
        };
        out.push((kind, Vec::new()));
        let mut x = 0.0;
        for (i, part) in row.replace('`', "").split("**").enumerate() {
            let bold = i % 2 == 1 || kind == Kind::Heading;
            // Keeps the spaces, so that nothing is glued together or torn apart.
            for word in part.split_inclusive(' ') {
                if x + Canvas::text_width(face(bold), SIZE, word.trim_end()) > width && x > 0.0 {
                    out.push((Kind::Text, Vec::new()));
                    x = 0.0;
                }
                x += Canvas::text_width(face(bold), SIZE, word);
                if let Some((_, line)) = out.last_mut() {
                    match line.last_mut().filter(|w| w.0 == bold) {
                        Some((_, words)) => words.push_str(word),
                        None => line.push((bold, word.into())),
                    }
                }
            }
        }
    }
    out
}

fn face(bold: bool) -> Face {
    Face::Body(if bold { 650.0 } else { 400.0 })
}

fn news(view: &View) -> Vec<Line> {
    let own = own_news();
    lines(view.update.offer.as_ref().map_or(own, |o| &o.news), NEWS.w - 100.0)
}

pub fn targets(view: &View) -> Vec<(Action, Rect)> {
    let mut t = vec![(Action::ToggleUpdates, BACK), (Action::ToggleAutoUpdate, AUTO), (Action::UpdateNow, GO)];
    if news(view).len() > LINES {
        t.push((Action::MoreNews, MORE));
    }
    t
}

fn status(view: &View) -> String {
    let (u, have) = (&view.update, Version::current());
    let new = u.offer.as_ref().map(|o| o.version.to_string()).unwrap_or_default();
    match u.phase {
        Phase::Ready if u.trouble => format!("Version {new} could not replace this one. Another program may be using the app's files."),
        Phase::Ready if view.auto_update => format!("Version {new} is ready. It goes in when you close Luma OVR, or restart now."),
        Phase::Ready => format!("Version {new} is ready. Restart to use it."),
        Phase::Found => format!("Version {new} is out. You have {have}."),
        Phase::Fetching(done) => format!("Getting version {new}: {done}%"),
        Phase::Looking => format!("You have {have}. Checking for a newer one\u{2026}"),
        Phase::Newest => format!("You have {have}, the newest version."),
        Phase::Failed(why) => format!("{why} You have {have}."),
        Phase::Unknown => format!("You have version {have}."),
    }
}

pub fn draw(c: &mut Canvas, view: &View, page: usize, touch: Touch) {
    let (u, accent) = (&view.update, view.theme.accent);
    c.text(Face::Title(400.0), 60.0, (LEFT, 118.0), INK, "Updates");
    c.text(Face::Body(400.0), 32.0, (LEFT, 186.0), SOFT, &Canvas::fit(Face::Body(400.0), 32.0, 1320.0, &status(view)));
    let (x, y) = c.key(BACK, 28.0, key_state(touch, Action::ToggleUpdates, None)).center();
    c.text_centered(Face::Body(600.0), 30.0, (x, y), INK, "Done");

    c.flat(NEWS, 40.0, [255, 255, 255, 12]);
    let version = u.offer.as_ref().map_or(Version::current(), |o| o.version);
    c.text(Face::Title(400.0), 34.0, (NEWS.x + 36.0, MORE.y + MORE.h / 2.0), INK, &format!("New in {version}"));
    let lines = news(view);
    let pages = lines.len().div_ceil(LINES).max(1);
    if pages > 1 {
        let (x, y) = c.key(MORE, 24.0, key_state(touch, Action::MoreNews, None)).center();
        c.text_centered(Face::Body(600.0), 26.0, (x - 14.0, y), INK, &format!("{} of {pages}", page % pages + 1));
        c.icon(icon::NEXT, (MORE.x + MORE.w - 32.0, y), 24.0, SOFT);
    }
    for (i, (kind, words)) in lines.iter().skip(page % pages * LINES).take(LINES).enumerate() {
        let y = 354.0 + i as f32 * STEP;
        if *kind == Kind::Point {
            c.circle(NEWS.x + 44.0, y + 1.0, 5.0, with(accent, 255));
        }
        let mut x = NEWS.x + if *kind == Kind::Heading { 36.0 } else { 66.0 };
        for (bold, words) in words {
            x = c.text(face(*bold), SIZE, (x, y), if *bold { INK } else { SOFT }, words);
        }
    }

    c.flat(AUTO, 34.0, [255, 255, 255, if touch.hovers(Action::ToggleAutoUpdate) { 30 } else { 15 }]);
    let how = if view.auto_update {
        "New versions come by themselves and go in when you close the app."
    } else {
        "Checks for a new version only when you press the button."
    };
    c.text(Face::Body(600.0), 28.0, (AUTO.x + 26.0, AUTO.y + 36.0), INK, "Update automatically");
    c.text(Face::Body(400.0), 24.0, (AUTO.x + 26.0, AUTO.y + 74.0), SOFT, how);
    c.switch(AUTO.x + AUTO.w - 128.0, AUTO.y + 24.0, view.auto_update, accent);

    let (text, strong) = match u.phase {
        Phase::Ready => ("Restart now", true),
        Phase::Found => ("Update now", true),
        Phase::Fetching(_) => ("Downloading\u{2026}", false),
        Phase::Looking => ("Checking\u{2026}", false),
        Phase::Failed(_) => ("Try again", false),
        _ => ("Check for updates", false),
    };
    let on = strong.then_some(accent);
    let (x, y) = c.key(GO, 28.0, key_state(touch, Action::UpdateNow, on)).center();
    c.text_centered(Face::Body(600.0), 30.0, (x, y), on.map_or(INK, ink_on), text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_is_broken_into_lines_that_fit() {
        let text = "### 0.8.0\n\n- **Screens:** put your monitors and `windows` anywhere around you, **really**.\n\nPlain words";
        let l = lines(text, 400.0);
        assert_eq!(l[0], (Kind::Heading, vec![(true, "0.8.0".into())]));
        assert_eq!((l[1].0, l[1].1[0].clone()), (Kind::Point, (true, "Screens:".into())));
        assert_eq!(l.last().unwrap(), &(Kind::Text, vec![(false, "Plain words".into())]));
        for (_, words) in &l {
            let w: f32 = words.iter().map(|(b, t)| Canvas::text_width(face(*b), SIZE, t.trim_end())).sum();
            assert!(w <= 400.0, "{words:?}");
        }
        let all: String = l[1..l.len() - 1].iter().flat_map(|l| &l.1).map(|w| w.1.as_str()).collect();
        assert_eq!(all, "Screens: put your monitors and windows anywhere around you, really.");
        assert!(lines("", 400.0).is_empty());
    }
}
