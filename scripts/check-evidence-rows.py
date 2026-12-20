#!/usr/bin/env python3
"""#1142: check conformance evidence row counts against counts taken from the input corpora.

CI used to compare each evidence TSV with a fixed number of lines (e.g. `NR != 361`). Adding an
input to a corpus then broke CI only, while the local test (which reads the corpus) passed. Here
the expected number of lines is computed from the corpus the test reads, multiplied by the fixed
shape of the test (memo policies x diagnostics modes x hosts ...), plus one header line.

An evidence file fails when it is missing, when the corpus yields no input (header only), or
when its line count differs from the corpus-derived count (e.g. only part of the inputs ran).

Usage: check-evidence-rows.py [--root DIR] EVIDENCE.tsv...
Each file is identified by its name (see EVIDENCE below). Every problem is printed before
exiting with status 1.
"""
import argparse
import json
from pathlib import Path
import sys

# Fixed shape of the tests (not inputs). The tests iterate these values explicitly.
MEMO = 2  # Memoization OFF / SAFE_FAILURES (Rust: Off / SafeFailures)
DIAGNOSTICS = 3  # ParseOptions.Diagnostics AUTO / DETAILED / DETAILED_ON_FAILURE
RUST_HOSTS = 2  # Rust consumer built from Java-generated and from native-generated code
LEXING_MODES = 4  # Lexing.Mode DIRECT / TRIVIA_CACHE / TOKENS_LAZY / TOKENS_EAGER
TRIVIA = 2  # preserve_trivia true / false
MEMO_SCALING_BUDGETS = 4  # success memo byte budgets in MemoScalingConformanceTest
CALL_BY_VALUE_KINDS = 2  # "sugar" and "hand" grammars in CallByValueConformanceTest
NESTED_AUTO_EVAL_GRAMMARS = ('LiteralLeaf', 'PassthroughLeaf')
FEATURE_DIAGNOSTICS = ('cases', 'whitespace', 'ubnf-version', 'generate-priority',
                       'left-recursion-priority', 'literal-boundary', 'modules', 'lexical-contexts')


def load(root, relative):
    return json.loads((root / relative).read_text(encoding='utf-8'))


def tsv_rows(root, relative):
    lines = (root / relative).read_text(encoding='utf-8').splitlines()
    return [line for line in lines[1:] if line.strip() and not line.startswith('#')]


def nested_typeof_inputs(root):
    return sum(len(f['cases']) for f in load(root, 'spec-corpus/nested-typeof/generated-cases.json'))


def nested_auto_eval_rows(root):
    # Per memo x diagnostics: a rejected input writes 1 row, an accepted one
    # writes default/leaf x initial/retained = 4 rows.
    return sum(1 if 'error' in case else 4
               for name in NESTED_AUTO_EVAL_GRAMMARS
               for case in load(root, f'spec-corpus/nested-auto-eval/{name}-cases.json'))


def memo_scales(root):
    return len(tsv_rows(root, 'conformance/memo-scaling/cases.tsv'))


def token_stream_rows_per_host(root):
    inputs = sum(len(f['cases']) for f in load(root, 'spec-corpus/token-stream/corpus.json'))
    return inputs * LEXING_MODES * TRIVIA


def parameterized_rules(root):
    return load(root, 'spec-corpus/parameterized-rules/cases.json')


def parameterized_rules_java_rows(root):
    return sum(len(c['inputs']) for c in parameterized_rules(root) if c['status'] == 'accept') * MEMO * DIAGNOSTICS


def parameterized_rules_rust_rows(root):
    # A rejected fixture writes one row; an accepted one writes one row per Rust consumer.
    def rejected(case):
        frontend = 'error' in case and case['error'].get('stage') == 'frontend'
        return frontend or case['status'] == 'reject'
    return sum(1 if rejected(c) else RUST_HOSTS for c in parameterized_rules(root))


def call_by_value(root):
    return load(root, 'spec-corpus/call-by-value/cases.json')


def call_by_value_java_rows(root):
    return sum(len(c['inputs']) for c in call_by_value(root) if 'error' not in c) \
        * CALL_BY_VALUE_KINDS * MEMO * DIAGNOSTICS


def call_by_value_rust_rows(root):
    return sum(1 if 'error' in c else RUST_HOSTS for c in call_by_value(root))


def feature_lexical_rows(root):
    # Every case runs with LF and with CRLF line endings.
    return 2 * sum(len(load(root, f'spec-corpus/feature-diagnostics/{name}.json'))
                   for name in FEATURE_DIAGNOSTICS)


# #1113 layout stages that share IndentationConformanceTest and its evidence files.
LAYOUT_STAGES = ('indentation', 'automatic-semicolon', 'tsx')


def indentation_rows(root):
    # One row per input; both memoization settings must agree before the row is written.
    return sum(len(f['cases']) for stage in LAYOUT_STAGES
               for f in load(root, f'spec-corpus/{stage}/corpus.json'))


def indentation_invalid_rows(root):
    # TSX adds no grammar setting, so it has no invalid-grammar corpus.
    return sum(len(load(root, f'spec-corpus/{stage}/invalid.json')) for stage in LAYOUT_STAGES
               if (root / f'spec-corpus/{stage}/invalid.json').is_file())


# Evidence file name -> (data rows from the corpus, {column index: {value: data rows}}).
EVIDENCE = {
    'nested-typeof-java.tsv': lambda r: (nested_typeof_inputs(r) * MEMO * DIAGNOSTICS, {}),
    # The Rust probe prints six observations per input, for each Rust consumer.
    'nested-typeof-conformance.tsv': lambda r: (nested_typeof_inputs(r) * 6 * RUST_HOSTS, {}),
    'nested-auto-eval-java.tsv': lambda r: (nested_auto_eval_rows(r) * MEMO * DIAGNOSTICS, {}),
    'nested-auto-eval-rust.tsv': lambda r: (nested_auto_eval_rows(r) * MEMO * DIAGNOSTICS * RUST_HOSTS, {}),
    'memo-scaling-java.tsv': lambda r: (memo_scales(r) * MEMO, {}),
    'memo-scaling-rust.tsv': lambda r: (memo_scales(r) * MEMO * MEMO_SCALING_BUDGETS * RUST_HOSTS, {}),
    'rust-token-stream.tsv': lambda r: (
        token_stream_rows_per_host(r) * RUST_HOSTS,
        {4: {host: token_stream_rows_per_host(r) for host in ('generated', 'java-generated')}}),
    'parameterized-rules-java.tsv': lambda r: (parameterized_rules_java_rows(r), {}),
    'parameterized-rules-rust.tsv': lambda r: (parameterized_rules_rust_rows(r), {}),
    'call-by-value-java.tsv': lambda r: (call_by_value_java_rows(r), {}),
    'call-by-value-rust.tsv': lambda r: (call_by_value_rust_rows(r), {}),
    'rust-feature-lexical-diagnostics.tsv': lambda r: (feature_lexical_rows(r), {}),
    'rust-indentation.tsv': lambda r: (indentation_rows(r), {}),
    'rust-indentation-invalid.tsv': lambda r: (indentation_invalid_rows(r), {}),
}


def check(path, root):
    """Returns the list of problems found in the evidence file (empty when it passes)."""
    if path.name not in EVIDENCE:
        return [f'{path}: unknown evidence (known: {", ".join(sorted(EVIDENCE))})']
    rows, columns = EVIDENCE[path.name](root)
    if rows < 1:
        return [f'{path}: the corpus yields no input rows']
    if not path.is_file():
        return [f'{path}: missing']
    lines = path.read_text(encoding='utf-8').splitlines()
    problems = []
    if len(lines) != 1 + rows:
        problems.append(f'{path}: {len(lines)} lines, expected {1 + rows} (header + {rows} from the corpus)')
    for column, expected in columns.items():
        counts = {}
        for line in lines[1:]:
            fields = line.split('\t')
            if len(fields) > column:
                counts[fields[column]] = counts.get(fields[column], 0) + 1
        for value, count in expected.items():
            if counts.get(value, 0) != count:
                problems.append(f'{path}: column {column + 1} = {value!r}: '
                                f'{counts.get(value, 0)} rows, expected {count}')
    return problems


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1],
                        help='repository root holding spec-corpus/ and conformance/')
    parser.add_argument('evidence', type=Path, nargs='+')
    args = parser.parse_args(argv)
    failed = False
    for path in args.evidence:
        problems = check(path, args.root)
        if problems:
            failed = True
            for problem in problems:
                print(problem)
            print(f'FAIL {path}')
        else:
            print(f'OK {path}: {EVIDENCE[path.name](args.root)[0]} rows from the corpus')
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
