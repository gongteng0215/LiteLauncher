import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Locale } from "../i18n";
import { buildSandboxedHtml, readHostThemeVars } from "../plugins/sdkBridge";
import type { PluginBundle } from "../types";

interface PluginRunnerProps {
  pluginId: string;
  initialNoteId?: string | null;
  locale: Locale;
  theme: string;
  accent: string;
  onToast: (msg: string) => void;
  onOpenMarketplace: () => void;
  onClose: () => void;
}

export function PluginRunner({
  pluginId,
  initialNoteId,
  locale,
  theme,
  accent,
  onToast,
  onOpenMarketplace,
  onClose,
}: PluginRunnerProps) {
  const [bundle, setBundle] = useState<PluginBundle | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const isZh = locale === "zh-CN";

  const loadBundle = useCallback(() => {
    setError(null);
    invoke<PluginBundle>("plugins_load_bundle", { pluginId })
      .then((b) => setBundle(b))
      .catch((e) => setError(String(e)));
  }, [pluginId]);

  useEffect(() => {
    loadBundle();
  }, [loadBundle, reloadNonce]);

  const srcDoc = useMemo(() => {
    if (!bundle) return "";
    return buildSandboxedHtml(bundle, locale, readHostThemeVars(), {
      launchContext: initialNoteId ? { noteId: initialNoteId } : null,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bundle, locale, reloadNonce, initialNoteId]);

  // Push live theme changes to running plugin iframe without reloading state.
  useEffect(() => {
    const win = iframeRef.current?.contentWindow;
    if (!win) return;
    const id = requestAnimationFrame(() => {
      win.postMessage({ type: "liteair:theme", vars: readHostThemeVars() }, "*");
    });
    return () => cancelAnimationFrame(id);
  }, [theme, accent]);

  // Live-sync plugin storage / reminders changes from floating widgets or reminder popups.
  useEffect(() => {
    const p = listen<{ pluginId?: string; key?: string; source?: string }>(
      "plugins:data-changed",
      (ev) => {
        if (ev.payload?.pluginId && ev.payload.pluginId !== pluginId) return;
        iframeRef.current?.contentWindow?.postMessage(
          { type: "liteair:data-changed", detail: ev.payload ?? {} },
          "*"
        );
      }
    );
    return () => {
      p.then((u) => u()).catch(() => {});
    };
  }, [pluginId]);

  // Permission-checked JSON-RPC bridge between sandboxed iframe and Rust host.
  useEffect(() => {
    const onMessage = (ev: MessageEvent) => {
      if (!iframeRef.current || ev.source !== iframeRef.current.contentWindow) return;
      const msg = ev.data;
      if (!msg || typeof msg !== "object") return;

      if (msg.type === "liteair:toast") {
        if (typeof msg.message === "string" && msg.message.trim()) {
          onToast(msg.message);
        }
        return;
      }
      if (msg.type === "liteair:close" || msg.type === "liteair:esc") {
        onClose();
        return;
      }
      if (
        msg.type === "liteair:rpc" &&
        typeof msg.id === "number" &&
        typeof msg.method === "string"
      ) {
        const reply = (ok: boolean, result?: unknown, errMsg?: string) => {
          iframeRef.current?.contentWindow?.postMessage(
            { type: "liteair:rpc-res", id: msg.id, ok, result, error: errMsg },
            "*"
          );
        };
        invoke<unknown>("plugins_rpc", {
          pluginId,
          method: msg.method,
          params: msg.params ?? {},
        })
          .then((res) => reply(true, res))
          .catch((e) => reply(false, undefined, String(e)));
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [pluginId, onToast, onClose]);

  const title = bundle
    ? locale === "zh-CN"
      ? bundle.manifest.name["zh-CN"] || bundle.manifest.name["en-US"]
      : bundle.manifest.name["en-US"] || bundle.manifest.name["zh-CN"]
    : pluginId;

  return (
    <div className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)]">
      <header className="flex items-center justify-between border-b border-[var(--border)] bg-[var(--surface)] px-3.5 py-2.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs text-[var(--fg)] hover:opacity-85 cursor-pointer shrink-0"
          >
            ← {isZh ? "返回" : "Back"}
          </button>
          <span className="truncate text-sm font-semibold">{title}</span>
          {bundle && (
            <span className="shrink-0 rounded bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--fg-muted)]">
              v{bundle.manifest.version}
            </span>
          )}
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => setReloadNonce((n) => n + 1)}
            title={isZh ? "重新加载插件" : "Reload plugin"}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-xs text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
          >
            {isZh ? "刷新" : "Reload"}
          </button>
          <button
            type="button"
            onClick={onOpenMarketplace}
            className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-xs text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
          >
            {isZh ? "插件市场" : "Market"}
          </button>
        </div>
      </header>

      <div className="relative flex-1 overflow-hidden">
        {error ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
            <div className="text-sm font-medium text-[var(--danger)]">{error}</div>
            <button
              type="button"
              onClick={onOpenMarketplace}
              className="rounded-md bg-[var(--accent)] px-3 py-1.5 text-xs font-medium text-white hover:opacity-90 cursor-pointer"
            >
              {isZh ? "打开插件市场" : "Open Marketplace"}
            </button>
          </div>
        ) : bundle ? (
          <iframe
            key={`${pluginId}:${reloadNonce}`}
            ref={iframeRef}
            title={title}
            sandbox="allow-scripts allow-forms"
            srcDoc={srcDoc}
            className="block h-full w-full border-0 bg-[var(--bg)]"
          />
        ) : (
          <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
            {isZh ? "正在加载插件..." : "Loading plugin..."}
          </div>
        )}
      </div>
    </div>
  );
}
