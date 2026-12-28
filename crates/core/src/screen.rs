//! Which monitors are covered by something in full screen.

use crate::layout::PixelRect;
use crate::titles::Can;

/// The window that has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Front {
    pub window: isize,
    pub rect: PixelRect,
    /// A normal maximized window. With no taskbar around it can be as large as
    /// the monitor, but it isn't full screen.
    pub maximized: bool,
    /// The desktop also covers the monitor.
    pub desktop: bool,
    /// Windows reports a game that has the graphics card for itself.
    pub exclusive: bool,
    /// Where its minimize, maximize and close buttons are.
    pub buttons: PixelRect,
    pub can: Can,
    /// The user is moving it or changing its size.
    pub moving: bool,
    /// It has more rights than Cuttlebar, so Windows hides its keys from the hook.
    pub above: bool,
}

impl Front {
    /// Is a part of it in this place? The desktop is below everything.
    pub fn reaches(&self, place: PixelRect) -> bool {
        !self.desktop && self.overlaps(place)
    }

    fn overlaps(&self, place: PixelRect) -> bool {
        let (r, p) = (self.rect, place);
        r.x < p.x + p.width && p.x < r.x + r.width && r.y < p.y + p.height && p.y < r.y + r.height
    }

    /// Does it cover the monitor with this area?
    pub fn covers(&self, monitor: PixelRect) -> bool {
        let (r, m) = (self.rect, monitor);
        let fills = r.x <= m.x
            && r.y <= m.y
            && r.x + r.width >= m.x + m.width
            && r.y + r.height >= m.y + m.height;
        !self.desktop && ((fills && !self.maximized) || (self.exclusive && self.overlaps(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: PixelRect = PixelRect { x: 0, y: 0, width: 1920, height: 1200 };
    const RIGHT: PixelRect = PixelRect { x: 1920, y: 0, width: 2560, height: 1440 };

    fn front(rect: PixelRect) -> Front {
        Front { window: 1, rect, ..Default::default() }
    }

    #[test]
    fn only_the_covered_monitor_counts() {
        let game = front(RIGHT);
        assert!(game.covers(RIGHT) && !game.covers(LEFT));
        let video = front(PixelRect { x: -1, y: -1, width: 1922, height: 1202 });
        assert!(video.covers(LEFT) && !video.covers(RIGHT));
    }

    #[test]
    fn ordinary_windows_dont_count() {
        assert!(!front(PixelRect { height: 1199, ..LEFT }).covers(LEFT));
        let grown = PixelRect { x: -9, y: -9, width: 1938, height: 1218 };
        assert!(!Front { maximized: true, ..front(grown) }.covers(LEFT));
        assert!(!Front { desktop: true, ..front(LEFT) }.covers(LEFT));
        assert!(!Front::default().covers(LEFT));
    }

    #[test]
    fn an_exclusive_game_counts_at_any_resolution() {
        let small = PixelRect { x: 0, y: 0, width: 1280, height: 720 };
        let game = Front { exclusive: true, ..front(small) };
        assert!(game.covers(LEFT) && !game.covers(RIGHT));
    }
}
