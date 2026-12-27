//! The macOS app: a tiny window sits on the notch and, on hover or drag,
//! brings up the shelf window.
mod anim;
mod look;
mod settings;
mod system;
mod views;

use crate::{
    games::Front,
    lang::{t, Rgb, T},
    layout::{self, Layout, Rect},
    store::{self, Item, Kind, Store},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{rc::Retained, runtime::ProtocolObject, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::*;
use objc2_quartz_core::*;
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use system::{log, Thumb};
use views::{Catcher, Choice, Delegate, Root, Tile};

thread_local! {
    static APP: OnceCell<&'static App> = const { OnceCell::new() };
}

/// Runs `f` with the app. Does nothing before launch has finished.
fn with_app(f: impl FnOnce(&'static App)) {
    if let Some(app) = APP.with(|a| a.get().copied()) {
        f(app)
    }
}
fn on_main(f: impl FnOnce(&'static App) + Send + 'static) {
    DispatchQueue::main().exec_async(move || with_app(f));
}
fn later(ms: u64, f: impl FnOnce(&'static App) + Send + 'static) {
    let Ok(when) = DispatchTime::try_from(Duration::from_millis(ms)) else { return };
    let _ = DispatchQueue::main().after(when, move || with_app(f));
}

fn ns(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h))
}
fn white(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, a)
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Closed,
    Open,
    /// Shrinking back; the window is still on screen.
    Closing,
}

pub struct App {
    mtm: MainThreadMarker,
    delegate: Retained<Delegate>,
    store: RefCell<Store>,
    layout: Cell<Layout>,
    scale: Cell<f64>,

    /// The glow sits behind the island and follows its outline.
    halo_panel: Retained<NSPanel>,
    halo_view: Retained<NSView>,
    halo: Retained<CAShapeLayer>,
    catcher: Retained<NSPanel>,
    shelf: Retained<NSPanel>,
    island: Retained<NSView>,
    mask: Retained<CAShapeLayer>,
    content: Retained<NSView>,
    clip: Retained<NSView>,
    strip: Retained<NSView>,
    drop_glow: Retained<CALayer>,
    hint: Retained<NSTextField>,
    /// "Cut" and "Copy", shown in place of the tiles after a drop.
    choices: [Retained<Choice>; 2],
    sky: Retained<NSPanel>,
    sky_view: Retained<NSView>,
    _status: Retained<NSStatusItem>,

    tiles: RefCell<Vec<Retained<Tile>>>,
    state: Cell<State>,
    generation: Cell<u64>,
    ticks_outside: Cell<u32>,
    pinned_until: Cell<Option<Instant>>,
    menu_open: Cell<bool>,
    dragging_out: Cell<bool>,
    scroll: Cell<f64>,
    flights: Cell<u32>,
    folder_blocked: Cell<bool>,
    menu_target: RefCell<Option<String>>,
    /// Dropped files waiting for a choice between Cut and Copy.
    waiting: RefCell<Vec<PathBuf>>,
    drops: Cell<u64>,
    /// Something fills the screen, so the island stays away.
    hidden: Cell<bool>,
    ticks: Cell<u32>,
    settings: OnceCell<Retained<NSWindow>>,
    on_desktop: Cell<bool>,
    /// How many checks in a row have not found the island on screen.
    missing: Cell<u32>,
}

pub fn run() {
    std::panic::set_hook(Box::new(|p| log(&format!("CRASH {p}"))));
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

fn panel(mtm: MainThreadMarker, level: NSWindowLevel) -> Retained<NSPanel> {
    let p = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(10.0, 10.0)),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    unsafe { p.setReleasedWhenClosed(false) };
    p.setOpaque(false);
    p.setBackgroundColor(Some(&NSColor::clearColor()));
    p.setHasShadow(false);
    p.setHidesOnDeactivate(false);
    p.setLevel(level);
    p.setAnimationBehavior(NSWindowAnimationBehavior::None);
    p.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    p
}

fn plain_view(mtm: MainThreadMarker) -> Retained<NSView> {
    let v = NSView::new(mtm);
    v.setWantsLayer(true);
    v
}

/// Called once, from `applicationDidFinishLaunching`.
fn launch(delegate: &Delegate) {
    let mtm = delegate.mtm();
    look::load();
    look::apply_to_app(mtm);
    log(&format!("launch {} on {}", env!("CARGO_PKG_VERSION"), NSProcessInfo::processInfo().operatingSystemVersionString()));
    let root_dir = system::home().join("Library/Application Support/Notch Shelf");
    let store = match Store::open(root_dir) {
        Ok(s) => s,
        Err(e) => {
            log(&format!("cannot open shelf folder: {e}"));
            system::alert(mtm, t(T::FolderFailed), &e.to_string(), &[t(T::Quit)]);
            NSApplication::sharedApplication(mtm).terminate(None);
            return;
        }
    };

    // Just above the menu bar (24), below menus (101).
    let halo_panel = panel(mtm, 26);
    halo_panel.setIgnoresMouseEvents(true);
    let halo_view = plain_view(mtm);
    halo_panel.setContentView(Some(&halo_view));
    let halo = CAShapeLayer::layer();
    halo.setLineWidth(3.0);
    halo.setShadowOffset(NSSize::new(0.0, 0.0));
    halo.setShadowRadius(9.0);
    halo.setShadowOpacity(1.0);
    if let Some(l) = halo_view.layer() {
        l.addSublayer(&halo);
    }
    let catcher = panel(mtm, 27);
    catcher.setContentView(Some(&Catcher::new(mtm)));
    let shelf = panel(mtm, 28);
    let root = Root::new(mtm);
    shelf.setContentView(Some(&root));
    let sky = panel(mtm, 29);
    sky.setIgnoresMouseEvents(true);
    // Keeps the flying picture out of the next screenshot.
    sky.setSharingType(NSWindowSharingType::None);
    let sky_view = plain_view(mtm);
    sky.setContentView(Some(&sky_view));

    let island = plain_view(mtm);
    let mask = CAShapeLayer::layer();
    if let Some(l) = island.layer() {
        unsafe { l.setMask(Some(&mask)) };
    }
    root.addSubview(&island);
    let content = plain_view(mtm);
    island.addSubview(&content);
    let clip = plain_view(mtm);
    if let Some(l) = clip.layer() {
        l.setCornerRadius(layout::TILE_RADIUS);
        l.setMasksToBounds(true);
    }
    content.setAlphaValue(0.0);
    content.addSubview(&clip);
    let strip = plain_view(mtm);
    clip.addSubview(&strip);
    let hint = NSTextField::labelWithString(ns_string!(""), mtm);
    hint.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    hint.setAlignment(NSTextAlignment::Center);
    content.addSubview(&hint);
    let choices = [Choice::new(mtm, true), Choice::new(mtm, false)];
    for c in &choices {
        c.setHidden(true);
        content.addSubview(c);
    }
    let drop_glow = CALayer::layer();
    drop_glow.setCornerRadius(layout::TILE_RADIUS + 4.0);
    drop_glow.setBorderWidth(2.0);
    drop_glow.setOpacity(0.0);
    if let Some(l) = content.layer() {
        l.addSublayer(&drop_glow);
    }

    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(b) = status.button(mtm) {
        match NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("tray.full"),
            Some(ns_string!("Notch Shelf")),
        ) {
            Some(i) => b.setImage(Some(&i)),
            None => b.setTitle(ns_string!("Shelf")),
        }
    }
    let menu = NSMenu::new(mtm);
    menu.setDelegate(Some(ProtocolObject::from_ref(delegate)));
    status.setMenu(Some(&menu));

    let app: &'static App = Box::leak(Box::new(App {
        mtm,
        delegate: delegate.retain_self(),
        store: RefCell::new(store),
        layout: Cell::new(Layout::new(Rect::new(0.0, 0.0, 1440.0, 900.0), 0.0, None, 24.0)),
        scale: Cell::new(2.0),
        halo_panel,
        halo_view,
        halo,
        catcher,
        shelf,
        island,
        mask,
        content,
        clip,
        strip,
        drop_glow,
        hint,
        choices,
        sky,
        sky_view,
        _status: status,
        tiles: RefCell::default(),
        state: Cell::new(State::Closed),
        generation: Cell::new(0),
        ticks_outside: Cell::new(0),
        pinned_until: Cell::new(None),
        menu_open: Cell::new(false),
        dragging_out: Cell::new(false),
        scroll: Cell::new(0.0),
        flights: Cell::new(0),
        folder_blocked: Cell::new(false),
        menu_target: RefCell::new(None),
        waiting: RefCell::default(),
        drops: Cell::new(0),
        hidden: Cell::new(false),
        ticks: Cell::new(0),
        settings: OnceCell::new(),
        on_desktop: Cell::new(true),
        missing: Cell::new(0),
    }));
    APP.with(|a| {
        let _ = a.set(app);
    });

    app.place_windows();
    let items = app.store.borrow().items().to_vec();
    for item in &items {
        let tile = app.make_tile(item);
        app.tiles.borrow_mut().push(tile);
    }
    app.arrange(false);
    app.restyle();
    app.island.setHidden(true);
    app.raise();
    app.load_thumbnails(items);

    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            delegate,
            sel!(screensChanged:),
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
        );
    }
    unsafe {
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
            delegate,
            sel!(spaceChanged:),
            Some(NSWorkspaceActiveSpaceDidChangeNotification),
            None,
        );
    }
    system::stay_awake_for_events();
    system::watch_drags();
    system::watch_screenshots();
    app.poll();
    app.discard_used();
    later(600, |app| system::first_run(app.mtm));
}

impl App {
    // MARK: Windows

    pub fn place_windows(&self) {
        let screens = NSScreen::screens(self.mtm);
        let Some(screen) = screens
            .iter()
            .find(|s| s.safeAreaInsets().top > 0.0)
            .or_else(|| screens.firstObject())
        else {
            return;
        };
        let f = screen.frame();
        let vis = screen.visibleFrame();
        let frame = Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height);
        let inset = screen.safeAreaInsets().top;
        let sides = (inset > 0.0)
            .then(|| (screen.auxiliaryTopLeftArea().size.width, screen.auxiliaryTopRightArea().size.width));
        let menu_bar = frame.y + frame.h - (vis.origin.y + vis.size.height);
        let l = Layout::new(frame, inset, sides, menu_bar);
        log(&format!("screen {frame:?} notch {:?} real={}", l.notch, inset > 0.0));
        self.layout.set(l);
        self.scale.set(screen.backingScaleFactor());

        self.catcher.setFrame_display(ns(l.notch), true);
        self.shelf.setFrame_display(ns(l.panel), true);
        self.sky.setFrame_display(ns(l.screen), true);
        self.halo_panel.setFrame_display(ns(l.panel), true);
        let full = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(l.panel.w, l.panel.h));
        anim::instantly(|| {
            self.island.setFrame(full);
            self.content.setFrame(full);
            self.clip.setFrame(ns(l.clip));
            self.hint.setFrame(ns(Rect::new(l.clip.x, l.clip.y + l.clip.h / 2.0 - 10.0, l.clip.w, 20.0)));
            let half = (l.clip.w - 12.0) / 2.0;
            for (c, x) in self.choices.iter().zip([l.clip.x, l.clip.x + half + 12.0]) {
                c.setFrame(ns(Rect::new(x, l.clip.y, half, l.clip.h)));
            }
            self.drop_glow.setFrame(ns(l.clip.grown(6.0)));
            self.mask.setFrame(full);
            self.mask.setContentsScale(self.scale.get());
            self.halo.setFrame(full);
            self.halo.setContentsScale(self.scale.get());
            for shape in [&self.mask, &self.halo] {
                shape.removeAllAnimations();
                shape.setPath(Some(&anim::island_path(&l, self.state.get() == State::Open)));
            }
        });
        self.arrange(false);
    }

    pub fn open(&self) {
        if self.state.get() == State::Open || self.hidden.get() {
            return;
        }
        self.state.set(State::Open);
        self.generation.set(self.generation.get() + 1);
        self.ticks_outside.set(0);
        self.update_hint();
        self.island.setHidden(false);
        for shape in [&self.mask, &self.halo] {
            anim::morph(shape, &anim::island_path(&self.layout.get(), true), true);
        }
        anim::fade(&self.content, 1.0, 0.22, 0.08);
    }

    fn close(&self) {
        if self.state.get() != State::Open {
            return;
        }
        self.state.set(State::Closing);
        let gen = self.generation.get() + 1;
        self.generation.set(gen);
        self.glow(false);
        anim::fade(&self.content, 0.0, 0.12, 0.0);
        for shape in [&self.mask, &self.halo] {
            anim::morph(shape, &anim::island_path(&self.layout.get(), false), false);
        }
        later(450, move |app| {
            if app.generation.get() == gen {
                app.finish_closing();
            }
        });
    }

    fn finish_closing(&self) {
        // The window a drag started from has to outlive the drag.
        if self.state.get() == State::Closing && !self.dragging_out.get() {
            self.state.set(State::Closed);
            // The window stays, with nothing in it: clicks go through to
            // whatever is below. Once Settings has been open, macOS may refuse
            // to bring a window back over another app's full-screen space.
            self.island.setHidden(true);
            self.set_scroll(0.0);
        }
    }

    /// Follows the pointer. Tracking areas already open the shelf at once;
    /// this decides when to close it, and is a safety net for opening.
    fn poll(&self) {
        self.ticks.set(self.ticks.get() + 1);
        if self.ticks.get() % 3 == 0 {
            self.make_way();
        }
        let p = NSEvent::mouseLocation();
        let l = self.layout.get();
        let on_notch = l.notch.grown(1.0).contains(p.x, p.y);
        if self.state.get() == State::Open {
            let pinned = self.menu_open.get()
                || !self.waiting.borrow().is_empty()
                || self.pinned_until.get().is_some_and(|t| t > Instant::now());
            let incoming =
                system::mouse_down() && !self.dragging_out.get() && l.approach().contains(p.x, p.y);
            if pinned || incoming || on_notch || l.island.grown(8.0).contains(p.x, p.y) {
                self.ticks_outside.set(0);
            } else {
                self.ticks_outside.set(self.ticks_outside.get() + 1);
                if self.ticks_outside.get() >= 3 {
                    self.close();
                }
            }
        } else if on_notch && !self.dragging_out.get() {
            self.open();
        }
        let ms = if self.state.get() == State::Closed { 200 } else { 80 };
        later(ms, |app| app.poll());
    }

    /// Hides the island while a game is full screen. Other apps keep it.
    fn make_way(&self) {
        // Never pull the island away from under a drag or an open question.
        if !self.hidden.get() && (system::mouse_down() || !self.waiting.borrow().is_empty()) {
            return;
        }
        let front = self.front();
        self.note_desktop();
        let full = front.hides_island();
        if full == self.hidden.get() {
            self.check_in_sight();
            return;
        }
        log(&format!("{} the island: {front:?}", if full { "hiding" } else { "showing" }));
        self.hidden.set(full);
        if full {
            self.generation.set(self.generation.get() + 1);
            self.catcher.orderOut(None);
            self.halo_panel.orderOut(None);
            self.sky.orderOut(None);
            if self.state.get() != State::Closed {
                self.state.set(State::Closing);
                self.glow(false);
                self.content.setAlphaValue(0.0);
                anim::instantly(|| {
                    for shape in [&self.mask, &self.halo] {
                        shape.removeAllAnimations();
                        shape.setPath(Some(&anim::island_path(&self.layout.get(), false)));
                    }
                });
                self.finish_closing();
            }
            self.shelf.orderOut(None);
        } else {
            self.raise();
        }
    }

    /// A file is being dragged and the pointer is at `p`.
    fn file_drag_at(&self, p: (f64, f64)) {
        if self.layout.get().approach().contains(p.0, p.1) {
            self.pin(500);
            self.open();
        }
    }

    fn raise(&self) {
        for p in [&self.halo_panel, &self.catcher, &self.shelf] {
            p.orderFrontRegardless();
        }
    }

    /// Makes sure the island is on the space in view, and brings it back if
    /// macOS has left it behind.
    fn check_in_sight(&self) {
        if self.hidden.get() || system::in_sight(&self.shelf) {
            if self.missing.replace(0) > 1 {
                log("the island is back");
            }
            return;
        }
        // Once can be a swipe between spaces still under way.
        let times = self.missing.get() + 1;
        self.missing.set(times);
        let ours = [&self.halo_panel, &self.catcher, &self.shelf];
        match times {
            2 => {
                log("the island is missing here, placing it again");
                for p in ours {
                    let wanted = p.collectionBehavior();
                    p.setCollectionBehavior(NSWindowCollectionBehavior::empty());
                    p.setCollectionBehavior(wanted);
                }
                self.raise();
            }
            4 => {
                let done = system::add_to_current_space(&ours.map(|p| -> &NSWindow { p }));
                log(&format!("the island is still missing, adding it by hand: {done}"));
                self.raise();
            }
            // Then start over, but not so often that it gets in the way.
            20.. => self.missing.set(0),
            _ => {}
        }
    }

    /// Another desktop or full-screen app has slid in.
    pub fn space_changed(&self) {
        let front = self.front();
        log(&format!("switched screens, island hidden: {}, {front:?}", self.hidden.get()));
        if look::halo_on_desktop_only() {
            let l = self.layout.get();
            log(&system::on_desktop(l.screen, l.notch.h).1);
        }
        self.note_desktop();
        if !self.hidden.get() {
            self.raise();
        }
    }

    fn front(&self) -> Front {
        let l = self.layout.get();
        system::front_app(self.mtm, l.screen, l.notch.h)
    }

    fn note_desktop(&self) {
        if !look::halo_on_desktop_only() {
            return;
        }
        let l = self.layout.get();
        let (mut on, why) = system::on_desktop(l.screen, l.notch.h);
        // The halo has to be seen to be chosen.
        let choosing = self.settings.get().is_some_and(|w| w.isVisible() && w.isOnActiveSpace());
        on |= choosing;
        if on != self.on_desktop.replace(on) {
            log(&format!("on the desktop: {on}, choosing: {choosing}, {why}"));
            self.show_halo();
        }
    }

    // MARK: Look

    fn show_halo(&self) {
        // The window itself stays: only what it draws comes and goes.
        let here = self.on_desktop.get() || !look::halo_on_desktop_only();
        let color = look::halo().filter(|_| here);
        self.halo_view.setHidden(color.is_none());
        let Some(color) = color else { return };
        let color = look::color(color).CGColor();
        anim::instantly(|| {
            self.halo.setStrokeColor(Some(&color));
            self.halo.setShadowColor(Some(&color));
        });
    }

    pub fn set_halo_on_desktop_only(&self, only: bool) {
        look::set_halo_on_desktop_only(only);
        self.note_desktop();
        self.show_halo();
    }

    pub fn set_halo(&self, color: Option<Rgb>) {
        look::save_halo(color);
        self.show_halo();
        settings::mark_halo(self);
    }

    /// Redraws everything after a change of theme or language.
    pub fn restyle(&self) {
        look::apply_to_app(self.mtm);
        anim::instantly(|| {
            if let Some(l) = self.island.layer() {
                l.setBackgroundColor(Some(&look::island().CGColor()));
            }
            self.drop_glow.setBorderColor(Some(&look::ink(0.6).CGColor()));
            self.drop_glow.setBackgroundColor(Some(&look::ink(0.08).CGColor()));
        });
        self.hint.setTextColor(Some(&look::ink(0.6)));
        self.choices.iter().for_each(|c| c.fill());
        self.tiles.borrow().iter().for_each(|t| t.restyle());
        self.update_hint();
        self.show_halo();
    }

    fn pin(&self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        if self.pinned_until.get().is_none_or(|t| t < until) {
            self.pinned_until.set(Some(until));
        }
    }

    pub fn show_briefly(&self) {
        self.pin(2500);
        self.open();
    }

    pub fn glow(&self, on: bool) {
        self.drop_glow.setOpacity(if on { 1.0 } else { 0.0 });
    }

    fn update_hint(&self) {
        let empty = self.tiles.borrow().is_empty();
        let text = if self.folder_blocked.get() {
            t(T::HintBlocked)
        } else {
            t(T::Hint)
        };
        self.hint.setStringValue(&NSString::from_str(text));
        let asking = !self.waiting.borrow().is_empty();
        self.hint.setHidden(!empty || asking);
        self.clip.setHidden(asking);
        for c in &self.choices {
            c.setHidden(!asking);
        }
    }

    // MARK: Tiles

    fn make_tile(&self, item: &Item) -> Retained<Tile> {
        let tile = Tile::new(self.mtm, item.clone(), self.store.borrow().path(item), self.scale.get());
        self.strip.addSubview(&tile);
        tile
    }

    fn tile(&self, id: &str) -> Option<Retained<Tile>> {
        self.tiles.borrow().iter().find(|t| t.item().id == id).cloned()
    }

    fn arrange(&self, animated: bool) {
        let l = self.layout.get();
        let tiles = self.tiles.borrow().clone();
        let width = l.strip_width(tiles.len());
        let x = self.scroll.get().clamp(0.0, l.max_scroll(tiles.len()));
        self.scroll.set(x);
        self.strip.setFrame(ns(Rect::new(-x, 0.0, width, l.clip.h)));
        anim::group(animated, || {
            for (n, t) in tiles.iter().enumerate() {
                t.setFrameOrigin(NSPoint::new(Layout::tile_x(n), 0.0));
            }
        });
        self.update_hint();
    }

    pub fn set_scroll(&self, x: f64) {
        let l = self.layout.get();
        let x = x.clamp(0.0, l.max_scroll(self.tiles.borrow().len()));
        self.scroll.set(x);
        self.strip.setFrameOrigin(NSPoint::new(-x, 0.0));
    }
    pub fn scroll_by(&self, dx: f64) {
        self.set_scroll(self.scroll.get() - dx);
    }

    fn load_thumbnails(&self, items: Vec<Item>) {
        let jobs: Vec<(String, PathBuf)> =
            items.iter().map(|i| (i.id.clone(), self.store.borrow().path(i))).collect();
        std::thread::spawn(move || {
            for (id, path) in jobs {
                if let Some(t) = system::thumbnail(&path, 480) {
                    on_main(move |app| {
                        if let Some(tile) = app.tile(&id) {
                            tile.set_picture(&t.image);
                        }
                    });
                }
            }
        });
    }

    /// Also returns whether the item is safely on record.
    fn insert(&self, item: Item, thumb: Option<&Thumb>) -> (Retained<Tile>, bool) {
        let tile = self.make_tile(&item);
        if let Some(t) = thumb {
            tile.set_picture(&t.image);
        }
        let saved = self.store.borrow_mut().insert(item);
        if let Err(e) = &saved {
            log(&format!("saving the list failed: {e}"));
        }
        self.tiles.borrow_mut().insert(0, tile.clone());
        self.set_scroll(0.0);
        self.arrange(self.state.get() == State::Open);
        (tile, saved.is_ok())
    }

    pub fn remove(&self, id: &str) {
        let removed = self.store.borrow_mut().remove(id);
        match removed {
            Ok(Some(path)) => system::trash(&path),
            Ok(None) => return,
            Err(e) => log(&format!("removing failed: {e}")),
        }
        self.drop_tile(id);
    }

    fn drop_tile(&self, id: &str) {
        let gone = {
            let mut tiles = self.tiles.borrow_mut();
            tiles.iter().position(|t| t.item().id == id).map(|n| tiles.remove(n))
        };
        if let Some(t) = gone {
            t.removeFromSuperview();
        }
        self.arrange(true);
    }

    /// The item was dropped somewhere, so it leaves the shelf.
    pub fn used(&self, id: &str) {
        if let Err(e) = self.store.borrow_mut().mark_used(id) {
            log(&format!("saving the list failed: {e}"));
        }
        self.drop_tile(id);
    }

    /// Every ten minutes, trashes copies that were dragged out over an hour ago.
    fn discard_used(&self) {
        let old = self.store.borrow_mut().expire_used(3600);
        match old {
            Ok(files) => files.iter().for_each(|f| system::trash(f)),
            Err(e) => log(&format!("saving the list failed: {e}")),
        }
        later(600_000, |app| app.discard_used());
    }

    pub fn clear(&self) {
        let ids: Vec<String> = self.store.borrow().items().iter().map(|i| i.id.clone()).collect();
        for id in ids {
            self.remove(&id);
        }
    }

    // MARK: Files coming in

    /// Asks whether dropped files should be cut or copied. Without an answer
    /// they are copied, since that changes nothing about the originals.
    pub fn accept(&self, files: Vec<PathBuf>) {
        self.glow(false);
        self.waiting.borrow_mut().extend(files);
        self.update_hint();
        self.open();
        let drop = self.drops.get() + 1;
        self.drops.set(drop);
        later(15_000, move |app| {
            if app.drops.get() == drop {
                app.choose(false);
            }
        });
    }

    /// Takes the waiting files in on a background thread, then shows them.
    pub fn choose(&self, cut: bool) {
        let files = self.waiting.take();
        self.update_hint();
        if files.is_empty() {
            return;
        }
        self.pin(1500);
        let root = self.store.borrow().root().to_owned();
        std::thread::spawn(move || {
            for f in files {
                match store::import(&root, &f, Kind::File) {
                    Ok(item) => {
                        let thumb = system::thumbnail(&copy_path(&root, &item), 480);
                        on_main(move |app| {
                            let (tile, saved) = app.insert(item, thumb.as_ref());
                            anim::pop(&tile);
                            if cut && saved {
                                delete_original(f, tile.path().to_owned());
                            }
                        });
                    }
                    Err(e) => log(&format!("could not add a dropped file: {e}")),
                }
            }
        });
    }

    /// A small picture rises into the notch, which swells as it swallows it.
    /// The shelf itself only opens if the pointer opens it.
    fn fly_in(&self, item: Item, thumb: Option<Thumb>, original: PathBuf) {
        let (tile, saved) = self.insert(item, thumb.as_ref());
        if saved {
            // Unused screenshots live on the shelf only.
            delete_original(original, tile.path().to_owned());
        }
        if self.hidden.get() {
            return;
        }
        let open = self.state.get() == State::Open;
        // The tiles are out of sight while Cut and Copy are showing.
        let onto_tile = open && self.waiting.borrow().is_empty();
        let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let (Some(thumb), Some(host), false) = (thumb, self.sky_view.layer(), calm) else {
            self.gulp();
            return;
        };
        let l = self.layout.get();
        let size = (CGImage::width(Some(&thumb.image)) as f64, CGImage::height(Some(&thumb.image)) as f64);
        let from = l.flight_start(size, open);
        let to = l.flight_end(from, onto_tile);
        let local = move |r: Rect| ns(Rect::new(r.x - l.screen.x, r.y - l.screen.y, r.w, r.h));
        if onto_tile {
            tile.setAlphaValue(0.0);
            self.pin(1500);
        }
        self.flights.set(self.flights.get() + 1);
        let picture = anim::flying_picture(&thumb.image, local(from), self.scale.get());
        // The layer cannot move into the timers below, so they find it by name.
        let id = tile.item().id.clone();
        picture.setName(Some(&NSString::from_str(&id)));
        host.addSublayer(&picture);
        self.sky.orderFrontRegardless();
        anim::appear(&picture);

        later(280, move |app| {
            if let Some(p) = app.flying(&id) {
                anim::fly(&p, local(to), if onto_tile { layout::TILE_RADIUS } else { 5.0 }, !onto_tile);
            }
            later(anim::FLIGHT_MS - 130, |app| app.gulp());
            later(anim::FLIGHT_MS, move |app| app.land(&id));
        });
    }

    /// The closed island swells for a moment.
    fn gulp(&self) {
        if self.state.get() != State::Closed || self.hidden.get() {
            return;
        }
        self.state.set(State::Closing);
        let gen = self.generation.get() + 1;
        self.generation.set(gen);
        self.island.setHidden(false);
        for shape in [&self.mask, &self.halo] {
            anim::swell(shape, &self.layout.get());
        }
        later(anim::SWELL_MS + 40, move |app| {
            if app.generation.get() == gen {
                app.finish_closing();
            }
        });
    }

    fn flying(&self, id: &str) -> Option<Retained<CALayer>> {
        let layers = unsafe { self.sky_view.layer()?.sublayers()? };
        layers.iter().find(|l| l.name().is_some_and(|n| n.to_string() == id))
    }

    fn land(&self, id: &str) {
        if let Some(tile) = self.tile(id) {
            tile.setAlphaValue(1.0);
            anim::pop(&tile);
        }
        if let Some(p) = self.flying(id) {
            anim::instantly(|| p.removeFromSuperlayer());
        }
        self.flights.set(self.flights.get().saturating_sub(1));
        if self.flights.get() == 0 {
            self.sky.orderOut(None);
        }
    }

    // MARK: Dragging out

    pub fn drag_out(&self, active: bool) {
        self.dragging_out.set(active);
        if !active {
            self.finish_closing();
        }
    }

    // MARK: Menus

    pub fn menu(&self, for_item: Option<&Item>, event: &NSEvent, view: &NSView) {
        let menu = NSMenu::new(self.mtm);
        *self.menu_target.borrow_mut() = for_item.map(|i| i.id.clone());
        if for_item.is_some() {
            self.add(&menu, t(T::Open), Some(sel!(openItem:)));
            self.add(&menu, t(T::Copy), Some(sel!(copyItem:)));
            self.add(&menu, t(T::ShowInFinder), Some(sel!(revealItem:)));
            menu.addItem(&NSMenuItem::separatorItem(self.mtm));
            self.add(&menu, t(T::Remove), Some(sel!(removeItem:)));
        } else {
            self.fill_menu(&menu);
        }
        self.menu_open.set(true);
        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, view);
        self.menu_open.set(false);
        self.pin(400);
    }

    fn add(&self, menu: &NSMenu, title: &str, action: Option<objc2::runtime::Sel>) -> Retained<NSMenuItem> {
        let item = unsafe {
            menu.addItemWithTitle_action_keyEquivalent(&NSString::from_str(title), action, ns_string!(""))
        };
        if action.is_some() {
            unsafe { item.setTarget(Some(&self.delegate)) };
        }
        item
    }

    pub fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        if self.folder_blocked.get() {
            self.add(menu, t(T::AllowAccess), Some(sel!(fixAccess:)));
            menu.addItem(&NSMenuItem::separatorItem(self.mtm));
        }
        self.add(menu, t(T::Settings), Some(sel!(showSettings:)));
        menu.addItem(&NSMenuItem::separatorItem(self.mtm));
        self.add(menu, t(T::ShowShelf), Some(sel!(showShelf:)));
        if !self.tiles.borrow().is_empty() {
            self.add(menu, t(T::TrashAll), Some(sel!(clearShelf:)));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm));
        self.add(menu, t(T::ShowLog), Some(sel!(showLog:)));
        self.add(menu, &format!("{} {}", t(T::Version), env!("CARGO_PKG_VERSION")), None);
        self.add(menu, t(T::Quit), Some(sel!(quit:)));
    }

    fn target_path(&self) -> Option<PathBuf> {
        let id = self.menu_target.borrow().clone()?;
        Some(self.tile(&id)?.path().to_owned())
    }

    fn set_folder_blocked(&self, blocked: bool) {
        self.folder_blocked.set(blocked);
        self.update_hint();
    }
}

fn copy_path(root: &Path, item: &Item) -> PathBuf {
    root.join("Items").join(&item.id).join(&item.name)
}

/// Only once the shelf's copy is on record, and only if it is identical.
fn delete_original(original: PathBuf, copy: PathBuf) {
    std::thread::spawn(move || {
        if let Err(e) = store::remove_original(&original, &copy) {
            log(&format!("left the original in place: {e}"));
        }
    });
}

/// Runs on the watcher thread.
fn new_screenshot(root: &Path, src: &Path) {
    if store::is_own_copy(root, src) {
        return;
    }
    if system::placed_by_hand() {
        log("left a screenshot where it was dropped from the corner preview");
        return;
    }
    match store::import(root, src, Kind::Screenshot) {
        Ok(item) => {
            let path = copy_path(root, &item);
            let thumb = system::thumbnail(&path, 480);
            let original = src.to_owned();
            on_main(move |app| app.fly_in(item, thumb, original));
        }
        Err(e) => log(&format!("could not add a screenshot: {e}")),
    }
}

type Image = CFRetained<CGImage>;
