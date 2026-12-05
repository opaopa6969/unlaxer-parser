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
        Process make = new ProcessBuilder("mkfifo", pipe.toString()).start();
        try {
            assertTrue(make.waitFor(5, TimeUnit.SECONDS));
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
        long before = descriptors();
        for (int i = 0; i < 256; i++) {
            assertThrows(IOException.class, () -> UBNFPackageResolver.readLocalSource(source,
                ignored -> UBNFPackageResolver.openSource(Path.of("/dev/null"))));
        }
        assertEquals("after", UBNFPackageResolver.readLocalSource(source));
        assertEquals(before, descriptors());
    }

    private static long descriptors() throws IOException {
        Path directory = Path.of(System.getProperty("os.name").contains("Mac") ? "/dev/fd" : "/proc/self/fd");
        try (var entries = Files.list(directory)) { return entries.count(); }
    }
}
