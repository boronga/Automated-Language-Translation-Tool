import { useRef } from "react";
import type { RefObject } from "react";

const MAX_CHARS = 8000;

interface InputBoxProps {
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  value: string;
  isStreaming: boolean;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}

export function InputBox({
  textareaRef,
  value,
  isStreaming,
  onChange,
  onSubmit,
  onCancel,
}: InputBoxProps) {
  const composingRef = useRef(false);
  const isMac = /Mac|iPhone|iPad/i.test(navigator.userAgent);
  const modKey = isMac ? "⌘" : "Ctrl";
  const charCount = value.length;
  const overLimit = charCount > MAX_CHARS;

  return (
    <section className="flex flex-col border-b border-zinc-800 bg-zinc-950 px-3 py-2">
      <textarea
        ref={textareaRef}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onCompositionStart={() => {
          composingRef.current = true;
        }}
        onCompositionEnd={() => {
          composingRef.current = false;
        }}
        onKeyDown={(e) => {
          // Guard against Chinese IME composition commit
          if (
            composingRef.current ||
            e.nativeEvent.isComposing ||
            e.keyCode === 229
          ) {
            return;
          }
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            if (!overLimit && value.trim()) {
              onSubmit();
            }
          }
        }}
        placeholder={`Type or paste text to polish & translate… (${modKey}+Enter to submit)`}
        rows={4}
        className="w-full resize-none bg-transparent text-sm leading-relaxed text-zinc-100 placeholder:text-zinc-500 focus:outline-none"
      />

      <div className="mt-1 flex items-center justify-between text-[11px] text-zinc-500">
        <span className={overLimit ? "text-rose-400" : ""}>
          {charCount} / {MAX_CHARS}
        </span>
        <div className="flex items-center gap-2">
          <span>{modKey}+Enter Submit · Esc Cancel/Hide</span>
          {isStreaming ? (
            <button
              type="button"
              onClick={onCancel}
              className="rounded bg-rose-500/20 px-2.5 py-0.5 text-xs font-medium text-rose-300 ring-1 ring-rose-500/40 hover:bg-rose-500/30"
            >
              Stop
            </button>
          ) : (
            <button
              type="button"
              disabled={overLimit || !value.trim()}
              onClick={onSubmit}
              className="rounded bg-sky-500 px-2.5 py-0.5 text-xs font-medium text-zinc-950 transition hover:bg-sky-400 disabled:opacity-40"
            >
              Translate
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
