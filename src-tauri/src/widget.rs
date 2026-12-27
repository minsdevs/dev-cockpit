//! Desktop widgets: small windows that sit on the desktop, above the icons
//! and below every app window. They never take keyboard focus.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow};

use crate::config;
use crate::models::AppConfig;

/// Each widget has its own window, setting, menu item and stored position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What is running, which ports are open, recent files.
    Overview,
    /// How much of each AI plan is used.
    Limits,
    /// What to study today, step by step.
    Study,
    /// Which AI coding sessions work, wait or are finished.
    Agents,
    /// What only the user can do, by due date.
    Todo,
    /// Whether background jobs ran and succeeded.
    Automations,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Overview,
        Kind::Limits,
        Kind::Study,
        Kind::Agents,
        Kind::Todo,
        Kind::Automations,
    ];

    /// Window label, also the id of its tray menu item.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Overview => "widget",
            Kind::Limits => "limits-widget",
            Kind::Study => "study-widget",
            Kind::Agents => "agents-widget",
            Kind::Todo => "todo-widget",
            Kind::Automations => "automations-widget",
        }
    }

    pub fn from_label(label: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.label() == label)
    }

    pub fn menu_text(self) -> &'static str {
        match self {
            Kind::Overview => "Open Now",
            Kind::Limits => "AI Limits",
            Kind::Study => "Today\u{2019}s Study",
            Kind::Agents => "AI Sessions",
            Kind::Todo => "To Do",
            Kind::Automations => "Automations",
        }
    }

    pub fn enabled(self, config: &AppConfig) -> bool {
        match self {
            Kind::Overview => config.desktop_widget,
            Kind::Limits => config.limits_widget,
            Kind::Study => config.study_widget,
            Kind::Agents => config.agents_widget,
            Kind::Todo => config.todo_widget,
            Kind::Automations => config.automations_widget,
        }
    }

    pub fn toggle(self, config: &mut AppConfig) {
        let setting = match self {
            Kind::Overview => &mut config.desktop_widget,
            Kind::Limits => &mut config.limits_widget,
            Kind::Study => &mut config.study_widget,
            Kind::Agents => &mut config.agents_widget,
            Kind::Todo => &mut config.todo_widget,
            Kind::Automations => &mut config.automations_widget,
        };
        *setting = !*setting;
    }

    fn width(self) -> f64 {
        match self {
            Kind::Overview => 980.0,
            Kind::Study => 620.0,
            Kind::Limits | Kind::Agents | Kind::Todo | Kind::Automations => 560.0,
        }
    }

    /// Kept apart from config.json: a position belongs to this Mac's screens
    /// and must not travel with a settings backup.
    fn position_path(self) -> PathBuf {
        config::config_dir().join(format!("{}.json", self.label()))
    }
}

/// Until the page reports how tall its content is.
const INITIAL_HEIGHT: f64 = 160.0;
const MIN_HEIGHT: f64 = 60.0;
/// Kept visible even when the widget sits at the very bottom of a screen.
const MIN_ROOM: f64 = 200.0;
/// Space left below the widget when its content reaches the end of the screen.
const BOTTOM_GAP: f64 = 12.0;
const MARGIN: f64 = 24.0;
/// About how tall a widget is that starts at the bottom of the screen.
const START_HEIGHT: f64 = 360.0;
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
pub struct WidgetState([Slot; Kind::ALL.len()]);

/// What is remembered about one widget while the app runs.
#[derive(Default)]
struct Slot {
    /// Where we put the window ourselves; only a move away from it is stored.
    placed: Mutex<Option<Point>>,
    moves: AtomicU64,
    /// Height of everything the page wants to show.
    content_height: Mutex<f64>,
    menu_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
}

impl WidgetState {
    fn of(&self, kind: Kind) -> &Slot {
        &self.0[kind as usize]
    }

    pub fn set_menu_item(&self, kind: Kind, item: CheckMenuItem<tauri::Wry>) {
        *self.of(kind).menu_item.lock().expect("widget menu lock") = Some(item);
    }
}

/// Open or close every widget so that it matches its setting.
pub fn sync(app: &AppHandle, config: &AppConfig) {
    for kind in Kind::ALL {
        sync_one(app, kind, kind.enabled(config));
    }
}

fn sync_one(app: &AppHandle, kind: Kind, enabled: bool) {
    let state = app.state::<WidgetState>();
    let slot = state.of(kind);
    if let Some(item) = &*slot.menu_item.lock().expect("widget menu lock") {
        let _ = item.set_checked(enabled);
    }
    match (app.get_webview_window(kind.label()), enabled) {
        (None, true) => {
            if let Err(e) = open(app, kind, slot) {
                eprintln!("{} could not be opened: {e}", kind.label());
            }
        }
        // `close` would only hide it: the app intercepts close requests.
        (Some(win), false) => {
            let _ = win.destroy();
        }
        _ => {}
    }
}

fn open(app: &AppHandle, kind: Kind, slot: &Slot) -> tauri::Result<()> {
    use tauri::window::{Effect, EffectState, EffectsBuilder};

    let at = position(kind, load_position(kind), &areas(app));
    *slot.placed.lock().expect("widget position lock") = Some(at);
    let win =
        tauri::WebviewWindowBuilder::new(app, kind.label(), WebviewUrl::App("index.html".into()))
            .title(format!("Dev Cockpit {}", kind.menu_text()))
            .inner_size(kind.width(), INITIAL_HEIGHT)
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
    let kind = Kind::from_label(win.label()).ok_or("not a desktop widget")?;
    if !height.is_finite() {
        return Err("not a height".into());
    }
    let state = win.state::<WidgetState>();
    *state
        .of(kind)
        .content_height
        .lock()
        .expect("widget height lock") = height;
    fit(win, kind, height)
}

fn fit(win: &WebviewWindow, kind: Kind, content: f64) -> Result<(), String> {
    let at = here(win).ok_or("the widget has no position")?;
    let height = visible_height(content, at, &areas(win.app_handle()));
    win.set_size(LogicalSize::new(kind.width(), height))
        .map_err(|e| e.to_string())
}

fn here(win: &WebviewWindow) -> Option<Point> {
    let scale = win.scale_factor().ok()?;
    let LogicalPosition { x, y } = win.outer_position().ok()?.to_logical::<f64>(scale);
    Some(Point { x, y })
}

/// As tall as the content, but not past the bottom of the screen it is on:
/// the page scrolls what does not fit.
fn visible_height(content: f64, at: Point, areas: &[Area]) -> f64 {
    let room = areas
        .iter()
        .find(|a| holds_title(a, at))
        .map_or(f64::INFINITY, |a| a.y + a.height - at.y - BOTTOM_GAP);
    content.min(room.max(MIN_ROOM)).max(MIN_HEIGHT)
}

/// Judged by the title's left end, so a widget placed when it was narrower
/// still counts as on that screen.
fn holds_title(a: &Area, p: Point) -> bool {
    p.x + MARGIN >= a.x
        && p.x + MARGIN <= a.x + a.width
        && p.y >= a.y
        && p.y <= a.y + a.height - 40.0
}

/// Remember where the user dragged a widget.
pub fn moved(app: &AppHandle, kind: Kind) {
    let state = app.state::<WidgetState>();
    let this_move = state.of(kind).moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SAVE_DELAY).await;
        let state = app.state::<WidgetState>();
        let slot = state.of(kind);
        if slot.moves.load(Ordering::Relaxed) != this_move {
            return;
        }
        let Some(win) = app.get_webview_window(kind.label()) else {
            return;
        };
        let Some(now) = here(&win) else {
            return;
        };
        let mut placed = slot.placed.lock().expect("widget position lock");
        if placed.is_some_and(|p| (p.x - now.x).abs() < 2.0 && (p.y - now.y).abs() < 2.0) {
            return;
        }
        *placed = Some(now);
        let _ = save_position(kind, now);
        // There may now be more or less room below it.
        let content = *slot.content_height.lock().expect("widget height lock");
        let _ = fit(&win, kind, content);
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

/// The stored position when its title is still on a screen, else a corner of
/// the primary screen (the first area) that no other widget starts in.
fn position(kind: Kind, saved: Option<Point>, areas: &[Area]) -> Point {
    let fitted = |p: Point| {
        let a = areas.iter().find(|a| holds_title(a, p))?;
        Some(Point {
            x: p.x.min(a.x + a.width - kind.width()).max(a.x),
            y: p.y,
        })
    };
    saved.and_then(fitted).unwrap_or_else(|| {
        let Some(a) = areas.first() else {
            return Point {
                x: MARGIN,
                y: MARGIN * 2.0,
            };
        };
        let (left, right) = (a.x + MARGIN, a.x + a.width - kind.width() - MARGIN);
        let (top, bottom) = (
            a.y + MARGIN,
            (a.y + a.height - START_HEIGHT - MARGIN).max(a.y + MARGIN),
        );
        let center = a.x + (a.width - kind.width()) / 2.0;
        // Between the two rows; where three do not fit, at least with every
        // title in sight.
        let middle = ((top + bottom) / 2.0)
            .max(top + START_HEIGHT)
            .min(bottom - 2.0 * MARGIN);
        let (x, y) = match kind {
            Kind::Overview => (right, top),
            Kind::Study => (left, top),
            Kind::Limits => (left, bottom),
            Kind::Todo => (center, bottom),
            Kind::Automations => (center, middle),
            Kind::Agents => (right, bottom),
        };
        Point { x, y }
    })
}

fn load_position(kind: Kind) -> Option<Point> {
    serde_json::from_str(&fs::read_to_string(kind.position_path()).ok()?).ok()
}

fn save_position(kind: Kind, at: Point) -> std::io::Result<()> {
    let path = kind.position_path();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string(&at)?)?;
    fs::rename(tmp, path)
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
        let p = position(Kind::Overview, None, &[LAPTOP, LEFT_DISPLAY]);
        assert_eq!(p, Point { x: 508.0, y: 62.0 });
    }

    #[test]
    fn a_stored_position_survives_only_while_its_screen_is_there() {
        let saved = Point {
            x: -1000.0,
            y: 300.0,
        };
        assert_eq!(
            position(Kind::Overview, Some(saved), &[LAPTOP, LEFT_DISPLAY]),
            saved
        );
        assert_eq!(
            position(Kind::Overview, Some(saved), &[LAPTOP]),
            position(Kind::Overview, None, &[LAPTOP])
        );
        let below = Point { x: 100.0, y: 890.0 };
        assert_eq!(
            position(Kind::Overview, Some(below), &[LAPTOP]),
            position(Kind::Overview, None, &[LAPTOP])
        );
    }

    #[test]
    fn a_position_near_the_edge_is_moved_in_to_fit() {
        let edge = Point {
            x: 1400.0,
            y: 300.0,
        };
        let p = position(Kind::Overview, Some(edge), &[LAPTOP]);
        assert_eq!(p, Point { x: 532.0, y: 300.0 });
    }

    #[test]
    fn grows_with_its_content_until_the_bottom_of_the_screen() {
        let at = Point { x: 28.0, y: 238.0 };
        assert_eq!(visible_height(500.0, at, &[LAPTOP]), 500.0);
        assert_eq!(visible_height(2000.0, at, &[LAPTOP]), 648.0);
        let low = Point { x: 28.0, y: 850.0 };
        assert_eq!(visible_height(2000.0, low, &[LAPTOP]), MIN_ROOM);
        assert_eq!(visible_height(2000.0, at, &[]), 2000.0);
        assert_eq!(visible_height(10.0, at, &[LAPTOP]), MIN_HEIGHT);
    }

    #[test]
    fn widgets_start_apart_and_keep_their_own_files() {
        let limits = position(Kind::Limits, None, &[LEFT_DISPLAY]);
        assert_eq!(
            limits,
            Point {
                x: -1896.0,
                y: 696.0
            }
        );
        let wide = Area {
            width: 2560.0,
            height: 1410.0,
            ..LAPTOP
        };
        for (screen, room) in [(wide, START_HEIGHT), (LEFT_DISPLAY, 312.0)] {
            let all = Kind::ALL.map(|k| (k, position(k, None, &[screen])));
            for (i, (a, at)) in all.iter().enumerate() {
                assert_eq!(Kind::from_label(a.label()), Some(*a));
                for (b, bt) in &all[i + 1..] {
                    // Three rows of the usual height do not fit in 1080 points:
                    // there the middle one has a little less room below it.
                    let room = match (a, b) {
                        (Kind::Todo, Kind::Automations) => room,
                        _ => START_HEIGHT,
                    };
                    let beside = at.x + a.width() <= bt.x || bt.x + b.width() <= at.x;
                    assert!(beside || (at.y - bt.y).abs() >= room, "{a:?} {b:?}");
                    assert_ne!(a.position_path(), b.position_path());
                }
            }
        }
        assert_eq!(Kind::from_label("main"), None);
    }

    #[test]
    fn on_a_small_screen_every_title_stays_in_sight() {
        let small = Area {
            height: 680.0,
            ..LAPTOP
        };
        let all = Kind::ALL.map(|k| position(k, None, &[small]));
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let apart = (a.x - b.x).abs().max((a.y - b.y).abs());
                assert!(apart >= 2.0 * MARGIN, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_setting_belongs_to_one_widget() {
        let mut config = AppConfig::default();
        Kind::Limits.toggle(&mut config);
        assert!(Kind::Limits.enabled(&config));
        assert!(!Kind::Overview.enabled(&config));
    }

    #[test]
    fn no_screen_information_still_gives_a_visible_position() {
        assert_eq!(
            position(Kind::Overview, None, &[]),
            Point { x: 24.0, y: 48.0 }
        );
    }
}
