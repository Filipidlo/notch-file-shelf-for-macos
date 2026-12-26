//! Shapes and motion.
use super::{white, Image, Tile};
use crate::layout::{Layout, FLARE, ISLAND_RADIUS};
use objc2::{rc::Retained, runtime::AnyObject, ClassType};
use objc2_app_kit::{NSAnimationContext, NSView};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGMutablePath, CGPath};
use objc2_foundation::{ns_string, NSNumber, NSString, NSValue};
use objc2_quartz_core::*;

pub const FLIGHT_MS: u64 = 620;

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
    let (rect, r, f) = if open { (l.island, ISLAND_RADIUS, FLARE) } else { (l.notch, 10.0, 0.0) };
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
        l.setCornerRadius(16.0);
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

/// Carries the picture along a curve up into its tile.
pub fn fly(l: &CALayer, to: CGRect, radius: f64) {
    let seconds = FLIGHT_MS as f64 / 1000.0;
    let ease = CAMediaTimingFunction::functionWithControlPoints(0.45, 0.0, 0.15, 1.0);
    let start = l.position();
    let end = CGPoint::new(to.origin.x + to.size.width / 2.0, to.origin.y + to.size.height / 2.0);
    let size = l.bounds().size;

    let track = CGMutablePath::new();
    unsafe {
        CGMutablePath::move_to_point(Some(&track), std::ptr::null(), start.x, start.y);
        // Rise first, then swing across.
        let (cx, cy) = (start.x + (end.x - start.x) * 0.15, start.y + (end.y - start.y) * 0.75);
        CGMutablePath::add_quad_curve_to_point(Some(&track), std::ptr::null(), cx, cy, end.x, end.y);
    }
    let travel = CAKeyframeAnimation::animationWithKeyPath(Some(ns_string!("position")));
    travel.setPath(Some(&track));
    travel.setCalculationMode(unsafe { kCAAnimationPaced });

    let rect = |s: CGSize| NSValue::new::<CGRect>(CGRect::new(CGPoint::new(0.0, 0.0), s));
    let shrink = basic(ns_string!("bounds"), &rect(size), &rect(to.size), seconds);
    let round = basic(
        ns_string!("cornerRadius"),
        &NSNumber::new_f64(l.cornerRadius()),
        &NSNumber::new_f64(radius),
        seconds,
    );
    instantly(|| {
        l.setPosition(end);
        l.setBounds(CGRect::new(CGPoint::new(0.0, 0.0), to.size));
        l.setCornerRadius(radius);
    });
    let all: [(&CAAnimation, &NSString); 3] = [
        (travel.as_super().as_super(), ns_string!("travel")),
        (shrink.as_super().as_super(), ns_string!("shrink")),
        (round.as_super().as_super(), ns_string!("round")),
    ];
    for (a, key) in all {
        a.setDuration(seconds);
        a.setTimingFunction(Some(&ease));
        l.addAnimation_forKey(a, Some(key));
    }
}

/// A small bounce as something settles on the shelf.
pub fn pop(tile: &Tile) {
    if let Some(l) = tile.picture_layer() {
        l.addAnimation_forKey(&scale_spring(0.92), Some(ns_string!("pop")));
    }
}
