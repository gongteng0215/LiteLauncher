const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');
const { EventEmitter } = require('node:events');
const ts = require('typescript');

function load(relativePath, dependencies) {
  const exports = {};
  const source = ts.transpileModule(fs.readFileSync(path.join(__dirname, '..', relativePath), 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, esModuleInterop: true }
  }).outputText;
  vm.runInNewContext(source, {
    exports, process, console, Buffer, setTimeout: (fn, ms) => setTimeout(fn, Math.min(ms, 70)), clearTimeout,
    require: name => Object.hasOwn(dependencies, name) ? dependencies[name] : require(name)
  });
  return exports;
}

test('renderer reset finishes even when executeJavaScript never settles', async () => {
  const ipcMain = new EventEmitter();
  const logs = [];
  const api = load('src/main/window.ts', {
    electron: { ipcMain }, './app-icon': {}, '../shared/channels': { IPC_CHANNELS: { prepareHideAck: 'launcher:prepare-hide-ack' } }, './error-log-reporter': { reportMainErrorLog: input => logs.push(input) }
  });
  const window = { id: 1, isDestroyed: () => false, isVisible: () => true, webContents: {
    isDestroyed: () => false, executeJavaScript: () => new Promise(() => {}), send() {}
  } };
  const completed = await Promise.race([
    api.prepareLauncherHomeBeforeHide(window).then(() => true),
    new Promise(resolve => setTimeout(() => resolve(false), 350))
  ]);
  assert.equal(completed, true, 'a stalled renderer must not retain the hide/show gate');
  assert.equal(ipcMain.listenerCount('launcher:prepare-hide-ack'), 0);
});

test('a late renderer reset cannot erase a new query after its deadline', async () => {
  let script;
  let resets = 0;
  const api = load('src/main/window.ts', {
    electron: { ipcMain: new EventEmitter() }, './app-icon': {}, '../shared/channels': { IPC_CHANNELS: { prepareHideAck: 'ack' } }, './error-log-reporter': { reportMainErrorLog() {} }
  });
  await api.prepareLauncherHomeBeforeHide({ id: 1, isDestroyed: () => false, isVisible: () => false, webContents: {
    isDestroyed: () => false, send() {}, executeJavaScript: code => { script = code; return Promise.resolve(true); }
  } });
  vm.runInNewContext(script, { Date: { now: () => Date.now() + 1000 }, window: { __LL_PREPARE_HIDE__: () => { resets++; } } });
  assert.equal(resets, 0);
});

function actions(shell, childProcess) {
  return load('src/main/actions.ts', { electron: { shell }, 'node:child_process': childProcess, './plugins': {}, '../shared/channels': {} });
}
const item = target => ({ id: target, type: 'application', title: 'Fixture', subtitle: '', target, keywords: [] });

test('AppsFolder launch leaves the event loop responsive during PowerShell work', { skip: process.platform !== 'win32' }, async () => {
  const api = actions({}, {
    spawnSync: () => { throw new Error('synchronous child process is forbidden'); },
    execFile: (...args) => { setTimeout(() => args.at(-1)(null, '', ''), 25); }
  });
  let heartbeat = false;
  const request = api.executeItem(item('command:apps-folder:Fixture.App'), {});
  setImmediate(() => { heartbeat = true; });
  const result = await request;
  assert.equal(result.ok, true);
  assert.equal(heartbeat, true);
});

test('a stuck system open times out and the next launch can still succeed', async () => {
  let resolveLate;
  let calls = 0;
  const api = actions({ openPath: () => ++calls === 1 ? new Promise(resolve => { resolveLate = resolve; }) : Promise.resolve('') }, {});
  const result = await Promise.race([
    api.executeItem(item('C:\\Fixture\\stuck.lnk'), {}),
    new Promise(resolve => setTimeout(() => resolve({ message: 'test deadline' }), 350))
  ]);
  assert.equal(result.ok, false);
  assert.match(result.message, /超时/);
  assert.equal((await api.executeItem(item('C:\\Fixture\\next.lnk'), {})).ok, true);
  resolveLate('');
  assert.equal(result.ok, false, 'late completion must not turn the timed-out launch into success');
});

test('PATH alias resolution is asynchronous and a spawned process is detached', { skip: process.platform !== 'win32' }, async () => {
  let unreferenced = false;
  const api = actions({}, {
    spawnSync: () => { throw new Error('synchronous child process is forbidden'); },
    execFile: (...args) => { setTimeout(() => args.at(-1)(null, 'C:\\Fixture\\editor.exe\n', ''), 25); },
    spawn: () => { const child = new EventEmitter(); child.unref = () => { unreferenced = true; }; setImmediate(() => child.emit('spawn')); return child; }
  });
  let heartbeat = false;
  const pending = api.executeItem(item('command:path-alias:editor'), {});
  setImmediate(() => { heartbeat = true; });
  assert.equal((await pending).ok, true);
  assert.equal(heartbeat, true);
  assert.equal(unreferenced, true);
});

test('a repeated click does not queue another launch and other applications remain usable', async () => {
  let complete;
  let calls = 0;
  const sandbox = { setStatus() {}, commandCenterUi: { showToast() {} }, getLauncherApi: () => ({ execute: async request => {
    calls++;
    return request.id === 'slow' ? new Promise(resolve => { complete = resolve; }) : { ok: true };
  } }) };
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(path.join(__dirname, '../src/renderer/renderer-home-search-controller.ts'), 'utf8'), {}).outputText, sandbox);
  const slow = { ...item('slow.exe'), id: 'slow' };
  const first = sandbox.executeLaunchItem(slow);
  assert.equal((await sandbox.executeLaunchItem(slow)).ok, false);
  assert.equal((await sandbox.executeLaunchItem(item('other.exe'))).ok, true);
  assert.equal(calls, 2);
  complete({ ok: false, message: 'timeout' });
  await first;
  const retry = sandbox.executeLaunchItem(slow);
  complete({ ok: true });
  assert.equal((await retry).ok, true);
  assert.equal(calls, 3);
});

test('admin cancellation script handles Windows error 1223 without a localized regex', { skip: process.platform !== 'win32' }, async () => {
  let command;
  const api = actions({}, { spawn: (_exe, args) => {
    command = args.at(-1);
    const child = new EventEmitter();
    child.stdout = new EventEmitter(); child.stderr = new EventEmitter(); child.kill = () => {};
    setImmediate(() => { child.stdout.emit('data', Buffer.from('__LL_RUNAS_CANCEL__')); child.emit('close', 2); });
    return child;
  } });
  assert.match((await api.executeItem(item('command:runas:Fixture.exe'), {})).message, /已取消/);
  const executable = path.join(process.env.WINDIR || 'C:\\Windows', 'System32/WindowsPowerShell/v1.0/powershell.exe');
  const result = require('node:child_process').spawnSync(executable, ['-NoProfile', '-NonInteractive', '-Command',
    'function Start-Process { throw (New-Object System.ComponentModel.Win32Exception(1223)) };' + command
  ], { encoding: 'utf8', windowsHide: true, timeout: 10000 });
  assert.equal(result.status, 2, result.stderr);
  assert.match(result.stdout, /__LL_RUNAS_CANCEL__/);
});
