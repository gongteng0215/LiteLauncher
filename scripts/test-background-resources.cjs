const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');
const { EventEmitter } = require('node:events');
const ts = require('typescript');

function load(file, dependencies, extras = {}) {
  const exports = {};
  const code = ts.transpileModule(fs.readFileSync(path.join(__dirname, '..', file), 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, esModuleInterop: true }
  }).outputText;
  vm.runInNewContext(code, { exports, process, console, Buffer, __dirname: path.resolve(__dirname, '../src/main'), setTimeout, clearTimeout, setImmediate,
    require: name => Object.hasOwn(dependencies, name) ? dependencies[name] : name.startsWith('node:') ? require(name) : {}, ...extras
  });
  return exports;
}

const image = { isEmpty: () => false, toJPEG: () => Buffer.from('preview') };
const display = { id: 1, scaleFactor: 1 };
const frames = { previewImage: image, sourceImage: image, previewImageDataUrl: 'data:image/jpeg;base64,cHJldmlldw==' };
const turn = () => new Promise(setImmediate);

test('expired screenshot cache releases its image references without another capture', () => {
  const timers = [];
  const { LiteSnapFrameCacheService } = load('src/main/litesnap/frame-cache-service.ts', { electron: {} }, {
    setTimeout: fn => { const timer = { fire: fn, unref() {} }; timers.push(timer); return timer; }, clearTimeout() {}
  });
  const service = new LiteSnapFrameCacheService({});
  service.store(display, frames);
  assert.ok(service.frameCache);
  for (const timer of timers) timer.fire();
  assert.equal(service.frameCache, null, 'TTL expiry must release the retained NativeImage and base64 data');
});

test('aborted prewarming cannot repopulate the screenshot cache after it finishes', async () => {
  let complete;
  const { LiteSnapFrameCacheService } = load('src/main/litesnap/frame-cache-service.ts', { electron: {} });
  const service = new LiteSnapFrameCacheService({ captureDisplayFrames: () => new Promise(resolve => { complete = resolve; }) });
  service.warmDisplay(display);
  await turn();
  service.abortWarm();
  complete(frames);
  await turn();
  assert.equal(service.frameCache, null);
});

test('an older display prewarm cannot overwrite a newer display cache', async () => {
  const completions = new Map();
  const { LiteSnapFrameCacheService } = load('src/main/litesnap/frame-cache-service.ts', { electron: {} });
  const service = new LiteSnapFrameCacheService({ captureDisplayFrames: screen => new Promise(resolve => completions.set(screen.id, resolve)) });
  service.warmDisplay(display);
  await turn();
  service.warmDisplay({ ...display, id: 2 });
  await turn();
  completions.get(2)(frames);
  await turn();
  completions.get(1)(frames);
  await turn();
  assert.equal(service.frameCache.displayId, 2);
});

function workerFixture() {
  let worker;
  class FakeWorker extends EventEmitter {
    constructor() { super(); worker = this; this.failPost = false; }
    postMessage(request) {
      if (this.failPost) throw new Error('clone failed');
      if (request.type === 'syncState') setImmediate(() => this.emit('message', { id: request.id, ok: true }));
    }
    terminate() { this.terminated = true; return Promise.resolve(0); }
  }
  const { SearchWorkerClient } = load('src/main/search-worker.ts', { 'node:worker_threads': { Worker: FakeWorker }, './error-log-reporter': { reportMainErrorLog() {} } }, {
    setTimeout: (fn, ms) => setTimeout(fn, Math.min(ms, 70))
  });
  const client = new SearchWorkerClient();
  return { client, worker };
}

test('unexpected worker exit rejects waiting searches immediately and clears timers', async () => {
  const { client, worker } = workerFixture();
  await client.syncState([], {});
  const pending = client.searchItems('test', 10);
  let settled = false;
  const rejection = assert.rejects(pending, /exited/).then(() => { settled = true; });
  worker.emit('exit', 9);
  await turn();
  const immediate = settled;
  await rejection;
  assert.equal(immediate, true);
  assert.equal(client.pending.size, 0);
  assert.equal(client.isHealthy(), false);
});

test('a stalled worker is retired after one timeout instead of being reused indefinitely', async () => {
  const { client, worker } = workerFixture();
  await client.syncState([], {});
  await assert.rejects(client.searchItems('test', 10), /timed out/);
  assert.equal(worker.terminated, true);
  assert.equal(client.isHealthy(), false);
  assert.equal(client.pending.size, 0);
});

test('a failed postMessage does not leave a request or timer behind', async () => {
  const { client, worker } = workerFixture();
  worker.failPost = true;
  await assert.rejects(client.syncState([], {}), /clone failed/);
  const remaining = client.pending.size;
  await client.terminate();
  assert.equal(remaining, 0);
});

function syncFixture() {
  const source = fs.readFileSync(path.join(__dirname, '../src/main/index.ts'), 'utf8');
  const tree = ts.createSourceFile('index.ts', source, ts.ScriptTarget.ES2022, true);
  const declaration = tree.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'ensureSearchWorkerState');
  let created = 0;
  class Client {
    constructor() { this.healthy = true; created++; }
    isHealthy() { return this.healthy; }
    syncState() { return Promise.resolve(); }
    terminate() { return Promise.resolve(); }
  }
  const context = { searchWorker: new Client(), usageStore: { toObject: () => ({}) }, catalog: [],
    searchWorkerSyncInFlight: null, searchWorkerStateRevision: 1, searchWorkerSyncedRevision: 0,
    searchWorkerRecoveryAfter: 0, filterItemsByResultPathRules: items => items, SearchWorkerClient: Client
  };
  vm.runInNewContext(ts.transpileModule(declaration.getText(tree), {}).outputText, context);
  return { context, count: () => created };
}

test('parallel searches share catalog synchronization and do not acknowledge newer unsent state', async () => {
  const { context } = syncFixture();
  const completions = [];
  context.searchWorker.syncState = () => new Promise(resolve => completions.push(resolve));
  const first = context.ensureSearchWorkerState();
  const second = context.ensureSearchWorkerState();
  assert.equal(completions.length, 1);
  context.searchWorkerStateRevision = 2;
  completions[0]();
  await turn();
  assert.equal(context.searchWorkerSyncedRevision, 1);
  assert.equal(completions.length, 2);
  completions[1]();
  await Promise.all([first, second]);
  assert.equal(context.searchWorkerSyncedRevision, 2);
});

test('an unhealthy search worker is replaced, with a cooldown for repeated failures', async () => {
  const { context, count } = syncFixture();
  context.searchWorker.healthy = false;
  await context.ensureSearchWorkerState();
  assert.equal(count(), 2);
  assert.equal(context.searchWorkerSyncedRevision, 1);
  context.searchWorker.healthy = false;
  await assert.rejects(context.ensureSearchWorkerState(), /cooling down/);
  assert.equal(count(), 2);
});
