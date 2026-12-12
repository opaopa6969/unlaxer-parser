package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;

import com.google.gson.*;
import java.io.File;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.dsl.TestProcesses;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/**
 * Whether a document was read to its end is decided by the consumed cursor, also where a collector
 * removed a consumed token from the root token (#1133). The same editor and debugger sessions run
 * over generated Java, Java-host Rust and native Rust. Fixture: docs/fixtures/complete-input.
 */
public class CompleteInputProtocolConformanceTest {
    @org.junit.Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final Path FIXTURE = ROOT.resolve("docs/fixtures/complete-input");
    private static final Path EVIDENCE = Path.of("target/complete-input-protocol.tsv");
    private final List<String> evidence = new ArrayList<>(List.of("backend\tfixture\tprotocol\tresult"));

    @Test public void consumedCursorDecidesCompleteInputInEditorsAndDebuggers() throws Exception {
        Assume.assumeTrue("[assumption] complete input requires -DrustConformance=true", Boolean.getBoolean("rustConformance"));
        Files.deleteIfExists(EVIDENCE);
        var grammar = UBNFMapper.parse(Files.readString(FIXTURE.resolve("grammar.ubnf"))).grammars().get(0);
        String classpath = compileJava(grammar) + File.pathSeparator + System.getProperty("java.class.path");
        exercise(List.of(TestProcesses.javaExecutable(), "-cp", classpath, "wire.complete.JavaMain"), "java");

        var emitted = new RustBackend().generateWithProtocols(grammar, true, true);
        Path nativeOutput = temporary.newFolder().toPath();
        run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "--bin", "unlaxer", "--", "generate", "--target", "rust",
            "--grammar", FIXTURE.resolve("grammar.ubnf").toString(), "--output", nativeOutput.toString(), "--lsp", "--dap"));
        Path project = temporary.newFolder().toPath(), modules = Files.createDirectories(project.resolve("src/generated"));
        Files.writeString(project.resolve("Cargo.toml"), "[package]\nname = \"complete-input-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\n"
            + String.join("", List.of("runtime", "lsp", "dap").stream()
                .map(crate -> "unlaxer-" + crate + " = { path = \"" + ROOT.resolve("rust/unlaxer-" + crate) + "\" }\n").toList()));
        Files.copy(FIXTURE.resolve("Main.rs.txt"), project.resolve("src/main.rs"));
        for (String host : List.of("rust-java-host", "rust-native")) {
            for (var file : emitted) {
                String text = host.equals("rust-native") ? Files.readString(nativeOutput.resolve(file.relativePath())) : file.content();
                assertEquals("Java/native artifact " + file.relativePath(), file.content(), text);
                Files.writeString(modules.resolve(file.relativePath()), text);
            }
            run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
            exercise(List.of(ROOT.resolve("rust/target/debug/complete-input-fixture").toString()), host);
        }
        Files.write(EVIDENCE, evidence);
    }

    private void exercise(List<String> command, String backend) throws Exception {
        var cases = JsonParser.parseString(Files.readString(FIXTURE.resolve("cases.json"))).getAsJsonArray();
        assertEquals(5, cases.size());
        editor(command, cases, backend);
        debugger(command, cases, backend);
    }

    private void editor(List<String> command, JsonArray cases, String backend) throws Exception {
        try (var wire = new ClassicLspProtocolConformanceTest.Wire(start(command, "lsp"))) {
            wire.request("initialize", Map.of("capabilities", Map.of()));
            wire.notify("initialized", Map.of());
            int version = 0;
            for (var element : cases) {
                var row = element.getAsJsonObject();
                String source = row.get("input").getAsString(), uri = "file:///" + ++version;
                wire.notify("textDocument/didOpen", Map.of("textDocument",
                    Map.of("uri", uri, "languageId", "complete", "version", version, "text", source)));
                var actual = new JsonObject();
                var diagnostics = new JsonArray();
                for (var item : wire.notification("textDocument/publishDiagnostics").getAsJsonArray("diagnostics")) {
                    var diagnostic = new JsonObject();
                    diagnostic.add("range", range(item.getAsJsonObject().getAsJsonObject("range")));
                    diagnostic.add("offset", item.getAsJsonObject().getAsJsonObject("data").get("offset"));
                    diagnostics.add(diagnostic);
                }
                actual.add("diagnostics", diagnostics);
                var document = Map.of("uri", uri);
                actual.add("semanticTokens", wire.request("textDocument/semanticTokens/full", Map.of("textDocument", document)).get("data"));
                var names = new JsonArray();
                for (var item : wire.requestArray("textDocument/completion", Map.of("textDocument", document,
                        "position", Map.of("line", 0, "character", source.length())))) {
                    if (item.getAsJsonObject().get("kind").getAsInt() == 6) names.add(item.getAsJsonObject().get("label"));
                }
                actual.add("visible", names);
                var definition = new JsonArray();
                int use = source.indexOf("use ");
                if (use >= 0) for (var item : wire.requestArray("textDocument/definition", Map.of("textDocument", document,
                        "position", Map.of("line", 0, "character", use + 4)))) definition.add(range(item.getAsJsonObject().getAsJsonObject("range")));
                actual.add("definition", definition);
                var expected = new JsonObject();
                for (String key : actual.keySet()) expected.add(key, row.get(key));
                check(backend, row, "lsp", expected, actual);
            }
        }
    }

    private void debugger(List<String> command, JsonArray cases, String backend) throws Exception {
        try (var wire = new ClassicDapProtocolConformanceTest.Wire(start(command, "dap"))) {
            wire.request("initialize", Map.of("adapterID", "complete", "linesStartAt1", false, "columnsStartAt1", false));
            for (String mode : List.of("token", "ast")) for (var element : cases) {
                var row = element.getAsJsonObject();
                Path program = temporary.newFile().toPath();
                Files.writeString(program, row.get("input").getAsString());
                wire.request("launch", Map.of("program", program.toString(), "stopOnEntry", true, "runtimeMode", mode));
                wire.event("initialized");
                wire.request("configurationDone", Map.of());
                var actual = new JsonObject(); var steps = new JsonArray();
                var event = wire.oneOf("stopped", "output");
                while (event.get("event").getAsString().equals("stopped")) {
                    var frame = wire.request("stackTrace", Map.of("threadId", 1)).getAsJsonArray("stackFrames").get(0).getAsJsonObject();
                    var step = new JsonArray();
                    step.add(frame.get("name"));
                    for (String key : List.of("line", "column", "endLine", "endColumn")) step.add(frame.get(key));
                    steps.add(step);
                    wire.request("next", Map.of("threadId", 1));
                    event = wire.oneOf("stopped", "output");
                }
                actual.add("steps", steps);
                // The last line names the temporary program; only a failure has portable text.
                var output = event.getAsJsonObject("body");
                if (output.get("category").getAsString().equals("stderr")) actual.add("error", output.get("output"));
                wire.event("terminated"); wire.event("exited");
                check(backend, row, mode, row.get(mode), actual);
            }
            wire.request("disconnect", Map.of());
        }
    }

    private void check(String backend, JsonObject row, String protocol, JsonElement expected, JsonElement actual) {
        String name = row.get("name").getAsString();
        assertEquals(backend + " " + name + " " + protocol, expected, actual);
        evidence.add(backend + "\t" + name + "\t" + protocol + "\t" + actual);
    }

    private static JsonArray range(JsonObject range) {
        var out = new JsonArray();
        for (String end : List.of("start", "end")) for (String key : List.of("line", "character")) out.add(range.getAsJsonObject(end).get(key));
        return out;
    }

    private Process start(List<String> command, String protocol) throws Exception {
        var all = new ArrayList<>(command); all.add(protocol);
        return TestProcesses.builder(all).redirectError(temporary.newFile()).start();
    }

    private Path compileJava(GrammarDecl grammar) throws Exception {
        var sources = new ArrayList<JavaFileObject>();
        for (var generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator(), new LSPGenerator(),
                new LSPLauncherGenerator(), new DAPGenerator())) {
            var file = generator.generate(grammar);
            sources.add(ClassicLspProtocolConformanceTest.source(file.packageName() + "." + file.className(), file.source()));
        }
        sources.add(ClassicLspProtocolConformanceTest.source("wire.complete.JavaMain", Files.readString(FIXTURE.resolve("JavaMain.java.txt"))));
        Path classes = temporary.newFolder().toPath(); var errors = new StringWriter();
        var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            boolean ok = compiler.getTask(errors, manager, null, List.of("--release", "17", "-classpath",
                System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call();
            assertTrue(errors.toString(), ok);
        }
        return classes;
    }

    private void run(List<String> command) throws Exception {
        Path log = temporary.newFile().toPath();
        var builder = TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true).redirectOutput(log.toFile());
        builder.environment().put("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString());
        builder.environment().put("CARGO_INCREMENTAL", "0");
        var process = builder.start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 600, TimeUnit.SECONDS, "timeout " + command); assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue()); }
        finally { if (process.isAlive()) process.destroyForcibly(); }
    }
}
