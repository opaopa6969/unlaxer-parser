import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

/**
 * Isolated, bounded correctness experiment, not a production facade (#1059).
 *
 * <p>The Java counterpart of {@code driver.rs}: the same arguments, engine selection, explicit
 * fallback, binding checks, limits and output lines, so {@code run.py} checks both drivers against
 * the same fixtures and requires identical results.
 */
public final class Driver {

    static final int OUTPUT_LIMIT = 65536;
    static final BigInteger USIZE_MAX = BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE);

    /** A driver result that is reported as {@code ERROR\t<attempts>\t<name>}. */
    static final class Failure extends Exception {
        private static final long serialVersionUID = 1L;
        final String name;

        Failure(String name) {
            super(name, null, false, false);
            this.name = name;
        }
    }

    record Request(Path source, String text, String grammar, String snapshot, long deadline, String oracle,
        int inputLimit) {}

    /** Test clock (#1176): a file holding elapsed milliseconds; unset means the monotonic clock. */
    static final String CLOCK = System.getenv("ENGINE_REUSE_TEST_CLOCK");
    static final BigInteger CLOCK_MAX = BigInteger.valueOf(1_000_000_000_000L);

    /** Nanoseconds on the monotonic clock, or on the test clock when {@code ENGINE_REUSE_TEST_CLOCK} is set. */
    static long now() throws Failure {
        if (CLOCK == null) {
            return System.nanoTime();
        }
        String text;
        try {
            text = Files.readString(Path.of(CLOCK), StandardCharsets.UTF_8);
        } catch (IOException | RuntimeException failure) {
            throw new Failure("CLOCK");
        }
        while (text.endsWith("\n")) {
            text = text.substring(0, text.length() - 1);
        }
        BigInteger milliseconds = unsigned(text);
        if (milliseconds == null || milliseconds.compareTo(CLOCK_MAX) > 0) {
            throw new Failure("CLOCK");
        }
        return milliseconds.longValueExact() * 1_000_000L;
    }

    static boolean expired(long deadline) throws Failure {
        return now() - deadline >= 0;
    }

    static String readBounded(Path path, int limit, String exceeded) throws Failure {
        if (false == Files.isRegularFile(path)) {
            if (Files.exists(path)) {
                throw new Failure("REGULAR_FILE_REQUIRED");
            }
            throw new Failure("IO");
        }
        byte[] bytes;
        try (InputStream input = Files.newInputStream(path)) {
            bytes = input.readNBytes(limit + 1);
        } catch (IOException failure) {
            throw new Failure("IO");
        }
        if (bytes.length > limit) {
            throw new Failure(exceeded);
        }
        try {
            return StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes))
                .toString();
        } catch (CharacterCodingException failure) {
            throw new Failure("UTF8");
        }
    }

    static boolean oversized(Path output) {
        try {
            return Files.size(output) > OUTPUT_LIMIT;
        } catch (IOException failure) {
            return true;
        }
    }

    /** Rust {@code Path::with_extension}: replaces the file name's last extension. */
    static Path withExtension(Path path, String extension) {
        String name = path.getFileName().toString();
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        return path.resolveSibling(stem + "." + extension);
    }

    /** Rust {@code str::lines}: splits at LF, drops one trailing CR per line and a final empty line. */
    static List<String> lines(String text) {
        List<String> lines = new ArrayList<>();
        int start = 0;
        while (start < text.length()) {
            int end = text.indexOf('\n', start);
            int next = end < 0 ? text.length() : end + 1;
            String line = text.substring(start, end < 0 ? text.length() : end);
            if (end >= 0 && line.endsWith("\r")) {
                line = line.substring(0, line.length() - 1);
            }
            lines.add(line);
            start = next;
        }
        return lines;
    }

    static void deleteQuietly(Path path) {
        try {
            Files.deleteIfExists(path);
        } catch (IOException ignored) {
            // The reply file is scratch output; a failed delete does not change the result.
        }
    }

    static String invoke(String executable, Request request, int[] attempts) throws Failure {
        if (expired(request.deadline())) {
            throw new Failure("DEADLINE");
        }
        if (false == readBounded(request.source(), request.inputLimit(), "INPUT_LIMIT").equals(request.text())) {
            throw new Failure("SNAPSHOT_MISMATCH");
        }
        Path output = withExtension(request.source(), "reply-" + (attempts[0] + 1));
        try {
            Files.newOutputStream(output).close();
        } catch (IOException failure) {
            throw new Failure("IO");
        }
        Process child;
        try {
            child = new ProcessBuilder(executable, request.source().toString(), request.grammar(), request.snapshot())
                .redirectOutput(output.toFile())
                .redirectError(ProcessBuilder.Redirect.DISCARD)
                .redirectInput(ProcessBuilder.Redirect.INHERIT)
                .start();
        } catch (IOException failure) {
            throw new Failure("ENGINE_START");
        }
        attempts[0]++;
        int status;
        while (true) {
            boolean oversized = oversized(output);
            String stop = oversized ? "OUTPUT_LIMIT" : null;
            if (stop == null) {
                try {
                    stop = expired(request.deadline()) ? "DEADLINE" : null;
                } catch (Failure failure) {
                    stop = failure.name;
                }
            }
            if (stop != null) {
                child.destroyForcibly();
                waitQuietly(child);
                deleteQuietly(output);
                throw new Failure(stop);
            }
            if (false == child.isAlive()) {
                status = child.exitValue();
                break;
            }
            try {
                Thread.sleep(1);
            } catch (InterruptedException failure) {
                child.destroyForcibly();
                waitQuietly(child);
                Thread.currentThread().interrupt();
                throw new Failure("ENGINE_WAIT");
            }
        }
        if (status != 0) {
            deleteQuietly(output);
            throw new Failure("ENGINE_ERROR");
        }
        if (expired(request.deadline())) {
            throw new Failure("DEADLINE");
        }
        if (false == readBounded(request.source(), request.inputLimit(), "INPUT_LIMIT").equals(request.text())) {
            throw new Failure("SNAPSHOT_MISMATCH");
        }
        if (oversized(output)) {
            throw new Failure("OUTPUT_LIMIT");
        }
        String response;
        try {
            response = readBounded(output, OUTPUT_LIMIT, "OUTPUT_LIMIT");
        } finally {
            deleteQuietly(output);
        }
        List<String> lines = lines(response);
        String binding = "SNAPSHOT\t" + request.grammar() + "\t" + request.snapshot() + "\t" + hex(request.text());
        if (lines.isEmpty() || false == lines.get(0).equals(binding)) {
            throw new Failure("BINDING_MISMATCH");
        }
        if (lines.size() < 2) {
            throw new Failure("PROTOCOL");
        }
        String body = lines.get(1);
        if (lines.size() > 2 || false == (body.startsWith("ACCEPT\t") || body.startsWith("REJECT\t"))) {
            throw new Failure("PROTOCOL");
        }
        return body;
    }

    static void waitQuietly(Process child) {
        boolean interrupted = false;
        while (true) {
            try {
                child.waitFor();
                break;
            } catch (InterruptedException failure) {
                interrupted = true;
            }
        }
        if (interrupted) {
            Thread.currentThread().interrupt();
        }
    }

    static void verify(String body, String oracle) throws Failure {
        if (oracle.startsWith("ACCEPT\t")) {
            if (false == body.equals(oracle)) {
                throw new Failure("AST_OR_ACCEPTANCE_MISMATCH");
            }
            return;
        }
        String[] expected = oracle.split("\t", -1);
        String[] actual = body.split("\t", -1);
        if (actual.length != 5 || expected.length != 2 || false == actual[0].equals(expected[0])
            || false == actual[1].equals(expected[1])) {
            throw new Failure("REJECTION_MISMATCH");
        }
    }

    static String hex(String text) {
        return HexFormat.of().formatHex(text.getBytes(StandardCharsets.UTF_8));
    }

    /** Rust {@code str::parse::<usize>}/{@code u64}: an optional {@code +}, then ASCII digits only. */
    static BigInteger unsigned(String text) {
        String digits = text.startsWith("+") ? text.substring(1) : text;
        if (digits.isEmpty() || false == digits.chars().allMatch(c -> c >= '0' && c <= '9')) {
            return null;
        }
        BigInteger value = new BigInteger(digits);
        return value.compareTo(USIZE_MAX) > 0 ? null : value;
    }

    static String run(String[] arguments, int[] attempts) throws Failure {
        BigInteger limit = unsigned(arguments[8]);
        BigInteger milliseconds = unsigned(arguments[7]);
        if (limit.compareTo(BigInteger.valueOf(4096)) > 0 || milliseconds.compareTo(BigInteger.valueOf(30000)) > 0) {
            throw new Failure("INVALID_LIMIT");
        }
        long deadline = now() + milliseconds.longValueExact() * 1_000_000L;
        int inputLimit = limit.intValueExact();
        Path source = Path.of(arguments[0]);
        String text = readBounded(source, inputLimit, "INPUT_LIMIT");
        String oracle = readBounded(Path.of(arguments[6]), OUTPUT_LIMIT, "ORACLE_LIMIT");
        int end = oracle.length();
        while (end > 0 && oracle.charAt(end - 1) == '\n') {
            end--;
        }
        Request request = new Request(source, text, arguments[1], arguments[2], deadline, oracle.substring(0, end),
            inputLimit);
        if (false == arguments[3].equals("PURE")) {
            String body = invoke(arguments[5], request, attempts);
            verify(body, request.oracle());
            return "RICH_ONCE\t" + body;
        }
        String lean = invoke(arguments[4], request, attempts);
        if (lean.startsWith("ACCEPT\t")) {
            verify(lean, request.oracle());
            return "LEAN\t" + lean;
        }
        verify(lean, request.oracle());
        String rich = invoke(arguments[5], request, attempts);
        if (rich.startsWith("ACCEPT\t")) {
            throw new Failure("LEAN_REJECT_RICH_ACCEPT");
        }
        verify(rich, request.oracle());
        return "RICH_FAILURE\t" + rich;
    }

    public static void main(String[] arguments) {
        if (arguments.length != 9) {
            System.err.println("Driver INPUT GRAMMAR_SHA SNAPSHOT PURE|UNKNOWN LEAN RICH ORACLE DEADLINE_MS INPUT_LIMIT");
            System.exit(2);
        }
        if (unsigned(arguments[8]) == null || unsigned(arguments[7]) == null) {
            System.err.println("invalid numeric argument: nonnegative DEADLINE_MS and INPUT_LIMIT required");
            System.exit(2);
        }
        int[] attempts = {0};
        String line;
        try {
            String body = run(arguments, attempts);
            line = "OK\t" + attempts[0] + "\t" + body;
        } catch (Failure failure) {
            line = "ERROR\t" + attempts[0] + "\t" + failure.name;
        }
        System.out.println(line);
    }
}
