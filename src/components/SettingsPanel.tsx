import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { interpolate, type Messages } from "../i18n";
import type {
  AppSettings,
  ErrorLogEntry,
  LiteSnapStatus,
  SnapHistoryEntry,
  ThemeMode,
  TranslateConfig,
  TranslateResult,
  UpdateCheckResult,
  UpdateDownloadProgress,
} from "../types";

type TabId = "appearance" | "search" | "litesnap" | "system" | "logs";

const ACCENT_PRESETS = ["#9333ea", "#a855f7", "#7c3aed", "#2563eb", "#059669", "#e11d48"];

const LLM_PRESETS: { label: string; url: string; model: string }[] = [
  { label: "OpenAI", url: "https://api.openai.com/v1/chat/completions", model: "gpt-4o-mini" },
  { label: "DeepSeek", url: "https://api.deepseek.com/v1/chat/completions", model: "deepseek-chat" },
  { label: "Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions", model: "gemini-2.5-flash" },
  { label: "OpenRouter", url: "https://openrouter.ai/api/v1/chat/completions", model: "openai/gpt-4o-mini" },
  { label: "Ollama", url: "http://localhost:11434/v1/chat/completions", model: "qwen2.5:7b" },
];

interface SettingsPanelProps {
  t: Messages;
  appVersion: string;
  settings: AppSettings;
  shortcut: string | null;
  everythingRunning: boolean;
  isDebugBuild: boolean;
  totalIndexed: number;
  indexing: boolean;
  onUpdate: (next: AppSettings) => void;
  onReindex: () => void;
  onPickPin: (pickFolder: boolean) => void;
  onRefreshEverything: () => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}

export function SettingsPanel({
  t,
  appVersion,
  settings,
  shortcut,
  everythingRunning,
  isDebugBuild,
  totalIndexed,
  indexing,
  onUpdate,
  onReindex,
  onPickPin,
  onRefreshEverything,
  onToast,
  onClose,
}: SettingsPanelProps) {
  const [tab, setTab] = useState<TabId>("appearance");
  const [logs, setLogs] = useState<ErrorLogEntry[]>([]);
  const [snapStatus, setSnapStatus] = useState<LiteSnapStatus | null>(null);
  const [snapHistory, setSnapHistory] = useState<SnapHistoryEntry[]>([]);
  const [previewId, setPreviewId] = useState<number | null>(null);
  const [previewActualSize, setPreviewActualSize] = useState(false);
  const [translateCfg, setTranslateCfg] = useState<TranslateConfig>({
    provider: "bing",
    deeplApiKey: "",
    baiduAppId: "",
    baiduSecret: "",
    llmApiUrl: "https://api.openai.com/v1/chat/completions",
    llmApiKey: "",
    llmModel: "gpt-4o-mini",
    targetLang: "auto",
  });
  const [testingTranslate, setTestingTranslate] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateDownloadProgress | null>(null);
  const isZh = settings.locale === "zh-CN";

  const loadLogs = useCallback(() => {
    invoke<ErrorLogEntry[]>("get_error_logs", { limit: 100 })
      .then((list) => setLogs(list))
      .catch(() => {});
  }, []);

  const loadSnapStatus = useCallback(() => {
    invoke<LiteSnapStatus>("litesnap_get_status")
      .then((st) => setSnapStatus(st))
      .catch(() => {});
    invoke<SnapHistoryEntry[]>("litesnap_list_history", { limit: 18 })
      .then((list) => setSnapHistory(list))
      .catch(() => {});
    invoke<TranslateConfig>("get_translate_config")
      .then((cfg) => setTranslateCfg(cfg))
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (tab === "logs") loadLogs();
    if (tab === "search") onRefreshEverything();
    if (tab === "litesnap") loadSnapStatus();
  }, [tab, loadLogs, loadSnapStatus, onRefreshEverything]);

  useEffect(() => {
    const unlistenPromise = listen<UpdateDownloadProgress>("updater:progress", (e) => {
      setUpdateProgress(e.payload);
    });
    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, []);

  const previewIndex =
    previewId !== null ? snapHistory.findIndex((item) => item.id === previewId) : -1;
  const previewItem = previewIndex >= 0 ? snapHistory[previewIndex] : null;

  useEffect(() => {
    if (previewIndex < 0) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setPreviewId(null);
      } else if (e.key === "ArrowLeft" && snapHistory.length > 1) {
        e.preventDefault();
        e.stopPropagation();
        const prevIdx = (previewIndex - 1 + snapHistory.length) % snapHistory.length;
        setPreviewId(snapHistory[prevIdx].id);
        setPreviewActualSize(false);
      } else if (e.key === "ArrowRight" && snapHistory.length > 1) {
        e.preventDefault();
        e.stopPropagation();
        const nextIdx = (previewIndex + 1) % snapHistory.length;
        setPreviewId(snapHistory[nextIdx].id);
        setPreviewActualSize(false);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [previewIndex, snapHistory]);

  const togglePlugin = (id: string) => {
    const disabled = new Set(settings.disabledPlugins);
    if (disabled.has(id)) disabled.delete(id);
    else disabled.add(id);
    onUpdate({ ...settings, disabledPlugins: Array.from(disabled) });
  };

  const tabs: { id: TabId; label: string }[] = [
    { id: "appearance", label: t.settings.tabAppearance },
    { id: "search", label: t.settings.tabSearch },
    { id: "litesnap", label: t.settings.tabLiteSnap },
    { id: "system", label: t.settings.tabSystem },
    { id: "logs", label: t.settings.tabLogs },
  ];

  const themeOptions: { value: ThemeMode; label: string }[] = [
    { value: "system", label: t.settings.themeSystem },
    { value: "light", label: t.settings.themeLight },
    { value: "dark", label: t.settings.themeDark },
  ];

  return (
    <div className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)]">
      {/* Header */}
      <header className="flex items-center justify-between border-b border-[var(--border)] bg-[var(--surface)] px-4 py-3">
        <div className="flex items-center gap-3">
          <h1 data-tauri-drag-region className="text-sm font-semibold">
            {t.settings.title}
          </h1>
          <nav className="flex items-center gap-1 rounded-lg bg-[var(--surface-subtle)] p-0.5 text-xs">
            {tabs.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                className={`rounded-md px-2.5 py-1 cursor-pointer transition-colors ${
                  tab === item.id
                    ? "bg-[var(--surface)] font-medium text-[var(--fg)] shadow-xs"
                    : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                }`}
              >
                {item.label}
              </button>
            ))}
          </nav>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs text-[var(--fg)] hover:opacity-85 cursor-pointer"
        >
          {t.settings.back}
        </button>
      </header>

      {/* Body */}
      <main className="flex-1 overflow-y-auto p-4 space-y-3 text-xs">
        {tab === "appearance" && (
          <>
            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div>
                <div className="text-sm font-medium">{t.settings.language}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.languageDesc}</div>
              </div>
              <div className="flex items-center gap-1 rounded-lg bg-[var(--surface-subtle)] p-0.5">
                {[
                  { code: "zh-CN", label: "简体中文" },
                  { code: "en-US", label: "English" },
                ].map((opt) => (
                  <button
                    key={opt.code}
                    type="button"
                    onClick={() => onUpdate({ ...settings, locale: opt.code })}
                    className={`rounded-md px-2.5 py-1 cursor-pointer ${
                      settings.locale === opt.code
                        ? "bg-[var(--accent)] text-white font-medium"
                        : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div className="text-sm font-medium">{t.settings.theme}</div>
              <div className="flex items-center gap-1 rounded-lg bg-[var(--surface-subtle)] p-0.5">
                {themeOptions.map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => onUpdate({ ...settings, theme: opt.value })}
                    className={`rounded-md px-2.5 py-1 cursor-pointer ${
                      settings.theme === opt.value
                        ? "bg-[var(--accent)] text-white font-medium"
                        : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div className="text-sm font-medium">{t.settings.accent}</div>
              <div className="flex items-center gap-2">
                {ACCENT_PRESETS.map((hex) => (
                  <button
                    key={hex}
                    type="button"
                    onClick={() => onUpdate({ ...settings, accent: hex })}
                    aria-label={hex}
                    style={{ backgroundColor: hex }}
                    className={`h-6 w-6 rounded-full cursor-pointer transition-transform ${
                      settings.accent.toLowerCase() === hex
                        ? "ring-2 ring-offset-2 ring-offset-[var(--surface)] ring-[var(--fg)] scale-110"
                        : "opacity-80 hover:opacity-100"
                    }`}
                  />
                ))}
                <input
                  type="color"
                  value={settings.accent}
                  onChange={(e) => onUpdate({ ...settings, accent: e.target.value })}
                  className="h-6 w-7 cursor-pointer rounded border border-[var(--border)] bg-transparent p-0"
                />
              </div>
            </div>
          </>
        )}

        {tab === "search" && (
          <>
            <label className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 cursor-pointer">
              <div className="min-w-0 pr-3">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-medium">{t.settings.everything}</span>
                  <span
                    className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                      everythingRunning
                        ? "bg-[var(--success)]/15 text-[var(--success)]"
                        : "bg-[var(--surface-subtle)] text-[var(--fg-muted)]"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        everythingRunning ? "bg-[var(--success)]" : "bg-[var(--fg-muted)]"
                      }`}
                    />
                    {everythingRunning ? t.settings.statusRunning : t.settings.statusStopped}
                  </span>
                </div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.everythingDesc}</div>
              </div>
              <input
                type="checkbox"
                checked={settings.enableEverything}
                onChange={(e) => onUpdate({ ...settings, enableEverything: e.target.checked })}
                className="h-4 w-4 accent-[var(--accent)] cursor-pointer"
              />
            </label>

            <label className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 cursor-pointer">
              <div className="pr-3">
                <div className="text-sm font-medium">{t.settings.windowSwitch}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.windowSwitchDesc}</div>
              </div>
              <input
                type="checkbox"
                checked={settings.enableWindowSwitch}
                onChange={(e) => onUpdate({ ...settings, enableWindowSwitch: e.target.checked })}
                className="h-4 w-4 accent-[var(--accent)] cursor-pointer"
              />
            </label>

            <label className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 cursor-pointer">
              <div className="pr-3">
                <div className="text-sm font-medium">{t.settings.portableScan}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.portableScanDesc}</div>
              </div>
              <input
                type="checkbox"
                checked={settings.scanPortableProgramFiles ?? true}
                onChange={(e) =>
                  onUpdate({ ...settings, scanPortableProgramFiles: e.target.checked })
                }
                className="h-4 w-4 accent-[var(--accent)] cursor-pointer"
              />
            </label>

            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <div className="text-sm font-medium">{t.settings.customScanDirs}</div>
                  <div className="text-[var(--fg-muted)] mt-0.5">
                    {t.settings.customScanDirsDesc}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    invoke<string | null>("pick_scan_folder")
                      .then((dir) => {
                        if (!dir) return;
                        const existing = settings.customScanDirs ?? [];
                        if (existing.some((d) => d.toLowerCase() === dir.toLowerCase())) return;
                        onUpdate({ ...settings, customScanDirs: [...existing, dir] });
                      })
                      .catch((e) => onToast(String(e)));
                  }}
                  className="shrink-0 rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
                >
                  {t.settings.customScanAdd}
                </button>
              </div>
              {(settings.customScanDirs ?? []).length === 0 ? (
                <div className="rounded-lg bg-[var(--surface-subtle)] px-3 py-2 text-[11px] text-[var(--fg-muted)]">
                  {t.settings.customScanEmpty}
                </div>
              ) : (
                <div className="space-y-1.5">
                  {(settings.customScanDirs ?? []).map((dir) => (
                    <div
                      key={dir}
                      className="flex items-center justify-between gap-2 rounded-lg bg-[var(--surface-subtle)] px-3 py-1.5"
                    >
                      <span className="truncate font-mono text-[11px]" title={dir}>
                        {dir}
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          onUpdate({
                            ...settings,
                            customScanDirs: (settings.customScanDirs ?? []).filter(
                              (d) => d !== dir
                            ),
                          })
                        }
                        className="shrink-0 rounded border border-[var(--border)] px-1.5 py-0.5 text-[10px] text-[var(--fg-muted)] hover:border-[var(--danger)] hover:text-[var(--danger)] cursor-pointer"
                      >
                        {t.settings.customScanRemove}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-medium">{t.settings.resultLimit}</span>
                  <span className="font-mono">{settings.resultLimit}</span>
                </div>
                <input
                  type="range"
                  min={5}
                  max={100}
                  step={5}
                  value={settings.resultLimit}
                  onChange={(e) =>
                    onUpdate({ ...settings, resultLimit: Number(e.target.value) })
                  }
                  className="w-full accent-[var(--accent)]"
                />
              </div>
              <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-medium">{t.settings.recentLimit}</span>
                  <span className="font-mono">{settings.recentLimit}</span>
                </div>
                <input
                  type="range"
                  min={5}
                  max={50}
                  step={1}
                  value={settings.recentLimit}
                  onChange={(e) =>
                    onUpdate({ ...settings, recentLimit: Number(e.target.value) })
                  }
                  className="w-full accent-[var(--accent)]"
                />
              </div>
            </div>

            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="text-sm font-medium">{t.settings.builtinPlugins}</div>
              {[
                {
                  id: "calculator",
                  name: t.settings.pluginCalculator,
                  desc: t.settings.pluginCalculatorDesc,
                },
                {
                  id: "web-search",
                  name: t.settings.pluginWebSearch,
                  desc: t.settings.pluginWebSearchDesc,
                },
              ].map((plugin) => (
                <label
                  key={plugin.id}
                  className="flex items-center justify-between rounded-lg bg-[var(--surface-subtle)] px-3 py-2 cursor-pointer"
                >
                  <div>
                    <div className="font-medium">{plugin.name}</div>
                    <div className="text-[var(--fg-muted)]">{plugin.desc}</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={!settings.disabledPlugins.includes(plugin.id)}
                    onChange={() => togglePlugin(plugin.id)}
                    className="h-4 w-4 accent-[var(--accent)] cursor-pointer"
                  />
                </label>
              ))}
            </div>
          </>
        )}

        {tab === "litesnap" && (
          <>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="text-sm font-medium">{t.settings.litesnapShortcuts}</span>
                <span className="text-[var(--fg-muted)]">
                  {interpolate(t.settings.litesnapActivePins, {
                    count: snapStatus?.pinCount ?? 0,
                  })}
                </span>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div className="flex items-center justify-between rounded-lg bg-[var(--surface-subtle)] px-3 py-2">
                  <span>{t.settings.litesnapCapture}</span>
                  <kbd className="rounded border border-[var(--border)] bg-[var(--surface)] px-1.5 py-0.5 font-mono text-[11px]">
                    {snapStatus?.captureShortcut ?? t.settings.shortcutUnbound}
                  </kbd>
                </div>
                <div className="flex items-center justify-between rounded-lg bg-[var(--surface-subtle)] px-3 py-2">
                  <span>{t.settings.litesnapPin}</span>
                  <kbd className="rounded border border-[var(--border)] bg-[var(--surface)] px-1.5 py-0.5 font-mono text-[11px]">
                    {snapStatus?.pinShortcut ?? t.settings.shortcutUnbound}
                  </kbd>
                </div>
              </div>
            </div>

            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="text-sm font-medium">{t.settings.litesnapQuickActions}</div>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => invoke("litesnap_start", { mode: "capture" }).catch(() => {})}
                  className="rounded-md bg-[var(--accent)] px-3 py-1.5 font-medium text-white hover:opacity-90 cursor-pointer"
                >
                  {t.settings.litesnapBtnCapture}
                </button>
                <button
                  type="button"
                  onClick={() => invoke("litesnap_start", { mode: "picker" }).catch(() => {})}
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-3 py-1.5 font-medium hover:opacity-85 cursor-pointer"
                >
                  {t.settings.litesnapBtnPicker}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    invoke("litesnap_pin_clipboard")
                      .then(loadSnapStatus)
                      .catch(() => onToast(t.toast.pinClipboardEmpty))
                  }
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-3 py-1.5 font-medium hover:opacity-85 cursor-pointer"
                >
                  {t.settings.litesnapBtnPinClip}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    invoke<boolean>("litesnap_toggle_pins_visibility")
                      .then((v) => {
                        loadSnapStatus();
                        onToast(v ? t.toast.pinsShown : t.toast.pinsHidden);
                      })
                      .catch(() => {})
                  }
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-3 py-1.5 hover:opacity-85 cursor-pointer"
                >
                  {t.settings.litesnapBtnTogglePins}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    invoke<boolean>("litesnap_toggle_pins_click_through")
                      .then((on) => {
                        loadSnapStatus();
                        onToast(on ? t.toast.pinsClickThroughOn : t.toast.pinsClickThroughOff);
                      })
                      .catch(() => {})
                  }
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-3 py-1.5 hover:opacity-85 cursor-pointer"
                >
                  {t.settings.litesnapBtnClickThrough}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    invoke("litesnap_close_all_pins")
                      .then(() => {
                        loadSnapStatus();
                        onToast(t.toast.pinsClosed);
                      })
                      .catch(() => {})
                  }
                  className="rounded-md border border-[var(--border)] px-3 py-1.5 text-[var(--danger)] hover:bg-[var(--surface-subtle)] cursor-pointer"
                >
                  {t.settings.litesnapBtnClosePins}
                </button>
              </div>
            </div>

            <div className="flex items-center justify-between gap-3 rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div className="min-w-0">
                <div className="text-sm font-medium">{t.settings.litesnapSaveDir}</div>
                <div className="truncate font-mono text-[11px] text-[var(--fg-muted)] mt-0.5">
                  {snapStatus?.saveDir ?? "..."}
                </div>
              </div>
              <button
                type="button"
                onClick={() =>
                  invoke("litesnap_pick_save_dir")
                    .then(loadSnapStatus)
                    .catch(() => {})
                }
                className="shrink-0 rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1.5 font-medium hover:opacity-85 cursor-pointer"
              >
                {t.settings.litesnapChangeDir}
              </button>
            </div>

            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-1.5">
              <div className="text-sm font-medium">{t.settings.litesnapOcrLangs}</div>
              <div className="flex flex-wrap gap-1.5">
                {snapStatus && snapStatus.ocrLanguages.length > 0 ? (
                  snapStatus.ocrLanguages.map((lang) => (
                    <span
                      key={lang}
                      className="rounded bg-[var(--surface-subtle)] px-2 py-0.5 font-mono text-[11px]"
                    >
                      {lang}
                    </span>
                  ))
                ) : (
                  <span className="text-[var(--fg-muted)]">{t.settings.litesnapOcrNone}</span>
                )}
              </div>
            </div>

            {/* Translate Engine Config */}
            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-sm font-medium">{t.settings.litesnapTranslate}</div>
                <div className="flex flex-wrap items-center gap-1 rounded-lg bg-[var(--surface-subtle)] p-0.5">
                  {[
                    { id: "bing", label: isZh ? "Bing 翻译 (免Key)" : "Bing (Free)" },
                    { id: "google", label: isZh ? "Google (免Key)" : "Google (Free)" },
                    { id: "deepl", label: "DeepL" },
                    { id: "llm", label: isZh ? "大模型 (LLM)" : "LLM" },
                    { id: "baidu", label: isZh ? "百度" : "Baidu" },
                  ].map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setTranslateCfg((c) => ({ ...c, provider: opt.id }))}
                      className={`rounded-md px-2 py-0.5 text-[11px] cursor-pointer ${
                        translateCfg.provider === opt.id
                          ? "bg-[var(--accent)] text-white font-medium"
                          : "text-[var(--fg-muted)] hover:text-[var(--fg)]"
                      }`}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              {translateCfg.provider === "bing" ? (
                <div className="rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-[11px] text-emerald-600 dark:text-emerald-300">
                  {isZh
                    ? "Microsoft Bing / Edge 国际翻译引擎：无需申请 API Key，国内直连与海外均稳定，开箱即用。"
                    : "Microsoft Bing / Edge Translator: zero-config & free, works reliably out of the box."}
                </div>
              ) : translateCfg.provider === "google" ? (
                <div className="rounded-lg border border-sky-500/25 bg-sky-500/10 px-3 py-2 text-[11px] text-sky-600 dark:text-sky-300">
                  {isZh
                    ? "Google Translate 国际翻译引擎：无需 API Key，支持自动语种检测（需可直连或配置系统代理）。"
                    : "Google Translate: zero-config & free with automatic language detection."}
                </div>
              ) : translateCfg.provider === "deepl" ? (
                <div className="space-y-1.5">
                  <input
                    type="password"
                    placeholder={
                      isZh
                        ? "DeepL Auth Key（以 :fx 结尾自动走 Free 免费版接口）"
                        : "DeepL Auth Key (:fx automatically routes to Free API)"
                    }
                    value={translateCfg.deeplApiKey}
                    onChange={(e) =>
                      setTranslateCfg((c) => ({ ...c, deeplApiKey: e.target.value }))
                    }
                    className="w-full rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                  />
                  <div className="text-[11px] text-[var(--fg-muted)]">
                    {isZh
                      ? "学术论文翻译首选，支持自动识别 DeepL Free（每月 50 万字符免费）与 DeepL Pro。"
                      : "Ideal for academic papers; auto-detects DeepL Free (500K chars/mo) and Pro keys."}
                  </div>
                </div>
              ) : translateCfg.provider === "baidu" ? (
                <div className="grid grid-cols-2 gap-2">
                  <input
                    type="text"
                    placeholder="Baidu AppID"
                    value={translateCfg.baiduAppId}
                    onChange={(e) =>
                      setTranslateCfg((c) => ({ ...c, baiduAppId: e.target.value }))
                    }
                    className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                  />
                  <input
                    type="password"
                    placeholder="Baidu Secret"
                    value={translateCfg.baiduSecret}
                    onChange={(e) =>
                      setTranslateCfg((c) => ({ ...c, baiduSecret: e.target.value }))
                    }
                    className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                  />
                </div>
              ) : (
                <div className="space-y-2">
                  <div className="flex flex-wrap items-center gap-1">
                    <span className="text-[11px] text-[var(--fg-muted)]">
                      {isZh ? "快捷预设：" : "Presets:"}
                    </span>
                    {LLM_PRESETS.map((p) => (
                      <button
                        key={p.label}
                        type="button"
                        onClick={() =>
                          setTranslateCfg((c) => ({
                            ...c,
                            llmApiUrl: p.url,
                            llmModel: p.model,
                          }))
                        }
                        className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-0.5 text-[10.5px] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                  <input
                    type="text"
                    placeholder="API URL (https://.../v1/chat/completions)"
                    value={translateCfg.llmApiUrl}
                    onChange={(e) =>
                      setTranslateCfg((c) => ({ ...c, llmApiUrl: e.target.value }))
                    }
                    className="w-full rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                  />
                  <div className="grid grid-cols-2 gap-2">
                    <input
                      type="password"
                      placeholder="API Key (Ollama 可留空)"
                      value={translateCfg.llmApiKey}
                      onChange={(e) =>
                        setTranslateCfg((c) => ({ ...c, llmApiKey: e.target.value }))
                      }
                      className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                    />
                    <input
                      type="text"
                      placeholder="Model (e.g. gpt-4o-mini)"
                      value={translateCfg.llmModel}
                      onChange={(e) =>
                        setTranslateCfg((c) => ({ ...c, llmModel: e.target.value }))
                      }
                      className="rounded-md border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs focus:outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                </div>
              )}

              <div className="flex items-center justify-between pt-0.5">
                <div className="flex items-center gap-2">
                  <span className="text-[var(--fg-muted)]">{t.settings.litesnapTranslateTarget}:</span>
                  <select
                    value={translateCfg.targetLang}
                    onChange={(e) =>
                      setTranslateCfg((c) => ({ ...c, targetLang: e.target.value }))
                    }
                    className="rounded border border-[var(--border)] bg-[var(--bg)] px-2 py-1 text-xs focus:outline-none"
                  >
                    <option value="auto">{t.settings.litesnapTranslateAuto}</option>
                    <option value="zh">中文 (zh)</option>
                    <option value="en">English (en)</option>
                    <option value="ja">日本語 (ja)</option>
                    <option value="ko">한국어 (ko)</option>
                    <option value="fr">Français (fr)</option>
                    <option value="de">Deutsch (de)</option>
                  </select>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={testingTranslate}
                    onClick={() => {
                      setTestingTranslate(true);
                      invoke<TranslateResult>("translate_text_direct", {
                        text: "Hello, LiteLauncher Air!",
                        providerOverride: null,
                        targetLangOverride: null,
                        configOverride: translateCfg,
                      })
                        .then((res) =>
                          onToast(`✓ [${res.provider}] ${res.translatedText}`)
                        )
                        .catch((e) => onToast(`✗ ${String(e)}`))
                        .finally(() => setTestingTranslate(false));
                    }}
                    className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs hover:border-[var(--accent)] disabled:opacity-50 cursor-pointer"
                  >
                    {testingTranslate
                      ? isZh
                        ? "测试中..."
                        : "Testing..."
                      : isZh
                        ? "测试翻译"
                        : "Test"}
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      invoke("save_translate_config", { config: translateCfg })
                        .then(() => onToast(t.settings.litesnapTranslateSaved))
                        .catch((e) => onToast(String(e)))
                    }
                    className="rounded-md bg-[var(--accent)] px-3 py-1 font-medium text-white hover:opacity-90 cursor-pointer"
                  >
                    {t.settings.litesnapTranslateSave}
                  </button>
                </div>
              </div>
            </div>

            {/* Screenshot History */}
            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="text-sm font-medium">
                  {t.settings.litesnapHistory} ({snapHistory.length})
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={loadSnapStatus}
                    className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-0.5 hover:opacity-85 cursor-pointer"
                  >
                    {t.settings.logsRefresh}
                  </button>
                  <button
                    type="button"
                    disabled={snapHistory.length === 0}
                    onClick={() =>
                      invoke("litesnap_clear_history")
                        .then(() => setSnapHistory([]))
                        .catch(() => {})
                    }
                    className="rounded border border-[var(--border)] px-2 py-0.5 text-[var(--danger)] hover:bg-[var(--surface-subtle)] disabled:opacity-40 cursor-pointer"
                  >
                    {t.settings.logsClear}
                  </button>
                </div>
              </div>
              {snapHistory.length === 0 ? (
                <div className="py-5 text-center text-[var(--fg-muted)]">
                  {t.settings.litesnapHistoryEmpty}
                </div>
              ) : (
                <div className="grid grid-cols-3 gap-2.5">
                  {snapHistory.map((item) => (
                    <div
                      key={item.id}
                      className="overflow-hidden rounded-lg border border-[var(--border)] bg-[var(--bg)] flex flex-col"
                    >
                      <div
                        role="button"
                        tabIndex={0}
                        onClick={() => {
                          setPreviewId(item.id);
                          setPreviewActualSize(false);
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            setPreviewId(item.id);
                            setPreviewActualSize(false);
                          }
                        }}
                        title={
                          settings.locale === "zh-CN"
                            ? "点击查看大图预览"
                            : "Click to preview full image"
                        }
                        className="group relative h-24 bg-black/25 flex items-center justify-center overflow-hidden cursor-zoom-in"
                      >
                        {item.thumbnailDataUrl && (
                          <img
                            src={item.thumbnailDataUrl}
                            alt=""
                            className="h-full w-full object-contain transition-transform duration-150 group-hover:scale-[1.03]"
                          />
                        )}
                        <span className="pointer-events-none absolute inset-0 bg-black/0 transition-colors group-hover:bg-black/15" />
                        <span className="absolute right-1 bottom-1 rounded bg-black/70 px-1 py-0.5 font-mono text-[10px] text-white">
                          {item.width}×{item.height}
                        </span>
                      </div>
                      <div className="flex items-center justify-between gap-1 p-1.5 text-[11px]">
                        <button
                          type="button"
                          onClick={() =>
                            invoke("litesnap_open_history", { id: item.id }).catch(() => {})
                          }
                          className="rounded bg-[var(--accent-soft)] px-1.5 py-0.5 font-medium text-[var(--accent)] hover:opacity-85 cursor-pointer"
                        >
                          {t.settings.litesnapHistoryEdit}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            invoke("litesnap_copy_history", { id: item.id })
                              .then(() => onToast(t.toast.copied))
                              .catch(() => {})
                          }
                          className="rounded bg-[var(--surface-subtle)] px-1.5 py-0.5 hover:opacity-85 cursor-pointer"
                        >
                          {t.settings.litesnapHistoryCopy}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            invoke("litesnap_pin_history", { id: item.id })
                              .then(loadSnapStatus)
                              .catch(() => {})
                          }
                          className="rounded bg-[var(--surface-subtle)] px-1.5 py-0.5 hover:opacity-85 cursor-pointer"
                        >
                          {t.settings.litesnapHistoryPin}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            invoke("litesnap_delete_history", { id: item.id })
                              .then(() =>
                                setSnapHistory((prev) => prev.filter((x) => x.id !== item.id))
                              )
                              .catch(() => {})
                          }
                          className="text-[var(--danger)] px-1 hover:opacity-80 cursor-pointer"
                        >
                          ✕
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </>
        )}

        {tab === "system" && (
          <>
            <label
              className={`flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 ${
                isDebugBuild ? "opacity-65 cursor-not-allowed" : "cursor-pointer"
              }`}
            >
              <div className="pr-3">
                <div className="text-sm font-medium">{t.settings.autostart}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">
                  {isDebugBuild ? t.settings.autostartDebugDisabled : t.settings.autostartDesc}
                </div>
              </div>
              <input
                type="checkbox"
                disabled={isDebugBuild}
                checked={!isDebugBuild && settings.autostart}
                onChange={(e) => onUpdate({ ...settings, autostart: e.target.checked })}
                className="h-4 w-4 accent-[var(--accent)]"
              />
            </label>

            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div>
                <div className="text-sm font-medium">{t.settings.shortcut}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.shortcutDesc}</div>
              </div>
              <kbd className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 font-mono text-xs font-medium">
                {shortcut ?? t.settings.shortcutUnbound}
              </kbd>
            </div>

            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 gap-3">
              <div>
                <div className="text-sm font-medium">{t.settings.customPins}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">{t.settings.customPinsDesc}</div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => onPickPin(false)}
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1.5 font-medium hover:opacity-85 cursor-pointer"
                >
                  {t.home.pinFile}
                </button>
                <button
                  type="button"
                  onClick={() => onPickPin(true)}
                  className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1.5 font-medium hover:opacity-85 cursor-pointer"
                >
                  {t.home.pinFolder}
                </button>
              </div>
            </div>

            <div className="flex items-center justify-between rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5">
              <div>
                <div className="text-sm font-medium">{t.settings.indexSection}</div>
                <div className="text-[var(--fg-muted)] mt-0.5">
                  {indexing
                    ? t.footer.indexing
                    : interpolate(t.footer.indexed, { count: totalIndexed })}
                </div>
              </div>
              <button
                type="button"
                disabled={indexing}
                onClick={onReindex}
                className="rounded-md bg-[var(--accent)] px-3 py-1.5 font-medium text-white hover:opacity-90 disabled:opacity-50 cursor-pointer"
              >
                {t.footer.reindex}
              </button>
            </div>

            {/* Independent Air Version & Update Checker */}
            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <div className="flex items-center gap-2 text-sm font-medium">
                    <span>{isZh ? "版本与自动更新" : "Version & Updates"}</span>
                    <span className="rounded-full border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-0.5 font-mono text-[10.5px] text-[var(--fg-muted)]">
                      v{appVersion}
                    </span>
                  </div>
                  <div className="text-[var(--fg-muted)] mt-0.5">
                    {isZh
                      ? "独立追踪 LiteLauncher Air (air-v*) 发布通道，与旧版完全隔离"
                      : "Tracks LiteLauncher Air (air-v*) releases independently"}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={checkingUpdate}
                  onClick={() => {
                    setCheckingUpdate(true);
                    invoke<UpdateCheckResult>("updater_check")
                      .then((res) => {
                        setUpdateInfo(res);
                        if (!res.hasUpdate) {
                          onToast(
                            isZh
                              ? `当前已是最新版本 v${res.currentVersion}`
                              : `Already on latest v${res.currentVersion}`
                          );
                        }
                      })
                      .catch((e) => onToast(String(e)))
                      .finally(() => setCheckingUpdate(false));
                  }}
                  className="shrink-0 rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-3 py-1.5 font-medium hover:border-[var(--accent)] disabled:opacity-50 cursor-pointer"
                >
                  {checkingUpdate
                    ? isZh
                      ? "检查中..."
                      : "Checking..."
                    : isZh
                      ? "检查更新"
                      : "Check Updates"}
                </button>
              </div>

              {updateInfo && (
                <div className="rounded-lg border border-[var(--border)] bg-[var(--bg)] p-2.5 space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-medium">
                      {updateInfo.hasUpdate ? (
                        <span className="text-[var(--accent)]">
                          {isZh
                            ? `发现新版本 v${updateInfo.latestVersion}`
                            : `New version available: v${updateInfo.latestVersion}`}
                        </span>
                      ) : (
                        <span className="text-emerald-500">
                          {isZh
                            ? `✓ 已是最新正式版 (v${updateInfo.currentVersion})`
                            : `✓ Up to date (v${updateInfo.currentVersion})`}
                        </span>
                      )}
                    </div>
                    {updateInfo.hasUpdate && updateInfo.downloadUrl && (
                      <button
                        type="button"
                        disabled={installingUpdate}
                        onClick={() => {
                          if (installingUpdate) return;
                          setInstallingUpdate(true);
                          invoke("updater_download_and_install", {
                            downloadUrl: updateInfo.downloadUrl,
                            assetName: updateInfo.assetName || `LiteLauncher-Air-${updateInfo.latestVersion}-setup.exe`,
                          }).catch((e) => {
                            setInstallingUpdate(false);
                            onToast(String(e));
                          });
                        }}
                        className="rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 disabled:opacity-50 cursor-pointer"
                      >
                        {installingUpdate
                          ? isZh
                            ? "升级中..."
                            : "Updating..."
                          : isZh
                            ? "一键下载并安装"
                            : "Download & Install"}
                      </button>
                    )}
                  </div>
                  {updateInfo.releaseNotes && (
                    <pre className="max-h-28 overflow-y-auto whitespace-pre-wrap text-[11px] text-[var(--fg-muted)] font-sans">
                      {updateInfo.releaseNotes}
                    </pre>
                  )}
                  {updateProgress && (
                    <div className="space-y-1">
                      <div className="flex justify-between text-[10.5px] text-[var(--fg-muted)]">
                        <span>{updateProgress.message}</span>
                        <span className="font-mono">{updateProgress.percent}%</span>
                      </div>
                      <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/15">
                        <div
                          className="h-full bg-[var(--accent)] transition-all"
                          style={{ width: `${updateProgress.percent}%` }}
                        />
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          </>
        )}

        {tab === "logs" && (
          <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden">
            <div className="flex items-center justify-between border-b border-[var(--border)] px-3.5 py-2.5">
              <span className="font-medium">
                {t.settings.tabLogs} ({logs.length})
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={loadLogs}
                  className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 hover:opacity-85 cursor-pointer"
                >
                  {t.settings.logsRefresh}
                </button>
                <button
                  type="button"
                  disabled={logs.length === 0}
                  onClick={() => {
                    invoke("clear_error_logs")
                      .then(() => {
                        setLogs([]);
                        onToast(t.toast.logsCleared);
                      })
                      .catch(() => {});
                  }}
                  className="rounded border border-[var(--border)] px-2 py-1 text-[var(--danger)] hover:bg-[var(--surface-subtle)] disabled:opacity-40 cursor-pointer"
                >
                  {t.settings.logsClear}
                </button>
              </div>
            </div>
            {logs.length === 0 ? (
              <div className="p-8 text-center text-[var(--fg-muted)]">{t.settings.logsEmpty}</div>
            ) : (
              <div className="divide-y divide-[var(--border)] max-h-72 overflow-y-auto">
                {logs.map((entry) => (
                  <div key={entry.id} className="px-3.5 py-2 space-y-0.5">
                    <div className="flex items-center justify-between gap-2">
                      <span className="rounded bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[11px] font-medium">
                        {entry.source}
                      </span>
                      <span className="font-mono text-[11px] text-[var(--fg-muted)]">
                        {new Date(entry.createdAt * 1000).toLocaleString()}
                      </span>
                    </div>
                    <div className="text-xs font-medium break-all">{entry.message}</div>
                    {entry.detail && (
                      <div className="text-[11px] text-[var(--fg-muted)] break-all">
                        {entry.detail}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </main>

      {/* Screenshot History Lightbox Preview */}
      {previewItem && (
        <div
          onClick={() => setPreviewId(null)}
          className="fixed inset-0 z-50 flex flex-col bg-black/82 backdrop-blur-xs"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex items-center justify-between gap-2 border-b border-white/10 bg-[#14111f]/95 px-4 py-2 text-xs text-white"
          >
            <div className="flex items-center gap-2.5 min-w-0">
              <span className="font-mono text-[11px] text-purple-300">
                {previewItem.width} × {previewItem.height}
              </span>
              <span className="text-[11px] text-white/55">
                {previewIndex + 1} / {snapHistory.length}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setPreviewActualSize((v) => !v)}
                className="rounded border border-white/15 bg-white/8 px-2 py-1 text-[11px] hover:bg-white/15 cursor-pointer"
              >
                {previewActualSize
                  ? settings.locale === "zh-CN"
                    ? "适应窗口"
                    : "Fit"
                  : settings.locale === "zh-CN"
                    ? "100% 原图"
                    : "100%"}
              </button>
              <button
                type="button"
                onClick={() => {
                  const id = previewItem.id;
                  setPreviewId(null);
                  invoke("litesnap_open_history", { id }).catch(() => {});
                }}
                className="rounded bg-[var(--accent)] px-2.5 py-1 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
              >
                {t.settings.litesnapHistoryEdit}
              </button>
              <button
                type="button"
                onClick={() =>
                  invoke("litesnap_copy_history", { id: previewItem.id })
                    .then(() => onToast(t.toast.copied))
                    .catch(() => {})
                }
                className="rounded border border-white/15 bg-white/8 px-2 py-1 text-[11px] hover:bg-white/15 cursor-pointer"
              >
                {t.settings.litesnapHistoryCopy}
              </button>
              <button
                type="button"
                onClick={() =>
                  invoke("litesnap_pin_history", { id: previewItem.id })
                    .then(loadSnapStatus)
                    .catch(() => {})
                }
                className="rounded border border-white/15 bg-white/8 px-2 py-1 text-[11px] hover:bg-white/15 cursor-pointer"
              >
                {t.settings.litesnapHistoryPin}
              </button>
              <button
                type="button"
                onClick={() => {
                  const id = previewItem.id;
                  invoke("litesnap_delete_history", { id })
                    .then(() => {
                      setSnapHistory((prev) => {
                        const next = prev.filter((x) => x.id !== id);
                        if (next.length === 0) {
                          setPreviewId(null);
                        } else {
                          const nextIdx = Math.min(previewIndex, next.length - 1);
                          setPreviewId(next[nextIdx].id);
                        }
                        return next;
                      });
                    })
                    .catch(() => {});
                }}
                className="rounded border border-rose-400/30 bg-rose-500/15 px-2 py-1 text-[11px] text-rose-300 hover:bg-rose-500/25 cursor-pointer"
              >
                ✕
              </button>
              <button
                type="button"
                onClick={() => setPreviewId(null)}
                className="rounded border border-white/15 bg-white/8 px-2.5 py-1 text-[11px] hover:bg-white/15 cursor-pointer"
              >
                {settings.locale === "zh-CN" ? "关闭 (Esc)" : "Close (Esc)"}
              </button>
            </div>
          </div>

          <div
            className={`relative flex-1 overflow-auto p-4 ${
              previewActualSize ? "flex items-start justify-center" : "flex items-center justify-center"
            }`}
          >
            {snapHistory.length > 1 && (
              <>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    const prevIdx = (previewIndex - 1 + snapHistory.length) % snapHistory.length;
                    setPreviewId(snapHistory[prevIdx].id);
                    setPreviewActualSize(false);
                  }}
                  className="fixed left-3 top-1/2 -translate-y-1/2 z-10 flex h-9 w-9 items-center justify-center rounded-full border border-white/15 bg-black/60 text-base text-white hover:bg-black/85 cursor-pointer"
                >
                  ‹
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    const nextIdx = (previewIndex + 1) % snapHistory.length;
                    setPreviewId(snapHistory[nextIdx].id);
                    setPreviewActualSize(false);
                  }}
                  className="fixed right-3 top-1/2 -translate-y-1/2 z-10 flex h-9 w-9 items-center justify-center rounded-full border border-white/15 bg-black/60 text-base text-white hover:bg-black/85 cursor-pointer"
                >
                  ›
                </button>
              </>
            )}

            {previewItem.thumbnailDataUrl && (
              <img
                src={previewItem.thumbnailDataUrl}
                alt=""
                onClick={(e) => {
                  e.stopPropagation();
                  setPreviewActualSize((v) => !v);
                }}
                className={
                  previewActualSize
                    ? "max-w-none rounded shadow-2xl cursor-zoom-out"
                    : "max-h-full max-w-full rounded object-contain shadow-2xl cursor-zoom-in"
                }
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
}
