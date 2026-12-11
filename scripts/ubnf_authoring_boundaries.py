"""Input boundaries of both authoring servers: UTF-16 positions, character classes, spellings
and document URIs (#902). Expectations are authored from the Java sources and the Unicode 15
categories, never copied from a response.
"""
import json
import os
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
    for name in ('.', 'あ', os.fsdecode(b'\xe9')):
        (folder / name).mkdir(exist_ok=True)
        (folder / name / 'm.ubnf').write_text(MODULE)
    return [both(clients, f'uri-{i}', check(case)) for i, case in enumerate(cases)]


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


def run_boundaries(clients, directory):
    fixture = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/input-boundaries.json').read_text())
    uri = (directory / 'document.ubnf').as_uri()
    evidence = positions(clients, uri, fixture['cursors'])
    evidence += letters(clients, uri, fixture['letters'])
    evidence += hovers(clients, uri, fixture['hovers'])
    evidence += recovery(clients, uri, fixture['recovery'])
    evidence += spellings(clients, uri, fixture['spellings'])
    folder = directory / 'documents'
    folder.mkdir()
    evidence += uris(clients, folder, fixture['uris'])
    evidence += other_documents(clients, folder, fixture['others'])
    # Three modules in three folders: the servers have not written anything.
    assert len(list(directory.rglob('*'))) == 6, sorted(directory.rglob('*'))
    return evidence
