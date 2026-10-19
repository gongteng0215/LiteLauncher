import assert from "node:assert/strict";
import test from "node:test";
import { launchE2ESession } from "./e2e-test-utils";

test("context menu keeps the displayed application target across a result refresh", { timeout: 60000 }, async () => {
  const session = await launchE2ESession();
  const powershell = { id: "app:context-powershell", type: "application", title: "Windows PowerShell", subtitle: "PowerShell", target: String.raw`C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`, keywords: [], pinned: true };
  const sogou = { ...powershell, id: "app:context-sogou", title: "搜狗", target: String.raw`C:\Sogou\Sogou.exe` };
  try {
    // Capture requests at the IPC boundary; never open UAC or another application.
    await session.electronApp.evaluate(({ ipcMain }) => {
      const requests: unknown[] = [];
      (globalThis as typeof globalThis & { contextMenuRequests?: unknown[] }).contextMenuRequests = requests;
      ipcMain.removeHandler("launcher:execute");
      ipcMain.handle("launcher:execute", (_event, item) => { requests.push(item); return { ok: true, keepOpen: true }; });
    });
    await session.page.evaluate(`(() => {
      const powershell = ${JSON.stringify(powershell)};
      mode = 'search'; currentQuery = ''; pinnedManageMode = false;
      resetSearchSections();
      addSearchSection('pinned', '置顶', [powershell], 1, '');
      selectedIndex = 0; renderList();
    })()`);
    const tile = session.page.locator('.pinned-chip[data-item-id="app:context-powershell"]');
    for (const label of ["管理员运行", "打开所在位置"]) {
      // Preserve the rendered tile while replacing its old numeric position.
      await session.page.evaluate(`entries = [{kind: 'launch', item: ${JSON.stringify(sogou)}}]`);
      await tile.click({ button: "right" });
      await session.page.getByRole("button", { name: label, exact: true }).click();
    }
    const requests = await session.electronApp.evaluate(() =>
      (globalThis as typeof globalThis & { contextMenuRequests?: Array<{ title: string; target: string }> }).contextMenuRequests ?? []
    );
    assert.equal(requests.length, 2);
    assert.deepEqual(requests.map(item => item.title), ["Windows PowerShell", "Windows PowerShell"]);
    assert.ok(requests[0].target.startsWith("command:runas:"));
    assert.ok(requests[1].target.startsWith("command:reveal:"));
    for (const item of requests) {
      const target = decodeURIComponent(item.target.slice(item.target.indexOf(":", 8) + 1));
      assert.equal(target, powershell.target);
    }
  } finally { await session.close(); }
});
