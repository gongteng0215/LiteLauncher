import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Locale } from "../i18n";
import type { ClipboardEntry, ClipboardStatus } from "../types";

interface ClipboardPanelProps {
  locale: Locale;
  clipboardShortcut?: string | null;
  onToast: (msg: string) => void;
  onClose: () => void;
}

type FilterKind = "all" | "text" | "image" | "url" | "code" | "color" | "pinned";

function formatRelativeTime(ms: number, isZh: boolean): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diffSec < 60) return isZh ? "刚刚" : "Just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return isZh ? `${mins} 分钟前` : `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return isZh ? `${hrs} 小时前` : `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days < 7) return isZh ? `${days} 天前` : `${days}d ago`;
  return new Date(ms).toLocaleDateString();
}

function kindBadge(kind: string, isZh: boolean): { label: string; cls: string } {
  switch (kind) {
    case "image":
      return {
        label: isZh ? "图片" : "Image",
        cls: "bg-fuchsia-500/14 text-fuchsia-500 border-fuchsia-500/30",
      };
    case "url":
      return {
        label: isZh ? "链接" : "URL",
        cls: "bg-sky-500/14 text-sky-500 border-sky-500/30",
      };
    case "code":
      return {
        label: isZh ? "代码" : "Code",
        cls: "bg-emerald-500/14 text-emerald-500 border-emerald-500/30",
      };
    case "color":
      return {
        label: isZh ? "色值" : "Color",
        cls: "bg-amber-500/14 text-amber-500 border-amber-500/30",
      };
    default:
      return {
        label: isZh ? "文本" : "Text",
        cls: "bg-slate-500/14 text-[var(--fg-muted)] border-[var(--border)]",
      };
  }
}

export function ClipboardPanel({
  locale,
  clipboardShortcut,
  onToast,
  onClose,
}: ClipboardPanelProps) {
  const isZh = locale === "zh-CN";
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<FilterKind>("all");
  const [items, setItems] = useState<ClipboardEntry[]>([]);
  const [status, setStatus] = useState<ClipboardStatus | null>(null);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const loadData = useCallback(() => {
    const pinnedOnly = filter === "pinned";
    const kind = filter === "all" || filter === "pinned" ? "all" : filter;
    invoke<ClipboardEntry[]>("clipboard_list", {
      query: query.trim() || null,
      kind,
      pinnedOnly,
      limit: 160,
    })
      .then((list) => {
        setItems(list);
        setSelectedIdx((idx) => (list.length === 0 ? 0 : Math.min(idx, list.length - 1)));
      })
      .catch(() => {});

    invoke<ClipboardStatus>("clipboard_get_status")
      .then((st) => setStatus(st))
      .catch(() => {});
  }, [query, filter]);

  useEffect(() => {
    loadData();
  }, [loadData]);

  useEffect(() => {
    requestAnimationFrame(() => inputRef.current?.focus());
    const unlistenPromise = listen("clipboard:updated", () => {
      loadData();
    });
    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [loadData]);

  const clampedIdx = items.length === 0 ? 0 : Math.min(selectedIdx, items.length - 1);
  const selectedItem = items[clampedIdx] ?? null;

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-clip-idx="${clampedIdx}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [clampedIdx]);

  const handleCopy = useCallback(
    (entry: ClipboardEntry, pasteAfter: boolean) => {
      invoke("clipboard_copy", { id: entry.id, pasteAfter })
        .then(() => {
          if (!pasteAfter) {
            onToast(isZh ? "已复制到剪贴板" : "Copied to clipboard");
            loadData();
          }
        })
        .catch((err) => onToast(String(err)));
    },
    [isZh, loadData, onToast]
  );

  const handleTogglePin = useCallback(
    (entry: ClipboardEntry) => {
      invoke<boolean>("clipboard_toggle_pin", { id: entry.id })
        .then((pinned) => {
          onToast(
            pinned
              ? isZh
                ? "已置顶（清理时保留）"
                : "Pinned"
              : isZh
                ? "已取消置顶"
                : "Unpinned"
          );
          loadData();
        })
        .catch((err) => onToast(String(err)));
    },
    [isZh, loadData, onToast]
  );

  const handleDelete = useCallback(
    (entry: ClipboardEntry) => {
      invoke("clipboard_delete", { id: entry.id })
        .then(() => loadData())
        .catch((err) => onToast(String(err)));
    },
    [loadData, onToast]
  );

  const handleClearUnpinned = () => {
    invoke<number>("clipboard_clear", { keepPinned: true })
      .then(() => {
        onToast(isZh ? "已清空未置顶剪贴板记录" : "Cleared unpinned history");
        loadData();
      })
      .catch((err) => onToast(String(err)));
  };

  const handleTogglePaused = () => {
    const next = !(status?.paused ?? false);
    invoke("clipboard_set_paused", { paused: next })
      .then(() => {
        setStatus((prev) => (prev ? { ...prev, paused: next } : prev));
        onToast(
          next
            ? isZh
              ? "已暂停剪贴板采集"
              : "Clipboard capture paused"
            : isZh
              ? "已恢复剪贴板采集"
              : "Clipboard capture resumed"
        );
      })
      .catch(() => {});
  };

  const filterTabs: { id: FilterKind; label: string }[] = useMemo(
    () => [
      { id: "all", label: isZh ? "全部" : "All" },
      { id: "pinned", label: isZh ? "★ 置顶" : "★ Pinned" },
      { id: "text", label: isZh ? "文本" : "Text" },
      { id: "code", label: isZh ? "代码" : "Code" },
      { id: "url", label: isZh ? "链接" : "URL" },
      { id: "image", label: isZh ? "图片" : "Image" },
      { id: "color", label: isZh ? "色值" : "Color" },
    ],
    [isZh]
  );

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (items.length > 0) setSelectedIdx((i) => (i + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (items.length > 0) setSelectedIdx((i) => (i - 1 + items.length) % items.length);
    } else if (e.key === "Enter" && selectedItem) {
      e.preventDefault();
      // Enter pastes back directly into previous window; Shift+Enter copies only.
      handleCopy(selectedItem, !e.shiftKey);
    } else if (e.key === "Delete" && selectedItem && document.activeElement !== inputRef.current) {
      e.preventDefault();
      handleDelete(selectedItem);
    }
  };

  return (
    <div
      className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)]"
      onKeyDown={handleKeyDown}
    >
      {/* Header */}
      <header className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] bg-[var(--surface)] px-4 py-2.5">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-[var(--accent)]/15 text-[var(--accent)]">
            <svg
              className="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <rect x="8" y="2" width="8" height="4" rx="1" />
              <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
            </svg>
          </div>
          <div className="flex items-center gap-2">
            <h1 className="text-sm font-semibold">
              {isZh ? "剪贴板历史工作台" : "Clipboard History"}
            </h1>
            <span className="rounded-full border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-0.5 text-[10px] text-[var(--fg-muted)]">
              {status ? `${status.totalCount} ${isZh ? "条" : "items"}` : `${items.length}`}
            </span>
            {clipboardShortcut && (
              <span className="hidden sm:inline-flex rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--fg-muted)]">
                {clipboardShortcut}
              </span>
            )}
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={handleTogglePaused}
            className={`rounded-md border px-2 py-1 text-[11px] transition-colors cursor-pointer ${
              status?.paused
                ? "border-amber-500/40 bg-amber-500/15 text-amber-500"
                : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
            }`}
          >
            {status?.paused
              ? isZh
                ? "已暂停采集"
                : "Paused"
              : isZh
                ? "采集中"
                : "Recording"}
          </button>

          <button
            type="button"
            onClick={handleClearUnpinned}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] text-[var(--fg-muted)] hover:border-[var(--danger)] hover:text-[var(--danger)] cursor-pointer"
          >
            {isZh ? "清空历史" : "Clear"}
          </button>

          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
          >
            {isZh ? "返回 (Esc)" : "Back (Esc)"}
          </button>
        </div>
      </header>

      {/* Search & Category Filter */}
      <div className="shrink-0 space-y-2 border-b border-[var(--border)] bg-[var(--surface)]/70 px-4 py-2.5">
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
            onChange={(e) => setQuery(e.target.value)}
            placeholder={
              isZh
                ? "搜索剪贴板历史...（Enter 直接粘贴回上一窗口，Shift+Enter 仅复制）"
                : "Search clipboard... (Enter to paste back, Shift+Enter to copy)"
            }
            className="min-w-0 flex-1 bg-transparent text-xs text-[var(--fg)] placeholder:text-[var(--fg-muted)] focus:outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              className="rounded px-1.5 py-0.5 text-xs text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
            >
              ✕
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1">
          {filterTabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => {
                setFilter(tab.id);
                setSelectedIdx(0);
              }}
              className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer ${
                filter === tab.id
                  ? "bg-[var(--accent)] text-white"
                  : "bg-[var(--surface-subtle)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {/* Split List + Detail Preview */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left: History List */}
        <div
          ref={listRef}
          className="w-[46%] shrink-0 overflow-y-auto border-r border-[var(--border)] p-2 space-y-1"
        >
          {items.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center gap-1.5 px-4 text-center text-xs text-[var(--fg-muted)]">
              <div>
                {query
                  ? isZh
                    ? "没有匹配的剪贴板记录"
                    : "No matching clipboard entries"
                  : isZh
                    ? "还没有剪贴板记录"
                    : "Clipboard history is empty"}
              </div>
              <div className="text-[11px] opacity-75">
                {isZh
                  ? "复制任意文本、链接、代码或截图后会自动收录到这里"
                  : "Copy any text, URL, code, or image to see it here"}
              </div>
            </div>
          ) : (
            items.map((item, idx) => {
              const active = idx === clampedIdx;
              const badge = kindBadge(item.kind, isZh);
              return (
                <div
                  key={item.id}
                  data-clip-idx={idx}
                  onClick={() => setSelectedIdx(idx)}
                  onDoubleClick={() => handleCopy(item, true)}
                  className={`group flex items-start gap-2 rounded-lg border px-2.5 py-2 cursor-pointer transition-colors ${
                    active
                      ? "border-[var(--accent)]/50 bg-[var(--accent-soft)]"
                      : "border-transparent hover:border-[var(--border)] hover:bg-[var(--surface)]"
                  }`}
                >
                  {item.kind === "image" && item.thumbnailDataUrl ? (
                    <img
                      src={item.thumbnailDataUrl}
                      alt=""
                      className="h-10 w-10 shrink-0 rounded border border-[var(--border)] bg-black/20 object-cover"
                    />
                  ) : item.kind === "color" ? (
                    <span
                      className="mt-0.5 h-5 w-5 shrink-0 rounded border border-white/25 shadow-xs"
                      style={{ backgroundColor: item.content.trim() }}
                    />
                  ) : null}

                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="line-clamp-2 break-all text-xs leading-snug">
                      {item.preview || item.content}
                    </div>
                    <div className="flex items-center gap-1.5 text-[10px] text-[var(--fg-muted)]">
                      <span
                        className={`rounded border px-1 py-0.2 font-medium ${badge.cls}`}
                      >
                        {badge.label}
                      </span>
                      {item.pinned && <span className="text-amber-400">★</span>}
                      <span>{formatRelativeTime(item.updatedAt, isZh)}</span>
                      {item.kind !== "image" && item.charCount > 0 && (
                        <span>
                          · {item.charCount} {isZh ? "字" : "ch"}
                        </span>
                      )}
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </div>

        {/* Right: Detail Preview & Actions */}
        <div className="flex min-w-0 flex-1 flex-col bg-[var(--surface)]/45">
          {selectedItem ? (
            <>
              <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] px-3.5 py-2">
                <div className="flex items-center gap-2 text-[11px] text-[var(--fg-muted)]">
                  <span
                    className={`rounded border px-1.5 py-0.5 font-medium ${
                      kindBadge(selectedItem.kind, isZh).cls
                    }`}
                  >
                    {kindBadge(selectedItem.kind, isZh).label}
                  </span>
                  <span>{new Date(selectedItem.updatedAt).toLocaleString()}</span>
                  {selectedItem.kind === "image" ? (
                    <span className="font-mono">
                      {selectedItem.imageWidth}×{selectedItem.imageHeight}
                    </span>
                  ) : (
                    <span>
                      {selectedItem.charCount} {isZh ? "字符" : "chars"}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => handleTogglePin(selectedItem)}
                    title={selectedItem.pinned ? (isZh ? "取消置顶" : "Unpin") : isZh ? "置顶" : "Pin"}
                    className={`rounded-md border px-2 py-1 text-[11px] cursor-pointer ${
                      selectedItem.pinned
                        ? "border-amber-400/50 bg-amber-500/15 text-amber-400"
                        : "border-[var(--border)] bg-[var(--bg)] text-[var(--fg-muted)] hover:text-amber-400"
                    }`}
                  >
                    {selectedItem.pinned ? "★" : "☆"}
                  </button>
                  <button
                    type="button"
                    onClick={() => handleDelete(selectedItem)}
                    title={isZh ? "删除" : "Delete"}
                    className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2 py-1 text-[11px] text-[var(--fg-muted)] hover:border-[var(--danger)] hover:text-[var(--danger)] cursor-pointer"
                  >
                    {isZh ? "删除" : "Del"}
                  </button>
                </div>
              </div>

              <div className="flex-1 overflow-auto p-3.5">
                {selectedItem.kind === "image" ? (
                  selectedItem.thumbnailDataUrl ? (
                    <div className="flex h-full items-center justify-center rounded-lg border border-[var(--border)] bg-black/20 p-2">
                      <img
                        src={selectedItem.thumbnailDataUrl}
                        alt=""
                        className="max-h-full max-w-full rounded object-contain shadow"
                      />
                    </div>
                  ) : (
                    <div className="py-10 text-center text-xs text-[var(--fg-muted)]">
                      {isZh ? "图片文件已不存在" : "Image file unavailable"}
                    </div>
                  )
                ) : selectedItem.kind === "color" ? (
                  <div className="space-y-3">
                    <div
                      className="h-24 w-full rounded-xl border border-white/20 shadow-inner"
                      style={{ backgroundColor: selectedItem.content.trim() }}
                    />
                    <div className="rounded-lg border border-[var(--border)] bg-[var(--bg)] p-3 font-mono text-sm select-text">
                      {selectedItem.content}
                    </div>
                  </div>
                ) : (
                  <pre
                    className={`whitespace-pre-wrap break-words select-text text-xs leading-relaxed ${
                      selectedItem.kind === "code" ? "font-mono text-[11.5px]" : "font-sans"
                    }`}
                  >
                    {selectedItem.content}
                  </pre>
                )}
              </div>

              <div className="flex shrink-0 items-center justify-between gap-2 border-t border-[var(--border)] px-3.5 py-2 text-[11px]">
                <span className="text-[var(--fg-muted)]">
                  {isZh ? "双击列表项或按 Enter 直接回填粘贴" : "Double-click or Enter to paste"}
                </span>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleCopy(selectedItem, false)}
                    className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1 font-medium hover:border-[var(--accent)] cursor-pointer"
                  >
                    {isZh ? "仅复制" : "Copy"}
                  </button>
                  <button
                    type="button"
                    onClick={() => handleCopy(selectedItem, true)}
                    className="rounded-md bg-[var(--accent)] px-3 py-1 font-medium text-white hover:opacity-90 cursor-pointer"
                  >
                    {isZh ? "粘贴回原窗口 (Enter)" : "Paste (Enter)"}
                  </button>
                </div>
              </div>
            </>
          ) : (
            <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
              {isZh ? "选择左侧条目查看详情" : "Select an entry to preview"}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
