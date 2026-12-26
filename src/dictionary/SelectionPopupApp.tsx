import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { DictionaryCard } from "../components/DictionaryCard";
import {
  type DictionaryEntry,
  type DictionaryLookupResult,
  type SelectionPopupPayload,
  speakWord,
} from "./utils";

export default function SelectionPopupApp() {
  const [payload, setPayload] = useState<SelectionPopupPayload | null>(null);
  const [isFavorite, setIsFavorite] = useState(false);
  const [copiedMsg, setCopiedMsg] = useState<string | null>(null);
  const isZh = (navigator.language || "zh-CN").toLowerCase().startsWith("zh");

  const applyPayload = useCallback((p: SelectionPopupPayload | null) => {
    setPayload(p);
    setIsFavorite(Boolean(p?.isFavorite));
  }, []);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", "dark");
    document.documentElement.style.setProperty("--accent", "#9333ea");

    const fetchLatest = () => {
      invoke<SelectionPopupPayload | null>("selection_get_payload")
        .then((p) => applyPayload(p))
        .catch(() => {});
    };

    fetchLatest();

    const unlistenPromise = listen<SelectionPopupPayload>("selection:payload", (e) => {
      applyPayload(e.payload);
    });

    const onFocus = () => fetchLatest();
    const onVisibility = () => {
      if (document.visibilityState === "visible") fetchLatest();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        invoke("selection_close_popup").catch(() => {});
      }
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("keydown", onKeyDown);
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [applyPayload]);

  const showCopied = (msg: string) => {
    setCopiedMsg(msg);
    window.setTimeout(() => setCopiedMsg(null), 1400);
  };

  const handleCopy = (text: string) => {
    navigator.clipboard
      ?.writeText(text)
      .then(() => showCopied(isZh ? "已复制" : "Copied"))
      .catch(() => {});
  };

  const handleToggleFavorite = () => {
    const entry = payload?.entry;
    if (!entry) return;
    invoke<boolean>("dictionary_toggle_favorite", {
      word: entry.word,
      phonetic: entry.phonetic,
      translation: entry.translation,
    })
      .then((fav) => setIsFavorite(fav))
      .catch(() => {});
  };

  const handleSelectWord = (word: string) => {
    invoke<DictionaryLookupResult>("dictionary_lookup", { query: word })
      .then((res) => {
        if (res.entry) {
          invoke("dictionary_record_history", {
            word: res.entry.word,
            phonetic: res.entry.phonetic,
            translation: res.entry.translation,
          }).catch(() => {});
          setPayload((prev) =>
            prev
              ? {
                  ...prev,
                  mode: "dictionary",
                  sourceText: word,
                  entry: res.entry,
                  candidates: res.candidates.slice(0, 6),
                }
              : prev
          );
          setIsFavorite(false);
        }
      })
      .catch(() => {});
  };

  const handleOpenInDictionary = () => {
    const q = payload?.entry?.word || payload?.sourceText || "";
    invoke("selection_open_in_dictionary", { query: q }).catch(() => {});
  };

  const closePopup = () => {
    invoke("selection_close_popup").catch(() => {});
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden border border-[#9d63ff]/40 bg-[#14131c] text-white shadow-2xl">
      {/* Compact draggable title strip */}
      <header
        data-tauri-drag-region
        className="flex shrink-0 items-center justify-between border-b border-white/10 bg-[#1b1926] px-3 py-1.5 text-[11px]"
      >
        <div data-tauri-drag-region className="flex items-center gap-1.5 text-white/80">
          <span className="inline-flex h-4 w-4 items-center justify-center rounded bg-[#9333ea]/30 text-[10px] font-bold text-purple-200">
            Aa
          </span>
          <span className="font-medium">
            {payload?.mode === "dictionary"
              ? isZh
                ? "离线英汉词典"
                : "Offline Dictionary"
              : payload?.mode === "translate"
                ? isZh
                  ? "划词翻译"
                  : "Quick Translate"
                : isZh
                  ? "F4 划词查词"
                  : "Selection Lookup"}
          </span>
          {payload?.provider && (
            <span className="rounded bg-white/10 px-1.5 py-0.2 font-mono text-[10px] text-purple-200">
              {payload.provider === "ecdict"
                ? payload.packType === "full"
                  ? "ECDICT 77W"
                  : "ECDICT"
                : payload.provider}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {copiedMsg && (
            <span className="rounded bg-emerald-500/20 px-1.5 py-0.5 text-[10px] text-emerald-300">
              {copiedMsg}
            </span>
          )}
          <button
            type="button"
            onClick={closePopup}
            title="Esc"
            className="flex h-5 w-5 items-center justify-center rounded text-white/60 hover:bg-white/10 hover:text-white cursor-pointer"
          >
            ✕
          </button>
        </div>
      </header>

      {/* Main scrollable body */}
      <main className="flex-1 overflow-y-auto px-3.5 py-3">
        {!payload ? (
          <div className="flex h-full items-center justify-center text-xs text-white/55">
            {isZh ? "正在查询..." : "Looking up..."}
          </div>
        ) : payload.mode === "dictionary" && payload.entry ? (
          <div className="space-y-3">
            <DictionaryCard
              entry={payload.entry}
              isZh={isZh}
              compact
              darkSurface
              isFavorite={isFavorite}
              onToggleFavorite={handleToggleFavorite}
              onSelectWord={handleSelectWord}
              onCopy={handleCopy}
              onOpenFull={handleOpenInDictionary}
            />

            {payload.candidates.length > 0 && (
              <div className="border-t border-white/10 pt-2">
                <div className="mb-1.5 text-[10px] text-white/50">
                  {isZh ? "相关词条" : "Related"}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {payload.candidates.map((cand: DictionaryEntry) => (
                    <button
                      key={cand.word}
                      type="button"
                      onClick={() => handleSelectWord(cand.word)}
                      className="rounded-md border border-white/12 bg-white/6 px-2 py-0.5 text-[11px] text-white/85 hover:border-[#9d63ff]/60 hover:bg-white/10 cursor-pointer"
                    >
                      {cand.word}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        ) : payload.mode === "translate" ? (
          <div className="space-y-2.5 text-xs">
            <div className="max-h-24 overflow-y-auto rounded-lg border border-white/10 bg-black/25 p-2 text-[11px] text-white/70 select-text whitespace-pre-wrap">
              {payload.sourceText}
            </div>
            <div className="max-h-40 overflow-y-auto rounded-lg border border-[#9d63ff]/35 bg-[#9333ea]/12 p-2.5 text-[13px] leading-relaxed text-white select-text whitespace-pre-wrap">
              {payload.translatedText}
            </div>
            <div className="flex items-center justify-between pt-0.5">
              <button
                type="button"
                onClick={() => speakWord(payload.sourceText.slice(0, 60), "us")}
                className="rounded-md border border-white/15 bg-white/8 px-2.5 py-1 text-[11px] text-white/85 hover:bg-white/15 cursor-pointer"
              >
                🔊 {isZh ? "朗读原文" : "Speak"}
              </button>
              <button
                type="button"
                onClick={() => handleCopy(payload.translatedText || "")}
                className="rounded-md bg-[#9333ea] px-3 py-1 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
              >
                {isZh ? "复制译文" : "Copy"}
              </button>
            </div>
            {payload.packType !== "full" &&
              payload.sourceText.trim().split(/\s+/).length <= 3 &&
              payload.sourceText.trim().length <= 42 && (
                <div className="flex items-center justify-between rounded-md border border-white/10 bg-white/5 px-2.5 py-1.5 text-[10.5px] text-white/65">
                  <span>
                    {isZh
                      ? "核心词库暂未收录，已走在线翻译"
                      : "Not in core pack; translated online"}
                  </span>
                  <button
                    type="button"
                    onClick={handleOpenInDictionary}
                    className="shrink-0 font-medium text-purple-300 hover:text-purple-200 hover:underline cursor-pointer"
                  >
                    {isZh ? "升级 77 万词库 →" : "Get 770K Pack →"}
                  </button>
                </div>
              )}
          </div>
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-2.5 text-center text-xs text-white/75">
            <div className="max-w-[320px] leading-relaxed">
              {payload.message || (isZh ? "未检测到选中文本" : "No selected text detected")}
            </div>
            <button
              type="button"
              onClick={handleOpenInDictionary}
              className="rounded-md bg-[#9333ea] px-3 py-1.5 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
            >
              {isZh ? "打开离线词典" : "Open Dictionary"}
            </button>
          </div>
        )}
      </main>
    </div>
  );
}
