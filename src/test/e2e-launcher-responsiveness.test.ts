import assert from "node:assert/strict";
import test from "node:test";
import { launchE2ESession } from "./e2e-test-utils";

test("hide and reopen stay bounded when the renderer reset JavaScript never replies", { timeout: 30000 }, async () => {
  const session = await launchE2ESession();
  try {
    const result = await session.electronApp.evaluate(async ({ app, BrowserWindow }) => {
      const window = BrowserWindow.getAllWindows().find(window => window.webContents.getURL().includes("renderer/index.html"))!;
      const root = app.getAppPath();
      const api = (process.getBuiltinModule("module") as typeof import("node:module")).createRequire(`${root}/package.json`)(`${root}/dist/main/window.js`) as typeof import("../main/window");
      const executeJavaScript = window.webContents.executeJavaScript;
      window.webContents.executeJavaScript = () => new Promise(() => {});
      const deadline = () => new Promise<boolean>(resolve => setTimeout(() => resolve(false), 700));
      try {
        const hidden = await Promise.race([api.hideLauncherWindow(window).then(() => true), deadline()]);
        const shown = await Promise.race([api.showLauncherWindowAsync(window).then(() => true), deadline()]);
        return { hidden, shown, visible: window.isVisible() };
      } finally { window.webContents.executeJavaScript = executeJavaScript; }
    });
    assert.deepEqual(result, { hidden: true, shown: true, visible: true });
  } finally { await session.close(); }
});

test("a stalled app launch times out with diagnostics while another app and the main loop remain usable", { timeout: 30000 }, async () => {
  const session = await launchE2ESession();
  try {
    await session.electronApp.evaluate(({ shell }) => {
      const state = globalThis as typeof globalThis & { launchHeartbeat?: { ticks: number; timer: ReturnType<typeof setInterval> } };
      const heartbeat = { ticks: 0, timer: setInterval(() => { heartbeat.ticks++; }, 25) };
      state.launchHeartbeat = heartbeat;
      shell.openPath = target => target.endsWith("stalled-fixture.exe") ? new Promise(() => {}) : Promise.resolve("");
    });
    const stalled = { id: "app:stalled-fixture", type: "application" as const, title: "Stalled fixture", target: "C:/Fixture/stalled-fixture.exe", subtitle: "", keywords: [] };
    const pending = session.page.evaluate(item => window.launcher.execute(item), stalled);
    const next = await session.page.evaluate(item => window.launcher.execute({ ...item, id: "app:healthy-fixture", target: "C:/Fixture/healthy-fixture.exe" }), stalled);
    assert.equal(next.ok, true);
    const failure = await pending;
    assert.equal(failure.ok, false);
    assert.match(failure.message ?? "", /超时/);
    const ticks = await session.electronApp.evaluate(() => {
      const heartbeat = (globalThis as typeof globalThis & { launchHeartbeat?: { ticks: number; timer: ReturnType<typeof setInterval> } }).launchHeartbeat!;
      clearInterval(heartbeat.timer);
      return heartbeat.ticks;
    });
    assert.ok(ticks > 30, `main loop must keep processing events, got ${ticks} ticks`);
    const logs = await session.page.evaluate(() => window.launcher.getErrorLogs(50));
    assert.ok(logs.some(log => log.scope === "execute" && log.message.includes("超时")));
    assert.ok(logs.some(log => log.context?.includes("app:stalled-fixture") && log.context.includes("durationMs=")));
  } finally { await session.close(); }
});
