use crate::config::{save_settings_to_path, AppSettings, HotkeyMode};
use crate::llm::magpie::{self, MagpieHealth, TranslateErrorEvent};
use crate::prompt::{PromptRequest, MAX_INPUT_CHARS};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyStatus {
    pub active_mode: HotkeyMode,
    pub active_label: String,
    pub warning: Option<String>,
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub settings_path: PathBuf,
    pub http_client: reqwest::Client,
    pub pinned: AtomicBool,
    pub blur_suspended: AtomicBool,
    pub show_generation: AtomicU64,
    pub last_shown_at: Mutex<Option<Instant>>,
    pub latest_request_id: AtomicU64,
    pub active_task: Mutex<Option<(u64, JoinHandle<()>)>>,
    pub hotkey_status: Mutex<HotkeyStatus>,
}

fn center_on_cursor_monitor(window: &WebviewWindow) {
    let Ok(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    let Some(monitor) = monitors.into_iter().find(|m| {
        let pos = m.position();
        let size = m.size();
        let min_x = pos.x as f64;
        let min_y = pos.y as f64;
        let max_x = min_x + size.width as f64;
        let max_y = min_y + size.height as f64;
        cursor.x >= min_x && cursor.x < max_x && cursor.y >= min_y && cursor.y < max_y
    }) else {
        return;
    };

    let Ok(win_size) = window.outer_size() else {
        return;
    };
    let work = monitor.work_area();
    let wa_x = work.position.x;
    let wa_y = work.position.y;
    let wa_w = work.size.width as i32;
    let wa_h = work.size.height as i32;
    let w = win_size.width as i32;
    let h = win_size.height as i32;

    let max_x = wa_x + (wa_w - w).max(0);
    let max_y = wa_y + (wa_h - h).max(0);
    let target_x = (wa_x + (wa_w - w) / 2).clamp(wa_x, max_x);
    let target_y = (wa_y + (wa_h - h) / 2).clamp(wa_y, max_y);
    let _ = window.set_position(PhysicalPosition::new(target_x, target_y));
}

pub fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    if visible {
        let _ = window.hide();
    } else {
        show_main_window(app);
    }
}

pub fn show_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Some(state) = app.try_state::<AppState>() {
        state.show_generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut ts) = state.last_shown_at.lock() {
            *ts = Some(Instant::now());
        }
    }
    let was_visible = window.is_visible().unwrap_or(false);
    if !was_visible {
        center_on_cursor_monitor(&window);
    }
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    let _ = app.emit("window:shown", ());
}

fn hotkey_fields_changed(a: &AppSettings, b: &AppSettings) -> bool {
    a.hotkey_mode != b.hotkey_mode
        || a.fallback_shortcut.trim() != b.fallback_shortcut.trim()
        || a.double_tap_window_ms != b.double_tap_window_ms
        || a.double_tap_max_press_ms != b.double_tap_max_press_ms
}

fn register_fallback_shortcut(app: &AppHandle, shortcut: &str, prefix_warn: Option<String>) -> HotkeyStatus {
    let trimmed = shortcut.trim().to_string();
    if trimmed.is_empty() {
        return HotkeyStatus {
            active_mode: HotkeyMode::Shortcut,
            active_label: "Tray only".to_string(),
            warning: Some(match prefix_warn {
                Some(w) => format!("{w}; no fallback shortcut configured (use tray icon)."),
                None => "Shortcut cannot be empty (use tray icon).".to_string(),
            }),
        };
    }
    match app.global_shortcut().register(trimmed.as_str()) {
        Ok(()) => HotkeyStatus {
            active_mode: HotkeyMode::Shortcut,
            active_label: trimmed,
            warning: prefix_warn,
        },
        Err(e) => HotkeyStatus {
            active_mode: HotkeyMode::Shortcut,
            active_label: "Tray only".to_string(),
            warning: Some(match prefix_warn {
                Some(w) => format!("{w}; fallback '{trimmed}' also failed: {e}"),
                None => format!("Failed to register '{trimmed}': {e}"),
            }),
        },
    }
}

pub fn apply_hotkey_settings(app: &AppHandle, settings: &AppSettings) -> HotkeyStatus {
    let _ = app.global_shortcut().unregister_all();

    match settings.hotkey_mode {
        HotkeyMode::DoubleLctrl | HotkeyMode::DoubleRctrl => {
            let is_left = settings.hotkey_mode == HotkeyMode::DoubleLctrl;
            let label = if is_left {
                "Double-tap Left Ctrl"
            } else {
                "Double-tap Right Ctrl"
            };
            #[cfg(target_os = "windows")]
            {
                if crate::platform::windows::is_hook_active() {
                    let target_vk = if is_left {
                        crate::platform::windows::VK_LEFT_CTRL
                    } else {
                        crate::platform::windows::VK_RIGHT_CTRL
                    };
                    crate::platform::windows::update_double_ctrl_hook(
                        true,
                        target_vk,
                        settings.double_tap_window_ms,
                        settings.double_tap_max_press_ms,
                    );
                    HotkeyStatus {
                        active_mode: settings.hotkey_mode.clone(),
                        active_label: label.to_string(),
                        warning: None,
                    }
                } else {
                    register_fallback_shortcut(
                        app,
                        &settings.fallback_shortcut,
                        Some(format!("{label} hook unavailable; switched to fallback shortcut")),
                    )
                }
            }
            #[cfg(target_os = "macos")]
            {
                if crate::platform::macos::is_hook_active() {
                    let target_vk = if is_left {
                        crate::platform::macos::VK_LEFT_CTRL
                    } else {
                        crate::platform::macos::VK_RIGHT_CTRL
                    };
                    crate::platform::macos::update_double_ctrl_hook(
                        true,
                        target_vk,
                        settings.double_tap_window_ms,
                        settings.double_tap_max_press_ms,
                    );
                    HotkeyStatus {
                        active_mode: settings.hotkey_mode.clone(),
                        active_label: label.to_string(),
                        warning: if !is_left {
                            Some("Built-in MacBook keyboards only have Left Control; Right Control requires an external keyboard.".to_string())
                        } else {
                            None
                        },
                    }
                } else {
                    register_fallback_shortcut(
                        app,
                        &settings.fallback_shortcut,
                        Some("Input Monitoring permission required for double-tap Ctrl; using fallback shortcut".to_string()),
                    )
                }
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                register_fallback_shortcut(
                    app,
                    &settings.fallback_shortcut,
                    Some(format!("{label} hook not yet enabled on this OS; using fallback shortcut")),
                )
            }
        }
        HotkeyMode::Shortcut => {
            #[cfg(target_os = "windows")]
            crate::platform::windows::update_double_ctrl_hook(
                false,
                crate::platform::windows::VK_LEFT_CTRL,
                settings.double_tap_window_ms,
                settings.double_tap_max_press_ms,
            );
            #[cfg(target_os = "macos")]
            crate::platform::macos::update_double_ctrl_hook(
                false,
                crate::platform::macos::VK_LEFT_CTRL,
                settings.double_tap_window_ms,
                settings.double_tap_max_press_ms,
            );

            register_fallback_shortcut(app, &settings.fallback_shortcut, None)
        }
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<HotkeyStatus, String> {
    let prev_settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())?;

    let hotkey_changed = hotkey_fields_changed(&prev_settings, &settings);
    let status = if hotkey_changed {
        let candidate_status = apply_hotkey_settings(&app, &settings);
        if settings.hotkey_mode == HotkeyMode::Shortcut && candidate_status.warning.is_some() {
            // Roll back to the previous working hotkey and do not persist broken shortcut
            let restored = apply_hotkey_settings(&app, &prev_settings);
            if let Ok(mut hs) = state.hotkey_status.lock() {
                *hs = restored;
            }
            return Err(candidate_status
                .warning
                .unwrap_or_else(|| "Failed to register shortcut.".to_string()));
        }
        candidate_status
    } else {
        state
            .hotkey_status
            .lock()
            .map(|s| s.clone())
            .map_err(|_| "hotkey_status lock poisoned".to_string())?
    };

    if let Err(e) = save_settings_to_path(&state.settings_path, &settings) {
        if hotkey_changed {
            let restored = apply_hotkey_settings(&app, &prev_settings);
            if let Ok(mut hs) = state.hotkey_status.lock() {
                *hs = restored;
            }
        }
        return Err(e);
    }

    {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())?;
        *guard = settings;
    }
    if let Ok(mut hs) = state.hotkey_status.lock() {
        *hs = status.clone();
    }
    Ok(status)
}

#[tauri::command]
pub fn get_hotkey_status(state: State<'_, AppState>) -> Result<HotkeyStatus, String> {
    state
        .hotkey_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "hotkey_status lock poisoned".to_string())
}

#[tauri::command]
pub async fn check_magpie_health(state: State<'_, AppState>) -> Result<MagpieHealth, String> {
    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())?;
    Ok(magpie::check_health(&state.http_client, &settings).await)
}

#[tauri::command]
pub async fn list_magpie_models(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())?;
    magpie::list_models(&state.http_client, &settings).await
}

#[tauri::command]
pub async fn start_translation(
    app: AppHandle,
    state: State<'_, AppState>,
    request: PromptRequest,
    request_id: u64,
) -> Result<u64, String> {
    let trimmed = request.text.trim();
    if trimmed.is_empty() {
        return Err("Input text is empty.".to_string());
    }
    if trimmed.chars().count() > MAX_INPUT_CHARS {
        return Err(format!("Input exceeds {MAX_INPUT_CHARS} character limit."));
    }

    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())?;

    let req_id = request_id;

    // Abort any previous in-flight translation stream
    {
        let mut guard = state.active_task.lock().map_err(|_| "active_task lock poisoned".to_string())?;
        if req_id <= state.latest_request_id.load(Ordering::Relaxed) {
            return Err("Translation was superseded or cancelled.".into());
        }
        state.latest_request_id.store(req_id, Ordering::Relaxed);
        if let Some((prev_id, prev_handle)) = guard.take() {
            prev_handle.abort();
            let _ = app.emit(
                "translate:error",
                TranslateErrorEvent {
                    request_id: prev_id,
                    message: "Superseded by newer request.".to_string(),
                    cancelled: true,
                },
            );
        }
        let app_clone = app.clone();
        let client_clone = state.http_client.clone();
        let handle = tauri::async_runtime::spawn(async move {
            magpie::stream_translation(app_clone.clone(), client_clone, req_id, settings, request).await;
            // Only clear the active_task slot if it still belongs to this request_id
            if let Some(st) = app_clone.try_state::<AppState>() {
                if let Ok(mut task_guard) = st.active_task.lock() {
                    if task_guard.as_ref().is_some_and(|(id, _)| *id == req_id) {
                        *task_guard = None;
                    }
                }
            }
        });
        *guard = Some((req_id, handle));
    }

    Ok(req_id)
}

#[tauri::command]
pub fn cancel_translation(app: AppHandle, state: State<'_, AppState>, request_id: u64) -> Result<bool, String> {
    {
        let mut guard = state.active_task.lock().map_err(|_| "active_task lock poisoned".to_string())?;
        state.latest_request_id.fetch_max(request_id, Ordering::Relaxed);
        if guard.as_ref().is_some_and(|(id, _)| *id <= request_id) {
            let (prev_id, handle) = guard.take().expect("active task checked under lock");
            if handle.inner().is_finished() {
                return Ok(false);
            }
            handle.abort();
            let _ = app.emit(
                "translate:error",
                TranslateErrorEvent {
                    request_id: prev_id,
                    message: "Cancelled.".to_string(),
                    cancelled: true,
                },
            );
            return Ok(true);
        }
    }
    Ok(false)
}

#[tauri::command]
pub fn set_pinned(app: AppHandle, state: State<'_, AppState>, pinned: bool) -> Result<bool, String> {
    state.pinned.store(pinned, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(true);
    }
    Ok(pinned)
}

#[tauri::command]
pub fn set_blur_suspended(state: State<'_, AppState>, suspended: bool) {
    state.blur_suspended.store(suspended, Ordering::Relaxed);
}

#[tauri::command]
pub fn hide_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}
