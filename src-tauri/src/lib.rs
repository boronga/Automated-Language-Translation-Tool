mod commands;
mod config;
mod llm;
mod platform;
mod prompt;

use commands::{
    apply_hotkey_settings, cancel_translation, check_magpie_health, get_hotkey_status,
    get_settings, hide_window, list_magpie_models, save_settings, set_pinned, show_main_window,
    start_translation, toggle_main_window, AppState, HotkeyStatus,
};
use config::{load_settings_from_path, HotkeyMode};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_main_window(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("automated-language-translation-tool"));
            let settings_path = config_dir.join("settings.json");
            let settings = load_settings_from_path(&settings_path);

            let initial_status = HotkeyStatus {
                active_mode: settings.hotkey_mode.clone(),
                active_label: "Initializing...".to_string(),
                warning: None,
            };

            app.manage(AppState {
                settings: Mutex::new(settings.clone()),
                settings_path,
                pinned: AtomicBool::new(false),
                last_shown_at: Mutex::new(Some(Instant::now())),
                latest_request_id: AtomicU64::new(0),
                active_task: Mutex::new(None),
                hotkey_status: Mutex::new(initial_status),
            });

            // System tray
            let open_item = MenuItem::with_id(app, "open", "Open Translator", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Automated Language Translation Tool")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            // Start Windows low-level Right Ctrl double-tap hook
            let mut hook_warning: Option<String> = None;
            #[cfg(target_os = "windows")]
            {
                let app_handle = app.handle().clone();
                let hook_enabled = settings.hotkey_mode == HotkeyMode::DoubleRctrl;
                if let Err(e) = platform::windows::start_double_rctrl_hook(
                    settings.double_tap_window_ms,
                    settings.double_tap_max_press_ms,
                    hook_enabled,
                    move || {
                        toggle_main_window(&app_handle);
                    },
                ) {
                    hook_warning = Some(e);
                }
            }

            let mut status = apply_hotkey_settings(app.handle(), &settings);
            if let Some(warn) = hook_warning {
                status.warning = Some(warn);
            }
            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut hs) = state.hotkey_status.lock() {
                    *hs = status;
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                WindowEvent::Focused(false) => {
                    if let Some(state) = window.app_handle().try_state::<AppState>() {
                        if state.pinned.load(Ordering::Relaxed) {
                            return;
                        }
                        let (blur_to_hide, grace_ms) = state
                            .settings
                            .lock()
                            .map(|s| (s.blur_to_hide, s.blur_grace_ms))
                            .unwrap_or((true, 180));
                        if !blur_to_hide {
                            return;
                        }
                        let within_grace = state
                            .last_shown_at
                            .lock()
                            .ok()
                            .and_then(|ts| *ts)
                            .map(|shown| shown.elapsed() < Duration::from_millis(grace_ms))
                            .unwrap_or(false);
                        if !within_grace {
                            let _ = window.hide();
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_hotkey_status,
            check_magpie_health,
            list_magpie_models,
            start_translation,
            cancel_translation,
            set_pinned,
            hide_window
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
