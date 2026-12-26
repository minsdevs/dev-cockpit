//! Desktop widget: a small window that sits on the desktop, above the icons
//! and below every app window. It never takes keyboard focus.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow};

use crate::config;

pub const LABEL: &str = "widget";
const WIDTH: f64 = 300.0;
/// Until the page reports how tall its content is.
const INITIAL_HEIGHT: f64 = 160.0;
const MIN_HEIGHT: f64 = 60.0;
const MAX_HEIGHT: f64 = 900.0;
const MARGIN: f64 = 24.0;
/// A drag sends a stream of move events; store only where it ended.
const SAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Point {
    x: f64,
    y: f64,
}

/// One screen in logical coordinates, without the menu bar and the Dock.
#[derive(Debug, Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Default)]
pub struct WidgetState {
    /// Where we put the window ourselves; only a move away from it is stored.
    placed: Mutex<Option<Point>>,
    moves: AtomicU64,
    menu_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
}

impl WidgetState {
    pub fn set_menu_item(&self, item: CheckMenuItem<tauri::Wry>) {
        *self.menu_item.lock().expect("widget menu lock") = Some(item);
    }
}

/// Open or close the widget so that it matches the setting.
pub fn sync(app: &AppHandle, enabled: bool) {
    let state = app.state::<WidgetState>();
    if let Some(item) = &*state.menu_item.lock().expect("widget menu lock") {
        let _ = item.set_checked(enabled);
    }
    match (app.get_webview_window(LABEL), enabled) {
        (None, true) => {
            if let Err(e) = open(app, &state) {
                eprintln!("desktop widget could not be opened: {e}");
            }
        }
        // `close` would only hide it: the app intercepts close requests.
        (Some(win), false) => {
            let _ = win.destroy();
        }
        _ => {}
    }
}

fn open(app: &AppHandle, state: &WidgetState) -> tauri::Result<()> {
    use tauri::window::{Effect, EffectState, EffectsBuilder};

    let at = position(load_position(), &areas(app));
    *state.placed.lock().expect("widget position lock") = Some(at);
    let win = tauri::WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Dev Cockpit Widget")
        .inner_size(WIDTH, INITIAL_HEIGHT)
        .position(at.x, at.y)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .focusable(false)
        .accept_first_mouse(true)
        .effects(
            EffectsBuilder::new()
                .effect(Effect::Popover)
                // It is never the key window, so it would always look inactive.
                .state(EffectState::Active)
                .radius(18.0)
                .build(),
        )
        .build()?;
    pin_to_desktop(&win)
}

/// Keep the window on the desktop of every Space, also during Mission Control
/// and "Show Desktop", and show it without activating the app.
#[cfg(target_os = "macos")]
fn pin_to_desktop(win: &WebviewWindow) -> tauri::Result<()> {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
    use objc2_core_graphics::{CGWindowLevelForKey, CGWindowLevelKey};

    let handle = win.clone();
    win.run_on_main_thread(move || {
        let Ok(ptr) = handle.ns_window() else { return };
        // SAFETY: Tauri returns the live NSWindow of `handle`, which outlives
        // this closure, and the closure runs on the main thread.
        let ns_window: &NSWindow = unsafe { &*ptr.cast() };
        let icons = CGWindowLevelForKey(CGWindowLevelKey::DesktopIconWindowLevelKey);
        ns_window.setLevel(icons as isize + 1);
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.orderFrontRegardless();
    })
}

#[cfg(not(target_os = "macos"))]
fn pin_to_desktop(win: &WebviewWindow) -> tauri::Result<()> {
    win.set_always_on_bottom(true)?;
    win.show()
}

/// Fit the window to its content. The top-left corner stays where it is.
pub fn resize(win: &WebviewWindow, height: f64) -> Result<(), String> {
    if win.label() != LABEL || !height.is_finite() {
        return Err("not the desktop widget".into());
    }
    win.set_size(LogicalSize::new(
        WIDTH,
        height.clamp(MIN_HEIGHT, MAX_HEIGHT),
    ))
    .map_err(|e| e.to_string())
}

/// Remember where the user dragged the widget.
pub fn moved(app: &AppHandle) {
    let state = app.state::<WidgetState>();
    let this_move = state.moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SAVE_DELAY).await;
        let state = app.state::<WidgetState>();
        if state.moves.load(Ordering::Relaxed) != this_move {
            return;
        }
        let Some(win) = app.get_webview_window(LABEL) else {
            return;
        };
        let (Ok(pos), Ok(scale)) = (win.outer_position(), win.scale_factor()) else {
            return;
        };
        let LogicalPosition { x, y } = pos.to_logical::<f64>(scale);
        let now = Point { x, y };
        let mut placed = state.placed.lock().expect("widget position lock");
        if placed.is_some_and(|p| (p.x - x).abs() < 2.0 && (p.y - y).abs() < 2.0) {
            return;
        }
        *placed = Some(now);
        let _ = save_position(now);
    });
}

fn areas(app: &AppHandle) -> Vec<Area> {
    let primary = app.primary_monitor().ok().flatten();
    let rest = app.available_monitors().unwrap_or_default();
    primary
        .into_iter()
        .chain(rest)
        .map(|m| {
            let scale = m.scale_factor();
            let pos = m.work_area().position.to_logical::<f64>(scale);
            let size = m.work_area().size.to_logical::<f64>(scale);
            Area {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// The stored position when its title is still on a screen, else the top
/// right of the primary screen (the first area).
fn position(saved: Option<Point>, areas: &[Area]) -> Point {
    let on_screen = |p: &Point| {
        areas.iter().any(|a| {
            let center = p.x + WIDTH / 2.0;
            center >= a.x && center <= a.x + a.width && p.y >= a.y && p.y <= a.y + a.height - 40.0
        })
    };
    saved
        .filter(on_screen)
        .unwrap_or_else(|| match areas.first() {
            Some(a) => Point {
                x: a.x + a.width - WIDTH - MARGIN,
                y: a.y + MARGIN,
            },
            None => Point {
                x: MARGIN,
                y: MARGIN * 2.0,
            },
        })
}

/// Kept apart from config.json: a position belongs to this Mac's screens and
/// must not travel with a settings backup.
fn position_path() -> PathBuf {
    config::config_dir().join("widget.json")
}

fn load_position() -> Option<Point> {
    serde_json::from_str(&fs::read_to_string(position_path()).ok()?).ok()
}

fn save_position(at: Point) -> std::io::Result<()> {
    let tmp = config::config_dir().join("widget.json.tmp");
    fs::write(&tmp, serde_json::to_string(&at)?)?;
    fs::rename(tmp, position_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Area = Area {
        x: 0.0,
        y: 38.0,
        width: 1512.0,
        height: 860.0,
    };
    const LEFT_DISPLAY: Area = Area {
        x: -1920.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    #[test]
    fn starts_at_the_top_right_of_the_primary_screen() {
        let p = position(None, &[LAPTOP, LEFT_DISPLAY]);
        assert_eq!(p, Point { x: 1188.0, y: 62.0 });
    }

    #[test]
    fn a_stored_position_survives_only_while_its_screen_is_there() {
        let saved = Point {
            x: -1000.0,
            y: 300.0,
        };
        assert_eq!(position(Some(saved), &[LAPTOP, LEFT_DISPLAY]), saved);
        assert_eq!(position(Some(saved), &[LAPTOP]), position(None, &[LAPTOP]));
        let below = Point { x: 100.0, y: 890.0 };
        assert_eq!(position(Some(below), &[LAPTOP]), position(None, &[LAPTOP]));
    }

    #[test]
    fn no_screen_information_still_gives_a_visible_position() {
        assert_eq!(position(None, &[]), Point { x: 24.0, y: 48.0 });
    }
}
