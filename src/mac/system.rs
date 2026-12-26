//! Talking to the rest of macOS.
use super::{later, new_screenshot, on_main, with_app, Image};
use crate::watcher::Watcher;
use objc2::{rc::Retained, runtime::AnyClass, MainThreadMarker};
use objc2_app_kit::*;
use objc2_core_foundation::*;
use objc2_core_graphics::CGImage;
use objc2_foundation::*;
use objc2_image_io::*;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::{
    fs,
    io::Write,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from(NSHomeDirectory().to_string()), PathBuf::from)
}

pub fn log_path() -> PathBuf {
    home().join("Library/Logs/Notch Shelf.log")
}

pub fn log(message: &str) {
    let path = log_path();
    let big = fs::metadata(&path).is_ok_and(|m| m.len() > 500_000);
    let file = fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(path);
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{} {message}", NSDate::now().description());
    }
}

pub struct Thumb {
    pub image: Image,
    /// Size of the original, not of `image`.
    pub pixels: (f64, f64),
}

/// Decodes a reduced picture. `None` if the file is not an image.
pub fn thumbnail(path: &Path, max: i32) -> Option<Thumb> {
    let url = CFURL::from_file_path(path)?;
    unsafe {
        let source = CGImageSource::with_url(&url, None)?;
        let full = source.image_at_index(0, None)?;
        let pixels = (CGImage::width(Some(&full)) as f64, CGImage::height(Some(&full)) as f64);
        let yes = CFBoolean::new(true);
        let max = CFNumber::new_i32(max);
        let options = CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceShouldCacheImmediately,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[yes.as_ref(), yes.as_ref(), yes.as_ref(), max.as_ref()],
        );
        let image = source.thumbnail_at_index(0, Some(options.as_opaque()))?;
        Some(Thumb { image, pixels })
    }
}

pub fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

pub fn open(path: &Path) {
    NSWorkspace::sharedWorkspace().openURL(&file_url(path));
}
pub fn reveal(path: &Path) {
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[file_url(path)]));
}

/// Moves the shelf's copy to the Trash, so a slip can be undone.
pub fn trash(path: &Path) {
    match NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&file_url(path), None) {
        // Only ever removes the now-empty per-item folder.
        Ok(()) => drop(path.parent().map(fs::remove_dir)),
        Err(e) => log(&format!("moving to Trash failed: {}", e.localizedDescription())),
    }
}

pub fn alert(mtm: MainThreadMarker, title: &str, text: &str, buttons: &[&str]) -> usize {
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(title));
    a.setInformativeText(&NSString::from_str(text));
    for b in buttons {
        a.addButtonWithTitle(&NSString::from_str(b));
    }
    (a.runModal() - NSAlertFirstButtonReturn).max(0) as usize
}

// MARK: Screenshot settings

const CAPTURE: &str = "com.apple.screencapture";

fn capture_pref(key: &str) -> Option<CFRetained<CFPropertyList>> {
    let app = CFString::from_str(CAPTURE);
    CFPreferencesAppSynchronize(&app);
    CFPreferencesCopyAppValue(&CFString::from_str(key), &app)
}

fn screenshot_folder() -> PathBuf {
    let set = capture_pref("location")
        .and_then(|v| v.downcast::<CFString>().ok())
        .map(|s| s.to_string())
        .map(|s| match s.strip_prefix("~/") {
            Some(rest) => home().join(rest),
            None => PathBuf::from(s),
        });
    // macOS falls back to the Desktop too when the folder is gone.
    set.filter(|p| p.is_dir()).unwrap_or_else(|| home().join("Desktop"))
}

/// With the corner preview off, macOS saves screenshots at once instead of
/// after about five seconds.
pub fn instant() -> bool {
    capture_pref("show-thumbnail")
        .and_then(|v| v.downcast::<CFBoolean>().ok())
        .is_some_and(|b| !b.as_bool())
}

pub fn set_instant(on: bool) {
    let value = if on { "false" } else { "true" };
    let done = Command::new("/usr/bin/defaults")
        .args(["write", CAPTURE, "show-thumbnail", "-bool", value])
        .status();
    if !done.as_ref().is_ok_and(|s| s.success()) {
        log(&format!("changing the preview setting failed: {done:?}"));
    }
}

pub fn first_run(mtm: MainThreadMarker) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = ns_string!("askedAboutInstant");
    if defaults.boolForKey(key) {
        return;
    }
    if !instant() {
        let choice = alert(
            mtm,
            "Make screenshots fly in instantly?",
            "macOS shows a small preview in the corner and holds each screenshot for about 5 seconds. \
             Turning that preview off lets screenshots go to the shelf right away.\n\n\
             This changes a macOS setting. You can switch it back any time from the Notch Shelf menu.",
            &["Turn Off Preview", "Keep Preview"],
        );
        if choice == 0 {
            set_instant(true);
        }
    }
    defaults.setBool_forKey(true, key);
    later(300, |app| app.show_briefly());
}

/// macOS tags its own screenshots, whatever language names them.
fn is_screenshot(path: &Path) -> bool {
    let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let tag = c"com.apple.metadata:kMDItemIsScreenCapture";
    unsafe { libc::getxattr(p.as_ptr(), tag.as_ptr(), std::ptr::null_mut(), 0, 0, 0) > 0 }
}

pub fn watch_screenshots() {
    let mut root = PathBuf::new();
    with_app(|app| root = app.store.borrow().root().to_owned());
    std::thread::spawn(move || {
        let mut watcher = Watcher::new(screenshot_folder());
        log(&format!("watching {}", watcher.dir().display()));
        let mut checked = Instant::now();
        let mut blocked = false;
        loop {
            if checked.elapsed() > Duration::from_secs(5) {
                checked = Instant::now();
                let dir = screenshot_folder();
                if dir != watcher.dir() {
                    log(&format!("now watching {}", dir.display()));
                    watcher = Watcher::new(dir);
                }
            }
            // The first look can wait here while macOS asks for permission.
            let result = objc2::rc::autoreleasepool(|_| watcher.tick(&is_screenshot));
            if result.is_err() != blocked {
                blocked = result.is_err();
                log(&format!("screenshots folder: {:?}", result.as_ref().err()));
                on_main(move |app| app.set_folder_blocked(blocked));
            }
            for path in result.unwrap_or_default() {
                objc2::rc::autoreleasepool(|_| new_screenshot(&root, &path));
            }
            let ms = if blocked { 2000 } else if watcher.busy() { 120 } else { 300 };
            std::thread::sleep(Duration::from_millis(ms));
        }
    });
}

pub fn open_privacy_settings() {
    let url = ns_string!("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders");
    if let Some(u) = NSURL::URLWithString(url) {
        NSWorkspace::sharedWorkspace().openURL(&u);
    }
}

/// Without this macOS may slow the app's timers down when it is idle.
pub fn stay_awake_for_events() {
    let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        ns_string!("Watching for screenshots"),
    );
    std::mem::forget(token);
}

// MARK: Open at login

/// `None` where macOS is too old to offer it (before 13).
pub fn opens_at_login() -> Option<bool> {
    AnyClass::get(c"SMAppService")?;
    Some(unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled)
}

pub fn toggle_login(mtm: MainThreadMarker) {
    let Some(on) = opens_at_login() else { return };
    let result = unsafe {
        let service = SMAppService::mainAppService();
        if on { service.unregisterAndReturnError() } else { service.registerAndReturnError() }
    };
    if let Err(e) = result {
        let text = e.localizedDescription().to_string();
        log(&format!("open at login: {text}"));
        alert(mtm, "Couldn't change Open at Login", &format!("{text}\n\nMake sure Notch Shelf is in your Applications folder."), &["OK"]);
    }
}
