//! The Settings window. The app deliberately does not enter the Dock while it
//! is open: macOS lets only apps without a Dock icon show new windows over
//! other apps' full-screen spaces, and the island has to work there.
use super::{look, system, views::Swatch, App};
use crate::lang::{t, Lang, HALOS, T};
use objc2::{rc::Retained, runtime::{AnyObject, ProtocolObject}, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;

const W: f64 = 500.0;
const H: f64 = 564.0;
const EDGE: f64 = 20.0;
const PAD: f64 = 16.0;

/// Positions count down from the top of the window.
fn at(x: f64, top: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, H - top - h), NSSize::new(w, h))
}

pub fn show(app: &App) {
    let mtm = app.mtm;
    let ns_app = NSApplication::sharedApplication(mtm);
    let window = app.settings.get_or_init(|| {
        let w = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(W, H)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { w.setReleasedWhenClosed(false) };
        // Opens where the user is, over a full-screen app too.
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        w.setDelegate(Some(ProtocolObject::from_ref(&*app.delegate)));
        w.center();
        w
    });
    refresh(app);
    #[allow(deprecated)]
    ns_app.activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
}

pub fn closed(mtm: MainThreadMarker) {
    if NSColorPanel::sharedColorPanelExists(mtm) {
        NSColorPanel::sharedColorPanel(mtm).orderOut(None);
    }
    // Hands the keyboard back to the app the user was in.
    NSApplication::sharedApplication(mtm).deactivate();
}

/// Rebuilds the contents, so that every text is in the current language.
pub fn refresh(app: &App) {
    let Some(window) = app.settings.get() else { return };
    let mtm = app.mtm;
    let target: &AnyObject = &app.delegate;
    window.setTitle(&NSString::from_str(t(T::SettingsTitle)));
    main_menu(app);

    let page = NSView::new(mtm);
    page.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(W, H)));
    let text = |s: &str, size: f64, bold: bool, faint: bool, frame: NSRect| {
        let l = NSTextField::wrappingLabelWithString(&NSString::from_str(s), mtm);
        l.setSelectable(false);
        let font = if bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
        l.setFont(Some(&font));
        let color = if faint { NSColor::secondaryLabelColor() } else { NSColor::labelColor() };
        l.setTextColor(Some(&color));
        l.setFrame(frame);
        page.addSubview(&l);
    };
    let card = |top: f64, h: f64| {
        let b = NSBox::new(mtm);
        b.setBoxType(NSBoxType::Custom);
        b.setTitlePosition(NSTitlePosition::NoTitle);
        b.setBorderWidth(0.0);
        b.setCornerRadius(12.0);
        b.setFillColor(&NSColor::controlBackgroundColor());
        b.setFrame(at(EDGE, top, W - 2.0 * EDGE, h));
        page.addSubview(&b);
    };
    let left = EDGE + PAD;
    let right = W - EDGE - PAD;

    if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
        let v = NSImageView::imageViewWithImage(&icon, mtm);
        v.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        v.setFrame(at(EDGE, 18.0, 56.0, 56.0));
        page.addSubview(&v);
    }
    text("Notch Shelf", 20.0, true, false, at(88.0, 22.0, 360.0, 26.0));
    let version = format!("{} {}", t(T::Version), env!("CARGO_PKG_VERSION"));
    text(&version, 12.0, false, true, at(88.0, 50.0, 360.0, 17.0));

    // Language and appearance
    card(90.0, 96.0);
    text(t(T::Language), 13.0, false, false, at(left, 106.0, 200.0, 18.0));
    let languages = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        at(right - 170.0, 101.0, 170.0, 26.0),
        false,
    );
    for (n, l) in Lang::ALL.into_iter().enumerate() {
        languages.addItemWithTitle(&NSString::from_str(l.name()));
        if l == Lang::current() {
            languages.selectItemAtIndex(n as isize);
        }
    }
    act(&languages, target, sel!(languageChosen:));
    page.addSubview(&languages);

    text(t(T::Appearance), 13.0, false, false, at(left, 150.0, 200.0, 18.0));
    let labels = [T::Dark, T::Light].map(|k| NSString::from_str(t(k)));
    let looks = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(sel!(appearanceChosen:)),
            mtm,
        )
    };
    looks.setSelectedSegment(look::is_light() as isize);
    looks.setFrame(at(right - 170.0, 146.0, 170.0, 26.0));
    page.addSubview(&looks);

    // Halo
    card(200.0, 162.0);
    text(t(T::Halo), 13.0, false, false, at(left, 214.0, 400.0, 18.0));
    text(t(T::HaloDetail), 11.0, false, true, at(left, 234.0, right - left, 16.0));
    let none = std::iter::once((T::NoHalo, None));
    for (n, (name, color)) in none.chain(HALOS.map(|(k, c)| (k, Some(c)))).enumerate() {
        let s = Swatch::new(mtm, color);
        s.setFrame(at(left + n as f64 * 35.0, 266.0, 28.0, 28.0));
        s.setToolTip(Some(&NSString::from_str(t(name))));
        page.addSubview(&s);
    }
    let well = NSColorWell::new(mtm);
    well.setColor(&look::color(look::halo().unwrap_or(HALOS[0].1)));
    well.setToolTip(Some(&NSString::from_str(t(T::CustomColor))));
    well.setFrame(at(right - 48.0, 267.0, 48.0, 26.0));
    act(&well, target, sel!(haloColorPicked:));
    page.addSubview(&well);

    text(t(T::ShowHalo), 13.0, false, false, at(left, 322.0, 200.0, 18.0));
    let when = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        at(right - 200.0, 317.0, 200.0, 26.0),
        false,
    );
    for k in [T::HaloAlways, T::HaloDesktop] {
        when.addItemWithTitle(&NSString::from_str(t(k)));
    }
    when.selectItemAtIndex(look::halo_on_desktop_only() as isize);
    act(&when, target, sel!(haloPlaceChosen:));
    page.addSubview(&when);

    // Switches
    card(376.0, 146.0);
    let switch = |top: f64, on: bool, action| {
        let s = NSSwitch::new(mtm);
        s.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        let size = s.fittingSize();
        s.setFrame(at(right - size.width, top, size.width, size.height));
        act(&s, target, action);
        page.addSubview(&s);
    };
    text(t(T::Instant), 13.0, false, false, at(left, 392.0, 330.0, 18.0));
    text(t(T::InstantDetail), 11.0, false, true, at(left, 412.0, 340.0, 32.0));
    switch(390.0, system::instant(), sel!(toggleInstant:));
    if let Some(on) = system::opens_at_login() {
        text(t(T::Login), 13.0, false, false, at(left, 476.0, 330.0, 18.0));
        switch(473.0, on, sel!(toggleLogin:));
    }
    window.setContentView(Some(&page));
    mark_halo(app);
}

/// Shows which halo is in use, without rebuilding the window.
pub fn mark_halo(app: &App) {
    let Some(page) = app.settings.get().and_then(|w| w.contentView()) else { return };
    let halo = look::halo();
    for v in page.subviews().iter() {
        match v.downcast::<Swatch>() {
            Ok(s) => s.mark(halo),
            Err(v) => {
                if let (Ok(well), Some(c)) = (v.downcast::<NSColorWell>(), halo) {
                    if !well.isActive() {
                        well.setColor(&look::color(c));
                    }
                }
            }
        }
    }
}

fn act(control: &NSControl, target: &AnyObject, action: objc2::runtime::Sel) {
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

/// Never seen without a Dock icon, but it makes ⌘W and ⌘Q work.
fn main_menu(app: &App) {
    let mtm = app.mtm;
    let bar = NSMenu::new(mtm);
    let holder = NSMenuItem::new(mtm);
    let menu = NSMenu::new(mtm);
    let add = |title: T, action, key: &NSString| -> Retained<NSMenuItem> {
        unsafe { menu.addItemWithTitle_action_keyEquivalent(&NSString::from_str(t(title)), Some(action), key) }
    };
    // Without a target it goes to whichever window is in front.
    add(T::CloseWindow, sel!(performClose:), ns_string!("w"));
    let quit = add(T::Quit, sel!(quit:), ns_string!("q"));
    unsafe { quit.setTarget(Some(&app.delegate)) };
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}
