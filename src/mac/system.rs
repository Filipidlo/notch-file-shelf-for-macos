//! Talking to the rest of macOS.
use super::{later, new_screenshot, on_main, with_app, Image};
use crate::{
    games::Front,
    layout::{is_preview_drag, Rect},
    watcher::Watcher,
};
use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyClass, MainThreadMarker};
use objc2_app_kit::*;
use objc2_core_foundation::*;
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::*;
use objc2_image_io::*;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::{
    fs,
    io::Write,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::NonNull,
    sync::Mutex,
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
}

/// Decodes a reduced picture. `None` if the file is not an image.
pub fn thumbnail(path: &Path, max: i32) -> Option<Thumb> {
    let url = CFURL::from_file_path(path)?;
    unsafe {
        let source = CGImageSource::with_url(&url, None)?;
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
        Some(Thumb { image })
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

/// When the corner preview was last seen being dragged.
static PREVIEW_DRAG: Mutex<Option<Instant>> = Mutex::new(None);

/// Follows drags in other apps, for two reasons: to open the island early for
/// files, and to notice the corner preview being dragged. Nothing marks a file
/// dropped from that preview, so the drag just before it is the only clue.
pub fn watch_drags() {
    let pressed = RcBlock::new(|_: NonNull<NSEvent>| {
        let p = NSEvent::mouseLocation();
        follow_drag((p.x, p.y), drag_board().changeCount());
    });
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &pressed);
    if monitor.is_none() {
        log("cannot follow drags");
    }
    std::mem::forget(monitor);
}

fn drag_board() -> Retained<NSPasteboard> {
    NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag })
}

/// `before` is the drag pasteboard's change count from when the button went
/// down; it only moves on once a real drag with contents begins.
fn follow_drag(from: (f64, f64), before: isize) {
    later(40, move |app| {
        if !mouse_down() {
            return;
        }
        let p = NSEvent::mouseLocation();
        let p = (p.x, p.y);
        let preview = NSScreen::screens(app.mtm).iter().any(|s| {
            let f = s.frame();
            is_preview_drag(Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height), from, p)
        });
        if preview {
            *PREVIEW_DRAG.lock().unwrap() = Some(Instant::now());
        }
        let board = drag_board();
        if board.changeCount() != before {
            let files = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
            if board.availableTypeFromArray(&files).is_some() {
                app.file_drag_at(p);
            }
        }
        follow_drag(from, before);
    });
}

/// Whether a screenshot that just appeared was dropped from the corner preview.
/// Without previews, such a drag was the user selecting the area to capture.
pub fn placed_by_hand() -> bool {
    let recent = PREVIEW_DRAG.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(3));
    recent && !instant()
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

/// Describes the full-screen game in front, if there is one.
pub fn full_screen_game(mtm: MainThreadMarker, screen: Rect) -> Option<String> {
    type Options = NSApplicationPresentationOptions;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return None };
    let options = NSApplication::sharedApplication(mtm).currentSystemPresentationOptions();
    let mut front = Front {
        native_full_screen: options.contains(Options::FullScreen),
        menu_bar_removed: options.contains(Options::HideMenuBar),
        covers_screen: covers(app.processIdentifier(), screen),
        ..Front::default()
    };
    if !front.native_full_screen && !front.menu_bar_removed && !front.covers_screen {
        return None;
    }
    if let Some(url) = app.bundleURL().or_else(|| app.executableURL()) {
        front.path = url.path().map(|p| p.to_string()).unwrap_or_default();
        if let Some(bundle) = NSBundle::bundleWithURL(&url) {
            let value = |key| bundle.objectForInfoDictionaryKey(key);
            front.category = value(ns_string!("LSApplicationCategoryType"))
                .and_then(|v| v.downcast::<NSString>().ok())
                .map(|s| s.to_string())
                .unwrap_or_default();
            front.game_mode = [ns_string!("LSSupportsGameMode"), ns_string!("GCSupportsGameMode")]
                .into_iter()
                .filter_map(|k| value(k)?.downcast::<NSNumber>().ok())
                .any(|n| n.boolValue());
        }
    }
    front.hides_island().then(|| {
        format!(
            "{} (native {}, no menu bar {}, covers {}, game {})",
            front.path, front.native_full_screen, front.menu_bar_removed, front.covers_screen, front.is_game()
        )
    })
}

pub fn mouse_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

/// Whether an ordinary window of process `pid` covers the whole screen.
fn covers(pid: i32, screen: Rect) -> bool {
    let which = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(which, 0) else { return false };
    // SAFETY: CFArray and NSArray are the same object to the system.
    let windows = unsafe { &*(&*list as *const CFArray).cast::<NSArray>() };
    let number = |d: &NSDictionary, key: &NSString| {
        d.objectForKey(key).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.doubleValue())
    };
    windows.iter().filter_map(|w| w.downcast::<NSDictionary>().ok()).any(|w| {
        let bounds = w.objectForKey(ns_string!("kCGWindowBounds")).and_then(|b| b.downcast::<NSDictionary>().ok());
        let Some(b) = bounds else { return false };
        number(&w, ns_string!("kCGWindowOwnerPID")) == Some(pid as f64)
            // Ordinary windows only: a drag's picture also travels in a
            // screen-sized window, on a higher layer.
            && number(&w, ns_string!("kCGWindowLayer")) == Some(0.0)
            && number(&w, ns_string!("kCGWindowAlpha")).is_some_and(|a| a > 0.0)
            && number(&b, ns_string!("X")).is_some_and(|x| (x - screen.x).abs() < 1.5)
            && number(&b, ns_string!("Width")).is_some_and(|v| v >= screen.w - 1.0)
            && number(&b, ns_string!("Height")).is_some_and(|v| v >= screen.h - 1.0)
    })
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
