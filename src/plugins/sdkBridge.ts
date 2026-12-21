import type { Locale } from "../i18n";
import type { PluginBundle } from "../types";

export interface PluginWidgetRecord {
  widgetId: string;
  pluginId: string;
  entry: string;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
  alwaysOnTop: boolean;
  desktopLayer: boolean;
  opacity: number;
  collapsed: boolean;
  locked: boolean;
  payloadJson: string;
  isOpen: boolean;
  updatedAt: number;
}

export function applyHostTheme(theme: string, accent: string): void {
  const root = document.documentElement;
  root.setAttribute("data-theme", theme || "dark");
  if (accent) {
    root.style.setProperty("--accent", accent);
  }
}

export function readHostThemeVars(): Record<string, string> {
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

export function buildSandboxedHtml(
  bundle: PluginBundle,
  locale: Locale,
  themeVars: Record<string, string>,
  options?: {
    widget?: PluginWidgetRecord | null;
    launchContext?: Record<string, unknown> | null;
    disableEscClose?: boolean;
  }
): string {
  const cssVars = Object.entries(themeVars)
    .map(([k, v]) => (k === "color-scheme" ? `color-scheme: ${v};` : `${k}: ${v};`))
    .join(" ");

  const safeManifest = JSON.stringify(bundle.manifest).replace(/</g, "\\u003c");
  const safeLocale = JSON.stringify(locale);
  let parsedWidget: unknown = null;
  if (options?.widget) {
    let payload: unknown = {};
    try {
      payload = JSON.parse(options.widget.payloadJson || "{}");
    } catch {
      payload = {};
    }
    parsedWidget = { ...options.widget, payload };
  }
  const safeWidget = JSON.stringify(parsedWidget).replace(/</g, "\\u003c");
  const safeLaunchCtx = JSON.stringify(options?.launchContext ?? null).replace(/</g, "\\u003c");
  const disableEsc = Boolean(options?.disableEscClose);

  const sdkBlock = `
<style id="liteair-host-theme">
:root { ${cssVars} }
* { scrollbar-width: thin; }
html, body { background: ${options?.widget ? "transparent" : "var(--bg)"}; color: var(--fg); }
</style>
<script>
(function() {
  var _seq = 1;
  var _pending = Object.create(null);
  var _dataListeners = [];
  var _widgetListeners = [];
  var _currentWidget = ${safeWidget};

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
    } else if (d.type === "liteair:data-changed") {
      _dataListeners.forEach(function(fn) { try { fn(d.detail || {}); } catch (_) {} });
    } else if (d.type === "liteair:widget-updated" && d.widget) {
      _currentWidget = d.widget;
      _widgetListeners.forEach(function(fn) { try { fn(d.widget); } catch (_) {} });
    }
  });

  ${
    disableEsc
      ? ""
      : `window.addEventListener("keydown", function(e) {
    if (e.key === "Escape") {
      window.parent.postMessage({ type: "liteair:esc" }, "*");
    }
  });`
  }

  window.LiteAir = Object.freeze({
    apiVersion: "1.1",
    locale: ${safeLocale},
    plugin: ${safeManifest},
    get widget() { return _currentWidget; },
    launchContext: ${safeLaunchCtx},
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
    reminders: {
      list: function() { return rpc("reminders.list", {}); },
      upsert: function(item) { return rpc("reminders.upsert", item || {}); },
      remove: function(id) { return rpc("reminders.remove", { id: String(id) }); },
      removeByNote: function(noteId) { return rpc("reminders.removeByNote", { noteId: String(noteId) }); },
      snooze: function(id, minutes) { return rpc("reminders.snooze", { id: String(id), minutes: Number(minutes || 15) }); },
      complete: function(id) { return rpc("reminders.complete", { id: String(id) }); },
      test: function(opts) { return rpc("reminders.test", opts || {}); }
    },
    widgets: {
      list: function() { return rpc("widgets.list", {}); },
      open: function(spec) { return rpc("widgets.open", spec || {}); },
      update: function(widgetId, patch) { return rpc("widgets.update", { widgetId: String(widgetId), patch: patch || {} }); },
      close: function(widgetId) { return rpc("widgets.close", { widgetId: String(widgetId) }); },
      openMainPlugin: function(noteId) { return rpc("widgets.openMainPlugin", { noteId: noteId ? String(noteId) : "" }); }
    },
    window: {
      startDragging: function() { window.parent.postMessage({ type: "liteair:drag" }, "*"); }
    },
    events: {
      onDataChanged: function(fn) {
        if (typeof fn === "function") _dataListeners.push(fn);
        return function() { _dataListeners = _dataListeners.filter(function(f) { return f !== fn; }); };
      },
      onWidgetUpdated: function(fn) {
        if (typeof fn === "function") _widgetListeners.push(fn);
        return function() { _widgetListeners = _widgetListeners.filter(function(f) { return f !== fn; }); };
      }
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
