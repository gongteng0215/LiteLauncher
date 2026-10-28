import type { BrowserWindow } from "electron";

type LauncherIntent = { generation: number; rendererId?: number };
const intents = new WeakMap<BrowserWindow, LauncherIntent>();

function getIntent(window: BrowserWindow): LauncherIntent {
  let intent = intents.get(window);
  if (!intent) {
    intent = { generation: 0 };
    intents.set(window, intent);
  }
  return intent;
}

export function advanceLauncherWindowIntent(window: BrowserWindow): number {
  return ++getIntent(window).generation;
}

export function getRendererLauncherIntent(window: BrowserWindow): number | undefined {
  return getIntent(window).rendererId;
}

export function noteRendererLauncherIntent(window: BrowserWindow, rendererId: unknown): void {
  if (typeof rendererId !== "number" || !Number.isSafeInteger(rendererId) || rendererId < 0) return;
  const intent = getIntent(window);
  intent.rendererId = rendererId;
  intent.generation++;
}

export function isCurrentLauncherWindowIntent(window: BrowserWindow, generation: number, rendererId?: number): boolean {
  const intent = getIntent(window);
  return !window.isDestroyed() && intent.generation === generation &&
    (rendererId === undefined || intent.rendererId === rendererId);
}
