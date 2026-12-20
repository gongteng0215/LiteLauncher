import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Locale } from "../i18n";
import type { PluginBundle } from "../types";

interface PluginRunnerProps {
  pluginId: string;
  locale: Locale;
  theme: string;
  accent: string;
  onToast: (msg: string) => void;
  onOpenMarketplace: () => void;
  onClose: () => void;
}

function readHostThemeVars(): Record<string, string> {
  const cs = getComputedStyle(document.documentElement);
  const keys = [
    "--bg",
    "--surface",
    "--surface-subtle",
    "--border",
    "--fg",
    "--fg-muted",
    "--accent",
    "--accent-soft",
    "--danger",
    "--success",
  ];
  const out: Record<string, string> = {};
  for (const k of keys) {
    const v = cs.getPropertyValue(k).trim();
    if (v) out[k] = v;
  }
  out["color-scheme"] = cs.colorScheme || "dark";
  return out;
}

function buildSandboxedHtml(
  bundle: PluginBundle,
  locale: Locale,
  themeVars: Record<string, string>
): string {
  const cssVars = Object.entries(themeVars)
    .map(([k, v]) => (k === "color-scheme" ? `color-scheme: ${v};` : `${k}: ${v};`))
    .join(" ");

  const safeManifest = JSON.stringify(bundle.manifest).replace(/</g, "\\u003c");
  const safeLocale = JSON.stringify(locale);

  const sdkBlock = `
<style id="liteair-host-theme">
:root { ${cssVars} }
* { scrollbar-width: thin; }
html, body { background: var(--bg); color: var(--fg); }
</style>
<script>
(function() {
  var _seq = 1;
  var _pending = Object.create(null);
  function rpc(method, params) {
    return new Promise(function(resolve, reject) {
      var id = _seq++;
      _pending[id] = { resolve: resolve, reject: reject };
      window.parent.postMessage({ type: "liteair:rpc", id: id, method: method, params: params || {} }, "*");
    });
  }
  window.addEventListener("message", function(ev) {
    var d = ev.data;
    if (!d || typeof d !== "object") return;
    if (d.type === "liteair:rpc-res" && _pending[d.id]) {
      var p = _pending[d.id];
      delete _pending[d.id];
      if (d.ok) p.resolve(d.result);
      else p.reject(new Error(d.error || "RPC error"));
    } else if (d.type === "liteair:theme" && d.vars) {
      var root = document.documentElement;
      Object.keys(d.vars).forEach(function(k) {
        if (k === "color-scheme") root.style.colorScheme = d.vars[k];
        else root.style.setProperty(k, d.vars[k]);
      });
    }
  });
  window.addEventListener("keydown", function(e) {
    if (e.key === "Escape") {
      window.parent.postMessage({ type: "liteair:esc" }, "*");
    }
  });
  window.LiteAir = Object.freeze({
    apiVersion: "1.0",
    locale: ${safeLocale},
    plugin: ${safeManifest},
    invoke: rpc,
    clipboard: {
      writeText: function(text) { return rpc("clipboard.writeText", { text: String(text == null ? "" : text) }); },
      readText: function() { return rpc("clipboard.readText", {}); },
      writeImageDataUrl: function(dataUrl) { return rpc("clipboard.writeImageDataUrl", { dataUrl: String(dataUrl || "") }); }
    },
    storage: {
      get: function(key) { return rpc("storage.get", { key: String(key) }); },
      set: function(key, value) { return rpc("storage.set", { key: String(key), value: String(value == null ? "" : value) }); },
      remove: function(key) { return rpc("storage.remove", { key: String(key) }); }
    },
    system: {
      openUrl: function(url) { return rpc("system.openUrl", { url: String(url) }); },
      listPorts: function() { return rpc("system.listPorts", {}); },
      killProcess: function(pid) { return rpc("system.killProcess", { pid: Number(pid) }); },
      getHardwareInfo: function() { return rpc("system.getHardwareInfo", {}); },
      getHardwareDetailed: function(forceRefresh) { return rpc("system.getHardwareDetailed", { forceRefresh: Boolean(forceRefresh) }); },
      saveTextFile: function(opts) { return rpc("system.saveTextFile", opts || {}); },
      savePngDataUrl: function(opts) { return rpc("system.savePngDataUrl", opts || {}); },
      pickFile: function(title) { return rpc("system.pickFile", { title: title || "Select File" }); },
      hashFile: function(path) { return rpc("system.hashFile", { path: String(path) }); }
    },
    ui: {
      toast: function(message) { window.parent.postMessage({ type: "liteair:toast", message: String(message || "") }, "*"); },
      close: function() { window.parent.postMessage({ type: "liteair:close" }, "*"); }
    }
  });
})();
</script>`;

  const raw = bundle.html;
  if (/<head[^>]*>/i.test(raw)) {
    return raw.replace(/<head[^>]*>/i, (m) => `${m}\n${sdkBlock}`);
  }
  return `<!doctype html><html><head><meta charset="UTF-8" />${sdkBlock}</head><body>${raw}</body></html>`;
}

export function PluginRunner({
  pluginId,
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
    return buildSandboxedHtml(bundle, locale, readHostThemeVars());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bundle, locale, reloadNonce]);

  // Push live theme changes to running plugin iframe without reloading state.
  useEffect(() => {
    const win = iframeRef.current?.contentWindow;
    if (!win) return;
    const id = requestAnimationFrame(() => {
      win.postMessage({ type: "liteair:theme", vars: readHostThemeVars() }, "*");
    });
    return () => cancelAnimationFrame(id);
  }, [theme, accent]);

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
      if (msg.type === "liteair:rpc" && typeof msg.id === "number" && typeof msg.method === "string") {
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
