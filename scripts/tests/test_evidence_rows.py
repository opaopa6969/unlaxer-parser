#!/usr/bin/env python3
"""#1142: evidence row counts in CI come from the input corpora, not from fixed numbers."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
CHECKER = ROOT / 'scripts/check-evidence-rows.py'
WORKFLOW = ROOT / '.github/workflows/maven.yml'

sys.path.insert(0, str(CHECKER.parent))
EVIDENCE = __import__('check-evidence-rows').EVIDENCE


def run(*paths, root=ROOT):
    return subprocess.run([sys.executable, str(CHECKER), '--root', str(root), *map(str, paths)],
                          capture_output=True, text=True)


class EvidenceRowsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def evidence(self, name, rows, row=lambda i: f'row{i}\tx\ty\tz\tgenerated'):
        path = self.dir / name
        path.write_text('\n'.join(['header'] + [row(i) for i in range(rows)]) + '\n')
        return path

    def expected(self, name, root=ROOT):
        return EVIDENCE[name](root)[0]

    def test_every_evidence_has_inputs_in_the_corpus(self):
        for name in EVIDENCE:
            with self.subTest(name):
                self.assertGreater(self.expected(name), 0)

    def test_complete_evidence_passes(self):
        name = 'nested-typeof-java.tsv'
        result = run(self.evidence(name, self.expected(name)))
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('OK ', result.stdout)

    def test_header_only_is_rejected(self):
        for name in ('nested-typeof-java.tsv', 'call-by-value-rust.tsv'):
            with self.subTest(name):
                result = run(self.evidence(name, 0))
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn(f'1 lines, expected {1 + self.expected(name)}', result.stdout)

    def test_partial_and_extra_evidence_is_rejected(self):
        name = 'parameterized-rules-java.tsv'
        rows = self.expected(name)
        for count in (rows - 1, rows + 1):
            with self.subTest(count):
                result = run(self.evidence(name, count))
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn(f'FAIL {self.dir / name}', result.stdout)

    def test_missing_and_unknown_files_are_rejected_and_all_are_reported(self):
        missing = self.dir / 'memo-scaling-rust.tsv'
        unknown = self.evidence('no-such-evidence.tsv', 3)
        good = self.evidence('memo-scaling-java.tsv', self.expected('memo-scaling-java.tsv'))
        result = run(missing, unknown, good)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn(f'{missing}: missing', result.stdout)
        self.assertIn(f'{unknown}: unknown evidence', result.stdout)
        self.assertIn(f'OK {good}', result.stdout)

    def test_token_stream_hosts_must_each_cover_every_input(self):
        name = 'rust-token-stream.tsv'
        rows = self.expected(name)
        # The total is right, but every row is from one Rust consumer.
        result = run(self.evidence(name, rows))
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("'java-generated': 0 rows", result.stdout)
        hosts = ('generated', 'java-generated')
        balanced = self.evidence(name, rows, lambda i: f'f\tc\tDIRECT\ttrue\t{hosts[i % 2]}\t{{}}\t{{}}')
        result = run(balanced)
        self.assertEqual(result.returncode, 0, result.stdout)

    def corpus_root(self, *relatives):
        root = self.dir / 'root'
        for relative in relatives:
            (root / relative).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / relative, root / relative)
        return root

    def test_expectation_follows_an_added_corpus_input(self):
        # Adding an input changes the expectation; the old evidence is then incomplete.
        corpus = 'spec-corpus/nested-typeof/generated-cases.json'
        root = self.corpus_root(corpus)
        before = self.expected('nested-typeof-conformance.tsv', root)
        fixtures = json.loads((root / corpus).read_text())
        fixtures[0]['cases'].append(fixtures[0]['cases'][0])
        (root / corpus).write_text(json.dumps(fixtures))
        self.assertEqual(self.expected('nested-typeof-conformance.tsv', root), before + 12)
        result = run(self.evidence('nested-typeof-conformance.tsv', before), root=root)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn(f'expected {1 + before + 12}', result.stdout)

    def test_empty_corpus_is_rejected(self):
        corpus = 'conformance/memo-scaling/cases.tsv'
        root = self.corpus_root(corpus)
        (root / corpus).write_text((ROOT / corpus).read_text().splitlines()[0] + '\n')
        result = run(self.evidence('memo-scaling-java.tsv', 0), root=root)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn('the corpus yields no input rows', result.stdout)


class WorkflowTest(unittest.TestCase):
    def setUp(self):
        workflow = yaml.safe_load(WORKFLOW.read_text())
        self.runs = '\n'.join(step.get('run', '') for job in workflow['jobs'].values()
                              for step in job.get('steps', []))

    def test_no_fixed_evidence_line_counts(self):
        self.assertIsNone(re.search(r'NR != [0-9]', self.runs))
        self.assertIsNone(re.search(r'n\["[^"]+"\] != [0-9]', self.runs))
        self.assertIsNone(re.search(r'--rows [0-9]', self.runs))
        self.assertIsNone(re.search(r'_cases" -eq [0-9]', self.runs))

    def test_every_known_evidence_is_checked_by_the_corpus_gate(self):
        checked = set()
        for command in re.findall(r'python3 scripts/check-evidence-rows\.py((?:\\\n|[^\n])*)', self.runs):
            checked.update(Path(token).name for token in command.replace('\\\n', ' ').split())
        self.assertEqual(checked, set(EVIDENCE))


if __name__ == '__main__':
    unittest.main()
