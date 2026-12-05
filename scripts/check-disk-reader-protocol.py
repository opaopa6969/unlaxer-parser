#!/usr/bin/env python3
"""#911: 決定的な stat/open 差替えを実 CLI と実 stdio で比較する。Linux 用。"""
import argparse
import hashlib
import importlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile

protocol = importlib.import_module('check-ubnf-authoring-lsp')
ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--java', required=True)
    parser.add_argument('--classpath', required=True)
    parser.add_argument('--rust', required=True, type=Path)
    parser.add_argument('--directory', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    args.directory.mkdir(parents=True, exist_ok=True)
    java = protocol.java_with_tmpdir(args.java) + ['--enable-preview', '-Xmx1g', '-cp', args.classpath]
    evidence = []
    artifact = (ROOT / 'unlaxer-dsl/src/main/resources/ubnf-packages/std-layout-1.0.0.json').read_bytes()
    digest = hashlib.sha256(artifact).hexdigest()
    manifest = json.dumps({'schemaVersion': 1, 'dependencies': {
        'std/layout': {'version': '1.0.0', 'source': 'builtin:std/layout@1.0.0'}}})
    lock = json.dumps({'schemaVersion': 1, 'roots': {'std/layout': '1.0.0'}, 'packages': {
        'std/layout': {'id': 'std/layout', 'version': '1.0.0', 'sha256': digest, 'dependencies': {}}}})
    with tempfile.TemporaryDirectory(prefix='reader-wire-', dir=args.directory) as temporary:
        work = Path(temporary)
        shim = work / 'swap.so'
        subprocess.run([os.environ.get('CC', 'cc'), '-shared', '-fPIC', '-std=c11',
                        str(ROOT / 'scripts/fixtures/disk-reader-swap.c'), '-ldl', '-o', str(shim)],
                       check=True, timeout=30)
        rows = (ROOT / 'spec-corpus/disk-reader-replacements.tsv').read_text().splitlines()
        for row in rows:
            if not row or row.startswith('#'):
                continue
            subject, kind, error = row.split('\t')
            if kind == 'regular':
                continue
            print(subject, kind, flush=True)
            folder = work / str(len(evidence))
            folder.mkdir()
            (folder / 'ubnf.json').write_text(manifest)
            (folder / 'ubnf.lock.json').write_text(lock)
            cache = folder / '.ubnf-cache/packages'
            cache.mkdir(parents=True)
            (cache / (digest + '.json')).write_bytes(artifact)
            local = subject == 'local import'
            target = folder / ('tokens.ubnf' if local else 'ubnf.json' if subject == 'manifest' else 'ubnf.lock.json')
            original = "grammar Library { @ubnf: v2 token Item ::= 'a'; }\n" if local else manifest if subject == 'manifest' else lock
            declaration = "@import x from 'tokens.ubnf'" if local else "@import layout from 'pkg:std/layout'"
            alias = 'x' if local else 'layout'
            source = f"grammar Main {{ // 😀\r\n {declaration}\r\n @ubnf: v2\r\n @root @mapping(Value) Start ::= 'a';\r\n}}"
            main_path = folder / 'main.ubnf'
            main_path.write_text(source, newline='')
            expected = [{'range': {'start': {'line': 1, 'character': 1},
                                   'end': {'line': 1, 'character': 1 + len(declaration)}},
                         'severity': 1, 'code': 'E-MODULE', 'source': 'ubnf-module',
                         'message': f'import {alias}: {error}'}]
            replacement = folder / 'r'
            writer = None
            endpoint = None
            try:
                if kind.startswith('fifo'):
                    os.mkfifo(replacement)
                    if kind == 'fifo-writer':
                        writer = os.open(replacement, os.O_RDWR | os.O_NONBLOCK)
                elif kind == 'socket':
                    endpoint = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                    endpoint.bind(str(replacement))
                elif kind in ('zero', 'null'):
                    replacement = Path('/dev') / kind
                elif kind == 'directory':
                    replacement.mkdir()
                elif kind == 'oversized':
                    with replacement.open('wb') as stream:
                        stream.truncate((64 if local else 8) * 1024 * 1024 + 1)
                else:
                    raise AssertionError(kind)

                arm = folder / 'arm'

                def reset(armed=True):
                    target.unlink(missing_ok=True)
                    target.write_text(original)
                    arm.unlink(missing_ok=True)
                    if armed:
                        arm.write_text('1')

                def wrapped(command):
                    return ['/usr/bin/env', 'LD_PRELOAD=' + str(shim),
                            'UNLAXER_TEST_SWAP_PATH=' + str(target),
                            'UNLAXER_TEST_SWAP_WITH=' + str(replacement),
                            'UNLAXER_TEST_SWAP_ARM=' + str(arm)] + command

                for host, command in [('java', java + ['org.unlaxer.dsl.lsp.ubnf.UBNFLspLauncherExt']),
                                      ('rust', [str(args.rust)])]:
                    reset()
                    client = protocol.Client(wrapped(command), native=host == 'rust')
                    try:
                        client.result('initialize', {'processId': None, 'rootUri': folder.as_uri(), 'capabilities': {}})
                        client.send('initialized', {})
                        uri = main_path.as_uri()
                        for attack in range(3):
                            reset()
                            if attack == 0:
                                client.send('textDocument/didOpen', {'textDocument': {
                                    'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': source}})
                            else:
                                client.send('textDocument/didChange', {'textDocument': {'uri': uri, 'version': attack + 1},
                                                                     'contentChanges': [{'text': source + '\n' * attack}]})
                            actual = client.diagnostics(uri)
                            assert target.is_symlink() and not arm.exists(), (row, host, '差替えが実行されていない')
                            assert actual == expected, (row, host, actual, expected)
                        reset(armed=False)
                        client.send('textDocument/didChange', {'textDocument': {'uri': uri, 'version': 4},
                                                             'contentChanges': [{'text': source + '\n' * 3}]})
                        assert client.diagnostics(uri) == [], (row, host, '正常importを再開できない')
                        params = {'textDocument': {'uri': uri}, 'position': {'line': 3, 'character': 1}}
                        completion = client.result('textDocument/completion', params)
                        assert any(item['label'] == 'Start' for item in completion), (row, host, completion)
                        assert client.result('shutdown') is None
                        client.send('exit')
                        assert client.process.wait(timeout=5) == 0
                    finally:
                        client.close()
                exits = {}
                for host, command in [('java-rust', java + ['org.unlaxer.dsl.CodegenMain']),
                                      ('rust', [str(args.rust.with_name('unlaxer'))]),
                                      ('java-flags', java + ['org.unlaxer.dsl.CodegenMain'])]:
                    reset()
                    output = folder / host
                    options = ['--grammar', str(main_path), '--output', str(output), '--generators', 'Parser'] if host == 'java-flags' else [
                        'generate', '--target', 'rust', '--grammar', str(main_path), '--output', str(output)]
                    env = dict(os.environ)
                    if host == 'rust':
                        env.update(PATH='', JAVA_HOME='/nonexistent-java')
                    result = subprocess.run(wrapped(command) + options, capture_output=True, text=True, timeout=20, env=env)
                    assert target.is_symlink(), (row, host, '差替えが実行されていない')
                    assert result.returncode != 0 and error in result.stderr, (row, host, result)
                    assert not output.exists(), (row, host, '部分出力')
                    exits[host] = result.returncode
                evidence.append({'subject': subject, 'replacement': kind, 'diagnostics': expected,
                                 'cliExits': exits, 'repeatedAttacksPerSession': 3, 'followup': '正常importとcompletion'})
            finally:
                if writer is not None:
                    os.close(writer)
                if endpoint is not None:
                    endpoint.close()
    assert len(evidence) == 21
    args.output.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + '\n')


if __name__ == '__main__':
    main()
