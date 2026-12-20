use crate::platform::double_tap::DoubleTapDetector;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

type TriggerCallback = Box<dyn Fn() + Send + Sync + 'static>;

struct HookShared {
    detector: Mutex<DoubleTapDetector>,
    enabled: AtomicBool,
    callback: TriggerCallback,
}

static HOOK_SHARED: OnceLock<HookShared> = OnceLock::new();

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        if let Some(shared) = HOOK_SHARED.get() {
            if shared.enabled.load(Ordering::Relaxed) {
                let msg = wparam.0 as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if is_down || is_up {
                    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                    let is_rctrl = kb.vkCode == VK_RCONTROL.0 as u32;
                    let triggered = if let Ok(mut det) = shared.detector.lock() {
                        det.on_key_event(is_rctrl, is_down, Instant::now())
                    } else {
                        false
                    };
                    if triggered {
                        (shared.callback)();
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

pub fn start_double_rctrl_hook<F>(
    window_ms: u64,
    max_press_ms: u64,
    enabled: bool,
    on_trigger: F,
) -> Result<(), String>
where
    F: Fn() + Send + Sync + 'static,
{
    let _ = HOOK_SHARED.set(HookShared {
        detector: Mutex::new(DoubleTapDetector::new(window_ms, max_press_ms)),
        enabled: AtomicBool::new(enabled),
        callback: Box::new(on_trigger),
    });

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("rctrl-double-tap-hook".to_string())
        .spawn(move || unsafe {
            let hmod = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hmod, 0);
            match hook {
                Ok(hhook) => {
                    let _ = tx.send(Ok(()));
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(hhook);
                }
                Err(e) => {
                    let _ = tx.send(Err(format!("SetWindowsHookExW failed: {e}")));
                }
            }
        })
        .map_err(|e| format!("failed to spawn keyboard hook thread: {e}"))?;

    rx.recv()
        .map_err(|_| "keyboard hook thread exited unexpectedly".to_string())?
}

pub fn update_double_rctrl_hook(enabled: bool, window_ms: u64, max_press_ms: u64) {
    if let Some(shared) = HOOK_SHARED.get() {
        shared.enabled.store(enabled, Ordering::Relaxed);
        if let Ok(mut det) = shared.detector.lock() {
            det.update_timings(window_ms, max_press_ms);
        }
    }
}
