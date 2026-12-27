import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  compactTranslationPreview,
  type DictBookmarkRecord,
  type DictionaryDownloadProgress,
  type DictionaryEntry,
  type DictionaryLookupResult,
  type DictionaryStatus,
  speakWord,
} from "../dictionary/utils";
import type { Locale } from "../i18n";
import type { TranslateConfig, TranslateResult } from "../types";
import { DictionaryCard } from "./DictionaryCard";

interface DictionaryPanelProps {
  locale: Locale;
  initialQuery?: string;
  selectionShortcut?: string | null;
  onToast: (msg: string) => void;
  onClose: () => void;
}

type AutoSpeakMode = "off" | "us" | "uk";

const AUTO_SPEAK_KEY = "litelauncher.dict.autoSpeak";
const QUICK_SAMPLES = ["serendipity", "ubiquitous", "algorithm", "hypothesis", "苹果"];

export function DictionaryPanel({
  locale,
  initialQuery = "",
  selectionShortcut,
  onToast,
  onClose,
}: DictionaryPanelProps) {
  const isZh = locale === "zh-CN";
  const [panelTab, setPanelTab] = useState<"dict" | "translate">("dict");
  const [query, setQuery] = useState(initialQuery);
  const [trSource, setTrSource] = useState("");
  const [trOutput, setTrOutput] = useState("");
  const [trProvider, setTrProvider] = useState("bing");
  const [trTargetLang, setTrTargetLang] = useState("auto");
  const [trLoading, setTrLoading] = useState(false);
  const [trError, setTrError] = useState<string | null>(null);
  const [trUsedProvider, setTrUsedProvider] = useState<string | null>(null);
  const [result, setResult] = useState<DictionaryLookupResult | null>(null);
  const [suggestions, setSuggestions] = useState<DictionaryEntry[]>([]);
  const [showSuggest, setShowSuggest] = useState(false);
  const [suggestIdx, setSuggestIdx] = useState(0);
  const [status, setStatus] = useState<DictionaryStatus | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<DictionaryDownloadProgress | null>(null);
  const [bookmarks, setBookmarks] = useState<DictBookmarkRecord[]>([]);
  const [sidebarTab, setSidebarTab] = useState<"favorites" | "history">("favorites");
  const [sidebarFilter, setSidebarFilter] = useState("");
  const [autoSpeak, setAutoSpeak] = useState<AutoSpeakMode>(() => {
    try {
      const saved = localStorage.getItem(AUTO_SPEAK_KEY);
      if (saved === "us" || saved === "uk" || saved === "off") return saved;
    } catch {}
    return "off";
  });

  const inputRef = useRef<HTMLInputElement>(null);
  const lastSpokenRef = useRef<string>("");

  const refreshStatus = useCallback(() => {
    invoke<DictionaryStatus>("dictionary_status")
      .then((st) => setStatus(st))
      .catch(() => {});
  }, []);

  const refreshBookmarks = useCallback(() => {
    invoke<DictBookmarkRecord[]>("dictionary_list_bookmarks", { limit: 300 })
      .then((list) => setBookmarks(list))
      .catch(() => {});
  }, []);

  const performLookup = useCallback(
    (raw: string, recordHistory = true) => {
      const trimmed = raw.trim();
      setShowSuggest(false);
      if (!trimmed) {
        setResult(null);
        return;
      }
      invoke<DictionaryLookupResult>("dictionary_lookup", { query: trimmed })
        .then((res) => {
          setResult(res);
          if (res.entry && recordHistory) {
            invoke("dictionary_record_history", {
              word: res.entry.word,
              phonetic: res.entry.phonetic,
              translation: res.entry.translation,
            })
              .then(() => refreshBookmarks())
              .catch(() => {});
          }
          if (res.entry && autoSpeak !== "off") {
            const key = `${autoSpeak}:${res.entry.word}`;
            if (lastSpokenRef.current !== key) {
              lastSpokenRef.current = key;
              speakWord(res.entry.word, autoSpeak).catch(() => {});
            }
          }
        })
        .catch(() => {});
    },
    [autoSpeak, refreshBookmarks]
  );

  useEffect(() => {
    refreshStatus();
    refreshBookmarks();
    invoke<TranslateConfig>("get_translate_config")
      .then((cfg) => {
        setTrProvider(cfg.provider || "bing");
        setTrTargetLang(cfg.targetLang || "auto");
      })
      .catch(() => {});
    requestAnimationFrame(() => inputRef.current?.focus());

    const unlistenPromise = listen<DictionaryDownloadProgress>(
      "dictionary:download-progress",
      (event) => {
        setDownloadProgress(event.payload);
        if (event.payload.phase === "done") {
          refreshStatus();
          onToast(event.payload.message);
          window.setTimeout(() => setDownloadProgress(null), 2200);
        } else if (event.payload.phase === "error") {
          refreshStatus();
          onToast(event.payload.message);
        }
      }
    );

    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [refreshStatus, refreshBookmarks, onToast]);

  useEffect(() => {
    if (initialQuery.trim()) {
      setQuery(initialQuery);
      performLookup(initialQuery, true);
    }
  }, [initialQuery, performLookup]);

  // Live prefix suggestions while typing
  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      setSuggestions([]);
      setShowSuggest(false);
      return;
    }
    const timer = window.setTimeout(() => {
      invoke<DictionaryEntry[]>("dictionary_suggest", { prefix: trimmed, limit: 8 })
        .then((list) => {
          setSuggestions(list);
          setSuggestIdx(0);
        })
        .catch(() => {});
    }, 65);
    return () => window.clearTimeout(timer);
  }, [query]);

  const activeEntry = result?.entry ?? null;
  const activeBookmark = useMemo(() => {
    if (!activeEntry) return null;
    return (
      bookmarks.find((b) => b.word.toLowerCase() === activeEntry.word.toLowerCase()) ?? null
    );
  }, [bookmarks, activeEntry]);

  const favoriteList = useMemo(() => {
    const f = sidebarFilter.trim().toLowerCase();
    return bookmarks.filter(
      (b) =>
        b.favorite &&
        (!f || b.word.toLowerCase().includes(f) || b.translation.toLowerCase().includes(f))
    );
  }, [bookmarks, sidebarFilter]);

  const historyList = useMemo(() => {
    const f = sidebarFilter.trim().toLowerCase();
    return bookmarks.filter(
      (b) =>
        !f || b.word.toLowerCase().includes(f) || b.translation.toLowerCase().includes(f)
    );
  }, [bookmarks, sidebarFilter]);

  const displayedSidebar = sidebarTab === "favorites" ? favoriteList : historyList;

  const cycleAutoSpeak = () => {
    const next: AutoSpeakMode =
      autoSpeak === "off" ? "us" : autoSpeak === "us" ? "uk" : "off";
    setAutoSpeak(next);
    try {
      localStorage.setItem(AUTO_SPEAK_KEY, next);
    } catch {}
  };

  const handleToggleFavorite = () => {
    if (!activeEntry) return;
    invoke<boolean>("dictionary_toggle_favorite", {
      word: activeEntry.word,
      phonetic: activeEntry.phonetic,
      translation: activeEntry.translation,
    })
      .then((fav) => {
        refreshBookmarks();
        onToast(
          fav
            ? isZh
              ? `已收藏「${activeEntry.word}」到生词本`
              : `Saved "${activeEntry.word}" to wordbook`
            : isZh
              ? `已移出生词本`
              : `Removed from wordbook`
        );
      })
      .catch(() => {});
  };

  const handleSaveNote = (note: string) => {
    if (!activeEntry) return;
    invoke("dictionary_record_history", {
      word: activeEntry.word,
      phonetic: activeEntry.phonetic,
      translation: activeEntry.translation,
    })
      .then(() =>
        invoke("dictionary_set_note", { word: activeEntry.word, note })
      )
      .then(() => refreshBookmarks())
      .catch(() => {});
  };

  const handleSelectWord = (word: string) => {
    setQuery(word);
    performLookup(word, true);
  };

  const handleDownloadFullPack = () => {
    if (status?.downloading) return;
    setDownloadProgress({
      phase: "connecting",
      percent: 0,
      downloadedMb: 0,
      totalMb: 159.1,
      message: isZh ? "正在连接 GitHub Release..." : "Connecting to GitHub Release...",
    });
    invoke<DictionaryStatus>("dictionary_download_full_pack")
      .then((st) => {
        setStatus(st);
        if (query.trim()) {
          performLookup(query, false);
        }
      })
      .catch((err) => {
        onToast(String(err));
        setDownloadProgress(null);
        refreshStatus();
      });
  };

  const handleExportWordbook = (format: "csv" | "md") => {
    const list = favoriteList.length > 0 ? favoriteList : historyList;
    if (list.length === 0) {
      onToast(isZh ? "生词本为空，暂无可导出词条" : "Wordbook is empty");
      return;
    }
    let content = "";
    if (format === "csv") {
      const esc = (s: string) => `"${(s || "").replace(/"/g, '""')}"`;
      const rows = ["word,phonetic,translation,note"];
      for (const b of list) {
        rows.push([esc(b.word), esc(b.phonetic), esc(b.translation), esc(b.note)].join(","));
      }
      content = "\uFEFF" + rows.join("\n");
    } else {
      const rows = [
        `# ${isZh ? "LiteLauncher 生词本" : "LiteLauncher Wordbook"} (${list.length})`,
        "",
      ];
      for (const b of list) {
        const ph = b.phonetic ? ` /${b.phonetic}/` : "";
        rows.push(`- **${b.word}**${ph} — ${b.translation}`);
        if (b.note) rows.push(`  - 笔记：${b.note}`);
      }
      content = rows.join("\n");
    }

    const blob = new Blob([content], {
      type: format === "csv" ? "text/csv;charset=utf-8" : "text/markdown;charset=utf-8",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = format === "csv" ? "litelauncher-wordbook-anki.csv" : "litelauncher-wordbook.md";
    a.click();
    URL.revokeObjectURL(url);
    onToast(
      isZh
        ? `已导出 ${list.length} 个词条（${format.toUpperCase()}）`
        : `Exported ${list.length} words (${format.toUpperCase()})`
    );
  };

  const handleRunTranslate = useCallback(() => {
    const clean = trSource.trim();
    if (!clean || trLoading) return;
    setTrLoading(true);
    setTrError(null);
    invoke<TranslateResult>("translate_text_direct", {
      text: clean,
      providerOverride: trProvider,
      targetLangOverride: trTargetLang,
      configOverride: null,
    })
      .then((res) => {
        setTrOutput(res.translatedText);
        setTrUsedProvider(res.provider);
      })
      .catch((err) => {
        setTrError(String(err));
      })
      .finally(() => setTrLoading(false));
  }, [trSource, trLoading, trProvider, trTargetLang]);

  const packIsFull = status?.packType === "full";
  const packDownloading = Boolean(status?.downloading || (downloadProgress && downloadProgress.phase !== "done" && downloadProgress.phase !== "error"));

  return (
    <div className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)]">
      {/* Top header */}
      <header className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] bg-[var(--surface)] px-4 py-2.5">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-[var(--accent)]/15 text-xs font-bold text-[var(--accent)]">
            Aa
          </div>
          <div className="flex items-center gap-2">
            <div className="flex items-center rounded-lg bg-[var(--surface-subtle)] p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setPanelTab("dict")}
                className={`rounded-md px-2.5 py-1 font-medium transition-colors cursor-pointer ${
                  panelTab === "dict"
                    ? "bg-[var(--accent)] text-white"
                    : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                }`}
              >
                {isZh ? "离线词典" : "Dictionary"}
              </button>
              <button
                type="button"
                onClick={() => setPanelTab("translate")}
                className={`rounded-md px-2.5 py-1 font-medium transition-colors cursor-pointer ${
                  panelTab === "translate"
                    ? "bg-[var(--accent)] text-white"
                    : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                }`}
              >
                {isZh ? "长文翻译" : "Translate"}
              </button>
            </div>
            {panelTab === "dict" && status && (
              <span
                className={`rounded-full border px-2 py-0.5 text-[10px] font-medium ${
                  packIsFull
                    ? "border-emerald-500/35 bg-emerald-500/12 text-emerald-500"
                    : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)]"
                }`}
              >
                {packIsFull
                  ? isZh
                    ? `完整词库 · ${status.wordCount.toLocaleString()} 词`
                    : `Full · ${status.wordCount.toLocaleString()}`
                  : isZh
                    ? `核心词库 · ${status.wordCount.toLocaleString()} 词`
                    : `Core · ${status.wordCount.toLocaleString()}`}
              </span>
            )}
          </div>
        </div>

        <div className="flex items-center gap-2">
          {selectionShortcut && (
            <span className="hidden sm:inline-flex items-center rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[10.5px] text-[var(--fg-muted)]">
              {isZh ? `划词热键 ${selectionShortcut}` : `Lookup: ${selectionShortcut}`}
            </span>
          )}

          <button
            type="button"
            onClick={cycleAutoSpeak}
            title={isZh ? "查词后自动朗读" : "Auto pronounce after lookup"}
            className={`rounded-md border px-2 py-1 text-[11px] transition-colors cursor-pointer ${
              autoSpeak !== "off"
                ? "border-[var(--accent)]/45 bg-[var(--accent-soft)] text-[var(--accent)]"
                : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
            }`}
          >
            🔊{" "}
            {autoSpeak === "off"
              ? isZh
                ? "自动发音: 关"
                : "Auto: Off"
              : autoSpeak === "us"
                ? isZh
                  ? "自动发音: 美音"
                  : "Auto: US"
                : isZh
                  ? "自动发音: 英音"
                  : "Auto: UK"}
          </button>

          {!packIsFull && (
            <button
              type="button"
              disabled={packDownloading}
              onClick={handleDownloadFullPack}
              className="rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 disabled:opacity-55 cursor-pointer"
            >
              {packDownloading
                ? `${downloadProgress?.percent ?? status?.downloadProgress ?? 0}%`
                : isZh
                  ? "下载 77 万完整词库"
                  : "Download 770K Pack"}
            </button>
          )}

          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
          >
            {isZh ? "返回 (Esc)" : "Back (Esc)"}
          </button>
        </div>
      </header>

      {/* Download progress banner */}
      {downloadProgress && (
        <div className="shrink-0 border-b border-[var(--border)] bg-[var(--accent-soft)]/50 px-4 py-2">
          <div className="mb-1 flex items-center justify-between text-[11px]">
            <span className="font-medium text-[var(--fg)]">{downloadProgress.message}</span>
            <span className="font-mono text-[var(--fg-muted)]">
              {downloadProgress.percent}% ({downloadProgress.downloadedMb.toFixed(1)} /{" "}
              {downloadProgress.totalMb.toFixed(1)} MB)
            </span>
          </div>
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/15">
            <div
              className="h-full bg-[var(--accent)] transition-all duration-200"
              style={{ width: `${Math.min(100, downloadProgress.percent)}%` }}
            />
          </div>
        </div>
      )}

      {/* Body: Dictionary or Long-Text Translator */}
      {panelTab === "translate" ? (
        <div className="flex min-h-0 flex-1 flex-col gap-3 p-4 overflow-hidden">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              {[
                { id: "bing", label: isZh ? "Bing 翻译 (免费)" : "Bing (Free)" },
                { id: "google", label: isZh ? "Google (免费)" : "Google (Free)" },
                { id: "deepl", label: "DeepL" },
                { id: "llm", label: isZh ? "大模型 (LLM)" : "LLM" },
                { id: "baidu", label: isZh ? "百度" : "Baidu" },
              ].map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setTrProvider(opt.id)}
                  className={`rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer ${
                    trProvider === opt.id
                      ? "border-[var(--accent)] bg-[var(--accent)] text-white"
                      : "border-[var(--border)] bg-[var(--surface)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-2">
              <select
                value={trTargetLang}
                onChange={(e) => setTrTargetLang(e.target.value)}
                className="rounded-md border border-[var(--border)] bg-[var(--surface)] px-2 py-1 text-xs focus:outline-none"
              >
                <option value="auto">{isZh ? "自动中英互译" : "Auto (ZH ⇄ EN)"}</option>
                <option value="zh">中文 (zh)</option>
                <option value="en">English (en)</option>
                <option value="ja">日本語 (ja)</option>
                <option value="ko">한국어 (ko)</option>
                <option value="fr">Français (fr)</option>
                <option value="de">Deutsch (de)</option>
              </select>
              <button
                type="button"
                disabled={trLoading || !trSource.trim()}
                onClick={handleRunTranslate}
                className="rounded-md bg-[var(--accent)] px-3.5 py-1 text-xs font-medium text-white hover:opacity-90 disabled:opacity-45 cursor-pointer"
              >
                {trLoading
                  ? isZh
                    ? "翻译中..."
                    : "Translating..."
                  : isZh
                    ? "翻译 (Ctrl+Enter)"
                    : "Translate"}
              </button>
            </div>
          </div>

          <div className="grid min-h-0 flex-1 grid-cols-2 gap-3">
            {/* Source pane */}
            <div className="flex min-h-0 flex-col rounded-xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden">
              <div className="flex items-center justify-between border-b border-[var(--border)] px-3 py-1.5 text-[11px] text-[var(--fg-muted)]">
                <span>
                  {isZh ? "原文" : "Source"} ({trSource.length})
                </span>
                <div className="flex items-center gap-1.5">
                  {trSource.trim() && (
                    <>
                      <button
                        type="button"
                        onClick={() => speakWord(trSource.slice(0, 120), "us")}
                        className="rounded px-1.5 py-0.5 hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
                      >
                        🔊 {isZh ? "朗读" : "Speak"}
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setTrSource("");
                          setTrOutput("");
                          setTrError(null);
                        }}
                        className="rounded px-1.5 py-0.5 hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
                      >
                        {isZh ? "清空" : "Clear"}
                      </button>
                    </>
                  )}
                </div>
              </div>
              <textarea
                value={trSource}
                onChange={(e) => setTrSource(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                    e.preventDefault();
                    handleRunTranslate();
                  }
                }}
                placeholder={
                  isZh
                    ? "粘贴论文段落、技术文档或任意句子，按 Ctrl+Enter 立即翻译..."
                    : "Paste paragraphs, paper abstracts, or sentences and press Ctrl+Enter..."
                }
                className="min-h-0 flex-1 resize-none bg-transparent p-3 text-[13px] leading-relaxed text-[var(--fg)] placeholder:text-[var(--fg-muted)] focus:outline-none"
              />
            </div>

            {/* Output pane */}
            <div className="flex min-h-0 flex-col rounded-xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden">
              <div className="flex items-center justify-between border-b border-[var(--border)] px-3 py-1.5 text-[11px] text-[var(--fg-muted)]">
                <div className="flex items-center gap-1.5">
                  <span>{isZh ? "译文" : "Translation"}</span>
                  {trUsedProvider && (
                    <span className="rounded bg-[var(--accent-soft)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--accent)]">
                      {trUsedProvider}
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  {trOutput && (
                    <>
                      <button
                        type="button"
                        onClick={() => {
                          setTrSource(trOutput);
                          setTrOutput("");
                        }}
                        className="rounded px-1.5 py-0.5 hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
                      >
                        ⇄ {isZh ? "回译" : "Swap"}
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          navigator.clipboard
                            ?.writeText(trOutput)
                            .then(() => onToast(isZh ? "已复制译文" : "Copied translation"))
                            .catch(() => {});
                        }}
                        className="rounded bg-[var(--accent)]/15 px-2 py-0.5 font-medium text-[var(--accent)] hover:bg-[var(--accent)]/25 cursor-pointer"
                      >
                        {isZh ? "复制译文" : "Copy"}
                      </button>
                    </>
                  )}
                </div>
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto p-3">
                {trError ? (
                  <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 p-3 text-xs text-rose-400">
                    {trError}
                  </div>
                ) : trOutput ? (
                  <div className="whitespace-pre-wrap select-text text-[13px] leading-relaxed">
                    {trOutput}
                  </div>
                ) : (
                  <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
                    {isZh
                      ? "默认使用 Microsoft Bing 免 Key 国际翻译，支持随时切换 Google / DeepL / 大模型"
                      : "Powered by zero-config Microsoft Bing, Google, DeepL, and LLMs"}
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      ) : (
        <>
          {/* Search bar */}
      <div className="relative shrink-0 border-b border-[var(--border)] bg-[var(--surface)]/70 px-4 py-2.5">
        <div className="flex items-center gap-2 rounded-lg border border-[var(--border)] bg-[var(--bg)] px-3 py-1.5 focus-within:border-[var(--accent)]">
          <svg
            className="h-4 w-4 shrink-0 text-[var(--fg-muted)]"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
          >
            <circle cx="11" cy="11" r="8" />
            <path d="m21 21-4.3-4.3" />
          </svg>
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setShowSuggest(true);
            }}
            onFocus={() => {
              if (suggestions.length > 0) setShowSuggest(true);
            }}
            onKeyDown={(e) => {
              if (showSuggest && suggestions.length > 0) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setSuggestIdx((i) => (i + 1) % suggestions.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setSuggestIdx((i) => (i - 1 + suggestions.length) % suggestions.length);
                  return;
                }
                if (e.key === "Enter") {
                  e.preventDefault();
                  const chosen = suggestions[suggestIdx];
                  if (chosen && chosen.word.toLowerCase() === query.trim().toLowerCase()) {
                    handleSelectWord(chosen.word);
                  } else {
                    performLookup(query, true);
                  }
                  return;
                }
                if (e.key === "Escape") {
                  e.stopPropagation();
                  setShowSuggest(false);
                  return;
                }
              } else if (e.key === "Enter") {
                e.preventDefault();
                performLookup(query, true);
              }
            }}
            placeholder={
              isZh
                ? "输入英文单词、变形词（如 studied）或中文反查（如 苹果）..."
                : "Type an English word, inflected form, or Chinese term..."
            }
            className="min-w-0 flex-1 bg-transparent text-sm text-[var(--fg)] placeholder:text-[var(--fg-muted)] focus:outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery("");
                setResult(null);
                setSuggestions([]);
                inputRef.current?.focus();
              }}
              className="rounded px-1.5 py-0.5 text-xs text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
            >
              ✕
            </button>
          )}
          <button
            type="button"
            onClick={() => performLookup(query, true)}
            className="rounded-md bg-[var(--accent)] px-3 py-1 text-xs font-medium text-white hover:opacity-90 cursor-pointer"
          >
            {isZh ? "查词" : "Lookup"}
          </button>
        </div>

        {/* Autocomplete dropdown */}
        {showSuggest && suggestions.length > 0 && (
          <div className="absolute left-4 right-4 top-[50px] z-30 overflow-hidden rounded-lg border border-[var(--border)] bg-[var(--surface)] shadow-xl">
            {suggestions.map((item, idx) => (
              <button
                key={item.word}
                type="button"
                onMouseEnter={() => setSuggestIdx(idx)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  handleSelectWord(item.word);
                }}
                className={`flex w-full items-center gap-3 px-3 py-1.5 text-left text-xs transition-colors cursor-pointer ${
                  idx === suggestIdx
                    ? "bg-[var(--accent-soft)] text-[var(--fg)]"
                    : "hover:bg-[var(--surface-subtle)]"
                }`}
              >
                <span className="shrink-0 font-semibold">{item.word}</span>
                {item.phonetic && (
                  <span className="shrink-0 font-mono text-[11px] text-[var(--fg-muted)]">
                    /{item.phonetic}/
                  </span>
                )}
                <span className="min-w-0 flex-1 truncate text-[11px] text-[var(--fg-muted)]">
                  {compactTranslationPreview(item.translation)}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Main 2-column content */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left: Dictionary entry view */}
        <main className="min-w-0 flex-1 overflow-y-auto px-5 py-4">
          {activeEntry ? (
            <div className="space-y-4">
              <DictionaryCard
                entry={activeEntry}
                isZh={isZh}
                isFavorite={Boolean(activeBookmark?.favorite)}
                note={activeBookmark?.note ?? ""}
                onToggleFavorite={handleToggleFavorite}
                onSaveNote={handleSaveNote}
                onSelectWord={handleSelectWord}
                onCopy={(text) => {
                  navigator.clipboard
                    ?.writeText(text)
                    .then(() => onToast(isZh ? "已复制释义" : "Copied definition"))
                    .catch(() => {});
                }}
              />

              {result && result.candidates.length > 0 && (
                <div className="border-t border-[var(--border)] pt-3">
                  <div className="mb-2 text-xs font-medium text-[var(--fg-muted)]">
                    {result.mode === "zh"
                      ? isZh
                        ? `中文反查匹配 (${result.candidates.length})`
                        : `Chinese Matches (${result.candidates.length})`
                      : isZh
                        ? "相近词条"
                        : "Related Entries"}
                  </div>
                  <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                    {result.candidates.slice(0, 10).map((cand) => (
                      <button
                        key={cand.word}
                        type="button"
                        onClick={() => handleSelectWord(cand.word)}
                        className="flex flex-col rounded-lg border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1.5 text-left transition-colors hover:border-[var(--accent)]/55 cursor-pointer"
                      >
                        <div className="flex items-baseline gap-1.5">
                          <span className="text-xs font-semibold">{cand.word}</span>
                          {cand.phonetic && (
                            <span className="font-mono text-[10px] text-[var(--fg-muted)]">
                              /{cand.phonetic}/
                            </span>
                          )}
                        </div>
                        <div className="truncate text-[11px] text-[var(--fg-muted)]">
                          {compactTranslationPreview(cand.translation)}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          ) : result ? (
            <div className="flex h-full flex-col items-center justify-center gap-3 text-center">
              <div className="text-sm font-medium">
                {isZh
                  ? `未找到「${result.query}」的词条`
                  : `No dictionary entry found for "${result.query}"`}
              </div>
              {!packIsFull && (
                <div className="max-w-sm text-xs text-[var(--fg-muted)]">
                  {isZh
                    ? "当前使用 7,110 词核心包，点击右上角「下载 77 万完整词库」即可离线覆盖绝大多数专业词汇与短语。"
                    : "Core pack has 7,110 high-frequency words. Download the 770K full offline pack above for complete coverage."}
                </div>
              )}
              {result.candidates.length > 0 && (
                <div className="flex flex-wrap justify-center gap-1.5 pt-1">
                  {result.candidates.slice(0, 8).map((c) => (
                    <button
                      key={c.word}
                      type="button"
                      onClick={() => handleSelectWord(c.word)}
                      className="rounded-md border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1 text-xs hover:border-[var(--accent)] cursor-pointer"
                    >
                      {c.word}
                    </button>
                  ))}
                </div>
              )}
            </div>
          ) : (
            <div className="flex h-full flex-col items-center justify-center gap-4 text-center">
              <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent)]/15 text-lg font-bold text-[var(--accent)]">
                Aa
              </div>
              <div className="space-y-1">
                <div className="text-base font-semibold">
                  {isZh ? "LiteLauncher Air 离线词典" : "LiteLauncher Air Offline Dictionary"}
                </div>
                <div className="max-w-md text-xs text-[var(--fg-muted)] leading-relaxed">
                  {isZh
                    ? "支持美/英真人发音与离线降级朗读、词形自动还原、考纲与柯林斯星级标注、中文反查，以及全局 F4 划词弹窗与 F1 截图单词离线词典卡。"
                    : "Supports US/UK pronunciation with offline TTS fallback, lemmatization, Oxford/Collins/exam tags, Chinese reverse lookup, F4 global lookup, and F1 screenshot word cards."}
                </div>
              </div>
              <div className="flex flex-wrap items-center justify-center gap-1.5">
                <span className="text-[11px] text-[var(--fg-muted)]">
                  {isZh ? "试试查询：" : "Try:"}
                </span>
                {QUICK_SAMPLES.map((sample) => (
                  <button
                    key={sample}
                    type="button"
                    onClick={() => handleSelectWord(sample)}
                    className="rounded-full border border-[var(--border)] bg-[var(--surface)] px-2.5 py-0.5 text-xs hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
                  >
                    {sample}
                  </button>
                ))}
              </div>
            </div>
          )}
        </main>

        {/* Right: Wordbook & History sidebar */}
        <aside className="flex w-64 shrink-0 flex-col border-l border-[var(--border)] bg-[var(--surface)]/55">
          <div className="flex shrink-0 items-center border-b border-[var(--border)] p-1.5 gap-1">
            <button
              type="button"
              onClick={() => setSidebarTab("favorites")}
              className={`flex-1 rounded-md px-2 py-1 text-xs font-medium transition-colors cursor-pointer ${
                sidebarTab === "favorites"
                  ? "bg-[var(--accent)] text-white"
                  : "text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)]"
              }`}
            >
              ★ {isZh ? "生词本" : "Saved"} ({favoriteList.length})
            </button>
            <button
              type="button"
              onClick={() => setSidebarTab("history")}
              className={`flex-1 rounded-md px-2 py-1 text-xs font-medium transition-colors cursor-pointer ${
                sidebarTab === "history"
                  ? "bg-[var(--accent)] text-white"
                  : "text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)]"
              }`}
            >
              {isZh ? "历史" : "History"} ({historyList.length})
            </button>
          </div>

          <div className="shrink-0 border-b border-[var(--border)] px-2 py-1.5">
            <input
              type="text"
              value={sidebarFilter}
              onChange={(e) => setSidebarFilter(e.target.value)}
              placeholder={isZh ? "筛选生词/历史..." : "Filter words..."}
              className="w-full rounded-md border border-[var(--border)] bg-[var(--bg)] px-2 py-1 text-[11px] focus:border-[var(--accent)] focus:outline-none"
            />
          </div>

          <div className="flex-1 overflow-y-auto p-1.5 space-y-1">
            {displayedSidebar.length === 0 ? (
              <div className="py-10 text-center text-[11px] text-[var(--fg-muted)]">
                {sidebarTab === "favorites"
                  ? isZh
                    ? "点击词条右上角 ☆ 收藏生词"
                    : "Click ☆ on a word to save it"
                  : isZh
                    ? "暂无查词历史"
                    : "No lookup history yet"}
              </div>
            ) : (
              displayedSidebar.map((item) => {
                const isSelected =
                  activeEntry?.word.toLowerCase() === item.word.toLowerCase();
                return (
                  <div
                    key={item.word}
                    onClick={() => handleSelectWord(item.word)}
                    className={`group flex items-start justify-between gap-1.5 rounded-lg border px-2 py-1.5 cursor-pointer transition-colors ${
                      isSelected
                        ? "border-[var(--accent)]/45 bg-[var(--accent-soft)]"
                        : "border-transparent hover:border-[var(--border)] hover:bg-[var(--surface)]"
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1">
                        <span className="truncate text-xs font-semibold">{item.word}</span>
                        {item.favorite && (
                          <span className="text-[10px] text-amber-400">★</span>
                        )}
                      </div>
                      <div className="truncate text-[10.5px] text-[var(--fg-muted)]">
                        {item.translation}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        invoke("dictionary_remove_bookmark", { word: item.word })
                          .then(() => refreshBookmarks())
                          .catch(() => {});
                      }}
                      title={isZh ? "删除" : "Delete"}
                      className="opacity-0 group-hover:opacity-100 rounded px-1 text-[11px] text-[var(--fg-muted)] hover:text-red-400 cursor-pointer"
                    >
                      ✕
                    </button>
                  </div>
                );
              })
            )}
          </div>

          {/* Export footer */}
          <div className="flex shrink-0 items-center justify-between gap-1 border-t border-[var(--border)] px-2 py-1.5 text-[10.5px]">
            <span className="text-[var(--fg-muted)]">{isZh ? "导出" : "Export"}</span>
            <div className="flex gap-1">
              <button
                type="button"
                onClick={() => handleExportWordbook("csv")}
                className="rounded border border-[var(--border)] bg-[var(--bg)] px-2 py-0.5 text-[var(--fg-muted)] hover:border-[var(--accent)] hover:text-[var(--fg)] cursor-pointer"
              >
                CSV (Anki)
              </button>
              <button
                type="button"
                onClick={() => handleExportWordbook("md")}
                className="rounded border border-[var(--border)] bg-[var(--bg)] px-2 py-0.5 text-[var(--fg-muted)] hover:border-[var(--accent)] hover:text-[var(--fg)] cursor-pointer"
              >
                Markdown
              </button>
            </div>
          </div>
        </aside>
      </div>
        </>
      )}
    </div>
  );
}
