package org.unlaxer.dsl.bootstrap;

import static org.junit.Assert.*;
import java.io.IOException;
import java.nio.channels.FileChannel;
import java.nio.file.*;
import java.util.concurrent.*;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** 実 native handle の検査。stat/open の差替えは callback で同期する。 */
public class NativeDiskReaderTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    @Test(timeout = 20000) public void fifoWithoutWriterIsRejectedAndWorkerIsReaped() throws Exception {
        Path source = temporary.newFile().toPath();
        Path pipe = temporary.getRoot().toPath().resolve("fifo");
        Process make = org.unlaxer.dsl.TestProcesses.builder("mkfifo", pipe.toString()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(make, 5, TimeUnit.SECONDS);
            assertEquals(0, make.exitValue());
        } finally { make.destroyForcibly(); }
        var executor = Executors.newSingleThreadExecutor();
        try {
            Future<?> future = executor.submit(() -> {
                for (int i = 0; i < 32; i++) {
                    IOException error = assertThrows(IOException.class, () -> UBNFPackageResolver.readLocalSource(
                        source, ignored -> UBNFPackageResolver.openSource(pipe)));
                    assertEquals("E-MODULE: local import is not a regular file", error.getMessage());
                }
            });
            try {
                future.get(5, TimeUnit.SECONDS);
            } catch (TimeoutException failure) {
                // O_NONBLOCK を外した mutation でも worker を残さず終了させる。
                try (var writer = FileChannel.open(pipe, StandardOpenOption.READ, StandardOpenOption.WRITE)) {
                    assertTrue(writer.isOpen());
                    future.get(5, TimeUnit.SECONDS);
                }
                throw failure;
            }
        } finally {
            executor.shutdownNow();
            assertTrue(executor.awaitTermination(5, TimeUnit.SECONDS));
        }
        Files.writeString(source, "grammar Good {}\n");
        assertEquals("grammar Good {}\n", UBNFPackageResolver.readLocalSource(source));
    }

    @Test public void exactHandleRejectsDevicesAndDirectoryForEverySubject() throws Exception {
        Path source = temporary.newFile().toPath();
        Path directory = temporary.newFolder().toPath();
        for (String subject : new String[] {"local import", "manifest", "lock"}) {
            String prefix = subject.equals("local import") ? "E-MODULE: " : "E-PACKAGE: ";
            int limit = subject.equals("local import") ? 64 * 1024 * 1024 : 8 * 1024 * 1024;
            String expected = prefix + subject + " is not a regular file";
            for (Path replacement : new Path[] {Path.of("/dev/zero"), Path.of("/dev/null"), directory}) {
                assertEquals(expected, assertThrows(IOException.class, () -> UBNFPackageResolver.readSource(
                    source, limit, expected, "too large", ignored -> UBNFPackageResolver.openSource(replacement))).getMessage());
            }
        }
    }

    @Test public void replacementAfterOpenCannotRedirectHandleInspectionOrReading() throws Exception {
        Path source = temporary.newFile().toPath();
        Files.writeString(source, "original");
        String text = UBNFPackageResolver.readLocalSource(source, path ->
            NativeDiskReader.openSource(path, () -> {
                Files.delete(path);
                Files.createSymbolicLink(path, Path.of("/dev/zero"));
            }));
        assertEquals("original", text);
    }

    @Test public void repeatedFailuresCloseDescriptorsAndNormalReadStillWorks() throws Exception {
        Path source = temporary.newFile().toPath();
        Files.writeString(source, "after");
        // 初回 library loading・provider 初期化を測定から除く。
        assertEquals("after", UBNFPackageResolver.readLocalSource(source));
        cancelAfterOpen(source);
        long before = descriptors();
        for (int i = 0; i < 256; i++) {
            if (i < 8) cancelAfterOpen(source);
            assertThrows(IOException.class, () -> UBNFPackageResolver.readLocalSource(source,
                ignored -> UBNFPackageResolver.openSource(Path.of("/dev/null"))));
            assertThrows(java.io.InterruptedIOException.class, () -> NativeDiskReader.openSource(source,
                () -> { throw new java.io.InterruptedIOException("cancelled after open"); }));
            assertThrows(SecurityException.class, () -> NativeDiskReader.openSource(source, () -> {},
                descriptor -> { throw new SecurityException("stream ownership rejected"); }));
        }
        assertEquals("after", UBNFPackageResolver.readLocalSource(source));
        assertEquals(before, descriptors());
    }

    @Test(timeout = 60000) public void sharedReplacementCorpusMatchesBeforeAndAfterOpen() throws Exception {
        var rows = Files.readAllLines(Path.of("../spec-corpus/disk-reader-replacements.tsv"));
        int observed = 0;
        for (String row : rows) {
            if (row.startsWith("#") || row.isBlank()) continue;
            String[] fields = row.split("\t");
            for (boolean afterOpen : new boolean[] {false, true}) {
                // socket は open 自体で拒否され、handle を返さない。
                if (afterOpen && fields[1].equals("socket")) continue;
                Path folder = temporary.newFolder().toPath();
                Path source = folder.resolve("source");
                Files.writeString(source, "original");
                Path replacement = folder.resolve("replacement");
                FileChannel writer = null;
                java.nio.channels.ServerSocketChannel socket = null;
                Path socketDirectory = null;
                try {
                    switch (fields[1]) {
                        case "regular" -> Files.writeString(replacement, "original");
                        case "zero", "null" -> replacement = Path.of("/dev/" + fields[1]);
                        case "directory" -> Files.createDirectory(replacement);
                        case "oversized" -> {
                            try (var file = new java.io.RandomAccessFile(replacement.toFile(), "rw")) {
                                file.setLength((fields[0].equals("local import") ? 64L : 8L) * 1024 * 1024 + 1);
                            }
                        }
                        case "fifo", "fifo-writer" -> {
                            Process make = org.unlaxer.dsl.TestProcesses.builder("mkfifo", replacement.toString()).start();
                            try {
                                org.unlaxer.dsl.TestProcesses.awaitExit(make, 5, TimeUnit.SECONDS);
                                assertEquals(0, make.exitValue());
                            } finally { make.destroyForcibly(); }
                            if (fields[1].equals("fifo-writer"))
                                writer = FileChannel.open(replacement, StandardOpenOption.READ, StandardOpenOption.WRITE);
                        }
                        case "socket" -> {
                            // CI の runner.temp 配下は Unix domain socket の path 上限（約 108 byte）を超えるため、
                            // socket だけ短い /tmp 直下の一時ディレクトリに作る。
                            socketDirectory = Files.createTempDirectory(Path.of("/tmp"), "udr");
                            replacement = socketDirectory.resolve("s");
                            socket = java.nio.channels.ServerSocketChannel.open(java.net.StandardProtocolFamily.UNIX);
                            socket.bind(java.net.UnixDomainSocketAddress.of(replacement));
                        }
                        default -> throw new AssertionError(fields[1]);
                    }
                    Path target = replacement;
                    String prefix = fields[0].equals("local import") ? "E-MODULE: " : "E-PACKAGE: ";
                    int mib = fields[0].equals("local import") ? 64 : 8;
                    String actual;
                    try {
                        actual = boundedRead(() -> UBNFPackageResolver.readSource(source, mib * 1024 * 1024,
                            prefix + fields[0] + " is not a regular file", prefix + fields[0] + " exceeds " + mib + " MiB",
                            path -> {
                                Files.delete(path);
                                Files.createSymbolicLink(path, target);
                                return NativeDiskReader.openSource(path, () -> {
                                    if (afterOpen) {
                                        // path は通常ファイルへ戻るが、開いた対象の型・sizeが優先される。
                                        Files.delete(path);
                                        Files.writeString(path, "unrelated");
                                    }
                                });
                            }), target, fields[1].startsWith("fifo"), writer);
                    } catch (IOException failure) { actual = failure.getMessage(); }
                    assertEquals(row + " afterOpen=" + afterOpen, fields[2], actual);
                    observed++;
                } finally {
                    if (writer != null) writer.close();
                    if (socket != null) socket.close();
                    if (socketDirectory != null) {
                        Files.deleteIfExists(socketDirectory.resolve("s"));
                        Files.deleteIfExists(socketDirectory);
                    }
                }
            }
        }
        assertEquals(45, observed);
    }

    @Test(timeout = 60000) public void mutationsFailWithinDeadlineAndReapWorkers() throws Exception {
        Path log = temporary.getRoot().toPath().resolve("mutation.log");
        Process process = org.unlaxer.dsl.TestProcesses.builder("python3", "../scripts/check-disk-reader-mutations.py",
            "--java-home", System.getProperty("java.home"),
            "--classpath", System.getProperty("java.class.path"),
            "--directory", temporary.getRoot().getAbsolutePath()).redirectErrorStream(true).redirectOutput(log.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 50, TimeUnit.SECONDS, "mutation deadline");
            System.out.print(Files.readString(log));
            assertEquals("mutations must fail their selected tests", 0, process.exitValue());
        } finally {
            process.descendants().forEach(child -> child.destroyForcibly());
            process.destroyForcibly();
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 5, TimeUnit.SECONDS);
        }
    }

    @Test public void fileNamesRetainRawBytesPercentAndNonBmp() throws Exception {
        Path folder = temporary.newFolder().toPath();
        Path unicode = folder.resolve("space 😀 %.ubnf");
        Files.writeString(unicode, "unicode");
        assertEquals("unicode", UBNFPackageResolver.readLocalSource(unicode));
        Process create = org.unlaxer.dsl.TestProcesses.builder("python3", "-c",
            "import os,sys; open(os.fsencode(sys.argv[1])+b'/raw-\\xff.ubnf','wb').write(b'raw')",
            folder.toString()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(create, 5, TimeUnit.SECONDS);
            assertEquals(0, create.exitValue());
        } finally { create.destroyForcibly(); }
        // 再encodeで同名になり得る別ファイルを置き、誤読も検出する。
        Files.writeString(folder.resolve("raw-�.ubnf"), "wrong");
        try (var paths = Files.list(folder)) {
            Path raw = paths.filter(path -> path.toUri().getRawPath().endsWith("raw-%FF.ubnf")).findFirst().orElseThrow();
            assertEquals("raw", UBNFPackageResolver.readLocalSource(raw));
        }
    }

    private static void cancelAfterOpen(Path source) throws Exception {
        var opened = new CountDownLatch(1);
        var failure = new java.util.concurrent.atomic.AtomicReference<Throwable>();
        var executor = Executors.newSingleThreadExecutor();
        Future<?> task = executor.submit(() -> {
            try (var stream = NativeDiskReader.openSource(source, () -> {
                opened.countDown();
                try { new CountDownLatch(1).await(); }
                catch (InterruptedException cancelled) {
                    Thread.currentThread().interrupt();
                    throw new java.io.InterruptedIOException("cancelled after open");
                }
            })) { failure.set(new AssertionError("cancelled open returned a stream")); }
            catch (java.io.InterruptedIOException expected) { /* キャンセルの後にhandleを閉じる。 */ }
            catch (Throwable problem) { failure.set(problem); }
        });
        try {
            assertTrue("open deadline", opened.await(5, TimeUnit.SECONDS));
            assertTrue(task.cancel(true));
        } finally {
            executor.shutdownNow();
            assertTrue("cancelled worker must be reaped", executor.awaitTermination(5, TimeUnit.SECONDS));
        }
        if (failure.get() != null) throw new AssertionError(failure.get());
    }

    private static String boundedRead(Callable<String> read, Path target, boolean fifo, FileChannel writer) throws Exception {
        var executor = Executors.newSingleThreadExecutor();
        Future<String> future = executor.submit(read);
        try {
            return future.get(5, TimeUnit.SECONDS);
        } catch (TimeoutException failure) {
            if (writer != null) writer.close();
            if (fifo) {
                // 共通corpusを単独でmutation実行しても、ブロックしたopenを解放する。
                try (var release = FileChannel.open(target, StandardOpenOption.READ, StandardOpenOption.WRITE)) {
                    assertTrue(release.isOpen());
                }
            }
            try { future.get(5, TimeUnit.SECONDS); }
            catch (ExecutionException expected) { /* 解放後の読取り拒否は元のdeadline失敗を置換しない。 */ }
            throw failure;
        } catch (ExecutionException failure) {
            if (failure.getCause() instanceof Exception cause) throw cause;
            throw new AssertionError(failure.getCause());
        } finally {
            executor.shutdownNow();
            assertTrue("reader worker must be reaped", executor.awaitTermination(5, TimeUnit.SECONDS));
        }
    }

    private static long descriptors() throws IOException {
        Path directory = Path.of(System.getProperty("os.name").contains("Mac") ? "/dev/fd" : "/proc/self/fd");
        try (var entries = Files.list(directory)) { return entries.count(); }
    }
}
