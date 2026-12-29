//! Gives the finished exe its icon. Needs Windows' own tools, so other systems
//! skip it.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let for_windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|t| t == "windows");
    if cfg!(windows) && for_windows {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set("FileDescription", "Luma OVR").set("ProductName", "Luma OVR");
        // Which code it was made from, for the script that makes releases.
        if let Ok(commit) = std::env::var("GITHUB_SHA") {
            r.set("Comments", &commit);
        }
        r.compile().expect("the icon could not be added");
    }
}
