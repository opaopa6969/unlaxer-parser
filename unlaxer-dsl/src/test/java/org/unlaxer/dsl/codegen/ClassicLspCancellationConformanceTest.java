package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import com.google.gson.*;
import java.io.*;
import java.net.URI;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.Wire;

/** Cancellation oracle through actual generated Java/Rust stdio processes. */
public class ClassicLspCancellationConformanceTest {
    @Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final String GRAMMAR = "grammar Emoji { @package: cancel.fixture @root @mapping(Value) Root ::= '😀' 'a'; }";

    @Test public void generatedServersCancelRunningAndQueuedRequests() throws Exception {
        var grammar = UBNFMapper.parse(GRAMMAR).grammars().get(0);
        var sources = new ArrayList<JavaFileObject>();
        for (var generated : List.of(new ParserGenerator().generate(grammar), new LSPGenerator().generate(grammar), new LSPLauncherGenerator().generate(grammar)))
            sources.add(source(generated.packageName() + "." + generated.className(), generated.source()));
        sources.add(source("cancel.fixture.Main", """
            package cancel.fixture;
            public class Main extends EmojiLspLauncher {
                static java.nio.file.Path marker;
                public static class Server extends EmojiLanguageServer {
                    int calls;
                    @org.eclipse.lsp4j.jsonrpc.services.JsonRequest("fixture/pending")
                    public java.util.concurrent.CompletableFuture<Object> pending(Object params) {
                        return new java.util.concurrent.CompletableFuture<>();
                    }
                    @Override protected int[] additionalSemanticTokenData(String uri, String content) {
                        if (calls++ == 0) {
                            try { java.nio.file.Files.writeString(marker, "started"); }
                            catch (java.io.IOException error) { throw new java.io.UncheckedIOException(error); }
                            while (true) {
                                try (var context = new org.unlaxer.context.ParseContext(org.unlaxer.StringSource.createRootSource(content))) {
                                    EmojiParsers.getRootParser().parse(context);
                                }
                            }
                        }
                        try { java.nio.file.Files.writeString(marker, "|call", java.nio.file.StandardOpenOption.APPEND); }
                        catch (java.io.IOException error) { throw new java.io.UncheckedIOException(error); }
                        return new int[]{0,0,2,0,0};
                    }
                }
                @Override protected EmojiLanguageServer createServer() { return new Server(); }
                public static void main(String[] args) throws Exception {
                    marker = java.nio.file.Path.of(args[0]);
                    System.exit(new Main().launchStdio());
                }
            }
            """));
        Path classes = temporary.newFolder("classes").toPath(); var compiler = ToolProvider.getSystemJavaCompiler(); var errors = new StringWriter();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            assertTrue(errors.toString(), compiler.getTask(new PrintWriter(errors), manager, null,
                List.of("--release", Integer.toString(Math.min(21, Runtime.version().feature())), "-classpath", System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call());
        }
        String java = Path.of(System.getProperty("java.home"), "bin", "java").toString();
        exercise(List.of(java, "-cp", classes + File.pathSeparator + System.getProperty("java.class.path"), "cancel.fixture.Main"), true);
        if (!Boolean.getBoolean("rustConformance")) {
            System.out.println("[assumption] Rust cancellation oracle requires -DrustConformance=true; Java oracle ran"); return;
        }
        Path project = temporary.newFolder("rust").toPath(), modules = project.resolve("src/generated"); Files.createDirectories(modules);
        Path grammarFile = project.resolve("fixture.ubnf"); Files.writeString(grammarFile, GRAMMAR);
        Path nativeOutput = project.resolve("native");
        var nativeCommand = org.unlaxer.dsl.TestProcesses.builder("cargo", "run", "--quiet", "--locked", "--offline", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator", "--bin", "unlaxer", "--", "generate", "--target", "rust", "--grammar", grammarFile.toString(), "--output", nativeOutput.toString(), "--lsp");
        Path nativeLog = temporary.newFile().toPath();
        var nativeBuild = nativeCommand.redirectErrorStream(true).redirectOutput(nativeLog.toFile()).start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(nativeBuild, 180, TimeUnit.SECONDS); assertEquals(Files.readString(nativeLog),0,nativeBuild.exitValue()); }
        finally { if(nativeBuild.isAlive()) nativeBuild.destroyForcibly(); }
        for (var file : new RustBackend().generateWithLsp(grammar)) {
            assertEquals(file.relativePath(),file.content(),Files.readString(nativeOutput.resolve(file.relativePath())));
            Files.writeString(modules.resolve(file.relativePath()), file.content());
        }
        Files.writeString(project.resolve("Cargo.toml"), """
            [package]
            name="cancel-wire-fixture"
            version="0.1.0"
            edition="2021"
            [dependencies]
            unlaxer-runtime={path="%s"}
            unlaxer-lsp={path="%s"}
            serde_json="1"
            """.formatted(ROOT.resolve("rust/unlaxer-runtime").toString().replace("\\", "\\\\"), ROOT.resolve("rust/unlaxer-lsp").toString().replace("\\", "\\\\")));
        Files.writeString(project.resolve("src/main.rs"), """
            mod generated;
            use unlaxer_lsp::{Backend, Diagnostic, GrammarBackend};
            use unlaxer_runtime::source::Snapshot;
            struct Provider { grammar: GrammarBackend, calls: usize, marker: String }
            impl Backend for Provider {
                fn grammar(&self)->&str { self.grammar.grammar() }
                fn entry(&self)->&str { self.grammar.entry() }
                fn keywords(&self)->&[String] { self.grammar.keywords() }
                fn validate(&mut self,snapshot:&Snapshot)->Vec<Diagnostic> { self.grammar.validate(snapshot) }
                fn semantic_tokens(&mut self,snapshot:&Snapshot)->Result<Vec<u32>,String> {
                    self.calls+=1;
                    if self.calls == 1 {
                        std::fs::write(&self.marker,"started").unwrap();
                        loop {
                            let result=unlaxer_runtime::parse_detailed_shared(&self.grammar.grammar,self.grammar.root,self.grammar.whitespace,&snapshot.text);
                            if result.is_err_and(|error| error.kind == "cancelled") { return Err("cancelled".into()); }
                        }
                    }
                    use std::io::Write;
                    std::fs::OpenOptions::new().append(true).open(&self.marker).unwrap().write_all(b"|call").unwrap();
                    Ok(vec![0,0,2,0,0])
                }
            }
            fn main() {
                let mut server=unlaxer_lsp::Server::new(Provider{grammar:generated::lsp::backend(),calls:0,marker:std::env::args().nth(1).unwrap()});
                server.serve_stdio().unwrap();
                std::process::exit(server.exit_code());
            }
            """);
        var builder = org.unlaxer.dsl.TestProcesses.builder("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()).directory(ROOT.toFile()).redirectErrorStream(true);
        builder.environment().put("CARGO_TARGET_DIR", Path.of(System.getenv().getOrDefault("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString())).toString()); builder.environment().put("CARGO_INCREMENTAL", "0");
        Path log = temporary.newFile().toPath(); var build = builder.redirectOutput(log.toFile()).start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(build, 180, TimeUnit.SECONDS); assertEquals(Files.readString(log), 0, build.exitValue()); }
        finally { if (build.isAlive()) build.destroyForcibly(); }
        exercise(List.of(Path.of(System.getenv().getOrDefault("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString())).resolve("debug/cancel-wire-fixture").toString()), false);
        Files.writeString(Path.of("target/classic-lsp-cancellation.tsv"),
            "backend\tstatus\njava\tpassed\nrust\tpassed\n");
    }

    private void exercise(List<String> command, boolean java) throws Exception {
        exerciseCleanup(command, false);
        exerciseCleanup(command, true);
        var fixture = JsonParser.parseString(Files.readString(ROOT.resolve("docs/fixtures/classic-lsp/cancellation.json"))).getAsJsonObject();
        Path marker = temporary.newFolder().toPath().resolve("started");
        var invocation = new ArrayList<>(command); invocation.add(marker.toString());
        Path stderr = temporary.newFile().toPath();
        try (var wire = new Wire(org.unlaxer.dsl.TestProcesses.builder(invocation).redirectError(stderr.toFile()).start())) {
            wire.request("initialize", Map.of());
            String uri=fixture.get("uri").getAsString();
            wire.notify("textDocument/didOpen", Map.of("textDocument",Map.of("uri",uri,"version",1,"text",fixture.get("text").getAsString())));
            assertEquals(0,wire.notification("textDocument/publishDiagnostics").getAsJsonArray("diagnostics").size());
            var params=Map.of("textDocument",Map.of("uri",uri));
            sendStringRequest(wire, "textDocument/semanticTokens/full",params,"running");
            long deadline=System.nanoTime()+TimeUnit.SECONDS.toNanos(10);
            while (!Files.exists(marker) && System.nanoTime()<deadline && wire.process.isAlive()) Thread.sleep(10);
            assertTrue("provider did not start: "+Files.readString(stderr),Files.exists(marker));
            wire.send("textDocument/semanticTokens/full",params,101);
            wire.notify("$/cancelRequest",Map.of("id",101));
            wire.notify("$/cancelRequest",Map.of("id",999));
            wire.notify("$/cancelRequest",Map.of("id","running"));
            var seen=new HashSet<JsonElement>();
            for(int i=0;i<2;i++) {
                var response=wire.read();
                assertTrue(response.toString(),seen.add(response.get("id")));
                assertEquals(fixture.get("cancelCode"),response.getAsJsonObject("error").get("code"));
            }
            assertEquals(Set.of(new JsonPrimitive("running"),new JsonPrimitive(101)),seen);
            wire.notify("$/cancelRequest",Map.of("id","running"));
            assertEquals(fixture.get("tokens"),wire.request("textDocument/semanticTokens/full",params).get("data"));
            assertEquals("queued cancellation must not invoke the provider", "started|call", Files.readString(marker));
            for (int race=102; race<106; race++) {
                wire.send("textDocument/semanticTokens/full",params,race);
                wire.notify("$/cancelRequest",Map.of("id",race));
                var response=wire.read();
                assertEquals(race,response.get("id").getAsInt());
                if(response.has("error")) assertEquals(fixture.get("cancelCode"),response.getAsJsonObject("error").get("code"));
                else assertEquals(fixture.get("tokens"),response.getAsJsonObject("result").get("data"));
            }
            assertEquals(fixture.get("tokens"),wire.request("textDocument/semanticTokens/full",params).get("data"));
            if (java) {
                // The Java extension API also accepts genuinely asynchronous futures.
                wire.send("fixture/pending",Map.of(),300);
                assertEquals(fixture.get("tokens"),wire.request("textDocument/semanticTokens/full",params).get("data"));
                wire.notify("$/cancelRequest",Map.of("id",300));
                var cancelled=wire.read();
                assertEquals(300,cancelled.get("id").getAsInt());
                assertEquals(fixture.get("cancelCode"),cancelled.getAsJsonObject("error").get("code"));
            }
            wire.notify("textDocument/didChange",Map.of("textDocument",Map.of("uri",uri,"version",2),"contentChanges",List.of(Map.of("text","😀b"))));
            var diagnostics=wire.notification("textDocument/publishDiagnostics");
            assertEquals(2,diagnostics.get("version").getAsInt());
            assertEquals(fixture.get("errorRange"),diagnostics.getAsJsonArray("diagnostics").get(0).getAsJsonObject().get("range"));
            assertFalse(wire.response("shutdown",Map.of()).has("error"));
            wire.notify("exit",Map.of());
            org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 5, TimeUnit.SECONDS);
            assertEquals(Files.readString(stderr),0,wire.process.exitValue());
            assertTrue("duplicate response: "+wire.pending,wire.pending.isEmpty());
        }
    }
    private static void sendStringRequest(Wire wire, String method, Object params, String id) throws Exception {
        byte[] body = new Gson().toJson(Map.of("jsonrpc","2.0","method",method,"params",params,"id",id)).getBytes(java.nio.charset.StandardCharsets.UTF_8);
        wire.output.write(("Content-Length: " + body.length + "\r\n\r\n").getBytes(java.nio.charset.StandardCharsets.US_ASCII));
        wire.output.write(body); wire.output.flush();
    }
    private void exerciseCleanup(List<String> command, boolean eof) throws Exception {
        Path marker = temporary.newFolder().toPath().resolve("started");
        var invocation = new ArrayList<>(command); invocation.add(marker.toString());
        Path stderr = temporary.newFile().toPath();
        try (var wire = new Wire(org.unlaxer.dsl.TestProcesses.builder(invocation).redirectError(stderr.toFile()).start())) {
            wire.request("initialize", Map.of());
            String uri="file:///cleanup";
            wire.notify("textDocument/didOpen", Map.of("textDocument",Map.of("uri",uri,"version",1,"text","😀a")));
            wire.notification("textDocument/publishDiagnostics");
            wire.send("textDocument/semanticTokens/full",Map.of("textDocument",Map.of("uri",uri)),200);
            long deadline=System.nanoTime()+TimeUnit.SECONDS.toNanos(10);
            while (!Files.exists(marker) && System.nanoTime()<deadline && wire.process.isAlive()) Thread.sleep(10);
            assertTrue("provider did not start: "+Files.readString(stderr),Files.exists(marker));
            if(eof) wire.output.close(); else wire.notify("exit",Map.of());
            org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 10, TimeUnit.SECONDS, "cleanup timeout: "+Files.readString(stderr));
            assertEquals(Files.readString(stderr),1,wire.process.exitValue());
        }
    }
    private static JavaFileObject source(String name, String body) {
        return new SimpleJavaFileObject(URI.create("string:///" + name.replace('.', '/') + ".java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignore) { return body; }
        };
    }
}
