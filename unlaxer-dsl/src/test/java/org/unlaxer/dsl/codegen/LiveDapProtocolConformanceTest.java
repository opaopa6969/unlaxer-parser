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

/** Same independent oracle through generated Java and both Rust generator hosts, over real stdio. */
public class LiveDapProtocolConformanceTest {
    @Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final Path FIXTURE = ROOT.resolve("docs/fixtures/live-dap");
    private final List<String> evidence = new ArrayList<>(List.of("backend\tbase\tchecks"));
    private final Path target = Path.of(System.getenv().getOrDefault("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString()));
    private static JavaFileObject source(String name, String text) {
        return new SimpleJavaFileObject(URI.create("string:///" + name.replace('.', '/') + ".java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignore) { return text; }
        };
    }
    @Test public void liveEvaluatorSharesWireStateAndCoordinates() throws Exception {
        var grammar = UBNFMapper.parse(Files.readString(ROOT.resolve("docs/fixtures/classic-dap/grammar.ubnf"))).grammars().get(0);
        List<JavaFileObject> sources = new ArrayList<>();
        for (var generated : List.of(new ParserGenerator().generate(grammar), new ASTGenerator().generate(grammar), new MapperGenerator().generate(grammar), new DAPGenerator().generate(grammar))) {
            sources.add(source(generated.packageName()+"."+generated.className(), generated.source()));
        }
        sources.add(source("wire.dap.LiveMain", Files.readString(FIXTURE.resolve("evaluator.java.txt"))));
        Path classes = temporary.newFolder().toPath(); StringWriter errors = new StringWriter();
        var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            assertTrue(errors.toString(), compiler.getTask(new PrintWriter(errors), manager, null,
                List.of("--release", "17", "-classpath", System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call());
        }
        exercise(List.of(org.unlaxer.dsl.TestProcesses.javaExecutable(), "-cp", classes+File.pathSeparator+System.getProperty("java.class.path"), "wire.dap.LiveMain"), "java");
        if (!Boolean.getBoolean("rustConformance")) {
            System.out.println("[assumption] Rust live DAP requires -DrustConformance=true; Java oracle ran"); return;
        }
        Path project = temporary.newFolder().toPath(), modules = project.resolve("src/generated"); Files.createDirectories(modules);
        for (var file : new RustBackend().generateWithProtocols(grammar, false, true)) Files.writeString(modules.resolve(file.relativePath()), file.content());
        Path nativeModules = temporary.newFolder().toPath();
        run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator", "--bin", "unlaxer", "--", "generate", "--target", "rust", "--grammar", ROOT.resolve("docs/fixtures/classic-dap/grammar.ubnf").toString(), "--output", nativeModules.toString(), "--dap"));
        for (var file : new RustBackend().generateWithProtocols(grammar, false, true)) assertEquals(file.relativePath(), file.content(), Files.readString(nativeModules.resolve(file.relativePath())));
        Files.writeString(project.resolve("Cargo.toml"), "[package]\nname=\"live-dap-fixture\"\nversion=\"0.1.0\"\nedition=\"2021\"\n[dependencies]\nunlaxer-runtime={path=\""+ROOT.resolve("rust/unlaxer-runtime")+"\"}\nunlaxer-dap={path=\""+ROOT.resolve("rust/unlaxer-dap")+"\"}\nserde_json=\"1\"\n");
        Files.writeString(project.resolve("src/main.rs"), "mod generated;\n"+Files.readString(FIXTURE.resolve("evaluator.rs.txt")));
        run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
        exercise(List.of(target.resolve("debug/live-dap-fixture").toString()), "rust-java-host");
        for (var file : new RustBackend().generateWithProtocols(grammar, false, true)) Files.copy(nativeModules.resolve(file.relativePath()), modules.resolve(file.relativePath()), StandardCopyOption.REPLACE_EXISTING);
        run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
        exercise(List.of(target.resolve("debug/live-dap-fixture").toString()), "rust-native");
        Files.write(Path.of("target/live-dap-protocol.tsv"), evidence);
    }
    private void run(List<String> command) throws Exception {
        Path log = temporary.newFile().toPath();
        var builder = org.unlaxer.dsl.TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true).redirectOutput(log.toFile());
        builder.environment().put("CARGO_TARGET_DIR", target.toString());
        Process process = builder.start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, command.toString()); assertEquals(Files.readString(log), 0, process.exitValue()); }
        finally { if (process.isAlive()) { process.destroyForcibly(); process.waitFor(10, TimeUnit.SECONDS); } }
    }
    private void exercise(List<String> command, String backend) throws Exception {
        JsonObject fixture = JsonParser.parseString(Files.readString(FIXTURE.resolve("session.json"))).getAsJsonObject();
        Path program = temporary.newFile("source-"+backend+".txt").toPath(); Files.writeString(program, fixture.get("source").getAsString());
        try (var wire = new ClassicDapProtocolConformanceTest.Wire(org.unlaxer.dsl.TestProcesses.builder(command).redirectError(temporary.newFile()).start())) {
            for (int base : List.of(0, 1)) {
                assertEquals(fixture.get("capabilities"), ok(wire,"initialize",Map.of("linesStartAt1",base==1,"columnsStartAt1",base==1)));
                launch(wire, program, Map.of());
                stop(wire, "entry"); position(wire,fixture,program,0,base); value(wire,"0");
                for (var item : fixture.getAsJsonArray("invalidRequests")) {
                    var row = item.getAsJsonObject();
                    var request = row.getAsJsonObject("request");
                    byte[] bytes = request.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
                    wire.output.write(("Content-Length: "+bytes.length+"\r\n\r\n").getBytes(java.nio.charset.StandardCharsets.US_ASCII));
                    wire.output.write(bytes); wire.output.flush();
                    var response = wire.read();
                    assertEquals("response",response.get("type").getAsString());
                    assertFalse(response.toString(),response.get("success").getAsBoolean());
                    assertEquals("invalid request",response.get("message").getAsString());
                    assertEquals(row.get("responseSeq"),response.get("request_seq"));
                    assertEquals(row.get("responseCommand"),response.get("command"));
                    position(wire,fixture,program,0,base); value(wire,"0");
                }
                for (var item : fixture.getAsJsonArray("numericRequests")) {
                    var row = item.getAsJsonObject();
                    var response = wire.responseLiteral(row.getAsJsonObject("request").toString());
                    assertTrue(response.toString(), response.get("success").getAsBoolean());
                    assertEquals(row.get("responseSeq"), response.get("request_seq"));
                    assertEquals(row.get("body"), response.get("body"));
                }
                var maximum = wire.responseLiteral(fixture.getAsJsonObject("maximumRequest").toString());
                assertTrue(maximum.toString(), maximum.get("success").getAsBoolean());
                assertEquals(2147483647, maximum.get("request_seq").getAsInt());
                for (var row : fixture.getAsJsonArray("failures")) {
                    var failure = row.getAsJsonObject(); fail(wire, failure.get("command").getAsString(),failure.get("arguments"),failure.get("message").getAsString());
                    position(wire,fixture,program,0,base); value(wire,"0");
                }
                fail(wire,"launch",Map.of("program",program.toString()+".missing"),"source unavailable");
                position(wire,fixture,program,0,base); value(wire,"0");
                assertEquals(fixture.get("source"),ok(wire,"source",Map.of("sourceReference",0.0,"source",Map.of("path",program.toString()))).getAsJsonObject().get("content"));
                fail(wire,"source",Map.of("sourceReference",1,"source",Map.of("path",program.toString())),"unavailable request");
                ok(wire,"setVariable",Map.of("variablesReference",1.0,"name","value","value","41")); value(wire,"41");
                ok(wire,"next",Map.of("threadId",1.0)); event(wire,"continued"); stop(wire,"step"); position(wire,fixture,program,1,base); value(wire,"42");
                ok(wire,"stepIn",Map.of("threadId",1)); event(wire,"continued"); stop(wire,"step"); position(wire,fixture,program,2,base); value(wire,"43");
                ok(wire,"stepOut",Map.of("threadId",1)); event(wire,"continued"); event(wire,"terminated"); assertEquals(0,event(wire,"exited").getAsJsonObject().get("exitCode").getAsInt());
                fail(wire,"variables",Map.of("variablesReference",1),"unavailable request");
                launch(wire,program,Map.of()); stop(wire,"entry");
                ok(wire,"setBreakpoints",Map.of("source",Map.of("path",program.toString()),"breakpoints",List.of(Map.of("line",(double)(1+base)))));
                ok(wire,"continue",Map.of("threadId",1)); event(wire,"continued"); stop(wire,"breakpoint"); position(wire,fixture,program,1,base); value(wire,"1");
                ok(wire,"setBreakpoints",Map.of("breakpoints",List.of()));
                ok(wire,"continue",Map.of("threadId",1)); event(wire,"continued"); event(wire,"terminated"); event(wire,"exited");
                // A breakpoint at the initial safe point is honored without stopOnEntry.
                ok(wire,"launch",Map.of("program",program.toString())); event(wire,"initialized");
                ok(wire,"setBreakpoints",Map.of("breakpoints",List.of(Map.of("line",base))));
                ok(wire,"configurationDone",Map.of()); stop(wire,"breakpoint"); position(wire,fixture,program,0,base);
                ok(wire,"setBreakpoints",Map.of("breakpoints",List.of()));
                ok(wire,"launch",Map.of("program",program.toString(),"invalidSpan",true)); event(wire,"initialized");
                fail(wire,"configurationDone",Map.of(),"invalid evaluator span");
                fail(wire,"stackTrace",Map.of("threadId",1),"unavailable request");
                fail(wire,"configurationDone",Map.of(),"configurationDone requires a new launch");
                launch(wire,program,Map.of("hold",true)); stop(wire,"entry");
                ok(wire,"continue",Map.of("threadId",1)); event(wire,"continued");
                fail(wire,"stackTrace",Map.of("threadId",1),"unavailable request");
                fail(wire,"variables",Map.of("variablesReference",1),"unavailable request");
                fail(wire,"pause",Map.of("threadId",1.5),"unavailable request");
                fail(wire,"variables",Map.of("variablesReference",1),"unavailable request");
                ok(wire,"pause",Map.of("threadId",1)); stop(wire,"pause"); position(wire,fixture,program,0,base); value(wire,"0");
                ok(wire,"continue",Map.of("threadId",1)); event(wire,"continued");
                // Relaunch while the old evaluator is running: no old tick/event may escape.
                launch(wire,program,Map.of("fail",true)); stop(wire,"entry");
                ok(wire,"next",Map.of("threadId",1)); event(wire,"continued");
                assertEquals("evaluator failed",event(wire,"output").getAsJsonObject().get("output").getAsString()); event(wire,"terminated"); event(wire,"exited");
                fail(wire,"stackTrace",Map.of("threadId",1),"unavailable request");
                evidence.add(backend+"\t"+base+"\tlifecycle,UTF16,breakpoints,step,pause,evaluate,mutation,source,failures,relaunch,wire-types");
            }
            launch(wire,program,Map.of("hold",true)); stop(wire,"entry");
            ok(wire,"continue",Map.of("threadId",1)); event(wire,"continued");
            ok(wire,"disconnect",Map.of()); org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 10, TimeUnit.SECONDS); assertEquals(0,wire.process.exitValue());
        }
        limited(command, program);
    }
    private void limited(List<String> command, Path program) throws Exception {
        List<String> args = new ArrayList<>(command); args.add("limited");
        try (var wire = new ClassicDapProtocolConformanceTest.Wire(org.unlaxer.dsl.TestProcesses.builder(args).redirectError(temporary.newFile()).start())) {
            var caps = ok(wire,"initialize",Map.of()).getAsJsonObject();
            assertFalse(caps.get("supportsEvaluateForHovers").getAsBoolean()); assertFalse(caps.get("supportsSetVariable").getAsBoolean());
            launch(wire,program,Map.of()); stop(wire,"entry");
            for (String unsupported : List.of("next","stepIn","stepOut","pause","evaluate","setVariable","source")) {
                fail(wire,unsupported,Map.of("threadId",1),"unsupported request");
            }
            ok(wire,"disconnect",Map.of()); org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 10, TimeUnit.SECONDS); assertEquals(0,wire.process.exitValue());
        }
    }
    private static JsonElement ok(ClassicDapProtocolConformanceTest.Wire wire,String command,Object args) throws Exception {
        var response=wire.response(command,args); assertTrue(response.toString(),response.get("success").getAsBoolean()); assertTrue("event preceded response",wire.pending.isEmpty()); return response.get("body");
    }
    private static void fail(ClassicDapProtocolConformanceTest.Wire wire,String command,Object args,String message) throws Exception {
        var response=wire.response(command,args); assertFalse(response.toString(),response.get("success").getAsBoolean()); assertEquals(message,response.get("message").getAsString()); assertTrue(wire.pending.isEmpty());
    }
    private static JsonElement event(ClassicDapProtocolConformanceTest.Wire wire,String name) throws Exception {
        var event=wire.read(); assertEquals("event",event.get("type").getAsString()); assertEquals(name,event.get("event").getAsString()); return event.get("body");
    }
    private static void stop(ClassicDapProtocolConformanceTest.Wire wire,String reason) throws Exception { assertEquals(reason,event(wire,"stopped").getAsJsonObject().get("reason").getAsString()); }
    private static void launch(ClassicDapProtocolConformanceTest.Wire wire,Path program,Map<String,Object> extra) throws Exception {
        Map<String,Object> args=new HashMap<>(extra); args.put("program",program.toString()); args.put("stopOnEntry",true);
        ok(wire,"launch",args); event(wire,"initialized"); ok(wire,"configurationDone",Map.of());
    }
    private static void value(ClassicDapProtocolConformanceTest.Wire wire,String expected) throws Exception {
        var response=ok(wire,"variables",Map.of("variablesReference",1)).getAsJsonObject().getAsJsonArray("variables");
        assertEquals(1,response.size()); assertEquals(expected,response.get(0).getAsJsonObject().get("value").getAsString());
        assertEquals(expected,ok(wire,"evaluate",Map.of("expression","value","frameId",0)).getAsJsonObject().get("result").getAsString());
    }
    private static void position(ClassicDapProtocolConformanceTest.Wire wire,JsonObject fixture,Path program,int index,int base) throws Exception {
        var frame=ok(wire,"stackTrace",Map.of("threadId",1)).getAsJsonObject().getAsJsonArray("stackFrames").get(0).getAsJsonObject();
        var expected=fixture.getAsJsonArray("positions").get(index).getAsJsonObject();
        for(String key:List.of("line","column","endLine","endColumn")) assertEquals(key,expected.get(key).getAsInt()+base,frame.get(key).getAsInt());
        assertEquals(program.toString(),frame.getAsJsonObject("source").get("path").getAsString());
    }
}
