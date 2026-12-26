//! Decides whether a click on the menu-bar icon opens or closes the panel.
//!
//! The panel hides itself when it loses focus, and pressing the icon can be
//! what takes the focus away. Asking "is it visible?" on release would then
//! find it closed and open it again. The answer is therefore fixed at the
//! press, counting a panel that was hidden by that same press as open.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Focus loss and the press belong to one click when they are this close.
const SAME_CLICK: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Clicks {
    hidden_by_focus_loss: Option<Instant>,
    open_at_press: Option<bool>,
}

#[derive(Default)]
pub struct TrayToggle(Mutex<Clicks>);

impl TrayToggle {
    pub fn hidden_by_focus_loss(&self, now: Instant) {
        self.0
            .lock()
            .expect("tray toggle lock")
            .hidden_by_focus_loss = Some(now);
    }

    pub fn pressed(&self, visible: bool, now: Instant) {
        let mut c = self.0.lock().expect("tray toggle lock");
        let just_hidden = c
            .hidden_by_focus_loss
            .take()
            .is_some_and(|at| now.duration_since(at) < SAME_CLICK);
        c.open_at_press = Some(visible || just_hidden);
    }

    /// True when the panel should be open after this click.
    pub fn released(&self, visible: bool) -> bool {
        let mut c = self.0.lock().expect("tray toggle lock");
        c.hidden_by_focus_loss = None;
        !c.open_at_press.take().unwrap_or(visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_alternate_between_open_and_closed() {
        let t = TrayToggle::default();
        let now = Instant::now();
        t.pressed(false, now);
        assert!(t.released(false));
        t.pressed(true, now);
        assert!(!t.released(true));
    }

    #[test]
    fn a_panel_hidden_by_the_press_itself_stays_closed() {
        let t = TrayToggle::default();
        let now = Instant::now();
        // Focus is lost just before the press is reported.
        t.hidden_by_focus_loss(now);
        t.pressed(false, now + Duration::from_millis(20));
        assert!(!t.released(false));
        // Focus is lost between press and release, however long it is held.
        t.pressed(true, now);
        t.hidden_by_focus_loss(now + Duration::from_secs(2));
        assert!(!t.released(false));
        // The next click opens it again at once.
        t.pressed(false, now + Duration::from_millis(2050));
        assert!(t.released(false));
    }

    #[test]
    fn a_panel_closed_earlier_opens() {
        let t = TrayToggle::default();
        let now = Instant::now();
        t.hidden_by_focus_loss(now);
        t.pressed(false, now + Duration::from_secs(1));
        assert!(t.released(false));
    }
}
