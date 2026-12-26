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

    /// Where a new screenshot of `px` pixels first appears: at a comfortable
    /// size around the pointer, fully on screen and clear of the shelf.
    pub fn flight_start(&self, px: (f64, f64), scale: f64, pointer: (f64, f64)) -> Rect {
        let s = self.screen;
        let (iw, ih) = ((px.0 / scale).max(1.0), (px.1 / scale).max(1.0));
        let fit = (s.w * 0.36 / iw).min(s.h * 0.36 / ih).min(1.0);
        let (w, h) = ((iw * fit).max(48.0), (ih * fit).max(48.0));
        let full_screen = iw >= s.w * 0.95 && ih >= s.h * 0.9;
        let (cx, cy) = if full_screen || !s.contains(pointer.0, pointer.1) {
            (s.x + s.w / 2.0, s.y + s.h * 0.42)
        } else {
            pointer
        };
        let edge = 24.0;
        let x = (cx - w / 2.0).clamp(s.x + edge, s.x + s.w - w - edge);
        let highest = (self.island.y - edge - h).max(s.y + edge);
        let y = (cy - h / 2.0).clamp(s.y + edge, highest);
        Rect::new(x, y, w, h)
    }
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
    fn scrolling_only_when_needed() {
        let l = Layout::new(Rect::new(0.0, 0.0, 1512.0, 982.0), 32.0, Some((663.0, 663.0)), 32.0);
        assert_eq!(l.max_scroll(0), 0.0);
        assert_eq!(l.max_scroll(4), 0.0);
        assert!(l.max_scroll(5) > 0.0);
    }

    #[test]
    fn flights_start_on_screen() {
        let s = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let l = Layout::new(s, 32.0, Some((550.0, 550.0)), 32.0);
        for px in [(2560.0, 1600.0), (4.0, 4.0), (3000.0, 20.0), (20.0, 3000.0), (600.0, 400.0)] {
            for p in [(0.0, 0.0), (1280.0, 800.0), (640.0, 400.0), (-500.0, 0.0)] {
                let r = l.flight_start(px, 2.0, p);
                assert!(inside(r, s) && r.y + r.h < l.island.y, "{px:?} {p:?} {r:?}");
            }
        }
    }
}
