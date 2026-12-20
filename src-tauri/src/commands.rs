use crate::config::{save_settings_to_path, AppSettings, HotkeyMode};
use crate::llm::magpie::{self, MagpieHealth, TranslateErrorEvent};
use crate::prompt::{PromptRequest, MAX_INPUT_CHARS};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};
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
    pub pinned: AtomicBool,
    pub last_shown_at: Mutex<Option<Instant>>,
    pub latest_request_id: AtomicU64,
    pub active_task: Mutex<Option<(u64, JoinHandle<()>)>>,
    pub hotkey_status: Mutex<HotkeyStatus>,
}

pub fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    if visible {
        let _ = window.hide();
    } else {
        if let Some(state) = app.try_state::<AppState>() {
            if let Ok(mut ts) = state.last_shown_at.lock() {
                *ts = Some(Instant::now());
            }
        }
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = app.emit("window:shown", ());
    }
}

pub fn show_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut ts) = state.last_shown_at.lock() {
            *ts = Some(Instant::now());
        }
    }
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    let _ = app.emit("window:shown", ());
}

pub fn apply_hotkey_settings(app: &AppHandle, settings: &AppSettings) -> HotkeyStatus {
    let _ = app.global_shortcut().unregister_all();

    match settings.hotkey_mode {
        HotkeyMode::DoubleRctrl => {
            #[cfg(target_os = "windows")]
            {
                crate::platform::windows::update_double_rctrl_hook(
                    true,
                    settings.double_tap_window_ms,
                    settings.double_tap_max_press_ms,
                );
                HotkeyStatus {
                    active_mode: HotkeyMode::DoubleRctrl,
                    active_label: "Double-tap Right Ctrl".to_string(),
                    warning: None,
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                HotkeyStatus {
                    active_mode: HotkeyMode::DoubleRctrl,
                    active_label: "Double-tap Right Ctrl (Windows only)".to_string(),
                    warning: Some("Right Ctrl double-tap hook is only implemented on Windows.".to_string()),
                }
            }
        }
        HotkeyMode::Shortcut => {
            #[cfg(target_os = "windows")]
            crate::platform::windows::update_double_rctrl_hook(
                false,
                settings.double_tap_window_ms,
                settings.double_tap_max_press_ms,
            );

            let shortcut = settings.fallback_shortcut.trim().to_string();
            match app.global_shortcut().register(shortcut.as_str()) {
                Ok(()) => HotkeyStatus {
                    active_mode: HotkeyMode::Shortcut,
                    active_label: shortcut,
                    warning: None,
                },
                Err(e) => HotkeyStatus {
                    active_mode: HotkeyMode::Shortcut,
                    active_label: shortcut.clone(),
                    warning: Some(format!("Failed to register '{shortcut}': {e}")),
                },
            }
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
    save_settings_to_path(&state.settings_path, &settings)?;
    {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())?;
        *guard = settings.clone();
    }
    let status = apply_hotkey_settings(&app, &settings);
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
    Ok(magpie::check_health(&settings).await)
}

#[tauri::command]
pub async fn list_magpie_models(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings lock poisoned".to_string())?;
    magpie::list_models(&settings).await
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
        let handle = tauri::async_runtime::spawn(async move {
            magpie::stream_translation(app_clone, req_id, settings, request).await;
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
pub fn hide_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}
