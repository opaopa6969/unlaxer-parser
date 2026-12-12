package org.unlaxer.dsl.lsp.ubnf;

import static org.junit.Assert.*;
import java.nio.file.*;
import java.util.concurrent.TimeUnit;
import org.junit.Test;
import org.junit.Assume;

public class DiskReaderProtocolConformanceTest {
    @Test(timeout = 600000) public void replacementsPreserveDiagnosticsAndSubsequentRequests() throws Exception {
        if (!Boolean.getBoolean("rustConformance"))
            System.out.println("[assumption] rustConformance=true が実stdio比較に必要です");
        Assume.assumeTrue(Boolean.getBoolean("rustConformance"));
        Path root = Path.of("../..").toAbsolutePath().normalize();
        String configured = System.getenv("CARGO_TARGET_DIR");
        Path target = configured == null ? root.resolve("rust/target") : Path.of(configured).toAbsolutePath();
        Path buildLog = Path.of("target/disk-reader-build.log");
        Path wireLog = Path.of("target/disk-reader-wire.log");
        Process build = org.unlaxer.dsl.TestProcesses.builder("cargo", "build", "--locked", "--manifest-path", root.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "-p", "unlaxer-ubnf-lsp").redirectErrorStream(true).redirectOutput(buildLog.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(build, 180, TimeUnit.SECONDS);
            System.out.print(Files.readString(buildLog));
            assertEquals(0, build.exitValue());
        } finally { build.descendants().forEach(child -> child.destroyForcibly()); build.destroyForcibly(); }
        Process process = org.unlaxer.dsl.TestProcesses.builder("python3", root.resolve("scripts/check-disk-reader-protocol.py").toString(),
            "--java", Path.of(System.getProperty("java.home"), "bin/java").toString(),
            "--classpath", System.getProperty("java.class.path"),
            "--rust", target.resolve("debug/ubnf-language-server").toString(),
            "--directory", System.getProperty("java.io.tmpdir"),
            "--output", Path.of("target/disk-reader-protocol.json").toAbsolutePath().toString()).redirectErrorStream(true).redirectOutput(wireLog.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 360, TimeUnit.SECONDS);
            System.out.print(Files.readString(wireLog));
            assertEquals(0, process.exitValue());
        } finally {
            process.descendants().forEach(child -> child.destroyForcibly());
            process.destroyForcibly();
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 5, TimeUnit.SECONDS);
        }
    }
}
