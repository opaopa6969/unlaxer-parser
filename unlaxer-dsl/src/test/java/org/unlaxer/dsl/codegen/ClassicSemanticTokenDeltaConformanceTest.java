package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import com.google.gson.*;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.Wire;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/** Grammar coloring and full/delta/range semantic tokens through real generated stdio servers (#1063). */
public class ClassicSemanticTokenDeltaConformanceTest {
    @Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = ClassicLspProtocolConformanceTest.ROOT;
    private static final String METHOD = "textDocument/semanticTokens/";
    private JsonObject fixture;
    private List<String> types;

    @Test public void generatedServersShareColoringAndDeltas() throws Exception {
        fixture = JsonParser.parseString(Files.readString(ROOT.resolve("docs/fixtures/classic-lsp/semantic-token-delta.json"))).getAsJsonObject();
        types = fixture.getAsJsonObject("legend").getAsJsonArray("tokenTypes").asList().stream().map(JsonElement::getAsString).toList();
        assertEquals(15, fixture.getAsJsonArray("coloring").size());
        assertEquals(7, fixture.getAsJsonArray("sessions").size());
        var grammars = new TreeMap<String, GrammarDecl>();
        for (var entry : fixture.getAsJsonObject("grammars").entrySet())
            grammars.put(entry.getKey(), UBNFMapper.parse(entry.getValue().getAsString()).grammars().get(0));

        var sources = new ArrayList<JavaFileObject>();
        for (var grammar : grammars.values())
            for (var generated : List.of(new ParserGenerator().generate(grammar), new LSPGenerator().generate(grammar), new LSPLauncherGenerator().generate(grammar)))
                sources.add(ClassicLspProtocolConformanceTest.source(generated.packageName() + "." + generated.className(), generated.source()));
        sources.add(ClassicLspProtocolConformanceTest.source("wire.ink.Main", resource("InkMain.java.txt")));
        Path classes = temporary.newFolder("java-classes").toPath();
        var errors = new StringWriter(); var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            boolean compiled = compiler.getTask(new PrintWriter(errors), manager, null,
                List.of("--release", "17", "-classpath", System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call();
            assertTrue(errors.toString(), compiled);
        }
        List<String> java = List.of(Path.of(System.getProperty("java.home"), "bin", "java").toString(), "-cp", classes + File.pathSeparator + System.getProperty("java.class.path"));
        exercise("java", with(java, "wire.ink.Main"), with(java, "wire.lexed.LexedLspLauncher"));
        if (!Boolean.getBoolean("rustConformance")) {
            System.out.println("[assumption] Rust semantic-token delta stdio cross-check requires -DrustConformance=true; Java oracle ran");
            return;
        }
        Path project = temporary.newFolder("rust-project").toPath();
        for (var entry : grammars.entrySet()) {
            Path module = project.resolve("src").resolve(entry.getKey().toLowerCase(Locale.ROOT)), output = project.resolve("native-" + entry.getKey());
            Files.createDirectories(module);
            Path grammarFile = Files.writeString(project.resolve(entry.getKey() + ".ubnf"), fixture.getAsJsonObject("grammars").get(entry.getKey()).getAsString());
            run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator", "--bin", "unlaxer", "--",
                "generate", "--target", "rust", "--grammar", grammarFile.toString(), "--output", output.toString(), "--lsp"));
            for (var file : new RustBackend().generateWithLsp(entry.getValue())) {
                assertEquals("Java/native artifact " + file.relativePath(), file.content(), Files.readString(output.resolve(file.relativePath())));
                Files.writeString(module.resolve(file.relativePath()), file.content());
            }
        }
        Files.writeString(project.resolve("Cargo.toml"), """
            [package]
            name="classic-lsp-semantic-token-fixture"
            version="0.1.0"
            edition="2021"
            [dependencies]
            unlaxer-runtime={path="%s"}
            unlaxer-lsp={path="%s"}
            """.formatted(ROOT.resolve("rust/unlaxer-runtime"), ROOT.resolve("rust/unlaxer-lsp")));
        Files.writeString(project.resolve("src/main.rs"), resource("main.rs.txt"));
        run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
        List<String> rust = List.of(ROOT.resolve("rust/target/debug/classic-lsp-semantic-token-fixture").toString());
        exercise("rust", with(rust, "Ink"), with(rust, "Lexed"));
    }

    private void exercise(String backend, List<String> ink, List<String> lexed) throws Exception {
        try (var wire = start(ink)) {
            for (String method : List.of("full", "full/delta", "range")) assertEquals(-32002, errorCode(wire, method, request("file:///early", "1")));
            initialize(wire);
            colors(wire, "Ink");
            for (var element : fixture.getAsJsonArray("sessions")) new Session(wire, element.getAsJsonObject()).run();
            editRandomly(wire);
            stop(wire);
        }
        try (var wire = start(lexed)) {
            initialize(wire);
            colors(wire, "Lexed");
            stop(wire);
        }
        System.out.println("Semantic token coloring/delta/range passed: " + backend + " (15 colorings, 7 sessions, 80 random edits)");
    }
    private Wire start(List<String> command) throws Exception {
        return new Wire(org.unlaxer.dsl.TestProcesses.builder(command).redirectError(temporary.newFile()).start());
    }
    private void initialize(Wire wire) throws Exception {
        var provider = wire.request("initialize", Map.of("capabilities", Map.of())).getAsJsonObject("capabilities").getAsJsonObject("semanticTokensProvider");
        assertEquals(fixture.get("legend"), provider.get("legend"));
        assertEquals(JsonParser.parseString("{\"delta\":true}"), provider.get("full"));
        assertTrue(provider.get("range").getAsBoolean());
        wire.notify("initialized", Map.of());
    }
    private void colors(Wire wire, String grammar) throws Exception {
        for (var element : fixture.getAsJsonArray("coloring")) {
            var row = element.getAsJsonObject();
            if (!row.get("grammar").getAsString().equals(grammar)) continue;
            String uri = "file:///coloring/" + row.get("id").getAsString();
            open(wire, uri, 1, row.get("text").getAsString());
            var result = wire.request(METHOD + "full", request(uri, null));
            assertEquals(row.get("id").getAsString(), row.get("tokens"), decode(integers(result.get("data"))));
            close(wire, uri);
        }
    }

    /** The fixture's steps on one document; resultIds are known by the names the fixture saved them under. */
    private final class Session {
        private final Wire wire; private final String id; private final JsonArray steps;
        private final Map<String, String> results = new HashMap<>();
        private final Map<String, List<Integer>> data = new HashMap<>();
        Session(Wire wire, JsonObject row) { this.wire = wire; id = row.get("id").getAsString(); steps = row.getAsJsonArray("steps"); }

        void run() throws Exception {
            var opened = new TreeSet<String>();
            for (int index = 0; index < steps.size(); index++) {
                var step = steps.get(index).getAsJsonObject();
                String uri = "file:///session/" + id + "/" + (step.has("uri") ? step.get("uri").getAsString() : "main😀"), label = id + " step " + index;
                String previous = step.has("previous") ? results.getOrDefault(step.get("previous").getAsString(), step.get("previous").getAsString()) : null;
                if (step.has("open")) { open(wire, uri, step.get("version").getAsInt(), step.get("open").getAsString()); opened.add(uri); }
                else if (step.has("change")) change(step, uri);
                else if (step.has("close")) { ClassicSemanticTokenDeltaConformanceTest.close(wire, uri); opened.remove(uri); }
                else if (step.has("configure")) wire.request("unlaxer/configure", Map.of("capabilities", Map.of()));
                else if (step.has("error")) {
                    String method = step.get("method").getAsString();
                    assertEquals(label, step.get("error").getAsInt(), errorCode(wire, method.equals("delta") ? "full/delta" : method, request(uri, previous)));
                } else if (step.has("range")) {
                    var params = request(uri, null); params.add("range", range(step.getAsJsonArray("range")));
                    var result = wire.request(METHOD + "range", params);
                    assertFalse(label, result.has("resultId"));
                    assertEquals(label, step.get("tokens"), decode(integers(result.get("data"))));
                } else if (step.has("full")) {
                    var result = wire.request(METHOD + "full", request(uri, null));
                    remember(label, step, result, integers(result.get("data")));
                } else {
                    var result = wire.request(METHOD + "full/delta", request(uri, previous));
                    assertEquals(label + result, step.has("edits"), result.has("edits"));
                    assertEquals(label + result, step.has("edits"), !result.has("data"));
                    List<Integer> tokens;
                    if (step.has("edits")) {
                        assertEquals(label, edits(step.getAsJsonArray("edits")), result.get("edits"));
                        tokens = apply(data.get(step.get("previous").getAsString()), result.getAsJsonArray("edits"));
                    } else tokens = integers(result.get("data"));
                    remember(label, step, result, tokens);
                }
            }
            for (String uri : opened) ClassicSemanticTokenDeltaConformanceTest.close(wire, uri);
        }
        private void change(JsonObject step, String uri) throws Exception {
            var changes = new JsonArray();
            for (var element : step.getAsJsonArray("change")) {
                var change = element.getAsJsonObject().deepCopy();
                if (change.has("range")) change.add("range", range(change.getAsJsonArray("range")));
                changes.add(change);
            }
            wire.notify("textDocument/didChange", Map.of("textDocument", Map.of("uri", uri, "version", step.get("version")), "contentChanges", changes));
            if (!step.has("rejected")) wire.notification("textDocument/publishDiagnostics");
        }
        private void remember(String label, JsonObject step, JsonObject result, List<Integer> tokens) {
            assertEquals(label, step.get(step.has("full") ? "full" : "delta"), decode(tokens));
            assertEquals(label, !step.has("unopened"), result.has("resultId"));
            if (step.has("unopened")) return;
            String resultId = result.get("resultId").getAsString();
            assertFalse(label + ": every result has its own id", results.containsValue(resultId));
            results.put(step.get("save").getAsString(), resultId);
            data.put(step.get("save").getAsString(), tokens);
        }
    }

    /** After every edit the applied delta equals a full result, and a range result equals the tokens it intersects. */
    private void editRandomly(Wire wire) throws Exception {
        var random = new Random(1063);
        var statements = List.of("let a = 1;", "let b='x😀';", "select -2.5 ;", "😀;", "[ any ]", "SELECT c;", "let long_name = 'two\nlines';", "let broken = ;");
        var lines = new ArrayList<String>(List.of("let a = 1;", "😀;"));
        String uri = "file:///random", twin = "file:///random-twin";
        open(wire, uri, 1, String.join("\r\n", lines));
        var initial = wire.request(METHOD + "full", request(uri, null));
        String previous = initial.get("resultId").getAsString();
        var tokens = integers(initial.get("data"));
        for (int round = 2; round < 82; round++) {
            int position = random.nextInt(lines.size() + 1);
            if (position < lines.size() && random.nextInt(3) > 0) lines.remove(position);
            if (random.nextInt(3) > 0) lines.add(Math.min(position, lines.size()), statements.get(random.nextInt(statements.size())));
            String text = String.join("\r\n", lines);
            wire.notify("textDocument/didChange", Map.of("textDocument", Map.of("uri", uri, "version", round), "contentChanges", List.of(Map.of("text", text))));
            wire.notification("textDocument/publishDiagnostics");
            var result = wire.request(METHOD + "full/delta", request(uri, previous));
            tokens = apply(tokens, result.getAsJsonArray("edits"));
            previous = result.get("resultId").getAsString();
            open(wire, twin, round, text);
            assertEquals(text, integers(wire.request(METHOD + "full", request(twin, null)).get("data")), tokens);
            close(wire, twin);
            assertEquals(text, text.contains("broken") || text.isEmpty(), tokens.isEmpty());

            int[] a = {random.nextInt(6), random.nextInt(20)}, b = {random.nextInt(6), random.nextInt(20)};
            int[] start = Arrays.compare(a, b) <= 0 ? a : b, end = start == a ? b : a;
            var expected = new JsonArray();
            for (var element : decode(tokens)) {
                var token = element.getAsJsonArray();
                int line = token.get(0).getAsInt(), from = token.get(1).getAsInt(), to = from + token.get(2).getAsInt();
                if (Arrays.compare(new int[] {line, from}, end) < 0 && Arrays.compare(new int[] {line, to}, start) > 0) expected.add(token);
            }
            var params = request(uri, null); params.add("range", range(JsonParser.parseString(Arrays.toString(new int[] {start[0], start[1], end[0], end[1]})).getAsJsonArray()));
            assertEquals(text + Arrays.toString(start) + Arrays.toString(end), expected, decode(integers(wire.request(METHOD + "range", params).get("data"))));
        }
        close(wire, uri);
    }

    private static void stop(Wire wire) throws Exception {
        wire.response("shutdown", null);
        for (String method : List.of("full", "full/delta", "range")) assertEquals(-32600, errorCode(wire, method, request("file:///late", "1")));
        wire.notify("exit", null);
        org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 20, TimeUnit.SECONDS, "exit stops without EOF");
        assertEquals(0, wire.process.exitValue());
    }
    private static int errorCode(Wire wire, String method, JsonObject params) throws Exception {
        if (method.equals("range")) params.add("range", range(JsonParser.parseString("[0,0,9,0]").getAsJsonArray()));
        var response = wire.response(METHOD + method, params);
        assertTrue(response.toString(), response.has("error"));
        return response.getAsJsonObject("error").get("code").getAsInt();
    }
    private static JsonObject request(String uri, String previous) {
        JsonObject params = new JsonObject(), document = new JsonObject();
        document.addProperty("uri", uri);
        params.add("textDocument", document);
        if (previous != null) params.addProperty("previousResultId", previous);
        return params;
    }
    private static JsonObject range(JsonArray row) {
        var range = new JsonObject();
        for (int index = 0; index < 2; index++) {
            var position = new JsonObject();
            position.add("line", row.get(index * 2)); position.add("character", row.get(index * 2 + 1));
            range.add(index == 0 ? "start" : "end", position);
        }
        return range;
    }
    /** Absolute {@code [line, character, length, type]} tokens. */
    private JsonArray decode(List<Integer> data) {
        var result = new JsonArray();
        int line = 0, character = 0;
        for (int index = 0; index < data.size(); index += 5) {
            line += data.get(index);
            character = data.get(index) == 0 ? character + data.get(index + 1) : data.get(index + 1);
            assertEquals(0, (int) data.get(index + 4));
            var token = new JsonArray();
            token.add(line); token.add(character); token.add(data.get(index + 2)); token.add(types.get(data.get(index + 3)));
            result.add(token);
        }
        return result;
    }
    private static List<Integer> integers(JsonElement array) { return array.getAsJsonArray().asList().stream().map(JsonElement::getAsInt).toList(); }
    private static JsonArray edits(JsonArray rows) {
        var result = new JsonArray();
        for (var element : rows) {
            var edit = new JsonObject(); var row = element.getAsJsonArray();
            edit.add("start", row.get(0)); edit.add("deleteCount", row.get(1)); edit.add("data", row.get(2));
            result.add(edit);
        }
        return result;
    }
    private static List<Integer> apply(List<Integer> base, JsonArray edits) {
        var result = new ArrayList<>(base);
        for (int index = edits.size(); --index >= 0;) {
            var edit = edits.get(index).getAsJsonObject(); int start = edit.get("start").getAsInt();
            result.subList(start, start + edit.get("deleteCount").getAsInt()).clear();
            result.addAll(start, integers(edit.get("data")));
        }
        return result;
    }
    private static List<String> with(List<String> command, String argument) { var result = new ArrayList<>(command); result.add(argument); return result; }
    private static void open(Wire wire, String uri, int version, String text) throws Exception {
        wire.notify("textDocument/didOpen", Map.of("textDocument", Map.of("uri", uri, "languageId", "ink", "version", version, "text", text)));
        wire.notification("textDocument/publishDiagnostics");
    }
    private static void close(Wire wire, String uri) throws Exception {
        wire.notify("textDocument/didClose", Map.of("textDocument", Map.of("uri", uri)));
        wire.notification("textDocument/publishDiagnostics");
    }
    private static String resource(String name) throws IOException {
        return Files.readString(Path.of("src/test/resources/classic-lsp-semantic-tokens", name));
    }
    private void run(List<String> command) throws Exception {
        var builder = org.unlaxer.dsl.TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true);
        builder.environment().put("CARGO_INCREMENTAL", "0"); builder.environment().put("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString());
        Path log = temporary.newFile().toPath(); builder.redirectOutput(log.toFile()); var process = builder.start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 300, TimeUnit.SECONDS, "command timeout: " + command); assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue()); }
        finally { if (process.isAlive()) process.destroyForcibly(); }
    }
}
