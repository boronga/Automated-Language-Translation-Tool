use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_MAGPIE_PORT: u16 = 3425;
pub const DEFAULT_MODEL: &str = "group/translate";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyMode {
    DoubleLctrl,
    DoubleRctrl,
    Shortcut,
}

impl Default for HotkeyMode {
    fn default() -> Self {
        Self::DoubleLctrl
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    pub base_url: String,
    pub model: String,
    pub reasoning_effort: String,
    pub source_lang: String,
    pub target_lang: String,
    pub tone: String,
    pub direct_translate: bool,
    pub blur_to_hide: bool,
    pub blur_grace_ms: u64,
    pub hotkey_mode: HotkeyMode,
    pub fallback_shortcut: String,
    pub double_tap_window_ms: u64,
    pub double_tap_max_press_ms: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        let port = detect_magpie_port().unwrap_or(DEFAULT_MAGPIE_PORT);
        let base_url = std::env::var("MAGPIE_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| format!("http://127.0.0.1:{port}/v1"));
        let model = std::env::var("MAGPIE_MODEL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_string());

        Self {
            base_url,
            model,
            reasoning_effort: "none".to_string(),
            source_lang: "Chinese".to_string(),
            target_lang: "English".to_string(),
            tone: "Natural".to_string(),
            direct_translate: false,
            blur_to_hide: true,
            blur_grace_ms: 180,
            hotkey_mode: HotkeyMode::DoubleLctrl,
            fallback_shortcut: "Alt+Shift+Space".to_string(),
            double_tap_window_ms: 300,
            double_tap_max_press_ms: 250,
        }
    }
}

impl AppSettings {
    pub fn normalized_base_url(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    pub fn origin_url(&self) -> String {
        let trimmed = self.normalized_base_url();
        if let Some(prefix) = trimmed.strip_suffix("/v1") {
            prefix.to_string()
        } else {
            trimmed
        }
    }

    pub fn resolved_api_key(&self) -> String {
        std::env::var("MAGPIE_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "local-magpie".to_string())
    }
}

pub fn detect_magpie_port() -> Option<u16> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let path = PathBuf::from(home)
        .join(".config")
        .join("magpie")
        .join("settings.json");
    parse_magpie_port_from_file(&path)
}

pub fn parse_magpie_port_from_file(path: &Path) -> Option<u16> {
    let raw = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    value.get("port")?.as_u64().and_then(|p| u16::try_from(p).ok())
}

pub fn load_settings_from_path(path: &Path) -> AppSettings {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<AppSettings>(&raw).unwrap_or_default(),
        Err(_) => AppSettings::default(),
    }
}

pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("failed to serialize settings: {e}"))?;
    fs::write(path, json).map_err(|e| format!("failed to write settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("altt_test_{nanos}_{name}"))
    }

    #[test]
    fn round_trip_settings_and_malformed_fallback() {
        let path = temp_file("settings.json");
        let mut s = AppSettings::default();
        s.model = "auto/deepseek-v4.1-flash".to_string();
        s.double_tap_window_ms = 350;
        save_settings_to_path(&path, &s).unwrap();
        let loaded = load_settings_from_path(&path);
        assert_eq!(loaded, s);

        fs::write(&path, "{not valid json").unwrap();
        let fallback = load_settings_from_path(&path);
        assert_eq!(fallback.blur_to_hide, true);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn parses_magpie_port() {
        let path = temp_file("magpie_settings.json");
        fs::write(&path, r#"{"port": 4567}"#).unwrap();
        assert_eq!(parse_magpie_port_from_file(&path), Some(4567));
        let _ = fs::remove_file(&path);
        assert_eq!(parse_magpie_port_from_file(&path), None);
    }

    #[test]
    fn defaults_to_double_lctrl_and_preserves_legacy_rctrl() {
        let def = AppSettings::default();
        assert_eq!(def.hotkey_mode, HotkeyMode::DoubleLctrl);

        let mut legacy = def.clone();
        legacy.hotkey_mode = HotkeyMode::DoubleRctrl;
        let json = serde_json::to_string(&legacy).unwrap();
        assert!(json.contains("\"double_rctrl\""));
        let parsed: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.hotkey_mode, HotkeyMode::DoubleRctrl);
    }
}
