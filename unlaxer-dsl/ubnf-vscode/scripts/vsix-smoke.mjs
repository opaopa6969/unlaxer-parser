import assert from 'node:assert/strict';
import {mkdtemp, mkdir, writeFile, readdir, readFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import {runTests} from '@vscode/test-electron';

const root = fileURLToPath(new URL('../', import.meta.url));
const files = (await readdir(path.join(root, 'target'))).filter(file => file.endsWith('.vsix'));
if (!process.argv[2]) assert.equal(files.length, 1, 'Specify a VSIX path when target has multiple packages.');
const artifact = process.argv[2] ? path.resolve(process.argv[2]) : path.join(root, 'target', files[0]);
const scratch = await mkdtemp(path.join(tmpdir(), 'ubnf-vsix-smoke-'));
try {
  execFileSync('unzip', ['-q', artifact, '-d', scratch]);
  const packaged = path.join(scratch, 'extension');
  const manifest = JSON.parse(await readFile(path.join(packaged, 'package.json'), 'utf8'));
  assert.equal(manifest.name, 'ubnf-lsp');
  // The historical .vscodeignore excluded all runtime dependencies. Loading the
  // extracted VSIX (not this checkout's node_modules) makes that failure visible.
  const rust = process.env.UBNF_TEST_BACKEND === 'rust';
  const tests = (suite, profile, env = {}) => runTests({
    extensionDevelopmentPath: packaged,
    extensionTestsPath: path.join(root, 'scripts', suite),
    extensionTestsEnv: {UBNF_PACKAGED_ROOT: packaged, ...env},
    launchArgs: ['--disable-extensions', '--disable-workspace-trust', '--skip-welcome', '--skip-release-notes',
      '--no-sandbox', '--password-store=basic', '--user-data-dir', path.join(scratch, profile), '--extensions-dir', path.join(scratch, 'extensions')]
  });
  const configure = async (profile, settings) => {
    await mkdir(path.join(scratch, profile, 'User'), {recursive: true});
    await writeFile(path.join(scratch, profile, 'User/settings.json'), JSON.stringify(settings));
  };
  if (rust) {
    assert.ok(path.isAbsolute(process.env.UBNF_TEST_RUST_PATH ?? ''), 'absolute native server path required');
    const native = rustPath => ({'ubnfLsp.server.backend': 'rust', 'ubnfLsp.server.rustPath': rustPath,
      'ubnfLsp.server.javaPath': '/nonexistent-java'});
    await configure('user', native(process.env.UBNF_TEST_RUST_PATH));
    await tests('vsix-rust-suite.cjs', 'user');
    // A launch that cannot succeed (#902): each has its own profile and extension host.
    const plain = path.join(scratch, 'not-executable');
    await writeFile(plain, 'not a program', {mode: 0o644});
    for (const [profile, rustPath] of [['missing', path.join(scratch, 'missing-server')], ['plain', plain]]) {
      await configure(profile, native(rustPath));
      await tests('vsix-launch-failure.cjs', profile, {UBNF_EXPECTED_BACKEND: 'rust'});
    }
  } else {
    await tests('vsix-suite.cjs', 'user');
    await configure('missing', {'ubnfLsp.server.javaPath': path.join(scratch, 'missing-java')});
    await tests('vsix-launch-failure.cjs', 'missing', {UBNF_EXPECTED_BACKEND: 'java'});
  }
} finally {
  // Only the directory created above: never touches a user's editor profile.
  await rm(scratch, {recursive: true, force: true});
}
