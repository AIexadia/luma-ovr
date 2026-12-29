//! Every version says what is new in it.

#[test]
fn this_version_is_in_the_changelog() {
    let heading = format!("\n## {}\n\n", env!("CARGO_PKG_VERSION"));
    let text = include_str!("../CHANGELOG.md").replace("\r\n", "\n");
    let news = text.split_once(&heading).map(|(_, rest)| rest.split("\n## ").next().unwrap_or("").trim());
    assert!(news.is_some_and(|n| !n.is_empty()), "add a section for this version to CHANGELOG.md");
}
