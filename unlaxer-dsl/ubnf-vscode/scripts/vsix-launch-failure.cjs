// A language server that cannot start: what the user sees, and what is left behind (#902).
const vscode = require('vscode');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {createRequire} = require('node:module');

// Direct children of this extension host that run a language server.
function servers() {
  return fs.readdirSync('/proc').filter(name => /^\d+$/.test(name)).filter(pid => {
    try {
      const stat = fs.readFileSync(`/proc/${pid}/stat`, 'utf8');
      return Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1]) === process.pid
        && /ubnf-lsp-server\.jar|ubnf-language-server|missing-server|not-executable/.test(fs.readFileSync(`/proc/${pid}/cmdline`, 'utf8'));
    } catch { return false; }
  });
}

exports.run = async function () {
  const backend = process.env.UBNF_EXPECTED_BACKEND;
  const extension = vscode.extensions.getExtension('your-name.ubnf-lsp');
  assert.equal(extension.extensionPath, process.env.UBNF_PACKAGED_ROOT);
  assert.equal(vscode.workspace.getConfiguration('ubnfLsp').get('server.backend'), backend);
  assert.ok(!extension.isActive, 'the failure must be observed from activation on');
  const main = path.join(extension.extensionPath, 'out/extension.js');
  // The API object of the extension itself, so its own error message is the one recorded.
  const {window} = createRequire(main)('vscode');
  const shown = [];
  window.showErrorMessage = async message => { shown.push(message); };
  const unhandled = [];
  process.on('unhandledRejection', error => unhandled.push(String(error)));

  await extension.activate();
  const expected = `UBNF language server failed to start (${backend}). ` +
    (backend === 'rust' ? 'Check ubnfLsp.server.rustPath. ' : 'Java 21+ is required. ') +
    "See output channel 'UBNF LSP' for details.";
  const deadline = Date.now() + 30000;
  while (!shown.includes(expected) && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 50));
  assert.ok(shown.includes(expected), `launch failure is shown: ${JSON.stringify(shown)}`);
  assert.deepEqual(servers(), [], 'no server process, and no fallback to the other backend');

  // The document stays editable without a server.
  const file = vscode.Uri.file(path.join(process.env.UBNF_PACKAGED_ROOT, '..', 'no-server.ubnf'));
  await vscode.workspace.fs.writeFile(file, Buffer.from('grammar Broken {'));
  const document = await vscode.workspace.openTextDocument(file);
  const editor = await vscode.window.showTextDocument(document);
  assert.equal(document.languageId, 'ubnf');
  assert.ok(await editor.edit(edit => edit.insert(new vscode.Position(0, 0), '// still editable\n')));
  assert.deepEqual(vscode.languages.getDiagnostics(file), []);

  await require(main).deactivate();
  await new Promise(resolve => setTimeout(resolve, 500));
  assert.deepEqual(servers(), [], 'deactivate leaves no server process');
  assert.deepEqual(unhandled.filter(error => error.includes('Client is not running')), [], 'shutdown does not stop a client that never ran');
  console.log(`Packaged VSIX: ${backend} launch failure is shown, starts no process and shuts down cleanly`);
};
