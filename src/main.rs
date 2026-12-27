#![cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod games;
mod lang;
mod layout;
#[cfg(target_os = "macos")]
mod mac;
mod store;
mod watcher;

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Notch Shelf runs on macOS only.");
}

#[cfg(test)]
fn testdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("notch-shelf-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
