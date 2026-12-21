import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import type { Locale } from "../i18n";
import type { InstalledPluginInfo, MarketplacePluginItem, MarketplaceResponse } from "../types";

interface PluginMarketplaceProps {
  locale: Locale;
  onOpenPlugin: (pluginId: string) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

type TabKey = "installed" | "market";

interface CachedMarketData {
  cacheKey: string;
  plugins: MarketplacePluginItem[];
  sourceUsed: string;
  fetchedAt: number;
}

// Module-level memory cache so reopening the plugins view or switching tabs is instant.
let marketplaceCache: CachedMarketData | null = null;
const MARKET_CACHE_TTL_MS = 5 * 60 * 1000;

const CATEGORY_LABELS: Record<string, { zh: string; en: string }> = {
  all: { zh: "全部", en: "All" },
  productivity: { zh: "效率", en: "Productivity" },
  security: { zh: "安全", en: "Security" },
  system: { zh: "系统", en: "System" },
  dev: { zh: "开发", en: "Dev" },
  text: { zh: "文本", en: "Text" },
  utility: { zh: "工具", en: "Utility" },
};

function PluginIconGlyph({ icon }: { icon: string }): ReactNode {
  const cls = "h-4.5 w-4.5";
  switch (icon) {
    case "key":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="7.5" cy="15.5" r="5.5" />
          <path d="m21 2-9.6 9.6" />
          <path d="m15.5 7.5 3 3L22 7l-3-3" />
        </svg>
      );
    case "network":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <rect x="16" y="16" width="6" height="6" rx="1" />
          <rect x="2" y="16" width="6" height="6" rx="1" />
          <rect x="9" y="2" width="6" height="6" rx="1" />
          <path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3" />
          <path d="M12 12V8" />
        </svg>
      );
    case "cpu":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <rect x="4" y="4" width="16" height="16" rx="2" />
          <rect x="9" y="9" width="6" height="6" />
          <path d="M9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3" />
        </svg>
      );
    case "hash":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18" />
        </svg>
      );
    case "braces":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1" />
          <path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1" />
        </svg>
      );
    case "sticky":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <path d="M16 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8Z" />
          <path d="M15 3v4a2 2 0 0 0 2 2h4" />
          <path d="M8 13h8" />
          <path d="M8 17h5" />
        </svg>
      );
    case "clock":
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="12" cy="12" r="9" />
          <path d="M12 7v5l3 2" />
        </svg>
      );
    default:
      return (
        <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
          <path d="M19.439 7.85c-.049.322.059.648.289.878l1.568 1.568c.47.47.706 1.087.706 1.704s-.235 1.233-.706 1.704l-1.611 1.611a.98.98 0 0 1-.837.276c-.47-.07-.802-.48-.968-.925a2.501 2.501 0 1 0-3.214 3.214c.446.166.855.497.925.968a.979.979 0 0 1-.276.837l-1.61 1.61a2.404 2.404 0 0 1-1.705.707 2.402 2.402 0 0 1-1.704-.706l-1.568-1.568a1.026 1.026 0 0 0-.877-.29c-.493.074-.84.504-1.02.968a2.5 2.5 0 1 1-3.237-3.237c.464-.18.894-.527.967-1.02a1.026 1.026 0 0 0-.289-.877l-1.568-1.568A2.402 2.402 0 0 1 1.998 12c0-.617.236-1.234.706-1.704L4.23 8.77c.24-.24.581-.353.917-.303.515.077.877.528 1.073 1.01a2.5 2.5 0 1 0 3.259-3.259c-.482-.196-.933-.558-1.01-1.073-.05-.336.062-.676.303-.917l1.525-1.525A2.402 2.402 0 0 1 12 1.998c.617 0 1.234.236 1.704.706l1.568 1.568c.23.23.556.338.877.29.493-.074.84-.504 1.02-.968a2.5 2.5 0 1 1 3.237 3.237c-.464.18-.894.527-.967 1.02Z" />
        </svg>
      );
  }
}

export function PluginMarketplace({
  locale,
  onOpenPlugin,
  onToast,
  onClose,
}: PluginMarketplaceProps) {
  const isZh = locale === "zh-CN";
  const [tab, setTab] = useState<TabKey>("installed");
  const [installed, setInstalled] = useState<InstalledPluginInfo[]>([]);
  const [market, setMarket] = useState<MarketplacePluginItem[]>(
    () => marketplaceCache?.plugins ?? []
  );
  const [sourceUsed, setSourceUsed] = useState<string>(
    () => marketplaceCache?.sourceUsed ?? ""
  );
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [filterText, setFilterText] = useState("");
  const [category, setCategory] = useState("all");
  const [sourceMode, setSourceMode] = useState("auto");
  const [customUrl, setCustomUrl] = useState("");
  const [configLoaded, setConfigLoaded] = useState(false);
  const [showSourceBar, setShowSourceBar] = useState(false);

  const syncMarketInstalledFlags = useCallback((installedList: InstalledPluginInfo[]) => {
    const versionMap = new Map(installedList.map((p) => [p.manifest.id, p.manifest.version]));
    setMarket((prev) => {
      if (prev.length === 0) return prev;
      const next = prev.map((item) => {
        const instVer = versionMap.get(item.id) ?? null;
        return {
          ...item,
          installed: instVer !== null,
          installedVersion: instVer,
          updateAvailable: instVer !== null && instVer !== item.version,
        };
      });
      if (marketplaceCache) {
        marketplaceCache = { ...marketplaceCache, plugins: next };
      }
      return next;
    });
  }, []);

  const loadInstalled = useCallback(() => {
    invoke<InstalledPluginInfo[]>("plugins_list_installed")
      .then((list) => {
        setInstalled(list);
        syncMarketInstalledFlags(list);
      })
      .catch(() => {});
  }, [syncMarketInstalledFlags]);

  const loadMarketplace = useCallback(
    (modeOverride?: string, customOverride?: string, force = false) => {
      const m = modeOverride ?? sourceMode;
      const c = customOverride ?? customUrl;
      const key = `${m}::${c}`;
      if (
        !force &&
        marketplaceCache &&
        marketplaceCache.cacheKey === key &&
        Date.now() - marketplaceCache.fetchedAt < MARKET_CACHE_TTL_MS
      ) {
        setMarket(marketplaceCache.plugins);
        setSourceUsed(marketplaceCache.sourceUsed);
        setError(null);
        return;
      }
      setLoading(true);
      setError(null);
      invoke<MarketplaceResponse>("plugins_fetch_marketplace", {
        sourceMode: m,
        customUrl: c,
      })
        .then((res) => {
          setMarket(res.plugins);
          setSourceUsed(res.sourceUsed);
          marketplaceCache = {
            cacheKey: key,
            plugins: res.plugins,
            sourceUsed: res.sourceUsed,
            fetchedAt: Date.now(),
          };
        })
        .catch((e) => setError(String(e)))
        .finally(() => setLoading(false));
    },
    [sourceMode, customUrl]
  );

  // Instant startup: ONLY read local installed plugins & registry config (zero network wait!).
  useEffect(() => {
    loadInstalled();
    invoke<[string, string]>("plugins_get_registry_config")
      .then(([mode, custom]) => {
        setSourceMode(mode || "auto");
        setCustomUrl(custom || "");
      })
      .catch(() => {})
      .finally(() => setConfigLoaded(true));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Lazy-fetch Marketplace only when the user actually switches to the Marketplace tab.
  useEffect(() => {
    if (tab === "market" && configLoaded) {
      loadMarketplace(sourceMode, customUrl, false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab, configLoaded]);

  const handleInstall = (pluginId: string) => {
    if (busyId) return;
    setBusyId(pluginId);
    invoke<InstalledPluginInfo>("plugins_install_marketplace", {
      pluginId,
      sourceMode,
      customUrl,
    })
      .then((info) => {
        onToast(
          isZh
            ? `已安装「${info.manifest.name["zh-CN"] || info.manifest.name["en-US"]}」，现在可直接搜索使用`
            : `Installed "${info.manifest.name["en-US"]}" — ready in search`
        );
        loadInstalled();
      })
      .catch((e) => onToast(`${isZh ? "安装失败" : "Install failed"}: ${String(e)}`))
      .finally(() => setBusyId(null));
  };

  const handleUninstall = (pluginId: string, name: string) => {
    if (busyId) return;
    setBusyId(pluginId);
    invoke("plugins_uninstall", { pluginId })
      .then(() => {
        onToast(isZh ? `已卸载「${name}」` : `Uninstalled "${name}"`);
        loadInstalled();
      })
      .catch((e) => onToast(String(e)))
      .finally(() => setBusyId(null));
  };

  const handleInstallLocal = () => {
    invoke<InstalledPluginInfo | null>("plugins_install_local")
      .then((info) => {
        if (!info) return;
        onToast(
          isZh
            ? `已导入本地插件「${info.manifest.name["zh-CN"] || info.manifest.name["en-US"]}」`
            : `Loaded local plugin "${info.manifest.name["en-US"]}"`
        );
        loadInstalled();
        setTab("installed");
      })
      .catch((e) => onToast(String(e)));
  };

  const handleExportTemplate = () => {
    invoke<string | null>("plugins_export_template")
      .then((created) => {
        if (!created) return;
        onToast(isZh ? `模板已导出到：${created}` : `Template exported to: ${created}`);
      })
      .catch((e) => onToast(String(e)));
  };

  const handleSaveSource = (nextMode: string, nextCustom: string) => {
    setSourceMode(nextMode);
    setCustomUrl(nextCustom);
    marketplaceCache = null;
    invoke("plugins_set_registry_config", { sourceMode: nextMode, customUrl: nextCustom })
      .then(() => {
        if (tab === "market") loadMarketplace(nextMode, nextCustom, true);
      })
      .catch((e) => onToast(String(e)));
  };

  const pickName = (loc: { "zh-CN": string; "en-US": string }) =>
    isZh ? loc["zh-CN"] || loc["en-US"] : loc["en-US"] || loc["zh-CN"];

  const filteredMarket = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    return market.filter((p) => {
      if (category !== "all" && p.category !== category) return false;
      if (!q) return true;
      return (
        p.id.toLowerCase().includes(q) ||
        p.name["zh-CN"].toLowerCase().includes(q) ||
        p.name["en-US"].toLowerCase().includes(q) ||
        p.description["zh-CN"].toLowerCase().includes(q) ||
        p.description["en-US"].toLowerCase().includes(q) ||
        p.keywords.some((k) => k.toLowerCase().includes(q))
      );
    });
  }, [market, filterText, category]);

  const filteredInstalled = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    return installed.filter((p) => {
      const m = p.manifest;
      if (category !== "all" && m.category !== category) return false;
      if (!q) return true;
      return (
        m.id.toLowerCase().includes(q) ||
        m.name["zh-CN"].toLowerCase().includes(q) ||
        m.name["en-US"].toLowerCase().includes(q) ||
        m.keywords.some((k) => k.toLowerCase().includes(q))
      );
    });
  }, [installed, filterText, category]);

  const categories = useMemo(() => {
    const set = new Set<string>(["all"]);
    for (const p of market) set.add(p.category);
    for (const p of installed) set.add(p.manifest.category);
    return Array.from(set);
  }, [market, installed]);

  return (
    <div className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)]">
      {/* Header */}
      <header className="flex items-center justify-between border-b border-[var(--border)] bg-[var(--surface)] px-4 py-2.5">
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs text-[var(--fg)] hover:opacity-85 cursor-pointer"
          >
            ← {isZh ? "返回 (Esc)" : "Back (Esc)"}
          </button>
          <div className="flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--bg)] p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setTab("installed")}
              className={`rounded-md px-2.5 py-1 cursor-pointer transition-colors ${
                tab === "installed"
                  ? "bg-[var(--accent)] text-white font-medium"
                  : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
              }`}
            >
              {isZh ? `已安装 (${installed.length})` : `Installed (${installed.length})`}
            </button>
            <button
              type="button"
              onClick={() => setTab("market")}
              className={`rounded-md px-2.5 py-1 cursor-pointer transition-colors ${
                tab === "market"
                  ? "bg-[var(--accent)] text-white font-medium"
                  : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
              }`}
            >
              {isZh ? "插件市场" : "Marketplace"}
            </button>
          </div>
        </div>

        <div className="flex items-center gap-1.5 text-xs">
          <button
            type="button"
            onClick={handleInstallLocal}
            title={isZh ? "从本地文件夹加载含 plugin.json 的插件" : "Install plugin from local folder"}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] hover:opacity-85 cursor-pointer"
          >
            {isZh ? "+ 本地插件" : "+ Local"}
          </button>
          <button
            type="button"
            onClick={handleExportTemplate}
            title={isZh ? "导出标准插件开发模板" : "Export starter plugin SDK template"}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] hover:opacity-85 cursor-pointer"
          >
            {isZh ? "开发模板" : "SDK Template"}
          </button>
          <button
            type="button"
            onClick={() => setShowSourceBar((v) => !v)}
            title={isZh ? "切换 GitHub 市场源 / 镜像" : "Configure Marketplace source / mirror"}
            className={`rounded-md border px-2 py-1 text-[11px] cursor-pointer ${
              showSourceBar
                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                : "border-[var(--border)] bg-[var(--surface-subtle)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
            }`}
          >
            {isZh ? "源设置" : "Source"}
          </button>
        </div>
      </header>

      {/* Optional Registry Source Bar */}
      {showSourceBar && (
        <div className="flex flex-wrap items-center gap-2 border-b border-[var(--border)] bg-[var(--surface-subtle)]/60 px-4 py-2 text-xs">
          <span className="text-[var(--fg-muted)]">{isZh ? "市场源：" : "Registry:"}</span>
          {(["auto", "jsdelivr", "github", "custom"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => handleSaveSource(m, customUrl)}
              className={`rounded px-2 py-0.5 cursor-pointer ${
                sourceMode === m
                  ? "bg-[var(--accent)] text-white"
                  : "border border-[var(--border)] bg-[var(--surface)] text-[var(--fg-muted)] hover:text-[var(--fg)]"
              }`}
            >
              {m === "auto"
                ? isZh
                  ? "自动"
                  : "Auto"
                : m === "jsdelivr"
                  ? "jsDelivr CDN"
                  : m === "github"
                    ? "GitHub Raw"
                    : isZh
                      ? "自定义"
                      : "Custom"}
            </button>
          ))}
          {sourceMode === "custom" && (
            <div className="flex flex-1 items-center gap-1.5 min-w-[220px]">
              <input
                type="text"
                value={customUrl}
                onChange={(e) => setCustomUrl(e.target.value)}
                placeholder="https://.../plugins"
                className="flex-1 rounded border border-[var(--border)] bg-[var(--bg)] px-2 py-0.5 text-xs focus:outline-none focus:border-[var(--accent)]"
              />
              <button
                type="button"
                onClick={() => handleSaveSource("custom", customUrl)}
                className="rounded bg-[var(--accent)] px-2 py-0.5 text-white cursor-pointer"
              >
                {isZh ? "应用" : "Apply"}
              </button>
            </div>
          )}
          <button
            type="button"
            onClick={() => invoke("plugins_open_dir").catch(() => {})}
            className="ml-auto text-[11px] text-[var(--accent)] hover:underline cursor-pointer"
          >
            {isZh ? "打开插件目录" : "Open Plugins Dir"}
          </button>
        </div>
      )}

      {/* Search & Category Filter */}
      <div className="flex items-center gap-2 border-b border-[var(--border)] px-4 py-2">
        <input
          type="text"
          value={filterText}
          onChange={(e) => setFilterText(e.target.value)}
          placeholder={isZh ? "搜索插件名称或关键词..." : "Filter plugins by name or keyword..."}
          className="w-52 rounded-md border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1 text-xs focus:outline-none focus:border-[var(--accent)]"
        />
        <div className="flex flex-1 items-center gap-1 overflow-x-auto">
          {categories.map((cat) => {
            const label = CATEGORY_LABELS[cat]
              ? isZh
                ? CATEGORY_LABELS[cat].zh
                : CATEGORY_LABELS[cat].en
              : cat;
            return (
              <button
                key={cat}
                type="button"
                onClick={() => setCategory(cat)}
                className={`shrink-0 rounded-full px-2.5 py-0.5 text-[11px] cursor-pointer ${
                  category === cat
                    ? "bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                    : "text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)]"
                }`}
              >
                {label}
              </button>
            );
          })}
        </div>
        {tab === "market" && (
          <button
            type="button"
            disabled={loading}
            onClick={() => loadMarketplace(sourceMode, customUrl, true)}
            className="shrink-0 rounded-md border border-[var(--border)] bg-[var(--surface)] px-2 py-1 text-[11px] text-[var(--fg-muted)] hover:text-[var(--fg)] disabled:opacity-45 cursor-pointer"
          >
            {loading ? (isZh ? "刷新中..." : "Loading...") : isZh ? "刷新列表" : "Refresh"}
          </button>
        )}
      </div>

      {/* Plugin Cards */}
      <main className="flex-1 overflow-y-auto p-4">
        {tab === "market" ? (
          error ? (
            <div className="flex h-full flex-col items-center justify-center gap-2.5 text-center">
              <div className="text-xs text-[var(--danger)] max-w-md break-all">{error}</div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => handleSaveSource("jsdelivr", customUrl)}
                  className="rounded-md bg-[var(--accent)] px-3 py-1.5 text-xs text-white cursor-pointer"
                >
                  {isZh ? "切换 jsDelivr 加速重试" : "Retry with jsDelivr CDN"}
                </button>
                <button
                  type="button"
                  onClick={() => loadMarketplace(sourceMode, customUrl, true)}
                  className="rounded-md border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs cursor-pointer"
                >
                  {isZh ? "重试" : "Retry"}
                </button>
              </div>
            </div>
          ) : loading && market.length === 0 ? (
            <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
              {isZh ? "正在从 GitHub 获取插件市场目录..." : "Fetching plugin catalog from GitHub..."}
            </div>
          ) : filteredMarket.length === 0 ? (
            <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
              {isZh ? "没有匹配的插件" : "No matching plugins"}
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-2.5">
              {filteredMarket.map((item) => {
                const name = pickName(item.name);
                const desc = pickName(item.description);
                const isBusy = busyId === item.id;
                return (
                  <div
                    key={item.id}
                    className="flex flex-col justify-between gap-2.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3"
                  >
                    <div className="flex items-start gap-2.5">
                      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[var(--accent-soft)] text-[var(--accent)]">
                        <PluginIconGlyph icon={item.icon} />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span className="truncate text-xs font-semibold">{name}</span>
                          <span className="shrink-0 rounded bg-[var(--surface-subtle)] px-1 py-0.5 font-mono text-[10px] text-[var(--fg-muted)]">
                            v{item.version}
                          </span>
                        </div>
                        <p className="mt-0.5 line-clamp-2 text-[11px] text-[var(--fg-muted)]">
                          {desc}
                        </p>
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-2 pt-0.5">
                      <div className="flex flex-wrap items-center gap-1 min-w-0">
                        <span className="text-[10px] text-[var(--fg-muted)]">{item.author}</span>
                        {item.permissions.length > 0 && (
                          <span
                            title={item.permissions.join(", ")}
                            className="rounded border border-[var(--border)] px-1 py-0.5 font-mono text-[9px] text-[var(--fg-muted)]"
                          >
                            {item.permissions.length} {isZh ? "权限" : "perms"}
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5 shrink-0">
                        {item.installed ? (
                          <>
                            {item.updateAvailable && (
                              <button
                                type="button"
                                disabled={isBusy}
                                onClick={() => handleInstall(item.id)}
                                className="rounded-md bg-amber-500/20 px-2 py-1 text-[11px] font-medium text-amber-300 hover:bg-amber-500/30 cursor-pointer"
                              >
                                {isBusy ? "..." : isZh ? "更新" : "Update"}
                              </button>
                            )}
                            <button
                              type="button"
                              onClick={() => onOpenPlugin(item.id)}
                              className="rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
                            >
                              {isZh ? "打开" : "Open"}
                            </button>
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => handleUninstall(item.id, name)}
                              className="rounded-md border border-[var(--border)] px-2 py-1 text-[11px] text-[var(--fg-muted)] hover:border-[var(--danger)] hover:text-[var(--danger)] cursor-pointer"
                            >
                              {isZh ? "卸载" : "Remove"}
                            </button>
                          </>
                        ) : (
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => handleInstall(item.id)}
                            className="rounded-md bg-[var(--accent)] px-3 py-1 text-[11px] font-medium text-white hover:opacity-90 disabled:opacity-50 cursor-pointer"
                          >
                            {isBusy ? (isZh ? "安装中..." : "Installing...") : isZh ? "安装" : "Install"}
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )
        ) : filteredInstalled.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2.5 text-center">
            <div className="text-sm font-medium">
              {isZh ? "尚未安装任何插件" : "No plugins installed yet"}
            </div>
            <p className="max-w-sm text-xs text-[var(--fg-muted)]">
              {isZh
                ? "默认不预装任何插件，保持极致轻快。你可以到「插件市场」按需一键安装，安装后即可在主搜索框直接搜到。"
                : "Zero plugins are pre-installed by default. Install what you need from Marketplace — installed plugins become instantly searchable."}
            </p>
            <button
              type="button"
              onClick={() => setTab("market")}
              className="rounded-md bg-[var(--accent)] px-3.5 py-1.5 text-xs font-medium text-white hover:opacity-90 cursor-pointer"
            >
              {isZh ? "去插件市场逛逛" : "Browse Marketplace"}
            </button>
          </div>
        ) : (
          <div className="grid grid-cols-2 gap-2.5">
            {filteredInstalled.map((info) => {
              const m = info.manifest;
              const name = pickName(m.name);
              const desc = pickName(m.description);
              const isBusy = busyId === m.id;
              return (
                <div
                  key={m.id}
                  className="flex flex-col justify-between gap-2.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3"
                >
                  <div className="flex items-start gap-2.5">
                    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[var(--accent-soft)] text-[var(--accent)]">
                      <PluginIconGlyph icon={m.icon} />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-xs font-semibold">{name}</span>
                        <span className="shrink-0 rounded bg-[var(--surface-subtle)] px-1 py-0.5 font-mono text-[10px] text-[var(--fg-muted)]">
                          v{m.version}
                        </span>
                      </div>
                      <p className="mt-0.5 line-clamp-2 text-[11px] text-[var(--fg-muted)]">
                        {desc}
                      </p>
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-2 pt-0.5">
                    <span className="truncate font-mono text-[10px] text-[var(--fg-muted)]">
                      {m.keywords.slice(0, 3).join(" · ")}
                    </span>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        onClick={() => onOpenPlugin(m.id)}
                        className="rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
                      >
                        {isZh ? "打开" : "Open"}
                      </button>
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => handleUninstall(m.id, name)}
                        className="rounded-md border border-[var(--border)] px-2 py-1 text-[11px] text-[var(--fg-muted)] hover:border-[var(--danger)] hover:text-[var(--danger)] cursor-pointer"
                      >
                        {isZh ? "卸载" : "Remove"}
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </main>

      {/* Subtle status bar */}
      <footer className="flex items-center justify-between border-t border-[var(--border)] bg-[var(--surface)] px-4 py-1.5 text-[11px] text-[var(--fg-muted)]">
        <span className="truncate">
          {sourceUsed
            ? `${isZh ? "当前市场源：" : "Source: "}${sourceUsed}`
            : isZh
              ? "支持 GitHub 官方市场与本地标准 plugin.json 插件"
              : "Supports GitHub registry and local plugin.json packages"}
        </span>
        <span className="shrink-0 font-mono">Plugin SDK v1.1</span>
      </footer>
    </div>
  );
}
