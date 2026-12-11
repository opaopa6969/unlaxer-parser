"""#894/#1024/#1048/#1049/#1050: root/header/body/module/recognition JSON.

The oracle is authored from the fixed Java source, never from observed replies.
Only URI/path substitution and LF/CRLF coordinate conversion are mechanical.
"""
import hashlib
import json
import time
from pathlib import Path

from ubnf_authoring_navigation import rename_rejected

ROOT = Path(__file__).resolve().parents[1]
MODULE_PREFIX = 'import を解決できません。保存場所・alias・token 名を確認してください: '


def position(source, at):
    before = source[:at]
    return {'line': before.count('\n'),
            'character': len(before.rsplit('\n', 1)[-1].encode('utf-16-le')) // 2}


def diagnostic(source, start, end, message):
    return {'range': {'start': position(source, start), 'end': position(source, end)},
            'severity': 1, 'code': 'E-MODULE', 'source': 'ubnf-module', 'message': message}


def published(client, uri, expected):
    actual = client.diagnostics_params(uri)
    oracle = {'uri': uri, 'version': 0, 'diagnostics': expected}
    assert actual == oracle, (client.fixture, 'expected', oracle, 'actual', actual)


def opened(client, uri, source, expected):
    client.send('textDocument/didOpen', {'textDocument': {
        'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': source}})
    published(client, uri, expected)


def hover(client, uri, source, expected):
    actual = client.result('textDocument/hover', {
        'textDocument': {'uri': uri}, 'position': position(source, len(source))})
    assert actual == expected, (client.fixture, expected, actual)


def run_syntax_status(clients, directory):
    fixture = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/syntax-status.json').read_text())
    assert len(fixture['rootFailures']) == 14 and len(fixture['statusFailures']) == 9
    assert len(fixture['modules']) == 30
    assert len(fixture['moduleParses']) == 34
    assert len(fixture['recognition']) == 16
    assert len(fixture['headerFailures']) == 29
    assert len(fixture['bodyFailures']) == 39
    config = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/configuration.json').read_text())
    evidence = []
    for host, client in zip(('java', 'rust'), clients):
        assert client.result('initialize', {'capabilities': {}}) == config['expected']['default'][host]
        client.send('initialized')
    body_elapsed = 0.0
    for case in fixture['rootFailures'] + fixture['statusFailures'] + fixture['headerFailures'] + fixture['bodyFailures']:
        started = time.monotonic()
        uri = (directory / (case['id'] + '.ubnf')).as_uri()
        for client in clients:
            client.fixture = 'syntax-root/' + case['id']
            opened(client, uri, case['source'], case['diagnostics'])
            if 'hover' in case:
                hover(client, uri, case['source'], case['hover'])
            client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
        evidence.append({'case': case['id'], 'contract': 'body-full-diagnostic-json' if case in fixture['bodyFailures'] else 'header-full-diagnostic-json'
                         if case in fixture['headerFailures'] else 'root-full-json-and-hover'})
        if case in fixture['bodyFailures']:
            body_elapsed += time.monotonic() - started
    print(f'#1048 本文39ケース: {body_elapsed:.3f} 秒', flush=True)
    for case in fixture['modules'] + fixture['moduleParses']:
        # Module bodies state their own line endings: positions and the echoed text depend on them.
        for ending in ('\n',) if case in fixture['moduleParses'] else ('\n', '\r\n'):
            folder = directory / (case['id'] + ('-crlf' if ending == '\r\n' else '-lf'))
            folder.mkdir()
            for name, text in case.get('files', {}).items():
                (folder / name).write_bytes(text.replace('\n', ending).encode())
            if 'package' in case:
                package(folder, case['package'])
            declarations = [f"@import {alias} from '{path}'" for alias, path in case['imports']]
            source = ending.join(['// 😀', 'grammar Main {', *[' ' + d for d in declarations],
                                  " @ubnf: v2", " @root Start ::= " + case.get('body', "'x'") + ';', '}'])
            source = case.get('prelude', '').replace('\n', ending) + case.get('source', source)
            uri = case.get('uri', (folder / 'main space 😀.ubnf').as_uri())
            if 'globalError' in case:
                oracle = [diagnostic(source, 0, 1, MODULE_PREFIX + case['globalError'])]
            else:
                oracle = [diagnostic(source, source.index(decl), source.index(decl) + len(decl),
                                     error.replace('$DIR', str(folder)))
                          for decl, error in case.get('preludeErrors', [])
                          + [(d, e) for d, e in zip(declarations, case['errors']) if e is not None]]
            if case.get('recovered'):
                # The editor's recovery/outer catch is one UTF-16 unit,
                # while the root syntax diagnostic is one whole scalar.
                for d in oracle:
                    d['range'] = {'start': {'line': 0, 'character': 0},
                                  'end': {'line': 0, 'character': 1}}
                root = json.loads(json.dumps(fixture['rootFailures'][2]['diagnostics'][0]))
                root['data']['totalLength'] = len(source.encode('utf-16-le')) // 2
                oracle.insert(0, root)
            before = {p: p.read_bytes() for p in folder.rglob('*') if p.is_file()}
            for client in clients:
                client.fixture = 'module/' + folder.name
                opened(client, uri, source, oracle)
                hover(client, uri, source, {'contents': {'kind': 'markdown', 'value':
                      'Parse error at offset 0' if case.get('recovered') else 'Valid UBNF'}})
                client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
            assert before == {p: p.read_bytes() for p in folder.rglob('*') if p.is_file()}
            evidence.append({'case': folder.name, 'contract': 'module-full-json-read-only'})
    started = time.monotonic()
    for case in fixture['recognition']:
        evidence.append(recognized(clients, directory, case))
    evidence.append(dropped(clients, directory))
    print(f'#1050 構文認識17ケース: {time.monotonic() - started:.3f} 秒', flush=True)
    evidence.extend(buffers(clients, directory, fixture['rootFailures'][2]))
    evidence.extend(disk(clients, directory))
    for client in clients:
        assert client.result('shutdown') is None
        response = client.request('textDocument/hover', {})
        assert response == {'jsonrpc': '2.0', 'id': client.serial, 'error': {
            'code': -32600, 'message': 'Server has shut down'}}
        client.send('exit')
        assert client.process.wait(timeout=60) == 0
        assert not client.pending, client.pending
        assert all(isinstance(item, EOFError) for item in list(client.messages.queue))
    evidence.append({'case': 'shutdown-rejection-and-exit', 'contract': 'full-response'})
    return evidence


def recognized(clients, directory, case):
    """The base parse decides the syntax reply; only the mapper parse authorizes an edit."""
    folder = directory / case['id']
    folder.mkdir()
    for name, text in case.get('files', {}).items():
        (folder / name).write_bytes(text.encode())
    uri = (folder / 'main.ubnf').as_uri()
    for client in clients:
        client.fixture = 'recognition/' + case['id']
        opened(client, uri, case['source'], case['diagnostics'])
        hover(client, uri, case['source'], case['hover'])
        if 'rename' in case:
            line, character = case['rename']['at']
            params = {'textDocument': {'uri': uri}, 'newName': 'Renamed_2',
                      'position': {'line': line, 'character': character}}
            if 'edits' in case['rename']:
                actual = client.result('textDocument/rename', params)
                assert actual == {'changes': {uri: [{'range': r, 'newText': 'Renamed_2'}
                                                    for r in case['rename']['edits']]}}, (client.fixture, actual)
            else:
                rename_rejected(client, params, client.fixture)
        client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
    return {'case': case['id'], 'contract': 'recognition-full-json'}


def dropped(clients, directory):
    """Java raises at its parser-frame limit before it stores or publishes anything."""
    folder = directory / 'dropped'
    folder.mkdir()
    module = (folder / 'tokens.ubnf').as_uri()
    peer = (folder / 'peer.ubnf').as_uri()
    # One group takes six parser frames: 16 more than the 1,024 available.
    deep = "grammar Deep { @root A ::= " + '(' * 170 + "'a'" + ')' * 170 + '; }'
    good = "grammar T { @ubnf: v2 token A ::= 'a'; }"
    source = "grammar Main { @import a from 'tokens.ubnf' @ubnf: v2 @root Start ::= a.A; }"
    valid = {'contents': {'kind': 'markdown', 'value': 'Valid UBNF'}}
    for client in clients:
        client.fixture = 'recognition/frame-limit'

        def change(text):
            client.send('textDocument/didChange', {'textDocument': {'uri': module, 'version': 2},
                                                  'contentChanges': [{'text': text}]})

        client.send('textDocument/didOpen', {'textDocument': {
            'uri': module, 'languageId': 'ubnf', 'version': 1, 'text': deep}})
        hover(client, module, 'grammar', None)
        assert not client.pending, client.pending
        opened(client, module, good, [])
        opened(client, peer, source, [])
        # The former buffer stays; neither it nor its importer is diagnosed again.
        change(deep)
        hover(client, module, good, valid)
        assert not client.pending, client.pending
        change(good.replace('token A', 'token B'))
        published(client, module, [])
        published(client, peer, [diagnostic(source, 0, 1, MODULE_PREFIX
                                            + 'E-MODULE: undefined imported token: a.A')])
        client.send('textDocument/didClose', {'textDocument': {'uri': peer}})
        client.send('textDocument/didClose', {'textDocument': {'uri': module}})
        hover(client, module, 'grammar', None)
        assert not client.pending, client.pending
    return {'case': 'frame-limit', 'contract': 'recognition-full-json'}


def buffers(clients, directory, broken):
    """Multiple failures refresh after open/change/save/close, using local overlays."""
    folder = directory / 'buffers'
    folder.mkdir()
    module = folder / 'tokens.ubnf'
    disk = "grammar T { @ubnf: v2 token A ::= 'a'; }"
    module.write_text(disk)
    uri = (folder / 'main.ubnf').as_uri()
    peer = (folder / 'peer.ubnf').as_uri()
    source = "grammar Main { @import a from 'tokens.ubnf' @ubnf: v2 @root Start ::= a.A; }"
    changed = disk.replace('token A', 'token B')
    failure = [diagnostic(source, 0, 1, MODULE_PREFIX + 'E-MODULE: undefined imported token: a.A')]
    for client in clients:
        client.fixture = 'module-read-only-overlay-lifecycle'
        for target in (uri, peer):
            opened(client, target, source, [])
        published(client, uri, [])
        opened(client, module.as_uri(), changed, [])
        for target in (uri, peer):
            published(client, target, failure)
        client.send('textDocument/didChange', {'textDocument': {'uri': module.as_uri(), 'version': 0},
                                              'contentChanges': [{'text': disk}]})
        published(client, module.as_uri(), [])
        for target in (uri, peer):
            published(client, target, [])
        client.send('textDocument/didChange', {'textDocument': {'uri': module.as_uri(), 'version': 0},
                                              'contentChanges': [{'text': changed}]})
        published(client, module.as_uri(), [])
        for target in (uri, peer):
            published(client, target, failure)
        # An import sees the open buffer's whole parse failure, not the file on disk.
        client.send('textDocument/didChange', {'textDocument': {'uri': module.as_uri(), 'version': 0},
                                              'contentChanges': [{'text': broken['source']}]})
        published(client, module.as_uri(), broken['diagnostics'])
        declaration = "@import a from 'tokens.ubnf'"
        at = source.index(declaration)
        for target in (uri, peer):
            published(client, target, [diagnostic(source, at, at + len(declaration),
                                                  'import a: UBNF パース失敗: ' + broken['source'])])
        client.send('textDocument/didChange', {'textDocument': {'uri': module.as_uri(), 'version': 0},
                                              'contentChanges': [{'text': changed}]})
        published(client, module.as_uri(), [])
        for target in (uri, peer):
            published(client, target, failure)
        # didSave text does not replace the open buffer or write to disk.
        client.send('textDocument/didSave', {'textDocument': {'uri': module.as_uri()}, 'text': disk})
        for target in (uri, peer):
            published(client, target, failure)
        client.send('textDocument/didClose', {'textDocument': {'uri': module.as_uri()}})
        for target in (uri, peer):
            published(client, target, [])
        for target in (uri, peer):
            client.send('textDocument/didClose', {'textDocument': {'uri': target}})
            assert client.result('textDocument/hover', {'textDocument': {'uri': target},
                                                       'position': {'line': 0, 'character': 0}}) is None
        # Closing the first importer re-diagnoses the second importer.
        # Consume the notification before checking the transport barrier.
        published(client, peer, [])
        assert not client.pending and client.messages.empty(), (client.process.args[0], client.pending, list(client.messages.queue))
    assert module.read_text() == disk
    return [{'case': 'multiple-documents-open-change-save-close', 'contract': 'full-module-json'}]


def disk(clients, directory):
    """Every query reads the disk again; only a document notification republishes."""
    folder = directory / 'disk'
    folder.mkdir()
    module = folder / 'tokens.ubnf'
    good = "grammar T { @ubnf: v2 token A ::= 'a'; }"
    main, peer, closed = [(folder / name).as_uri() for name in ('main.ubnf', 'peer.ubnf', 'closed.ubnf')]
    local = "grammar Main { @import a from 'tokens.ubnf' @ubnf: v2 @root Start ::= a.A; }"
    shared = local.replace("'tokens.ubnf'", "'pkg:team/test'")
    undefined = [diagnostic(local, 0, 1, MODULE_PREFIX + 'E-MODULE: undefined imported token: a.A')]

    def importing(source, declaration, message):
        at = source.index(declaration)
        return [diagnostic(source, at, at + len(declaration), message)]

    missing = importing(local, "@import a from 'tokens.ubnf'", f'import a: {module}')
    hashed = importing(shared, "@import a from 'pkg:team/test'",
                       'import a: E-PACKAGE: artifact hash mismatch: team/test')
    position_of_use = position(local, local.index('a.A') + 2)
    target = [{'uri': module.as_uri(), 'range': {'start': position(good, good.index('A ::=')),
                                                 'end': position(good, good.index('A ::=') + 1)}}]

    def saved(client):
        # A document that was never opened still refreshes every importer.
        client.send('textDocument/didSave', {'textDocument': {'uri': closed}})

    for client in clients:
        client.fixture = 'module-disk-lifecycle'
        module.write_text(good)
        package(folder, 'valid')

        def definition(expected):
            actual = client.result('textDocument/definition', {'textDocument': {'uri': main},
                                                                'position': position_of_use})
            assert actual == expected, (client.fixture, expected, actual)

        opened(client, main, local, [])
        # Opening the second importer also diagnoses the first one again.
        opened(client, peer, shared, [])
        published(client, main, [])
        definition(target)
        for change, expected, found in (
                (lambda: module.write_text(good.replace('token A', 'token B')), undefined, []),
                (module.unlink, missing, []),
                (lambda: module.write_text(good), [], target)):
            change()
            definition(found)
            assert not client.pending, client.pending
            saved(client)
            published(client, main, expected)
            published(client, peer, [])
        for mode, expected in (('hash', hashed), ('valid', [])):
            package(folder, mode)
            saved(client)
            published(client, main, [])
            published(client, peer, expected)
        # Neither a refresh nor an importer's failure writes a lock or a cache entry.
        before = {p: p.read_bytes() for p in folder.rglob('*') if p.is_file()}
        saved(client)
        published(client, main, [])
        published(client, peer, [])
        assert before == {p: p.read_bytes() for p in folder.rglob('*') if p.is_file()}
        client.send('textDocument/didClose', {'textDocument': {'uri': main}})
        published(client, peer, [])
        client.send('textDocument/didClose', {'textDocument': {'uri': peer}})
        hover(client, peer, 'grammar', None)
        assert not client.pending, client.pending
    return [{'case': 'disk-module-and-package-refresh', 'contract': 'full-module-json'}]


def package(folder, mode):
    module = "grammar T { @ubnf: v2 token A ::= 'a'; }"
    if mode == 'syntax':
        # The artifact keeps the unpaired unit; only the UTF-8 wire renders it as '?'.
        module += '\n😀 \ud800'
    deps = {'team/peer': {'version': '1.0.0', 'source': 'local:must-not-read.json'}} if mode == 'dependencies' else {}
    artifact = {'schemaVersion': 1, 'id': 'team/wrong' if mode == 'identity' else 'team/test',
                'version': '1.0.0', 'entry': 'tokens.ubnf', 'files': {'tokens.ubnf': module}, 'dependencies': deps}
    raw = json.dumps(artifact).encode()
    digest = hashlib.sha256(raw).hexdigest()
    (folder / 'ubnf.json').write_text(json.dumps({'schemaVersion': 1, 'dependencies': {
        'team/test': {'version': '1.0.0', 'source': 'local:must-not-read.json'}}}))
    lock = {'schemaVersion': 1, 'roots': {} if mode == 'stale-lock' else {'team/test': '1.0.0'},
            'packages': {'team/test': {'id': 'team/test', 'version': '1.0.0', 'sha256': digest, 'dependencies': {}}}}
    if mode != 'missing-lock':
        (folder / 'ubnf.lock.json').write_text(json.dumps(lock))
    cache = folder / '.ubnf-cache/packages'
    cache.mkdir(parents=True, exist_ok=True)
    (cache / (digest + '.json')).write_bytes(raw + (b' ' if mode == 'hash' else b''))
