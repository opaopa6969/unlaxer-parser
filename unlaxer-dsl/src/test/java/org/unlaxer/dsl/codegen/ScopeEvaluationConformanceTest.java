package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.context.ParseContext;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.dsl.runtime.Environment;
import org.unlaxer.dsl.runtime.ScopeTree;
import org.unlaxer.mapper.RecoveredAst;
import org.unlaxer.parser.Parser;

/**
 * One grammar with scope annotations, from the committed parse to evaluation, completion,
 * definition and debugger variables. Expectations: spec-corpus/scopes/corpus.json (#1067).
 */
public class ScopeEvaluationConformanceTest {
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final String PACKAGE = "org.example.scopes";
    private static final Gson JSON = new GsonBuilder().serializeNulls().create();
    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    @Test public void scopesReachEvaluationAndEditorsInBothLanguages() throws Exception {
        assumeTrue("enable with -DrustConformance=true (requires rustc/cargo)", Boolean.getBoolean("rustConformance"));
        var corpus = JsonParser.parseString(Files.readString(ROOT.resolve("spec-corpus/scopes/corpus.json"))).getAsJsonObject();
        var report = new ArrayList<>(List.of("grammar\tcase\tbackend\tscopes\tast\toutput"));
        for (var element : corpus.getAsJsonArray("fixtures")) {
            var fixture = element.getAsJsonObject();
            boolean language = fixture.get("grammar").getAsString().equals("scopes.ubnf");
            Path file = ROOT.resolve("spec-corpus/scopes").resolve(fixture.get("grammar").getAsString());
            GrammarDecl grammar = UBNFMapper.parse(Files.readString(file)).grammars().get(0);
            GrammarValidator.validateOrThrow(grammar);
            Path executable = rust(file, grammar, language);
            Path classes = java(grammar, language);
            var cases = fixture.getAsJsonArray("cases").asList().stream().map(JsonElement::getAsJsonObject).toList();
            var expectedRows = cases.stream().map(this::expected).toList();
            var rust = run(List.of(executable.toString(), "probe"), String.join("\n", cases.stream()
                .map(row -> HexFormat.of().formatHex(row.get("input").getAsString().getBytes(StandardCharsets.UTF_8))).toList()) + "\n").lines().toList();
            assertEquals(cases.size(), rust.size());
            try (var loader = new URLClassLoader(new URL[]{classes.toUri().toURL()}, getClass().getClassLoader())) {
                var parsers = loader.loadClass(PACKAGE + "." + grammar.name() + "Parsers");
                var mapper = loader.loadClass(PACKAGE + "." + grammar.name() + "Mapper");
                for (int i = 0; i < cases.size(); i++) {
                    var row = cases.get(i);
                    String id = grammar.name() + "/" + row.get("id").getAsString();
                    var actual = JsonParser.parseString(rust.get(i)).getAsJsonObject();
                    var javaAst = new JsonObject[1];
                    var java = probe(parsers, mapper, row, javaAst);
                    assertEquals(id + " Java", expectedRows.get(i), java);
                    var rustAst = actual.remove("ast");
                    if (!row.has("visible")) fail(id + " checks no offset");
                    assertEquals(id + " Rust", select(expectedRows.get(i), row), select(actual, row));
                    assertEquals(id + " typed AST", javaAst[0] == null ? JsonNull.INSTANCE : javaAst[0], rustAst);
                    if (row.has("ast")) assertEquals(id + " AST fields and positions", row.get("ast"), rustAst);
                    for (var side : List.of(Map.entry("java", java), Map.entry("rust", actual))) {
                        report.add(grammar.name() + "\t" + row.get("id").getAsString() + "\t" + side.getKey() + "\t"
                            + side.getValue().get("scopes") + "\t" + rustAst + "\t" + side.getValue().get("output"));
                    }
                }
            }
            if (language) {
                var classpath = classes + File.pathSeparator + System.getProperty("java.class.path");
                var javaCommand = List.of(Path.of(System.getProperty("java.home"), "bin", "java").toString(), "-cp", classpath, PACKAGE + ".Main");
                editor(append(javaCommand, "lsp"), cases, "java");
                editor(List.of(executable.toString(), "lsp"), cases, "rust");
                debugger(append(javaCommand, "dap"), cases, "java");
                debugger(List.of(executable.toString(), "dap"), cases, "rust");
            }
        }
        Files.createDirectories(Path.of("target"));
        Files.write(Path.of("target/scope-evaluation.tsv"), report, StandardCharsets.UTF_8);
    }

    /** What a probe must print for a case; offsets are code points and scopes are named by their text. */
    private JsonObject expected(JsonObject row) {
        var result = new JsonObject();
        for (String name : List.of("accepted", "scopes", "bindings", "references", "unbound", "recovered", "output")) {
            if (row.has(name)) result.add(name, row.get(name));
        }
        result.add("visible", row.get("visible"));
        result.add("definitions", row.get("definitions"));
        return result;
    }

    /** The Rust probe answers every offset; keep the ones the case asks for. */
    private JsonObject select(JsonObject probe, JsonObject row) {
        var result = probe.deepCopy();
        for (var question : List.of(Map.entry("visible", "bindings"), Map.entry("definitions", "binding"))) {
            var asked = new JsonArray();
            for (var item : row.getAsJsonArray(question.getKey())) {
                var at = item.getAsJsonObject().get("at");
                for (var answer : probe.getAsJsonArray(question.getKey())) {
                    if (answer.getAsJsonObject().get("at").equals(at)) asked.add(answer);
                }
            }
            result.add(question.getKey(), asked);
        }
        return result;
    }

    // ---- Java probe -------------------------------------------------------------------------

    private JsonObject probe(Class<?> parsers, Class<?> mapper, JsonObject row, JsonObject[] ast) throws Exception {
        String source = row.get("input").getAsString();
        int length = source.codePointCount(0, source.length());
        var result = new JsonObject();
        ScopeTree scopes = null;
        Token root;
        try (var context = new ParseContext(StringSource.createRootSource(source))) {
            Parsed parsed = ((Parser) parsers.getMethod("getRootParser").invoke(null)).parse(context);
            boolean accepted = parsed.isSucceeded() && parsed.getConsumed().source.codePointLength().value() == length;
            root = parsed.getConsumed();
            result.addProperty("accepted", accepted);
            if (accepted) scopes = (ScopeTree) parsers.getMethod("scopeTree", Token.class).invoke(null, root);
        }
        if (scopes != null) {
            var found = new JsonArray();
            for (var scope : scopes.scopes().subList(1, scopes.scopes().size())) {
                var item = new JsonObject();
                item.addProperty("parent", scope.parent().getAsInt());
                item.addProperty("mode", scope.mode().orElseThrow().name().toLowerCase(Locale.ROOT));
                item.addProperty("rule", scope.owner().orElseThrow().rule());
                var span = scope.owner().get().span();
                item.addProperty("text", source.substring(source.offsetByCodePoints(0, span.start()), source.offsetByCodePoints(0, span.end())).trim());
                found.add(item);
            }
            result.add("scopes", found);
            var bindings = new JsonArray();
            for (var binding : scopes.bindings()) {
                var item = named(binding.name(), binding.span());
                item.addProperty("scope", binding.scope());
                item.addProperty("rule", binding.owner().rule());
                bindings.add(item);
                assertTrue(scopes.declaredBy(binding.owner().rule(), binding.owner().span().start(), binding.owner().span().end()).contains(binding));
            }
            result.add("bindings", bindings);
            var references = new JsonArray();
            for (var reference : scopes.references()) {
                var item = named(reference.name(), reference.span());
                item.addProperty("scope", reference.scope());
                item.add("binding", reference.binding().isPresent() ? new JsonPrimitive(reference.binding().getAsInt()) : JsonNull.INSTANCE);
                item.addProperty("rule", reference.owner().rule());
                references.add(item);
                assertTrue(scopes.referencedBy(reference.owner().rule(), reference.owner().span().start(), reference.owner().span().end()).contains(reference));
            }
            result.add("references", references);
            var unbound = new JsonArray();
            scopes.unbound().forEach(reference -> unbound.add(reference.name()));
            result.add("unbound", unbound);
        }
        var visible = new JsonArray();
        for (var question : row.getAsJsonArray("visible")) {
            int at = question.getAsJsonObject().get("at").getAsInt();
            var item = new JsonObject();
            item.addProperty("at", at);
            var indexes = new JsonArray();
            if (scopes != null) for (var binding : scopes.visibleAt(at)) indexes.add(scopes.bindings().indexOf(binding));
            item.add("bindings", indexes);
            visible.add(item);
        }
        result.add("visible", visible);
        var definitions = new JsonArray();
        for (var question : row.getAsJsonArray("definitions")) {
            int at = question.getAsJsonObject().get("at").getAsInt();
            var item = new JsonObject();
            item.addProperty("at", at);
            var binding = scopes == null ? Optional.<ScopeTree.Binding>empty() : scopes.bindingAt(at);
            item.add("binding", binding.isPresent() ? new JsonPrimitive(scopes.bindings().indexOf(binding.get())) : JsonNull.INSTANCE);
            definitions.add(item);
        }
        result.add("definitions", definitions);
        if (row.has("recovered")) {
            var recovered = (RecoveredAst<?>) mapper.getMethod("mapRecoveredToken", Token.class).invoke(null, root);
            result.addProperty("recovered", !recovered.diagnostics().isEmpty());
        }
        if (scopes != null && !(row.has("recovered") && row.get("recovered").getAsBoolean())) {
            var scoped = (ScopeTree.Scoped<?>) mapper.getMethod("mapParsedTokenWithScopes", Token.class).invoke(null, root);
            assertEquals(scopes.bindings(), scoped.scopes().bindings());
            assertEquals(scopes.references(), scoped.scopes().references());
            // The snapshot and the AST outlive the parse and later mappings.
            mapper.getMethod("diagnose", String.class).invoke(null, "");
            Object mapped = scoped.ast();
            Object node = mapped.getClass().getMethod("ast").invoke(mapped);
            ast[0] = canonical(node, mapped);
            if (row.has("output")) {
                var output = new JsonArray();
                var evaluator = new Evaluator(mapped, scoped.scopes(), output);
                try { evaluator.run(node, new Environment<>()); }
                catch (Environment.UnboundException failure) { output.add(failure.getMessage()); }
                result.add("output", output);
            }
        }
        return result;
    }

    private static JsonObject named(String name, ScopeTree.Span span) {
        var item = new JsonObject();
        item.addProperty("name", name);
        var range = new JsonArray();
        range.add(span.start());
        range.add(span.end());
        item.add("span", range);
        return item;
    }

    private static int[] span(Object mapped, Object node) throws Exception {
        return (int[]) ((Optional<?>) mapped.getClass().getMethod("sourceSpanOf", Object.class).invoke(mapped, node)).orElseThrow();
    }

    private JsonObject canonical(Object node, Object mapped) throws Exception {
        var result = new JsonObject();
        result.addProperty("type", node.getClass().getSimpleName());
        var position = new JsonArray();
        for (int offset : span(mapped, node)) position.add(offset);
        result.add("span", position);
        var fields = new JsonObject();
        for (var component : node.getClass().getRecordComponents()) fields.add(component.getName(), value(component.getAccessor().invoke(node), mapped));
        result.add("fields", fields);
        return result;
    }

    private JsonElement value(Object value, Object mapped) throws Exception {
        if (value == null) return JsonNull.INSTANCE;
        if (value instanceof String text) return new JsonPrimitive(text);
        if (value instanceof Number number) return new JsonPrimitive(number);
        if (value instanceof Optional<?> optional) return value(optional.orElse(null), mapped);
        if (value instanceof List<?> list) {
            var result = new JsonArray();
            for (Object item : list) result.add(value(item, mapped));
            return result;
        }
        return canonical(value, mapped);
    }

    /** Values are Integer or Closure; the scope mode of a function comes from the snapshot. */
    private record Evaluator(Object mapped, ScopeTree scopes, JsonArray output) {
        void run(Object node, Environment<Object> environment) throws Exception {
            switch (node.getClass().getSimpleName()) {
                case "Program" -> { for (Object child : (List<?>) field(node, "statements")) run(child, environment); }
                case "Block" -> {
                    var inner = environment.child();
                    for (Object child : (List<?>) field(node, "statements")) run(child, inner);
                }
                case "LetIn" -> { run(field(node, "let"), environment); run(field(node, "body"), environment); }
                case "Let" -> run(field(node, "let"), environment);
                case "Decl" -> environment.define((String) field(node, "name"), evaluate(field(node, "value"), environment));
                case "Assign" -> environment.assign((String) field(node, "name"), evaluate(field(node, "value"), environment));
                case "Print" -> output.add(String.valueOf(evaluate(field(node, "value"), environment)));
                default -> throw new AssertionError(node);
            }
        }
        Object evaluate(Object node, Environment<Object> environment) throws Exception {
            return switch (node.getClass().getSimpleName()) {
                case "Num" -> field(node, "text");
                case "Name" -> environment.get((String) field(node, "name"));
                case "Add" -> {
                    Object left = evaluate(field(node, "left"), environment);
                    var right = (Optional<?>) field(node, "right");
                    yield right.isEmpty() ? left : (Object) ((Integer) left + (Integer) evaluate(right.get(), environment));
                }
                case "Fn", "Dyn" -> {
                    int[] span = span(mapped, node);
                    int scope = scopes.openedBy(node.getClass().getSimpleName(), span[0], span[1]).orElseThrow();
                    yield environment.close(scopes.scopes().get(scope).mode().orElseThrow(), node);
                }
                case "Call" -> {
                    var closure = (Environment.Closure<?, ?>) evaluate(field(node, "callee"), environment);
                    Object argument = evaluate(field(node, "argument"), environment);
                    yield call(closure, argument, environment);
                }
                default -> throw new AssertionError(node);
            };
        }
        @SuppressWarnings("unchecked")
        private Object call(Environment.Closure<?, ?> closure, Object argument, Environment<Object> caller) throws Exception {
            var frame = ((Environment.Closure<Object, Object>) closure).frame(caller);
            frame.define((String) field(field(closure.code(), "param"), "name"), argument);
            return evaluate(field(closure.code(), "body"), frame);
        }
        private static Object field(Object node, String name) throws Exception {
            return node.getClass().getMethod(name).invoke(node);
        }
    }

    // ---- editor protocols --------------------------------------------------------------------

    /** Completion offers the visible names and definition finds the declaration, through real stdio frames. */
    private void editor(List<String> command, List<JsonObject> cases, String backend) throws Exception {
        try (var wire = new ClassicLspProtocolConformanceTest.Wire(org.unlaxer.dsl.TestProcesses.builder(command)
                .redirectError(temporary.newFile()).start())) {
            var capabilities = wire.request("initialize", Map.of("capabilities", Map.of())).getAsJsonObject("capabilities");
            assertTrue(backend, capabilities.get("definitionProvider").getAsBoolean());
            wire.notify("initialized", Map.of());
            int version = 0;
            for (var row : cases) {
                String id = backend + " LSP " + row.get("id").getAsString(), source = row.get("input").getAsString(), uri = "file:///" + ++version;
                var document = new org.unlaxer.source.DocumentSnapshot(uri, version, source);
                wire.notify("textDocument/didOpen", Map.of("textDocument", Map.of("uri", uri, "languageId", "scopes", "version", version, "text", source)));
                var diagnostics = wire.notification("textDocument/publishDiagnostics").getAsJsonArray("diagnostics");
                assertEquals(id + " an unbound name is not a syntax error", row.get("accepted").getAsBoolean(), diagnostics.isEmpty());
                for (var question : row.getAsJsonArray("visible")) {
                    var names = new ArrayList<String>();
                    for (var index : question.getAsJsonObject().getAsJsonArray("bindings")) names.add(binding(row, index).get("name").getAsString());
                    var offered = wire.requestArray("textDocument/completion", at(document, question)).asList().stream().map(JsonElement::getAsJsonObject)
                        .filter(item -> item.get("kind").getAsInt() == 6).map(item -> item.get("label").getAsString()).toList();
                    assertEquals(id + " completion " + question, names, offered);
                }
                for (var question : row.getAsJsonArray("definitions")) {
                    var found = wire.requestArray("textDocument/definition", at(document, question));
                    var target = question.getAsJsonObject().get("binding");
                    if (target.isJsonNull()) { assertEquals(id + " definition " + question, 0, found.size()); continue; }
                    assertEquals(id + " definition " + question, 1, found.size());
                    var location = found.get(0).getAsJsonObject();
                    var span = binding(row, target).getAsJsonArray("span");
                    assertEquals(id, uri, location.get("uri").getAsString());
                    assertEquals(id, position(document, span.get(0).getAsInt()), location.getAsJsonObject("range").get("start"));
                    assertEquals(id, position(document, span.get(1).getAsInt()), location.getAsJsonObject("range").get("end"));
                }
                wire.notify("textDocument/didClose", Map.of("textDocument", Map.of("uri", uri)));
                wire.notification("textDocument/publishDiagnostics");
            }
        }
    }

    /** The debugger shows the bindings in force where each AST step starts, beside its own variables. */
    private void debugger(List<String> command, List<JsonObject> cases, String backend) throws Exception {
        int stopped = 0;
        for (var row : cases) {
            if (!row.has("debug")) continue;
            for (int offset : List.of(0, 3)) try (var wire = new ClassicDapProtocolConformanceTest.Wire(
                    org.unlaxer.dsl.TestProcesses.builder(command).redirectError(temporary.newFile()).start())) {
                String id = backend + " DAP " + row.get("id").getAsString(), source = row.get("input").getAsString();
                var document = new org.unlaxer.source.DocumentSnapshot("file:///debug", 0, source);
                Path program = temporary.newFile().toPath();
                Files.writeString(program, source);
                boolean one = offset == 0;
                wire.request("initialize", Map.of("adapterID", "scopes", "linesStartAt1", one, "columnsStartAt1", one));
                wire.request("launch", Map.of("program", program.toString(), "runtimeMode", "ast", "stopOnEntry", true, "lineOffset", offset));
                wire.event("initialized");
                wire.request("configurationDone", Map.of());
                for (var element : row.getAsJsonArray("debug")) {
                    var step = element.getAsJsonObject();
                    wire.event("stopped");
                    var frame = wire.request("stackTrace", Map.of("threadId", 1)).getAsJsonArray("stackFrames").get(0).getAsJsonObject();
                    assertTrue(id + frame, frame.get("name").getAsString().startsWith(step.get("step").getAsString() + " ("));
                    var scopes = wire.request("scopes", Map.of("frameId", 0)).getAsJsonArray("scopes");
                    assertEquals(id, List.of("Current AST Node:1", "Bindings:2"), scopes.asList().stream().map(JsonElement::getAsJsonObject)
                        .map(scope -> scope.get("name").getAsString() + ":" + scope.get("variablesReference").getAsInt()).toList());
                    var shown = new ArrayList<String>();
                    for (var index : step.getAsJsonArray("bindings")) {
                        var binding = binding(row, index);
                        var position = document.lsp(binding.getAsJsonArray("span").get(0).getAsInt());
                        shown.add(binding.get("name").getAsString() + "=" + (position.line() + offset + (one ? 1 : 0)) + ":" + (position.character() + (one ? 1 : 0)) + ":Binding");
                    }
                    var actual = wire.request("variables", Map.of("variablesReference", 2)).getAsJsonArray("variables").asList().stream().map(JsonElement::getAsJsonObject)
                        .map(item -> item.get("name").getAsString() + "=" + item.get("value").getAsString() + ":" + item.get("type").getAsString()).toList();
                    assertEquals(id + " " + step, shown, actual);
                    assertFalse(wire.request("variables", Map.of("variablesReference", 1)).getAsJsonArray("variables").isEmpty());
                    assertFalse(wire.response("variables", Map.of("variablesReference", 3)).get("success").getAsBoolean());
                    stopped++;
                    wire.request("next", Map.of("threadId", 1));
                }
                wire.event("terminated");
                assertTrue(id, wire.request("scopes", Map.of("frameId", 0)).getAsJsonArray("scopes").isEmpty());
                assertFalse(id, wire.response("variables", Map.of("variablesReference", 2)).get("success").getAsBoolean());
            }
        }
        assertEquals(backend + " debugger stops", 60, stopped);
    }

    private static JsonObject binding(JsonObject row, JsonElement index) {
        return row.getAsJsonArray("bindings").get(index.getAsInt()).getAsJsonObject();
    }

    private static Map<String, Object> at(org.unlaxer.source.DocumentSnapshot document, JsonElement question) {
        return Map.of("textDocument", Map.of("uri", document.uri()), "position", position(document, question.getAsJsonObject().get("at").getAsInt()));
    }

    private static JsonObject position(org.unlaxer.source.DocumentSnapshot document, int offset) {
        var position = document.lsp(offset);
        var result = new JsonObject();
        result.addProperty("line", position.line());
        result.addProperty("character", position.character());
        return result;
    }

    // ---- generated programs ------------------------------------------------------------------

    private Path java(GrammarDecl grammar, boolean language) throws Exception {
        var generators = new ArrayList<CodeGenerator>(List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator()));
        if (language) generators.addAll(List.of(new LSPGenerator(), new LSPLauncherGenerator(), new DAPGenerator()));
        var sources = new ArrayList<JavaFileObject>();
        for (var generator : generators) {
            var generated = generator.generate(grammar);
            sources.add(ClassicLspProtocolConformanceTest.source(generated.packageName() + "." + generated.className(), generated.source()));
        }
        if (language) sources.add(ClassicLspProtocolConformanceTest.source(PACKAGE + ".Main", """
            package org.example.scopes;
            public final class Main extends ScopesLspLauncher {
                @Override protected ScopesLanguageServer createServer() { return new ScopesLanguageServer() {}; }
                public static void main(String[] args) throws Exception {
                    if (args[0].equals("lsp")) System.exit(new Main().launchStdio());
                    var server = new ScopesDebugAdapter() {
                        @Override protected DebugSource resolveDebugSource(String program, String original, java.util.Map<String, Object> arguments) {
                            return debugSource(original, ((Number) arguments.get("lineOffset")).intValue());
                        }
                    };
                    var launcher = org.eclipse.lsp4j.debug.launch.DSPLauncher.createServerLauncher(server, System.in, System.out);
                    server.connect(launcher.getRemoteProxy());
                    launcher.startListening().get();
                    System.exit(0);
                }
            }
            """));
        Path classes = temporary.newFolder().toPath();
        var errors = new StringWriter();
        var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            boolean compiled = compiler.getTask(new PrintWriter(errors), manager, null, List.of("--release", "17", "-classpath",
                System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call();
            assertTrue(errors.toString(), compiled);
        }
        return classes;
    }

    private Path rust(Path file, GrammarDecl grammar, boolean language) throws Exception {
        String name = "scope-evaluation-" + grammar.name().toLowerCase(Locale.ROOT);
        Path project = temporary.newFolder().toPath(), output = project.resolve("src/generated"), nativeOutput = project.resolve("native");
        Files.createDirectories(output);
        var command = new ArrayList<>(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator",
            "--bin", "unlaxer", "--", "generate", "--grammar", file.toString(), "--output", nativeOutput.toString()));
        if (language) command.addAll(List.of("--lsp", "--dap"));
        run(command, "");
        var generated = language ? new RustBackend().generateWithProtocols(grammar, true, true) : new RustBackend().generate(grammar);
        assertEquals(language ? 7 : 5, generated.size());
        for (var source : generated) {
            assertEquals("native " + source.relativePath(), source.content(), Files.readString(nativeOutput.resolve(source.relativePath())));
            Files.writeString(output.resolve(source.relativePath()), source.content());
        }
        Files.writeString(project.resolve("Cargo.toml"), "[package]\nname=\"" + name + "\"\nversion=\"0.1.0\"\nedition=\"2021\"\n[dependencies]\nserde_json=\"1\"\n"
            + String.join("", List.of("runtime", "lsp", "dap").stream().map(crate -> "unlaxer-" + crate + "={path=\"" + ROOT.resolve("rust/unlaxer-" + crate) + "\"}\n").toList()));
        Files.writeString(project.resolve("src/main.rs"), Files.readString(Path.of("src/test/resources/scope-evaluation/probe.rs"))
            + Files.readString(Path.of("src/test/resources/scope-evaluation/" + (language ? "language.rs" : "recovery.rs"))));
        run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()), "");
        return ROOT.resolve("rust/target/debug").resolve(name);
    }

    private static List<String> append(List<String> command, String argument) {
        var result = new ArrayList<>(command);
        result.add(argument);
        return result;
    }

    private String run(List<String> command, String input) throws Exception {
        Path output = temporary.newFile().toPath(), errors = temporary.newFile().toPath();
        var builder = org.unlaxer.dsl.TestProcesses.builder(command).directory(ROOT.toFile()).redirectOutput(output.toFile()).redirectError(errors.toFile());
        builder.environment().put("CARGO_INCREMENTAL", "0");
        builder.environment().put("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString());
        var process = builder.start();
        try (var stdin = process.getOutputStream()) { stdin.write(input.getBytes(StandardCharsets.UTF_8)); }
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, "timeout: " + command);
            assertEquals(command + "\n" + Files.readString(errors), 0, process.exitValue());
            return Files.readString(output);
        } finally {
            if (process.isAlive()) process.destroyForcibly();
        }
    }
}
