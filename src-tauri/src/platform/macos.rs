use crate::platform::double_tap::{
    macos_ctrl_flag_event, DoubleTapDetector, MAC_KVK_CONTROL, MAC_KVK_RIGHT_CONTROL,
};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub const VK_LEFT_CTRL: u32 = MAC_KVK_CONTROL;
pub const VK_RIGHT_CTRL: u32 = MAC_KVK_RIGHT_CONTROL;

type CGEventTapProxy = *mut c_void;
type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFStringRef = *const c_void;
type CGEventType = u32;
type CGEventMask = u64;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
const K_CG_EVENT_KEY_DOWN: CGEventType = 10;
const K_CG_EVENT_FLAGS_CHANGED: CGEventType = 12;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: CGEventType = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: CGEventType = 0xFFFF_FFFF;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;

type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: CGEventMask,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
    fn CFRelease(cf: *const c_void);
}

type TriggerCallback = Box<dyn Fn() + Send + Sync + 'static>;

struct HookShared {
    detector: Mutex<DoubleTapDetector>,
    enabled: AtomicBool,
    target_vk: AtomicU32,
    callback: TriggerCallback,
}

static HOOK_SHARED: OnceLock<HookShared> = OnceLock::new();
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);
static EVENT_TAP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub fn is_hook_active() -> bool {
    HOOK_ACTIVE.load(Ordering::Relaxed)
}

unsafe extern "C" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: CGEventRef,
    _user_info: *mut c_void,
) -> CGEventRef {
    if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        let tap = EVENT_TAP.load(Ordering::Acquire);
        if !tap.is_null() {
            CGEventTapEnable(tap, true);
        }
        return event;
    }

    if let Some(shared) = HOOK_SHARED.get() {
        if shared.enabled.load(Ordering::Relaxed) {
            let triggered = match event_type {
                K_CG_EVENT_KEY_DOWN => {
                    if let Ok(mut det) = shared.detector.lock() {
                        det.on_key_event(false, true, Instant::now())
                    } else {
                        false
                    }
                }
                K_CG_EVENT_FLAGS_CHANGED => {
                    let keycode = CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) as u32;
                    let flags = CGEventGetFlags(event);
                    let target_vk = shared.target_vk.load(Ordering::Relaxed);
                    if let Some((is_target, is_down)) =
                        macos_ctrl_flag_event(keycode, flags, target_vk)
                    {
                        if let Ok(mut det) = shared.detector.lock() {
                            det.on_key_event(is_target, is_down, Instant::now())
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if triggered {
                (shared.callback)();
            }
        }
    }

    event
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
    unsafe {
        if !CGPreflightListenEventAccess() {
            HOOK_ACTIVE.store(false, Ordering::Relaxed);
            return Err(
                "macOS Input Monitoring permission required (System Settings -> Privacy & Security -> Input Monitoring); using fallback shortcut."
                    .to_string(),
            );
        }
    }

    let _ = HOOK_SHARED.set(HookShared {
        detector: Mutex::new(DoubleTapDetector::new(window_ms, max_press_ms)),
        enabled: AtomicBool::new(enabled),
        target_vk: AtomicU32::new(target_vk),
        callback: Box::new(on_trigger),
    });

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("macos-ctrl-double-tap-tap".to_string())
        .spawn(move || unsafe {
            let mask: CGEventMask = (1u64 << K_CG_EVENT_KEY_DOWN) | (1u64 << K_CG_EVENT_FLAGS_CHANGED);
            let tap = CGEventTapCreate(
                K_CG_HID_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                mask,
                event_tap_callback,
                null_mut(),
            );
            if tap.is_null() {
                HOOK_ACTIVE.store(false, Ordering::Relaxed);
                let _ = tx.send(Err(
                    "Failed to create macOS CGEventTap (check Input Monitoring permission)."
                        .to_string(),
                ));
                return;
            }

            let source = CFMachPortCreateRunLoopSource(null_mut(), tap, 0);
            if source.is_null() {
                CFRelease(tap as *const c_void);
                HOOK_ACTIVE.store(false, Ordering::Relaxed);
                let _ = tx.send(Err("Failed to create CFRunLoopSource for CGEventTap.".to_string()));
                return;
            }

            let run_loop = CFRunLoopGetCurrent();
            CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
            EVENT_TAP.store(tap, Ordering::Release);
            CGEventTapEnable(tap, true);
            HOOK_ACTIVE.store(true, Ordering::Relaxed);
            let _ = tx.send(Ok(()));

            CFRunLoopRun();

            EVENT_TAP.store(null_mut(), Ordering::Release);
            HOOK_ACTIVE.store(false, Ordering::Relaxed);
            CFRelease(source as *const c_void);
            CFRelease(tap as *const c_void);
        })
        .map_err(|e| format!("failed to spawn macOS event tap thread: {e}"))?;

    rx.recv()
        .map_err(|_| "macOS event tap thread exited unexpectedly".to_string())?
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
