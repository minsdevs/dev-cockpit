//! Dev Cockpit — always-visible macOS dev environment dashboard.
//! App wiring: tray, panel window behavior, plugins,
//! background monitor.

pub mod agents;
pub mod ai_limits;
pub mod automations;
pub mod backup;
pub mod checks;
pub mod commands;
pub mod config;
pub mod control;
pub mod launch;
pub mod logs;
pub mod mask;
pub mod models;
pub mod monitor;
pub mod notify;
pub mod panel_place;
pub mod preflight;
pub mod preset;
pub mod recent_files;
pub mod scan;
pub mod session;
pub mod state;
pub mod study;
pub mod timeline;
pub mod todo;
pub mod tools;
pub mod tray_toggle;
pub mod update_recovery;
pub mod updater;
pub mod util;
pub mod widget;

use std::time::Instant;

use tauri::menu::{CheckMenuItem, MenuBuilder, MenuItem, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use panel_place::Screen;
use state::AppState;
use tray_toggle::TrayToggle;

const PANEL_WIDTH: f64 = 460.0;

fn panel(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

/// Show the panel under one of `points` (physical, best first).
fn show_panel(app: &AppHandle, points: &[(f64, f64)]) {
    let Some(win) = panel(app) else { return };
    if let Some((x, y)) = panel_place::origin(PANEL_WIDTH, points, &screens(app)) {
        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
    }
    let _ = win.show();
    let _ = win.set_focus();
    // Fresh data the moment the panel opens.
    let st = app.state::<AppState>();
    st.git_trigger
        .store(true, std::sync::atomic::Ordering::Relaxed);
    st.request_scan();
}

/// Show the panel under the menu-bar icon, wherever the request came from.
pub(crate) fn show_panel_at_tray(app: &AppHandle) {
    let icon = app
        .tray_by_id("main-tray")
        .and_then(|tray| tray.rect().ok().flatten())
        .and_then(icon_center);
    show_panel(app, icon.as_slice());
}

fn icon_center(rect: tauri::Rect) -> Option<(f64, f64)> {
    match (rect.position, rect.size) {
        (tauri::Position::Physical(p), tauri::Size::Physical(s)) => Some((
            p.x as f64 + s.width as f64 / 2.0,
            p.y as f64 + s.height as f64 / 2.0,
        )),
        _ => None,
    }
}

/// Every screen, the primary one first.
fn screens(app: &AppHandle) -> Vec<Screen> {
    let primary = app.primary_monitor().ok().flatten();
    let all = app.available_monitors().unwrap_or_default();
    primary
        .into_iter()
        .chain(all)
        .map(|m| {
            let scale = m.scale_factor();
            let whole = m.position().to_logical::<f64>(scale);
            let work = m.work_area().position.to_logical::<f64>(scale);
            Screen {
                x: work.x,
                y: work.y,
                width: m.work_area().size.to_logical::<f64>(scale).width,
                scale,
                top: whole.y,
                bottom: whole.y + m.size().to_logical::<f64>(scale).height,
            }
        })
        .collect()
}

fn tray_clicked(app: &AppHandle, points: &[(f64, f64)], state: MouseButtonState) {
    let Some(win) = panel(app) else { return };
    let visible = win.is_visible().unwrap_or(false);
    let toggle = app.state::<TrayToggle>();
    match state {
        MouseButtonState::Down => toggle.pressed(visible, Instant::now()),
        MouseButtonState::Up if toggle.released(visible) => show_panel(app, points),
        MouseButtonState::Up => {
            let _ = win.hide();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (app_config, startup_notice) = config::load();
    let widget_config = app_config.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_panel_at_tray(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(AppState::new(app_config, startup_notice))
        .manage(widget::WidgetState::default())
        .manage(TrayToggle::default())
        .manage(recent_files::RecentFiles::default())
        .manage(update_recovery::RecoveryStatus(std::sync::Mutex::new(
            "recovering".into(),
        )))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::force_scan,
            commands::rescan_projects,
            commands::get_config,
            commands::set_config,
            commands::stop_service,
            commands::start_service,
            commands::restart_service,
            commands::docker_action,
            commands::compose_action,
            commands::open_path,
            commands::open_url,
            commands::open_log_session,
            commands::get_log_lines,
            commands::close_log_session,
            commands::get_autostart,
            commands::set_autostart,
            commands::set_paused,
            commands::is_paused,
            commands::hide_panel,
            commands::open_panel,
            commands::resize_widget,
            commands::get_ai_limits,
            commands::get_study_plan,
            commands::set_study_done,
            commands::open_study_link,
            commands::get_agent_sessions,
            commands::open_agent_session,
            commands::get_todos,
            commands::set_todo_done,
            commands::open_todo_link,
            commands::get_automations,
            commands::open_automation_log,
            commands::get_recent_files,
            commands::open_recent_file,
            commands::reveal_recent_file,
            commands::quit_app,
            commands::run_preset,
            commands::stop_preset,
            commands::get_preset_progress,
            commands::save_preset,
            commands::delete_preset,
            commands::preflight_preset,
            commands::get_recovery_records,
            commands::list_launch_targets,
            commands::save_launch_target,
            commands::open_launch_target,
            commands::open_launch_when_ready,
            commands::get_project_timeline,
            commands::create_diagnostic_bundle,
            commands::export_settings_backup,
            commands::preview_settings_import,
            commands::apply_settings_import,
            commands::check_for_update,
            commands::get_install_recovery,
            commands::open_code_intelligence,
        ])
        .setup(move |app| {
            let recovery_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let result = tauri::async_runtime::spawn_blocking(update_recovery::recover_current)
                    .await
                    .unwrap_or_else(|_| Err("state_invalid".into()));
                let status = result.unwrap_or_else(|code| code);
                if let Ok(mut value) = recovery_app
                    .state::<update_recovery::RecoveryStatus>()
                    .0
                    .lock()
                {
                    *value = status;
                }
            });
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            build_tray(app.handle(), &widget_config)?;
            widget::sync(app.handle(), &widget_config);

            let state = app.state::<AppState>();
            state.logs.spawn_flusher(app.handle().clone());
            {
                let mut managed = state.managed.lock().expect("managed lock");
                for child in managed.values_mut().filter(|child| child.recovered) {
                    child.log_session = state.logs.open_recovered(
                        app.handle(),
                        &child.id,
                        &format!("{} — recovered", child.name),
                        child.project_path.clone(),
                        Some(child.name.clone()),
                    );
                }
            }
            session::spawn_recovery_watchers(app.handle().clone());
            monitor::spawn(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let _ = window.hide();
                api.prevent_close();
            }
            tauri::WindowEvent::Moved(_) => {
                if let Some(kind) = widget::Kind::from_label(window.label()) {
                    widget::moved(window.app_handle(), kind);
                }
            }
            tauri::WindowEvent::Focused(false) => {
                let pinned = {
                    let st = window.app_handle().state::<AppState>();
                    let cfg = st.config_clone();
                    cfg.pinned
                };
                if !pinned && window.label() == "main" && window.is_visible().unwrap_or(false) {
                    let _ = window.hide();
                    window
                        .app_handle()
                        .state::<TrayToggle>()
                        .hidden_by_focus_loss(Instant::now());
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                let state = app.state::<AppState>();
                control::shutdown_managed(&state);
            }
        });
}

fn build_tray(app: &AppHandle, config: &models::AppConfig) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Dev Cockpit", true, None::<&str>)?;
    let scan = MenuItem::with_id(app, "scan", "Rescan Now", true, None::<&str>)?;
    let pause =
        CheckMenuItem::with_id(app, "pause", "Pause Monitoring", true, false, None::<&str>)?;
    let widget_item = |kind: widget::Kind| {
        let item = CheckMenuItem::with_id(
            app,
            kind.label(),
            kind.menu_text(),
            true,
            kind.enabled(config),
            None::<&str>,
        )?;
        app.state::<widget::WidgetState>()
            .set_menu_item(kind, item.clone());
        tauri::Result::Ok(item)
    };
    let mut widgets = SubmenuBuilder::new(app, "Desktop Widgets");
    for kind in widget::Kind::ALL {
        widgets = widgets.item(&widget_item(kind)?);
    }
    let widgets = widgets.build()?;
    let autostart = {
        use tauri_plugin_autostart::ManagerExt;
        let enabled = app.autolaunch().is_enabled().unwrap_or(false);
        CheckMenuItem::with_id(
            app,
            "autostart",
            "Launch at Login",
            true,
            enabled,
            None::<&str>,
        )?
    };
    let quit = MenuItem::with_id(app, "quit", "Quit Dev Cockpit", true, Some("cmd+q"))?;
    let menu = MenuBuilder::new(app)
        .item(&open)
        .item(&scan)
        .separator()
        .item(&widgets)
        .item(&pause)
        .item(&autostart)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&quit)
        .build()?;

    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .icon_as_template(true)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state,
                position,
                rect,
                ..
            } = event
            {
                if button == MouseButton::Left {
                    let pointer = (position.x, position.y);
                    let points: Vec<_> =
                        std::iter::once(pointer).chain(icon_center(rect)).collect();
                    tray_clicked(tray.app_handle(), &points, button_state);
                }
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_panel_at_tray(app),
            "scan" => {
                let st = app.state::<AppState>();
                st.request_discovery();
            }
            "pause" => {
                let st = app.state::<AppState>();
                let now = !st.is_paused();
                st.paused.store(now, std::sync::atomic::Ordering::Relaxed);
                if !now {
                    st.request_scan();
                }
                let _ = app.emit("paused", now);
            }
            "autostart" => {
                use tauri_plugin_autostart::ManagerExt;
                let l = app.autolaunch();
                let enabled = l.is_enabled().unwrap_or(false);
                let _ = if enabled { l.disable() } else { l.enable() };
            }
            "quit" => {
                let st = app.state::<AppState>();
                control::shutdown_managed(&st);
                app.exit(0);
            }
            id => {
                if let Some(kind) = widget::Kind::from_label(id) {
                    if let Err(e) = commands::toggle_widget(app, kind) {
                        let _ = app.emit("toast", e);
                    }
                }
            }
        })
        .build(app)?;
    Ok(())
}
