"""Exercise real Java launches with a path that cannot be safely word-split."""
import os
import re
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.java_tmp import java_command

ROOT = Path(__file__).resolve().parents[2]


class JavaTemporaryDirectoryTest(unittest.TestCase):
    def test_without_tmpdir_the_launcher_keeps_its_default(self):
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(['java'], java_command('java'))
            self.assertEqual(['javac'], java_command('javac'))

    def test_compiler_java_and_native_fixture_launcher_use_the_requested_directory(self):
        java = Path(os.environ.get('JAVA_HOME', '/usr')) / 'bin/java'
        javac = java.with_name('javac')
        self.assertTrue(java.is_file() and javac.is_file(), 'JDK required for CI temp regression')
        with tempfile.TemporaryDirectory(prefix='ci tmp 日本語 ') as directory:
            root = Path(directory).resolve()
            source = root / 'TempProbe.java'
            source.write_text('''import java.nio.file.*;
class TempProbe {
  public static void main(String[] args) throws Exception {
    if (!Path.of(System.getenv("JAVA_HOME"), "bin/java").toRealPath().equals(
        Path.of(System.getProperty("java.home"), "bin/java").toRealPath()))
      throw new AssertionError("JAVA_HOME must select the real JDK");
    Path temp = Files.createTempDirectory("python-java-child-");
    try { System.out.print(temp.toRealPath().getParent()); }
    finally { Files.delete(temp); }
  }
}
''')
            with patch.dict(os.environ, TMPDIR=str(root), JAVA_HOME=str(java.parent.parent)):
                compile_result = subprocess.run(java_command(javac) + [str(source)],
                                                capture_output=True, text=True, timeout=30)
                self.assertEqual(0, compile_result.returncode, compile_result.stderr)
                self.assertEqual('', compile_result.stderr)
                for command in [java_command(java), [str(ROOT / 'scripts/ci/java-tmpdir/bin/java')]]:
                    result = subprocess.run(command + ['-cp', str(root), 'TempProbe'],
                                            capture_output=True, text=True, timeout=20)
                    self.assertEqual(0, result.returncode, result.stderr)
                    self.assertEqual('', result.stderr)
                    self.assertEqual(str(root), result.stdout)

    def test_native_fixture_launcher_prefers_the_test_jdk_and_tolerates_no_tmpdir(self):
        with tempfile.TemporaryDirectory(prefix='ci launcher ') as directory:
            fake = Path(directory) / 'fake-java'
            fake.write_text('#!/usr/bin/env bash\nprintf "%s|" "$JAVA_HOME" "$@"\n')
            fake.chmod(0o755)
            wrapper = str(ROOT / 'scripts/ci/java-tmpdir/bin/java')
            for temporary, expected in [(directory, ['-Djava.io.tmpdir=' + directory, 'x']), (None, ['x'])]:
                environment = {key: value for key, value in os.environ.items() if key != 'TMPDIR'}
                environment['UNLAXER_TEST_JAVA'] = str(fake)
                if temporary:
                    environment['TMPDIR'] = temporary
                result = subprocess.run(['bash', wrapper, 'x'], env=environment,
                                        capture_output=True, text=True, timeout=20)
                self.assertEqual(0, result.returncode, result.stderr)
                self.assertEqual('', result.stderr)
                self.assertEqual([str(Path(directory).resolve().parent)] + expected,
                                 result.stdout.split('|')[:-1])


# Tracked sources that CI runs and that may name the root /tmp (#1045). Everything else must use
# TMPDIR / java.io.tmpdir / tempfile, which CI points at the job's runner.temp.
ROOT_TMP_ALLOWED = {
    # Unix domain socket paths must stay under ~108 bytes; runner.temp is too deep for them
    # (one comment and one short directory each, removed by the test).
    'unlaxer-dsl/src/test/java/org/unlaxer/dsl/bootstrap/NativeDiskReaderTest.java': 2,
    'rust/unlaxer-generator/src/packages.rs': 2,
    # Option parsing only; nothing is written there.
    'unlaxer-dsl/src/test/java/org/unlaxer/dsl/init/InitCliParserTest.java': 2,
    # Guard arguments; the script refuses /nonexistent-tiny before creating any repository.
    'scripts/tests/test_maven_job_repository.py': 5,
}


class RootTmpPathTest(unittest.TestCase):
    def test_ci_sources_do_not_name_the_root_tmp_beyond_the_reviewed_cases(self):
        listed = subprocess.run(['git', 'ls-files', '-z', '--', '*.java', '*.rs', '*.py', '*.sh', '.github/*.yml',
                                 '.github/**/*.js'], cwd=ROOT, capture_output=True, check=True).stdout
        pattern = re.compile(r'(?<![\w.~$])/tmp(?=[/"\'\s)]|$)', re.M)
        counts = {}
        for name in filter(None, listed.decode().split('\0')):
            if name.startswith(('mcp/', 'docs/', 'paper/', 'story/')) or name == 'scripts/tests/test_java_tmp.py':
                continue  # not run by CI, or this check itself
            path = ROOT / name
            if path.is_symlink() or not path.is_file():
                continue
            hits = len(pattern.findall(path.read_text(encoding='utf-8', errors='replace')))
            if hits:
                counts[name] = hits
        self.assertEqual(ROOT_TMP_ALLOWED, counts,
                         'use TMPDIR / java.io.tmpdir / tempfile instead of the shared root /tmp (#1045)')


if __name__ == '__main__':
    unittest.main()
