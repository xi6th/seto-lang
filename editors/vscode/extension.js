// Seto for VS Code: Run, Build, Show Assembly, and compiler errors as squiggles.
// Plain JavaScript on purpose: nothing to build, no dependencies.
const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

let diagnostics;
const timers = new Map();

function compilerPath(doc) {
  const configured = vscode.workspace.getConfiguration('seto').get('compilerPath');
  if (configured) return configured;
  const folder = (doc && vscode.workspace.getWorkspaceFolder(doc.uri)) || (vscode.workspace.workspaceFolders || [])[0];
  if (folder) {
    for (const rel of ['target/release/setoc', 'target/debug/setoc']) {
      const p = path.join(folder.uri.fsPath, rel);
      if (fs.existsSync(p)) return p;
    }
  }
  return 'setoc';
}

function activeSeto() {
  const ed = vscode.window.activeTextEditor;
  if (!ed || ed.document.languageId !== 'seto') {
    vscode.window.showWarningMessage('Open a .seto file first.');
    return null;
  }
  return ed.document;
}

function quote(s) { return `"${s.replace(/(["\\$`])/g, '\\$1')}"`; }

async function runInTerminal(extra) {
  const doc = activeSeto();
  if (!doc) return;
  await doc.save();
  let term = vscode.window.terminals.find(t => t.name === 'Seto');
  if (!term) term = vscode.window.createTerminal({ name: 'Seto', cwd: path.dirname(doc.fileName) });
  term.show(true);
  term.sendText(`${quote(compilerPath(doc))} run ${quote(doc.fileName)}${extra ? ' ' + extra : ''}`);
}

async function build() {
  const doc = activeSeto();
  if (!doc) return;
  await doc.save();
  const out = doc.fileName.replace(/\.seto$/, '');
  cp.execFile(compilerPath(doc), ['build', doc.fileName, '-o', out], (err, so, se) => {
    if (err) vscode.window.showErrorMessage((se || String(err)).split('\n')[0]);
    else vscode.window.showInformationMessage(`Built ${path.basename(out)}`);
    check(doc);
  });
}

async function showAsm() {
  const doc = activeSeto();
  if (!doc) return;
  await doc.save();
  const tmp = path.join(os.tmpdir(), `seto-${process.pid}-${Date.now()}.s`);
  cp.execFile(compilerPath(doc), ['build', doc.fileName, '--emit-asm', '-o', tmp], async (err, so, se) => {
    if (err) return vscode.window.showErrorMessage((se || String(err)).split('\n')[0]);
    const text = fs.readFileSync(tmp, 'utf8');
    fs.unlink(tmp, () => {});
    const d = await vscode.workspace.openTextDocument({ content: text, language: 'asm' });
    vscode.window.showTextDocument(d, vscode.ViewColumn.Beside);
  });
}

// setoc prints "<file>: error: line N: message" followed by the source line.
function parseErrors(doc, stderr) {
  const out = [];
  for (const line of stderr.split('\n')) {
    const m = /error: line (\d+): (.*)$/.exec(line);
    if (!m) continue;
    const n = Math.max(0, Math.min(parseInt(m[1], 10) - 1, doc.lineCount - 1));
    const text = doc.lineAt(n);
    const range = new vscode.Range(n, text.firstNonWhitespaceCharacterIndex, n, text.text.length);
    out.push(new vscode.Diagnostic(range, m[2], vscode.DiagnosticSeverity.Error));
  }
  if (!out.length && stderr.trim()) {
    const first = stderr.split('\n').find(l => l.includes('error')) || stderr.split('\n')[0];
    out.push(new vscode.Diagnostic(new vscode.Range(0, 0, 0, 1), first, vscode.DiagnosticSeverity.Error));
  }
  return out;
}

function check(doc) {
  if (doc.languageId !== 'seto' || doc.uri.scheme !== 'file') return;
  if (!vscode.workspace.getConfiguration('seto').get('checkOnSave')) return;
  const tmp = path.join(os.tmpdir(), `seto-check-${process.pid}.s`);
  cp.execFile(compilerPath(doc), ['build', doc.fileName, '--emit-asm', '-o', tmp], { timeout: 30000 }, (err, so, se) => {
    fs.unlink(tmp, () => {});
    if (err && err.code === 'ENOENT') {
      diagnostics.delete(doc.uri);
      return vscode.window.showWarningMessage('Seto: setoc not found. Set "seto.compilerPath" in the settings.');
    }
    diagnostics.set(doc.uri, err ? parseErrors(doc, se || '') : []);
  });
}

function activate(context) {
  diagnostics = vscode.languages.createDiagnosticCollection('seto');
  context.subscriptions.push(
    diagnostics,
    vscode.commands.registerCommand('seto.run', () => runInTerminal('')),
    vscode.commands.registerCommand('seto.runRelease', () => runInTerminal('--release')),
    vscode.commands.registerCommand('seto.build', build),
    vscode.commands.registerCommand('seto.showAsm', showAsm),
    vscode.workspace.onDidSaveTextDocument(check),
    vscode.workspace.onDidOpenTextDocument(check),
    vscode.workspace.onDidCloseTextDocument(d => diagnostics.delete(d.uri))
  );
  vscode.workspace.textDocuments.forEach(check);
}

function deactivate() {}
module.exports = { activate, deactivate };
