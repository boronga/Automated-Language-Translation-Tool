use crate::platform::double_tap::DoubleTapDetector;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_RCONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const VK_LEFT_CTRL: u32 = VK_LCONTROL.0 as u32;
pub const VK_RIGHT_CTRL: u32 = VK_RCONTROL.0 as u32;

type TriggerCallback = Box<dyn Fn() + Send + Sync + 'static>;

struct HookShared {
    detector: Mutex<DoubleTapDetector>,
    enabled: AtomicBool,
    target_vk: AtomicU32,
    callback: TriggerCallback,
}

static HOOK_SHARED: OnceLock<HookShared> = OnceLock::new();
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_hook_active() -> bool {
    HOOK_ACTIVE.load(Ordering::Relaxed)
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        if let Some(shared) = HOOK_SHARED.get() {
            if shared.enabled.load(Ordering::Relaxed) {
                let msg = wparam.0 as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if is_down || is_up {
                    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                    let target_vk = shared.target_vk.load(Ordering::Relaxed);
                    let is_target = kb.vkCode == target_vk;
                    let triggered = if let Ok(mut det) = shared.detector.lock() {
                        det.on_key_event(is_target, is_down, Instant::now())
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

pub fn start_double_ctrl_hook<F>(
    target_vk: u32,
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
        target_vk: AtomicU32::new(target_vk),
        callback: Box::new(on_trigger),
    });

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("ctrl-double-tap-hook".to_string())
        .spawn(move || unsafe {
            let hmod = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hmod, 0);
            match hook {
                Ok(hhook) => {
                    HOOK_ACTIVE.store(true, Ordering::Relaxed);
                    let _ = tx.send(Ok(()));
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    HOOK_ACTIVE.store(false, Ordering::Relaxed);
                    let _ = UnhookWindowsHookEx(hhook);
                }
                Err(e) => {
                    HOOK_ACTIVE.store(false, Ordering::Relaxed);
                    let _ = tx.send(Err(format!("SetWindowsHookExW failed: {e}")));
                }
            }
        })
        .map_err(|e| format!("failed to spawn keyboard hook thread: {e}"))?;

    rx.recv()
        .map_err(|_| "keyboard hook thread exited unexpectedly".to_string())?
}

pub fn update_double_ctrl_hook(enabled: bool, target_vk: u32, window_ms: u64, max_press_ms: u64) {
    if let Some(shared) = HOOK_SHARED.get() {
        shared.target_vk.store(target_vk, Ordering::Relaxed);
        shared.enabled.store(enabled, Ordering::Relaxed);
        if let Ok(mut det) = shared.detector.lock() {
            det.update_timings(window_ms, max_press_ms);
        }
    }
}
