import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { LiteSnapLongCaptureWindowCoordinator } from "../main/litesnap/long-capture-window-coordinator";
import { evaluateLiteSnapWindowScript, LiteSnapOverlayLifecycleService } from "../main/litesnap/overlay-lifecycle-service";
import { LiteSnapCaptureSessionManager } from "../main/litesnap/capture-session-manager";

function windowWithPausedAnimationFrames() {
  let opacity = 0;
  const root = { dataset: { ready: "true", longCaptureGuide: "true", longCaptureMaskReady: "true" } };
  const context = {
    document: { getElementById: (id: string) => id === "litesnap-overlay" ? root : { hidden: false } },
    getComputedStyle: () => ({ backgroundImage: "none", backgroundColor: "rgba(0, 0, 0, 0.5)" }),
    requestAnimationFrame: () => 0, // Occluded/transparent windows may never receive a frame.
    setTimeout, clearTimeout, Date
  };
  return {
    window: {
      isDestroyed: () => false, setIgnoreMouseEvents() {}, setFocusable() {},
      setOpacity: (value: number) => { opacity = value; }, showInactive() {}, show() {}, focus() {}, moveTop() {}, setContentProtection() {},
      webContents: { isDestroyed: () => false, executeJavaScript: (script: string) => vm.runInNewContext(script, context) }
    } as any,
    opacity: () => opacity
  };
}

test("long capture mask readiness does not require animation frames while transparent", async () => {
  const fixture = windowWithPausedAnimationFrames();
  const coordinator = new LiteSnapLongCaptureWindowCoordinator();
  assert.equal(await coordinator.revealMask(fixture.window, () => true), true);
  assert.equal(fixture.opacity(), 1);
});

test("a renderer that never answers cannot hold screenshot preparation indefinitely", async () => {
  const window = { isDestroyed: () => false, webContents: { isDestroyed: () => false, executeJavaScript: () => new Promise(() => {}) } } as any;
  await assert.rejects(evaluateLiteSnapWindowScript(window, "void 0", 20), /响应超时/);
});

test("a cancelled startup is not reported as a new long capture fault", { skip: process.platform !== "win32" }, async () => {
  const manager = Object.create(LiteSnapCaptureSessionManager.prototype) as any;
  let reject!: (error: Error) => void;
  const image = { isEmpty: () => false };
  Object.assign(manager, {
    session: { mode: "capture", display: {}, sourceImage: image, overlayWindow: { isDestroyed: () => true } },
    longCapture: null, startingLongCapture: false,
    captureProvider: { supportsLayeredWindowExclusion: () => true, captureRegionImage: () => new Promise((_, fail) => { reject = fail; }) },
    imageService: { normalizeSelection: () => ({ x: 0, y: 0, width: 100, height: 100 }) },
    tryRegisterLongCaptureEscape() {}, releaseLongCaptureEscape() {}
  });
  const pending = manager.startLongCapture({ selection: {} });
  manager.session = null;
  reject(new Error("request abandoned after cancellation"));
  assert.deepEqual(await pending, { ok: false, message: "长截图已取消。", cancelled: true });
  assert.equal(manager.startingLongCapture, false);
});

test("ordinary capture can reveal its ready frame when animation frames are suspended", async () => {
  const fixture = windowWithPausedAnimationFrames();
  const lifecycle = new LiteSnapOverlayLifecycleService();
  let timer: ReturnType<typeof setTimeout>;
  try {
    const completed = await Promise.race([
      lifecycle.showInteractive(fixture.window).then(() => true),
      new Promise<boolean>(resolve => { timer = setTimeout(() => resolve(false), 1000); })
    ]);
    assert.equal(completed, true, "a ready screenshot must become visible without a compositor callback");
    assert.equal(fixture.opacity(), 1);
  } finally { clearTimeout(timer!); }
});

test("long capture startup timeout returns a failure and late native completion cannot reopen helpers", { skip: process.platform !== "win32" }, async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const manager = Object.create(LiteSnapCaptureSessionManager.prototype) as any;
  let finish!: (image: unknown) => void;
  let opened = 0;
  let result: { ok: boolean; message?: string } | undefined;
  const image = { isEmpty: () => false };
  const session = { mode: "capture", sourceImage: image, display: {}, overlayWindow: { isDestroyed: () => true } };
  Object.assign(manager, {
    session, longCapture: null, startingLongCapture: false,
    captureProvider: { supportsLayeredWindowExclusion: () => true, captureRegionImage: () => new Promise(resolve => { finish = resolve; }), getWindowRectAtPoint: async () => ({}) },
    imageService: { normalizeSelection: () => ({ x: 0, y: 0, width: 100, height: 100 }) },
    tryRegisterLongCaptureEscape() {}, releaseLongCaptureEscape() {},
    longCaptureWindows: { open: () => { opened++; } },
    cancelCapture: async () => { manager.session = null; manager.longCapture = null; }
  });
  const pending = manager.startLongCapture({ selection: {} }).then((value: typeof result) => { result = value; });
  t.mock.timers.tick(8000);
  for (let i = 0; i < 20; i++) await Promise.resolve();
  const timedOut = result;
  // Resolve the abandoned native request so even the unfixed test can finish.
  manager.session = { captureId: "new-session" };
  finish(image);
  await pending;
  assert.equal(timedOut?.ok, false, "the IPC request itself must settle at the deadline");
  assert.match(timedOut?.message ?? "", /超时/);
  assert.equal(manager.startingLongCapture, false);
  assert.equal(opened, 0);
  assert.equal(manager.session.captureId, "new-session");
});
