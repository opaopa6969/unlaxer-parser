const assert = require('node:assert/strict');
const path = require('node:path');
const vscode = require('vscode');

exports.verify = async function () {
  const file = vscode.Uri.file(path.join(process.env.UBNF_PACKAGED_ROOT, '..', 'editing 😀.ubnf'));
  const source = "grammar G {\r\n @package: org.example\r\n token NUMBER = NumberParser\r\n @root @mapping(Value, params=[value])\r\n Start ::= NUMBER @value;\r\n}";
  await vscode.workspace.fs.writeFile(file, Buffer.from(source));
  const document = await vscode.workspace.openTextDocument(file);
  await vscode.window.showTextDocument(document);

  let warning;
  const deadline = Date.now() + 30000;
  do {
    warning = vscode.languages.getDiagnostics(file).find(d => d.code === 'W-TOKEN-UNRESOLVED');
    if (warning) break;
    await new Promise(resolve => setTimeout(resolve, 100));
  } while (Date.now() < deadline);
  assert.ok(warning, 'expected an unresolved parser diagnostic');
  assert.equal(document.getText(warning.range), 'NumberParser');

  const candidate = 'org.unlaxer.parser.elementary.NumberParser';
  const actions = await vscode.commands.executeCommand('vscode.executeCodeActionProvider', file, warning.range);
  const fix = actions.find(action => action.title === `Replace with '${candidate}'`);
  assert.equal(fix?.kind?.value, 'quickfix');
  assert.deepEqual(fix.edit.get(file).map(edit => [document.getText(edit.range), edit.newText]),
    [['NumberParser', candidate]]);

  const signature = await vscode.commands.executeCommand(
    'vscode.executeSignatureHelpProvider', file, new vscode.Position(3, 23), ',');
  assert.equal(signature?.signatures[0]?.label, '@mapping(TypeName, params=[field1, field2, ...])');
  assert.equal(signature.activeParameter, 1);

  const legend = await vscode.commands.executeCommand('vscode.provideDocumentSemanticTokensLegend', file);
  assert.equal(legend?.tokenTypes[3], 'macro');
  const tokens = await vscode.commands.executeCommand('vscode.provideDocumentSemanticTokens', file);
  assert.deepEqual(Array.from(tokens.data.slice(0, 15)), [0, 0, 7, 0, 0, 0, 8, 1, 2, 0, 0, 2, 1, 6, 0]);

  console.log('Packaged editing: FQN quick fix, annotation signature and full semantic tokens passed');
};
