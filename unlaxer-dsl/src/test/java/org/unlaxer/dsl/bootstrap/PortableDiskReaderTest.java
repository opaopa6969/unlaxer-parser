package org.unlaxer.dsl.bootstrap;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.io.IOException;
import java.io.RandomAccessFile;
import java.net.URI;
import java.nio.charset.CharacterCodingException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.TestProcesses;

/** Imports stay readable where no native disk reader exists, such as Windows and macOS (#1116). */
public class PortableDiskReaderTest {
    private static final String NOT_REGULAR = "E-MODULE: local import is not a regular file";
    private static final String MODULE = "grammar Lex { @ubnf: v2 token NAME ::= 'x'; }\n";
    private static final String MAIN = """
        grammar Main {
          @import lex from 'lex.ubnf'
          @ubnf: v2
          @package: example
          @root
          Root ::= lex.NAME ;
        }
        """;
    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    /** Runs in a JVM that has no native library for its system. */
    public static void main(String[] paths) throws Exception {
        for (String path : paths) {
            System.out.println(outcome(() -> "tokens "
                + UBNFModuleLoader.load(Path.of(path)).grammars().get(0).tokens().size()));
            System.out.println(outcome(() -> "read " + UBNFPackageResolver.readPackageSource(Path.of(path)).length()));
        }
    }

    private interface Read { String run() throws IOException; }
    private static String outcome(Read read) {
        try { return read.run(); }
        catch (IOException | IllegalArgumentException failure) { return String.valueOf(failure.getMessage()); }
    }

    @Test(timeout = 60000) public void anUnsupportedSystemLinksImportsFromDisk() throws Exception {
        Path folder = temporary.getRoot().toPath();
        Files.writeString(folder.resolve("lex.ubnf"), MODULE);
        Path main = Files.writeString(folder.resolve("main.ubnf"), MAIN);
        Path lost = Files.writeString(folder.resolve("lost.ubnf"), MAIN.replace("lex.ubnf", "absent.ubnf"));
        Path wrong = Files.writeString(folder.resolve("wrong.ubnf"), MAIN.replace("lex.ubnf", "."));
        Path output = folder.resolve("output.txt");
        var process = TestProcesses.builder(TestProcesses.javaExecutable(), "--enable-preview", "-Dos.name=Other", "-Dos.arch=amd64",
                "-cp", System.getProperty("java.class.path"), PortableDiskReaderTest.class.getName(),
                main.toString(), lost.toString(), wrong.toString())
            .redirectOutput(output.toFile()).start();
        try {
            TestProcesses.awaitExit(process, 30, TimeUnit.SECONDS);
            assertEquals(0, process.exitValue());
        } finally { process.destroyForcibly(); }
        var lines = Files.readAllLines(output);
        assertEquals(lines.toString(), 6, lines.size());
        assertEquals(List.of("tokens 1", "read " + MAIN.length()), lines.subList(0, 2));
        assertTrue(lines.get(2), lines.get(2).contains(folder.resolve("absent.ubnf").toString()));
        assertTrue(lines.get(4), lines.get(4).contains(NOT_REGULAR));
    }

    @Test public void aGrammarInsideAnArchiveImportsItsNeighbour() throws Exception {
        URI archive = URI.create("jar:" + temporary.getRoot().toPath().resolve("grammars.zip").toUri());
        try (var zip = FileSystems.newFileSystem(archive, Map.of("create", "true"))) {
            Files.writeString(zip.getPath("/lex.ubnf"), MODULE);
            Path main = Files.writeString(zip.getPath("/main.ubnf"), MAIN);
            assertEquals(1, UBNFModuleLoader.load(main).grammars().get(0).tokens().size());
        }
    }

    @Test public void checksAndStrictDecodingAreThoseOfTheNativeReader() throws Exception {
        Path folder = temporary.getRoot().toPath();
        Path file = Files.writeString(folder.resolve("m.ubnf"), MODULE);
        assertEquals(MODULE, read(file));
        assertThrows(NoSuchFileException.class, () -> read(folder.resolve("absent.ubnf")));
        assertEquals(NOT_REGULAR, assertThrows(IOException.class, () -> read(folder)).getMessage());
        Files.write(file, new byte[] {(byte) 0xc3, 0x28});
        assertThrows(CharacterCodingException.class, () -> read(file));
        try (var random = new RandomAccessFile(file.toFile(), "rw")) { random.setLength(64L * 1024 * 1024 + 1); }
        assertEquals("E-MODULE: local import exceeds 64 MiB", assertThrows(IOException.class, () -> read(file)).getMessage());
    }

    private static String read(Path path) throws IOException {
        return UBNFPackageResolver.readLocalSource(path, PortableDiskReader::openSource);
    }

    /** A FIFO with a writer does not block the open, so it is still refused after the stat. */
    @Test(timeout = 15000) public void aReplacementWithAWriterIsRefusedAfterTheStat() throws Exception {
        Path file = temporary.newFile().toPath();
        Path pipe = temporary.getRoot().toPath().resolve("pipe");
        Process make = TestProcesses.builder("mkfifo", pipe.toString()).start();
        TestProcesses.awaitExit(make, 5, TimeUnit.SECONDS);
        assertEquals(0, make.exitValue());
        try (var writer = java.nio.channels.FileChannel.open(pipe,
                java.nio.file.StandardOpenOption.READ, java.nio.file.StandardOpenOption.WRITE)) {
            assertTrue(writer.isOpen());
            assertEquals(NOT_REGULAR, assertThrows(IOException.class, () -> UBNFPackageResolver.readLocalSource(file,
                path -> PortableDiskReader.openSource(pipe))).getMessage());
        }
    }

    @Test public void windowsDevicesFollowTheSharedTable() throws Exception {
        var rows = Files.readAllLines(Path.of("../spec-corpus/windows-device-paths.tsv")).stream()
            .filter(row -> !row.startsWith("#")).toList();
        assertTrue(rows.size() >= 25);
        for (String row : rows) {
            String[] fields = row.split("\t");
            assertEquals(row, Boolean.parseBoolean(fields[1]), PortableDiskReader.windowsDevice(fields[0]));
        }
    }
}
