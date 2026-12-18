import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ActionPanel, buildActionsForItem } from "./components/ActionPanel";
import {
  getMessages,
  interpolate,
  type Locale,
  lookupKey,
  normalizeLocale,
} from "./i18n";
import type {
  ActionKind,
  ExecuteResponse,
  HomeData,
  LaunchItem,
  SearchResponse,
  ShellState,
} from "./types";

function ItemGlyph({ item }: { item: LaunchItem }) {
  if (item.providerId === "calculator") {
    return <span className="font-mono text-xs font-bold">=</span>;
  }
  const letter = (item.title.trim()[0] ?? "?").toUpperCase();
  return <span className="text-xs font-semibold">{letter}</span>;
}

export default function App() {
  const [locale, setLocale] = useState<Locale>(() => normalizeLocale(navigator.language));
  const [shortcut, setShortcut] = useState<string | null>("Ctrl+Space");
  const [query, setQuery] = useState("");
  const [home, setHome] = useState<HomeData>({
    pinned: [],
    recent: [],
    totalIndexed: 0,
    indexing: false,
  });
  const [results, setResults] = useState<LaunchItem[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [actionsOpen, setActionsOpen] = useState(false);
  const [actionIndex, setActionIndex] = useState(0);
  const [toast, setToast] = useState<string | null>(null);

  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const requestIdRef = useRef(0);
  const toastTimerRef = useRef<number | null>(null);

  const t = getMessages(locale);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => setToast(null), 2200);
  }, []);

  const refreshHome = useCallback(() => {
    invoke<HomeData>("get_home_data")
      .then((data) => setHome(data))
      .catch(() => {});
  }, []);

  const runSearch = useCallback((rawQuery: string) => {
    const nextId = ++requestIdRef.current;
    if (!rawQuery.trim()) {
      invoke("cancel_search", { nextId }).catch(() => {});
      setResults([]);
      setSelectedIndex(0);
      return;
    }
    invoke<SearchResponse>("search_items", {
      query: rawQuery,
      requestId: nextId,
      limit: 30,
    })
      .then((res) => {
        if (res.cancelled || res.requestId !== requestIdRef.current) return;
        setResults(res.items);
        setSelectedIndex(0);
        setHome((prev) => ({ ...prev, totalIndexed: res.totalIndexed }));
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  useEffect(() => {
    let active = true;
    invoke<ShellState>("get_shell_state")
      .then((state) => {
        if (!active) return;
        setLocale(normalizeLocale(state.locale));
        setShortcut(state.shortcut);
        setHome((prev) => ({
          ...prev,
          totalIndexed: state.totalIndexed,
          indexing: state.indexing,
        }));
      })
      .catch(() => {});
    refreshHome();

    const unlistenPromises = [
      listen("launcher:shown", () => {
        refreshHome();
        requestAnimationFrame(() => inputRef.current?.focus());
      }),
      listen("launcher:hidden", () => {
        setActionsOpen(false);
        setQuery("");
        setResults([]);
        setSelectedIndex(0);
      }),
      listen<string>("locale:changed", (event) => {
        setLocale(normalizeLocale(event.payload));
        refreshHome();
      }),
      listen<number>("launcher:catalog-updated", (event) => {
        setHome((prev) => ({ ...prev, totalIndexed: event.payload, indexing: false }));
        refreshHome();
      }),
      listen("launcher:home-updated", () => {
        refreshHome();
      }),
    ];

    inputRef.current?.focus();

    return () => {
      active = false;
      for (const promise of unlistenPromises) {
        promise.then((unlisten) => unlisten()).catch(() => {});
      }
    };
  }, [refreshHome]);

  // Re-run search whenever query or locale changes.
  useEffect(() => {
    runSearch(query);
  }, [query, locale, runSearch]);

  const isSearching = query.trim().length > 0;
  const visibleItems = useMemo(
    () => (isSearching ? results : [...home.pinned, ...home.recent]),
    [isSearching, results, home.pinned, home.recent]
  );

  const clampedIndex =
    visibleItems.length === 0 ? 0 : Math.min(selectedIndex, visibleItems.length - 1);
  const selectedItem = visibleItems[clampedIndex] ?? null;
  const currentActions = useMemo(
    () => (selectedItem ? buildActionsForItem(selectedItem, t) : []),
    [selectedItem, t]
  );

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-idx="${clampedIndex}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [clampedIndex]);

  const hideWindow = useCallback(() => {
    setActionsOpen(false);
    invoke("hide_window").catch(() => {});
  }, []);

  const triggerAction = useCallback(
    (item: LaunchItem, kind: ActionKind) => {
      setActionsOpen(false);
      invoke<ExecuteResponse>("execute_action", {
        item,
        action: kind,
        query: query.trim() || null,
      })
        .then((res) => {
          if (res.messageKey) {
            const label = lookupKey(t, res.messageKey);
            showToast(res.messageDetail ? `${label}: ${res.messageDetail}` : label);
          }
          if (!res.hide) {
            if (isSearching) runSearch(query);
            refreshHome();
          }
        })
        .catch((err) => {
          showToast(`${t.toast.actionFailed}: ${String(err)}`);
        });
    },
    [isSearching, query, refreshHome, runSearch, showToast, t]
  );

  const executePrimary = useCallback(
    (item: LaunchItem) => {
      const kind: ActionKind = item.copyValue !== null ? "copy_value" : "open";
      triggerAction(item, kind);
    },
    [triggerAction]
  );

  const toggleLocale = () => {
    const next: Locale = locale === "zh-CN" ? "en-US" : "zh-CN";
    setLocale(next);
    invoke("set_locale", { locale: next }).catch(() => {});
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (actionsOpen) {
      if (e.key === "Escape" || (e.ctrlKey && e.key.toLowerCase() === "k")) {
        e.preventDefault();
        setActionsOpen(false);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setActionIndex((i) => (currentActions.length ? (i + 1) % currentActions.length : 0));
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setActionIndex((i) =>
          currentActions.length ? (i - 1 + currentActions.length) % currentActions.length : 0
        );
      } else if (e.key === "Enter" && selectedItem && currentActions[actionIndex]) {
        e.preventDefault();
        triggerAction(selectedItem, currentActions[actionIndex].kind);
      }
      return;
    }

    if (e.ctrlKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (selectedItem && currentActions.length > 0) {
        setActionIndex(0);
        setActionsOpen(true);
      }
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (visibleItems.length > 0) {
        setSelectedIndex((i) => (i + 1) % visibleItems.length);
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (visibleItems.length > 0) {
        setSelectedIndex((i) => (i - 1 + visibleItems.length) % visibleItems.length);
      }
    } else if (e.key === "Enter" && selectedItem) {
      e.preventDefault();
      executePrimary(selectedItem);
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (query) {
        setQuery("");
      } else {
        hideWindow();
      }
    }
  };

  const renderRow = (item: LaunchItem, flatIdx: number) => {
    const active = flatIdx === clampedIndex;
    const typeLabel = t.types[item.itemType] ?? item.itemType;
    return (
      <button
        key={`${item.providerId}:${item.id}:${flatIdx}`}
        data-idx={flatIdx}
        type="button"
        onMouseEnter={() => setSelectedIndex(flatIdx)}
        onClick={() => executePrimary(item)}
        onContextMenu={(e) => {
          e.preventDefault();
          setSelectedIndex(flatIdx);
          setActionIndex(0);
          setActionsOpen(true);
        }}
        className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left transition-colors cursor-pointer ${
          active
            ? "bg-[var(--accent-soft)] text-[var(--fg)]"
            : "text-[var(--fg)] hover:bg-[var(--surface-subtle)]"
        }`}
      >
        <div
          className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border ${
            active
              ? "border-[var(--accent)]/30 bg-[var(--accent)] text-white"
              : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)]"
          }`}
        >
          <ItemGlyph item={item} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-sm font-medium">{item.title}</span>
            {item.pinned && (
              <span className="shrink-0 text-[11px] text-[var(--accent)]" aria-hidden="true">
                ★
              </span>
            )}
          </div>
          <div className="truncate text-xs text-[var(--fg-muted)]">{item.subtitle}</div>
        </div>
        <span className="shrink-0 rounded border border-[var(--border)] bg-[var(--surface)] px-1.5 py-0.5 text-[11px] text-[var(--fg-muted)]">
          {typeLabel}
        </span>
      </button>
    );
  };

  return (
    <div
      className="flex h-full flex-col border border-[var(--border)] bg-[var(--bg)] text-[var(--fg)]"
      onKeyDown={handleKeyDown}
    >
      {/* Search header */}
      <header className="flex items-center gap-2.5 border-b border-[var(--border)] bg-[var(--surface)] px-4 py-3">
        <svg
          data-tauri-drag-region
          className="h-4.5 w-4.5 shrink-0 cursor-grab text-[var(--fg-muted)]"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <circle cx="11" cy="11" r="8" />
          <path d="m21 21-4.3-4.3" />
        </svg>

        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => {
            setActionsOpen(false);
            setQuery(e.target.value);
          }}
          placeholder={t.search.placeholder}
          className="min-w-0 flex-1 bg-transparent text-[15px] text-[var(--fg)] placeholder:text-[var(--fg-muted)] focus:outline-none"
        />

        {query && (
          <button
            type="button"
            onClick={() => {
              setQuery("");
              inputRef.current?.focus();
            }}
            className="rounded px-2 py-1 text-xs text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
          >
            {t.search.clear}
          </button>
        )}

        <div data-tauri-drag-region className="h-5 w-2 shrink-0" />

        <button
          type="button"
          onClick={toggleLocale}
          title={t.header.switchLanguage}
          className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs font-medium text-[var(--fg)] hover:opacity-85 cursor-pointer"
        >
          {locale === "zh-CN" ? "EN" : "中文"}
        </button>

        <button
          type="button"
          onClick={hideWindow}
          title={t.header.hideWindow}
          aria-label={t.header.hideWindow}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M18 6 6 18M6 6l12 12" />
          </svg>
        </button>
      </header>

      {/* Main list / home */}
      <main ref={listRef} className="flex-1 overflow-y-auto px-2.5 py-2">
        {isSearching ? (
          results.length > 0 ? (
            <div className="space-y-0.5">{results.map((item, idx) => renderRow(item, idx))}</div>
          ) : (
            <div className="flex h-full flex-col items-center justify-center gap-1 text-center">
              <div className="text-sm font-medium text-[var(--fg)]">{t.search.noResults}</div>
              <div className="text-xs text-[var(--fg-muted)]">{t.search.noResultsHint}</div>
            </div>
          )
        ) : home.pinned.length > 0 || home.recent.length > 0 ? (
          <div className="space-y-3">
            {home.pinned.length > 0 && (
              <section>
                <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                  {t.home.pinned}
                </div>
                <div className="space-y-0.5">
                  {home.pinned.map((item, idx) => renderRow(item, idx))}
                </div>
              </section>
            )}
            {home.recent.length > 0 && (
              <section>
                <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                  {t.home.recent}
                </div>
                <div className="space-y-0.5">
                  {home.recent.map((item, idx) => renderRow(item, home.pinned.length + idx))}
                </div>
              </section>
            )}
          </div>
        ) : (
          <div className="flex h-full flex-col items-center justify-center px-6">
            <div className="w-full max-w-md space-y-3 rounded-xl border border-[var(--border)] bg-[var(--surface)] p-5">
              <div>
                <h2 className="text-sm font-semibold">{t.home.emptyTitle}</h2>
                <p className="mt-0.5 text-xs text-[var(--fg-muted)]">{t.home.emptySubtitle}</p>
              </div>
              <ul className="space-y-1.5 text-xs text-[var(--fg)]">
                <li>• {t.home.tipCalc}</li>
                <li>• {t.home.tipWeb}</li>
                <li>• {t.home.tipScope}</li>
                <li>• {t.home.tipActions}</li>
              </ul>
            </div>
          </div>
        )}
      </main>

      {/* Footer */}
      <footer
        data-tauri-drag-region
        className="flex items-center justify-between border-t border-[var(--border)] bg-[var(--surface)] px-4 py-2 text-xs text-[var(--fg-muted)]"
      >
        <div className="flex items-center gap-2.5">
          <span>
            {home.indexing
              ? t.footer.indexing
              : interpolate(t.footer.indexed, { count: home.totalIndexed })}
          </span>
          <button
            type="button"
            disabled={home.indexing}
            onClick={() => {
              setHome((prev) => ({ ...prev, indexing: true }));
              invoke<ExecuteResponse>("rebuild_index")
                .then((res) => {
                  if (res.messageKey) showToast(lookupKey(t, res.messageKey));
                })
                .catch(() => {});
            }}
            className="text-xs text-[var(--accent)] hover:underline disabled:opacity-45 cursor-pointer"
          >
            {t.footer.reindex}
          </button>
        </div>

        <div className="flex items-center gap-3 shrink-0">
          {selectedItem && (
            <button
              type="button"
              onClick={() => {
                setActionIndex(0);
                setActionsOpen((v) => !v);
              }}
              className="flex items-center gap-1 hover:text-[var(--fg)] cursor-pointer"
            >
              <kbd className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--fg)]">
                Ctrl+K
              </kbd>
              <span>{t.footer.actionsHint}</span>
            </button>
          )}
          {shortcut && (
            <kbd className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--fg)]">
              {shortcut}
            </kbd>
          )}
          <span>Esc {t.footer.escHint}</span>
        </div>
      </footer>

      {actionsOpen && selectedItem && (
        <ActionPanel
          item={selectedItem}
          actions={currentActions}
          selectedIndex={actionIndex}
          title={t.actions.title}
          onHover={setActionIndex}
          onSelect={(kind) => triggerAction(selectedItem, kind)}
          onClose={() => {
            setActionsOpen(false);
            inputRef.current?.focus();
          }}
        />
      )}

      {toast && (
        <div className="pointer-events-none fixed bottom-12 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
          {toast}
        </div>
      )}
    </div>
  );
}
