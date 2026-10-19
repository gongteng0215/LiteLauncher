const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');
const ts = require('typescript');

const source = ts.transpileModule(fs.readFileSync(path.join(__dirname, '../src/renderer/renderer-home-search-controller.ts'), 'utf8'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022 }
}).outputText;

function createElement() {
  return {
    children: [], listeners: {}, style: {}, textContent: '',
    addEventListener(name, listener) { this.listeners[name] = listener; },
    appendChild(child) { this.children.push(child); },
    remove() {},
    getBoundingClientRect() { return { left: 20, top: 20, right: 220, bottom: 180 }; }
  };
}

function setup() {
  const powershell = { id: 'app:powershell', type: 'application', title: 'Windows PowerShell', subtitle: 'PowerShell shortcut', target: 'C:\\Start Menu\\Windows PowerShell.lnk', keywords: [] };
  const sogou = { ...powershell, id: 'app:sogou', title: '搜狗', target: 'C:\\Sogou\\Sogou.exe' };
  const requests = [];
  const sandbox = {
    mode: 'search', entries: [{ kind: 'launch', item: powershell }],
    searchSections: [{ id: 'pinned', indexes: [0] }], activeSearchContextMenu: null,
    document: { createElement, body: createElement() }, window: { innerWidth: 1600, innerHeight: 1000 },
    setStatus() {}, getLauncherApi: () => ({ execute: async item => { requests.push(item); return { ok: true }; } })
  };
  vm.runInNewContext(source, sandbox);
  return { sandbox, powershell, sogou, requests };
}

for (const [label, command] of [['管理员运行', 'runas'], ['打开所在位置', 'reveal']]) {
  for (const change of ['before-open', 'after-open', 'removed', 'mutated']) {
    test(`${label} keeps the clicked target when entries are ${change}`, async () => {
      const { sandbox, powershell, sogou, requests } = setup();
      const target = powershell.target;
      if (change === 'before-open') sandbox.entries = [{ kind: 'launch', item: sogou }];
      sandbox.openSearchContextMenu({ clientX: 20, clientY: 20 }, 0, { kind: 'launch', item: powershell });
      const button = sandbox.activeSearchContextMenu.children.find(button => button.textContent === label);
      assert.ok(button);
      if (change === 'after-open') sandbox.entries = [{ kind: 'launch', item: sogou }, { kind: 'launch', item: powershell }];
      if (change === 'removed') sandbox.entries = [];
      if (change === 'mutated') powershell.target = sogou.target;
      button.listeners.click();
      await Promise.resolve();
      assert.equal(requests.length, 1);
      assert.equal(requests[0].title, 'Windows PowerShell');
      assert.equal(requests[0].target, `command:${command}:${encodeURIComponent(target)}`);
    });
  }
}
