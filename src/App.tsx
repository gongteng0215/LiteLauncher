import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ActionPanel, buildActionsForItem } from "./components/ActionPanel";
import { ClipboardPanel } from "./components/ClipboardPanel";
import { DictionaryPanel } from "./components/DictionaryPanel";
import { PluginMarketplace } from "./components/PluginMarketplace";
import { PluginRunner } from "./components/PluginRunner";
import { SettingsPanel } from "./components/SettingsPanel";
import {
  getMessages,
  interpolate,
  type Locale,
  lookupKey,
  normalizeLocale,
} from "./i18n";
import type {
  ActionKind,
  AppSettings,
  ExecuteResponse,
  HomeData,
  LaunchItem,
  SearchResponse,
  ShellState,
} from "./types";

const DEFAULT_SETTINGS: AppSettings = {
  locale: "zh-CN",
  theme: "system",
  accent: "#9333ea",
  resultLimit: 30,
  recentLimit: 12,
  enableEverything: true,
  enableWindowSwitch: true,
  scanPortableProgramFiles: true,
  customScanDirs: [],
  disabledPlugins: [],
  autostart: false,
};

const DEFAULT_PINNED_VISIBLE = 20;
const DEFAULT_RECENT_VISIBLE = 8;

function ItemIcon({
  item,
  iconUrl,
  active,
  compact = false,
}: {
  item: LaunchItem;
  iconUrl?: string;
  active: boolean;
  compact?: boolean;
}) {
  const boxCls = compact ? "h-6 w-6 rounded-md" : "h-8 w-8 rounded-lg";
  const imgCls = compact ? "h-4 w-4" : "h-5 w-5";
  if (iconUrl) {
    return (
      <div className={`flex ${boxCls} shrink-0 items-center justify-center bg-[var(--surface-subtle)]/70`}>
        <img src={iconUrl} alt="" className={`${imgCls} object-contain`} draggable={false} />
      </div>
    );
  }
  const glyph =
    item.providerId === "calculator"
      ? "="
      : item.providerId === "dictionary"
        ? "Aa"
        : (item.title.trim()[0] ?? "?").toUpperCase();
  return (
    <div
      className={`flex ${boxCls} shrink-0 items-center justify-center border ${
        active
          ? "border-[var(--accent)]/30 bg-[var(--accent)] text-white"
          : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)]"
      }`}
    >
      <span className={item.providerId === "calculator" ? "font-mono text-xs font-bold" : "text-xs font-semibold"}>
        {glyph}
      </span>
    </div>
  );
}

export default function App() {
  const [settings, setSettings] = useState<AppSettings>(() => ({
    ...DEFAULT_SETTINGS,
    locale: normalizeLocale(navigator.language),
  }));
  const [appVersion, setAppVersion] = useState<string>("2.0.0");
  const [shortcut, setShortcut] = useState<string | null>("Alt+Space");
  const [captureShortcut, setCaptureShortcut] = useState<string | null>(null);
  const [selectionShortcut, setSelectionShortcut] = useState<string | null>("F4");
  const [clipboardShortcut, setClipboardShortcut] = useState<string | null>("Ctrl+Shift+V");
  const [everythingRunning, setEverythingRunning] = useState(false);
  const [isDebugBuild, setIsDebugBuild] = useState(false);
  const [query, setQuery] = useState("");
  const [home, setHome] = useState<HomeData>({
    pinned: [],
    recent: [],
    searchHistory: [],
    totalIndexed: 0,
    indexing: false,
  });
  const [results, setResults] = useState<LaunchItem[]>([]);
  const [iconMap, setIconMap] = useState<Record<string, string>>({});
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [actionsOpen, setActionsOpen] = useState(false);
  const [actionAnchor, setActionAnchor] = useState<{ x: number; y: number } | null>(null);
  const [actionIndex, setActionIndex] = useState(0);
  const [pinnedExpanded, setPinnedExpanded] = useState(false);
  const [recentExpanded, setRecentExpanded] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [marketplaceOpen, setMarketplaceOpen] = useState(false);
  const [dictionaryOpen, setDictionaryOpen] = useState(false);
  const [dictionaryInitialQuery, setDictionaryInitialQuery] = useState("");
  const [clipboardOpen, setClipboardOpen] = useState(false);
  const [activePluginId, setActivePluginId] = useState<string | null>(null);
  const [activePluginNoteId, setActivePluginNoteId] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const requestIdRef = useRef(0);
  const requestedIconsRef = useRef<Set<string>>(new Set());
  const toastTimerRef = useRef<number | null>(null);

  const locale: Locale = normalizeLocale(settings.locale);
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

  const refreshEverything = useCallback(() => {
    invoke<boolean>("get_everything_status")
      .then((running) => setEverythingRunning(running))
      .catch(() => {});
  }, []);

  const runSearch = useCallback(
    (rawQuery: string) => {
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
        limit: settings.resultLimit,
      })
        .then((res) => {
          if (res.cancelled || res.requestId !== requestIdRef.current) return;
          setResults(res.items);
          setSelectedIndex(0);
          setHome((prev) => ({ ...prev, totalIndexed: res.totalIndexed }));
        })
        .catch(() => {});
    },
    [settings.resultLimit]
  );

  // Sync language, theme, and accent CSS variables.
  useEffect(() => {
    const root = document.documentElement;
    root.lang = locale;
    root.setAttribute("data-theme", settings.theme);
    root.style.setProperty("--accent", settings.accent);
  }, [locale, settings.theme, settings.accent]);

  useEffect(() => {
    let active = true;
    invoke<ShellState>("get_shell_state")
      .then((state) => {
        if (!active) return;
        setAppVersion(state.appVersion || "2.0.0");
        setSettings(state.settings);
        setShortcut(state.shortcut);
        setCaptureShortcut(state.captureShortcut);
        setSelectionShortcut(state.selectionShortcut);
        setClipboardShortcut(state.clipboardShortcut);
        setEverythingRunning(state.everythingRunning);
        setIsDebugBuild(state.isDebugBuild);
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
        refreshEverything();
        requestAnimationFrame(() => inputRef.current?.focus());
      }),
      listen("launcher:hidden", () => {
        setActionsOpen(false);
        setSettingsOpen(false);
        setMarketplaceOpen(false);
        setDictionaryOpen(false);
        setDictionaryInitialQuery("");
        setClipboardOpen(false);
        setActivePluginId(null);
        setActivePluginNoteId(null);
        setPinnedExpanded(false);
        setRecentExpanded(false);
        setQuery("");
        setResults([]);
        setSelectedIndex(0);
      }),
      listen("launcher:plugins-updated", () => {
        refreshHome();
      }),
      listen<{ pluginId?: string; noteId?: string }>("launcher:open-plugin", (event) => {
        if (event.payload?.pluginId) {
          setSettingsOpen(false);
          setMarketplaceOpen(false);
          setDictionaryOpen(false);
          setClipboardOpen(false);
          setActionsOpen(false);
          setActivePluginNoteId(event.payload.noteId || null);
          setActivePluginId(event.payload.pluginId);
        }
      }),
      listen<{ query?: string }>("launcher:open-dictionary", (event) => {
        setSettingsOpen(false);
        setMarketplaceOpen(false);
        setClipboardOpen(false);
        setActivePluginId(null);
        setActionsOpen(false);
        setDictionaryInitialQuery(event.payload?.query || "");
        setDictionaryOpen(true);
      }),
      listen("launcher:open-clipboard", () => {
        setSettingsOpen(false);
        setMarketplaceOpen(false);
        setDictionaryOpen(false);
        setActivePluginId(null);
        setActionsOpen(false);
        setClipboardOpen(true);
      }),
      listen<string>("locale:changed", (event) => {
        setSettings((prev) => ({ ...prev, locale: normalizeLocale(event.payload) }));
        refreshHome();
      }),
      listen<AppSettings>("launcher:settings-updated", (event) => {
        setSettings(event.payload);
      }),
      listen<number>("launcher:catalog-updated", (event) => {
        requestedIconsRef.current.clear();
        setIconMap({});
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
  }, [refreshHome, refreshEverything]);

  // Expand launcher window cleanly when viewing a plugin panel, marketplace, dictionary, clipboard, or settings.
  const isExpandedView = Boolean(
    activePluginId || marketplaceOpen || settingsOpen || dictionaryOpen || clipboardOpen
  );
  useEffect(() => {
    invoke("set_window_expanded", { expanded: isExpandedView }).catch(() => {});
  }, [isExpandedView]);

  // Re-run search when query or search-affecting settings change.
  useEffect(() => {
    runSearch(query);
  }, [
    query,
    locale,
    settings.enableEverything,
    settings.enableWindowSwitch,
    settings.disabledPlugins,
    runSearch,
  ]);

  const isSearching = query.trim().length > 0;
  const displayedPinned = useMemo(
    () => (pinnedExpanded ? home.pinned : home.pinned.slice(0, DEFAULT_PINNED_VISIBLE)),
    [home.pinned, pinnedExpanded]
  );
  const displayedRecent = useMemo(
    () => (recentExpanded ? home.recent : home.recent.slice(0, DEFAULT_RECENT_VISIBLE)),
    [home.recent, recentExpanded]
  );
  const visibleItems = useMemo(
    () => (isSearching ? results : [...displayedPinned, ...displayedRecent]),
    [isSearching, results, displayedPinned, displayedRecent]
  );

  // Asynchronously fetch native Windows icons for visible items not yet cached.
  useEffect(() => {
    const missing: string[] = [];
    for (const item of visibleItems) {
      if (item.iconPath && !requestedIconsRef.current.has(item.iconPath)) {
        requestedIconsRef.current.add(item.iconPath);
        missing.push(item.iconPath);
      }
    }
    if (missing.length === 0) return;
    invoke<Record<string, string>>("get_item_icons", { paths: missing })
      .then((fetched) => {
        if (Object.keys(fetched).length > 0) {
          setIconMap((prev) => ({ ...prev, ...fetched }));
        }
      })
      .catch(() => {});
  }, [visibleItems]);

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
    setSettingsOpen(false);
    setMarketplaceOpen(false);
    setDictionaryOpen(false);
    setDictionaryInitialQuery("");
    setClipboardOpen(false);
    setActivePluginId(null);
    invoke("hide_window").catch(() => {});
  }, []);

  const updateSettings = useCallback(
    (next: AppSettings) => {
      setSettings(next);
      invoke<AppSettings>("save_settings", { settings: next })
        .then((saved) => setSettings(saved))
        .catch((err) => {
          showToast(`${t.toast.actionFailed}: ${String(err)}`);
        });
    },
    [showToast, t]
  );

  const handleReindex = useCallback(() => {
    setHome((prev) => ({ ...prev, indexing: true }));
    invoke<ExecuteResponse>("rebuild_index")
      .then((res) => {
        if (res.messageKey) showToast(lookupKey(t, res.messageKey));
      })
      .catch(() => {});
  }, [showToast, t]);

  const handlePickPin = useCallback(
    (pickFolder: boolean) => {
      invoke<ExecuteResponse>("pick_and_pin_custom", { pickFolder })
        .then((res) => {
          if (res.messageKey) {
            const label = lookupKey(t, res.messageKey);
            showToast(res.messageDetail ? `${label}: ${res.messageDetail}` : label);
          }
          refreshHome();
        })
        .catch((err) => showToast(`${t.toast.actionFailed}: ${String(err)}`));
    },
    [refreshHome, showToast, t]
  );

  const triggerAction = useCallback(
    (item: LaunchItem, kind: ActionKind) => {
      setActionsOpen(false);
      invoke<ExecuteResponse>("execute_action", {
        item,
        action: kind,
        query: query.trim() || null,
      })
        .then((res) => {
          if (res.openSettings) {
            setSettingsOpen(true);
            return;
          }
          if (res.openMarketplace) {
            setMarketplaceOpen(true);
            return;
          }
          if (res.openDictionary) {
            setSettingsOpen(false);
            setMarketplaceOpen(false);
            setClipboardOpen(false);
            setActivePluginId(null);
            setDictionaryInitialQuery(res.openDictionaryQuery ?? "");
            setDictionaryOpen(true);
            return;
          }
          if (res.openClipboard) {
            setSettingsOpen(false);
            setMarketplaceOpen(false);
            setDictionaryOpen(false);
            setActivePluginId(null);
            setClipboardOpen(true);
            return;
          }
          if (res.openPluginId) {
            setMarketplaceOpen(false);
            setActivePluginId(res.openPluginId);
            return;
          }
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

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.ctrlKey && e.key === ",") {
      e.preventDefault();
      setActionsOpen(false);
      setSettingsOpen((v) => !v);
      return;
    }

    if (settingsOpen || marketplaceOpen || activePluginId || dictionaryOpen || clipboardOpen) {
      if (e.key === "Escape") {
        e.preventDefault();
        if (activePluginId) {
          setActivePluginId(null);
        } else if (clipboardOpen) {
          setClipboardOpen(false);
        } else if (dictionaryOpen) {
          setDictionaryOpen(false);
          setDictionaryInitialQuery("");
        } else if (marketplaceOpen) {
          setMarketplaceOpen(false);
        } else {
          setSettingsOpen(false);
        }
        requestAnimationFrame(() => inputRef.current?.focus());
      }
      return;
    }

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
        setActionAnchor(null);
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

  if (activePluginId) {
    return (
      <div className="h-full border border-[var(--border)]" onKeyDown={handleKeyDown}>
        <PluginRunner
          pluginId={activePluginId}
          initialNoteId={activePluginNoteId}
          locale={locale}
          theme={settings.theme}
          accent={settings.accent}
          onToast={showToast}
          onOpenMarketplace={() => {
            setActivePluginId(null);
            setActivePluginNoteId(null);
            setMarketplaceOpen(true);
          }}
          onClose={() => {
            setActivePluginId(null);
            setActivePluginNoteId(null);
            requestAnimationFrame(() => inputRef.current?.focus());
          }}
        />
        {toast && (
          <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
            {toast}
          </div>
        )}
      </div>
    );
  }

  if (clipboardOpen) {
    return (
      <div className="h-full border border-[var(--border)]" onKeyDown={handleKeyDown}>
        <ClipboardPanel
          locale={locale}
          clipboardShortcut={clipboardShortcut}
          onToast={showToast}
          onClose={() => {
            setClipboardOpen(false);
            requestAnimationFrame(() => inputRef.current?.focus());
          }}
        />
        {toast && (
          <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
            {toast}
          </div>
        )}
      </div>
    );
  }

  if (dictionaryOpen) {
    return (
      <div className="h-full border border-[var(--border)]" onKeyDown={handleKeyDown}>
        <DictionaryPanel
          locale={locale}
          initialQuery={dictionaryInitialQuery}
          selectionShortcut={selectionShortcut}
          onToast={showToast}
          onClose={() => {
            setDictionaryOpen(false);
            setDictionaryInitialQuery("");
            requestAnimationFrame(() => inputRef.current?.focus());
          }}
        />
        {toast && (
          <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
            {toast}
          </div>
        )}
      </div>
    );
  }

  if (marketplaceOpen) {
    return (
      <div className="h-full border border-[var(--border)]" onKeyDown={handleKeyDown}>
        <PluginMarketplace
          locale={locale}
          onOpenPlugin={(id) => {
            setMarketplaceOpen(false);
            setActivePluginId(id);
          }}
          onToast={showToast}
          onClose={() => {
            setMarketplaceOpen(false);
            if (query.trim()) runSearch(query);
            refreshHome();
            requestAnimationFrame(() => inputRef.current?.focus());
          }}
        />
        {toast && (
          <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
            {toast}
          </div>
        )}
      </div>
    );
  }

  if (settingsOpen) {
    return (
      <div className="h-full border border-[var(--border)]" onKeyDown={handleKeyDown}>
        <SettingsPanel
          t={t}
          appVersion={appVersion}
          settings={settings}
          shortcut={shortcut}
          everythingRunning={everythingRunning}
          isDebugBuild={isDebugBuild}
          totalIndexed={home.totalIndexed}
          indexing={home.indexing}
          onUpdate={updateSettings}
          onReindex={handleReindex}
          onPickPin={handlePickPin}
          onRefreshEverything={refreshEverything}
          onToast={showToast}
          onClose={() => {
            setSettingsOpen(false);
            requestAnimationFrame(() => inputRef.current?.focus());
          }}
        />
        {toast && (
          <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-[var(--fg)] px-3 py-1.5 text-xs font-medium text-[var(--bg)] shadow-lg">
            {toast}
          </div>
        )}
      </div>
    );
  }

  const renderPinnedCard = (item: LaunchItem, flatIdx: number) => {
    const active = flatIdx === clampedIndex;
    const iconUrl = item.iconPath ? iconMap[item.iconPath] : undefined;
    return (
      <button
        key={`pin:${item.id}:${flatIdx}`}
        data-idx={flatIdx}
        type="button"
        onMouseEnter={() => setSelectedIndex(flatIdx)}
        onClick={() => executePrimary(item)}
        onContextMenu={(e) => {
          e.preventDefault();
          setSelectedIndex(flatIdx);
          setActionAnchor({ x: e.clientX, y: e.clientY });
          setActionIndex(0);
          setActionsOpen(true);
        }}
        className={`flex min-w-0 items-center gap-2 rounded-lg border px-2 py-1.5 text-left transition-colors cursor-pointer ${
          active
            ? "border-[var(--accent)]/45 bg-[var(--accent-soft)] text-[var(--fg)]"
            : "border-[var(--border)]/70 bg-[var(--surface)]/75 text-[var(--fg)] hover:border-[var(--border)] hover:bg-[var(--surface-subtle)]"
        }`}
      >
        <ItemIcon item={item} iconUrl={iconUrl} active={active} compact />
        <span className="min-w-0 flex-1 truncate text-xs font-medium">{item.title}</span>
      </button>
    );
  };

  const renderRecentCard = (item: LaunchItem, flatIdx: number) => {
    const active = flatIdx === clampedIndex;
    const typeLabel = t.types[item.itemType] ?? item.itemType;
    const iconUrl = item.iconPath ? iconMap[item.iconPath] : undefined;
    return (
      <button
        key={`recent:${item.id}:${flatIdx}`}
        data-idx={flatIdx}
        type="button"
        onMouseEnter={() => setSelectedIndex(flatIdx)}
        onClick={() => executePrimary(item)}
        onContextMenu={(e) => {
          e.preventDefault();
          setSelectedIndex(flatIdx);
          setActionAnchor({ x: e.clientX, y: e.clientY });
          setActionIndex(0);
          setActionsOpen(true);
        }}
        className={`flex min-w-0 items-center gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors cursor-pointer ${
          active
            ? "bg-[var(--accent-soft)] text-[var(--fg)]"
            : "text-[var(--fg)] hover:bg-[var(--surface-subtle)]"
        }`}
      >
        <ItemIcon item={item} iconUrl={iconUrl} active={active} compact />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1">
            <span className="truncate text-xs font-medium">{item.title}</span>
            {item.pinned && (
              <span className="shrink-0 text-[10px] text-[var(--accent)]" aria-hidden="true">
                ★
              </span>
            )}
          </div>
          <div className="truncate text-[10px] text-[var(--fg-muted)]">{item.subtitle}</div>
        </div>
        <span className="shrink-0 rounded border border-[var(--border)] bg-[var(--surface)] px-1 py-0.5 text-[10px] text-[var(--fg-muted)]">
          {typeLabel}
        </span>
      </button>
    );
  };

  const renderRow = (item: LaunchItem, flatIdx: number, compact = false) => {
    const active = flatIdx === clampedIndex;
    const typeLabel = t.types[item.itemType] ?? item.itemType;
    const iconUrl = item.iconPath ? iconMap[item.iconPath] : undefined;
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
          setActionAnchor({ x: e.clientX, y: e.clientY });
          setActionIndex(0);
          setActionsOpen(true);
        }}
        className={`flex w-full items-center gap-3 rounded-lg px-3 ${
          compact ? "py-1.5" : "py-2"
        } text-left transition-colors cursor-pointer ${
          active
            ? "bg-[var(--accent-soft)] text-[var(--fg)]"
            : "text-[var(--fg)] hover:bg-[var(--surface-subtle)]"
        }`}
      >
        <ItemIcon item={item} iconUrl={iconUrl} active={active} compact={compact} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className={`truncate font-medium ${compact ? "text-[13px]" : "text-sm"}`}>
              {item.title}
            </span>
            {item.pinned && (
              <span className="shrink-0 text-[11px] text-[var(--accent)]" aria-hidden="true">
                ★
              </span>
            )}
          </div>
          <div className="truncate text-[11px] text-[var(--fg-muted)]">{item.subtitle}</div>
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
      <header className="flex items-center gap-2 border-b border-[var(--border)] bg-[var(--surface)] px-4 py-3">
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

        <div data-tauri-drag-region className="h-5 w-1.5 shrink-0" />

        <button
          type="button"
          onClick={() => setClipboardOpen(true)}
          title={t.header.openClipboard}
          aria-label={t.header.openClipboard}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <rect x="8" y="2" width="8" height="4" rx="1" />
            <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => {
            setDictionaryInitialQuery(query.trim());
            setDictionaryOpen(true);
          }}
          title={t.header.openDictionary}
          aria-label={t.header.openDictionary}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20" />
            <path d="M9 10h6M12 7v6" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => setMarketplaceOpen(true)}
          title={t.header.openMarketplace}
          aria-label={t.header.openMarketplace}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <rect x="3" y="3" width="7" height="7" rx="1.5" />
            <rect x="14" y="3" width="7" height="7" rx="1.5" />
            <rect x="3" y="14" width="7" height="7" rx="1.5" />
            <path d="M14 17.5h7M17.5 14v7" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => invoke("litesnap_start", { mode: "capture" }).catch(() => {})}
          title={captureShortcut ? `${t.header.startCapture} (${captureShortcut})` : t.header.startCapture}
          aria-label={t.header.startCapture}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z" />
            <circle cx="12" cy="13" r="3" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => setSettingsOpen(true)}
          title={t.header.openSettings}
          aria-label={t.header.openSettings}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
          </svg>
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
        ) : (
          <div className="space-y-3 px-1 py-0.5">
            {/* Pinned section — compact 3-column grid with default 2-row cap */}
            <section>
              <div className="flex items-center justify-between px-2 py-1">
                <div className="flex items-center gap-2">
                  <span className="text-[11px] font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                    {t.home.pinned}
                    {home.pinned.length > 0 ? ` (${home.pinned.length})` : ""}
                  </span>
                  {home.pinned.length > DEFAULT_PINNED_VISIBLE && (
                    <button
                      type="button"
                      onClick={() => setPinnedExpanded((v) => !v)}
                      className="text-[11px] text-[var(--fg-muted)] hover:text-[var(--accent)] cursor-pointer"
                    >
                      {pinnedExpanded
                        ? t.home.collapse
                        : interpolate(t.home.expandAll, { count: home.pinned.length })}
                    </button>
                  )}
                </div>
                <div className="flex items-center gap-2.5 text-[11px]">
                  <button
                    type="button"
                    onClick={() => handlePickPin(false)}
                    className="text-[var(--accent)] hover:underline cursor-pointer"
                  >
                    {t.home.pinFile}
                  </button>
                  <button
                    type="button"
                    onClick={() => handlePickPin(true)}
                    className="text-[var(--accent)] hover:underline cursor-pointer"
                  >
                    {t.home.pinFolder}
                  </button>
                </div>
              </div>
              {displayedPinned.length > 0 ? (
                <div className="grid grid-cols-4 gap-1.5 px-1">
                  {displayedPinned.map((item, idx) => renderPinnedCard(item, idx))}
                </div>
              ) : (
                <div className="mx-2 rounded-lg border border-dashed border-[var(--border)] bg-[var(--surface)]/50 px-3 py-2 text-xs text-[var(--fg-muted)]">
                  {t.home.pinnedEmpty}
                </div>
              )}
            </section>

            {/* Recent visits section — compact rows with default 5-item cap */}
            <section>
              <div className="flex items-center justify-between px-2 py-1">
                <span className="text-[11px] font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                  {t.home.recent}
                  {home.recent.length > 0 ? ` (${home.recent.length})` : ""}
                </span>
                {home.recent.length > DEFAULT_RECENT_VISIBLE && (
                  <button
                    type="button"
                    onClick={() => setRecentExpanded((v) => !v)}
                    className="text-[11px] text-[var(--fg-muted)] hover:text-[var(--accent)] cursor-pointer"
                  >
                    {recentExpanded
                      ? t.home.collapse
                      : interpolate(t.home.expandAll, { count: home.recent.length })}
                  </button>
                )}
              </div>
              {displayedRecent.length > 0 ? (
                <div className="grid grid-cols-2 gap-1 px-1">
                  {displayedRecent.map((item, idx) =>
                    renderRecentCard(item, displayedPinned.length + idx)
                  )}
                </div>
              ) : (
                <div className="mx-2 rounded-lg border border-dashed border-[var(--border)] bg-[var(--surface)]/50 px-3 py-2 text-xs text-[var(--fg-muted)]">
                  {t.home.recentEmpty}
                </div>
              )}
            </section>

            {/* Recent search history chips */}
            {home.searchHistory.length > 0 && (
              <section>
                <div className="px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                  {t.home.searchHistory}
                </div>
                <div className="flex flex-wrap gap-1.5 px-2">
                  {home.searchHistory.map((q) => (
                    <button
                      key={q}
                      type="button"
                      onClick={() => {
                        setQuery(q);
                        inputRef.current?.focus();
                      }}
                      className="rounded-full border border-[var(--border)] bg-[var(--surface)] px-2.5 py-0.5 text-xs text-[var(--fg)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
                    >
                      {q}
                    </button>
                  ))}
                </div>
              </section>
            )}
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
            onClick={handleReindex}
            className="text-xs text-[var(--accent)] hover:underline disabled:opacity-45 cursor-pointer"
          >
            {t.footer.reindex}
          </button>
          {settings.enableEverything && everythingRunning && (
            <span className="inline-flex items-center gap-1 text-[11px] text-[var(--success)]">
              <span className="h-1.5 w-1.5 rounded-full bg-[var(--success)]" />
              {t.footer.everythingOn}
            </span>
          )}
        </div>

        <div className="flex items-center gap-3 shrink-0">
          {selectedItem && (
            <button
              type="button"
              onClick={() => {
                setActionAnchor(null);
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
          anchor={actionAnchor}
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
