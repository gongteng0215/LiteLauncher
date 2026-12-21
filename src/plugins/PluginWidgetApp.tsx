import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useMemo, useRef, useState } from "react";
import type { AppSettings, PluginBundle } from "../types";
import { normalizeLocale, type Locale } from "../i18n";
import {
  applyHostTheme,
  buildSandboxedHtml,
  readHostThemeVars,
  type PluginWidgetRecord,
} from "./sdkBridge";

interface WidgetContextResponse {
  widget: PluginWidgetRecord;
  bundle: PluginBundle;
  locale: string;
  settings: AppSettings;
}

function getWidgetIdFromHash(): string {
  const hash = window.location.hash;
  const qIdx = hash.indexOf("?");
  if (qIdx < 0) return "";
  const params = new URLSearchParams(hash.slice(qIdx + 1));
  return params.get("widgetId") || "";
}

export default function PluginWidgetApp() {
  const widgetId = useMemo(getWidgetIdFromHash, []);
  const [ctx, setCtx] = useState<WidgetContextResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const iframeRef = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    const rootEl = document.getElementById("root");
    if (rootEl) rootEl.style.background = "transparent";
    if (!widgetId) {
      setError("Missing widgetId");
      return;
    }
    invoke<WidgetContextResponse>("widgets_get_context", { widgetId })
      .then((res) => {
        applyHostTheme(res.settings.theme, res.settings.accent);
        setCtx(res);
      })
      .catch((e) => setError(String(e)));
  }, [widgetId]);

  const locale: Locale = normalizeLocale(ctx?.locale);

  const srcDoc = useMemo(() => {
    if (!ctx) return "";
    return buildSandboxedHtml(ctx.bundle, locale, readHostThemeVars(), {
      widget: ctx.widget,
      disableEscClose: true,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ctx?.bundle, locale]);

  // Listen to host data sync, widget updates, and theme updates.
  useEffect(() => {
    if (!ctx) return;
    const unlisteners = [
      listen<{ pluginId?: string; key?: string; source?: string }>(
        "plugins:data-changed",
        (ev) => {
          if (ev.payload?.pluginId && ev.payload.pluginId !== ctx.widget.pluginId) return;
          iframeRef.current?.contentWindow?.postMessage(
            { type: "liteair:data-changed", detail: ev.payload ?? {} },
            "*"
          );
        }
      ),
      listen<PluginWidgetRecord>("widgets:updated", (ev) => {
        if (ev.payload.widgetId !== ctx.widget.widgetId) return;
        let payload: unknown = {};
        try {
          payload = JSON.parse(ev.payload.payloadJson || "{}");
        } catch {
          payload = {};
        }
        iframeRef.current?.contentWindow?.postMessage(
          { type: "liteair:widget-updated", widget: { ...ev.payload, payload } },
          "*"
        );
      }),
      listen<AppSettings>("launcher:settings-updated", (ev) => {
        applyHostTheme(ev.payload.theme, ev.payload.accent);
        requestAnimationFrame(() => {
          iframeRef.current?.contentWindow?.postMessage(
            { type: "liteair:theme", vars: readHostThemeVars() },
            "*"
          );
        });
      }),
    ];
    return () => {
      for (const p of unlisteners) {
        p.then((u) => u()).catch(() => {});
      }
    };
  }, [ctx]);

  // Bridge sandboxed iframe RPC & native window dragging.
  useEffect(() => {
    if (!ctx) return;
    const pluginId = ctx.widget.pluginId;
    const onMessage = (ev: MessageEvent) => {
      if (!iframeRef.current || ev.source !== iframeRef.current.contentWindow) return;
      const msg = ev.data;
      if (!msg || typeof msg !== "object") return;

      if (msg.type === "liteair:drag") {
        getCurrentWindow().startDragging().catch(() => {});
        return;
      }
      if (msg.type === "liteair:toast") {
        if (typeof msg.message === "string" && msg.message.trim()) {
          setToast(msg.message);
          window.setTimeout(() => setToast(null), 2200);
        }
        return;
      }
      if (msg.type === "liteair:close") {
        invoke("widgets_close", { widgetId }).catch(() => {});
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
  }, [ctx, widgetId]);

  if (error) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center gap-2 bg-[#14111d] p-4 text-center text-xs text-rose-400">
        <div>{error}</div>
        <button
          type="button"
          onClick={() => invoke("widgets_close", { widgetId }).catch(() => {})}
          className="rounded bg-white/10 px-3 py-1 text-white"
        >
          关闭
        </button>
      </div>
    );
  }

  return (
    <div className="relative h-screen w-screen overflow-hidden bg-transparent">
      {ctx ? (
        <iframe
          ref={iframeRef}
          title={ctx.widget.title}
          sandbox="allow-scripts allow-forms"
          srcDoc={srcDoc}
          className="block h-full w-full border-0 bg-transparent"
        />
      ) : (
        <div className="flex h-full items-center justify-center text-xs text-[var(--fg-muted)]">
          Loading...
        </div>
      )}
      {toast && (
        <div className="pointer-events-none fixed bottom-2.5 left-1/2 -translate-x-1/2 rounded-full bg-black/80 px-3 py-1 text-[11px] text-white shadow-lg">
          {toast}
        </div>
      )}
    </div>
  );
}
