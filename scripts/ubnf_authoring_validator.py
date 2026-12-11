"""UBNF validator diagnostics of both authoring servers against independent expectations (#893).

Expected diagnostics are authored from the Java validator's source, never copied from a
response. The runner derives only positions, from the spelling of each source variant.
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXED = "grammar Fixed { @root Start ::= 'x'; }"


def position(text, offset):
    before = text[:offset]
    return {'line': before.count('\n'),
            'character': len(before.rsplit('\n', 1)[-1].encode('utf-16-le')) // 2}


def found(text, needle, name):
    start = text.index(needle) + needle.index(name)
    return {'start': position(text, start), 'end': position(text, start + len(name))}


def expected(case, text, hints):
    result = []
    for item in case['expected']:
        if 'rule' in item:
            span = found(text, item['rule'] + ' ::=', item['rule'])
        elif 'text' in item:
            span = found(text, item['text'], item['text'])
        else:
            span = {'start': {'line': 0, 'character': 0}, 'end': {'line': 0, 'character': 1}}
        code = item['code']
        hint = item.get('hint', hints.get(code))
        result.append({'range': span, 'severity': 2 if code.startswith('W-') else 1, 'code': code,
                       'source': 'ubnf-validator', 'message': item['message'] + ' — ' + hint})
    return result


def expand(source):
    for line in source:
        if isinstance(line, str):
            yield line
        else:  # A long chain, up to a resource limit.
            for i in range(line['from'], line['to'] + 1):
                yield line['line'].replace('{i}', str(i)).replace('{next}', str(i + 1))


def variants(source):
    lines = list(expand(source))
    yield 'lf', '\n'.join(lines)
    yield 'crlf', '\r\n'.join(lines)
    yield 'non-bmp', '// 😀 é\r' + '\n'.join(lines) + '\n// 😀'


def run_validator(clients, directory, start_native):
    fixture = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/validator.json').read_text())
    evidence, failures = [], []
    for case in fixture['cases']:
        folder = directory / case['id']
        folder.mkdir()
        for name, lines in case.get('files', {}).items():
            (folder / name).write_text('\n'.join(lines))
        for host, client in zip(('java', 'rust'), clients):
            client.fixture = case['id']

            def check(uri, step, text, wanted):
                actual = client.diagnostics(uri)
                if actual != wanted:
                    failures.append({'case': case['id'], 'host': host, 'step': step,
                                     'expected': wanted, 'actual': actual})

            for label, text in variants(case['source']):
                uri = (folder / f'main 😀 {label}.ubnf').as_uri()
                wanted = expected(case, text, fixture['hints'])
                client.send('textDocument/didOpen', {'textDocument': {
                    'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': text}})
                check(uri, label, text, wanted)
                steps = [('fixed', FIXED, []), ('again', text, wanted)]
                for version, (step, changed, result) in enumerate(steps, 2):
                    client.send('textDocument/didChange', {
                        'textDocument': {'uri': uri, 'version': version},
                        'contentChanges': [{'text': changed}]})
                    check(uri, f'{label}-{step}', changed, result)
                client.send('textDocument/didSave', {'textDocument': {'uri': uri}})
                client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
                # A closed document publishes nothing and answers nothing.
                assert client.result('textDocument/documentSymbol', {'textDocument': {'uri': uri}}) == []
        evidence.append({'case': case['id'], 'codes': [item['code'] for item in case['expected']],
                         'diagnosticContract': 'exact-full-json-lf-crlf-non-bmp'})
    assert not failures, json.dumps(failures, ensure_ascii=False, indent=2)
    evidence += import_refresh(clients, directory) + unpaired_surrogate(clients, directory)
    return evidence + provider(*clients, start_native, directory)


def open_once(client, uri, text):
    client.send('textDocument/didOpen', {'textDocument': {
        'uri': uri, 'languageId': 'ubnf', 'version': 1, 'text': text}})
    return client.diagnostics(uri)


def import_refresh(clients, directory):
    """An importer's own validation follows the open buffer of the imported module."""
    folder = directory / 'import-refresh'
    folder.mkdir()
    module = folder / 'lib.ubnf'
    good = "grammar Lib { @ubnf: v2 token WORD ::= 'w'; }"
    module.write_text(good)
    source = ("grammar Main { @import lib from 'lib.ubnf' @ubnf: v2\n"
              "@enum Mode ::= 'x' 'y';\n@root Root ::= lib.WORD Mode; }")
    uri = (folder / 'main.ubnf').as_uri()
    start = {'start': {'line': 0, 'character': 0}, 'end': {'line': 0, 'character': 1}}
    enum = [{'range': start, 'severity': 1, 'code': 'E-ENUM', 'source': 'ubnf-validator',
             'message': 'E-ENUM: Mode: requires one literal per alternative — '
                        'Use distinct nonempty literal alternatives and valid enum names.'}]
    for client in clients:
        client.fixture = 'import-refresh'
        assert open_once(client, uri, source) == enum
        assert open_once(client, module.as_uri(), "grammar Lib { @ubnf: v2 token OTHER ::= 'w'; }") == []
        # The module error stops validation of the importer, as the link did not succeed.
        assert [item['code'] for item in client.diagnostics(uri)] == ['E-MODULE']
        client.send('textDocument/didChange', {
            'textDocument': {'uri': module.as_uri(), 'version': 2}, 'contentChanges': [{'text': good}]})
        assert client.diagnostics(module.as_uri()) == []
        assert client.diagnostics(uri) == enum
        for closed in (module.as_uri(), uri):
            client.send('textDocument/didClose', {'textDocument': {'uri': closed}})
        assert client.diagnostics(uri) == enum  # Closing the buffer returns to the disk file.
    return [{'case': 'import-refresh', 'diagnosticContract': 'importer-follows-module-buffer'}]


def unpaired_surrogate(clients, directory):
    """Both servers refuse text that is not Unicode, and keep the document they had."""
    uri = (directory / 'unpaired.ubnf').as_uri()
    frame = json.dumps({'jsonrpc': '2.0', 'method': 'textDocument/didChange', 'params': {
        'textDocument': {'uri': uri, 'version': 2},
        'contentChanges': [{'text': FIXED.replace('Fixed', 'Broken').replace('x', '\ud800')}]}})
    for client in clients:
        client.fixture = 'unpaired-surrogate'
        assert open_once(client, uri, FIXED) == []
        client.send_raw(frame)
        symbols = client.result('textDocument/documentSymbol', {'textDocument': {'uri': uri}})
        assert [symbol['name'] for symbol in symbols] == ['Fixed'], symbols
        # The native transport also reports the frame; neither publishes diagnostics.
        assert all(message.get('error', {}).get('code') == -32700 for message in client.pending), client.pending
        client.pending.clear()
        client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
    return [{'case': 'unpaired-surrogate', 'diagnosticContract': 'keeps-previous-document'}]


def provider(java, rust, start_native, directory):
    """Classes outside the reference distribution: absent, listed, or in an unusable index."""
    package = 'org.unlaxer.dsl.lsp.ubnf.provider'
    names = [f'{package}.ProviderParser', f'{package}.ProviderParser.Sealed', f'{package}.Missing', 'java.lang.String']
    text = '\n'.join(['grammar G {', *(f'token T{i} = {name}' for i, name in enumerate(names)), '@root Root ::= T0;', '}'])
    uri = (directory / 'provider.ubnf').as_uri()
    index = directory / 'provider-classes.txt'
    evidence = []

    def finals(client):
        result = [item['message'].split(' — ')[0].rsplit(' ', 1)[1]
                  for item in open_once(client, uri, text) if item['code'] == 'E-JAVA-TOKEN-FINAL']
        client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
        return result

    full = [names[1], 'java.lang.String']
    for mode, content, wanted in [
            ('absent', None, full[1:]),
            ('listed', f'# provider\nclass {names[0]}\nfinal {names[1]}\n', full),
            ('malformed', f'final {names[1]}\nopen {names[0]}\n', full[1:])]:
        index.unlink(missing_ok=True)
        if content is not None:
            index.write_text(content)
        native = start_native({'UNLAXER_JAVA_CLASS_INDEX': str(index)})
        try:
            native.fixture = 'provider-' + mode
            native.result('initialize', {'capabilities': {}})
            native.send('initialized')
            assert finals(native) == wanted, mode
        finally:
            native.close()
        evidence.append({'case': 'provider-' + mode, 'diagnosticContract': 'native-class-index'})
    # The reference resolves the provider from its class path; the default native index cannot.
    assert finals(java) == full and finals(rust) == full[1:]
    return evidence
