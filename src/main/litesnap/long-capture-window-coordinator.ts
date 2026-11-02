import { BrowserWindow, type Display } from "electron";

import type { LiteSnapOverlaySelection } from "../../shared/litesnap";
import { evaluateLiteSnapWindowScript } from "./overlay-lifecycle-service";
import {
  createLiteSnapLongCaptureController,
  createLiteSnapLongCaptureGuide
} from "./overlay-window";

const GUIDE_BORDER_OUTSET = 4;
const STACK_WATCH_INTERVAL_MS = 750;

export class LiteSnapLongCaptureWindowCoordinator {
  private controllerWindow: BrowserWindow | null = null;
  private guideWindow: BrowserWindow | null = null;
  private stackWatchTimer: NodeJS.Timeout | null = null;
  private maskReady = false;
  private onUnexpectedClose: ((failed?: boolean) => void) | null = null;
  private readonly expectedCloses = new WeakSet<BrowserWindow>();

  public get controller(): BrowserWindow | null {
    return this.controllerWindow;
  }

  public get guide(): BrowserWindow | null {
    return this.guideWindow;
  }

  public get isMaskReady(): boolean {
    return this.maskReady;
  }

  public async open(
    display: Display,
    selection: LiteSnapOverlaySelection,
    onUnexpectedClose?: (failed?: boolean) => void
  ): Promise<void> {
    this.stopWatch();
    this.maskReady = false;
    this.onUnexpectedClose = onUnexpectedClose ?? null;
    this.prepareGuide(display, selection);
    this.prepareController(display, selection);
    // A native HWND existing is not sufficient: the visible controls and their
    // preload bridge must finish loading before startup can report success.
    await Promise.all([this.guideWindow!, this.controllerWindow!].map(async window => {
      const ready = await evaluateLiteSnapWindowScript(window, `new Promise(resolve => {
        const startedAt = Date.now();
        const poll = () => {
          if (document.documentElement.dataset.longCaptureReady === "true" &&
              typeof window.launcher?.liteSnapControlLongCapture === "function") { resolve(true); return; }
          if (Date.now() - startedAt >= 1500) { resolve(false); return; }
          setTimeout(poll, 16);
        };
        poll();
      })`, 2500);
      if (ready !== true) throw new Error("长截图控制界面未就绪");
    }));
  }

  public async revealMask(
    overlayWindow: BrowserWindow,
    isSessionActive: () => boolean
  ): Promise<boolean> {
    if (overlayWindow.isDestroyed() || overlayWindow.webContents.isDestroyed()) {
      return false;
    }
    overlayWindow.setIgnoreMouseEvents(true);
    overlayWindow.setFocusable(false);
    overlayWindow.setOpacity(0);
    overlayWindow.showInactive();
    const ready = await evaluateLiteSnapWindowScript(overlayWindow,
      `new Promise((resolve) => {
        const startedAt = Date.now();
        const poll = () => {
          const root = document.getElementById("litesnap-overlay");
          const dim = document.getElementById("litesnap-dim");
          const dimParts = ["top", "right", "bottom", "left"]
            .map((name) => document.getElementById("litesnap-dim-" + name));
          const partsPainted = dimParts.every((part) => {
            if (!part) return false;
            const color = getComputedStyle(part).backgroundColor;
            return color !== "transparent" && color !== "rgba(0, 0, 0, 0)";
          });
          if (
            root?.dataset.longCaptureGuide === "true" &&
            root.dataset.longCaptureMaskReady === "true" &&
            getComputedStyle(root).backgroundImage === "none" &&
            dim &&
            !dim.hidden &&
            partsPainted
          ) {
            setTimeout(() => resolve(true), 32);
            return;
          }
          if (Date.now() - startedAt >= 1500) {
            resolve(false);
            return;
          }
          setTimeout(poll, 16);
        };
        poll();
      });`,
      2000
    ).catch(() => false);
    if (!isSessionActive()) return false;
    if (ready !== true || overlayWindow.isDestroyed()) {
      this.maskReady = false;
      if (!overlayWindow.isDestroyed()) {
        overlayWindow.setOpacity(0);
      }
      return false;
    }
    this.maskReady = true;
    overlayWindow.setOpacity(1);
    return true;
  }

  public async revealControls(display: Display, isSessionActive: () => boolean): Promise<boolean> {
    const guide = this.guideWindow;
    const controller = this.controllerWindow;
    if (!isSessionActive() || !guide || !controller || guide.isDestroyed() || controller.isDestroyed()) return false;

    // One presentation after the full-screen mask, never periodic focus/raise.
    guide.setOpacity(1);
    guide.setIgnoreMouseEvents(false);
    guide.setAlwaysOnTop(true, "screen-saver");
    guide.showInactive();
    guide.moveTop();
    controller.setOpacity(1);
    controller.setIgnoreMouseEvents(false);
    controller.setAlwaysOnTop(true, "screen-saver");
    controller.show();
    controller.moveTop();

    const painted = await evaluateLiteSnapWindowScript(controller, `new Promise(resolve => {
      const panel = document.querySelector("main");
      const buttons = ["copy", "finish", "cancel"].map(id => document.getElementById(id));
      const visible = node => {
        if (!node) return false;
        const bounds = node.getBoundingClientRect();
        const style = getComputedStyle(node);
        return bounds.width > 0 && bounds.height > 0 && style.display !== "none" &&
          style.visibility === "visible" && Number(style.opacity) > 0;
      };
      setTimeout(() => resolve(visible(panel) && buttons.every(visible)), 48);
    })`, 1000).catch(() => false);

    if (!isSessionActive() || guide !== this.guideWindow || controller !== this.controllerWindow ||
        guide.isDestroyed() || controller.isDestroyed()) return false;
    const bounds = controller.getBounds();
    const workArea = display.workArea;
    const onScreen = bounds.width > 0 && bounds.height > 0 &&
      bounds.x >= workArea.x && bounds.y >= workArea.y &&
      bounds.x + bounds.width <= workArea.x + workArea.width &&
      bounds.y + bounds.height <= workArea.y + workArea.height;
    return painted === true && onScreen && controller.isVisible() && !controller.isMinimized() &&
      controller.getOpacity() > 0 && guide.isVisible() && !guide.isMinimized();
  }

  public startWatch(
    overlayWindow: BrowserWindow,
    isSessionActive: () => boolean,
    isScrollRelayInFlight: () => boolean
  ): void {
    this.stopWatch();
    this.stackWatchTimer = setInterval(() => {
      if (!isSessionActive()) {
        this.stopWatch();
        return;
      }
      this.ensureStack(overlayWindow, !isScrollRelayInFlight());
    }, STACK_WATCH_INTERVAL_MS);
    this.stackWatchTimer.unref?.();
  }

  public ensureStack(overlayWindow: BrowserWindow, restoreGuideHitTesting: boolean): void {
    // Never periodically raise or resurrect windows over another application.
    const guide = this.guideWindow;
    if (restoreGuideHitTesting && guide && !guide.isDestroyed()) {
      guide.setIgnoreMouseEvents(false);
    }
  }

  public beginScrollRelay(): BrowserWindow | null {
    const guide = this.guideWindow;
    if (!guide || guide.isDestroyed()) return null;
    // Yield guide hit testing while the native wheel batch runs, otherwise
    // Windows can send the wheel straight back to the guide.
    guide.setIgnoreMouseEvents(true);
    guide.setFocusable(false);
    return guide;
  }

  public endScrollRelay(guide: BrowserWindow): void {
    if (guide !== this.guideWindow || guide.isDestroyed()) return;
    guide.setFocusable(true);
    guide.setIgnoreMouseEvents(false);
    guide.setAlwaysOnTop(true, "screen-saver");
    const controller = this.controllerWindow;
    if (controller && !controller.isDestroyed() && controller.isVisible()) controller.moveTop();
    // Restoring wheel hit testing must not steal keyboard focus.
  }

  public stopWatch(): void {
    if (this.stackWatchTimer) {
      clearInterval(this.stackWatchTimer);
      this.stackWatchTimer = null;
    }
  }

  public close(): void {
    this.stopWatch();
    this.maskReady = false;
    this.onUnexpectedClose = null;
    const guide = this.guideWindow;
    this.guideWindow = null;
    const controller = this.controllerWindow;
    this.controllerWindow = null;
    for (const window of [guide, controller]) {
      if (!window || window.isDestroyed()) continue;
      this.expectedCloses.add(window);
      try { window.setIgnoreMouseEvents(true); } catch { /* Continue releasing other windows. */ }
      try { window.hide(); } catch { /* Destruction is the final fallback. */ }
      try { window.destroy(); } catch (error) { console.warn("[litesnap] helper cleanup failed", error); }
    }
  }

  private bindFailureHandlers(window: BrowserWindow): void {
    const fail = () => this.onUnexpectedClose?.(true);
    window.on("unresponsive", fail);
    window.webContents.on("render-process-gone", fail);
    window.webContents.on("did-fail-load", fail);
    window.webContents.on("before-input-event", (event, input) => {
      if (input.type === "keyDown" && input.key === "Escape") {
        event.preventDefault();
        this.onUnexpectedClose?.(false);
      }
    });
  }

  private prepareController(display: Display, selection: LiteSnapOverlaySelection): void {
    let controller = this.controllerWindow;
    if (!controller || controller.isDestroyed()) {
      controller = createLiteSnapLongCaptureController(display);
      const createdController = controller;
      this.controllerWindow = createdController;
      this.bindFailureHandlers(createdController);
      createdController.on("closed", () => {
        if (this.controllerWindow === createdController) {
          this.controllerWindow = null;
        }
        if (!this.expectedCloses.delete(createdController)) {
          this.onUnexpectedClose?.();
        }
      });
    }
    const width = 360;
    const height = 132;
    const padding = 12;
    const selectionBounds = {
      x: display.bounds.x + selection.x,
      y: display.bounds.y + selection.y,
      width: selection.width,
      height: selection.height
    };
    const candidates = [
      { x: selectionBounds.x + Math.round((selectionBounds.width - width) / 2), y: selectionBounds.y + selectionBounds.height + padding },
      { x: selectionBounds.x + Math.round((selectionBounds.width - width) / 2), y: selectionBounds.y - height - padding },
      { x: selectionBounds.x + selectionBounds.width + padding, y: selectionBounds.y + Math.round((selectionBounds.height - height) / 2) },
      { x: selectionBounds.x - width - padding, y: selectionBounds.y + Math.round((selectionBounds.height - height) / 2) }
    ];
    const minX = display.workArea.x + padding;
    const minY = display.workArea.y + padding;
    const maxX = display.workArea.x + display.workArea.width - width - padding;
    const maxY = display.workArea.y + display.workArea.height - height - padding;
    const candidate = candidates.find(
      (item) => item.x >= minX && item.x <= maxX && item.y >= minY && item.y <= maxY
    ) ?? candidates[0]!;
    controller.setBounds({
      x: Math.max(minX, Math.min(maxX, candidate.x)),
      y: Math.max(minY, Math.min(maxY, candidate.y)),
      width,
      height
    });
    controller.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
    // Apply after positioning: Windows can reset the initial topmost flag
    // while creating/positioning a helper. Do this only on open.
    controller.setAlwaysOnTop(true, "screen-saver");
  }

  private prepareGuide(display: Display, selection: LiteSnapOverlaySelection): void {
    const bounds = {
      x: display.bounds.x + selection.x,
      y: display.bounds.y + selection.y,
      width: selection.width,
      height: selection.height
    };
    const guideBounds = {
      x: bounds.x - GUIDE_BORDER_OUTSET,
      y: bounds.y - GUIDE_BORDER_OUTSET,
      width: bounds.width + GUIDE_BORDER_OUTSET * 2,
      height: bounds.height + GUIDE_BORDER_OUTSET * 2
    };
    let guide = this.guideWindow;
    if (!guide || guide.isDestroyed()) {
      guide = createLiteSnapLongCaptureGuide(guideBounds);
      const createdGuide = guide;
      this.guideWindow = createdGuide;
      this.bindFailureHandlers(createdGuide);
      createdGuide.on("closed", () => {
        if (this.guideWindow === createdGuide) {
          this.guideWindow = null;
        }
        if (!this.expectedCloses.delete(createdGuide)) {
          this.onUnexpectedClose?.();
        }
      });
    }
    guide.setBounds({
      x: Math.round(guideBounds.x),
      y: Math.round(guideBounds.y),
      width: Math.max(1, Math.round(guideBounds.width)),
      height: Math.max(1, Math.round(guideBounds.height))
    });
    guide.setIgnoreMouseEvents(false);
    guide.setAlwaysOnTop(true, "screen-saver");
    guide.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  }
}
