"""#994/#1001/#1005: 手書きの wire 入力と独立全 JSON oracle。実測結果を期待値にしない。"""
import json
import queue
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run_jsonrpc(clients, directory, omit_params):
    fixture = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/jsonrpc.json').read_text())
    configuration = json.loads((ROOT / 'spec-corpus/ubnf-authoring-lsp/configuration.json').read_text())
    assert (len(fixture['invalidParams']), len(fixture['versions']), len(fixture['methods'])) == (12, 47, 47)
    started = time.monotonic()
    evidence = []
    hosts = list(zip(('java', 'rust'), clients))

    def check(client, actual, expected, serial):
        # Only JVM/Gson implementation details are excluded. All other fields,
        # code/message, result, id and key presence remain exact comparisons.
        if client.backend == 'java' and 'error' in expected and expected['error']['code'] in (-32603, -32700):
            assert 'error' in actual, (client.backend, client.fixture, expected, actual)
            actual = {**actual, 'error': dict(actual['error'])}
            detail = actual['error'].pop('data')
            assert isinstance(detail, str if expected['error']['code'] == -32603 else dict), (client.fixture, detail)
        oracle = {'jsonrpc': '2.0', 'id': serial, **expected}
        assert actual == oracle, (client.backend, client.fixture, oracle, actual)

    def response(client, method, params, expected):
        actual = client.request(method, params)
        check(client, actual, expected, client.serial)

    reader = fixture['reader']
    dto = fixture['dto']
    integers = fixture['integerReader']
    # These wire fragments and oracles are independent of the generated DTO table.
    reader['dtoInvalid'] += ['{"capabilities":' + caps + '}' for caps in dto['capabilitiesInvalid']]
    reader['dtoAccepted'] += ['{"capabilities":' + caps + '}' for caps in dto['capabilitiesAccepted']]
    assert reader['javaRevision'] == '384fcf3eb1c0ce3e207ac580cec5fcac4b478b34'

    def quiet(client):
        # The preceding barrier proves the reader has processed the bad frame.
        # A bounded interval then rejects late responses as well as queued ones.
        assert not client.pending, (client.fixture, client.pending)
        try:
            item = client.messages.get(timeout=reader['silenceSeconds'])
        except queue.Empty:
            assert client.process.poll() is None, client.failure('unexpected process exit')
            return
        raise AssertionError((client.backend, client.fixture, 'unexpected frame', item))

    def raw(client, frame, expected, response_id=None):
        client.serial += 1
        serial = client.serial
        client.send_raw(frame.replace('$ID', str(serial)))
        if expected is not None:
            response_id = serial if response_id is None else response_id
            check(client, client.receive(lambda m: m.get('id') == response_id), expected, response_id)

    def order_frame(order, method, case, profile):
        options = {'initializationOptions': {}}
        if profile != 'default':
            options['initializationOptions']['languageProfile'] = {'entry': 'UBNFFile', 'tsv': configuration['profiles'][profile]}
        params = case['raw'].replace('$OPTIONS', json.dumps(options)[1:-1])
        return order.replace('$METHOD', method).replace('$PARAMS', params)

    def raw_dto(client, method, params, expected):
        raw(client, '{"jsonrpc":"2.0","id":$ID,"method":' + json.dumps(method) + ',"params":' + params + '}', expected)

    enums = fixture['enumReader']
    assert enums['javaRevision'] == reader['javaRevision']
    assert enums['silenceSeconds'] == reader['silenceSeconds'] == 1

    def enum_cases():
        # Authored wire fragments/oracles are independent of the generated table
        # and of measured server output. Test each reachable field separately.
        for field in enums['fields']:
            for token in enums['tokens']:
                value = token['raw'].replace('"$KNOWN"', field['known'])
                for index in range(len(reader['orders'])):
                    outcome = token['deferredInteger'] if field['reader'] == 'integer' and index in (1, 4, 5) else token[field['reader']]
                    # Stream parse errors occurring before id also lose the id.
                    if index == 3 and outcome == 'parse':
                        outcome = 'silent'
                    yield field['id'] + '/' + value + '/' + str(index), field['raw'].replace('$VALUE', value), outcome, index
        # Gson reader limits differ between the stream path (method first) and
        # deferred JsonTreeReader conversion; check both paths on list/scalar.
        for case in enums['deferredLimits']:
            value, name = case['raw'], case['raw'] + case.get('exponent', '')
            if 'padTo' in case:
                exponent = case.get('exponent', '')
                value += '0' * (case['padTo'] - len(value) - len(exponent)) + exponent
                assert len(value) == case['padTo']
                name += '/len' + str(case['padTo'])
            for field in enums['fields']:
                if field['id'] not in enums['limitFields']:
                    continue
                for index in range(len(reader['orders'])):
                    outcome = case['deferred' if index in (1, 4, 5) else 'stream']
                    yield 'limits/' + field['id'] + '/' + name + '/' + str(index), field['raw'].replace('$VALUE', value), outcome, index

    def enum_response(client, method, caps, outcome, profile, order=0):
        options = {} if profile == 'default' else {'languageProfile': {'entry': 'UBNFFile', 'tsv': configuration['profiles'][profile]}}
        params = '{"capabilities":' + caps + ',"initializationOptions":' + json.dumps(options) + '}'
        expected = ({'result': configuration['expected'][profile][client.backend]} if outcome == 'accepted'
                    else None if outcome == 'silent' and client.backend == 'java' else reader['oracles']['parse'])
        frame = reader['orders'][order].replace('$METHOD', method).replace('$PARAMS', params)
        raw(client, frame, expected)

    def integer_request(client, method, params, order, expected):
        raw(client, reader['orders'][order].replace('$METHOD', method).replace('$PARAMS', params), expected)

    def integer_lifecycle(client, method, case):
        outcome = case['java'] if client.backend == 'java' else 'parse'
        frame = order_frame(reader['orders'][case['order']], method, {'raw': case['params']}, 'default')
        raw(client, frame, None if outcome == 'silent' else reader['oracles'][outcome])

    integer_started = time.monotonic()
    for index, case in enumerate(integers['lifecycleFailures']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/1052/initialize/{index}'
            integer_lifecycle(client, 'initialize', case)
            response(client, 'textDocument/hover', {}, reader['oracles']['early'])
        evidence.append({'case': f'1052-initialize-{index}'})

    integer_initialize_elapsed = time.monotonic() - integer_started

    # Isolated lifecycle sessions allow every raw key order and positional arity
    # to prove initialize retry (including Java reader failures and native success).
    for case in reader['orderParams']:
        for index, order in enumerate(reader['orders']):
            for _, original in hosts:
                outcome = case[original.backend][index]
                # Failed attempts share the still-uninitialized real server.
                # Only accepted initialization needs a fresh session. This keeps
                # JVM startup and all silent-input deadlines below one minute.
                # Keep the suite-wide response timeout. Lowering it here would
                # also lower it for every later shared-session request and
                # make loaded self-hosted runners fail on slow JVM start/GC.
                client = type(original)(original.command, native=original.backend == 'rust') if outcome == 'success' else original
                client.fixture = f"jsonrpc/reader/initialize/{case['id']}/{index}"
                try:
                    outcome = case[client.backend][index]
                    expected = configuration['expected']['default'][client.backend]
                    raw(client, order_frame(order, 'initialize', case, 'default'),
                        {'result': expected} if outcome == 'success' else None if outcome == 'silent' else reader['oracles'][outcome])
                    if outcome != 'success':
                        response(client, 'textDocument/hover', {}, reader['oracles']['early'])
                    else:
                        response(client, 'initialize', {'capabilities': {}}, reader['oracles']['already'])
                    if outcome == 'success':
                        response(client, '$/reader-barrier', {}, {'result': None})
                        assert not client.pending and client.messages.empty(), client.fixture
                        response(client, 'shutdown', {}, {'result': None})
                        client.send('exit')
                        assert client.process.wait(timeout=client.timeout) == 0
                finally:
                    if client is not original:
                        client.close()
            evidence.append({'case': f"reader-initialize-{case['id']}-{index}"})

    for _, client in hosts:
        quiet(client)

    enum_started = time.monotonic()
    for name, caps, outcome, order in enum_cases():
        if outcome == 'accepted':
            continue
        for _, client in hosts:
            client.fixture = 'jsonrpc/1031/initialize/' + name
            enum_response(client, 'initialize', caps, outcome, 'restricted', order)
            response(client, 'unlaxer/configure', {}, reader['oracles']['early'])
            response(client, 'textDocument/hover', {}, reader['oracles']['early'])
        evidence.append({'case': '1031-initialize-' + name})
    # Reader barriers above and a shared finite deadline catch every silent id,
    # including responses that arrive after processing subsequent bad frames.
    for _, client in hosts:
        quiet(client)
    for case in enums['initializeAccepted']:
        for order in case['orders']:
            for _, original in hosts:
                client = type(original)(original.command, native=original.backend == 'rust')
                client.fixture = 'jsonrpc/1031/accepted-initialize/' + case['raw'] + '/' + str(order)
                try:
                    enum_response(client, 'initialize', enums['initializeAll'].replace('$VALUE', case['raw']), 'accepted', 'restricted', order)
                    response(client, 'initialize', {'capabilities': {}}, reader['oracles']['already'])
                    response(client, '$/reader-barrier', {}, {'result': None})
                    response(client, 'shutdown', {}, {'result': None})
                    client.send('exit')
                    assert client.process.wait(timeout=client.timeout) == 0
                finally:
                    client.close()
            evidence.append({'case': '1031-accepted-initialize-' + case['raw'] + '/' + str(order)})
    enum_elapsed = time.monotonic() - enum_started

    def hover(client, uri, document):
        response(client, 'textDocument/hover', {'textDocument': {'uri': uri}, 'position': {'line': 0, 'character': len(document['source'])}}, {'result': document['hover']})
        assert not client.pending and client.messages.empty(), (client.fixture, 'unexpected notification')

    def diagnostic(client, uri, expected):
        actual = client.diagnostics_params(uri)
        oracle = {'uri': uri, 'version': 0, 'diagnostics': expected}
        assert actual == oracle, (client.backend, client.fixture, oracle, actual)

    def configure(client, profile, method='unlaxer/configure'):
        params = {'capabilities': {}}
        if profile != 'default':
            params['initializationOptions'] = {'languageProfile': {'entry': 'UBNFFile', 'tsv': configuration['profiles'][profile]}}
        response(client, method, [params] if method == 'initialize' else params, {'result': configuration['expected'][profile][client.backend]})

    early = {'error': {'code': -32002, 'message': 'Server not initialized'}}
    for case in fixture['invalidParams']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/initialize/' + case['id']
            params = omit_params if case.get('omitParams') else case['params']
            response(client, 'initialize', params, case['expected'])
            # Failed initialization must not admit any newly sent request.
            response(client, 'unlaxer/configure', {}, early)
            response(client, 'textDocument/hover', {}, early)
            client.send('textDocument/didOpen', {'textDocument': {'uri': (directory / ('early-' + case['id'] + '.ubnf')).as_uri(), 'version': 1, 'text': fixture['freshDocument']['source']}})
        evidence.append({'case': 'initialize-' + case['id']})
    for index, params in enumerate(reader['dtoInvalid']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/reader/initialize/dto-{index}'
            raw_dto(client, 'initialize', params, reader['oracles']['parse'])
            response(client, 'textDocument/hover', {}, reader['oracles']['early'])
        evidence.append({'case': f'reader-initialize-dto-{index}'})
    for _, client in hosts:
        client.fixture = 'jsonrpc/retry-initialize'
        frame = order_frame(reader['orders'][1], 'initialize', {'raw': integers['retryParams']}, 'restricted')
        raw(client, frame, {'result': configuration['expected']['restricted'][client.backend]})
        client.send('initialized')
        for case in fixture['invalidParams']:
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': (directory / ('early-' + case['id'] + '.ubnf')).as_uri()}}, {'result': []})
        assert not client.pending and client.messages.empty()
    evidence.append({'case': 'retry-initialize'})

    kept = configuration['document']
    for _, client in hosts:
        client.send('textDocument/didOpen', {'textDocument': {'uri': (directory / 'kept.ubnf').as_uri(), 'version': 17, 'text': kept['source']}})
        diagnostic(client, (directory / 'kept.ubnf').as_uri(), [])
    for case in fixture['invalidParams']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/configure/' + case['id']
            params = omit_params if case.get('omitParams') else case['params']
            response(client, 'unlaxer/configure', params, case['expected'])
            hover(client, (directory / 'kept.ubnf').as_uri(), kept)
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': (directory / 'kept.ubnf').as_uri()}}, {'result': fixture['keptSymbols']})
            # New input after each failure still uses the old VALIDATE gate.
            fresh = fixture['freshDocument']
            uri = (directory / ('fresh-' + case['id'] + '.ubnf')).as_uri()
            client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 900, 'text': fresh['source']}})
            diagnostic(client, uri, [])
            hover(client, uri, fresh)
            client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
        evidence.append({'case': 'configure-' + case['id']})
    def retained(client, suffix):
        # Check the complete old document and newly submitted text under the old
        # restricted VALIDATE gate, not merely liveness or cached diagnostics.
        uri = (directory / 'kept.ubnf').as_uri()
        hover(client, uri, kept)
        response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['keptSymbols']})
        uri = (directory / ('reader-fresh-' + suffix + '.ubnf')).as_uri()
        fresh = fixture['freshDocument']
        client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': fresh['source']}})
        diagnostic(client, uri, [])
        hover(client, uri, fresh)
        client.send('textDocument/didClose', {'textDocument': {'uri': uri}})

    integer_started = time.monotonic()
    for index, case in enumerate(integers['lifecycleFailures']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/1052/configure/{index}'
            integer_lifecycle(client, 'unlaxer/configure', case)
            retained(client, f'integer-{index}')
        evidence.append({'case': f'1052-configure-{index}'})
    integer_lifecycle_elapsed = time.monotonic() - integer_started

    enum_started = time.monotonic()
    for name, caps, outcome, order in enum_cases():
        for _, client in hosts:
            client.fixture = 'jsonrpc/1031/configure/' + name
            # Failures attempt to restore the default profile: retained() proves
            # they did not commit it. Successes explicitly keep VALIDATE disabled.
            enum_response(client, 'unlaxer/configure', caps, outcome,
                          'restricted' if outcome == 'accepted' else 'default', order)
            retained(client, 'enum-' + str(client.serial))
        evidence.append({'case': '1031-configure-' + name})
    for field in enums['fields']:
        if '[$VALUE]' not in field['raw']:
            continue
        for outcome, values in [('accepted', enums['collectionAccepted']), ('parse', enums['collectionInvalid'])]:
            for value in values:
                caps = field['raw'].replace('[$VALUE]', value)
                for _, client in hosts:
                    client.fixture = 'jsonrpc/1031/collection/' + field['id'] + '/' + value
                    enum_response(client, 'unlaxer/configure', caps, outcome,
                                  'restricted' if outcome == 'accepted' else 'default')
                    retained(client, 'enum-collection-' + str(client.serial))
                evidence.append({'case': '1031-collection-' + field['id'] + '/' + value})
    for _, client in hosts:
        response(client, '$/reader-barrier', {}, {'result': None})
        quiet(client)
    evidence.append({'case': '1031-timing', 'elapsedSeconds': round(enum_elapsed + time.monotonic() - enum_started, 3)})

    for index, params in enumerate(reader['dtoInvalid']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/reader/configure/dto-{index}'
            raw_dto(client, 'unlaxer/configure', params, reader['oracles']['parse'])
            retained(client, f'dto-{index}')
        evidence.append({'case': f'reader-configure-dto-{index}'})
    for case in reader['orderParams']:
        for index, order in enumerate(reader['orders']):
            for _, client in hosts:
                client.fixture = f"jsonrpc/reader/configure/{case['id']}/{index}"
                outcome = case[client.backend][index]
                raw(client, order_frame(order, 'unlaxer/configure', case, 'restricted'),
                    {'result': configuration['expected']['restricted'][client.backend]} if outcome == 'success'
                    else None if outcome == 'silent' else reader['oracles'][outcome])
                retained(client, case['id'] + str(index))
            evidence.append({'case': f"reader-configure-{case['id']}-{index}"})
    for index, case in enumerate(reader['duplicates']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/reader/duplicate-{index}'
            raw(client, case['raw'], reader['oracles'][case['oracle']] if 'oracle' in case else case['expected'], case.get('responseId'))
            retained(client, f'duplicate-{index}')
        evidence.append({'case': f'reader-duplicate-{index}'})
    # All silent configure inputs share one short deadline. A barrier/request
    # after each input and the final drain detect missing, spurious and late ids.
    for _, client in hosts:
        quiet(client)

    dto_started = time.monotonic()
    # Error responses must retain both documents and the restricted VALIDATE gate.
    for index, case in enumerate(dto['nestedInvalid']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/dto/nested-{index}'
            raw_dto(client, case['method'], case['raw'], reader['oracles']['parse'])
            retained(client, f'nested-{index}')
        evidence.append({'case': f'dto-nested-{index}'})
    for method in dto['workDoneMethods']:
        for token in dto['workDoneInvalid']:
            for _, client in hosts:
                client.fixture = f'jsonrpc/dto/token/{method}/{token}'
                raw_dto(client, method, '{"workDoneToken":' + token + '}', reader['oracles']['parse'])
                retained(client, 'token-' + str(client.serial))
            evidence.append({'case': f'dto-token-{method}-{token}'})
    for _, client in hosts:
        uri = (directory / 'dto-position.ubnf').as_uri()
        client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': dto['positionSource']}})
        diagnostic(client, uri, [])

    def position_case(method, line, character, expected):
        for _, client in hosts:
            client.fixture = f'jsonrpc/dto/position/{method}/{line}/{character}'
            uri = (directory / 'dto-position.ubnf').as_uri()
            params = '{"textDocument":{"uri":' + json.dumps(uri) + '},"position":{"line":' + line + ',"character":' + character + '}}'
            raw_dto(client, method, params, expected)
        evidence.append({'case': f'dto-position-{method}-{line}-{character}'})

    for method, oracle in [('textDocument/hover', 'hover'), ('textDocument/completion', 'completion'), ('textDocument/definition', 'navigation')]:
        for line in dto['zeroIntegers'] + dto['oneIntegers']:
            position_case(method, line, '2', dto[oracle])
        for character in dto['twoIntegers']:
            position_case(method, '0', character, dto[oracle])
        for character in dto['zeroIntegers']:
            if method != 'textDocument/completion':
                position_case(method, '0', character, dto[oracle])
        for value in dto['invalidIntegers']:
            position_case(method, value, '2', reader['oracles']['parse'])
            position_case(method, '0', value, reader['oracles']['parse'])
        position_case(method, '0', '-1', dto['negativeCharacter'] if method != 'textDocument/definition' else dto['navigation'])
        if method != 'textDocument/completion':
            position_case(method, '-1', '0', dto[oracle])
    for method in ('textDocument/hover', 'textDocument/completion', 'textDocument/definition'):
        for _, client in hosts:
            client.fixture = 'jsonrpc/dto/null-position/' + method
            uri = (directory / 'dto-position.ubnf').as_uri()
            raw_dto(client, method, '{"textDocument":{"uri":' + json.dumps(uri) + '},"position":null}', reader['oracles']['internal'])
        evidence.append({'case': 'dto-null-position-' + method})
    # Scalar tokens, unlike invalid numeric tokens, reach the method. The opened
    # malformed document gives a small, independently authored hover result.
    for token in dto['workDoneAccepted']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/dto/accepted-token/' + token
            uri = (directory / 'dto-position.ubnf').as_uri()
            raw_dto(client, 'textDocument/hover', '{"textDocument":{"uri":' + json.dumps(uri) + '},"position":{"line":0,"character":2},"workDoneToken":' + token + '}', dto['hover'])
        evidence.append({'case': 'dto-accepted-token-' + token})
    for _, client in hosts:
        client.fixture = 'jsonrpc/dto/silent-token'
        uri = (directory / 'dto-position.ubnf').as_uri()
        raw_dto(client, 'textDocument/hover', '{"textDocument":{"uri":' + json.dumps(uri) + '},"position":{"line":0,"character":2},"workDoneToken":{}}',
                None if client.backend == 'java' else dto['hover'])
        response(client, '$/reader-barrier', {}, {'result': None})
        quiet(client)
    evidence.append({'case': 'dto-silent-token'})

    # Request DTO enums use the same EnumTypeAdapter stream/deferred paths (#1031).
    for field in enums['requestFields']:
        uri = (directory / 'dto-position.ubnf').as_uri()
        for token in enums['tokens']:
            value = token['raw'].replace('"$KNOWN"', field['known'])
            for index, order in enumerate(reader['orders']):
                outcome = token['deferredInteger'] if field['reader'] == 'integer' and index in (1, 4, 5) else token[field['reader']]
                if index == 3 and outcome == 'parse':
                    outcome = 'silent'
                params = field['raw'].replace('$URI', json.dumps(uri)).replace('$VALUE', value)
                for _, client in hosts:
                    client.fixture = 'jsonrpc/1031/request/' + field['id'] + '/' + value + '/' + str(index)
                    expected = (dto[field['oracle']] if outcome == 'accepted'
                                else None if outcome == 'silent' and client.backend == 'java' else reader['oracles']['parse'])
                    raw(client, order.replace('$METHOD', field['method']).replace('$PARAMS', params), expected)
                evidence.append({'case': '1031-request-' + field['id'] + '/' + value + '/' + str(index)})
    for _, client in hosts:
        response(client, '$/reader-barrier', {}, {'result': None})
        quiet(client)

    integer_started = time.monotonic()
    integer_uri = (directory / 'integer-position.ubnf').as_uri()
    for _, client in hosts:
        client.send('textDocument/didOpen', {'textDocument': {'uri': integer_uri, 'version': 1, 'text': integers['source']}})
        diagnostic(client, integer_uri, [])
    integer_oracles = {
        **reader['oracles'],
        'hit': json.loads(json.dumps(integers['definition']).replace('"$URI"', json.dumps(integer_uri))),
        'miss': {'result': []},
    }

    def integer_position(name, method, line, character, order, outcome):
        params = integers['positionRaw'].replace('$URI', json.dumps(integer_uri)).replace('$LINE', line).replace('$CHARACTER', character)
        for _, client in hosts:
            client.fixture = 'jsonrpc/1052/' + name
            expected = None if outcome == 'parse' and order == 3 and client.backend == 'java' else integer_oracles[outcome]
            integer_request(client, 'textDocument/' + method, params, order, expected)
        evidence.append({'case': '1052-' + name})

    paths = ((0, 'stream'), (1, 'tree'))
    for index, case in enumerate(integers['positions']):
        orders = (*paths, (2, 'stream'), (3, 'stream'), (4, 'tree'), (5, 'tree')) if case['raw'] == '1.5' else paths
        for order, path in orders:
            integer_position(f'line/{index}/{order}', 'definition', case['raw'], '14', order, case[path])
    for case in integers['lengths']:
        raw_number = case['mantissa'] + '0' * (case['length'] - len(case['mantissa']) - len(case['exponent'])) + case['exponent']
        for order, path in paths:
            integer_position(f"length/{case['mantissa']}/{case['exponent']}/{case['length']}/{order}", 'definition', raw_number, '14', order, case[path])
    for index, case in enumerate(integers['characters']):
        integer_position(f'character/{index}', case['method'], '1', case['raw'], 1, case['expected'])

    # T begins at character zero on line 4; only the converted zero resolves it.
    for index, case in enumerate(integers['zeroCharacters']):
        for order, path in paths:
            integer_position(f'zero-character/{index}/{order}', 'definition', '4', case['raw'], order, case[path])

    for field in integers['requestFields']:
        for index, case in enumerate(integers['requestValues']):
            for order, path in paths:
                name = f"request/{field['method']}/{index}/{order}"
                for _, client in hosts:
                    client.fixture = 'jsonrpc/1052/' + name
                    integer_request(client, field['method'], field['params'].replace('$VALUE', case['raw']), order,
                                    field['success'] if case[path] else reader['oracles']['parse'])
                evidence.append({'case': '1052-' + name})

    def integer_notification(kind, case, index, path):
        method = 'textDocument/did' + kind.capitalize()
        name = f'{kind}/{index}/{path}'
        uri = (directory / ('integer-' + kind + '.ubnf')).as_uri()
        for _, client in hosts:
            client.fixture = 'jsonrpc/1052/' + name
            if kind == 'change':
                client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': fixture['oldDocument']['source']}})
                diagnostic(client, uri, [])
            params = (integers[kind + 'Params'].replace('$URI', json.dumps(uri))
                      .replace('$VERSION', case['version']).replace('$CHANGES', case['changes'])
                      .replace('$SOURCE', json.dumps(kept['source'])))
            keys = ('"method":$METHOD,"params":$PARAMS' if path == 'stream'
                    else '"params":$PARAMS,"method":$METHOD')
            client.send_raw('{"jsonrpc":"2.0",' + keys.replace('$METHOD', json.dumps(method)).replace('$PARAMS', params) + '}')
            if case[path]:
                diagnostic(client, uri, [])
            symbols = fixture['keptSymbols'] if case[path] else fixture['oldDocument']['symbols'] if kind == 'change' else []
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': symbols})
            assert not client.pending and client.messages.empty(), client.fixture
            client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
        evidence.append({'case': '1052-' + name})

    for path in ('stream', 'tree'):
        for index, case in enumerate(integers['versions']):
            for kind in ('open', 'change'):
                integer_notification(kind, {**case, 'version': case['raw'], 'changes': '{"text":$SOURCE}'}, f'version-{index}', path)
        for index, case in enumerate(integers['changes']):
            integer_notification('change', {**case, 'version': '2', 'changes': case['raw']}, f'range-{index}', path)
    for _, client in hosts:
        response(client, '$/reader-barrier', {}, {'result': None})
        quiet(client)
    evidence.append({'case': '1052-timing', 'elapsedSeconds': round(
        integer_initialize_elapsed + integer_lifecycle_elapsed + time.monotonic() - integer_started, 3)})

    for index, scalar in enumerate(dto['scalarTexts']):
        for _, client in hosts:
            client.fixture = 'jsonrpc/dto/scalar-text/' + scalar
            uri = (directory / 'dto-scalar.ubnf').as_uri()
            client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': fixture['oldDocument']['source']}})
            diagnostic(client, uri, [])
            client.send_raw('{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":' + json.dumps(uri) + ',"version":2},"contentChanges":[{"text":' + scalar + '}]}}')
            diagnostic(client, uri, [])
            response(client, 'textDocument/hover', {'textDocument': {'uri': uri}, 'position': {'line': 0, 'character': 0}}, dto['hover'])
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': []})
            # A later ill-typed DTO must discard even a coercible first text.
            client.send_raw('{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":' + json.dumps(uri) + ',"version":3},"contentChanges":[{"text":' + json.dumps(fixture['oldDocument']['source']) + '},{"text":[]}]}}')
            response(client, 'textDocument/hover', {'textDocument': {'uri': uri}, 'position': {'line': 0, 'character': 0}}, dto['hover'])
            assert not client.pending and client.messages.empty(), client.fixture
        evidence.append({'case': 'dto-scalar-text-' + str(index)})
    # Null DTO fields reach the method like Gson leaves them: Java dereferences
    # textDocument/context/newName where it uses them, and a null uri is unopened.
    for _, client in hosts:
        uri = (directory / 'dto-null.ubnf').as_uri()
        client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': dto['nullSource']}})
        diagnostic(client, uri, [])
    for index, case in enumerate(dto['nullCases']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/dto/null-{index}'
            uri = json.dumps((directory / 'dto-null.ubnf').as_uri())
            expected = json.loads(json.dumps(case['expected']).replace('"$URI"', uri))
            raw_dto(client, case['method'], case['raw'].replace('$URI', uri), expected)
        evidence.append({'case': f'dto-null-{index}'})
    evidence.append({'case': 'dto-timing', 'elapsedSeconds': round(time.monotonic() - dto_started, 3)})

    residual_started = time.monotonic()
    residual = fixture['residual1033']

    def notify_raw(client, kind, uri, text=None):
        frame = residual[kind + 'Raw'].replace('$URI', uri)
        if text is not None:
            frame = frame.replace('$TEXT', text)
        client.send_raw(frame)

    # Full diagnostic data.totalLength distinguishes 1.50 from 1.5. Checking
    # only fallback hover would allow a numeric-spelling regression to pass.
    for _, client in hosts:
        configure(client, 'default')
    for case in residual['scalarTexts']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/1033/open-text/' + case['raw']
            uri = (directory / 'open-scalar.ubnf').as_uri()
            notify_raw(client, 'open', json.dumps(uri), case['raw'])
            expected = json.loads(json.dumps(residual['syntaxDiagnostic']).replace('"$LENGTH"', str(case['length'])))
            diagnostic(client, uri, [expected])
            response(client, 'textDocument/hover', {'textDocument': {'uri': uri}, 'position': {'line': 0, 'character': 0}}, dto['hover'])
            notify_raw(client, 'close', json.dumps(uri))
        evidence.append({'case': '1033-open-text-' + case['raw']})
    for _, client in hosts:
        configure(client, 'restricted')

    # A live importer makes didSave's refresh observable. VALIDATE is disabled,
    # so its independently expected publishDiagnostics params have an empty list.
    importer = (directory / 'scalar-uri-importer.ubnf').as_uri()
    for _, client in hosts:
        notify_raw(client, 'open', json.dumps(importer), '"@import"')
        diagnostic(client, importer, [])
    for case in residual['scalarUris']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/1033/uri/' + case['raw']
            uri = case['spelling']
            other = case['other']
            # The alternate spelling remains a distinct document throughout.
            notify_raw(client, 'open', json.dumps(other), json.dumps(fixture['oldDocument']['source']))
            diagnostic(client, other, [])
            diagnostic(client, importer, [])
            notify_raw(client, 'open', case['raw'], json.dumps(kept['source']))
            diagnostic(client, uri, [])
            diagnostic(client, importer, [])
            for lookup in (case['raw'], json.dumps(uri)):
                raw_dto(client, 'textDocument/documentSymbol', '{"textDocument":{"uri":' + lookup + '}}', {'result': fixture['keptSymbols']})
            notify_raw(client, 'change', case['raw'], json.dumps(fixture['oldDocument']['source']))
            diagnostic(client, uri, [])
            diagnostic(client, importer, [])
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['oldDocument']['symbols']})
            notify_raw(client, 'save', case['raw'])
            diagnostic(client, importer, [])
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['oldDocument']['symbols']})
            notify_raw(client, 'close', case['raw'])
            diagnostic(client, importer, [])
            response(client, 'textDocument/hover', {'textDocument': {'uri': uri}, 'position': {'line': 0, 'character': 0}}, {'result': None})
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': other}}, {'result': fixture['oldDocument']['symbols']})
            notify_raw(client, 'close', json.dumps(other))
            diagnostic(client, importer, [])
            assert not client.pending and client.messages.empty(), client.fixture
        evidence.append({'case': '1033-uri-' + case['raw']})
    for _, client in hosts:
        notify_raw(client, 'close', json.dumps(importer))

    for document in residual['overflowDocuments']:
        # Boundaries are authored from start UTF-16 units (0, 12, 35, 50), not
        # sampled server output. Each boundary runs all six shared-offset methods.
        # The open `token T ::=` line proves the wrapped offset also drives the
        # lexical lookback (Java lastIndexOf(..., negative) == -1: core items).
        for _, client in hosts:
            uri = (directory / ('int-overflow-' + document['id'] + '.ubnf')).as_uri()
            notify_raw(client, 'open', json.dumps(uri), json.dumps(document['source']))
            diagnostic(client, uri, [])
        for case in document['positions']:
            line, character = case['line'], case['character']
            for _, client in hosts:
                client.fixture = f"jsonrpc/1033/overflow/{document['id']}/{line}/{character}"
                uri = (directory / ('int-overflow-' + document['id'] + '.ubnf')).as_uri()
                end = {'line': line, 'character': len(document['source'].split('\n')[line])} if line < len(document['source'].split('\n')) else {'line': 3, 'character': 1}
                expected = json.loads(json.dumps(residual['coreCompletion']))
                if case['scoped']:
                    for symbol in residual['localSymbols']:
                        symbol = json.loads(json.dumps(symbol).replace('$URI', uri))
                        expected.append({**symbol, 'textEdit': {'range': {'start': end, 'end': end}, 'newText': symbol['label']}})
                params = '{"textDocument":{"uri":' + json.dumps(uri) + '},"position":{"line":' + str(line) + ',"character":' + str(character) + '},"context":{"includeDeclaration":true},"newName":"Renamed_2"}'
                raw_dto(client, 'textDocument/completion', params, {'result': expected})
                for method, oracle in residual['navigationOracles'].items():
                    raw_dto(client, 'textDocument/' + method, params, oracle)
            evidence.append({'case': f"1033-overflow-{document['id']}-{line}-{character}"})
    evidence.append({'case': '1033-timing', 'elapsedSeconds': round(time.monotonic() - residual_started, 3)})

    # A later successful configure restores validation without replacing buffers.
    for _, client in hosts:
        client.fixture = 'jsonrpc/recover-configure'
        configure(client, 'default')
        uri = (directory / 'kept.ubnf').as_uri()
        client.send('textDocument/didChange', {'textDocument': {'uri': uri, 'version': -1}, 'contentChanges': [{'text': kept['source']}]})
        diagnostic(client, uri, kept['diagnostics'])
        hover(client, uri, kept)
        fresh = fixture['freshDocument']
        uri = (directory / 'fresh-enabled.ubnf').as_uri()
        client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 900, 'text': fresh['source']}})
        diagnostic(client, uri, fresh['diagnostics'])
        client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
    evidence.append({'case': 'recover-configure'})

    for kind in ('open', 'change'):
        for case in fixture['versions']:
            for _, client in hosts:
                client.fixture = 'jsonrpc/' + kind + '/' + case['id']
                uri = (directory / (kind + '-' + case['id'] + '.ubnf')).as_uri()
                # Dropped changes must leave an existing, observably different buffer.
                old = fixture['oldDocument']['source']
                if kind == 'change':
                    client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': old}})
                    diagnostic(client, uri, [])
                doc = {'uri': uri}
                if not case.get('omitVersion'):
                    doc['version'] = case['version']
                if kind == 'open':
                    params = {'textDocument': {**doc, 'text': kept['source']}}
                else:
                    params = {'textDocument': doc, 'contentChanges': [{'text': kept['source']}]}
                client.send('textDocument/did' + kind.capitalize(), params)
                if case['accepted']:
                    diagnostic(client, uri, kept['diagnostics'])
                    hover(client, uri, kept)
                else:
                    response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': [] if kind == 'open' else fixture['oldDocument']['symbols']})
                    assert not client.pending and client.messages.empty(), (client.fixture, 'dropped notification published')
                client.send('textDocument/didClose', {'textDocument': {'uri': uri}})
            evidence.append({'case': kind + '-' + case['id']})
    for index, params in enumerate(reader['dtoAccepted']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/reader/accepted-dto-{index}'
            raw_dto(client, 'unlaxer/configure', params, {'result': configuration['expected']['default'][client.backend]})
        evidence.append({'case': f'reader-accepted-dto-{index}'})
    for method in reader['typedMethods']:
        for index, params in enumerate(reader['typedInvalid']):
            for _, client in hosts:
                client.fixture = f'jsonrpc/reader/typed/{method}/{index}'
                raw_dto(client, method, params, reader['oracles']['parse'])
                response(client, '$/reader-barrier', {}, {'result': None})
            evidence.append({'case': f'reader-typed-{method}-{index}'})
    for case in reader['typedPositional']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/reader/typed-positional/' + case['method']
            raw_dto(client, case['method'], '[{"textDocument":{"uri":"file:///none"}}]', case['expected'])
        evidence.append({'case': 'reader-typed-positional-' + case['method']})
    for index, params in enumerate(reader['typedNested']):
        for _, client in hosts:
            client.fixture = f'jsonrpc/reader/nested-{index}'
            raw_dto(client, 'textDocument/hover', params, reader['oracles']['parse'])
        evidence.append({'case': f'reader-nested-{index}'})
    for method in reader['nullIdMethods']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/reader/null-id/' + method
            client.send_raw('{"jsonrpc":"2.0","id":null,"method":' + json.dumps(method) + ',"params":{}}')
            response(client, '$/reader-barrier', {}, {'result': None})
        evidence.append({'case': 'reader-null-id-' + method})
    for _, client in hosts:
        client.fixture = 'jsonrpc/reader/overflow-notification'
        uri = (directory / 'overflow.ubnf').as_uri()
        client.send('textDocument/didOpen', {'textDocument': {'uri': uri, 'version': 1, 'text': fixture['oldDocument']['source']}})
        diagnostic(client, uri, [])
        client.send_raw(reader['overflowNotification'].replace('$URI', json.dumps(uri)).replace('$SOURCE', json.dumps(kept['source'])))
        response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['oldDocument']['symbols']})

        def change(changes, source):
            client.send_raw('{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":' + json.dumps(uri)
                            + ',"version":2},"contentChanges":' + changes.replace('$SOURCE', json.dumps(source)) + '}}')
        # Any ill-typed change DTO drops the whole notification: no diagnostics
        # (checked by the barrier and the final quiet) and the old document stays.
        for changes in reader['droppedChanges']:
            change(changes, kept['source'])
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['oldDocument']['symbols']})
            assert not client.pending, (client.fixture, changes, client.pending)
        # Gson-coercible and null fields are accepted and apply the first text.
        for changes in reader['acceptedChanges']:
            change(changes, kept['source'])
            diagnostic(client, uri, kept['diagnostics'])
            response(client, 'textDocument/documentSymbol', {'textDocument': {'uri': uri}}, {'result': fixture['keptSymbols']})
            change('[{"text":$SOURCE}]', fixture['oldDocument']['source'])
            diagnostic(client, uri, [])
        quiet(client)
    evidence.append({'case': 'reader-overflow-notification'})
    for case in fixture['methods']:
        for _, client in hosts:
            client.fixture = 'jsonrpc/method/' + case['method']
            response(client, case['method'], {}, case['expected'])
        evidence.append({'case': case['method']})
    for _, client in hosts:
        client.fixture = 'jsonrpc/shutdown-exit'
        response(client, 'shutdown', {}, {'result': None})
        response(client, '$/foo', {}, {'error': {'code': -32600, 'message': 'Server has shut down'}})
        client.send('exit')
        assert client.process.wait(timeout=60) == 0
        assert not client.pending
    evidence.append({'case': 'shutdown-exit', 'elapsedSeconds': round(time.monotonic() - started, 3)})
    return evidence
