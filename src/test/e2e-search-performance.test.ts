import assert from "node:assert/strict";
import test from "node:test";
import { launchE2ESession } from "./e2e-test-utils";

test("indexed search bypasses optional discovery while dynamic-only lookup still works", { timeout: 30000 }, async () => {
  const session = await launchE2ESession();
  try {
    await session.electronApp.evaluate(({ app }) => {
      const root = app.getAppPath();
      const appRequire = (process.getBuiltinModule("module") as typeof import("node:module")).createRequire(`${root}/package.json`);
      const worker = appRequire(`${root}/dist/main/search-worker.js`) as typeof import("../main/search-worker");
      const discovery = appRequire(`${root}/dist/main/search.js`) as typeof import("../main/search");
      const originalSearch = worker.SearchWorkerClient.prototype.searchItems;
      const originalDiscovery = discovery.getDynamicSearchItems;
      const calls: Array<{ query: string; wait: boolean }> = [];
      (globalThis as typeof globalThis & { searchPerfCalls?: typeof calls }).searchPerfCalls = calls;
      const item = (title: string) => ({ id: `app:${title}`, title, type: "application" as const, target: `C:/Fixture/${title}.exe`, subtitle: "", keywords: [], iconPath: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a3ioAAAAASUVORK5CYII=" });
      worker.SearchWorkerClient.prototype.searchItems = async function(query, limit, options) {
        if (query === "fixture-known") return [item("fixture-known")];
        if (query === "fixture-missing") return [];
        return originalSearch.call(this, query, limit, options);
      };
      discovery.getDynamicSearchItems = async (query, scope, options) => {
        if (!query.startsWith("fixture-")) return originalDiscovery(query, scope, options);
        const wait = options?.waitForResolution !== false;
        calls.push({ query, wait });
        if (!wait) return [];
        await new Promise(resolve => setTimeout(resolve, 180));
        return [item("Dynamic PerfFixture")];
      };
    });
    await session.page.locator("#search-input").fill("fixture-known");
    await session.page.locator(".command-result").filter({ hasText: "fixture-known" }).waitFor();
    await session.page.locator("#search-input").fill("fixture-missing");
    await session.page.locator(".command-result").filter({ hasText: "Dynamic PerfFixture" }).waitFor();
    const calls = await session.electronApp.evaluate(() => (globalThis as typeof globalThis & { searchPerfCalls?: unknown[] }).searchPerfCalls);
    assert.deepEqual(calls, [{ query: "fixture-known", wait: false }, { query: "fixture-missing", wait: true }]);
  } finally { await session.close(); }
});
