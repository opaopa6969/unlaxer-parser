package org.unlaxer.dsl;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.concurrent.TimeUnit;
import org.junit.After;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** #1054: the shared wait for external processes (scaled default, overrides, timeout report, cleanup). */
public class TestProcessesTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    private final String savedSeconds = System.getProperty(TestProcesses.TIMEOUT_SECONDS_PROPERTY);
    private final String savedScale = System.getProperty(TestProcesses.TIMEOUT_SCALE_PROPERTY);

    @After public void restoreProperties() {
        restore(TestProcesses.TIMEOUT_SECONDS_PROPERTY, savedSeconds);
        restore(TestProcesses.TIMEOUT_SCALE_PROPERTY, savedScale);
    }

    private static void restore(String key, String value) {
        if (value == null) System.clearProperty(key); else System.setProperty(key, value);
    }

    @Test public void defaultIsThreeTimesTheCallSiteBaseAndCiCanOverrideIt() {
        System.clearProperty(TestProcesses.TIMEOUT_SECONDS_PROPERTY);
        System.clearProperty(TestProcesses.TIMEOUT_SCALE_PROPERTY);
        assertEquals(Duration.ofSeconds(180), TestProcesses.processTimeout(60, TimeUnit.SECONDS));
        assertEquals(Duration.ofMinutes(15), TestProcesses.processTimeout(5, TimeUnit.MINUTES));
        assertEquals(Duration.ofMillis(1500), TestProcesses.processTimeout(500, TimeUnit.MILLISECONDS));

        System.setProperty(TestProcesses.TIMEOUT_SCALE_PROPERTY, "5.5");
        assertEquals(Duration.ofSeconds(11), TestProcesses.processTimeout(2, TimeUnit.SECONDS));
        // The absolute #1034 / #1044 property wins over the scale.
        System.setProperty(TestProcesses.TIMEOUT_SECONDS_PROPERTY, "900");
        assertEquals(Duration.ofSeconds(900), TestProcesses.processTimeout(2, TimeUnit.SECONDS));

        for (String bad : List.of("0", "-1", "x", "1.5")) {
            System.setProperty(TestProcesses.TIMEOUT_SECONDS_PROPERTY, bad);
            assertThrows(bad, IllegalArgumentException.class, () -> TestProcesses.processTimeout(1, TimeUnit.SECONDS));
        }
        System.clearProperty(TestProcesses.TIMEOUT_SECONDS_PROPERTY);
        for (String bad : List.of("0", "-2", "NaN", "Infinity", "x")) {
            System.setProperty(TestProcesses.TIMEOUT_SCALE_PROPERTY, bad);
            assertThrows(bad, IllegalArgumentException.class, () -> TestProcesses.processTimeout(1, TimeUnit.SECONDS));
        }
        System.clearProperty(TestProcesses.TIMEOUT_SCALE_PROPERTY);
        assertThrows(IllegalArgumentException.class, () -> TestProcesses.processTimeout(0, TimeUnit.SECONDS));
    }

    @Test(timeout = 60_000) public void finishedProcessPassesWithoutWaitingTheWholeTimeout() throws Exception {
        Process process = TestProcesses.builder("sh", "-c", "exit 3").start();
        long started = System.nanoTime();
        TestProcesses.awaitExit(process, Duration.ofSeconds(30), "quick", null);
        assertTrue(System.nanoTime() - started < TimeUnit.SECONDS.toNanos(20));
        assertEquals(3, process.exitValue());
        assertTrue(TestProcesses.waitFor(TestProcesses.builder("true").start(), 10, TimeUnit.SECONDS));
    }

    @Test(timeout = 60_000) public void timeoutNamesTheCommandAndTailsAndStopsTheWholeTree() throws Exception {
        Path stdout = temporary.newFile("out.log").toPath();
        Path stderr = temporary.newFile("err.log").toPath();
        Path ready = temporary.getRoot().toPath().resolve("ready");
        // The child sleeps in the background so a descendant outlives a plain destroy of the shell.
        String script = "printf 'early-line\\nlast-stdout-marker\\n'; printf 'last-stderr-marker\\n' >&2; "
            + "sleep 600 & echo $! > '" + ready + ".tmp'; mv '" + ready + ".tmp' '" + ready + "'; wait";
        Process process = TestProcesses.builder("sh", "-c", script)
            .redirectOutput(stdout.toFile()).redirectError(stderr.toFile()).start();
        while (!Files.exists(ready)) {
            assertTrue("shell ended early", process.isAlive());
            Thread.sleep(20);
        }
        long sleeper = Long.parseLong(Files.readString(ready).trim());
        ProcessHandle child = ProcessHandle.of(sleeper).orElseThrow();

        AssertionError error = assertThrows(AssertionError.class,
            () -> TestProcesses.awaitExit(process, Duration.ofMillis(300), "native build", () -> "pipe-so-far"));
        String message = error.getMessage();
        assertTrue(message, message.startsWith("native build\nprocess timeout after 0.300 s: [sh, -c, printf"));
        assertTrue(message, message.contains("sleep 600"));
        assertTrue(message, message.contains("-D" + TestProcesses.TIMEOUT_SCALE_PROPERTY + "=<factor>"));
        assertTrue(message, message.contains("-D" + TestProcesses.TIMEOUT_SECONDS_PROPERTY + "=<seconds>"));
        assertTrue(message, message.contains("stdout tail (" + stdout.toRealPath()));
        assertTrue(message, message.contains("last-stdout-marker"));
        assertTrue(message, message.contains("stderr tail (" + stderr.toRealPath()));
        assertTrue(message, message.contains("last-stderr-marker"));
        assertTrue(message, message.contains("output read so far (last 11 of 11 chars):\npipe-so-far"));

        assertFalse("process must be stopped", process.isAlive());
        assertTrue("descendant must be stopped", child.onExit().get(10, TimeUnit.SECONDS) != null);
        assertFalse(child.isAlive());
    }

    @Test(timeout = 60_000) public void sharedRedirectIsReportedOnceAndOnlyItsTail() throws Exception {
        Path log = temporary.newFile("log").toPath();
        String script = "i=0; while [ $i -lt 3000 ]; do echo filler-$i; i=$((i+1)); done; echo final-marker >&2; exec sleep 600";
        Process process = TestProcesses.builder("sh", "-c", script).redirectErrorStream(true)
            .redirectOutput(log.toFile()).start();
        while (!Files.readString(log).contains("final-marker")) {
            assertTrue("shell ended early", process.isAlive());
            Thread.sleep(20);
        }
        String message = assertThrows(AssertionError.class,
            () -> TestProcesses.awaitExit(process, Duration.ofMillis(200), null, null)).getMessage();
        assertTrue(message, message.startsWith("process timeout after 0.200 s: "));
        assertTrue(message, message.contains("stdout/stderr tail (" + log.toRealPath() + ", last 8192 of "));
        assertTrue(message, message.endsWith("final-marker\n"));
        assertFalse(message, message.contains("filler-0\n"));
        assertFalse(message, message.contains("\nstderr"));
        assertFalse(process.isAlive());
    }
}
