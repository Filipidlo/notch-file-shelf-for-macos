//! Sizes and positions. Bottom-left origin throughout, as in AppKit.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect { x, y, w, h }
    }
    pub fn grown(self, by: f64) -> Self {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    /// Edges count as inside: the pointer rests exactly on the screen's top edge.
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

pub const TILE_W: f64 = 128.0;
pub const TILE_H: f64 = 84.0;
pub const GAP: f64 = 10.0;
pub const TILE_RADIUS: f64 = 12.0;
pub const ISLAND_RADIUS: f64 = 30.0;
/// Concave curve where the open island meets the top of the screen.
pub const FLARE: f64 = 12.0;
/// Largest size of the little picture that flies into the notch.
const FLYER_W: f64 = 140.0;
const FLYER_H: f64 = 90.0;
const ISLAND_W: f64 = 600.0;
const PAD: f64 = 18.0;
/// Room around the open island for the spring to overshoot into.
const MARGIN: f64 = 28.0;

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub screen: Rect,
    /// The notch (or a stand-in pill), in screen coordinates.
    pub notch: Rect,
    /// The open shelf's window, in screen coordinates.
    pub panel: Rect,
    /// The open island, in screen coordinates.
    pub island: Rect,
    /// The visible part of the tile strip, in panel coordinates.
    pub clip: Rect,
}

impl Layout {
    /// `side_widths` are the usable areas left and right of a real notch.
    pub fn new(screen: Rect, top_inset: f64, side_widths: Option<(f64, f64)>, menu_bar: f64) -> Self {
        let top = screen.y + screen.h;
        let notch = match side_widths {
            Some((l, r)) if top_inset > 0.0 && l > 0.0 && screen.w - l - r > 40.0 => {
                Rect::new(screen.x + l, top - top_inset, screen.w - l - r, top_inset)
            }
            _ => {
                let h = menu_bar.clamp(22.0, 40.0);
                Rect::new(screen.x + screen.w / 2.0 - 95.0, top - h, 190.0, h)
            }
        };
        let w = ISLAND_W.min(screen.w - 2.0 * MARGIN);
        let h = notch.h + 8.0 + TILE_H + PAD;
        let centre = notch.x + notch.w / 2.0;
        let island = Rect::new(centre - w / 2.0, top - h, w, h);
        let panel = Rect::new(island.x - MARGIN, island.y - MARGIN, w + 2.0 * MARGIN, h + MARGIN);
        let clip = Rect::new(MARGIN + PAD, MARGIN + PAD, w - 2.0 * PAD, TILE_H);
        Layout { screen, notch, panel, island, clip }
    }

    /// Where a dragged file makes the island open early, so that it can be
    /// dropped without touching the top edge, which opens Mission Control.
    pub fn approach(&self) -> Rect {
        let below = 110.0;
        Rect::new(self.island.x, self.island.y - below, self.island.w, self.island.h + below)
    }

    pub fn strip_width(&self, count: usize) -> f64 {
        (count as f64 * (TILE_W + GAP) - GAP).max(self.clip.w)
    }
    pub fn max_scroll(&self, count: usize) -> f64 {
        self.strip_width(count) - self.clip.w
    }
    pub fn tile_x(index: usize) -> f64 {
        index as f64 * (TILE_W + GAP)
    }
    /// Where a flying screenshot lands: the first tile, in screen coordinates.
    pub fn first_tile(&self) -> Rect {
        Rect::new(self.panel.x + self.clip.x, self.panel.y + self.clip.y, TILE_W, TILE_H)
    }

    /// Where a new screenshot first appears: small, centred just below the
    /// notch, about 85% of the way up the screen, or below the open island.
    pub fn flight_start(&self, image: (f64, f64), open: bool) -> Rect {
        let s = self.screen;
        let fit = (FLYER_W / image.0.max(1.0)).min(FLYER_H / image.1.max(1.0));
        let (w, h) = ((image.0 * fit).max(24.0), (image.1 * fit).max(24.0));
        let middle = s.y + s.h * 0.86;
        let top = (middle + h / 2.0).min(if open { self.island.y } else { self.notch.y } - 12.0);
        Rect::new(self.notch.x + (self.notch.w - w) / 2.0, top - h, w, h)
    }

    /// Where it ends: shrunk inside the notch, or on the first tile if the
    /// shelf is open.
    pub fn flight_end(&self, start: Rect, open: bool) -> Rect {
        if open {
            return self.first_tile();
        }
        let n = self.notch;
        let k = (n.h * 0.7 / start.h).min(1.0);
        let (w, h) = (start.w * k, start.h * k);
        Rect::new(n.x + (n.w - w) / 2.0, n.y + (n.h - h) / 2.0, w, h)
    }
}

/// Whether a drag from `from` to `to` picked up the preview macOS shows in the
/// bottom-right corner after a screenshot. Pushing the preview off the right
/// edge only dismisses it, so that does not count.
pub fn is_preview_drag(screen: Rect, from: (f64, f64), to: (f64, f64)) -> bool {
    let corner = Rect::new(screen.x + screen.w - 340.0, screen.y, 340.0, 260.0);
    corner.contains(from.0, from.1) && (from.0 - to.0 > 30.0 || to.1 - from.1 > 30.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn inside(a: Rect, b: Rect) -> bool {
        b.contains(a.x, a.y) && b.contains(a.x + a.w, a.y + a.h)
    }

    #[test]
    fn macbook_notch() {
        let l = Layout::new(Rect::new(0.0, 0.0, 1512.0, 982.0), 32.0, Some((663.5, 663.5)), 32.0);
        assert_eq!(l.notch, Rect::new(663.5, 950.0, 185.0, 32.0));
        assert!(inside(l.notch, l.island) && inside(l.island, l.panel));
        assert!(l.notch.contains(756.0, 982.0), "pointer on the very top edge");
        // Tiles must sit below the camera housing.
        let t = l.first_tile();
        assert!(inside(t, l.island) && t.y + t.h < l.notch.y);
    }

    #[test]
    fn external_display_without_notch_and_offset_origin() {
        let s = Rect::new(-1920.0, 200.0, 1920.0, 1080.0);
        let l = Layout::new(s, 0.0, None, 24.0);
        assert!(inside(l.notch, s) && inside(l.island, s));
        assert_eq!(l.notch.x + l.notch.w / 2.0, -960.0);
    }

    #[test]
    fn island_opens_before_a_drag_reaches_it() {
        let l = Layout::new(Rect::new(0.0, 0.0, 1512.0, 982.0), 32.0, Some((663.5, 663.5)), 32.0);
        assert!(inside(l.island, l.approach()));
        assert!(l.approach().contains(756.0, l.island.y - 100.0));
        assert!(!l.approach().contains(756.0, 491.0), "the middle of the screen");
    }

    #[test]
    fn preview_drags() {
        let s = Rect::new(0.0, 0.0, 1512.0, 982.0);
        assert!(is_preview_drag(s, (1400.0, 80.0), (700.0, 500.0)));
        assert!(!is_preview_drag(s, (1400.0, 80.0), (1405.0, 82.0)), "a click");
        assert!(!is_preview_drag(s, (1400.0, 80.0), (1511.0, 85.0)), "a swipe to dismiss");
        assert!(!is_preview_drag(s, (400.0, 500.0), (700.0, 800.0)), "a drag elsewhere");
    }

    #[test]
    fn scrolling_only_when_needed() {
        let l = Layout::new(Rect::new(0.0, 0.0, 1512.0, 982.0), 32.0, Some((663.0, 663.0)), 32.0);
        assert_eq!(l.max_scroll(0), 0.0);
        assert_eq!(l.max_scroll(4), 0.0);
        assert!(l.max_scroll(5) > 0.0);
    }

    #[test]
    fn flights_are_small_and_stay_near_the_notch() {
        let s = Rect::new(0.0, 0.0, 1512.0, 982.0);
        let l = Layout::new(s, 32.0, Some((663.5, 663.5)), 32.0);
        for image in [(480.0, 312.0), (4.0, 4.0), (480.0, 3.0), (3.0, 480.0)] {
            let r = l.flight_start(image, false);
            assert!(r.w <= FLYER_W && r.h <= FLYER_H && r.y >= s.h * 0.8, "{r:?}");
            assert!(r.y + r.h < l.notch.y);
            assert!(inside(l.flight_end(r, false), l.notch));
            let r = l.flight_start(image, true);
            assert!(r.y + r.h < l.island.y && inside(r, s));
        }
    }
}
