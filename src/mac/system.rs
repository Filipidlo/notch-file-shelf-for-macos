//! Talking to the rest of macOS.
use super::{later, new_screenshot, on_main, with_app, Image};
use crate::{
    games::{self, fills, Front, Owner},
    lang::{t, T},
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
    ffi::{c_char, c_void, CStr},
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
            t(T::FirstTitle),
            t(T::FirstText),
            &[t(T::PreviewOff), t(T::PreviewKeep)],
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

fn window_fills(w: &Window, screen: Rect, notch: f64) -> bool {
    (w.x - screen.x).abs() < 1.5 && fills((w.w, w.h), (screen.w, screen.h), notch)
}

/// Whether the desktop is showing, and what that is based on, for the log.
/// Which app macOS calls the front one is no help: it can lag behind, as after
/// a swipe between screens.
pub fn on_desktop(screen: Rect, notch: f64) -> (bool, String) {
    let space = full_screen_space();
    let seen: Vec<_> = windows()
        .into_iter()
        .filter(|w| w.x < screen.x + screen.w && w.x + w.w > screen.x)
        .map(|w| (owner(w.pid), window_fills(&w, screen, notch), w))
        .collect();
    // The Dock is on layer 20 and the menu bar on 24. Apps may keep their own
    // windows a little above the ordinary layer 0.
    let apps: Vec<_> =
        seen.iter().filter(|s| (0..20).contains(&s.2.layer) && s.2.alpha > 0.0).map(|s| (s.0, s.1)).collect();
    let on = space != Some(true) && games::on_desktop(&apps);
    (on, format!("full-screen space: {space:?}, windows: {seen:?}"))
}

/// A private macOS function, looked up by name since it may be missing.
fn private(name: &CStr) -> Option<NonNull<c_void>> {
    extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    // SAFETY: the handle is RTLD_DEFAULT, meaning everything already loaded.
    NonNull::new(unsafe { dlsym(-2isize as *mut c_void, name.as_ptr()) })
}

fn connection() -> Option<i32> {
    // SAFETY: the signature since OS X 10.7.
    let f: extern "C" fn() -> i32 = unsafe { std::mem::transmute(private(c"CGSMainConnectionID")?) };
    Some(f())
}

/// The id and type of the space in view. `None` also with several displays,
/// where the answer would be ambiguous.
fn current_space() -> Option<(Retained<NSNumber>, i32)> {
    // SAFETY: the signature since OS X 10.7; the caller releases the array.
    let displays = unsafe {
        let copy: extern "C" fn(i32) -> *mut NSArray =
            std::mem::transmute(private(c"CGSCopyManagedDisplaySpaces")?);
        Retained::from_raw(copy(connection()?))?
    };
    if displays.count() != 1 {
        return None;
    }
    let display = displays.objectAtIndex(0).downcast::<NSDictionary>().ok()?;
    let space = display.objectForKey(ns_string!("Current Space"))?.downcast::<NSDictionary>().ok()?;
    let number = |key| space.objectForKey(key)?.downcast::<NSNumber>().ok();
    Some((number(ns_string!("id64"))?, number(ns_string!("type"))?.intValue()))
}

/// Asks macOS directly whether a full-screen app's space is showing.
fn full_screen_space() -> Option<bool> {
    const FULL_SCREEN: i32 = 4;
    current_space().map(|(_, kind)| kind == FULL_SCREEN)
}

/// Whether macOS is really showing this window on the space in view.
pub fn in_sight(window: &NSWindow) -> bool {
    windows().iter().any(|w| w.id as isize == window.windowNumber())
}

/// Puts windows of this app on the space in view by hand.
pub fn add_to_current_space(ours: &[&NSWindow]) -> bool {
    let (Some(add), Some(connection), Some((space, _))) =
        (private(c"CGSAddWindowsToSpaces"), connection(), current_space())
    else {
        return false;
    };
    let ids: Vec<_> = ours.iter().map(|w| NSNumber::new_isize(w.windowNumber())).collect();
    // SAFETY: the signature since OS X 10.8; it only reads the arrays.
    unsafe {
        let add: extern "C" fn(i32, *const NSArray<NSNumber>, *const NSArray<NSNumber>) = std::mem::transmute(add);
        add(connection, &*NSArray::from_retained_slice(&ids), &*NSArray::from_retained_slice(&[space]));
    }
    true
}

fn owner(pid: i32) -> Owner {
    if pid == std::process::id() as i32 {
        return Owner::ThisApp;
    }
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return Owner::Helper;
    };
    if app.bundleIdentifier().is_some_and(|b| b.to_string() == "com.apple.finder") {
        Owner::Finder
    } else if app.activationPolicy() == NSApplicationActivationPolicy::Regular {
        Owner::App
    } else {
        Owner::Helper
    }
}

/// Looks at the app in front. Its identity is only read if it fills the screen.
pub fn front_app(mtm: MainThreadMarker, screen: Rect, notch: f64) -> Front {
    type Options = NSApplicationPresentationOptions;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return Front::default() };
    let options = NSApplication::sharedApplication(mtm).currentSystemPresentationOptions();
    let pid = app.processIdentifier();
    let mut front = Front {
        native_full_screen: options.contains(Options::FullScreen),
        menu_bar_removed: options.contains(Options::HideMenuBar),
        // A drag's picture also travels in a screen-sized window, on a higher layer.
        covers_screen: windows()
            .iter()
            .any(|w| w.pid == pid && w.layer == 0 && w.alpha > 0.0 && window_fills(w, screen, notch)),
        ..Front::default()
    };
    if !front.fills_screen() {
        return front;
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
    front
}

pub fn mouse_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

#[derive(Debug)]
struct Window {
    id: i32,
    pid: i32,
    layer: i32,
    alpha: f64,
    x: f64,
    w: f64,
    h: f64,
}

/// The windows on the current screen, on every layer, front to back.
fn windows() -> Vec<Window> {
    let which = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(which, 0) else { return Vec::new() };
    // SAFETY: CFArray and NSArray are the same object to the system.
    let list = unsafe { &*(&*list as *const CFArray).cast::<NSArray>() };
    let number = |d: &NSDictionary, key: &NSString| {
        d.objectForKey(key).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.doubleValue())
    };
    let read = |w: &NSDictionary| {
        let b = w.objectForKey(ns_string!("kCGWindowBounds"))?.downcast::<NSDictionary>().ok()?;
        Some(Window {
            id: number(w, ns_string!("kCGWindowNumber"))? as i32,
            pid: number(w, ns_string!("kCGWindowOwnerPID"))? as i32,
            layer: number(w, ns_string!("kCGWindowLayer")).unwrap_or(0.0) as i32,
            alpha: number(w, ns_string!("kCGWindowAlpha")).unwrap_or(1.0),
            x: number(&b, ns_string!("X"))?,
            w: number(&b, ns_string!("Width"))?,
            h: number(&b, ns_string!("Height"))?,
        })
    };
    list.iter()
        .filter_map(|w| read(&*w.downcast::<NSDictionary>().ok()?))
        // Some apps keep tiny helper windows around.
        .filter(|w| w.w >= 150.0 && w.h >= 100.0)
        .collect()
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
        alert(mtm, t(T::LoginFailed), &format!("{text}\n\n{}", t(T::LoginFailedText)), &["OK"]);
    }
}
