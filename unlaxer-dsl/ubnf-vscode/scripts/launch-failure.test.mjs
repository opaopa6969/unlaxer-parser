// A rustPath that cannot run, without an editor: the real extension and language client on a
// stand-in for the VS Code API. Windows has no execute bit, so other files fail there (#1116).
import test from 'node:test';
import assert from 'node:assert/strict';
import childProcess from 'node:child_process';
import {chmod, mkdir, mkdtemp, rm, writeFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const require = createRequire(import.meta.url);
const Module = require('node:module');
const windows = process.platform === 'win32';
const EXPECTED = 'UBNF language server failed to start (rust). Check ubnfLsp.server.rustPath. '
  + "See output channel 'UBNF LSP' for details.";

/** Answers every API that a client touches before it has a server; `known` is what the test observes. */
function standIn(known = {}) {
  const api = new Proxy(function () {}, {
    get: (target, name) => {
      if (name in known) return known[name];
      if (name === 'prototype' || typeof name === 'symbol') return target[name];
      if (name === 'then') return undefined;
      return known[name] = standIn();
    },
    apply: () => standIn(),
    construct: (_target, _arguments, derived) => derived === api ? standIn() : Object.create(derived.prototype)
  });
  return api;
}

async function activate(rustPath) {
  const shown = [], output = [], spawned = [];
  const settings = {'server.backend': 'rust', 'server.rustPath': rustPath};
  const channel = standIn({appendLine: line => output.push(line), append: text => output.push(text)});
  const vscode = standIn({
    version: '1.97.2',
    window: standIn({
      createOutputChannel: () => channel,
      showErrorMessage: async message => { shown.push(message); }
    }),
    workspace: standIn({
      workspaceFolders: undefined, textDocuments: [],
      getConfiguration: () => ({get: (key, otherwise) => settings[key] ?? otherwise})
    })
  });
  const load = Module._load, spawn = childProcess.spawn;
  Module._load = function (request, ...rest) {
    return request === 'vscode' ? vscode : load.call(this, request, ...rest);
  };
  childProcess.spawn = function (command, ...rest) {
    const attempt = {command};
    spawned.push(attempt);
    const child = spawn.call(this, command, ...rest);
    attempt.pid = child.pid;
    return child;
  };
  try {
    for (const name of Object.keys(require.cache)) delete require.cache[name];
    const extension = require(fileURLToPath(new URL('../out/extension.js', import.meta.url)));
    await extension.activate({subscriptions: [], asAbsolutePath: file => file, extensionUri: {fsPath: '.'}});
    for (let i = 0; i < 400 && !shown.includes(EXPECTED); i++) await new Promise(resolve => setTimeout(resolve, 25));
    await extension.deactivate();
  } finally {
    Module._load = load;
    childProcess.spawn = spawn;
  }
  return {shown, output, spawned};
}

test('a rustPath that cannot run is reported, starts nothing and never falls back to Java', async t => {
  const folder = await mkdtemp(path.join(tmpdir(), 'ubnf-launch-'));
  t.after(() => rm(folder, {recursive: true}));
  const file = async (name, text) => {
    await writeFile(path.join(folder, name), text);
    await chmod(path.join(folder, name), 0o644);
    return path.join(folder, name);
  };
  await mkdir(path.join(folder, 'directory'));
  const cases = {
    missing: path.join(folder, 'missing-server'),
    directory: path.join(folder, 'directory'),
    'not executable': await file('not-executable', 'not a program\n'),
    ...(windows ? {
      'not a program, named .exe': await file('text.exe', 'not a program\n'),
      'an empty .exe': await file('empty.exe', ''),
      'a batch file': await file('server.cmd', '@exit /b 0\r\n')
    } : {})
  };
  for (const [name, rustPath] of Object.entries(cases)) await t.test(name, async () => {
    const {shown, output, spawned} = await activate(rustPath);
    // One message: the client library's own line goes to the output only (#1116).
    assert.deepEqual(shown, [EXPECTED]);
    assert.ok(output.some(line => line.includes("couldn't create connection to server.")), JSON.stringify(output));
    assert.deepEqual(spawned.map(attempt => [attempt.command, attempt.pid]), [[rustPath, undefined]]);
    const cause = output.filter(line => line.startsWith('[ubnf-lsp] failed to start: '));
    assert.equal(cause.length, 1, JSON.stringify(output));
    t.diagnostic(`${name}: ${cause[0]}`);
  });
});
