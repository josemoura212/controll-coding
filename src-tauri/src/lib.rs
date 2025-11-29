use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

#[derive(Serialize, Deserialize, Debug, Clone)]
struct SavedState {
    block_start_time: Option<DateTime<Utc>>,
    accumulated_time_sec: u64,
    last_seen_time: Option<DateTime<Utc>>,

    // Settings
    tracking_duration_sec: u64,
    block_duration_sec: u64,

    // Process Monitoring
    monitored_processes: Vec<String>,
    is_active: bool,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            block_start_time: None,
            accumulated_time_sec: 0,
            last_seen_time: None,
            tracking_duration_sec: 60 * 60, // Default 60 minutes
            block_duration_sec: 30 * 60,    // Default 30 minutes
            monitored_processes: Vec::new(),
            is_active: false,
        }
    }
}

struct AppState {
    system: Mutex<System>,
    state: Mutex<SavedState>,
    app_handle: AppHandle,
}

#[derive(Serialize, Clone)]
struct StatusResponse {
    tracking: bool,
    time_tracked_sec: u64,
    blocked: bool,
    block_remaining_sec: u64,
    tracking_duration_limit: u64,
    block_duration_limit: u64,
    is_active: bool,
    monitored_processes: Vec<String>,
}

fn get_state_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .expect("failed to get app data dir")
        .join("state.json")
}

fn load_state(app: &AppHandle) -> SavedState {
    let path = get_state_path(app);
    if path.exists() {
        if let Ok(content) = fs::read_to_string(path) {
            if let Ok(state) = serde_json::from_str(&content) {
                return state;
            }
        }
    }
    SavedState::default()
}

fn save_state(app: &AppHandle, state: &SavedState) {
    let path = get_state_path(app);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, serde_json::to_string(state).unwrap_or_default());
}

#[tauri::command]
fn get_system_processes(state: tauri::State<Arc<AppState>>) -> Vec<String> {
    let mut sys = state.system.lock().unwrap();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut names: Vec<String> = sys
        .processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_string())
        .collect();

    names.sort();
    names.dedup();
    names
}

#[tauri::command]
fn start_tracking(
    state: tauri::State<Arc<AppState>>,
    processes: Vec<String>,
) -> Result<(), String> {
    let mut saved = state.state.lock().unwrap();
    saved.monitored_processes = processes;
    saved.is_active = true;
    save_state(&state.app_handle, &saved);
    Ok(())
}

#[tauri::command]
fn stop_tracking(state: tauri::State<Arc<AppState>>) -> Result<(), String> {
    let mut saved = state.state.lock().unwrap();
    saved.is_active = false;
    save_state(&state.app_handle, &saved);
    Ok(())
}

#[tauri::command]
fn update_settings(
    state: tauri::State<Arc<AppState>>,
    tracking_duration_sec: u64,
    block_duration_sec: u64,
) -> Result<(), String> {
    let mut saved = state.state.lock().unwrap();
    saved.tracking_duration_sec = tracking_duration_sec;
    saved.block_duration_sec = block_duration_sec;
    save_state(&state.app_handle, &saved);
    Ok(())
}

#[tauri::command]
fn get_status(state: tauri::State<Arc<AppState>>) -> StatusResponse {
    let mut saved = state.state.lock().unwrap();
    let now = Utc::now();

    // Check if blocked
    if let Some(block_start) = saved.block_start_time {
        let elapsed = now.signed_duration_since(block_start).num_seconds();
        if elapsed < saved.block_duration_sec as i64 {
            return StatusResponse {
                tracking: false,
                time_tracked_sec: saved.tracking_duration_sec,
                blocked: true,
                block_remaining_sec: (saved.block_duration_sec as i64 - elapsed) as u64,
                tracking_duration_limit: saved.tracking_duration_sec,
                block_duration_limit: saved.block_duration_sec,
                is_active: saved.is_active,
                monitored_processes: saved.monitored_processes.clone(),
            };
        } else {
            // Block finished
            saved.block_start_time = None;
            saved.accumulated_time_sec = 0;
            saved.last_seen_time = None;
            save_state(&state.app_handle, &saved);
        }
    }

    StatusResponse {
        tracking: saved.last_seen_time.is_some(),
        time_tracked_sec: saved.accumulated_time_sec,
        blocked: false,
        block_remaining_sec: 0,
        tracking_duration_limit: saved.tracking_duration_sec,
        block_duration_limit: saved.block_duration_sec,
        is_active: saved.is_active,
        monitored_processes: saved.monitored_processes.clone(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            let _ = app.autolaunch().enable();

            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let show_i = MenuItem::with_id(app, "show", "Show/Hide", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let _tray = TrayIconBuilder::with_id("tray")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                })
                .icon(app.default_window_icon().unwrap().clone())
                .build(app)?;

            let handle = app.handle().clone();
            let saved = load_state(&handle);
            let state = Arc::new(AppState {
                system: Mutex::new(System::new_all()),
                state: Mutex::new(saved),
                app_handle: handle.clone(),
            });

            app.manage(state.clone());

            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;

                    let mut sys_lock = state.system.lock().unwrap();
                    sys_lock.refresh_processes(ProcessesToUpdate::All, true);

                    let processes = sys_lock.processes();
                    let is_taskmgr_running = processes.values().any(|p| {
                        p.name()
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains("taskmgr")
                    });

                    // Check monitored processes
                    let mut is_monitored_running = false;
                    {
                        // Scope for saved_lock to read monitored_processes
                        let saved_lock = state.state.lock().unwrap();
                        if saved_lock.is_active {
                            for proc_name in &saved_lock.monitored_processes {
                                if processes
                                    .values()
                                    .any(|p| p.name().to_string_lossy() == *proc_name)
                                {
                                    is_monitored_running = true;
                                    break;
                                }
                            }
                        }
                    }

                    drop(sys_lock);

                    // Handle Task Manager detection
                    if let Some(window) = state.app_handle.get_webview_window("main") {
                        if is_taskmgr_running {
                            let _ = window.set_focus();
                            let _ = window.set_always_on_top(true);
                        }
                    }

                    let mut saved_lock = state.state.lock().unwrap();
                    let now = Utc::now();

                    if !saved_lock.is_active {
                        // Not active, do nothing
                        continue;
                    }

                    // 1. Check if we are currently blocked
                    if let Some(block_start) = saved_lock.block_start_time {
                        let elapsed = now.signed_duration_since(block_start).num_seconds();
                        if elapsed >= saved_lock.block_duration_sec as i64 {
                            // Block finished
                            saved_lock.block_start_time = None;
                            saved_lock.accumulated_time_sec = 0;
                            saved_lock.last_seen_time = None;
                            save_state(&state.app_handle, &saved_lock);
                            let _ = state.app_handle.emit("status-update", ());

                            if !is_taskmgr_running {
                                if let Some(window) = state.app_handle.get_webview_window("main") {
                                    let _ = window.set_always_on_top(false);
                                }
                            }
                        }
                    } else {
                        // Not blocked. Check monitored processes usage.
                        if is_monitored_running {
                            if let Some(last_seen) = saved_lock.last_seen_time {
                                let since_last = now.signed_duration_since(last_seen).num_seconds();
                                if since_last > 0 && since_last < 60 {
                                    saved_lock.accumulated_time_sec += since_last as u64;
                                }
                            }

                            saved_lock.last_seen_time = Some(now);

                            if saved_lock.accumulated_time_sec >= saved_lock.tracking_duration_sec {
                                saved_lock.block_start_time = Some(now);
                                save_state(&state.app_handle, &saved_lock);
                                let _ = state.app_handle.emit("status-update", ());
                            } else {
                                save_state(&state.app_handle, &saved_lock);
                            }
                        } else {
                            // Monitored processes NOT running.
                            if let Some(last_seen) = saved_lock.last_seen_time {
                                let time_since_last_seen =
                                    now.signed_duration_since(last_seen).num_seconds();

                                if time_since_last_seen >= saved_lock.block_duration_sec as i64 {
                                    saved_lock.accumulated_time_sec = 0;
                                    saved_lock.last_seen_time = None;
                                    save_state(&state.app_handle, &saved_lock);
                                    let _ = state.app_handle.emit("status-update", ());
                                }
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            update_settings,
            get_system_processes,
            start_tracking,
            stop_tracking
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
