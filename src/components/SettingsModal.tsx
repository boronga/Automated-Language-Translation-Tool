import { useState } from "react";
import type { AppSettings, HotkeyStatus } from "../types/api";

interface SettingsModalProps {
  settings: AppSettings;
  models: string[];
  hotkeyStatus: HotkeyStatus | null;
  onSave: (next: AppSettings) => Promise<void>;
  onRefreshModels: () => Promise<void>;
  onClose: () => void;
}

export function SettingsModal({
  settings,
  models,
  hotkeyStatus,
  onSave,
  onRefreshModels,
  onClose,
}: SettingsModalProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const isDoubleTap =
    draft.hotkey_mode === "double_lctrl" || draft.hotkey_mode === "double_rctrl";

  const handleSave = async () => {
    setSaving(true);
    setSaveError(null);
    try {
      await onSave(draft);
      onClose();
    } catch (err) {
      setSaveError(typeof err === "string" ? err : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4">
      <div className="flex max-h-full w-full max-w-md flex-col overflow-hidden rounded-lg border border-zinc-700 bg-zinc-900 text-xs text-zinc-200 shadow-2xl">
        <div className="flex items-center justify-between border-b border-zinc-800 px-3 py-2">
          <span className="font-medium">Settings</span>
          <button
            type="button"
            onClick={onClose}
            className="rounded px-1.5 py-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            ✕
          </button>
        </div>

        <div className="flex-1 space-y-3 overflow-y-auto p-3">
          {hotkeyStatus?.warning && (
            <div className="rounded border border-amber-500/40 bg-amber-500/10 p-2 text-[11px] text-amber-300">
              Hotkey warning: {hotkeyStatus.warning}
            </div>
          )}
          {saveError && (
            <div className="rounded border border-rose-500/40 bg-rose-500/10 p-2 text-[11px] text-rose-300">
              {saveError}
            </div>
          )}

          <label className="block space-y-1">
            <span className="text-zinc-400">Magpie Base URL</span>
            <input
              type="text"
              value={draft.base_url}
              onChange={(e) => setDraft({ ...draft, base_url: e.target.value })}
              className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs focus:border-sky-500 focus:outline-none"
            />
          </label>

          <div className="space-y-1">
            <div className="flex items-center justify-between">
              <span className="text-zinc-400">Target Model / Routing Group</span>
              <button
                type="button"
                onClick={onRefreshModels}
                className="text-[11px] text-sky-400 hover:underline"
              >
                Refresh list
              </button>
            </div>
            <input
              type="text"
              list="magpie-models-list"
              value={draft.model}
              onChange={(e) => setDraft({ ...draft, model: e.target.value })}
              className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs focus:border-sky-500 focus:outline-none"
            />
            <datalist id="magpie-models-list">
              {models.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
          </div>

          <label className="block space-y-1">
            <span className="text-zinc-400">Reasoning Effort</span>
            <select
              value={draft.reasoning_effort}
              onChange={(e) =>
                setDraft({ ...draft, reasoning_effort: e.target.value })
              }
              className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs focus:border-sky-500 focus:outline-none"
            >
              <option value="none">none (fastest)</option>
              <option value="low">low</option>
              <option value="default">omit / provider default</option>
            </select>
          </label>

          <div className="space-y-1.5 border-t border-zinc-800 pt-2">
            <span className="text-zinc-400">Global Wake-Up Hotkey</span>
            <select
              value={draft.hotkey_mode}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  hotkey_mode: e.target.value as AppSettings["hotkey_mode"],
                })
              }
              className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs focus:border-sky-500 focus:outline-none"
            >
              <option value="double_lctrl">Double-tap Left Ctrl (default)</option>
              <option value="double_rctrl">Double-tap Right Ctrl</option>
              <option value="shortcut">Standard Key Combo Fallback</option>
            </select>

            {isDoubleTap ? (
              <div className="grid grid-cols-2 gap-2">
                <label className="space-y-1">
                  <span className="text-[11px] text-zinc-400">
                    Double-tap window (ms)
                  </span>
                  <input
                    type="number"
                    min={150}
                    max={800}
                    value={draft.double_tap_window_ms}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        double_tap_window_ms: Number(e.target.value) || 300,
                      })
                    }
                    className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] text-zinc-400">
                    Max tap duration (ms)
                  </span>
                  <input
                    type="number"
                    min={80}
                    max={500}
                    value={draft.double_tap_max_press_ms}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        double_tap_max_press_ms: Number(e.target.value) || 250,
                      })
                    }
                    className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs"
                  />
                </label>
              </div>
            ) : (
              <label className="block space-y-1">
                <span className="text-[11px] text-zinc-400">
                  Fallback Shortcut (e.g. Alt+Shift+Space)
                </span>
                <input
                  type="text"
                  value={draft.fallback_shortcut}
                  onChange={(e) =>
                    setDraft({ ...draft, fallback_shortcut: e.target.value })
                  }
                  className="w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs"
                />
              </label>
            )}
          </div>

          <div className="flex items-center justify-between border-t border-zinc-800 pt-2">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={draft.blur_to_hide}
                onChange={(e) =>
                  setDraft({ ...draft, blur_to_hide: e.target.checked })
                }
              />
              <span>Hide on focus loss (blur-to-hide)</span>
            </label>
            <input
              type="number"
              min={50}
              max={1000}
              value={draft.blur_grace_ms}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  blur_grace_ms: Number(e.target.value) || 180,
                })
              }
              title="Post-show grace period (ms)"
              className="w-20 rounded border border-zinc-700 bg-zinc-950 px-2 py-0.5 text-right text-xs"
            />
          </div>
        </div>

        <div className="flex justify-end gap-2 border-t border-zinc-800 px-3 py-2">
          <button
            type="button"
            onClick={onClose}
            className="rounded px-3 py-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSave}
            className="rounded bg-sky-500 px-3 py-1 font-medium text-zinc-950 hover:bg-sky-400 disabled:opacity-50"
          >
            {saving ? "Saving…" : "Save"}
          </button>
        </div>
      </div>
    </div>
  );
}
