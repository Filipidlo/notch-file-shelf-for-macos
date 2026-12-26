//! Shapes and motion.
use super::{white, Image, Tile};
use crate::layout::{Layout, Rect, FLARE, ISLAND_RADIUS};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSAnimationContext, NSView};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect};
use objc2_core_graphics::{CGMutablePath, CGPath};
use objc2_foundation::{ns_string, NSNumber, NSString, NSValue};
use objc2_quartz_core::*;

pub const FLIGHT_MS: u64 = 430;
pub const SWELL_MS: u64 = 360;

/// Changes layers without the implicit animations.
pub fn instantly(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

pub fn group(animated: bool, f: impl FnOnce()) {
    NSAnimationContext::beginGrouping();
    let c = NSAnimationContext::currentContext();
    c.setDuration(if animated { 0.28 } else { 0.0 });
    c.setAllowsImplicitAnimation(animated);
    f();
    NSAnimationContext::endGrouping();
}

/// The island's outline in panel coordinates. Open and closed outlines have
/// the same segments, which is what lets one morph into the other.
pub fn island_path(l: &Layout, open: bool) -> CFRetained<CGMutablePath> {
    if open { outline(l, l.island, ISLAND_RADIUS, FLARE) } else { outline(l, l.notch, 10.0, 0.0) }
}

fn outline(l: &Layout, rect: Rect, r: f64, f: f64) -> CFRetained<CGMutablePath> {
    let (x0, y0) = (rect.x - l.panel.x, rect.y - l.panel.y);
    let (x1, y1) = (x0 + rect.w, y0 + rect.h);
    let p = CGMutablePath::new();
    // 0.5523 makes a cubic follow a quarter circle.
    let k = 0.4477;
    unsafe {
        let line = |x, y| CGMutablePath::add_line_to_point(Some(&p), std::ptr::null(), x, y);
        let curve = |ax, ay, bx, by, x, y| {
            CGMutablePath::add_curve_to_point(Some(&p), std::ptr::null(), ax, ay, bx, by, x, y)
        };
        CGMutablePath::move_to_point(Some(&p), std::ptr::null(), x0 - f, y1);
        curve(x0 - f * k, y1, x0, y1 - f * k, x0, y1 - f);
        line(x0, y0 + r);
        curve(x0, y0 + r * k, x0 + r * k, y0, x0 + r, y0);
        line(x1 - r, y0);
        curve(x1 - r * k, y0, x1, y0 + r * k, x1, y0 + r);
        line(x1, y1 - f);
        curve(x1, y1 - f * k, x1 + f * k, y1, x1 + f, y1);
    }
    CGMutablePath::close_subpath(Some(&p));
    p
}

fn object(path: &CGPath) -> &AnyObject {
    path.as_ref()
}

/// Springs the island from wherever it currently is to `to`.
pub fn morph(mask: &CAShapeLayer, to: &CGPath, opening: bool) {
    let shown = unsafe { mask.presentationLayer() }.and_then(|l| l.downcast::<CAShapeLayer>().ok());
    let from = shown.and_then(|l| l.path()).or_else(|| mask.path());
    let a = CASpringAnimation::animationWithKeyPath(Some(ns_string!("path")));
    a.setMass(1.0);
    a.setStiffness(if opening { 260.0 } else { 340.0 });
    a.setDamping(if opening { 23.0 } else { 37.0 });
    a.setDuration(a.settlingDuration());
    unsafe {
        a.setFromValue(from.as_deref().map(object));
        a.setToValue(Some(object(to)));
    }
    instantly(|| mask.setPath(Some(to)));
    mask.addAnimation_forKey(&a, Some(ns_string!("morph")));
}

/// Out and back once, from the closed outline.
pub fn swell(mask: &CAShapeLayer, l: &Layout) {
    let n = l.notch;
    let big = outline(l, Rect::new(n.x - 12.0, n.y - 9.0, n.w + 24.0, n.h + 9.0), 15.0, 5.0);
    let rest = island_path(l, false);
    let a = basic(ns_string!("path"), object(&rest), object(&big), SWELL_MS as f64 / 2000.0);
    a.setAutoreverses(true);
    mask.addAnimation_forKey(&a, Some(ns_string!("morph")));
}

pub fn fade(view: &NSView, to: f32, seconds: f64, delay: f64) {
    let Some(layer) = view.layer() else { return };
    let from = unsafe { layer.presentationLayer() }.map_or(layer.opacity(), |l| l.opacity());
    // With the shelf closed the content is still marked visible the first time.
    let from = if to > 0.5 && from > 0.99 { 0.0 } else { from };
    let a = basic(ns_string!("opacity"), &NSNumber::new_f32(from), &NSNumber::new_f32(to), seconds);
    if delay > 0.0 {
        a.setBeginTime(layer.convertTime_fromLayer(CACurrentMediaTime(), None) + delay);
        a.setFillMode(unsafe { kCAFillModeBackwards });
    }
    // Through the view: AppKit owns this layer and would reset its opacity.
    instantly(|| view.setAlphaValue(to as f64));
    layer.addAnimation_forKey(&a, Some(ns_string!("fade")));
}

fn basic(key: &NSString, from: &AnyObject, to: &AnyObject, seconds: f64) -> Retained<CABasicAnimation> {
    let a = CABasicAnimation::animationWithKeyPath(Some(key));
    unsafe {
        a.setFromValue(Some(from));
        a.setToValue(Some(to));
    }
    a.setDuration(seconds);
    a.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(unsafe {
        kCAMediaTimingFunctionEaseOut
    })));
    a
}

pub fn flying_picture(image: &Image, frame: CGRect, scale: f64) -> Retained<CALayer> {
    let l = CALayer::layer();
    instantly(|| {
        l.setFrame(frame);
        l.setContentsScale(scale);
        l.setContentsGravity(unsafe { kCAGravityResizeAspectFill });
        l.setMasksToBounds(true);
        l.setCornerRadius(12.0);
        l.setCornerCurve(unsafe { kCACornerCurveContinuous });
        l.setBorderWidth(1.0);
        l.setBorderColor(Some(&white(0.35).CGColor()));
        unsafe { l.setContents(Some((**image).as_ref())) };
    });
    l
}

fn scale_spring(from: f64) -> Retained<CASpringAnimation> {
    let a = CASpringAnimation::animationWithKeyPath(Some(ns_string!("transform.scale")));
    a.setMass(1.0);
    a.setStiffness(320.0);
    a.setDamping(20.0);
    a.setDuration(a.settlingDuration());
    unsafe {
        a.setFromValue(Some(&NSNumber::new_f64(from)));
        a.setToValue(Some(&NSNumber::new_f64(1.0)));
    }
    a
}

pub fn appear(l: &CALayer) {
    l.addAnimation_forKey(&scale_spring(0.86), Some(ns_string!("scale")));
    let fade = basic(ns_string!("opacity"), &NSNumber::new_f32(0.0), &NSNumber::new_f32(1.0), 0.16);
    l.addAnimation_forKey(&fade, Some(ns_string!("fade")));
}

/// Lifts the picture to `to`; `vanish` also fades it out at the very end.
pub fn fly(l: &CALayer, to: CGRect, radius: f64, vanish: bool) {
    let seconds = FLIGHT_MS as f64 / 1000.0;
    let ease = CAMediaTimingFunction::functionWithControlPoints(0.5, 0.0, 0.3, 1.0);
    let end = CGPoint::new(to.origin.x + to.size.width / 2.0, to.origin.y + to.size.height / 2.0);
    let bounds = CGRect::new(CGPoint::new(0.0, 0.0), to.size);
    let moves = [
        basic(ns_string!("position"), &NSValue::new::<CGPoint>(l.position()), &NSValue::new::<CGPoint>(end), seconds),
        basic(ns_string!("bounds"), &NSValue::new::<CGRect>(l.bounds()), &NSValue::new::<CGRect>(bounds), seconds),
        basic(ns_string!("cornerRadius"), &NSNumber::new_f64(l.cornerRadius()), &NSNumber::new_f64(radius), seconds),
    ];
    instantly(|| {
        l.setPosition(end);
        l.setBounds(bounds);
        l.setCornerRadius(radius);
    });
    for (a, key) in moves.iter().zip([ns_string!("rise"), ns_string!("shrink"), ns_string!("round")]) {
        a.setTimingFunction(Some(&ease));
        l.addAnimation_forKey(a, Some(key));
    }
    if vanish {
        let a = basic(ns_string!("opacity"), &NSNumber::new_f32(1.0), &NSNumber::new_f32(0.0), seconds * 0.3);
        a.setBeginTime(l.convertTime_fromLayer(CACurrentMediaTime(), None) + seconds * 0.7);
        a.setFillMode(unsafe { kCAFillModeBackwards });
        instantly(|| l.setOpacity(0.0));
        l.addAnimation_forKey(&a, Some(ns_string!("vanish")));
    }
}

/// A small bounce as something settles on the shelf.
pub fn pop(tile: &Tile) {
    if let Some(l) = tile.picture_layer() {
        l.addAnimation_forKey(&scale_spring(0.92), Some(ns_string!("pop")));
    }
}
