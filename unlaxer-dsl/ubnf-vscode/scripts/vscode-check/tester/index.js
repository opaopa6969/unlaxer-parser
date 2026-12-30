'use strict';
// 実際の VS Code の中で、packaged VSIX を API と本物のキー入力で操作する（#1116）。npm の依存は使わない。
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const vscode = require('vscode');

const {UBNF_CHECK_ID: ID, UBNF_CHECK_SCENARIO: TAG, UBNF_CHECK_OUT: OUT, UBNF_CHECK_WORK: WORK,
  UBNF_CHECK_USER: USER, UBNF_CHECK_PORT: PORT, UBNF_CHECK_RUST: RUST} = process.env;
const SOURCE = "grammar Main {\n  @root\n  Start ::= '😀' Item Item;\n  Item ::= 'x';\n}\n";
const run = (command, ...args) => vscode.commands.executeCommand(command, ...args);
const sleep = ms => new Promise(done => setTimeout(done, ms));
const say = line => fs.appendFileSync(path.join(OUT, `${TAG}.log`), line + '\n');

async function check(item, body) {
  try {
    const observed = await body();
    say(`OK   ${item}${observed === undefined ? '' : `: ${JSON.stringify(observed)}`}`);
  } catch (error) {
    say(`NG   ${item}: ${error && error.stack || error}`);
    await shot(`ng-${Date.now()}`).catch(() => {});
  }
}
async function until(what, probe, ms = 15000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await probe();
    if (value) return value;
    if (Date.now() > end) throw new Error(`時間切れ: ${what}`);
    await sleep(100);
  }
}

// ---- Chrome DevTools Protocol（画面・キー入力） ----
let socket, serial = 0;
const pending = new Map();
function cdp(method, params = {}) {
  return new Promise((done, fail) => {
    pending.set(++serial, {done, fail});
    socket.send(JSON.stringify({id: serial, method, params}));
  });
}
async function connect() {
  const target = await until('CDP の画面', async () => (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json())
    .find(item => item.type === 'page' && /workbench/.test(item.url)));
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, fail) => { socket.onopen = done; socket.onerror = () => fail(new Error('CDP に接続できない')); });
  socket.onmessage = event => {
    const message = JSON.parse(event.data), waiter = pending.get(message.id);
    pending.delete(message.id);
    if (message.error) waiter?.fail(new Error(JSON.stringify(message.error))); else waiter?.done(message.result);
  };
  await cdp('Emulation.setFocusEmulationEnabled', {enabled: true});
}
async function shot(name) {
  await sleep(400);
  const {data} = await cdp('Page.captureScreenshot', {format: 'png'});
  fs.writeFileSync(path.join(OUT, `${TAG}-${name}.png`), Buffer.from(data, 'base64'));
}
/** 画面に見えている要素の文字列。 */
async function visible(selector) {
  const answer = await cdp('Runtime.evaluate', {returnByValue: true, expression:
    `[...document.querySelectorAll(${JSON.stringify(selector)})]
      .filter(e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden')
      .map(e => e.innerText || e.value || e.textContent)`});
  return answer.result.value;
}
const KEYS = {Enter: [13, '\r'], Escape: [27], F2: [113], F12: [123], Space: [32]};
/** 本物のキー入力。modifiers は Alt=1, Ctrl=2, Shift=8 の和。 */
async function key(name, modifiers = 0) {
  const [windowsVirtualKeyCode, text] = KEYS[name];
  const event = {key: name === 'Space' ? ' ' : name, code: name, windowsVirtualKeyCode, modifiers};
  await cdp('Input.dispatchKeyEvent', {type: text ? 'keyDown' : 'rawKeyDown', ...(text ? {text} : {}), ...event});
  await cdp('Input.dispatchKeyEvent', {type: 'keyUp', ...event});
  await sleep(150);
}

// ---- プロセス ----
/** この確認の VS Code が起こしたプロセス。 */
function owned() {
  return fs.readdirSync('/proc').filter(name => /^\d+$/.test(name)).flatMap(pid => {
    try {
      if (!fs.readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0').includes(`UBNF_CHECK_ID=${ID}`)) return [];
      return [{pid: Number(pid), exe: fs.readlinkSync(`/proc/${pid}/exe`)}];
    } catch { return []; }
  });
}
const servers = () => owned().filter(p => p.exe === RUST).map(p => p.pid);
const java = () => owned().filter(p => /\/java$/.test(p.exe));
const dead = pid => { try { process.kill(pid, 0); return false; } catch { return true; } };
/** 出力チャネル「UBNF LSP」の内容（VS Code が user-data の logs に写す）。 */
function channel() {
  const logs = path.join(USER, 'logs');
  return fs.readdirSync(logs, {recursive: true}).filter(name => /UBNF LSP\.log$/.test(name))
    .map(name => fs.readFileSync(path.join(logs, name), 'utf8')).join('\n');
}

// ---- 編集画面 ----
async function open(name, text) {
  fs.writeFileSync(path.join(WORK, name), text);
  const editor = await vscode.window.showTextDocument(vscode.Uri.file(path.join(WORK, name)), {preview: false});
  await run('workbench.action.focusActiveEditorGroup');
  return editor;
}
function caret(editor, line, character) {
  editor.selection = new vscode.Selection(line, character, line, character);
  return sleep(300);
}
const range = r => [r.start.line, r.start.character, r.end.line, r.end.character];
const replace = (editor, text) => editor.edit(edit => edit.replace(new vscode.Range(0, 0, editor.document.lineCount, 0), text));
const completion = (uri, line, character) => until('補完', async () => {
  const list = await run('vscode.executeCompletionItemProvider', uri, new vscode.Position(line, character));
  const labels = list.items.map(item => item.label.label ?? item.label);
  return labels.includes('Item') && labels;
});

async function common() {
  await check('入れた VSIX が読み込まれ、設定は rust', () => {
    const extension = vscode.extensions.getExtension('your-name.ubnf-lsp');
    assert.ok(extension.extensionPath.includes(`${path.sep}ext${path.sep}`), extension.extensionPath);
    assert.equal(vscode.workspace.getConfiguration('ubnfLsp.server').get('backend'), 'rust');
    return {vscode: vscode.version, extension: extension.packageJSON.version};
  });
  await check('拡張ホストから JVM が見えない', () => {
    assert.equal(process.env.JAVA_HOME, undefined);
    assert.deepEqual(process.env.PATH.split(':').filter(dir => fs.existsSync(path.join(dir, 'java'))), []);
    return process.env.PATH;
  });
}

async function edit() {
  const editor = await open('main.ubnf', SOURCE), uri = editor.document.uri;
  await check('補完（API）', async () => {
    const found = await completion(uri, 2, 17);
    assert.ok(found.includes('Start'));
    return `${found.length} 件`;
  });
  await check('補完（Ctrl+Space の候補一覧）', async () => {
    await caret(editor, 2, 21);
    await key('Space', 2);
    const rows = await until('候補一覧', async () => {
      const found = (await visible('.suggest-widget .monaco-list-row')).map(row => row.trim().split('\n')[0]);
      return found.some(row => row.startsWith('Item')) && found;
    });
    await shot('completion');
    await key('Escape');
    return rows.slice(0, 5);
  });
  await check('定義（API、非 BMP 文字の後）', async () => {
    const found = await run('vscode.executeDefinitionProvider', uri, new vscode.Position(2, 18));
    assert.deepEqual(found.map(d => range(d.range)), [[3, 2, 3, 6]]);
    return range(found[0].range);
  });
  await check('定義（F12 で移動）', async () => {
    await caret(editor, 2, 18);
    await key('F12');
    await until('移動', () => vscode.window.activeTextEditor.selection.active.line === 3);
    await shot('definition');
  });
  await check('rename（F2 で入力して確定）', async () => {
    await caret(editor, 2, 18);
    await key('F2');
    await until('rename の入力欄', async () => (await visible('.rename-box input')).includes('Item'));
    await cdp('Input.insertText', {text: 'Word'});
    await shot('rename-input');
    await key('Enter');
    await until('置き換え', () => editor.document.getText() === SOURCE.replaceAll('Item', 'Word'));
    await shot('rename-applied');
  });
  await check('rename の拒否（既にある名前）は文書を変えない', async () => {
    const before = editor.document.getText();
    const outcome = await run('vscode.executeDocumentRenameProvider', uri, new vscode.Position(2, 18), 'Start')
      .then(edits => ({size: edits?.size ?? 0}), error => ({error: error.message}));
    assert.ok(outcome.error || outcome.size === 0, JSON.stringify(outcome));
    assert.equal(editor.document.getText(), before);
    return outcome;
  });
  await check('診断（未定義の規則）', async () => {
    await replace(editor, SOURCE.replace('Item Item', 'Item Missing'));
    const found = await until('診断', () => vscode.languages.getDiagnostics(uri).find(d => d.code === 'E-RULE-UNDEFINED'));
    await run('workbench.actions.view.problems');
    await until('問題パネル', async () => (await visible('.markers-panel .monaco-list-row')).some(t => t.includes('Missing')));
    await shot('diagnostics');
    return {message: found.message, range: range(found.range)};
  });
  await check('診断（構文の間違い）と、直した後に消えること', async () => {
    await replace(editor, 'grammar Broken {');
    await until('構文の診断', () => vscode.languages.getDiagnostics(uri).some(d => d.code === 'ULX-PARSE-001'));
    await replace(editor, SOURCE);
    await until('診断が消える', () => vscode.languages.getDiagnostics(uri).length === 0);
    await shot('repaired');
  });
  await editor.document.save();
  await check('native server は 1 つだけで、java は起動していない', () => {
    assert.equal(servers().length, 1);
    assert.deepEqual(java(), []);
    fs.writeFileSync(path.join(OUT, `${TAG}.pid`), String(servers()[0]));
    return servers();
  });
}

async function failure() {
  const editor = await open('broken.ubnf', 'grammar Broken {');
  await check('起動失敗の通知が画面に出る', async () => {
    const toasts = await until('通知', async () => {
      const found = (await visible('.notification-toast')).map(t => t.trim());
      return found.some(t => t.includes('failed to start (rust). Check ubnfLsp.server.rustPath.')) && found;
    });
    await shot('notification');
    assert.equal(toasts.length, 1, JSON.stringify(toasts));
    assert.ok(toasts[0].includes('Go to output'), toasts[0]); // ボタンのある通知は、文言が切れずに開く
    return toasts;
  });
  await check('出力「UBNF LSP」に原因が残る', async () => {
    await run('ubnfLsp.showServerOutput');
    const line = await until('原因', () => channel().split('\n').find(l => l.includes('failed to start:')));
    await shot('output');
    assert.match(line, TAG === 'missing' ? /ENOENT/ : /EACCES/);
    return line;
  });
  await check('server も java も起動していない（自動で切り替えない）', () => {
    assert.deepEqual(servers(), []);
    assert.deepEqual(java(), []);
  });
  await check('文書は編集して保存できる', async () => {
    assert.ok(await editor.edit(change => change.insert(new vscode.Position(0, 0), '// still editable\n')));
    assert.ok(await editor.document.save());
    assert.deepEqual(vscode.languages.getDiagnostics(editor.document.uri), []);
  });
}

async function scenario() {
  const reloading = path.join(OUT, `${TAG}.reloading`);
  await connect();
  if (fs.existsSync(reloading)) { // Reload Window の後の 2 回目
    await check('Reload Window で前の server が終わり、新しい server で補完できる', async () => {
      const before = Number(fs.readFileSync(path.join(OUT, `${TAG}.pid`), 'utf8'));
      const uri = vscode.Uri.file(path.join(WORK, 'main.ubnf'));
      await vscode.window.showTextDocument(uri);
      await completion(uri, 2, 17);
      await until('前の server の終了', () => dead(before));
      assert.equal(servers().length, 1);
      return {before, after: servers()};
    });
  } else {
    await common();
    if (TAG === 'missing' || TAG === 'plain') await failure();
    else if (TAG === 'crash') {
      await check('native server が動いている', async () => {
        await completion((await open('main.ubnf', SOURCE)).document.uri, 2, 17);
        assert.equal(servers().length, 1);
        return servers();
      });
    } else {
      await edit();
      fs.writeFileSync(reloading, '');
      return run('workbench.action.reloadWindow').catch(() => {}); // 拡張ホストごと終わるので Canceled になる
    }
  }
  fs.writeFileSync(path.join(OUT, `${TAG}.done`), '');
  if (TAG !== 'crash') await run('workbench.action.quit');
}

exports.activate = () => {
  scenario().catch(async error => {
    say(`NG   台本: ${error && error.stack || error}`);
    await run('workbench.action.quit');
  });
};
