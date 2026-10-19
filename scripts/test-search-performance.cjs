const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');
const { EventEmitter } = require('node:events');
const { performance } = require('node:perf_hooks');
const ts = require('typescript');

function load(file, dependencies, suffix = '') {
  const exports = {};
  const code = ts.transpileModule(fs.readFileSync(path.join(__dirname, '..', file), 'utf8') + suffix, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true }
  }).outputText;
  vm.runInNewContext(code, { exports, process, console, Buffer, setTimeout, clearTimeout,
    require: name => Object.hasOwn(dependencies, name) ? dependencies[name] : name.startsWith('node:') ? require(name) : {}
  });
  return exports;
}

function searchFixture() {
  let commands = 0;
  const api = load('src/main/search.ts', {
    '../shared/search-engine': {}, './windows-startapp': {},
    'node:child_process': { spawn() {
      commands++;
      const child = new EventEmitter(); child.stdout = new EventEmitter(); child.stdout.setEncoding = () => {}; child.kill = () => {};
      setTimeout(() => { child.stdout.emit('data', 'C:\\Fixture\\editor.exe\n'); child.emit('close', 0); }, 180);
      return child;
    } }
  });
  return { api, count: () => commands };
}

test('optional dynamic discovery returns immediately and reuses its eventual result', async () => {
  const { api, count } = searchFixture();
  const started = performance.now();
  let returned = false;
  const pending = api.getDynamicSearchItems('editor', 'all', { waitForResolution: false }).then(result => { returned = true; return result; });
  await new Promise(setImmediate);
  const immediate = returned;
  const first = await pending;
  console.log(JSON.stringify({ fixture: 'optional-dynamic-search', returnedBeforeDiscovery: immediate, latencyMs: +(performance.now() - started).toFixed(2) }));
  await new Promise(resolve => setTimeout(resolve, 220));
  assert.equal(immediate, true, 'indexed matches must not wait for optional system discovery');
  assert.equal(first.length, 0);
  assert.equal((await api.getDynamicSearchItems('editor')).length, 1);
  assert.equal(count(), 1);
});

test('a dynamic-only command lookup still waits for its result', async () => {
  const { api } = searchFixture();
  assert.equal((await api.getDynamicSearchItems('editor')).length, 1);
});

test('only exact application matches bypass discovery, preserving fuzzy and plugin searches', () => {
  const { api } = searchFixture();
  const item = { id: 'app:editor', type: 'application', title: 'Editor', target: 'C:\\Fixture\\editor.exe', subtitle: '', keywords: [] };
  assert.equal(api.hasExactIndexedApplicationMatch('EDITOR', [item]), true);
  assert.equal(api.hasExactIndexedApplicationMatch('editor', [{ ...item, title: '编辑器' }]), true);
  assert.equal(api.hasExactIndexedApplicationMatch('editor', [{ ...item, target: '/Applications/Editor.app' }]), true);
  assert.equal(api.hasExactIndexedApplicationMatch('edit', [item]), false);
  assert.equal(api.hasExactIndexedApplicationMatch('editor', [{ ...item, type: 'command' }]), false);
  assert.equal(api.hasExactIndexedApplicationMatch('python', [{ ...item, title: 'Python 工具', target: 'command:plugin:python-tools' }]), false);
});

function iconFixture() {
  let reads = 0;
  const api = load('src/main/ipc.ts', {
    '../shared/channels': { IPC_CHANNELS: {} },
    electron: { app: { getFileIcon: async () => {
      reads++;
      await new Promise(resolve => setTimeout(resolve, 20));
      return { isEmpty: () => false, toDataURL: () => 'data:image/png;base64,fixture' };
    } } }
  }, '\nexports.testAttachIcon = attachIcon;');
  return { api, reads: () => reads };
}

test('concurrent icon requests perform one extraction while preserving live item fields', async () => {
  const { api, reads } = iconFixture();
  const item = { id: 'app:editor', type: 'application', title: 'Editor', target: 'C:\\Fixture\\editor.exe', subtitle: '', keywords: [] };
  const results = await Promise.all(Array.from({ length: 24 }, (_, index) => api.testAttachIcon({ ...item, pinned: index % 2 === 0, title: `Editor ${index}` })));
  console.log(JSON.stringify({ fixture: 'concurrent-icon-extraction', requests: results.length, extractions: reads() }));
  assert.equal(reads(), 1);
  for (let index = 0; index < results.length; index++) {
    assert.equal(results[index].pinned, index % 2 === 0);
    assert.equal(results[index].title, `Editor ${index}`);
    assert.equal(results[index].iconPath, 'data:image/png;base64,fixture');
  }
  await api.testAttachIcon(item);
  assert.equal(reads(), 1, 'subsequent requests use the resolved cache');
});
