import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { InputBox } from "./components/InputBox";
import { OutputPanes } from "./components/OutputPanes";
import { SettingsModal } from "./components/SettingsModal";
import { TopBar } from "./components/TopBar";
import { useTranslationStream } from "./hooks/useTranslationStream";
import type { AppSettings, HotkeyStatus, MagpieHealth, TonePreset } from "./types/api";
import { TONE_PRESETS } from "./types/api";

const FALLBACK_SETTINGS: AppSettings = {
  base_url: "http://127.0.0.1:3425/v1",
  model: "group/translate",
  reasoning_effort: "none",
  source_lang: "Chinese",
  target_lang: "English",
  tone: "Natural",
  direct_translate: false,
  blur_to_hide: true,
  blur_grace_ms: 180,
  hotkey_mode: "double_lctrl",
  fallback_shortcut: "Alt+Shift+Space",
  double_tap_window_ms: 300,
  double_tap_max_press_ms: 250,
};

export default function App() {
  const [settings, setSettings] = useState<AppSettings>(FALLBACK_SETTINGS);
  const [hotkeyStatus, setHotkeyStatus] = useState<HotkeyStatus | null>(null);
  const [health, setHealth] = useState<MagpieHealth | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [inputText, setInputText] = useState("");
  const [pinned, setPinned] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [copiedKind, setCopiedKind] = useState<"polished" | "translation" | null>(
    null,
  );

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const stream = useTranslationStream();

  const refreshHealth = useCallback(async () => {
    try {
      const res = await invoke<MagpieHealth>("check_magpie_health");
      setHealth(res);
    } catch {
      setHealth(null);
    }
  }, []);

  const refreshModels = useCallback(async () => {
    try {
      const list = await invoke<string[]>("list_magpie_models");
      setModels(list);
    } catch {
      // ignore when Magpie is offline
    }
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const loaded = await invoke<AppSettings>("get_settings");
        setSettings(loaded);
      } catch {
        // browser preview fallback
      }
      try {
        const hs = await invoke<HotkeyStatus>("get_hotkey_status");
        setHotkeyStatus(hs);
      } catch {
        // ignore
      }
      await refreshHealth();
      await refreshModels();
    })();
  }, [refreshHealth, refreshModels]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      unlisten = await listen("window:shown", () => {
        setTimeout(() => {
          textareaRef.current?.focus();
        }, 30);
      });
    })();
    textareaRef.current?.focus();
    return () => {
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    void invoke("set_blur_suspended", { suspended: settingsOpen }).catch(() => {});
  }, [settingsOpen]);

  const persistSettings = useCallback(async (next: AppSettings) => {
    setSettings(next);
    try {
      const hs = await invoke<HotkeyStatus>("save_settings", { settings: next });
      setHotkeyStatus(hs);
    } catch (err) {
      throw err;
    }
  }, []);

  const handleSubmit = useCallback(() => {
    if (!inputText.trim()) return;
    void stream.start({
      text: inputText,
      source_lang: settings.source_lang,
      target_lang: settings.target_lang,
      tone: settings.tone,
      direct_translate: settings.direct_translate,
    });
  }, [inputText, settings, stream]);

  const handleCopy = useCallback(
    async (kind: "polished" | "translation", text: string) => {
      if (!text.trim()) return;
      try {
        await writeText(text);
      } catch {
        await navigator.clipboard.writeText(text);
      }
      setCopiedKind(kind);
      setTimeout(() => setCopiedKind(null), 1400);
    },
    [],
  );

  const handleTogglePin = useCallback(async () => {
    const next = !pinned;
    setPinned(next);
    try {
      await invoke<boolean>("set_pinned", { pinned: next });
    } catch {
      // ignore
    }
  }, [pinned]);

  const handleSwapLangs = useCallback(() => {
    const next: AppSettings = {
      ...settings,
      source_lang: settings.target_lang,
      target_lang: settings.source_lang,
    };
    void persistSettings(next);
  }, [persistSettings, settings]);

  const handleCycleTone = useCallback(() => {
    const idx = TONE_PRESETS.indexOf(settings.tone as TonePreset);
    const nextTone = TONE_PRESETS[(idx + 1) % TONE_PRESETS.length];
    void persistSettings({ ...settings, tone: nextTone });
  }, [persistSettings, settings]);

  const handlePrevHistory = useCallback(() => {
    const nextIdx = stream.historyIndex < 0 ? 0 : stream.historyIndex + 1;
    const item = stream.selectHistory(nextIdx);
    if (item) setInputText(item.input);
  }, [stream]);

  const handleNextHistory = useCallback(() => {
    const nextIdx = stream.historyIndex - 1;
    const item = stream.selectHistory(nextIdx);
    if (item) setInputText(item.input);
  }, [stream]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (stream.isStreaming) {
          void stream.cancel();
        } else if (settingsOpen) {
          setSettingsOpen(false);
        } else {
          void invoke("hide_window").catch(() => {});
        }
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === ",") {
        e.preventDefault();
        setSettingsOpen((prev) => !prev);
        return;
      }

      if (e.ctrlKey && e.key === "Tab") {
        e.preventDefault();
        handleCycleTone();
        return;
      }

      if (e.altKey && ["1", "2", "3", "4"].includes(e.key)) {
        e.preventDefault();
        const preset = TONE_PRESETS[Number(e.key) - 1];
        if (preset) void persistSettings({ ...settings, tone: preset });
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        handleSwapLangs();
        return;
      }

      if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        handlePrevHistory();
        return;
      }

      if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        handleNextHistory();
        return;
      }

      // Ctrl+C copies translation when nothing is selected
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.shiftKey &&
        e.key.toLowerCase() === "c" &&
        !stream.isStreaming &&
        stream.translation.trim()
      ) {
        const selection = window.getSelection()?.toString() ?? "";
        const active = document.activeElement;
        const textareaSelected =
          active instanceof HTMLTextAreaElement &&
          active.selectionStart !== active.selectionEnd;
        if (!selection && !textareaSelected) {
          e.preventDefault();
          void handleCopy("translation", stream.translation);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    handleCopy,
    handleCycleTone,
    handleNextHistory,
    handlePrevHistory,
    handleSwapLangs,
    persistSettings,
    settings,
    settingsOpen,
    stream,
  ]);

  return (
    <div className="flex h-screen flex-col border border-zinc-800 bg-zinc-950 text-zinc-100">
      <TopBar
        sourceLang={settings.source_lang}
        targetLang={settings.target_lang}
        tone={settings.tone}
        directTranslate={settings.direct_translate}
        pinned={pinned}
        health={health}
        historyCount={stream.history.length}
        historyIndex={stream.historyIndex}
        onSourceLangChange={(lang) =>
          void persistSettings({ ...settings, source_lang: lang })
        }
        onTargetLangChange={(lang) =>
          void persistSettings({ ...settings, target_lang: lang })
        }
        onSwapLangs={handleSwapLangs}
        onToneChange={(tone) => void persistSettings({ ...settings, tone })}
        onToggleDirect={() =>
          void persistSettings({
            ...settings,
            direct_translate: !settings.direct_translate,
          })
        }
        onTogglePin={() => void handleTogglePin()}
        onPrevHistory={handlePrevHistory}
        onNextHistory={handleNextHistory}
        onRefreshHealth={() => void refreshHealth()}
        onOpenSettings={() => setSettingsOpen(true)}
      />

      {hotkeyStatus?.warning && (
        <div className="border-b border-amber-500/30 bg-amber-500/10 px-3 py-1 text-[11px] text-amber-300">
          Hotkey fallback notice: {hotkeyStatus.warning} (open Settings with Ctrl+,)
        </div>
      )}

      <InputBox
        textareaRef={textareaRef}
        value={inputText}
        isStreaming={stream.isStreaming}
        onChange={setInputText}
        onSubmit={handleSubmit}
        onCancel={() => void stream.cancel()}
      />

      <OutputPanes
        polished={stream.polished}
        translation={stream.translation}
        directTranslate={settings.direct_translate}
        isStreaming={stream.isStreaming}
        fallbackUnparsed={stream.fallbackUnparsed}
        servedModel={stream.servedModel}
        ttftMs={stream.ttftMs}
        totalMs={stream.totalMs}
        error={stream.error}
        copiedKind={copiedKind}
        onCopy={(kind, text) => void handleCopy(kind, text)}
      />

      {settingsOpen && (
        <SettingsModal
          settings={settings}
          models={models}
          hotkeyStatus={hotkeyStatus}
          onSave={async (next) => {
            await persistSettings(next);
            await refreshHealth();
          }}
          onRefreshModels={refreshModels}
          onClose={() => setSettingsOpen(false)}
        />
      )}
    </div>
  );
}
