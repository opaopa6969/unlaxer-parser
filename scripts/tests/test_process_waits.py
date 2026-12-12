"""#1054: waits for external processes go through the shared, overridable TestProcesses helper.

A timed ``Process.waitFor(n, unit)`` whose result decides the test (asserted, branched on or
stored) fails under shared-runner load with a fixed limit. Such waits must call
``org.unlaxer.dsl.TestProcesses.awaitExit`` / ``waitFor``, which scale the call site's base wait
and accept CI overrides. A raw timed wait may remain only as a statement whose result is ignored
(reaping a process the test has already destroyed), since it can never fail a test.
"""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / 'unlaxer-dsl/src/test/java/org/unlaxer/dsl/TestProcesses.java'
LINKS = [ROOT / 'unlaxer-common/src/test/java/org/unlaxer/dsl/TestProcesses.java',
         ROOT / 'unlaxer-dsl/ubnf-vscode/src/test/java/org/unlaxer/dsl/TestProcesses.java']
# Owned by the concurrent property-based ubnfc oracle work; migrated by the follow-up issue.
PENDING = {'unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/propertybased/ParityHarness.java',
           'unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/propertybased/AutoCommitWhitespaceFuzzTest.java'}
WAIT = re.compile(r'\.waitFor\(')
UNIT = re.compile(r',\s*(?:java\.util\.concurrent\.)?TimeUnit\.[A-Z]+\s*$', re.S)


def closing(text, start):
    """Index of the parenthesis closing text[start] == '(' (string literals skipped)."""
    depth, index = 0, start
    while index < len(text):
        char = text[index]
        if char == '"':
            index += 1
            while text[index] != '"':
                index += 2 if text[index] == '\\' else 1
        elif char == '(':
            depth += 1
        elif char == ')':
            depth -= 1
            if depth == 0:
                return index
        index += 1
    raise ValueError('unbalanced parentheses')


def decisive_raw_waits(text):
    """Line numbers of raw timed waits whose result is used."""
    found = []
    for match in WAIT.finditer(text):
        if text[:match.start()].endswith('TestProcesses'):
            continue  # the helper itself
        open_index = match.end() - 1
        close = closing(text, open_index)
        if not UNIT.search(text[open_index + 1:close]):
            continue  # untimed wait
        receiver = re.search(r'[\w.()]*$', text[:match.start()])
        before = text[:receiver.start()].rstrip()
        after = text[close + 1:].lstrip()
        ignored = after.startswith(';') and (before.endswith((';', '{', '}', ')')) or before.endswith('else'))
        if not ignored:
            found.append(text.count('\n', 0, match.start()) + 1)
    return found


def test_sources():
    for path in sorted(ROOT.glob('**/src/test/java/**/*.java')):
        relative = path.relative_to(ROOT).as_posix()
        if path.is_symlink() or '/target/' in relative or '/node_modules/' in relative:
            continue
        yield relative, path.read_text(encoding='utf-8')


class ProcessWaitTest(unittest.TestCase):
    def test_decisive_waits_use_the_shared_helper(self):
        offenders = []
        for relative, text in test_sources():
            if relative in PENDING or (ROOT / relative) == HELPER:
                continue
            offenders += [f'{relative}:{line}' for line in decisive_raw_waits(text)]
        self.assertEqual([], offenders,
                         'use org.unlaxer.dsl.TestProcesses.awaitExit(process, base, unit, message) (#1054)')

    def test_pending_files_still_exist_until_the_follow_up_migrates_them(self):
        for relative in PENDING:
            self.assertTrue((ROOT / relative).is_file(), relative)

    def test_modules_share_one_helper_through_symlinks(self):
        for link in LINKS:
            self.assertTrue(link.is_symlink(), link)
            self.assertEqual(HELPER.resolve(), link.resolve(), link)
        text = HELPER.read_text(encoding='utf-8')
        self.assertIn('"unlaxer.conformance.processTimeoutSeconds"', text)
        self.assertIn('"unlaxer.test.processTimeoutScale"', text)
        self.assertIn('DEFAULT_TIMEOUT_SCALE = 3;', text)

    def test_detector_flags_used_results_and_allows_ignored_reaping(self):
        flagged = '''
            assertTrue(p.waitFor(5, TimeUnit.SECONDS));
            if (!p.waitFor(60, java.util.concurrent.TimeUnit.SECONDS)) { fail("x"); }
            boolean done = p.waitFor(1, TimeUnit.MINUTES);
            return p.waitFor(2, TimeUnit.SECONDS);
        '''
        self.assertEqual([2, 3, 4, 5], decisive_raw_waits(flagged))
        allowed = '''
            p.destroyForcibly(); p.waitFor(5, TimeUnit.SECONDS);
            if (p.isAlive()) p.destroyForcibly().waitFor(5, TimeUnit.SECONDS);
            if (p.isAlive()) { p.destroyForcibly(); p.waitFor(2, TimeUnit.SECONDS); } else p.waitFor(1, TimeUnit.SECONDS);
            assertEquals(0, p.waitFor());
            org.unlaxer.dsl.TestProcesses.awaitExit(p, 60, TimeUnit.SECONDS, "build");
            assertTrue(TestProcesses.waitFor(p, 10, TimeUnit.SECONDS));
        '''
        self.assertEqual([], decisive_raw_waits(allowed))


if __name__ == '__main__':
    unittest.main()
