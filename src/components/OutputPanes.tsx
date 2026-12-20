interface OutputPanesProps {
  polished: string;
  translation: string;
  directTranslate: boolean;
  isStreaming: boolean;
  fallbackUnparsed: boolean;
  servedModel: string | null;
  ttftMs: number | null;
  totalMs: number | null;
  error: string | null;
  copiedKind: "polished" | "translation" | null;
  onCopy: (kind: "polished" | "translation", text: string) => void;
}

export function OutputPanes({
  polished,
  translation,
  directTranslate,
  isStreaming,
  fallbackUnparsed,
  servedModel,
  ttftMs,
  totalMs,
  error,
  copiedKind,
  onCopy,
}: OutputPanesProps) {
  const canCopyTranslation = !isStreaming && translation.trim().length > 0;
  const canCopyPolished = !isStreaming && polished.trim().length > 0;
  const isMac = /Mac|iPhone|iPad/i.test(navigator.userAgent);
  const modKey = isMac ? "⌘" : "Ctrl";

  return (
    <section className="flex min-h-0 flex-1 flex-col bg-zinc-950/90">
      {error && (
        <div className="mx-3 mt-2 rounded border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-300">
          {error}
        </div>
      )}

      <div
        className={`grid min-h-0 flex-1 gap-2 p-3 ${
          directTranslate ? "grid-cols-1" : "grid-cols-2"
        }`}
      >
        {!directTranslate && (
          <div className="flex min-h-0 flex-col rounded-md border border-zinc-800 bg-zinc-900/50">
            <div className="flex items-center justify-between border-b border-zinc-800 px-2.5 py-1 text-[11px] text-zinc-400">
              <span>Polished</span>
              <button
                type="button"
                disabled={!canCopyPolished}
                onClick={() => onCopy("polished", polished)}
                className="rounded px-1.5 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-800 disabled:opacity-30"
              >
                {copiedKind === "polished" ? "Copied" : "Copy"}
              </button>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto p-2.5 text-sm leading-relaxed whitespace-pre-wrap text-zinc-200 select-text">
              {polished || (
                <span className="text-zinc-600">
                  {isStreaming ? "Polishing…" : "Polished text will appear here."}
                </span>
              )}
            </div>
          </div>
        )}

        <div className="flex min-h-0 flex-col rounded-md border border-zinc-800 bg-zinc-900/50">
          <div className="flex items-center justify-between border-b border-zinc-800 px-2.5 py-1 text-[11px] text-zinc-400">
            <div className="flex items-center gap-1.5">
              <span>Translation</span>
              {fallbackUnparsed && !isStreaming && (
                <span className="rounded bg-amber-500/20 px-1.5 py-0.2 text-[10px] text-amber-300">
                  Raw Fallback
                </span>
              )}
              {isStreaming && (
                <span className="text-[10px] text-sky-400">Streaming…</span>
              )}
            </div>
            <button
              type="button"
              disabled={!canCopyTranslation}
              onClick={() => onCopy("translation", translation)}
              className="rounded bg-sky-500/20 px-2 py-0.5 text-[11px] font-medium text-sky-300 ring-1 ring-sky-500/40 hover:bg-sky-500/30 disabled:opacity-30"
            >
              {copiedKind === "translation" ? "Copied ✓" : "Copy"}
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-2.5 text-sm leading-relaxed whitespace-pre-wrap text-zinc-100 select-text">
            {translation || (
              <span className="text-zinc-600">
                {isStreaming
                  ? "Translating…"
                  : "Translated output will appear here."}
              </span>
            )}
          </div>
        </div>
      </div>

      <footer className="flex items-center justify-between border-t border-zinc-800/80 px-3 py-1 text-[11px] text-zinc-500">
        <span className="truncate">
          {servedModel ? `Route: ${servedModel}` : "In-memory only (no disk history)"}
        </span>
        <span>
          {ttftMs !== null && totalMs !== null
            ? `TTFT ${(ttftMs / 1000).toFixed(2)}s · Total ${(totalMs / 1000).toFixed(2)}s`
            : `Ctrl+Tab Tone · ${modKey}+C Copy result`}
        </span>
      </footer>
    </section>
  );
}
