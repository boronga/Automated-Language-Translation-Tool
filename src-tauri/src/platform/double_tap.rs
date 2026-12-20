use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TapState {
    Idle,
    FirstDown { down_at: Instant },
    FirstUp { up_at: Instant },
    SecondDown { down_at: Instant },
}

#[derive(Debug, Clone)]
pub struct DoubleTapDetector {
    state: TapState,
    window: Duration,
    max_press: Duration,
    target_held: bool,
}

impl DoubleTapDetector {
    pub fn new(window_ms: u64, max_press_ms: u64) -> Self {
        Self {
            state: TapState::Idle,
            window: Duration::from_millis(window_ms),
            max_press: Duration::from_millis(max_press_ms),
            target_held: false,
        }
    }

    pub fn update_timings(&mut self, window_ms: u64, max_press_ms: u64) {
        self.window = Duration::from_millis(window_ms);
        self.max_press = Duration::from_millis(max_press_ms);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.state = TapState::Idle;
        self.target_held = false;
    }

    /// Process a key event. Returns `true` when a clean double-tap completes.
    pub fn on_key_event(&mut self, is_target_key: bool, is_down: bool, now: Instant) -> bool {
        if !is_target_key {
            if is_down {
                self.state = TapState::Idle;
            }
            return false;
        }

        if is_down {
            // Ignore OS key-repeat events while the target modifier is already held down
            if self.target_held {
                return false;
            }
            self.target_held = true;

            match self.state {
                TapState::Idle => {
                    self.state = TapState::FirstDown { down_at: now };
                }
                TapState::FirstUp { up_at } => {
                    if now.saturating_duration_since(up_at) <= self.window {
                        self.state = TapState::SecondDown { down_at: now };
                    } else {
                        self.state = TapState::FirstDown { down_at: now };
                    }
                }
                _ => {
                    self.state = TapState::FirstDown { down_at: now };
                }
            }
            false
        } else {
            self.target_held = false;
            match self.state {
                TapState::FirstDown { down_at } => {
                    if now.saturating_duration_since(down_at) <= self.max_press {
                        self.state = TapState::FirstUp { up_at: now };
                    } else {
                        self.state = TapState::Idle;
                    }
                    false
                }
                TapState::SecondDown { down_at } => {
                    self.state = TapState::Idle;
                    now.saturating_duration_since(down_at) <= self.max_press
                }
                _ => {
                    self.state = TapState::Idle;
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_double_tap_triggers() {
        let mut det = DoubleTapDetector::new(300, 250);
        let t0 = Instant::now();
        assert!(!det.on_key_event(true, true, t0));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(80)));
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(200)));
        assert!(det.on_key_event(true, false, t0 + Duration::from_millis(290)));
    }

    #[test]
    fn intervening_key_cancels_double_tap() {
        let mut det = DoubleTapDetector::new(300, 250);
        let t0 = Instant::now();
        assert!(!det.on_key_event(true, true, t0));
        assert!(!det.on_key_event(false, true, t0 + Duration::from_millis(40))); // e.g. RCtrl+C
        assert!(!det.on_key_event(false, false, t0 + Duration::from_millis(60)));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(90)));
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(150)));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(200)));
    }

    #[test]
    fn slow_hold_or_slow_gap_does_not_trigger() {
        let mut det = DoubleTapDetector::new(300, 250);
        let t0 = Instant::now();
        // First tap held too long (300ms > 250ms)
        assert!(!det.on_key_event(true, true, t0));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(300)));
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(380)));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(430)));

        // Gap too long (400ms > 300ms)
        let t1 = t0 + Duration::from_secs(2);
        assert!(!det.on_key_event(true, true, t1));
        assert!(!det.on_key_event(true, false, t1 + Duration::from_millis(50)));
        assert!(!det.on_key_event(true, true, t1 + Duration::from_millis(500)));
        assert!(!det.on_key_event(true, false, t1 + Duration::from_millis(560)));
    }

    #[test]
    fn key_repeat_and_reset_do_not_false_trigger() {
        let mut det = DoubleTapDetector::new(300, 250);
        let t0 = Instant::now();
        // Held down with OS key-repeat events should not count as two taps
        assert!(!det.on_key_event(true, true, t0));
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(40)));
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(80)));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(120)));

        // Reset mid-sequence (e.g., switching Left/Right Ctrl in Settings) clears half-tap
        det.reset();
        assert!(!det.on_key_event(true, true, t0 + Duration::from_millis(160)));
        assert!(!det.on_key_event(true, false, t0 + Duration::from_millis(200)));
    }

    #[test]
    fn macos_device_ctrl_masks_distinguish_left_and_right_ctrl() {
        // Left Ctrl pressed alone
        assert_eq!(
            macos_ctrl_flag_event(MAC_KVK_CONTROL, MAC_FLAG_CTRL | MAC_DEVICE_LCTRL, MAC_KVK_CONTROL),
            Some((true, true))
        );
        // Right Ctrl pressed while Left Ctrl is still held -> non-target key down (cancels sequence)
        assert_eq!(
            macos_ctrl_flag_event(
                MAC_KVK_RIGHT_CONTROL,
                MAC_FLAG_CTRL | MAC_DEVICE_LCTRL | MAC_DEVICE_RCTRL,
                MAC_KVK_CONTROL
            ),
            Some((false, true))
        );
        // Left Ctrl released while Right Ctrl is still held -> Left Ctrl is up even though combined Control flag stays set
        assert_eq!(
            macos_ctrl_flag_event(
                MAC_KVK_CONTROL,
                MAC_FLAG_CTRL | MAC_DEVICE_RCTRL,
                MAC_KVK_CONTROL
            ),
            Some((true, false))
        );
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_KVK_CONTROL: u32 = 0x3B;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_KVK_RIGHT_CONTROL: u32 = 0x3E;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_FLAG_CTRL: u64 = 0x0004_0000;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_DEVICE_LCTRL: u64 = 0x0000_0001;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_DEVICE_RCTRL: u64 = 0x0000_2000;

/// Interpret a macOS `kCGEventFlagsChanged` event into `(is_target_key, is_down)` for `DoubleTapDetector`.
/// Uses macOS device-dependent Left/Right Control flags so external keyboards pressing both Ctrl keys
/// simultaneously do not confuse Left and Right release transitions.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn macos_ctrl_flag_event(keycode: u32, flags: u64, target_keycode: u32) -> Option<(bool, bool)> {
    if keycode == target_keycode {
        let side_mask = if target_keycode == MAC_KVK_CONTROL {
            MAC_DEVICE_LCTRL
        } else {
            MAC_DEVICE_RCTRL
        };
        let has_device_bits = (flags & (MAC_DEVICE_LCTRL | MAC_DEVICE_RCTRL)) != 0;
        let is_down = if has_device_bits {
            (flags & side_mask) != 0
        } else {
            (flags & MAC_FLAG_CTRL) != 0
        };
        Some((true, is_down))
    } else {
        // Any other modifier key change cancels an in-progress Ctrl double-tap
        Some((false, true))
    }
}
