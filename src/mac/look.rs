//! The user's choices of language, theme and halo, and the colours they lead to.
use crate::lang::{rgb_from_text, rgb_to_text, Lang, Rgb};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::sync::atomic::{AtomicBool, Ordering};

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn load() {
    let saved = NSUserDefaults::standardUserDefaults();
    let chosen = saved.stringForKey(ns_string!("language")).and_then(|s| Lang::from_code(&s.to_string()));
    let system = || NSLocale::preferredLanguages().iter().find_map(|s| Lang::from_code(&s.to_string()));
    chosen.or_else(system).unwrap_or(Lang::English).make_current();
    LIGHT.store(saved.boolForKey(ns_string!("lightMode")), Ordering::Relaxed);
}

pub fn set_language(lang: Lang) {
    lang.make_current();
    save(ns_string!("language"), lang.code());
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}
pub fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
    NSUserDefaults::standardUserDefaults().setBool_forKey(light, ns_string!("lightMode"));
}

pub fn halo() -> Option<Rgb> {
    let s = NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("halo"))?;
    rgb_from_text(&s.to_string())
}
pub fn save_halo(color: Option<Rgb>) {
    save(ns_string!("halo"), &rgb_to_text(color));
}

/// Whether the halo stays away from full-screen apps.
pub fn halo_on_desktop_only() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("haloDesktopOnly"))
}
pub fn set_halo_on_desktop_only(only: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(only, ns_string!("haloDesktopOnly"));
}

fn save(key: &NSString, value: &str) {
    unsafe { NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&NSString::from_str(value)), key) };
}

pub fn color([r, g, b]: Rgb) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// What the island is made of.
pub fn island() -> Retained<NSColor> {
    color(if is_light() { [0.96, 0.96, 0.97] } else { [0.0, 0.0, 0.0] })
}
/// Everything drawn on the island: white on dark, black on light.
pub fn ink(a: f64) -> Retained<NSColor> {
    let v = if is_light() { 0.0 } else { 1.0 };
    NSColor::colorWithSRGBRed_green_blue_alpha(v, v, v, a)
}

/// Makes the app's own windows, menus and alerts follow the theme.
pub fn apply_to_app(mtm: MainThreadMarker) {
    let name = unsafe { if is_light() { NSAppearanceNameAqua } else { NSAppearanceNameDarkAqua } };
    let look = NSAppearance::appearanceNamed(name);
    NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
}
