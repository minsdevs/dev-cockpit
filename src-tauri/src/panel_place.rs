//! Where the panel opens: under the menu-bar icon, always fully on a screen.
//!
//! macOS can report a place for the icon that is on no screen, and a hidden
//! panel has no current monitor to correct it with. So the screens themselves
//! decide, and for a click the pointer is trusted over the reported icon.

const GAP: f64 = 6.0;
const EDGE: f64 = 8.0;

/// A screen without its menu bar and Dock, in logical coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub scale: f64,
    /// Top and bottom of the whole screen, menu bar included.
    pub top: f64,
    pub bottom: f64,
}

impl Screen {
    /// The logical x of a physical point, when the point is on this screen.
    fn holds(&self, (x, y): (f64, f64)) -> Option<f64> {
        let (x, y) = (x / self.scale, y / self.scale);
        (x >= self.x && x <= self.x + self.width && y >= self.top && y <= self.bottom).then_some(x)
    }
}

/// Top-left corner for a panel of `width`. `candidates` are physical points
/// the panel should hang from, best first; the first screen is the primary.
pub fn origin(width: f64, candidates: &[(f64, f64)], screens: &[Screen]) -> Option<(f64, f64)> {
    let found = candidates
        .iter()
        .find_map(|&p| screens.iter().find_map(|s| Some((s, s.holds(p)?))));
    let (screen, center) = match found {
        Some(hit) => hit,
        // Near the icons, which are at the right end of the menu bar.
        None => screens.first().map(|s| (s, s.x + s.width))?,
    };
    let left = screen.x + EDGE;
    let right = (screen.x + screen.width - width - EDGE).max(left);
    Some(((center - width / 2.0).clamp(left, right), screen.y + GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: Screen = Screen {
        x: 0.0,
        y: 30.0,
        width: 3008.0,
        scale: 2.0,
        top: 0.0,
        bottom: 1692.0,
    };
    const LAPTOP: Screen = Screen {
        x: 3008.0,
        y: 38.0,
        width: 1512.0,
        scale: 1.0,
        top: 0.0,
        bottom: 982.0,
    };

    #[test]
    fn hangs_centered_under_the_icon() {
        assert_eq!(
            origin(460.0, &[(4757.0, 30.0)], &[DESK]),
            Some((2148.5, 36.0))
        );
    }

    #[test]
    fn stays_on_the_screen_near_its_edges() {
        assert_eq!(
            origin(460.0, &[(6000.0, 30.0)], &[DESK]),
            Some((2540.0, 36.0))
        );
        assert_eq!(origin(460.0, &[(10.0, 30.0)], &[DESK]), Some((8.0, 36.0)));
    }

    #[test]
    fn ignores_a_place_that_is_on_no_screen() {
        // Seen on macOS 27: the icon was at 2352, reported beyond the edge.
        let reported = (6452.0, 48.0);
        assert_eq!(
            origin(460.0, &[(4757.0, 30.0), reported], &[DESK]),
            Some((2148.5, 36.0))
        );
        assert_eq!(origin(460.0, &[reported], &[DESK]), Some((2540.0, 36.0)));
        assert_eq!(origin(460.0, &[reported], &[]), None);
    }

    #[test]
    fn opens_on_the_screen_that_was_clicked() {
        assert_eq!(
            origin(460.0, &[(4000.0, 10.0)], &[LAPTOP, DESK]),
            Some((3770.0, 44.0))
        );
    }
}
