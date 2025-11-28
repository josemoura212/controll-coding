use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sysinfo::{System, ProcessesToUpdate};
use tauri::{AppHandle, Manager, Emitter, WindowEvent};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent, MouseButton};
use tauri_plugin_autostart::ManagerExt;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
struct SavedState {
    block_start_time: Option<DateTime<Utc>>,
    tracking_start_time: Option<DateTime<Utc>>,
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
}

const VSCODE_PROCESS_NAME: &str = "Code.exe"; // Windows
// const TRACKING_DURATION_SEC: u64 = 3600; // 1 hour
const TRACKING_DURATION_SEC: u64 = 30; // 1 minute
// const BLOCK_DURATION_SEC: u64 = 1800; // 30 minutes
const BLOCK_DURATION_SEC: u64 = 60; // 30 minutes

fn get_state_path(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().expect("failed to get app data dir").join("state.json")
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
fn get_status(state: tauri::State<Arc<AppState>>) -> StatusResponse {
    let mut saved = state.state.lock().unwrap();
    let now = Utc::now();
    
    // Check if blocked
    if let Some(block_start) = saved.block_start_time {
        let elapsed = now.signed_duration_since(block_start).num_seconds();
        if elapsed < BLOCK_DURATION_SEC as i64 {
            return StatusResponse {
                tracking: false,
                time_tracked_sec: TRACKING_DURATION_SEC,
                blocked: true,
                block_remaining_sec: (BLOCK_DURATION_SEC as i64 - elapsed) as u64,
            };
        } else {
            // Block finished
            saved.block_start_time = None;
            saved.tracking_start_time = None;
            save_state(&state.app_handle, &saved);
        }
    }

    // Check tracking
    if let Some(start) = saved.tracking_start_time {
        let elapsed = now.signed_duration_since(start).num_seconds();
        if elapsed >= TRACKING_DURATION_SEC as i64 {
            // Trigger block
            saved.block_start_time = Some(now);
            save_state(&state.app_handle, &saved);
            return StatusResponse {
                tracking: false,
                time_tracked_sec: TRACKING_DURATION_SEC,
                blocked: true,
                block_remaining_sec: BLOCK_DURATION_SEC,
            };
        }
        return StatusResponse {
            tracking: true,
            time_tracked_sec: elapsed as u64,
            blocked: false,
            block_remaining_sec: 0,
        };
    }

    StatusResponse {
        tracking: false,
        time_tracked_sec: 0,
        blocked: false,
        block_remaining_sec: 0,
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

            // Enable autostart
            let _ = app.autolaunch().enable();

            // System Tray Setup
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let show_i = MenuItem::with_id(app, "show", "Show/Hide", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let _tray = TrayIconBuilder::with_id("tray")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    match event.id.as_ref() {
                        "quit" => {
                            app.exit(0);
                        }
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
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event {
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

            // Background task
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    
                    let mut sys_lock = state.system.lock().unwrap();
                    sys_lock.refresh_processes(ProcessesToUpdate::All, true);
                    
                    let processes = sys_lock.processes();
                    let is_vscode_running = processes.values().any(|p| p.name() == VSCODE_PROCESS_NAME);
                    let is_taskmgr_running = processes.values().any(|p| p.name().to_string_lossy().to_ascii_lowercase().contains("taskmgr"));
                    drop(sys_lock); // Unlock system

                    // Handle Task Manager detection
                    if let Some(window) = state.app_handle.get_webview_window("main") {
                        if is_taskmgr_running {
                            let _ = window.set_focus();
                            let _ = window.set_always_on_top(true);
                        } else {
                            // Optional: Revert always on top if not blocked? 
                            // For now, let's only revert if we are not in a blocked state (which we haven't fully implemented "always on top" for yet, but let's be safe)
                            // Actually, the user only asked to be highlighted when task manager is open. 
                            // I will revert it to false when task manager is closed to restore normal behavior.
                            let _ = window.set_always_on_top(false);
                        }
                    }

                    let mut saved_lock = state.state.lock().unwrap();
                    let now = Utc::now();

                    if let Some(block_start) = saved_lock.block_start_time {
                         let elapsed = now.signed_duration_since(block_start).num_seconds();
                         if elapsed >= BLOCK_DURATION_SEC as i64 {
                             saved_lock.block_start_time = None;
                             saved_lock.tracking_start_time = None;
                             save_state(&state.app_handle, &saved_lock);
                             // Emit event to frontend to unblock?
                             let _ = state.app_handle.emit("status-update", ());
                         }
                    } else {
                        if is_vscode_running {
                            if saved_lock.tracking_start_time.is_none() {
                                saved_lock.tracking_start_time = Some(now);
                                save_state(&state.app_handle, &saved_lock);
                            } else {
                                // Check if 1 hour passed
                                let start = saved_lock.tracking_start_time.unwrap();
                                let elapsed = now.signed_duration_since(start).num_seconds();
                                if elapsed >= TRACKING_DURATION_SEC as i64 {
                                    saved_lock.block_start_time = Some(now);
                                    save_state(&state.app_handle, &saved_lock);
                                    // Emit event
                                    let _ = state.app_handle.emit("status-update", ());
                                }
                            }
                        } else {
                            // VS Code not running. Reset timer?
                            if saved_lock.tracking_start_time.is_some() {
                                saved_lock.tracking_start_time = None;
                                save_state(&state.app_handle, &saved_lock);
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_status])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
