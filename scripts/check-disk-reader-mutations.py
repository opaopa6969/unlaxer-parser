#!/usr/bin/env python3
"""JNI の安全境界を外すと、有限時間でテストが失敗することを確認する。"""
import argparse
import errno
import os
from pathlib import Path
import subprocess
import tempfile


def run(args, **kwargs):
    return subprocess.run(args, check=True, timeout=60, **kwargs)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--java-home', required=True, type=Path)
    parser.add_argument('--classpath', required=True)
    parser.add_argument('--directory', required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    source = (root / 'unlaxer-dsl/src/main/native/disk_reader.c').read_text()
    platform = 'darwin' if os.uname().sysname == 'Darwin' else 'linux'
    arch = {'x86_64': 'amd64', 'arm64': 'aarch64', 'aarch64': 'aarch64'}[os.uname().machine]
    extension = 'dylib' if platform == 'darwin' else 'so'
    mutations = [
        ('blocking-open', ' | O_NONBLOCK', '', 'fifoWithoutWriterIsRejectedAndWorkerIsReaped'),
        ('blocking-shared-open', ' | O_NONBLOCK', '', 'sharedReplacementCorpusMatchesBeforeAndAfterOpen'),
        ('missing-type-check', 'S_ISREG(attributes.st_mode) ? (jlong) attributes.st_size : -1',
         '(jlong) attributes.st_size', 'exactHandleRejectsDevicesAndDirectoryForEverySubject'),
    ]
    args.directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='reader-mutations-', dir=args.directory) as temporary:
        work = Path(temporary)
        runner = work / 'ReaderMutationRunner.java'
        runner.write_text('''import org.junit.runner.*;
public class ReaderMutationRunner {
  public static void main(String[] args) throws Exception {
    Result result = new JUnitCore().run(Request.method(
      Class.forName("org.unlaxer.dsl.bootstrap.NativeDiskReaderTest"), args[0]));
    result.getFailures().forEach(failure -> failure.getException().printStackTrace(System.out));
    if (result.getRunCount() != 1 || result.getIgnoreCount() != 0) System.exit(2);
    System.exit(result.wasSuccessful() ? 0 : 1);
  }
}
''')
        oracle = work / 'ReaderNioOracle.java'
        oracle.write_text('''import java.io.*;
import java.nio.channels.*;
import java.nio.file.*;
public class ReaderNioOracle {
  public static void main(String[] args) throws Exception {
    Path path = Path.of(args[0]);
    IOException nio;
    try (var channel = FileChannel.open(path, StandardOpenOption.READ)) {
      throw new AssertionError("NIO open must fail");
    } catch (IOException failure) { nio = failure; }
    IOException reader;
    try {
      org.unlaxer.dsl.bootstrap.UBNFPackageResolver.readLocalSource(path);
      throw new AssertionError("reader open must fail");
    } catch (IOException failure) { reader = failure; }
    for (IOException failure : new IOException[] {nio, reader}) {
      if (!failure.getClass().getName().equals(args[1]) || !failure.getMessage().equals(args[2]))
        throw new AssertionError(failure.getClass().getName() + ": " + failure.getMessage());
    }
  }
}
''')
        run([str(args.java_home / 'bin/javac'), '-J-Djava.io.tmpdir=' + str(work), '-cp', args.classpath,
             str(runner), str(oracle)])
        shim = work / 'errors.so'
        run([os.environ.get('CC', 'cc'), '-std=c11', '-fPIC', '-shared',
             str(root / 'scripts/fixtures/disk-reader-swap.c'), '-ldl', '-o', str(shim)])
        target = work / 'errors-😀 %.ubnf'
        target.write_text('original')
        observed = 0
        for row in (root / 'spec-corpus/disk-reader-open-errors.tsv').read_text().splitlines():
            if not row or row.startswith('#'):
                continue
            name, exception, message = row.split('\t')
            # NIO の例外文は strerror(3) をロケールで訳すため、期待値（英語）と比べる子の JVM だけ
            # C.UTF-8 に固定する（C だと非 ASCII のパスを JVM が表せない）。runner の LANG=ja_JP.UTF-8 でも同じ結果にする。
            environment = dict(os.environ, LC_ALL='C.UTF-8', LD_PRELOAD=str(shim), UNLAXER_TEST_SWAP_PATH=str(target),
                               UNLAXER_TEST_OPEN_ERRNO=str(getattr(errno, name)))
            result = subprocess.run([str(args.java_home / 'bin/java'), '-Djava.io.tmpdir=' + str(work),
                                     '--enable-preview', '-cp', str(work) + os.pathsep + args.classpath,
                                     'ReaderNioOracle', str(target), exception, message.replace('{path}', str(target))],
                                    env=environment, capture_output=True, text=True, timeout=20)
            assert result.returncode == 0, (name, result.stdout, result.stderr)
            print('NIO例外契約:', name, '成功', flush=True)
            observed += 1
        assert observed == 6
        for name, old, new, method in mutations:
            assert source.count(old) == 1, name
            variant = work / name
            library = variant / f'org/unlaxer/dsl/bootstrap/native/{platform}-{arch}/libunlaxer_disk_reader.{extension}'
            library.parent.mkdir(parents=True)
            cfile = variant / 'disk_reader.c'
            cfile.write_text(source.replace(old, new))
            run([os.environ.get('CC', 'cc'), '-std=c11', '-fPIC',
                 '-dynamiclib' if platform == 'darwin' else '-shared',
                 '-I' + str(args.java_home / 'include'), '-I' + str(args.java_home / 'include' / platform),
                 str(cfile), '-o', str(library)])
            command = [str(args.java_home / 'bin/java'), '-Djava.io.tmpdir=' + str(work), '--enable-preview', '-cp',
                       os.pathsep.join([str(variant), str(work), args.classpath]),
                       'ReaderMutationRunner', method]
            # subprocess.run は timeout 時にこの JVM を kill して wait する。
            result = subprocess.run(command, capture_output=True, text=True, timeout=20)
            print(name, 'exit=', result.returncode, result.stdout, result.stderr, flush=True)
            assert result.returncode == 1, f'{name}: テストによる検出が必要（timeoutやload失敗を成功扱いにしない）'
            assert 'UnsatisfiedLinkError' not in result.stdout + result.stderr
            if name.startswith('blocking'):
                assert 'TimeoutException' in result.stdout, result.stdout
            else:
                assert 'too large' in result.stdout.replace('[', '').replace(']', ''), result.stdout


if __name__ == '__main__':
    main()
