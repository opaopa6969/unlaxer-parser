"""Input boundaries of both authoring servers: UTF-16 positions, character classes, spellings
and document URIs (#902). Expectations are authored from the Java sources and the Unicode 15
categories, never copied from a response.
"""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HEAD = ["Item ::= 'x';", "token TOK ::= 'y';"]
MODULE = "grammar M { @ubnf: v2 token T ::= 'a'; }"
IMPORT = "@import m from 'm.ubnf'"
MAIN = '\n'.join(['grammar Main {', ' ' + IMPORT, ' @ubnf: v2', " @root R ::= m.T;", '}'])


def units(text):
    return len(text.encode('utf-16-le')) // 2


def span(line, start, end):
    return {'start': {'line': line, 'character': start}, 'end': {'line': line, 'character': end}}


def opened(client, uri, text):
    client.send('textDocument/didOpen', {'textDocument': {
        'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': text}})
    return client.diagnostics(uri)


def closed(client, uri):
    client.send('textDocument/didClose', {'textDocument': {'uri': uri}})


def query(client, method, uri, line, character):
    return client.result('textDocument/' + method, {
        'textDocument': {'uri': uri}, 'position': {'line': line, 'character': character}})


def both(clients, name, check):
    """Every check runs on both hosts against the same expectation, then compares their JSON."""
    results = []
    for client in clients:
        client.fixture = name
        results.append(check(client))
    assert results[0] == results[1], (name, results)
    return {'case': name, 'boundaryContract': 'independent-expectation-and-full-json'}


def completed(items, kind, line, character, replaced):
    labels = [item['label'] for item in items]
    ranges = {item['label']: item['textEdit']['range'] for item in items if 'textEdit' in item}
    if kind == 'annotations':
        assert labels[:2] == ['@ubnf', '@feature'] and not ranges, labels
    elif kind == 'parsers':
        assert labels and all(label.startswith('org.unlaxer.parser.') for label in labels), labels
    elif kind == 'qualified':
        assert labels == [], labels
    elif kind == 'policies':
        assert labels == ['javaStyle', 'none'], labels
    elif kind == 'lexical':
        assert labels[:2] == ['CHAR_RANGE', 'NEGATION'] and 'grammar' not in labels, labels
        assert 'TOK' in ranges and 'Item' not in ranges, ranges
        assert 'XID_START' in labels and 'XID_CONTINUE' in labels, labels
    else:
        assert kind == 'rules' and 'grammar' in labels and 'mapped-rule' in labels, labels
        wanted = span(line, character - replaced, character)
        assert {name: ranges.get(name) for name in ('Item', 'TOK')} == {'Item': wanted, 'TOK': wanted}, ranges


def positions(clients, uri, cases):
    evidence = []
    for case in cases:
        for label, newline in (('lf', '\n'), ('crlf', '\r\n')):
            def check(client):
                lines = HEAD + [case['before'] + case.get('after', ''), 'Last ::= ']
                opened(client, uri, newline.join(lines))
                character = units(case['before']) - case.get('inside', False)
                items = query(client, 'completion', uri, len(HEAD), character)
                completed(items, case['items'], len(HEAD), character, case.get('range', 0))
                # The same position must also answer, rather than refuse, a hover.
                hover = query(client, 'hover', uri, len(HEAD), character)
                closed(client, uri)
                return items, hover
            evidence.append(both(clients, f'{case["id"]}-{label}', check))
    return evidence


def letters(clients, uri, table):
    evidence = []
    for c, letter in table.items():
        def check(client):
            opened(client, uri, '\n'.join(HEAD + [c + 'It', c + 'grammar' + c]))
            end = units(c) + 2
            items = query(client, 'completion', uri, 2, end)
            completed(items, 'rules', 2, end, 3 if letter else 2)
            word = hovered(query(client, 'hover', uri, 3, units(c) + 1))
            assert word == (None if letter else 'grammar'), word
            closed(client, uri)
            return items
        evidence.append(both(clients, f'letter-U+{ord(c):04X}', check))
    return evidence


def hovered(hover):
    """The keyword a hover explains, or None for the document status."""
    text = hover['contents']['value']
    return None if text == 'Parse error at offset 0' else text.split(' — ')[0]


def hovers(clients, uri, cases):
    def check(case):
        def run(client):
            opened(client, uri, case['text'])
            hover = query(client, 'hover', uri, 0, case['at'])
            assert hovered(hover) == (case['word'] or None), hover
            closed(client, uri)
            return hover
        return run
    return [both(clients, 'hover-' + case['id'], check(case)) for case in cases]


def recovery(clients, uri, cases):
    def check(case):
        def run(client):
            opened(client, uri, case['source'])
            symbols = client.result('textDocument/documentSymbol', {'textDocument': {'uri': uri}})
            assert [symbol['name'] for symbol in symbols] == case['symbols'], symbols
            closed(client, uri)
            return symbols
        return run
    return [both(clients, 'recovery-' + case['id'], check(case)) for case in cases]


def spellings(clients, uri, cases):
    def check(case):
        def run(client):
            diagnostics = opened(client, uri, case['source'])
            codes = [case['code']] if 'code' in case else case.get('codes', [])
            assert [item['code'] for item in diagnostics] == codes, diagnostics
            if 'at' in case:
                at = case['source'].index(case['at'])
                assert diagnostics[0]['range'] == span(0, at, at + 1), diagnostics
            closed(client, uri)
            return diagnostics
        return run
    return [both(clients, 'spelling-' + case['id'], check(case)) for case in cases]


def module_error(message):
    if message.startswith('import m: '):
        start = MAIN.split('\n')[1].index(IMPORT)
        where = span(1, start, start + len(IMPORT))
    else:
        message = 'import を解決できません。保存場所・alias・token 名を確認してください: ' + message
        where = span(0, 0, 1)
    return [{'range': where, 'severity': 1, 'code': 'E-MODULE', 'source': 'ubnf-module', 'message': message}]


def use(client, uri):
    line = MAIN.split('\n').index(' @root R ::= m.T;')
    return [item['uri'] for item in query(client, 'definition', uri, line, MAIN.split('\n')[line].index('m.T'))]


def uris(clients, folder, cases):
    def check(case):
        uri = case['uri'].replace('{DIR}', str(folder))

        def run(client):
            diagnostics = opened(client, uri, MAIN)
            if 'module' in case:
                assert diagnostics == [], diagnostics
                assert use(client, uri) == ['file://' + case['module'].replace('{DIR}', str(folder))], use(client, uri)
            else:
                message = case['error'].replace('{DIR}', str(folder))
                index = units(case['before'].replace('{DIR}', str(folder))) if 'before' in case else case.get('index')
                if index is not None:
                    message += f' at index {index}: {uri}'
                assert diagnostics == module_error(message), (uri, diagnostics)
                assert use(client, uri) == [], uri
            closed(client, uri)
        return run
    names = ['.', 'あ', os.fsdecode(b'\xe9')]
    if sys.platform == 'darwin':
        # Its volumes hold UTF-8 names only.
        names.pop()
        cases = [case for case in cases if '%e9' not in case['uri']]
    for name in names:
        (folder / name).mkdir(exist_ok=True)
        (folder / name / 'm.ubnf').write_text(MODULE)
    return [both(clients, f'uri-{i}', check(case)) for i, case in enumerate(cases)]


def windows(clients, cases):
    """Windows paths of open documents. No module of the table is on disk."""
    def check(case):
        drive = Path.cwd().drive
        uri, buffer = case['uri'], case.get('buffer', '').replace('{DRIVE}', drive)
        reference = case.get('import', 'm.ubnf').replace('\\', '\\\\')
        text = MAIN.replace("'m.ubnf'", f"'{reference}'")

        def run(client):
            if buffer:
                assert opened(client, buffer, MODULE) == [], buffer
            diagnostics = opened(client, uri, text)
            if 'module' in case:
                assert diagnostics == [], diagnostics
                assert use(client, uri) == [case['module'].replace('{DRIVE}', drive)], use(client, uri)
            else:
                expected = module_error(case['error'])
                if case['error'].startswith('import m: '):
                    expected[0]['range']['end']['character'] += units(reference) - units('m.ubnf')
                assert diagnostics == expected, (uri, reference, diagnostics)
                assert use(client, uri) == [], uri
            for document in filter(None, (uri, buffer)):
                closed(client, document)
        return run
    return [both(clients, f'windows-{i}', check(case)) for i, case in enumerate(cases)]


def windows_disk(clients, folder):
    """Modules that no editor has open are read from disk, except devices and directories."""
    disk = folder / 'disk'
    disk.mkdir()
    (disk / 'm.ubnf').write_text(MODULE)
    uri = (disk / 'main.ubnf').as_uri()
    refused = 'import m: E-MODULE: local import is not a regular file'

    def check(reference, error):
        def run(client):
            diagnostics = opened(client, uri, MAIN.replace('m.ubnf', reference))
            if error:
                expected = module_error(error)
                expected[0]['range']['end']['character'] += units(reference) - units('m.ubnf')
                assert diagnostics == expected, (reference, diagnostics)
            else:
                assert diagnostics == [], diagnostics
                assert use(client, uri) == [(disk / reference).as_uri()], use(client, uri)
            closed(client, uri)
        return run
    cases = [('m.ubnf', None), ('M.ubnf', None), ('.', refused), ('nul.ubnf', refused)]
    return [both(clients, f'windows-disk-{name}', check(name, error)) for name, error in cases]


def entries(clients, folder, cases):
    """An open document wins over the disk under every spelling of its directory entry (#1116)."""
    folder.mkdir()
    uri = (folder / 'main.ubnf').as_uri()

    def check(case):
        disk, imported = folder / case['disk'], folder / case['import']
        disk.parent.mkdir(exist_ok=True)
        disk.write_text(MODULE)
        for link, create in (('symlink', os.symlink), ('hardlink', os.link)):
            if link in case:
                create(disk, folder / case[link])
        # The volume decides which spellings are one entry. A link is always its own.
        alias = imported.exists() and (folder / case['open']).exists() and not {'symlink', 'hardlink'} & set(case)
        text = MAIN.replace("'m.ubnf'", f"'{case['import']}'").replace('m.T', 'm.OPEN')

        def run(client):
            opened(client, (folder / case['open']).as_uri(), MODULE.replace('token T', 'token OPEN'))
            messages = [item['message'] for item in opened(client, uri, text)]
            stale = 'import を解決できません。保存場所・alias・token 名を確認してください: E-MODULE: undefined imported token: m.OPEN'
            assert messages == ([] if alias or case['open'] == case['import'] else
                                [stale] if imported.exists() else [f'import m: {imported}']), messages
            closed(client, uri)
            closed(client, (folder / case['open']).as_uri())
            return messages
        return run, alias
    evidence = []
    for case in cases:
        run, alias = check(case)
        evidence.append({**both(clients, 'entry-' + case['id'], run), 'sameEntry': alias})
    return evidence


def other_documents(clients, folder, others):
    """A document that names no local file never becomes, hides or breaks an import."""
    uri = (folder / 'main.ubnf').as_uri()

    def check(other):
        def run(client):
            assert opened(client, uri, MAIN) == []
            opened(client, other, MODULE.replace('token T', 'token OTHER'))
            assert client.diagnostics(uri) == []  # The importer is indexed again.
            assert use(client, uri) == [(folder / 'm.ubnf').as_uri()]
            assert client.result('ubnf/packageSource', {'uri': other}) is None
            closed(client, other)
            assert client.diagnostics(uri) == []
            closed(client, uri)
        return run
    return [both(clients, f'other-document-{i}', check(other)) for i, other in enumerate(others)]


def depths(clients, uri, fixture, checks, directory):
    """N levels of a parameterized call finish within the bound on both hosts (#1137)."""
    bound = fixture['seconds']
    evidence = []
    for case in fixture['cases']:
        for levels in case['levels']:
            source = case['head'] + case['call'] * levels + case['tail'].replace('{closing}', ')' * levels)

            def run(client):
                started = time.monotonic()
                if case.get('dropped'):
                    # Java raises at its parser-frame limit before it stores or publishes the buffer.
                    client.send('textDocument/didOpen', {'textDocument': {
                        'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': source}})
                    assert query(client, 'hover', uri, 0, 0) is None
                    assert not client.pending, client.pending
                    result = None
                else:
                    diagnostics = opened(client, uri, source)
                    assert [item['code'] for item in diagnostics] == case['codes'], diagnostics
                    if 'at' in case:
                        at = source.index(case['at'])
                        assert diagnostics[0]['range'] == span(0, at, at + 1), diagnostics
                    result = diagnostics
                elapsed = time.monotonic() - started
                assert elapsed < bound, (client.fixture, elapsed)
                closed(client, uri)
                return result
            evidence.append(both(clients, f'depth-{case["id"]}-{levels}', run))
            if 'check' not in case:
                continue
            grammar = directory / f'depth-{case["id"]}-{levels}.ubnf'
            grammar.write_text(source)
            outputs = []
            for command in checks:
                started = time.monotonic()
                done = subprocess.run(command + ['check', '--target', 'rust', '--grammar', str(grammar), '--format', 'json'],
                                      capture_output=True, text=True, timeout=bound, stdin=subprocess.DEVNULL)
                elapsed = time.monotonic() - started
                assert elapsed < bound, (command[-1], case['id'], levels, elapsed)
                report = json.loads(done.stdout)
                assert done.returncode == 3, (command[-1], done.returncode, done.stdout, done.stderr)
                assert [item['code'] for item in report['diagnostics']] == [case['check']], report
                outputs.append((done.returncode, report, done.stderr))
            assert outputs[0] == outputs[1], outputs
            grammar.unlink()
            evidence.append({'case': f'depth-check-{case["id"]}-{levels}', 'boundaryContract': 'bounded-time-and-equal-check'})
    return evidence


def run_boundaries(clients, directory, checks):
    fixture = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/input-boundaries.json').read_text())
    uri = (directory / 'document.ubnf').as_uri()
    evidence = positions(clients, uri, fixture['cursors'])
    evidence += letters(clients, uri, fixture['letters'])
    evidence += hovers(clients, uri, fixture['hovers'])
    evidence += recovery(clients, uri, fixture['recovery'])
    evidence += spellings(clients, uri, fixture['spellings'])
    folder = directory / 'documents'
    folder.mkdir()
    if sys.platform == 'win32':
        evidence += windows(clients, fixture['windows']['cases'])
        evidence += windows_disk(clients, folder)
    else:
        evidence += uris(clients, folder, fixture['uris'])
        evidence += other_documents(clients, folder, fixture['others'])
        # A separate volume can be named, for example one that ignores case.
        with tempfile.TemporaryDirectory(dir=os.environ.get('UBNF_ENTRY_VOLUME', directory)) as volume:
            evidence += entries(clients, Path(volume).resolve() / 'entries', fixture['entries'])
    evidence += depths(clients, (directory / 'depth.ubnf').as_uri(), fixture['depths'], checks, directory)
    # The modules and their folders: the servers have not written anything.
    files = {'win32': 3, 'darwin': 4}.get(sys.platform, 6)
    assert len(list(directory.rglob('*'))) == files, sorted(directory.rglob('*'))
    return evidence
