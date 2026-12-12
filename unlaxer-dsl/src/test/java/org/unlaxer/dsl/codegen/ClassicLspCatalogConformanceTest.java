package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.ROOT;
import static org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.source;

import com.google.gson.JsonObject;
import java.io.File;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import javax.tools.JavaFileObject;
import javax.tools.ToolProvider;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.TestProcesses;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.Wire;
import org.unlaxer.dsl.codegen.rust.RustBackend;

public class ClassicLspCatalogConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private static final Path FIXTURES = ROOT.resolve("docs/fixtures/classic-lsp");
    private static final Path GRAMMAR = FIXTURES.resolve("catalog.ubnf");
    private static final String URI = "file:///catalog😀";
    private static final String EXAMPLE = "😀alpha:alpha/alpha";

    @Test public void catalogDispatchUsesContextAndOriginalCaptureThroughStdio() throws Exception {
        String java = Path.of(System.getProperty("java.home"), "bin", "java").toString();
        String classpath = System.getProperty("java.class.path");
        var grammar = UBNFMapper.parse(Files.readString(GRAMMAR)).grammars().get(0);
        var generated = List.of(new ParserGenerator().generate(grammar), new LSPGenerator().generate(grammar),
            new LSPLauncherGenerator().generate(grammar));
        var sources = new ArrayList<JavaFileObject>();
        for (var item : generated) sources.add(source(item.packageName() + "." + item.className(), item.source()));
        sources.add(source("wire.catalog.Main", """
            package wire.catalog;
            import java.util.*;
            import org.unlaxer.source.LanguageRegions.Operation;
            public final class Main extends CatalogWireLspLauncher {
                private final String mode;
                Main(String mode) { this.mode = mode; }
                @Override protected CatalogWireLanguageServer createServer() {
                    var server = new CatalogWireLanguageServer() {
                        @Override protected Set<Operation> languageQueryCapabilities() {
                            return mode.equals("provider") ? Set.of(Operation.COMPLETION, Operation.HOVER) : Set.of();
                        }
                    };
                    if (mode.equals("failure")) server.setCatalogResolver(new CatalogWireLanguageServer.CatalogResolver() {
                        public List<CatalogWireLanguageServer.CatalogEntry> listAll() { throw new IllegalStateException("fixture"); }
                        public CatalogWireLanguageServer.CatalogEntry lookup(String name) { throw new IllegalStateException("fixture"); }
                    });
                    return server;
                }
                public static void main(String[] args) throws Exception { System.exit(new Main(args[0]).launchStdio()); }
            }
            """));
        Path classes = temporary.newFolder().toPath();
        var compiler = ToolProvider.getSystemJavaCompiler();
        var errors = new StringWriter();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            assertTrue(errors.toString(), compiler.getTask(new PrintWriter(errors), manager, null,
                List.of("--release", "17", "-classpath", classpath, "-d", classes.toString()), null, sources).call());
        }
        exercise(List.of(java, "-cp", classes + File.pathSeparator + classpath, "wire.catalog.Main"));
        if (!Boolean.getBoolean("rustConformance")) return;
        Path project = temporary.newFolder().toPath();
        Path nativeModules = project.resolve("src/native");
        run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "--bin", "unlaxer", "--", "generate", "--target", "rust",
            "--grammar", GRAMMAR.toString(), "--output", nativeModules.toString(), "--lsp"));
        Path javaModules = project.resolve("src/java_host");
        Files.createDirectory(javaModules);
        for (var file : new RustBackend().generateWithLsp(grammar)) {
            assertEquals(file.relativePath(), file.content(), Files.readString(nativeModules.resolve(file.relativePath())));
            Files.writeString(javaModules.resolve(file.relativePath()), file.content());
        }
        Files.writeString(project.resolve("Cargo.toml"), """
            [package]
            name = "classic-catalog-fixture"
            version = "0.1.0"
            edition = "2021"
            [dependencies]
            unlaxer-runtime = { path = "%s" }
            unlaxer-lsp = { path = "%s" }
            """.formatted(ROOT.resolve("rust/unlaxer-runtime"), ROOT.resolve("rust/unlaxer-lsp")));
        Files.writeString(project.resolve("src/main.rs"), """
            mod native;
            mod java_host;
            use std::collections::HashSet;
            use unlaxer_lsp::{Backend, Diagnostic, GrammarBackend, Server};
            use unlaxer_runtime::source::{Operation, Snapshot};
            struct Explicit(GrammarBackend);
            impl Backend for Explicit {
                fn grammar(&self) -> &str { self.0.grammar() }
                fn entry(&self) -> &str { self.0.entry() }
                fn keywords(&self) -> &[String] { self.0.keywords() }
                fn validate(&mut self, snapshot: &Snapshot) -> Vec<Diagnostic> { self.0.validate(snapshot) }
                fn query_capabilities(&self) -> HashSet<Operation> { HashSet::from([Operation::Completion, Operation::Hover]) }
            }
            fn run<B: Backend>(mut server: Server<B>, mode: &str) -> i32 {
                if mode == "failure" {
                    server.set_catalog_resolver(Box::new(|_| Err("fixture".into())));
                }
                server.serve_stdio().unwrap();
                server.exit_code()
            }
            fn main() {
                let args: Vec<_> = std::env::args().collect();
                let mode = &args[2];
                let status = match (args[1].as_str(), mode.as_str()) {
                    ("native", "provider") => run(native::lsp::with_catalog(Server::new(Explicit(native::lsp::backend()))), mode),
                    ("java", "provider") => run(java_host::lsp::with_catalog(Server::new(Explicit(java_host::lsp::backend()))), mode),
                    ("native", _) => run(native::lsp::server(), mode),
                    _ => run(java_host::lsp::server(), mode),
                };
                std::process::exit(status);
            }
            """);
        Path output = Path.of(System.getenv().getOrDefault("CARGO_TARGET_DIR", project.resolve("build").toString()));
        run(List.of("cargo", "build", "--quiet", "--offline", "--target-dir", output.toString(),
            "--manifest-path", project.resolve("Cargo.toml").toString()));
        for (String host : List.of("native", "java")) {
            exercise(List.of(output.resolve("debug/classic-catalog-fixture").toString(), host));
        }
    }

    private void exercise(List<String> command) throws Exception {
        for (String mode : List.of("files", "empty", "provider", "failure")) {
            var args = new ArrayList<>(command);
            args.add(mode);
            try (var wire = new Wire(TestProcesses.builder(args).redirectError(temporary.newFile()).start())) {
                Path catalog = mode.equals("empty") ? temporary.newFile().toPath() : FIXTURES.resolve("catalog.tecatalog");
                wire.request("initialize", Map.of("initializationOptions", Map.of("catalogPath", catalog.toString())));
                if (mode.equals("files")) {
                    var rows = Files.readAllLines(FIXTURES.resolve("catalog.tsv")).stream().filter(line -> !line.startsWith("#")).toList();
                    assertEquals(5, rows.size());
                    int version = 0;
                    for (String row : rows) {
                        var fields = row.split("\t", -1);
                        open(wire, fields[1], ++version);
                        int cursor = Integer.parseInt(fields[2]);
                        var completions = wire.requestArray("textDocument/completion", at(cursor));
                        var candidates = completions.asList().stream().map(item -> item.getAsJsonObject())
                            .filter(item -> item.has("textEdit")).toList();
                        assertEquals(fields[0], fields[3].isEmpty() ? List.of() : List.of(fields[3].split(",")),
                            candidates.stream().map(item -> item.get("label").getAsString()).toList());
                        for (var candidate : candidates) {
                            var edit = candidate.getAsJsonObject("textEdit");
                            assertEquals(candidate.get("label"), edit.get("newText"));
                            assertRange(edit.getAsJsonObject("range"), fields);
                        }
                        var hover = wire.request("textDocument/hover", at(cursor));
                        assertEquals(fields[0], fields[4], hover.getAsJsonObject("contents").get("value").getAsString());
                        if (!fields[4].equals("Valid CatalogWire")) assertRange(hover.getAsJsonObject("range"), fields);
                        assertTrue(wire.requestArray("textDocument/completion", at(1)).isEmpty());
                        wire.notify("textDocument/didClose", Map.of("textDocument", Map.of("uri", URI)));
                        wire.notification("textDocument/publishDiagnostics");
                    }
                } else {
                    open(wire, EXAMPLE, 7);
                    switch (mode) {
                        case "failure" -> {
                            for (String method : List.of("textDocument/completion", "textDocument/hover")) {
                                var error = wire.response(method, at(4)).getAsJsonObject("error");
                                assertEquals(-32603, error.get("code").getAsInt());
                                assertEquals("Catalog resolver failed", error.get("message").getAsString());
                            }
                            wire.notify("textDocument/didSave", Map.of("textDocument", Map.of("uri", URI)));
                            assertDiagnosticState(wire, 7);
                            var hover = wire.request("textDocument/hover", at(16));
                            assertEquals("Valid CatalogWire", hover.getAsJsonObject("contents").get("value").getAsString());
                        }
                        case "provider" -> {
                            assertTrue(wire.requestArray("textDocument/completion", at(4)).isEmpty());
                            assertTrue(wire.response("textDocument/hover", at(4)).get("result").isJsonNull());
                        }
                        default -> {
                            var completion = wire.requestArray("textDocument/completion", at(4));
                            assertFalse(completion.isEmpty());
                            assertTrue(completion.asList().stream().noneMatch(item -> item.getAsJsonObject().has("textEdit")));
                            var hover = wire.request("textDocument/hover", at(4));
                            assertEquals("Valid CatalogWire", hover.getAsJsonObject("contents").get("value").getAsString());
                        }
                    }
                }
                assertFalse(wire.response("shutdown", null).has("error"));
                wire.notify("exit", null);
                org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 5, TimeUnit.SECONDS);
                assertEquals(0, wire.process.exitValue());
            }
        }
    }

    private void assertRange(JsonObject range, String[] fields) {
        assertEquals(0, range.getAsJsonObject("start").get("line").getAsInt());
        assertEquals(0, range.getAsJsonObject("end").get("line").getAsInt());
        assertEquals(Integer.parseInt(fields[5]), range.getAsJsonObject("start").get("character").getAsInt());
        assertEquals(Integer.parseInt(fields[6]), range.getAsJsonObject("end").get("character").getAsInt());
    }

    private void open(Wire wire, String content, int version) throws Exception {
        wire.notify("textDocument/didOpen", Map.of("textDocument",
            Map.of("uri", URI, "text", content, "languageId", "catalog", "version", version)));
        assertDiagnosticState(wire, version);
    }

    private void assertDiagnosticState(Wire wire, int version) throws Exception {
        var published = wire.notification("textDocument/publishDiagnostics");
        assertEquals(version, published.get("version").getAsInt());
        assertTrue(published.getAsJsonArray("diagnostics").isEmpty());
    }

    private Map<String, Object> at(int cursor) {
        return Map.of("textDocument", Map.of("uri", URI), "position", Map.of("line", 0, "character", cursor));
    }

    private void run(List<String> command) throws Exception {
        Path log = temporary.newFile().toPath();
        var process = TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true).redirectOutput(log.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, "command timeout: " + command);
            assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue());
        } finally {
            if (process.isAlive()) process.destroyForcibly().waitFor(5, TimeUnit.SECONDS);
        }
    }
}
