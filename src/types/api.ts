export type HotkeyMode = "double_lctrl" | "double_rctrl" | "shortcut";

export type TonePreset = "Natural" | "Professional" | "Concise" | "Technical";

export const TONE_PRESETS: TonePreset[] = [
  "Natural",
  "Professional",
  "Concise",
  "Technical",
];

export const LANGUAGES = [
  "Chinese",
  "English",
  "Japanese",
  "Korean",
  "French",
  "German",
  "Spanish",
] as const;

export interface AppSettings {
  base_url: string;
  model: string;
  reasoning_effort: string;
  source_lang: string;
  target_lang: string;
  tone: string;
  direct_translate: boolean;
  blur_to_hide: boolean;
  blur_grace_ms: number;
  hotkey_mode: HotkeyMode;
  fallback_shortcut: string;
  double_tap_window_ms: number;
  double_tap_max_press_ms: number;
}

export interface HotkeyStatus {
  active_mode: HotkeyMode;
  active_label: string;
  warning: string | null;
}

export interface MagpieHealth {
  ok: boolean;
  version: string | null;
  base_url: string;
  error: string | null;
}

export interface PromptRequest {
  text: string;
  source_lang: string;
  target_lang: string;
  tone: string;
  direct_translate: boolean;
}

export interface TranslateChunkEvent {
  request_id: number;
  polished_delta: string;
  translation_delta: string;
}

export interface TranslateDoneEvent {
  request_id: number;
  polished: string;
  translation: string;
  fallback_unparsed: boolean;
  served_model: string | null;
  ttft_ms: number | null;
  total_ms: number;
}

export interface TranslateErrorEvent {
  request_id: number;
  message: string;
  cancelled: boolean;
}

export interface HistoryItem {
  id: number;
  input: string;
  polished: string;
  translation: string;
  sourceLang: string;
  targetLang: string;
  tone: string;
  directTranslate: boolean;
  fallbackUnparsed: boolean;
  servedModel: string | null;
  ttftMs: number | null;
  totalMs: number;
  createdAt: number;
}
