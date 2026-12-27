//! The Objective-C classes AppKit talks to.
use super::{anim, later, launch, look, settings, system, white, with_app, Image};
use crate::{
    lang::{t, Lang, Rgb, T},
    layout::{TILE_H, TILE_RADIUS, TILE_W},
    store::{Item, Kind},
};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::{AnyClass, AnyObject, ProtocolObject}, AnyThread, ClassType, DefinedClass,
    MainThreadMarker, MainThreadOnly, Message,
};
use objc2_app_kit::*;
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{CGImage, CGMutablePath, CGPath};
use objc2_foundation::*;
use objc2_quartz_core::*;
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::{Path, PathBuf},
};

const ZERO: NSRect = NSRect::ZERO;

fn track(view: &NSView) {
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            ZERO,
            NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect,
            Some(view),
            None,
        )
    };
    view.addTrackingArea(&area);
}

/// Regular files in a drag from another app. Empty for our own drags.
fn dropped_files(info: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<PathBuf> {
    if info.draggingSource().is_some() {
        return Vec::new();
    }
    let classes = NSArray::from_slice(&[NSURL::class() as &AnyClass]);
    let only_files = NSNumber::new_bool(true);
    let found = unsafe {
        let options = NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSPasteboardURLReadingFileURLsOnlyKey],
            &[only_files.as_ref()],
        );
        info.draggingPasteboard().readObjectsForClasses_options(&classes, Some(&options))
    };
    found
        .into_iter()
        .flat_map(|a| a.to_vec())
        .filter_map(|o| o.downcast::<NSURL>().ok())
        .filter_map(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
        .filter(|p| p.is_file())
        .collect()
}

fn drag_entered(info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
    if dropped_files(info).is_empty() {
        return NSDragOperation::None;
    }
    with_app(|app| {
        app.open();
        app.glow(true);
    });
    NSDragOperation::Copy
}

fn drag_dropped(info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
    let files = dropped_files(info);
    let any = !files.is_empty();
    with_app(|app| if any { app.accept(files) } else { app.glow(false) });
    any
}

fn accept_files(view: &NSView) {
    view.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
}

// MARK: The window that waits on the notch

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond main-thread use.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfCatcher"]
    pub struct Catcher;

    unsafe impl NSObjectProtocol for Catcher {}

    impl Catcher {
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _e: &NSEvent) {
            with_app(|app| app.open());
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _e: &NSEvent) {
            with_app(|app| app.open());
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, e: &NSEvent) {
            with_app(|app| app.menu(None, e, self));
        }
    }

    unsafe impl NSDraggingDestination for Catcher {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            drag_entered(info)
        }
        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            drag_dropped(info)
        }
    }
);

impl Catcher {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let v: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: ZERO] };
        v.setWantsLayer(true);
        if let Some(l) = v.layer() {
            // Black on the black notch; a small pill on screens without one.
            l.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
            l.setCornerRadius(10.0);
            l.setMaskedCorners(CACornerMask::LayerMinXMinYCorner | CACornerMask::LayerMaxXMinYCorner);
        }
        track(&v);
        accept_files(&v);
        v
    }
}

// MARK: The open shelf

define_class!(
    // SAFETY: as above.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfRoot"]
    pub struct Root;

    unsafe impl NSObjectProtocol for Root {}

    impl Root {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, e: &NSEvent) {
            // A plain mouse wheel only turns vertically; let it scroll too.
            let (x, y) = (e.scrollingDeltaX(), e.scrollingDeltaY());
            let d = if x.abs() >= y.abs() { x } else { y };
            let d = if e.hasPreciseScrollingDeltas() { d } else { d * 24.0 };
            with_app(|app| app.scroll_by(d));
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, e: &NSEvent) {
            with_app(|app| app.menu(None, e, self));
        }
    }

    unsafe impl NSDraggingDestination for Root {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            drag_entered(info)
        }
        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            with_app(|app| app.glow(false));
        }
        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            drag_dropped(info)
        }
    }
);

impl Root {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let v: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: ZERO] };
        v.setWantsLayer(true);
        accept_files(&v);
        v
    }
}

// MARK: Cut and Copy

define_class!(
    // SAFETY: as above.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfChoice"]
    #[ivars = bool]
    pub struct Choice;

    unsafe impl NSObjectProtocol for Choice {}

    impl Choice {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        // The icon and labels are decoration; every click is for the button.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, p: NSPoint) -> *const NSView {
            let f = self.frame();
            let inside = p.x >= f.origin.x
                && p.x < f.origin.x + f.size.width
                && p.y >= f.origin.y
                && p.y < f.origin.y + f.size.height;
            if inside && !self.isHidden() { &**self } else { std::ptr::null() }
        }
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _e: &NSEvent) {
            self.shade(0.26);
        }
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _e: &NSEvent) {
            self.shade(0.14);
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _e: &NSEvent) {
            self.shade(0.38);
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            self.shade(0.14);
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let size = self.bounds().size;
            if p.x >= 0.0 && p.y >= 0.0 && p.x <= size.width && p.y <= size.height {
                with_app(|app| app.choose(*self.ivars()));
            }
        }
    }
);

impl Choice {
    pub fn new(mtm: MainThreadMarker, cut: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(cut);
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: ZERO] };
        v.setWantsLayer(true);
        if let Some(l) = v.layer() {
            l.setCornerRadius(TILE_RADIUS);
        }
        track(&v);
        v.fill();
        v
    }

    /// Draws the button in the current language and theme.
    pub fn fill(&self) {
        let mtm = self.mtm();
        for old in self.subviews().iter() {
            old.removeFromSuperview();
        }
        self.shade(0.14);
        let (title, detail, symbol) = if *self.ivars() {
            (T::Cut, T::CutDetail, ns_string!("scissors"))
        } else {
            (T::Copy, T::CopyDetail, ns_string!("doc.on.doc"))
        };
        let rect = |x, y, w, h| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
        if let Some(i) = NSImage::imageWithSystemSymbolName_accessibilityDescription(symbol, None) {
            let icon = NSImageView::imageViewWithImage(&i, mtm);
            icon.setContentTintColor(Some(&look::ink(0.95)));
            icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            icon.setFrame(rect(20.0, (TILE_H - 26.0) / 2.0, 26.0, 26.0));
            self.addSubview(&icon);
        }
        for (text, font, tone, y, h) in [
            (title, NSFont::boldSystemFontOfSize(15.0), 0.95, 42.0, 20.0),
            (detail, NSFont::systemFontOfSize(11.0), 0.6, 24.0, 16.0),
        ] {
            let label = NSTextField::labelWithString(&NSString::from_str(t(text)), mtm);
            label.setFont(Some(&font));
            label.setTextColor(Some(&look::ink(tone)));
            label.setFrame(rect(60.0, y, 205.0, h));
            self.addSubview(&label);
        }
    }

    fn shade(&self, tone: f64) {
        if let Some(l) = self.layer() {
            l.setBackgroundColor(Some(&look::ink(tone).CGColor()));
        }
    }
}

// MARK: A halo colour in Settings

define_class!(
    // SAFETY: as above.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfSwatch"]
    #[ivars = (Option<Rgb>, Retained<CAShapeLayer>)]
    pub struct Swatch;

    unsafe impl NSObjectProtocol for Swatch {}

    impl Swatch {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        // Present so that the matching mouseUp: comes here.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _e: &NSEvent) {}
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _e: &NSEvent) {
            with_app(|app| app.set_halo(self.ivars().0));
        }
    }
);

impl Swatch {
    /// `None` is the choice of no halo, drawn as a crossed-out circle.
    pub fn new(mtm: MainThreadMarker, color: Option<Rgb>) -> Retained<Self> {
        let ring = CAShapeLayer::layer();
        let this = Self::alloc(mtm).set_ivars((color, ring.clone()));
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: ZERO] };
        v.setWantsLayer(true);
        let Some(host) = v.layer() else { return v };
        let dot = CAShapeLayer::layer();
        let circle = |inset: f64| unsafe {
            let side = 28.0 - 2.0 * inset;
            let r = CGRect::new(NSPoint::new(inset, inset), NSSize::new(side, side));
            CGPath::with_ellipse_in_rect(r, std::ptr::null())
        };
        dot.setPath(Some(&circle(4.0)));
        dot.setLineWidth(1.0);
        dot.setStrokeColor(Some(&look::ink(0.25).CGColor()));
        dot.setFillColor(Some(&color.map_or_else(NSColor::clearColor, look::color).CGColor()));
        host.addSublayer(&dot);
        if color.is_none() {
            let slash = CAShapeLayer::layer();
            let p = CGMutablePath::new();
            unsafe {
                CGMutablePath::move_to_point(Some(&p), std::ptr::null(), 7.0, 7.0);
                CGMutablePath::add_line_to_point(Some(&p), std::ptr::null(), 21.0, 21.0);
            }
            slash.setPath(Some(&p));
            slash.setLineWidth(1.5);
            slash.setStrokeColor(Some(&look::ink(0.5).CGColor()));
            host.addSublayer(&slash);
        }
        ring.setPath(Some(&circle(1.0)));
        ring.setLineWidth(2.0);
        ring.setFillColor(None);
        ring.setStrokeColor(Some(&look::ink(0.85).CGColor()));
        host.addSublayer(&ring);
        v
    }

    pub fn mark(&self, halo: Option<Rgb>) {
        let (color, ring) = self.ivars();
        ring.setOpacity(if *color == halo { 1.0 } else { 0.0 });
    }
}

// MARK: One thing on the shelf

pub struct TileState {
    item: Item,
    path: PathBuf,
    picture: Retained<CALayer>,
    cross: Retained<CAShapeLayer>,
    image: RefCell<Option<Retained<NSImage>>>,
    press: Cell<Option<NSPoint>>,
    name: OnceCell<Retained<CATextLayer>>,
}

define_class!(
    // SAFETY: as above.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfTile"]
    #[ivars = TileState]
    pub struct Tile;

    unsafe impl NSObjectProtocol for Tile {}

    impl Tile {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _e: &NSEvent) {
            self.ivars().cross.setOpacity(1.0);
        }
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _e: &NSEvent) {
            self.ivars().cross.setOpacity(0.0);
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            self.ivars().press.set(Some(self.point(e)));
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            let Some(pressed) = self.ivars().press.take() else { return };
            if on_cross(pressed) {
                if on_cross(self.point(e)) {
                    // Keeps this view alive while it is being removed.
                    let me = self.retain();
                    with_app(|app| app.remove(&me.item().id));
                }
            } else if e.clickCount() == 2 {
                system::open(self.path());
            }
        }
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            let Some(from) = self.ivars().press.get() else { return };
            let p = self.point(e);
            if !on_cross(from) && (p.x - from.x).hypot(p.y - from.y) > 4.0 {
                self.ivars().press.set(None);
                self.start_drag(e);
            }
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, e: &NSEvent) {
            with_app(|app| app.menu(Some(self.item()), e, self));
        }
    }

    unsafe impl NSDraggingSource for Tile {
        // Copy only: Finder would otherwise move the file off the shelf.
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(&self, _s: &NSDraggingSession, _c: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn drag_ended(&self, _s: &NSDraggingSession, _p: NSPoint, op: NSDragOperation) {
            // Keeps this view alive while it is being removed.
            let me = self.retain();
            with_app(|app| {
                app.drag_out(false);
                // No operation means the drag was cancelled or refused.
                if op != NSDragOperation::None {
                    app.used(&me.item().id);
                }
            });
        }
    }
);

/// The remove button: a 20 pt circle in the top-right corner.
const CROSS: CGRect = CGRect {
    origin: NSPoint { x: TILE_W - 26.0, y: TILE_H - 26.0 },
    size: NSSize { width: 20.0, height: 20.0 },
};

fn on_cross(p: NSPoint) -> bool {
    let r = 13.0;
    (p.x - (CROSS.origin.x + 10.0)).hypot(p.y - (CROSS.origin.y + 10.0)) <= r
}

impl Tile {
    pub fn new(mtm: MainThreadMarker, item: Item, path: PathBuf, scale: f64) -> Retained<Self> {
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(TILE_W, TILE_H));
        let picture = CALayer::layer();
        let cross = CAShapeLayer::layer();
        let this = Self::alloc(mtm).set_ivars(TileState {
            item,
            path,
            picture: picture.clone(),
            cross: cross.clone(),
            image: RefCell::new(None),
            press: Cell::new(None),
            name: OnceCell::new(),
        });
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: bounds] };
        v.setWantsLayer(true);
        v.setToolTip(Some(&NSString::from_str(&v.item().name)));
        track(&v);
        anim::instantly(|| {
            picture.setFrame(bounds);
            picture.setCornerRadius(TILE_RADIUS);
            picture.setCornerCurve(unsafe { kCACornerCurveContinuous });
            picture.setMasksToBounds(true);
            picture.setContentsScale(scale);
            picture.setBorderWidth(0.5);

            cross.setFrame(CROSS);
            cross.setContentsScale(scale);
            cross.setCornerRadius(10.0);
            cross.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.72).CGColor()));
            cross.setStrokeColor(Some(&white(1.0).CGColor()));
            cross.setLineWidth(1.6);
            cross.setLineCap(unsafe { kCALineCapRound });
            let p = CGMutablePath::new();
            unsafe {
                for (a, b) in [((7.0, 7.0), (13.0, 13.0)), ((7.0, 13.0), (13.0, 7.0))] {
                    CGMutablePath::move_to_point(Some(&p), std::ptr::null(), a.0, a.1);
                    CGMutablePath::add_line_to_point(Some(&p), std::ptr::null(), b.0, b.1);
                }
            }
            cross.setPath(Some(&p));
            cross.setOpacity(0.0);
            if let Some(l) = v.layer() {
                l.addSublayer(&picture);
                l.addSublayer(&cross);
            }
        });
        v.restyle();
        if v.item().kind == Kind::File {
            v.show_icon(scale);
        }
        v
    }

    pub fn item(&self) -> &Item {
        &self.ivars().item
    }
    pub fn path(&self) -> &Path {
        &self.ivars().path
    }
    pub fn picture_layer(&self) -> Option<Retained<CALayer>> {
        Some(self.ivars().picture.clone())
    }

    /// Files without a preview show their Finder icon and name.
    fn show_icon(&self, scale: f64) {
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&self.path().to_string_lossy()));
        icon.setSize(NSSize::new(TILE_H - 34.0, TILE_H - 34.0));
        let label = CATextLayer::layer();
        anim::instantly(|| {
            let pic = &self.ivars().picture;
            pic.setContentsGravity(unsafe { kCAGravityCenter });
            unsafe { pic.setContents(Some(&icon)) };
            label.setFrame(NSRect::new(NSPoint::new(8.0, 3.0), NSSize::new(TILE_W - 16.0, 14.0)));
            label.setContentsScale(scale);
            label.setFontSize(10.0);
            unsafe {
                label.setString(Some(&NSString::from_str(&self.item().name)));
                label.setAlignmentMode(kCAAlignmentCenter);
                label.setTruncationMode(kCATruncationMiddle);
            }
            pic.addSublayer(&label);
        });
        *self.ivars().image.borrow_mut() = Some(icon);
        let _ = self.ivars().name.set(label);
        self.restyle();
    }

    /// Takes on the colours of the current theme.
    pub fn restyle(&self) {
        anim::instantly(|| {
            let pic = &self.ivars().picture;
            pic.setBackgroundColor(Some(&look::ink(0.12).CGColor()));
            pic.setBorderColor(Some(&look::ink(0.22).CGColor()));
            if let Some(name) = self.ivars().name.get() {
                name.setForegroundColor(Some(&look::ink(0.85).CGColor()));
            }
        });
    }

    pub fn set_picture(&self, image: &Image) {
        let (w, h) = (CGImage::width(Some(image)) as f64, CGImage::height(Some(image)) as f64);
        let fit = (TILE_W / w).min(TILE_H / h);
        let ns = NSImage::initWithCGImage_size(NSImage::alloc(), image, NSSize::new(w * fit, h * fit));
        *self.ivars().image.borrow_mut() = Some(ns);
        anim::instantly(|| {
            if let Some(l) = self.ivars().name.get() {
                l.removeFromSuperlayer();
            }
            let pic = &self.ivars().picture;
            pic.setContentsGravity(unsafe { kCAGravityResizeAspectFill });
            unsafe { pic.setContents(Some((**image).as_ref())) };
        });
    }

    fn point(&self, e: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(e.locationInWindow(), None)
    }

    fn start_drag(&self, e: &NSEvent) {
        let url = system::file_url(self.path());
        let item = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::from_ref(&*url),
        );
        let image = self.ivars().image.borrow().clone();
        let size = image.as_ref().map_or(NSSize::new(TILE_W, TILE_H), |i| i.size());
        let origin = NSPoint::new((TILE_W - size.width) / 2.0, (TILE_H - size.height) / 2.0);
        unsafe { item.setDraggingFrame_contents(NSRect::new(origin, size), image.as_deref().map(|i| i as &AnyObject)) };
        with_app(|app| app.drag_out(true));
        self.beginDraggingSessionWithItems_event_source(
            &NSArray::from_retained_slice(&[item]),
            e,
            ProtocolObject::from_ref(self),
        );
    }
}

// MARK: App delegate and menu actions

define_class!(
    // SAFETY: NSObject has no subclassing requirements.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NotchShelfDelegate"]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            launch(self);
        }
        // Opening the app again while it runs shows Settings.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopened(&self, _a: &NSApplication, _v: bool) -> bool {
            with_app(|app| settings::show(app));
            false
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            settings::closed(self.mtm());
        }
    }

    unsafe impl NSMenuDelegate for Delegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            with_app(|app| app.fill_menu(menu));
        }
    }

    impl Delegate {
        #[unsafe(method(screensChanged:))]
        fn screens_changed(&self, _n: &NSNotification) {
            with_app(|app| app.place_windows());
        }
        #[unsafe(method(spaceChanged:))]
        fn space_changed(&self, _n: &NSNotification) {
            with_app(|app| app.space_changed());
        }
        #[unsafe(method(openItem:))]
        fn open_item(&self, _s: Option<&AnyObject>) {
            with_app(|app| if let Some(p) = app.target_path() { system::open(&p) });
        }
        #[unsafe(method(revealItem:))]
        fn reveal_item(&self, _s: Option<&AnyObject>) {
            with_app(|app| if let Some(p) = app.target_path() { system::reveal(&p) });
        }
        #[unsafe(method(copyItem:))]
        fn copy_item(&self, _s: Option<&AnyObject>) {
            with_app(|app| if let Some(p) = app.target_path() {
                let url = system::file_url(&p);
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                let mut things: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = vec![ProtocolObject::from_ref(&*url)];
                // The picture as well, for apps that paste images but not files.
                let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&p.to_string_lossy()));
                if let Some(i) = &image {
                    things.push(ProtocolObject::from_ref(&**i));
                }
                board.writeObjects(&NSArray::from_slice(&things));
            });
        }
        #[unsafe(method(removeItem:))]
        fn remove_item(&self, _s: Option<&AnyObject>) {
            with_app(|app| {
                let id = app.menu_target.borrow().clone();
                if let Some(id) = id { app.remove(&id) }
            });
        }
        #[unsafe(method(showShelf:))]
        fn show_shelf(&self, _s: Option<&AnyObject>) {
            with_app(|app| app.show_briefly());
        }
        #[unsafe(method(clearShelf:))]
        fn clear_shelf(&self, _s: Option<&AnyObject>) {
            let choice = system::alert(
                self.mtm(),
                t(T::TrashAllTitle),
                t(T::TrashAllText),
                &[t(T::MoveToTrash), t(T::Cancel)],
            );
            if choice == 0 { with_app(|app| app.clear()) }
        }
        #[unsafe(method(toggleInstant:))]
        fn toggle_instant(&self, _s: Option<&AnyObject>) {
            system::set_instant(!system::instant());
            later(0, |app| settings::refresh(app));
        }
        #[unsafe(method(toggleLogin:))]
        fn toggle_login(&self, _s: Option<&AnyObject>) {
            system::toggle_login(self.mtm());
            later(0, |app| settings::refresh(app));
        }
        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _s: Option<&AnyObject>) {
            // After the menu has gone, so the window is not opened behind it.
            later(0, |app| settings::show(app));
        }
        #[unsafe(method(languageChosen:))]
        fn language_chosen(&self, s: &NSPopUpButton) {
            if let Some(l) = Lang::ALL.get(s.indexOfSelectedItem().max(0) as usize) {
                look::set_language(*l);
            }
            later(0, |app| {
                app.restyle();
                settings::refresh(app);
            });
        }
        #[unsafe(method(appearanceChosen:))]
        fn appearance_chosen(&self, s: &NSSegmentedControl) {
            look::set_light(s.selectedSegment() == 1);
            later(0, |app| {
                app.restyle();
                settings::refresh(app);
            });
        }
        #[unsafe(method(haloPlaceChosen:))]
        fn halo_place_chosen(&self, s: &NSPopUpButton) {
            let only = s.indexOfSelectedItem() == 1;
            with_app(|app| app.set_halo_on_desktop_only(only));
        }
        // Called again and again while the user moves around the colour panel,
        // so the window is left alone.
        #[unsafe(method(haloColorPicked:))]
        fn halo_color_picked(&self, s: &NSColorWell) {
            if let Some(c) = s.color().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()) {
                let part = |v: f64| v.clamp(0.0, 1.0);
                let rgb = [part(c.redComponent()), part(c.greenComponent()), part(c.blueComponent())];
                with_app(|app| app.set_halo(Some(rgb)));
            }
        }
        #[unsafe(method(fixAccess:))]
        fn fix_access(&self, _s: Option<&AnyObject>) {
            system::open_privacy_settings();
        }
        #[unsafe(method(showLog:))]
        fn show_log(&self, _s: Option<&AnyObject>) {
            system::reveal(&system::log_path());
        }
        #[unsafe(method(quit:))]
        fn quit(&self, _s: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

impl Delegate {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
    pub fn retain_self(&self) -> Retained<Self> {
        self.retain()
    }
}
