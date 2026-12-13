package org.unlaxer.dsl;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.function.Supplier;

/**
 * Test-only process helpers.
 *
 * <p>Temporary directories (#1045): JVM system properties are not inherited by child JVMs.
 *
 * <p>Waiting for external processes (#1054): every wait for a cargo / rustc / javac / node /
 * python / generated CLI process to <em>finish</em> goes through {@link #awaitExit} or
 * {@link #waitFor}. The call site keeps its former fixed value as the base; the effective wait is
 * the base times {@value #DEFAULT_TIMEOUT_SCALE} (the former values were above the quiet-host
 * duration, so the default is at least three times the measured one). CI can override it with
 * {@code -Dunlaxer.test.processTimeoutScale=<factor>} or, as #1034 / #1044 did, with an absolute
 * {@code -Dunlaxer.conformance.processTimeoutSeconds=<seconds>}. A timeout names the command and
 * the tails of its stdout / stderr, then stops the process and its descendants.
 *
 * <p>unlaxer-common and ubnf-vscode use this file through symlinks (their tests cannot see these
 * classes); {@code scripts/tests/test_process_waits.py} checks the links and the remaining raw waits.
 */
public final class TestProcesses {
    private TestProcesses() {}

    /** The JVM running this test; children keep using it unless a CI temp directory is requested. */
    public static String javaExecutable() {
        return Path.of(System.getProperty("java.home"), "bin", "java").toString();
    }

    /**
     * A launcher path for native fixtures that accept only an executable. Without
     * {@code unlaxer.test.tmpdir} this is the running JDK's own {@code java}, so local runs keep
     * their default; with it, the CI wrapper adds {@code java.io.tmpdir} and still runs this JDK
     * through {@code UNLAXER_TEST_JAVA} set by {@link #builder}.
     */
    public static String javaLauncher(Path repository) {
        if (System.getProperty("unlaxer.test.tmpdir") == null) return javaExecutable();
        return repository.resolve("scripts/ci/java-tmpdir/bin/java").toAbsolutePath().normalize().toString();
    }

    public static ProcessBuilder builder(String... command) {
        return builder(List.of(command));
    }

    public static ProcessBuilder builder(List<String> command) {
        var args = new ArrayList<>(command);
        String temporary = System.getProperty("unlaxer.test.tmpdir");
        if (temporary != null && !args.isEmpty()) {
            String executable = Path.of(args.get(0)).getFileName().toString();
            if (executable.equals("java") || executable.equals("java.exe")) {
                args.add(1, "-Djava.io.tmpdir=" + temporary);
            } else if (executable.equals("javac") || executable.equals("javac.exe")) {
                args.add(1, "-J-Djava.io.tmpdir=" + temporary);
            }
        }
        var builder = new ProcessBuilder(args);
        if (temporary != null) {
            builder.environment().put("TMPDIR", temporary);
            builder.environment().put("UNLAXER_TEST_JAVA", javaExecutable());
        }
        return builder;
    }

    /** Absolute wait in seconds for every external process wait (#1034 / #1044 name). */
    public static final String TIMEOUT_SECONDS_PROPERTY = "unlaxer.conformance.processTimeoutSeconds";
    /** Multiplier for each call site's base wait. */
    public static final String TIMEOUT_SCALE_PROPERTY = "unlaxer.test.processTimeoutScale";
    public static final long DEFAULT_TIMEOUT_SCALE = 3;
    private static final int TAIL_BYTES = 8192;

    /** The effective wait for a call site whose former fixed wait was {@code base unit}. */
    public static Duration processTimeout(long base, TimeUnit unit) {
        if (base <= 0) throw new IllegalArgumentException("base wait must be positive: " + base);
        String absolute = System.getProperty(TIMEOUT_SECONDS_PROPERTY);
        if (absolute != null && !absolute.isBlank()) {
            long seconds;
            try { seconds = Long.parseLong(absolute.trim()); }
            catch (NumberFormatException e) { seconds = 0; }
            if (seconds <= 0)
                throw new IllegalArgumentException(TIMEOUT_SECONDS_PROPERTY + " must be a positive integer: " + absolute);
            return Duration.ofSeconds(seconds);
        }
        String text = System.getProperty(TIMEOUT_SCALE_PROPERTY);
        double scale = DEFAULT_TIMEOUT_SCALE;
        if (text != null && !text.isBlank()) {
            try { scale = Double.parseDouble(text.trim()); }
            catch (NumberFormatException e) { scale = Double.NaN; }
            if (!(scale > 0) || Double.isInfinite(scale))
                throw new IllegalArgumentException(TIMEOUT_SCALE_PROPERTY + " must be a positive number: " + text);
        }
        double nanos = Math.ceil(unit.toNanos(base) * scale);
        return Duration.ofNanos(nanos >= Long.MAX_VALUE ? Long.MAX_VALUE : (long) nanos);
    }

    /**
     * Waits the scaled time for {@code process} to finish; a drop-in for
     * {@code process.waitFor(base, unit)} where the caller handles the timeout itself.
     */
    public static boolean waitFor(Process process, long base, TimeUnit unit) throws InterruptedException {
        return process.waitFor(processTimeout(base, unit).toNanos(), TimeUnit.NANOSECONDS);
    }

    /** Waits the scaled time for {@code process} to finish, or fails (see {@link #awaitExit(Process, Duration, String, Supplier)}). */
    public static void awaitExit(Process process, long base, TimeUnit unit) throws InterruptedException {
        awaitExit(process, processTimeout(base, unit), null, null);
    }

    public static void awaitExit(Process process, long base, TimeUnit unit, String message) throws InterruptedException {
        awaitExit(process, processTimeout(base, unit), message, null);
    }

    /** As above; {@code output} supplies what the caller has read from pipes so far. */
    public static void awaitExit(Process process, long base, TimeUnit unit, String message, Supplier<String> output)
            throws InterruptedException {
        awaitExit(process, processTimeout(base, unit), message, output);
    }

    /**
     * Fails with the command, the tails of stdout / stderr (files the process writes, or
     * {@code output}) and the override properties when {@code process} is still running after
     * {@code timeout}; the process and its descendants are stopped first.
     */
    public static void awaitExit(Process process, Duration timeout, String message, Supplier<String> output)
            throws InterruptedException {
        if (process.waitFor(timeout.toNanos(), TimeUnit.NANOSECONDS)) return;
        // Read the command and the redirected files while /proc still has them.
        var report = new StringBuilder();
        if (message != null) report.append(message).append('\n');
        report.append("process timeout after ").append(seconds(timeout)).append(" s: ").append(commandLine(process))
            .append("\nOverride with -D").append(TIMEOUT_SCALE_PROPERTY).append("=<factor> (default ")
            .append(DEFAULT_TIMEOUT_SCALE).append(") or -D").append(TIMEOUT_SECONDS_PROPERTY).append("=<seconds>");
        Path stdout = descriptor(process, 1), stderr = descriptor(process, 2);
        if (stdout != null && stdout.equals(stderr)) report.append(tail(process, 1, stdout, "stdout/stderr"));
        else report.append(tail(process, 1, stdout, "stdout")).append(tail(process, 2, stderr, "stderr"));
        if (output != null) {
            String text;
            try { text = String.valueOf(output.get()); } catch (RuntimeException e) { text = "(output unavailable: " + e + ")"; }
            report.append("\noutput read so far (last ").append(Math.min(text.length(), TAIL_BYTES)).append(" of ")
                .append(text.length()).append(" chars):\n").append(text.substring(Math.max(0, text.length() - TAIL_BYTES)));
        }
        destroyTree(process);
        throw new AssertionError(report.toString());
    }

    /** Stops {@code process} and every descendant, then waits briefly for them to be reaped. */
    public static void destroyTree(Process process) throws InterruptedException {
        List<ProcessHandle> descendants = process.descendants().toList();
        process.destroyForcibly();
        descendants.forEach(ProcessHandle::destroyForcibly);
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        process.waitFor(10, TimeUnit.SECONDS);
        for (ProcessHandle child : descendants) {
            long remaining = deadline - System.nanoTime();
            if (remaining <= 0) break;
            try { child.onExit().get(remaining, TimeUnit.NANOSECONDS); }
            catch (java.util.concurrent.ExecutionException | java.util.concurrent.TimeoutException ignored) { /* reported by isAlive */ }
        }
    }

    private static String seconds(Duration timeout) {
        return timeout.toMillis() % 1000 == 0 ? Long.toString(timeout.toSeconds()) : String.format(java.util.Locale.ROOT, "%.3f", timeout.toMillis() / 1000.0);
    }

    private static String commandLine(Process process) {
        Path cmdline = Path.of("/proc", Long.toString(process.pid()), "cmdline");
        try {
            byte[] bytes = Files.readAllBytes(cmdline);
            if (bytes.length > 0) {
                var parts = new ArrayList<String>();
                int start = 0;
                for (int i = 0; i <= bytes.length; i++) {
                    if (i == bytes.length || bytes[i] == 0) {
                        if (i > start) parts.add(new String(bytes, start, i - start, StandardCharsets.UTF_8));
                        start = i + 1;
                    }
                }
                return parts.toString();
            }
        } catch (IOException | RuntimeException ignored) { /* fall back to ProcessHandle */ }
        return process.info().commandLine().orElse("pid " + process.pid());
    }

    private static Path descriptor(Process process, int fd) {
        try { return Files.readSymbolicLink(Path.of("/proc", Long.toString(process.pid()), "fd", Integer.toString(fd))); }
        catch (IOException | RuntimeException e) { return null; }
    }

    /** The last bytes of a regular file the process writes on {@code fd}; pipes are left to the caller. */
    private static String tail(Process process, int fd, Path target, String name) {
        if (target == null) return "\n" + name + ": (fd " + fd + " of pid " + process.pid() + " is not inspectable)";
        if (!target.isAbsolute() || !Files.isRegularFile(target))
            return "\n" + name + ": " + target + " (not a file; see the caller's output)";
        try (var channel = Files.newByteChannel(target)) {
            long size = channel.size();
            channel.position(Math.max(0, size - TAIL_BYTES));
            ByteBuffer buffer = ByteBuffer.allocate((int) Math.min(size, TAIL_BYTES));
            while (buffer.hasRemaining() && channel.read(buffer) != -1) { /* read the snapshot */ }
            buffer.flip();
            return "\n" + name + " tail (" + target + ", last " + buffer.remaining() + " of " + size + " bytes):\n"
                + StandardCharsets.UTF_8.decode(buffer);
        } catch (IOException e) {
            return "\n" + name + ": " + target + " (unreadable: " + e + ")";
        }
    }
}
