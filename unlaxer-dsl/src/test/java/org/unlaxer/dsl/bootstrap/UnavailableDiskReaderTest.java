package org.unlaxer.dsl.bootstrap;

import static org.junit.Assert.assertEquals;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.TimeUnit;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.TestProcesses;

/** Where no native disk reader exists, such as Windows, a path is not even inspected (#1116). */
public class UnavailableDiskReaderTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    /** Absent and present paths give one answer, so nothing about the path was read. */
    public static void main(String[] paths) {
        for (String path : paths) {
            System.out.println(failure(() -> UBNFPackageResolver.readLocalSource(Path.of(path))));
            System.out.println(failure(() -> UBNFPackageResolver.readPackageSource(Path.of(path))));
        }
    }

    private interface Read { String run() throws IOException; }
    private static String failure(Read read) {
        try { return "read: " + read.run(); }
        catch (IOException | IllegalArgumentException failure) { return failure.getMessage(); }
    }

    @Test(timeout = 60000) public void unsupportedSystemFailsBeforeTheFileSystemIsAsked() throws Exception {
        Path folder = temporary.getRoot().toPath();
        Path file = Files.writeString(folder.resolve("present.ubnf"), "grammar Good {}\n");
        Path output = folder.resolve("output.txt");
        var process = TestProcesses.builder(TestProcesses.javaExecutable(), "--enable-preview", "-Dos.name=Other", "-Dos.arch=amd64",
                "-cp", System.getProperty("java.class.path"), UnavailableDiskReaderTest.class.getName(),
                file.toString(), folder.resolve("absent.ubnf").toString(), folder.toString())
            .redirectOutput(output.toFile()).start();
        try {
            TestProcesses.awaitExit(process, 30, TimeUnit.SECONDS);
            assertEquals(0, process.exitValue());
        } finally { process.destroyForcibly(); }
        assertEquals("native disk reader is unavailable for unsupported-amd64\nE-PACKAGE: cannot read manifest\n".repeat(3),
            Files.readString(output));
    }
}
