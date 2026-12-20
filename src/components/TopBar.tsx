import type { MagpieHealth, TonePreset } from "../types/api";
import { LANGUAGES, TONE_PRESETS } from "../types/api";

interface TopBarProps {
  sourceLang: string;
  targetLang: string;
  tone: string;
  directTranslate: boolean;
  pinned: boolean;
  health: MagpieHealth | null;
  historyCount: number;
  historyIndex: number;
  onSourceLangChange: (lang: string) => void;
  onTargetLangChange: (lang: string) => void;
  onSwapLangs: () => void;
  onToneChange: (tone: TonePreset) => void;
  onToggleDirect: () => void;
  onTogglePin: () => void;
  onPrevHistory: () => void;
  onNextHistory: () => void;
  onRefreshHealth: () => void;
  onOpenSettings: () => void;
}

export function TopBar({
  sourceLang,
  targetLang,
  tone,
  directTranslate,
  pinned,
  health,
  historyCount,
  historyIndex,
  onSourceLangChange,
  onTargetLangChange,
  onSwapLangs,
  onToneChange,
  onToggleDirect,
  onTogglePin,
  onPrevHistory,
  onNextHistory,
  onRefreshHealth,
  onOpenSettings,
}: TopBarProps) {
  const canOlder = historyCount > 0 && historyIndex < historyCount - 1;
  const canNewer = historyIndex > 0;

  return (
    <header
      data-tauri-drag-region
      className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/80 px-3 py-2 text-xs select-none"
    >
      <div className="flex items-center gap-1.5">
        <select
          aria-label="Source language"
          value={sourceLang}
          onChange={(e) => onSourceLangChange(e.target.value)}
          className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 text-xs text-zinc-200 focus:border-sky-500 focus:outline-none"
        >
          {LANGUAGES.map((l) => (
            <option key={l} value={l}>
              {l}
            </option>
          ))}
        </select>

        <button
          type="button"
          onClick={onSwapLangs}
          title="Swap languages (Ctrl+Shift+S)"
          className="rounded px-1.5 py-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
        >
          ⇄
        </button>

        <select
          aria-label="Target language"
          value={targetLang}
          onChange={(e) => onTargetLangChange(e.target.value)}
          className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 text-xs text-zinc-200 focus:border-sky-500 focus:outline-none"
        >
          {LANGUAGES.map((l) => (
            <option key={l} value={l}>
              {l}
            </option>
          ))}
        </select>

        <div className="ml-1 flex items-center gap-0.5 rounded bg-zinc-950 p-0.5 ring-1 ring-zinc-800">
          {TONE_PRESETS.map((preset) => (
            <button
              key={preset}
              type="button"
              onClick={() => onToneChange(preset)}
              className={`rounded px-1.5 py-0.5 text-[11px] transition ${
                tone === preset
                  ? "bg-sky-500/20 text-sky-300"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {preset}
            </button>
          ))}
        </div>

        <button
          type="button"
          onClick={onToggleDirect}
          title="Skip polishing for faster translation"
          className={`rounded px-1.5 py-0.5 text-[11px] transition ${
            directTranslate
              ? "bg-amber-500/20 text-amber-300 ring-1 ring-amber-500/40"
              : "bg-zinc-950 text-zinc-400 ring-1 ring-zinc-800 hover:text-zinc-200"
          }`}
        >
          {directTranslate ? "Direct" : "Polish+Trans"}
        </button>
      </div>

      <div className="flex items-center gap-1.5">
        {historyCount > 0 && (
          <div className="flex items-center gap-0.5 rounded bg-zinc-950 px-1 py-0.5 ring-1 ring-zinc-800">
            <button
              type="button"
              disabled={!canOlder}
              onClick={onPrevHistory}
              title="Older in-memory item (Alt+Left)"
              className="px-1 text-zinc-300 disabled:opacity-30"
            >
              ‹
            </button>
            <span className="text-[11px] text-zinc-400">
              {historyIndex >= 0 ? historyIndex + 1 : "-"}/{historyCount}
            </span>
            <button
              type="button"
              disabled={!canNewer}
              onClick={onNextHistory}
              title="Newer in-memory item (Alt+Right)"
              className="px-1 text-zinc-300 disabled:opacity-30"
            >
              ›
            </button>
          </div>
        )}

        <button
          type="button"
          onClick={onRefreshHealth}
          title={
            health?.ok
              ? `Magpie ${health.version ?? ""} connected (${health.base_url})`
              : `Magpie offline: ${health?.error ?? "unreachable"}`
          }
          className="flex items-center gap-1 rounded bg-zinc-950 px-1.5 py-0.5 ring-1 ring-zinc-800 hover:ring-zinc-700"
        >
          <span
            className={`h-2 w-2 rounded-full ${
              health?.ok ? "bg-emerald-400" : "bg-rose-500"
            }`}
          />
          <span className="text-[11px] text-zinc-300">
            {health?.ok ? "Magpie" : "Offline"}
          </span>
        </button>

        <button
          type="button"
          onClick={onTogglePin}
          title="Keep open on blur (suspends blur-to-hide)"
          className={`rounded px-1.5 py-0.5 text-[11px] transition ${
            pinned
              ? "bg-sky-500/20 text-sky-300 ring-1 ring-sky-500/40"
              : "bg-zinc-950 text-zinc-400 ring-1 ring-zinc-800 hover:text-zinc-200"
          }`}
        >
          {pinned ? "Pinned" : "Pin"}
        </button>

        <button
          type="button"
          onClick={onOpenSettings}
          title="Settings (Ctrl+,)"
          className="rounded bg-zinc-950 px-1.5 py-0.5 text-[11px] text-zinc-300 ring-1 ring-zinc-800 hover:ring-zinc-700"
        >
          ⚙
        </button>
      </div>
    </header>
  );
}
