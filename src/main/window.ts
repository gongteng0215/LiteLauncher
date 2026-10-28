import { BrowserWindow, ipcMain, screen } from "electron";
import path from "node:path";

import { IPC_CHANNELS } from "../shared/channels";
import { resolveBundledAppIconPath } from "./app-icon";
import { reportMainErrorLog } from "./error-log-reporter";
import { advanceLauncherWindowIntent, getRendererLauncherIntent, isCurrentLauncherWindowIntent } from "./launcher-intent";

const COMPACT_WINDOW_WIDTH = 960;
const COMPACT_WINDOW_HEIGHT = 640;
const COMPACT_WINDOW_MAX_WIDTH = 1400;
const COMPACT_WINDOW_MAX_HEIGHT = 900;
const COMPACT_WINDOW_WIDTH_RATIO = 0.78;
const COMPACT_WINDOW_HEIGHT_RATIO = 0.72;

const CASHFLOW_WINDOW_WIDTH = 1040;
const CASHFLOW_WINDOW_HEIGHT = 680;
const CASHFLOW_WINDOW_MAX_WIDTH = 1680;
const CASHFLOW_WINDOW_MAX_HEIGHT = 980;
const CASHFLOW_WINDOW_WIDTH_RATIO = 0.88;
const CASHFLOW_WINDOW_HEIGHT_RATIO = 0.82;

const MIN_WINDOW_WIDTH = 960;
const MIN_WINDOW_HEIGHT = 640;
const WINDOW_WORKAREA_MARGIN_X = 40;
const WINDOW_WORKAREA_MARGIN_Y = 60;

export type WindowSizePreset = "compact" | "cashflow";
export type LauncherWindowShowTrigger =
  | "manual"
  | "global-shortcut"
  | "tray-click"
  | "tray-menu"
  | "tray-double-click"
  | "startup-e2e"
  | "second-instance"
  | "second-instance-dev-reload"
  | "litesnap-ocr"
  | "litesnap-translate";

export interface LauncherWindowDiagnosticEvent {
  trigger: LauncherWindowShowTrigger;
  phase: "show-immediate-state" | "show-recovery-state" | "show-recovery-skipped";
  isVisible: boolean;
  isAlwaysOnTop: boolean;
  isFocused: boolean;
  retryDelayMs?: number;
  note?: string;
}

export interface ShowLauncherWindowOptions {
  trigger?: LauncherWindowShowTrigger;
  reportDiagnostic?: (event: LauncherWindowDiagnosticEvent) => void;
}

function clampWindowDimension(
  target: number,
  min: number,
  max: number,
  available: number
): number {
  const safeAvailable = Math.max(320, Math.floor(available));
  const safeMax = Math.min(max, safeAvailable);
  if (safeMax < min) {
    return safeMax;
  }
  return Math.max(min, Math.min(Math.round(target), safeMax));
}

function getDisplayForCursor() {
  const cursorPoint = screen.getCursorScreenPoint();
  return screen.getDisplayNearestPoint(cursorPoint);
}

function getPresetSize(preset: WindowSizePreset): [number, number] {
  const targetDisplay = getDisplayForCursor();
  const areaWidth = targetDisplay.workArea.width;
  const areaHeight = targetDisplay.workArea.height;
  const availableWidth = areaWidth - WINDOW_WORKAREA_MARGIN_X;
  const availableHeight = areaHeight - WINDOW_WORKAREA_MARGIN_Y;

  if (preset === "cashflow") {
    return [
      clampWindowDimension(
        areaWidth * CASHFLOW_WINDOW_WIDTH_RATIO,
        CASHFLOW_WINDOW_WIDTH,
        CASHFLOW_WINDOW_MAX_WIDTH,
        availableWidth
      ),
      clampWindowDimension(
        areaHeight * CASHFLOW_WINDOW_HEIGHT_RATIO,
        CASHFLOW_WINDOW_HEIGHT,
        CASHFLOW_WINDOW_MAX_HEIGHT,
        availableHeight
      )
    ];
  }

  return [
    clampWindowDimension(
      areaWidth * COMPACT_WINDOW_WIDTH_RATIO,
      COMPACT_WINDOW_WIDTH,
      COMPACT_WINDOW_MAX_WIDTH,
      availableWidth
    ),
    clampWindowDimension(
      areaHeight * COMPACT_WINDOW_HEIGHT_RATIO,
      COMPACT_WINDOW_HEIGHT,
      COMPACT_WINDOW_MAX_HEIGHT,
      availableHeight
    )
  ];
}

function centerWindow(window: BrowserWindow): void {
  const targetDisplay = getDisplayForCursor();
  const { x, y, width, height } = targetDisplay.workArea;
  const [windowWidth, windowHeight] = window.getSize();

  const targetX = Math.round(x + (width - windowWidth) / 2);
  const targetY = Math.round(y + (height - windowHeight) / 2);

  window.setPosition(targetX, targetY);
}

function getLauncherWindowState(window: BrowserWindow): Pick<
  LauncherWindowDiagnosticEvent,
  "isVisible" | "isAlwaysOnTop" | "isFocused"
> {
  if (window.isDestroyed()) {
    return {
      isVisible: false,
      isAlwaysOnTop: false,
      isFocused: false
    };
  }

  return {
    isVisible: window.isVisible(),
    isAlwaysOnTop: window.isAlwaysOnTop(),
    isFocused: window.isFocused()
  };
}

function reportLauncherDiagnostic(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions,
  phase: LauncherWindowDiagnosticEvent["phase"],
  note?: string,
  retryDelayMs?: number
): void {
  const { reportDiagnostic, trigger = "manual" } = options;
  if (!reportDiagnostic) {
    return;
  }

  const state = getLauncherWindowState(window);
  reportDiagnostic({
    trigger,
    phase,
    ...state,
    retryDelayMs,
    note
  });
}

function reportIfTopmostStateLooksWrong(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions,
  phase: LauncherWindowDiagnosticEvent["phase"],
  note: string,
  retryDelayMs?: number
): void {
  const state = getLauncherWindowState(window);
  if (state.isVisible && state.isAlwaysOnTop) {
    return;
  }

  reportLauncherDiagnostic(window, options, phase, note, retryDelayMs);
}

function scheduleTopmostRecovery(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions,
  delayMs: number
): void {
  setTimeout(() => {
    if (window.isDestroyed()) {
      reportLauncherDiagnostic(
        window,
        options,
        "show-recovery-skipped",
        `window destroyed before ${delayMs}ms recovery`,
        delayMs
      );
      return;
    }
    if (!window.isVisible()) {
      reportLauncherDiagnostic(
        window,
        options,
        "show-recovery-skipped",
        `window hidden before ${delayMs}ms recovery`,
        delayMs
      );
      return;
    }

    window.setAlwaysOnTop(true);
    window.moveTop();
    window.webContents.send(IPC_CHANNELS.focusInput);

    reportIfTopmostStateLooksWrong(
      window,
      options,
      "show-recovery-state",
      `launcher remained non-topmost after ${delayMs}ms recovery`,
      delayMs
    );
  }, delayMs);
}

function getCenteredBounds(
  window: BrowserWindow,
  width: number,
  height: number
): { x: number; y: number; width: number; height: number } {
  const targetDisplay = getDisplayForCursor();
  const { x, y, width: areaWidth, height: areaHeight } = targetDisplay.workArea;
  const centeredX = Math.round(x + (areaWidth - width) / 2);
  const centeredY = Math.round(y + (areaHeight - height) / 2);
  return {
    x: centeredX,
    y: centeredY,
    width,
    height
  };
}

export function applyLauncherWindowSizePreset(
  window: BrowserWindow,
  preset: WindowSizePreset
): void {
  if (window.isDestroyed()) {
    return;
  }

  const [targetWidth, targetHeight] = getPresetSize(preset);
  const [currentWidth, currentHeight] = window.getSize();
  if (currentWidth !== targetWidth || currentHeight !== targetHeight) {
    const wasResizable = window.isResizable();
    if (!wasResizable) {
      window.setResizable(true);
    }

    const bounds = getCenteredBounds(window, targetWidth, targetHeight);
    window.setBounds(bounds);

    if (!wasResizable) {
      window.setResizable(false);
    }
    return;
  }

  centerWindow(window);
}

export function createLauncherWindow(): BrowserWindow {
  const iconPath = resolveBundledAppIconPath();
  const [initialWidth, initialHeight] = getPresetSize("compact");
  const window = new BrowserWindow({
    width: initialWidth,
    height: initialHeight,
    frame: false,
    minWidth: MIN_WINDOW_WIDTH,
    minHeight: MIN_WINDOW_HEIGHT,
    resizable: false,
    show: false,
    minimizable: false,
    maximizable: false,
    alwaysOnTop: true,
    skipTaskbar: true,
    backgroundColor: "#100d22",
    icon: iconPath,
    webPreferences: {
      preload: path.join(__dirname, "../preload/index.js"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false
    }
  });

  window.loadFile(path.join(__dirname, "../renderer/index.html"));
  return window;
}

export function showLauncherWindow(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions = {}
): void {
  void showLauncherWindowAsync(window, options);
}

let lastHomeResetTimeoutLogAt = 0;
let launcherPrepareRequestId = 0;

/**
 * Ask the renderer to restore Command Center home synchronously.
 * Must NOT wait on requestAnimationFrame — rAF often never fires while the
 * BrowserWindow is hidden, which would permanently block the next show().
 */
export async function prepareLauncherHomeBeforeHide(
  window: BrowserWindow,
  interactionId?: number
): Promise<boolean> {
  if (window.isDestroyed() || window.webContents.isDestroyed()) {
    return false;
  }

  const requestId = ++launcherPrepareRequestId;
  const expectedIntentId = interactionId ?? getRendererLauncherIntent(window);
  const timeoutMs = interactionId === undefined ? 80 : 250;
  const requestDeadline = Date.now() + timeoutMs;
  const ackPromise = new Promise<boolean | null>((resolve) => {
    const timer = setTimeout(() => {
      ipcMain.removeListener(IPC_CHANNELS.prepareHideAck, onAck);
      resolve(null);
    }, timeoutMs);

    const onAck = (
      event: Electron.IpcMainEvent,
      ackId: unknown,
      accepted?: unknown
    ): void => {
      if (event.sender !== window.webContents || ackId !== requestId) {
        return;
      }
      clearTimeout(timer);
      ipcMain.removeListener(IPC_CHANNELS.prepareHideAck, onAck);
      resolve(accepted !== false);
    };

    ipcMain.on(IPC_CHANNELS.prepareHideAck, onAck);
    try {
      window.webContents.send(IPC_CHANNELS.prepareHide, requestId, expectedIntentId, requestDeadline);
    } catch {
      clearTimeout(timer);
      ipcMain.removeListener(IPC_CHANNELS.prepareHideAck, onAck);
      resolve(null);
    }
  });

  // executeJavaScript may never settle while Chromium is busy or suspended.
  // The IPC acknowledgement/deadline must bound the entire reset, not merely
  // the wait after that JavaScript promise has already completed.
  void Promise.resolve().then(() => {
    if (window.isDestroyed() || window.webContents.isDestroyed()) return;
    return window.webContents.executeJavaScript(
      `(() => {
        if (Date.now() > ${requestDeadline}) return false;
        try {
          if (typeof window.__LL_PREPARE_HIDE__ === "function") {
            window.__LL_PREPARE_HIDE__(${expectedIntentId ?? "undefined"}, ${requestDeadline});
          }
        } catch (_) {}
        return true;
      })()`,
      true
    );
  }).catch(() => {
    // IPC ack / clearInput remain the fallback reset path.
  });

  const acknowledged = await ackPromise;
  if (acknowledged === null && !window.isDestroyed() && window.isVisible() && Date.now() - lastHomeResetTimeoutLogAt > 30_000) {
    lastHomeResetTimeoutLogAt = Date.now();
    reportMainErrorLog({ scope: "main", level: "warn", message: "启动器界面复位超时，已结束等待并校验当前操作", context: `windowId=${window.id}; timeoutMs=${timeoutMs}` });
  }
  // A rejection vetoes hiding. A busy renderer must not strand a successful
  // launch: on timeout the caller still checks the main-process generation and
  // renderer interaction ID before hiding. Expired reset messages cannot later
  // reset a reopened view.
  return acknowledged !== false;
}

function setWindowOpacitySafe(window: BrowserWindow, opacity: number): void {
  if (window.isDestroyed()) {
    return;
  }
  try {
    window.setOpacity(opacity);
  } catch {
    // Older platforms may reject opacity changes; ignore.
  }
}

const launcherHidesInFlight = new WeakMap<BrowserWindow, Promise<void>>();

/**
 * Reset renderer to home, then hide. Always restore opacity to 1 before hide —
 * on Windows, a window hidden at opacity 0 often cannot be shown again.
 */
export async function hideLauncherWindow(
  window: BrowserWindow,
  guard?: { isCurrent: () => boolean; interactionId?: number }
): Promise<void> {
  if (window.isDestroyed()) return;
  const generation = guard ? undefined : advanceLauncherWindowIntent(window);
  const mayHide = (): boolean => !window.isDestroyed() && (guard
    ? guard.isCurrent()
    : isCurrentLauncherWindowIntent(window, generation!));
  if (!mayHide()) {
    return;
  }
  const pendingHide = launcherHidesInFlight.get(window);
  if (pendingHide) {
    await pendingHide;
    if (!mayHide()) return;
  }

  const hideOperation = (async () => {
    const prepared = await prepareLauncherHomeBeforeHide(window, guard?.interactionId);
    if (!mayHide() || !prepared) {
      return;
    }

    applyLauncherWindowSizePreset(window, "compact");
    setWindowOpacitySafe(window, 1);
    if (!window.isDestroyed() && window.isVisible()) {
      window.hide();
    }
  })();

  launcherHidesInFlight.set(window, hideOperation);
  try {
    await hideOperation;
  } finally {
    if (launcherHidesInFlight.get(window) === hideOperation) launcherHidesInFlight.delete(window);
  }
}

/**
 * Show the launcher immediately. Do not await hidden-window paint work before
 * show() — that previously hung Alt+Space on the second invoke.
 */
export async function showLauncherWindowAsync(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions = {}
): Promise<void> {
  if (window.isDestroyed()) {
    return;
  }
  advanceLauncherWindowIntent(window);

  const pendingHide = launcherHidesInFlight.get(window);
  if (pendingHide) await pendingHide;
  if (window.isDestroyed()) {
    return;
  }

  applyLauncherWindowSizePreset(window, "compact");
  // Critical on Windows: never show while opacity is still 0 from a prior hide.
  setWindowOpacitySafe(window, 1);

  centerWindow(window);
  window.setAlwaysOnTop(true);
  window.show();
  window.setAlwaysOnTop(true);
  window.moveTop();
  window.focus();
  window.webContents.focus();

  // Best-effort home sync after the window is visible again (rAF-safe).
  void prepareLauncherHomeBeforeHide(window);

  window.webContents.send(IPC_CHANNELS.focusInput);
  reportIfTopmostStateLooksWrong(
    window,
    options,
    "show-immediate-state",
    "launcher show completed without visible topmost state"
  );
  scheduleTopmostRecovery(window, options, 80);
}

export function toggleLauncherWindow(
  window: BrowserWindow,
  options: ShowLauncherWindowOptions = {}
): void {
  if (window.isVisible()) {
    void hideLauncherWindow(window);
    return;
  }

  applyLauncherWindowSizePreset(window, "compact");
  void showLauncherWindowAsync(window, options);
}
