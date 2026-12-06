"""Independent #901 stdio expectations for Java and native editing commands."""
from ubnf_authoring_navigation import open_document, point, span

EMPTY_SIGNATURE = {'signatures': [], 'activeSignature': 0, 'activeParameter': 0}
TYPE_LABEL = '@mapping(TypeName, params=[field1, field2, ...])'
TYPE_DOC = 'Generates a Java record for this rule. `params` must match captures (`@name`) in positional order.'
MAPPING = {'label': TYPE_LABEL, 'documentation': {'kind': 'markdown', 'value': TYPE_DOC},
           'parameters': [{'label': s} for s in ('TypeName', 'params=[field1', 'field2', '...]')]}


def assert_result(client, method, params, expected):
    actual = client.request('textDocument/' + method, params)
    oracle = {'jsonrpc': '2.0', 'id': client.serial, 'result': expected}
    assert actual == oracle, (client.backend, client.fixture, method, oracle, actual)


def assert_internal_error(client, method, params, exception):
    actual = client.request(method, params)
    error = {'code': -32603, 'message': 'Internal error.'}
    if client.backend == 'java':
        error['data'] = data = actual['error']['data']
        # lsp4j 0.23 は request method が同期に投げた例外も CompletableFuture の後段で受けるため、
        # stack trace の先頭は `java.util.concurrent.CompletionException: <元の例外>` になる。
        wrapper = 'java.util.concurrent.CompletionException: '
        head = data[len(wrapper):] if data.startswith(wrapper) else data
        assert head.startswith(f'{exception}\n') or head.startswith(f'{exception}:'), (method, data[:300])
    assert actual == {'jsonrpc': '2.0', 'id': client.serial, 'error': error}


def token_data(source, tokens):
    """Encode hand-selected lexemes and types at their source positions."""
    data = []
    end = previous_line = previous_character = 0
    for word, kind in tokens:
        start = source.index(word, end)
        end = start + len(word)
        before = source[:start]
        line = before.count('\n')
        character = len(before.rsplit('\n', 1)[-1].encode('utf-16-le')) // 2
        data.extend([line - previous_line, character - previous_character if line == previous_line else character,
                     len(word.encode('utf-16-le')) // 2, kind, 0])
        previous_line, previous_character = line, character
    return {'data': data}


def action(uri, diagnostic, candidate):
    return {
        'title': f"Replace with '{candidate}'", 'kind': 'quickfix', 'diagnostics': [diagnostic],
        'edit': {'changes': {uri: [{'range': diagnostic['range'], 'newText': candidate}]}},
    }


def run_editing(clients, directory):
    names = ('capabilities', 'crlf-non-bmp-tokens', 'incomplete-tokens', 'multiple-grammars',
             'signature-parameters', 'signature-boundaries', 'quick-fix-candidates', 'quick-fix-wire-dto',
             'changed-and-closed-documents', 'unsupported-extensions')
    main = (directory / 'editing space 😀.ubnf').as_uri()
    other = (directory / 'second.ubnf').as_uri()
    base = {'textDocument': {'uri': main}}
    peer = {'textDocument': {'uri': other}}
    source = "grammar G {\r\n @mapping(Type, params=[left, right])\r\n @root Rule ::= '😀' alias.TOKEN ANY; // note 😀\r\n}"
    tokens = [('grammar', 0), ('G', 2), ('{', 6), ('@mapping', 3), ('(', 6), ('Type', 1), (',', 6),
              ('params', 0), ('=', 6), ('[', 6), (',', 6), (']', 6), (')', 6), ('@root', 3), ('Rule', 1), ('::=', 6),
              ("'😀'", 4), ('alias.TOKEN', 9), ('ANY', 8), (';', 6), ('// note 😀', 7), ('}', 6)]
    partial = "😀 123 B C. @ // comment\rQ\n'a\\'b' 'oops @root(\n/* Mixed */"
    partial_tokens = [('123', 5), ('B', 2), ('C.', 9), ('// comment', 7),
                      ("'a\\'b'", 4), ('@root', 3), ('(', 6), ('*', 6), ('Mixed', 1), ('*', 6)]
    warning = {
        'code': 'W-TOKEN-UNRESOLVED', 'message': "Use 'one.Parser', 'literal', 'two.Kind' or 'one.Parser'.",
        'range': span([2, 20, 2, 25]), 'severity': 2, 'source': 'ubnf-validator',
        'relatedInformation': [{'location': {'uri': other, 'range': span([0, 0, 0, 2])}, 'message': '😀'}],
        'codeDescription': {'href': 'https://example.invalid/diagnostics'}, 'tags': [1, 2],
        'data': {'marker': [True, None, '😀']},
    }
    for client in clients:
        client.fixture = names[0]
        cap = client.result('unlaxer/configure')['capabilities']
        assert cap['codeActionProvider'] is True and cap['signatureHelpProvider'] == {'triggerCharacters': ['(', ',']}
        assert cap['semanticTokensProvider']['full'] is True and set(cap['semanticTokensProvider']) == {'full', 'legend'}
        client.fixture = names[1]
        open_document(client, main, source)
        assert_result(client, 'semanticTokens/full', base, token_data(source, tokens))

        client.fixture = names[2]
        open_document(client, other, partial)
        assert_result(client, 'semanticTokens/full', peer, token_data(partial, partial_tokens))
        assert_result(client, 'semanticTokens/full', base, token_data(source, tokens))

        client.fixture = names[3]
        multi = "grammar A {}\ngrammar B { token NUM ::= 'x'{2,3}; }"
        multi_tokens = [('grammar', 0), ('A', 2), ('{', 6), ('}', 6), ('grammar', 0), ('B', 2), ('{', 6),
                        ('token', 0), ('NUM', 2), ('::=', 6), ("'x'", 4), ('{', 6), ('2', 5), (',', 6),
                        ('3', 5), ('}', 6), (';', 6), ('}', 6)]
        client.send('textDocument/didChange', {**peer, 'contentChanges': [{'text': multi}]})
        client.diagnostics(other)
        assert_result(client, 'semanticTokens/full', peer, token_data(multi, multi_tokens))

        client.fixture = names[4]
        for character, index in ((10, 0), (15, 1), (30, 2)):
            assert_result(client, 'signatureHelp', {**base, 'position': point([1, character])},
                          {'signatures': [MAPPING], 'activeSignature': 0, 'activeParameter': index})

        client.fixture = names[5]
        for position in ([0, 0], [1, 100], [3, 11], [12, 10], [-1, 7]):
            assert_result(client, 'signatureHelp', {**base, 'position': point(position)}, EMPTY_SIGNATURE)
        odd = "😀, // @mapping(\n'@precedence (\n@unknown(@mapping(\n@root("
        client.send('textDocument/didChange', {**peer, 'contentChanges': [{'text': odd}]})
        client.diagnostics(other)
        for position, expected in [
            ([0, 1], EMPTY_SIGNATURE),
            ([0, 99], {'signatures': [MAPPING], 'activeSignature': 0, 'activeParameter': 1}),
            ([1, 99], {'signatures': [{'label': '@precedence(level=N)', 'parameters': [{'label': 'level=N'}],
                                      'documentation': {'kind': 'markdown', 'value': 'Operator precedence level for this rule.'}}],
                       'activeSignature': 0, 'activeParameter': 0}),
            ([2, 99], EMPTY_SIGNATURE),
            ([3, 99], {'signatures': [{'label': '@root', 'documentation': {
                'kind': 'markdown', 'value': 'Marks the grammar entry point. Exactly one rule must be annotated.'}}],
                       'activeSignature': 0, 'activeParameter': 0}),
        ]:
            assert_result(client, 'signatureHelp', {**peer, 'position': point(position)}, expected)

        client.fixture = names[6]
        second = {**warning, 'message': "Use 'third.Parser' or 'not.a.FQN-with-dash'."}
        supplied = [warning, {**warning, 'code': 7}, {**warning, 'code': 'OTHER'}, second]
        expected = [action(main, warning, candidate) for candidate in ('one.Parser', 'two.Kind', 'one.Parser')]
        expected.append(action(main, second, 'third.Parser'))
        params = {**base, 'range': span([0, 0, 0, 0]), 'context': {'diagnostics': supplied, 'only': ['refactor']}}
        assert_result(client, 'codeAction', params, expected)

        client.fixture = names[7]
        wire = {'code': warning['code'], 'message': "Use 'org.Parser'.", 'source': False,
                'range': {'start': {'character': '4'}, 'end': {'character': 7}}, 'unknown': True,
                'data': {'number': 9007199254740993, 'items': [None, {'absent': None, 'text': '😀'}]}}
        echoed = {'code': wire['code'], 'message': wire['message'], 'source': 'false', 'range': span([0, 4, 0, 7]),
                  'data': {'number': 9007199254740993, 'items': [None, {'text': '😀'}]}}
        assert_result(client, 'codeAction', {**base, 'range': echoed['range'], 'context': {'diagnostics': wire}},
                      [action(main, echoed, 'org.Parser')])
        assert_internal_error(client, 'textDocument/codeAction',
                              {**base, 'range': echoed['range'], 'context': {'diagnostics': {**wire, 'range': None}}},
                              'java.lang.NullPointerException')

        client.fixture = names[8]
        client.send('textDocument/didChange', {**base, 'contentChanges': [{'text': ''}]})
        client.diagnostics(main)
        assert_result(client, 'semanticTokens/full', base, {'data': []})
        client.send('textDocument/didClose', base)
        assert_result(client, 'semanticTokens/full', base, {'data': []})
        assert_result(client, 'signatureHelp', {**base, 'position': point([1, 16])}, EMPTY_SIGNATURE)
        assert_result(client, 'codeAction', params, expected)

        client.fixture = names[9]
        for method in ('textDocument/semanticTokens/range', 'textDocument/semanticTokens/full/delta', 'codeAction/resolve'):
            assert_internal_error(client, method, {}, 'java.lang.UnsupportedOperationException')
    return [{'case': name, 'contract': 'editing-full-json-independent-oracle'} for name in names]
