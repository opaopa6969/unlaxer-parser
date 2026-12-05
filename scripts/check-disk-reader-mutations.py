#!/usr/bin/env python3
"""JNI の安全境界を外すと、有限時間でテストが失敗することを確認する。"""
import argparse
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
        run([str(args.java_home / 'bin/javac'), '-J-Djava.io.tmpdir=' + str(work), '-cp', args.classpath, str(runner)])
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
            if name == 'blocking-open':
                assert 'TimeoutException' in result.stdout, result.stdout
            else:
                assert 'expected:' in result.stdout or 'expected java.io.IOException' in result.stdout, result.stdout


if __name__ == '__main__':
    main()
