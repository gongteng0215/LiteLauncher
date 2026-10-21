import assert from "node:assert/strict";
import test from "node:test";

let writeClipboard: (image: unknown) => void = () => {};
const electronPath = require.resolve("electron");
require.cache[electronPath] = { id: electronPath, filename: electronPath, loaded: true, exports: {
  clipboard: { writeImage: (image: unknown) => writeClipboard(image) }
} } as NodeModule;
const { LiteSnapCaptureSessionManager } = require("../main/litesnap/capture-session-manager") as typeof import("../main/litesnap/capture-session-manager");
const { LiteSnapLongCaptureCoordinator } = require("../main/litesnap/long-capture-coordinator") as typeof import("../main/litesnap/long-capture-coordinator");

function exportFixture() {
  const manager = Object.create(LiteSnapCaptureSessionManager.prototype) as any;
  const events: string[] = [];
  const image = { isEmpty: () => false, getSize: () => ({ width: 200, height: 800 }) };
  writeClipboard = actual => { assert.equal(actual, image); events.push("copy"); };
  Object.assign(manager, {
    session: { overlayWindow: { isDestroyed: () => false, hide: () => events.push("hide") } },
    longCapture: { token: 1, phase: "capturing", selection: { width: 200 }, frames: [], stitchedHeight: 800, startedAt: Date.now(), exportMs: 0, composeMs: 0 },
    longCaptureWindows: { stopWatch() {}, close: () => events.push("close-helpers") },
    longCaptureCoordinator: { clearPoll() {}, compose: () => image, buildDiagnosticMetrics: () => ({}), settleForCompletion: LiteSnapLongCaptureCoordinator.prototype.settleForCompletion },
    releaseLongCaptureEscape() {}, overlayLifecycle: { park: () => events.push("release-input") },
    emitOverlayStateChanged: async () => {}, getOverlayState: async () => null,
    captureObservedLongCaptureFrame: async () => {},
    imageService: { normalizeLongCaptureExportSize: (_session: unknown, actual: unknown) => actual },
    settingsStore: { getSettings: async () => ({}) },
    imageStore: { saveImage: async () => { events.push("save"); return "C:/Fixture/capture.png"; } },
    recordHistory: async (_image: unknown, source: string) => events.push(source),
    diagnostics: { record: async () => events.push("diagnostic"), incompleteLongCapture: async () => events.push("incomplete") },
    commitService: { revealSavedCapture: () => events.push("reveal") },
    cancelCapture: async () => { manager.session = null; manager.longCapture = null; events.push("cancel"); return true; }
  });
  return { manager, events };
}

test("copying a long capture writes the stitched image to the clipboard without exporting a file", async () => {
  const { manager, events } = exportFixture();
  assert.equal(await manager.controlLongCapture("copy"), true);
  assert.equal(events.filter(event => event === "copy").length, 1);
  assert.ok(!events.includes("save") && !events.includes("reveal"));
  assert.ok(events.includes("capture-copy"));
  assert.ok(events.indexOf("release-input") < events.indexOf("copy"));
  assert.equal(manager.session, null);
});

for (const control of ["save", "finish"]) {
  test(`${control} explicitly saves the long capture while leaving the clipboard alone`, async () => {
    const { manager, events } = exportFixture();
    assert.equal(await manager.controlLongCapture(control), true);
    assert.equal(events.filter(event => event === "save").length, 1);
    assert.ok(!events.includes("copy"));
    assert.ok(events.includes("capture-save") && events.includes("reveal"));
  });
}

test("repeated copy/save commands cannot export a long capture twice", async () => {
  const { manager, events } = exportFixture();
  const results = await Promise.all([manager.controlLongCapture("copy"), manager.controlLongCapture("save")]);
  assert.deepEqual(results, [true, false]);
  assert.equal(events.filter(event => event === "copy").length, 1);
  assert.ok(!events.includes("save"));
});

test("cancelling a long capture neither copies nor saves it", async () => {
  const { manager, events } = exportFixture();
  assert.equal(await manager.controlLongCapture("cancel"), true);
  assert.deepEqual(events, ["cancel"]);
});

test("copy drains an in-flight capture and includes the last viewport before composing", async () => {
  const { manager, events } = exportFixture();
  const capture = manager.longCapture;
  let release!: () => void;
  capture.captureInFlight = new Promise<void>(resolve => { release = resolve; }).then(() => {
    capture.stitchedHeight += 80;
    capture.captureInFlight = null;
  });
  manager.captureObservedLongCaptureFrame = async () => {
    assert.ok(events.includes("release-input"));
    assert.equal(capture.phase, "capturing");
    capture.stitchedHeight += 60;
  };
  const compose = manager.longCaptureCoordinator.compose;
  manager.longCaptureCoordinator.compose = (_frames: unknown, height: number) => {
    assert.equal(height, 940, "both the pending and trailing viewport must be included");
    return compose();
  };
  const copying = manager.controlLongCapture("copy");
  assert.equal(await manager.controlLongCapture("save"), false);
  release();
  assert.equal(await copying, true);
});

test("an unresponsive final sample releases the desktop and never copies an incomplete image", async () => {
  const { manager, events } = exportFixture();
  manager.captureObservedLongCaptureFrame = () => new Promise(() => {});
  const startedAt = Date.now();
  const copying = manager.controlLongCapture("copy");
  assert.ok(events.includes("release-input"));
  assert.equal(await copying, false);
  assert.ok(Date.now() - startedAt < 2500);
  assert.ok(events.includes("incomplete"));
  assert.ok(!events.includes("copy") && !events.includes("save"));
});

test("unmatched trailing content is reported as incomplete instead of copying the first screen", async () => {
  const { manager, events } = exportFixture();
  manager.captureObservedLongCaptureFrame = async () => { manager.longCapture.finalFrameUnsafe = true; };
  assert.equal(await manager.controlLongCapture("copy"), false);
  assert.ok(events.includes("incomplete"));
  assert.ok(!events.includes("copy") && !events.includes("save") && !events.includes("capture-copy"));
  assert.ok(events.indexOf("release-input") < events.indexOf("incomplete"));
});
