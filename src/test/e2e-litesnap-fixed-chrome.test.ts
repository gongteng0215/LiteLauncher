import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { launchE2ESession } from "./e2e-test-utils";

for (const direction of ["up", "down"] as const) {
test(`long capture keeps fixed file-list chrome once and every row in order (${direction})`, { timeout: 60000 }, async () => {
  const session = await launchE2ESession();
  try {
    const html = await fs.readFile(path.resolve("src/test/fixtures/litesnap-file-list.html"), "utf8");
    const selection = { x: 40, y: 8, width: 900, height: 600 };
    await session.electronApp.evaluate(async ({ app, BrowserWindow }, { html, direction }) => {
      const target = new BrowserWindow({ width: 980, height: 608, frame: false, useContentSize: true, show: false, skipTaskbar: true, webPreferences: { offscreen: true, backgroundThrottling: false } });
      await target.loadURL(`data:text/html;charset=utf-8,${encodeURIComponent(html)}`);
      target.webContents.setFrameRate(30);
      if (direction === "up") await target.webContents.executeJavaScript("document.querySelector('main').scrollTop=100000");
      const load = (process as typeof process & { mainModule: { require: NodeRequire } }).mainModule.require.bind(process.mainModule);
      const prototype = Object.getPrototypeOf(load(`${app.getAppPath()}/dist/main/litesnap/capture-provider.js`).createLiteSnapCaptureProvider());
      prototype.captureRegionImage = async (_display: unknown, region: Electron.Rectangle) => target.webContents.capturePage(region, { stayHidden: true, stayAwake: true });
      prototype.getWindowRectAtPoint = async () => ({ x: 0, y: 0, width: 980, height: 608, windowId: "fixed-file-list" });
      (globalThis as any).__fileListTarget = target;
    }, { html, direction });
    assert.equal(await session.page.evaluate(() => window.launcher.liteSnapStartCapture()), true);
    let overlay;
    const until = Date.now() + 10000;
    while (Date.now() < until) {
      overlay = session.electronApp.windows().find(page => page.url().includes("litesnap-overlay.html"));
      if (overlay) break;
      await new Promise(resolve => setTimeout(resolve, 40));
    }
    assert.ok(overlay);
    await overlay.waitForFunction(() => document.getElementById("litesnap-overlay")?.dataset.ready === "true");
    await overlay.evaluate(selection => {
      const root = document.getElementById("litesnap-overlay")!;
      for (const [type, x, y, buttons] of [
        ["pointerdown", selection.x, selection.y, 1],
        ["pointermove", selection.x + selection.width, selection.y + selection.height, 1],
        ["pointerup", selection.x + selection.width, selection.y + selection.height, 0]
      ] as const) root.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: "mouse", isPrimary: true, buttons, clientX: x, clientY: y }));
    }, selection);
    assert.equal((await session.page.evaluate(selection => window.launcher.liteSnapStartLongCapture({ selection }), selection)).ok, true);
    let accepted = 1;
    for (let index = 0; index < 20; index++) {
      const state = await session.electronApp.evaluate(async (_electron, direction) => (globalThis as any).__fileListTarget.webContents.executeJavaScript(`(()=>{const n=document.querySelector('main');n.scrollBy(0,${direction === "up" ? -83 : 83});return {y:n.scrollTop,atEnd:${direction === "up" ? "n.scrollTop===0" : "n.scrollTop+n.clientHeight>=n.scrollHeight"}}})()`), direction);
      const deadline = Date.now() + 4000;
      let progress;
      do {
        progress = await session.page.evaluate(() => window.launcher.liteSnapGetLongCaptureProgress());
        if (progress && progress.frameCount > accepted) break;
        await new Promise(resolve => setTimeout(resolve, 30));
      } while (Date.now() < deadline);
      assert.ok(progress && progress.frameCount > accepted, JSON.stringify({ state, progress }));
      accepted = progress.frameCount;
      if (state.atEnd) break;
    }
    assert.equal(await session.page.evaluate(() => window.launcher.liteSnapControlLongCapture("copy")), true);
    const result = await session.electronApp.evaluate(({ clipboard }) => {
      const image = clipboard.readImage();
      const { width, height } = image.getSize();
      const bitmap = image.toBitmap();
      const runs: number[] = [];
      const counts: Record<string, number> = {};
      // The identity marks sit in the filename column, with ordinary repeated
      // dates/extensions alongside them. Read only each mark's center line.
      for (let y = 0; y < height; y++) {
        const p = (y * width + 26) * 4;
        const [b, g, r] = bitmap.subarray(p, p + 3);
        let id = -1;
        if (Math.abs(b - 200) < 8 && Math.abs(g - 38) < 8 && Math.abs(r - 228) < 8) id = 100;
        else if (Math.abs(b - 228) < 8 && Math.abs(g - 200) < 8 && Math.abs(r - 38) < 8) id = 101;
        else if (Math.abs(b - 70) < 4 && Math.abs(g - 170) < 4) id = Math.round((r - 40) / 5);
        if (id >= 0) {
          counts[id] = (counts[id] ?? 0) + 1;
          if (runs.at(-1) !== id) runs.push(id);
        }
      }
      return { width, height, runs, counts };
    });
    const diagnostic = (await session.page.evaluate(() => window.launcher.liteSnapGetDiagnostics()))[0];
    await fs.writeFile(path.resolve(`artifacts/long-fixed-chrome-${direction}.png`), Buffer.from(await session.electronApp.evaluate(({ clipboard }) => clipboard.readImage().toPNG().toString("base64")), "base64"));
    console.log(JSON.stringify({ direction, result, diagnostic }));
    assert.deepEqual(result.runs, [100, ...Array.from({ length: 40 }, (_, i) => i), 101], "header/footer must occur once, and all filenames must remain continuous and ordered");
    for (let index = 0; index < 40; index++) assert.ok(result.counts[index] >= 10 && result.counts[index] <= 14, `row ${index} was clipped or duplicated`);
  } finally {
    await session.electronApp.evaluate(({ app }) => app.exit(0)).catch(() => undefined);
    await session.close().catch(() => undefined);
  }
});
}
