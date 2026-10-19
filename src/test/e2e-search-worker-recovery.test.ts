import assert from "node:assert/strict";
import test from "node:test";
import { launchE2ESession } from "./e2e-test-utils";

test("search recovers after its worker exits without restarting the launcher", { timeout: 30000 }, async () => {
  const session = await launchE2ESession();
  try {
    await session.electronApp.evaluate(({ app }) => {
      const root = app.getAppPath();
      const appRequire = (process.getBuiltinModule("module") as typeof import("node:module")).createRequire(`${root}/package.json`);
      const { SearchWorkerClient } = appRequire(`${root}/dist/main/search-worker.js`) as typeof import("../main/search-worker");
      const original = SearchWorkerClient.prototype.searchItems;
      SearchWorkerClient.prototype.searchItems = function(query, limit, options) {
        (globalThis as typeof globalThis & { recoveryClient?: unknown }).recoveryClient = this;
        return original.call(this, query, limit, options);
      };
    });
    const first = await session.page.evaluate(() => window.launcher.search("json", { scope: "plugin" }));
    assert.ok(first.length > 0);
    await session.electronApp.evaluate(async () => {
      const state = globalThis as typeof globalThis & { recoveryClient?: { worker: import("node:worker_threads").Worker }; stoppedRecoveryClient?: unknown };
      if (!state.recoveryClient) throw new Error("Search worker was not used");
      state.stoppedRecoveryClient = state.recoveryClient;
      await state.recoveryClient.worker.terminate(); // Only this isolated fixture's worker.
    });
    const second = await session.page.evaluate(() => window.launcher.search("json", { scope: "plugin" }));
    assert.deepEqual(second.map(item => item.id), first.map(item => item.id));
    const recovered = await session.electronApp.evaluate(() => {
      const state = globalThis as typeof globalThis & { recoveryClient?: { isHealthy(): boolean }; stoppedRecoveryClient?: unknown };
      return Boolean(state.recoveryClient?.isHealthy() && state.recoveryClient !== state.stoppedRecoveryClient);
    });
    assert.equal(recovered, true);
    const logs = await session.page.evaluate(() => window.launcher.getErrorLogs(50));
    assert.ok(logs.some(log => log.message === "搜索后台任务异常"));
  } finally { await session.close(); }
});
