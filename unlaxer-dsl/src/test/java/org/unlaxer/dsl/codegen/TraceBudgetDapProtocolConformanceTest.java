package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;

import com.google.gson.*;
import java.io.File;
import java.io.StringWriter;
import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.*;
import org.unlaxer.context.ParseContext;
import org.unlaxer.dsl.TestProcesses;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.ClassicDapProtocolConformanceTest.Wire;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;

/**
 * #1076: custom token callbacks and the #866 trace budget, over generated Java, Java-host Rust and
 * native Rust. Java has no budget API: its real leaves, cursors and positions are the oracle of the
 * complete trace, and only Rust runs the n-1/n/n+1 budgets.
 */
public class TraceBudgetDapProtocolConformanceTest {
    @org.junit.Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final Path FIXTURE = ROOT.resolve("docs/fixtures/trace-budget-dap");
    private static final Path EVIDENCE = Path.of("target/trace-budget-dap-protocol.tsv");
    private static final String LIMIT = "token trace Limit";
    private final List<String> evidence = new ArrayList<>(List.of("backend\tfixture\tcheck\tbase\toffset\tresult"));
    private JsonArray cases;

    /** A budget of retained leaves and source UTF-8 bytes; null is the generated default. */
    private record Budget(String name, int leaves, int bytes, boolean fits) {}

    @Test public void customTraceBudgetsAgreeAcrossHostsWithoutPartialDisplay() throws Exception {
        Assume.assumeTrue("[assumption] trace budget DAP requires -DrustConformance=true", Boolean.getBoolean("rustConformance"));
        Files.deleteIfExists(EVIDENCE);
        cases = JsonParser.parseString(Files.readString(FIXTURE.resolve("cases.json"))).getAsJsonArray();
        assertEquals(23, cases.size());
        var grammar = UBNFMapper.parse(Files.readString(FIXTURE.resolve("grammar.ubnf"))).grammars().get(0);

        Path classes = compileJava(grammar);
        javaLeaves(classes);
        String classpath = classes + File.pathSeparator + System.getProperty("java.class.path");
        exercise(List.of(TestProcesses.javaExecutable(), "-cp", classpath, "wire.budget.JavaMain"), "java");

        var emitted = new RustBackend().generateWithProtocols(grammar, false, true);
        Path nativeOutput = temporary.newFolder().toPath();
        run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "--bin", "unlaxer", "--", "generate", "--target", "rust",
            "--grammar", FIXTURE.resolve("grammar.ubnf").toString(), "--output", nativeOutput.toString(), "--dap"));
        Path project = temporary.newFolder().toPath(), modules = Files.createDirectories(project.resolve("src/generated"));
        Files.writeString(project.resolve("Cargo.toml"), """
            [package]
            name = "trace-budget-dap-fixture"
            version = "0.1.0"
            edition = "2021"
            [dependencies]
            unlaxer-runtime = { path = "%s" }
            unlaxer-dap = { path = "%s" }
            serde_json = "1"
            """.formatted(ROOT.resolve("rust/unlaxer-runtime"), ROOT.resolve("rust/unlaxer-dap")));
        Files.copy(FIXTURE.resolve("Main.rs.txt"), project.resolve("src/main.rs"));
        for (String host : List.of("rust-java-host", "rust-native")) {
            for (var file : emitted) {
                String text = host.equals("rust-native") ? Files.readString(nativeOutput.resolve(file.relativePath())) : file.content();
                assertEquals("Java/native artifact " + file.relativePath(), file.content(), text);
                Files.writeString(modules.resolve(file.relativePath()), text);
            }
            run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
            String binary = ROOT.resolve("rust/target/debug/trace-budget-dap-fixture").toString();
            rustLeaves(binary, host);
            exercise(List.of(binary), host);
        }
        Files.createDirectories(EVIDENCE.getParent());
        Files.write(EVIDENCE, evidence);
    }

    /** The generated Java parser's real leaves, both cursors and leaf cursors. */
    private void javaLeaves(Path classes) throws Exception {
        try (var loader = new URLClassLoader(new URL[] {classes.toUri().toURL()}, getClass().getClassLoader())) {
            var parser = (Parser) loader.loadClass("wire.budget.BudgetInspectionParsers").getMethod("getRootParser").invoke(null);
            for (var element : cases) {
                var row = element.getAsJsonObject(); String name = text(row, "name");
                try (var context = new ParseContext(StringSource.createRootSource(text(row, "input")))) {
                    var cursors = new IdentityHashMap<Token, String>();
                    TokenTraceConformanceTest.observeLeafCursors(context, cursors);
                    observeCommittedCursors(context, cursors);
                    var parsed = parser.parse(context);
                    assertEquals(name, row.get("accepted").getAsBoolean(), parsed.isSucceeded());
                    assertEquals(name, row.get("consumed").getAsInt(), context.getConsumedPosition().value());
                    assertEquals(name, row.get("matched").getAsInt(), context.getMatchedPosition().value());
                    if (!parsed.isSucceeded()) { evidence.add("java\t" + name + "\tleaves\t\t\t0"); continue; }
                    var leaves = new ArrayList<String>();
                    TokenTraceConformanceTest.leaves(parsed.getRootToken(), leaves);
                    var expected = new ArrayList<String>(); var expectedCursors = new ArrayList<String>();
                    for (var step : row.getAsJsonArray("steps")) {
                        var s = step.getAsJsonArray();
                        expected.add(label(s, false) + ",consumed," + s.get(2) + "," + s.get(3) + ","
                            + TokenTraceConformanceTest.encode(s.get(1).getAsString()));
                        expectedCursors.add(s.get(8).getAsString());
                    }
                    assertEquals(name, expected, leaves);
                    assertEquals(name + " leaf cursors", String.join(";", expectedCursors),
                        TokenTraceConformanceTest.leafCursors(name, List.of(parsed.getRootToken()), cursors));
                    evidence.add("java\t" + name + "\tleaves\t\t\t" + leaves.size());
                }
            }
        }
    }

    /** A Choice returns the Parsed of the child it selected, so its own token is seen only where it is committed. */
    private static void observeCommittedCursors(ParseContext context, Map<Token, String> cursors) {
        context.addTransactionListener(Name.of("trace-commit"), new org.unlaxer.listener.TransactionListener() {
            @Override public void setLevel(org.unlaxer.listener.OutputLevel level) {}
            @Override public void onOpen(ParseContext c) {}
            @Override public void onBegin(ParseContext c, Parser p) {}
            @Override public void onCommit(ParseContext c, Parser p, TokenList tokens) {
                for (Token token : tokens) if (token.filteredChildren.isEmpty()) {
                    cursors.putIfAbsent(token, c.getConsumedPosition().value() + ":" + c.getMatchedPosition().value());
                }
            }
            @Override public void onRollback(ParseContext c, Parser p, TokenList tokens) {}
            @Override public void onClose(ParseContext c) {}
        });
    }

    /** Rust's complete trace equals the Java run; no budget changes the syntax result. */
    private void rustLeaves(String binary, String backend) throws Exception {
        var requests = new ArrayList<String>(); var labels = new ArrayList<Budget>(); var rows = new ArrayList<JsonObject>();
        for (var element : cases) {
            var row = element.getAsJsonObject();
            var budgets = new ArrayList<Budget>(budgets(row));
            budgets.add(0, new Budget("ample", 65536, 4 << 20, true));
            for (var budget : budgets) {
                var request = new JsonObject(); request.add("input", row.get("input"));
                request.addProperty("traceLeaves", budget.leaves()); request.addProperty("traceBytes", budget.bytes());
                requests.add(request.toString()); labels.add(budget); rows.add(row);
            }
        }
        Path stdin = temporary.newFile().toPath(), stdout = temporary.newFile().toPath(), stderr = temporary.newFile().toPath();
        Files.write(stdin, requests);
        var process = TestProcesses.builder(List.of(binary, "dump")).redirectInput(stdin.toFile())
            .redirectOutput(stdout.toFile()).redirectError(stderr.toFile()).start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 60, TimeUnit.SECONDS, "dump timeout"); assertEquals(Files.readString(stderr), 0, process.exitValue()); }
        finally { if (process.isAlive()) process.destroyForcibly(); }
        var results = Files.readAllLines(stdout); assertEquals(requests.size(), results.size());
        String syntax = null;
        for (int i = 0; i < results.size(); i++) {
            var row = rows.get(i); var budget = labels.get(i); var actual = JsonParser.parseString(results.get(i)).getAsJsonObject();
            String at = backend + " " + text(row, "name") + " " + budget;
            for (String key : List.of("accepted", "consumed", "matched")) assertEquals(at + " " + key, row.get(key), actual.get(key));
            if (budget.name().equals("ample")) syntax = text(actual, "syntax");
            else assertEquals(at, syntax, text(actual, "syntax"));
            String error = error(row, budget);
            if (!row.get("accepted").getAsBoolean()) {
                // Nothing is committed, so no speculative Limit survives either.
                assertEquals(at, new JsonArray(), actual.get("trace"));
            } else if (error != null) {
                assertTrue(at + " " + actual.get("trace"), text(actual, "trace").startsWith(error));
            } else {
                var expected = new JsonArray();
                for (var step : row.getAsJsonArray("steps")) {
                    var s = step.getAsJsonArray(); var leaf = new JsonObject();
                    leaf.addProperty("label", label(s, true)); leaf.addProperty("kind", "consumed");
                    leaf.add("start", s.get(2)); leaf.add("end", s.get(3)); leaf.add("text", s.get(1)); leaf.add("cursor", s.get(8));
                    expected.add(leaf);
                }
                assertEquals(at, expected, actual.get("trace"));
            }
            evidence.add(backend + "\t" + text(row, "name") + "\ttrace " + budget.name() + "\t\t\t" + (error == null ? "complete" : error));
        }
    }

    private void exercise(List<String> command, String backend) throws Exception {
        boolean rust = !backend.equals("java");
        try (var wire = new Wire(TestProcesses.builder(command).redirectError(temporary.newFile()).start())) {
            for (boolean base : List.of(true, false)) for (int offset : List.of(0, 7)) {
                wire.request("initialize", Map.of("adapterID", "budget", "linesStartAt1", base, "columnsStartAt1", base));
                for (var element : cases) {
                    var row = element.getAsJsonObject(); var budgets = new ArrayList<Budget>();
                    budgets.add(null);
                    if (rust) budgets.addAll(budgets(row));
                    for (var budget : budgets) {
                        // The oracle has steps for every accepted case; only Rust rejects undeclared callbacks.
                        String error = rust ? error(row, budget)
                            : row.get("accepted").getAsBoolean() ? null : text(row, "error");
                        String at = backend + " " + text(row, "name") + " " + budget + " base=" + base + " offset=" + offset;
                        session(wire, row, budget, error, base, offset, at);
                        evidence.add(backend + "\t" + text(row, "name") + "\tdap " + (budget == null ? "default" : budget.name())
                            + "\t" + base + "\t" + offset + "\t" + (error == null ? row.getAsJsonArray("steps").size() : error));
                    }
                }
                // A failed launch in the middle of a session neither keeps nor shows the previous trace.
                if (rust) {
                    var row = cases.get(0).getAsJsonObject(); var short1 = budgets(row).get(2);
                    assertFalse(short1.fits());
                    launch(wire, row, null, offset); assertEquals("entry", wire.event("stopped").get("reason").getAsString());
                    wire.request("next", Map.of("threadId", 1)); wire.event("stopped");
                    session(wire, row, short1, LIMIT, base, offset, backend + " relaunch to Limit");
                    session(wire, row, null, null, base, offset, backend + " relaunch to complete");
                }
            }
            wire.request("disconnect", Map.of());
        }
    }

    private Path launch(Wire wire, JsonObject row, Budget budget, int offset) throws Exception {
        Path program = temporary.newFile(UUID.randomUUID() + "😀.txt").toPath();
        Files.writeString(program, "outer\n".repeat(offset) + text(row, "input"));
        var arguments = new LinkedHashMap<String, Object>(Map.of("program", program.toString(), "stopOnEntry", true,
            "runtimeMode", "token", "lineOffset", offset, "sourceText", text(row, "input")));
        if (budget != null) { arguments.put("traceLeaves", budget.leaves()); arguments.put("traceBytes", budget.bytes()); }
        wire.request("launch", arguments); wire.event("initialized"); wire.request("configurationDone", Map.of());
        return program;
    }

    private void session(Wire wire, JsonObject row, Budget budget, String error, boolean base, int offset, String at) throws Exception {
        Path program = launch(wire, row, budget, offset);
        if (error != null) {
            var output = wire.event("output");
            assertEquals(at, "stderr", text(output, "category"));
            assertTrue(at + ": " + output, text(output, "output").startsWith(
                error.startsWith("token trace") ? "Token stepping unavailable: " + error : error));
            wire.event("terminated"); wire.event("exited");
            noStep(wire, at);
            return;
        }
        var steps = row.getAsJsonArray("steps");
        var first = wire.oneOf("stopped", "output");
        assertEquals(at + " " + first, "entry", first.getAsJsonObject("body").has("reason") ? text(first.getAsJsonObject("body"), "reason") : null);
        for (int i = 0; i < steps.size(); i++) {
            var expected = steps.get(i).getAsJsonArray(); String label = label(expected, !at.startsWith("java "));
            var frame = wire.request("stackTrace", Map.of("threadId", 1)).getAsJsonArray("stackFrames").get(0).getAsJsonObject();
            assertEquals(at, label + " (" + (i + 1) + "/" + steps.size() + ")", text(frame, "name"));
            assertEquals(at, program.toString(), text(frame.getAsJsonObject("source"), "path"));
            var keys = List.of("line", "column", "endLine", "endColumn");
            for (int k = 0; k < 4; k++) assertEquals(at + " " + i + " " + keys.get(k),
                expected.get(4 + k).getAsInt() + (k % 2 == 0 ? offset : 0) - (base ? 0 : 1), frame.get(keys.get(k)).getAsInt());
            var token = variables(wire).get(label);
            assertEquals(at, "\"" + expected.get(1).getAsString().strip() + "\"", text(token, "value"));
            assertEquals(at, "Token", text(token, "type"));
            wire.request("next", Map.of("threadId", 1));
            if (i + 1 < steps.size()) assertEquals(at, "step", wire.event("stopped").get("reason").getAsString());
        }
        assertEquals(at, "stdout", text(wire.event("output"), "category"));
        wire.event("terminated"); wire.event("exited");
        noStep(wire, at);
    }

    /** No frame, token or stop event is observable: not even one leaf of an incomplete trace. */
    private static void noStep(Wire wire, String at) throws Exception {
        assertTrue(at, wire.request("stackTrace", Map.of("threadId", 1)).getAsJsonArray("stackFrames").isEmpty());
        assertTrue(at, wire.request("scopes", Map.of("frameId", 0)).getAsJsonArray("scopes").isEmpty());
        assertEquals(at, Set.of("runtimeMode", "steppingMode"), variables(wire).keySet());
        for (String command : List.of("next", "continue")) DapFailureConformance.invalidRequest(wire.response(command, Map.of("threadId", 1)));
        assertTrue(at + " unexpected " + wire.pending, wire.pending.isEmpty());
    }

    private static Map<String, JsonObject> variables(Wire wire) throws Exception {
        var out = new HashMap<String, JsonObject>();
        for (var item : wire.request("variables", Map.of("variablesReference", 1)).getAsJsonArray("variables")) {
            out.put(text(item.getAsJsonObject(), "name"), item.getAsJsonObject());
        }
        return out;
    }

    /** {@code Java|Rust} where Java names a generated class; Rust names the base class (#1135). */
    private static String label(JsonArray step, boolean rust) {
        var names = step.get(0).getAsString().split("\\|");
        return names[rust ? names.length - 1 : 0];
    }

    /** n-1/n/n+1 around what the case requires; retained totals below that are conservative Limits. */
    private static List<Budget> budgets(JsonObject row) {
        if (!row.get("accepted").getAsBoolean()) return List.of(new Budget("zero", 0, 0, true));
        var required = row.getAsJsonArray("required"); var retained = row.getAsJsonArray("retained");
        int n = required.get(0).getAsInt(), b = required.get(1).getAsInt();
        var out = new ArrayList<>(List.of(new Budget("n", n, b, true), new Budget("n+1", n + 1, b + 1, true),
            new Budget("leaves n-1", n - 1, b, false), new Budget("bytes n-1", n, b - 1, false)));
        if (retained.get(0).getAsInt() < n) out.add(new Budget("retained leaves", retained.get(0).getAsInt(), b, false));
        if (retained.get(1).getAsInt() < b) out.add(new Budget("retained bytes", n, retained.get(1).getAsInt(), false));
        return out;
    }

    private static String error(JsonObject row, Budget budget) {
        if (row.has("error")) return text(row, "error");
        return budget == null || budget.fits() ? null : LIMIT;
    }

    private static String text(JsonObject row, String key) { return row.get(key).getAsString(); }

    private Path compileJava(org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl grammar) throws Exception {
        var sources = new ArrayList<JavaFileObject>();
        for (var file : List.of(new ParserGenerator().generate(grammar), new ASTGenerator().generate(grammar),
                new MapperGenerator().generate(grammar), new DAPGenerator().generate(grammar))) {
            sources.add(source(file.packageName() + "." + file.className(), file.source()));
        }
        sources.add(source("wire.budget.JavaMain", Files.readString(FIXTURE.resolve("JavaMain.java.txt"))));
        Path classes = temporary.newFolder().toPath(); var errors = new StringWriter();
        var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            boolean ok = compiler.getTask(errors, manager, null, List.of("--release", "17", "-classpath",
                System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call();
            assertTrue(errors.toString(), ok);
        }
        return classes;
    }

    private static JavaFileObject source(String name, String body) {
        return new SimpleJavaFileObject(URI.create("string:///" + name.replace('.', '/') + ".java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignore) { return body; }
        };
    }

    private void run(List<String> command) throws Exception {
        Path log = temporary.newFile().toPath();
        var builder = TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true).redirectOutput(log.toFile());
        builder.environment().put("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString());
        builder.environment().put("CARGO_INCREMENTAL", "0");
        var process = builder.start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, "timeout " + command); assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue()); }
        finally { if (process.isAlive()) process.destroyForcibly(); }
    }
}
