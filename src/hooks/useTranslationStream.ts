import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  HistoryItem,
  PromptRequest,
  TranslateChunkEvent,
  TranslateDoneEvent,
  TranslateErrorEvent,
} from "../types/api";

const HISTORY_LIMIT = 25;
let lastRequestId = 0;

function allocateRequestId() {
  lastRequestId = Math.max(Date.now() * 1000, lastRequestId + 1);
  return lastRequestId;
}

export interface TranslationStreamState {
  isStreaming: boolean;
  polished: string;
  translation: string;
  fallbackUnparsed: boolean;
  servedModel: string | null;
  ttftMs: number | null;
  totalMs: number | null;
  error: string | null;
  history: HistoryItem[];
  historyIndex: number; // -1 means live / latest unsaved draft
}

export function useTranslationStream() {
  const [isStreaming, setIsStreaming] = useState(false);
  const [polished, setPolished] = useState("");
  const [translation, setTranslation] = useState("");
  const [fallbackUnparsed, setFallbackUnparsed] = useState(false);
  const [servedModel, setServedModel] = useState<string | null>(null);
  const [ttftMs, setTtftMs] = useState<number | null>(null);
  const [totalMs, setTotalMs] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [historyIndex, setHistoryIndex] = useState<number>(-1);

  const activeRequestIdRef = useRef<number | null>(null);
  const listenersReadyRef = useRef<Promise<void> | null>(null);
  const pendingMetaRef = useRef<PromptRequest | null>(null);

  useEffect(() => {
    let unlistenChunk: (() => void) | undefined;
    let unlistenDone: (() => void) | undefined;
    let unlistenError: (() => void) | undefined;

    const ready = (async () => {
      unlistenChunk = await listen<TranslateChunkEvent>("translate:chunk", (e) => {
        const payload = e.payload;
        if (activeRequestIdRef.current !== payload.request_id) return;
        if (payload.polished_delta) {
          setPolished((prev) => prev + payload.polished_delta);
        }
        if (payload.translation_delta) {
          setTranslation((prev) => prev + payload.translation_delta);
        }
      });

      unlistenDone = await listen<TranslateDoneEvent>("translate:done", (e) => {
        const payload = e.payload;
        if (activeRequestIdRef.current !== payload.request_id) return;
        activeRequestIdRef.current = null;
        setIsStreaming(false);
        setPolished(payload.polished);
        setTranslation(payload.translation);
        setFallbackUnparsed(payload.fallback_unparsed);
        setServedModel(payload.served_model);
        setTtftMs(payload.ttft_ms);
        setTotalMs(payload.total_ms);
        setError(null);

        const meta = pendingMetaRef.current;
        pendingMetaRef.current = null;
        if (meta && (payload.translation.trim() || payload.polished.trim())) {
          const entry: HistoryItem = {
            id: payload.request_id,
            input: meta.text,
            polished: payload.polished,
            translation: payload.translation,
            sourceLang: meta.source_lang,
            targetLang: meta.target_lang,
            tone: meta.tone,
            directTranslate: meta.direct_translate,
            fallbackUnparsed: payload.fallback_unparsed,
            servedModel: payload.served_model,
            ttftMs: payload.ttft_ms,
            totalMs: payload.total_ms,
            createdAt: Date.now(),
          };
          setHistory((prev) => {
            const next = [entry, ...prev].slice(0, HISTORY_LIMIT);
            return next;
          });
          setHistoryIndex(0);
        }
      });

      unlistenError = await listen<TranslateErrorEvent>("translate:error", (e) => {
        const payload = e.payload;
        if (activeRequestIdRef.current !== payload.request_id) return;
        activeRequestIdRef.current = null;
        pendingMetaRef.current = null;
        setIsStreaming(false);
        if (!payload.cancelled) {
          setError(payload.message);
        }
      });
    })();

    listenersReadyRef.current = ready;
    void ready.catch(() => {});
    return () => {
      listenersReadyRef.current = null;
      const dispose = () => {
        unlistenChunk?.();
        unlistenDone?.();
        unlistenError?.();
      };
      void ready.then(dispose, dispose);
    };
  }, []);

  const start = useCallback(async (request: PromptRequest) => {
    setError(null);
    setPolished("");
    setTranslation("");
    setFallbackUnparsed(false);
    setServedModel(null);
    setTtftMs(null);
    setTotalMs(null);
    setIsStreaming(true);
    setHistoryIndex(-1);
    const requestId = allocateRequestId();
    activeRequestIdRef.current = requestId;
    pendingMetaRef.current = request;

    try {
      const ready = listenersReadyRef.current;
      if (!ready) throw new Error("Translation listeners are not available.");
      await ready;
      if (activeRequestIdRef.current !== requestId) return;
      await invoke<number>("start_translation", { request, requestId });
    } catch (err) {
      if (activeRequestIdRef.current !== requestId) return;
      activeRequestIdRef.current = null;
      pendingMetaRef.current = null;
      setIsStreaming(false);
      setError(typeof err === "string" ? err : String(err));
    }
  }, []);

  const cancel = useCallback(async () => {
    const requestId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    pendingMetaRef.current = null;
    setIsStreaming(false);
    if (requestId === null) return;
    try {
      await invoke<boolean>("cancel_translation", { requestId });
    } catch {
      // ignore
    }
  }, []);

  const selectHistory = useCallback(
    (idx: number): HistoryItem | null => {
      if (idx < 0 || idx >= history.length) return null;
      const item = history[idx];
      void cancel();
      setError(null);
      setPolished(item.polished);
      setTranslation(item.translation);
      setFallbackUnparsed(item.fallbackUnparsed);
      setServedModel(item.servedModel);
      setTtftMs(item.ttftMs);
      setTotalMs(item.totalMs);
      setHistoryIndex(idx);
      return item;
    },
    [cancel, history],
  );

  return {
    isStreaming,
    polished,
    translation,
    fallbackUnparsed,
    servedModel,
    ttftMs,
    totalMs,
    error,
    history,
    historyIndex,
    start,
    cancel,
    selectHistory,
  };
}
