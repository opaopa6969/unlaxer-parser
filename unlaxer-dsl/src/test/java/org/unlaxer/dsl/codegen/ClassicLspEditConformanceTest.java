package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.ClassicLspProtocolConformanceTest.Wire;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/** Incremental sync and rename/formatting/codeAction through real generated stdio servers (#1061). */
public class ClassicLspEditConformanceTest {
    @Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Path ROOT = ClassicLspProtocolConformanceTest.ROOT;
    private static final Path FIXTURE = ROOT.resolve("docs/fixtures/classic-lsp/edits.json");
    private static final String GRAMMAR = "grammar Emoji { @package: wire.edits token INNER = NEGATION('>') @root @mapping(EmojiAst) Root ::= '<' { INNER } '>' '!'; }";
    private static final List<String> PROVIDERS = List.of("renameProvider", "documentFormattingProvider", "codeActionProvider");

    @Test public void generatedServersShareIncrementalSyncAndEditTransports() throws Exception {
        var grammar = UBNFMapper.parse(GRAMMAR).grammars().get(0);
        var sources = new ArrayList<JavaFileObject>();
        for (var generated : List.of(new ParserGenerator().generate(grammar), new LSPGenerator().generate(grammar), new LSPLauncherGenerator().generate(grammar)))
            sources.add(ClassicLspProtocolConformanceTest.source(generated.packageName() + "." + generated.className(), generated.source()));
        sources.add(ClassicLspProtocolConformanceTest.source("wire.edits.Main", resource("Main.java.txt")));
        Path classes = temporary.newFolder("java-classes").toPath();
        var errors = new StringWriter(); var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            boolean compiled = compiler.getTask(new PrintWriter(errors), manager, null,
                List.of("--release", "17", "-classpath", System.getProperty("java.class.path"), "-d", classes.toString()), null, sources).call();
            assertTrue(errors.toString(), compiled);
        }
        String java = Path.of(System.getProperty("java.home"), "bin", "java").toString();
        exercise("java", List.of(java, "-cp", classes + File.pathSeparator + System.getProperty("java.class.path"), "wire.edits.Main"));
        if (!Boolean.getBoolean("rustConformance")) {
            System.out.println("[assumption] Rust edit-transport stdio cross-check requires -DrustConformance=true; Java oracle ran");
            return;
        }
        Path project = temporary.newFolder("rust-project").toPath(), modules = project.resolve("src/generated");
        Files.createDirectories(modules);
        Path grammarFile = project.resolve("fixture.ubnf"), nativeOutput = project.resolve("native");
        Files.writeString(grammarFile, GRAMMAR);
        run(List.of("cargo", "run", "--quiet", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator", "--bin", "unlaxer", "--",
            "generate", "--target", "rust", "--grammar", grammarFile.toString(), "--output", nativeOutput.toString(), "--lsp"));
        for (var file : new RustBackend().generateWithLsp(grammar)) {
            assertEquals("Java/native artifact " + file.relativePath(), file.content(), Files.readString(nativeOutput.resolve(file.relativePath())));
            Files.writeString(modules.resolve(file.relativePath()), file.content());
        }
        Files.writeString(project.resolve("Cargo.toml"), """
            [package]
            name="classic-lsp-edit-fixture"
            version="0.1.0"
            edition="2021"
            [dependencies]
            unlaxer-runtime={path="%s"}
            unlaxer-lsp={path="%s"}
            """.formatted(ROOT.resolve("rust/unlaxer-runtime"), ROOT.resolve("rust/unlaxer-lsp")));
        Files.writeString(project.resolve("src/main.rs"), resource("main.rs.txt"));
        run(List.of("cargo", "build", "--quiet", "--offline", "--manifest-path", project.resolve("Cargo.toml").toString()));
        exercise("rust", List.of(ROOT.resolve("rust/target/debug/classic-lsp-edit-fixture").toString()));
    }

    private void exercise(String backend, List<String> command) throws Exception {
        var fixture = JsonParser.parseString(Files.readString(FIXTURE)).getAsJsonObject();
        assertEquals(25, fixture.getAsJsonArray("sync").size());
        assertEquals(40, fixture.getAsJsonArray("edits").size());
        try (var wire = start(command, "sync")) {
            var capabilities = initialize(wire, false);
            assertEquals(2, capabilities.get("textDocumentSync").getAsInt());
            checkOperations(capabilities, false);
            for (var row : fixture.getAsJsonArray("sync")) synchronize(wire, row.getAsJsonObject());
            editRandomly(wire);
            // No provider is registered: the transports answer, but nothing is advertised or edited.
            open(wire, "file:///none", 1, "<foo>!");
            for (var method : List.of("rename", "formatting", "codeAction"))
                assertEquals(method, method.equals("rename") ? JsonNull.INSTANCE : new JsonArray(), result(wire, method, parameters("file:///none")));
            stop(wire);
        }
        for (boolean versioned : List.of(false, true)) try (var wire = start(command, "edits")) {
            assertEquals(-32002, wire.response("textDocument/rename", parameters("file:///early")).getAsJsonObject("error").get("code").getAsInt());
            checkOperations(initialize(wire, versioned), true);
            for (var row : fixture.getAsJsonArray("edits")) requestEdit(wire, row.getAsJsonObject(), versioned);
            changeBetweenRequests(wire, versioned);
            selectProfiles(wire);
            stop(wire);
        }
        System.out.println("LSP edit transports passed: " + backend + " (25 sync cases, 120 random edits, 40 requests x 2 edit forms)");
    }
    private Wire start(List<String> base, String mode) throws Exception {
        var command = new ArrayList<>(base); command.add(mode);
        return new Wire(org.unlaxer.dsl.TestProcesses.builder(command).redirectError(temporary.newFile()).start());
    }
    private static JsonObject initialize(Wire wire, boolean versioned) throws Exception {
        Object capabilities = versioned ? Map.of("workspace", Map.of("workspaceEdit", Map.of("documentChanges", true))) : Map.of();
        var result = wire.request("initialize", Map.of("capabilities", capabilities)).getAsJsonObject("capabilities");
        wire.notify("initialized", Map.of());
        return result;
    }
    private static void checkOperations(JsonObject capabilities, boolean registered) {
        var operations = capabilities.getAsJsonObject("experimental").getAsJsonObject("languageQueryConsumer").getAsJsonObject("operations");
        for (String name : List.of("RENAME", "FORMAT", "CODE_ACTION")) {
            var operation = operations.getAsJsonObject(name);
            assertTrue(name, operation.get("transport").getAsBoolean());
            assertEquals(name, registered, operation.get("providerRegistered").getAsBoolean());
            assertEquals(name, registered, operation.get("available").getAsBoolean());
        }
        for (String name : PROVIDERS) assertEquals(name, registered, advertised(capabilities, name));
    }
    private static boolean advertised(JsonObject capabilities, String name) {
        return capabilities.has(name) && capabilities.get(name).getAsBoolean();
    }

    private void synchronize(Wire wire, JsonObject row) throws Exception {
        String id = row.get("id").getAsString(), uri = "file:///sync/" + id + "😀", text = row.get("open").getAsString();
        int version = 1;
        open(wire, uri, version, text);
        for (var element : row.getAsJsonArray("steps")) {
            var step = element.getAsJsonObject();
            if (step.has("reopen")) {
                close(wire, uri);
                text = step.get("reopen").getAsString(); version = step.get("version").getAsInt();
                open(wire, uri, version, text);
            } else {
                wire.notify("textDocument/didChange", Map.of("textDocument", Map.of("uri", uri, "version", step.get("version")), "contentChanges", step.get("changes")));
                if (!step.get("text").isJsonNull()) {
                    version = step.get("version").getAsInt(); text = step.get("text").getAsString();
                    checkReparse(wire, id, uri, version, text);
                }
            }
            assertEquals(id + " step " + step, "text:" + version + ":" + text, observe(wire, uri));
            assertTrue(id + ": rejected changes publish nothing", wire.pending.isEmpty());
        }
        close(wire, uri);
    }
    /** The edited document's diagnostics equal those of the same text opened whole. */
    private static void checkReparse(Wire wire, String id, String uri, int version, String text) throws Exception {
        var edited = wire.notification("textDocument/publishDiagnostics");
        assertEquals(id, uri, edited.get("uri").getAsString());
        assertEquals(id, version, edited.get("version").getAsInt());
        var fresh = JsonParser.parseString(open(wire, "file:///fresh", 1, text).getAsJsonArray("diagnostics").toString().replace("file:///fresh", uri));
        close(wire, "file:///fresh");
        assertEquals(id + " " + text, fresh, edited.get("diagnostics"));
    }
    private void editRandomly(Wire wire) throws Exception {
        String uri = "file:///random", text = "<a>!";
        var random = new Random(1061);
        open(wire, uri, 1, text);
        for (int version = 2; version < 122; version++) {
            var changes = new ArrayList<Object>();
            for (int count = 1 + random.nextInt(3); count > 0; count--) {
                var points = boundaries(text);
                int first = random.nextInt(points.size()), second = Math.min(points.size() - 1, first + random.nextInt(4));
                var inserted = new StringBuilder();
                for (int length = random.nextInt(4); length > 0; length--) inserted.append(List.of("a", "😀", "\r", "\n", "\r\n", "<", ">!", "é").get(random.nextInt(8)));
                int[] start = points.get(first), end = points.get(second);
                changes.add(Map.of("text", inserted.toString(), "range", Map.of("start", Map.of("line", start[1], "character", start[2]), "end", Map.of("line", end[1], "character", end[2]))));
                text = text.substring(0, start[0]) + inserted + text.substring(end[0]);
            }
            wire.notify("textDocument/didChange", Map.of("textDocument", Map.of("uri", uri, "version", version), "contentChanges", changes));
            checkReparse(wire, "random " + version + " " + changes, uri, version, text);
            assertEquals("text:" + version + ":" + text, observe(wire, uri));
        }
        close(wire, uri);
    }
    /** Independent enumeration of [UTF-16 offset, line, character] for every legal position. */
    private static List<int[]> boundaries(String text) {
        var result = new ArrayList<int[]>();
        int line = 0, character = 0;
        for (int offset = 0; offset <= text.length(); offset++) {
            boolean insideCrlf = offset > 0 && offset < text.length() && text.charAt(offset - 1) == '\r' && text.charAt(offset) == '\n';
            boolean insidePair = offset < text.length() && Character.isLowSurrogate(text.charAt(offset));
            if (!insideCrlf && !insidePair) result.add(new int[] {offset, line, character});
            if (offset == text.length()) break;
            char unit = text.charAt(offset);
            if (unit == '\n' || unit == '\r' && !(offset + 1 < text.length() && text.charAt(offset + 1) == '\n')) { line++; character = 0; }
            else character++;
        }
        return result;
    }
    private static String observe(Wire wire, String uri) throws Exception {
        for (var item : wire.requestArray("textDocument/completion", Map.of("textDocument", Map.of("uri", uri), "position", Map.of("line", 0, "character", 0)))) {
            String label = item.getAsJsonObject().get("label").getAsString();
            if (label.startsWith("text:")) return label;
        }
        throw new AssertionError("observation item missing");
    }

    private static void requestEdit(Wire wire, JsonObject row, boolean versioned) throws Exception {
        String id = row.get("id").getAsString(), uri = "file:///edits/" + id + "😀";
        boolean opened = !row.get("text").isJsonNull();
        if (opened) open(wire, uri, 7, row.get("text").getAsString());
        var params = row.getAsJsonObject("params").deepCopy();
        params.add("textDocument", object("uri", uri));
        var response = wire.response(row.get("method").getAsString(), params);
        if (row.has("error")) assertEquals(id, row.get("error").getAsInt(), response.getAsJsonObject("error").get("code").getAsInt());
        else {
            assertFalse(id + response, response.has("error"));
            assertEquals(id, expected(row.get("expected"), uri, 7, versioned), response.get("result"));
        }
        assertTrue(id, wire.pending.isEmpty());
        if (opened) close(wire, uri);
    }
    /** Give the fixture's plain edit lists their document identity in the negotiated WorkspaceEdit form. */
    private static JsonElement expected(JsonElement value, String uri, int version, boolean versioned) {
        if (value.isJsonArray()) {
            var result = new JsonArray();
            for (var item : value.getAsJsonArray()) {
                var copy = item.getAsJsonObject().deepCopy();
                if (copy.has("data")) {
                    copy.add("edit", workspaceEdit(copy.remove("edits"), uri, version, versioned));
                    copy.getAsJsonObject("data").addProperty("uri", uri);
                    copy.getAsJsonObject("data").addProperty("version", Integer.toString(version));
                }
                result.add(copy);
            }
            return result;
        }
        return value.isJsonNull() ? value : workspaceEdit(value.getAsJsonObject().get("edits"), uri, version, versioned);
    }
    private static JsonObject workspaceEdit(JsonElement edits, String uri, int version, boolean versioned) {
        var result = new JsonObject();
        if (versioned) {
            var document = object("uri", uri); document.addProperty("version", version);
            var change = new JsonObject(); change.add("textDocument", document); change.add("edits", edits);
            var changes = new JsonArray(); changes.add(change);
            result.add("documentChanges", changes);
        } else {
            var changes = new JsonObject(); changes.add(uri, edits);
            result.add("changes", changes);
        }
        return result;
    }
    private static void changeBetweenRequests(Wire wire, boolean versioned) throws Exception {
        String uri = "file:///edits/version";
        open(wire, uri, 1, "<foo>!");
        wire.notify("textDocument/didChange", JsonParser.parseString("{\"textDocument\":{\"uri\":\"" + uri + "\",\"version\":5},\"contentChanges\":[{\"text\":\"😀 \",\"range\":{\"start\":{\"line\":0,\"character\":1},\"end\":{\"line\":0,\"character\":1}}}]}"));
        wire.notification("textDocument/publishDiagnostics");
        wire.notify("textDocument/didChange", Map.of("textDocument", Map.of("uri", uri, "version", 3), "contentChanges", List.of(Map.of("text", "<stale>!"))));
        var edits = JsonParser.parseString("[{\"range\":{\"start\":{\"line\":0,\"character\":4},\"end\":{\"line\":0,\"character\":7}},\"newText\":\"z\"}]");
        var params = parameters(uri); params.add("position", JsonParser.parseString("{\"line\":0,\"character\":5}"));
        assertEquals(workspaceEdit(edits, uri, 5, versioned), result(wire, "rename", params));
        close(wire, uri);
        assertEquals(JsonNull.INSTANCE, result(wire, "rename", params));
    }
    private static void selectProfiles(Wire wire) throws Exception {
        String uri = "file:///edits/profile";
        open(wire, uri, 1, "<a  b>!");
        String profile = Files.readString(ROOT.resolve("language-profiles/java/profile.tsv")).replace("Java21", "Emoji").replace("CompilationUnit", "Root");
        for (var allowed : List.of(Set.of(), Set.of("RENAME"), Set.of("FORMAT", "CODE_ACTION"))) {
            String tsv = profile;
            for (Object name : allowed) tsv = tsv.replace("capability\t" + name + "\tUNSUPPORTED", "capability\t" + name + "\tEXTERNAL");
            var capabilities = wire.request("unlaxer/configure", Map.of("initializationOptions", Map.of("languageProfile", Map.of("tsv", tsv, "entry", "Root")))).getAsJsonObject("capabilities");
            var names = List.of("RENAME", "FORMAT", "CODE_ACTION");
            for (int index = 0; index < 3; index++) {
                boolean selected = allowed.contains(names.get(index));
                assertEquals(names.get(index), selected, advertised(capabilities, PROVIDERS.get(index)));
                var value = result(wire, List.of("rename", "formatting", "codeAction").get(index), parameters(uri));
                assertEquals(names.get(index) + value, selected, !value.equals(index == 0 ? JsonNull.INSTANCE : new JsonArray()));
            }
        }
        close(wire, uri);
    }
    /** One request body valid for all three methods. */
    private static JsonObject parameters(String uri) {
        return JsonParser.parseString("{\"textDocument\":{\"uri\":\"" + uri + "\"},\"position\":{\"line\":0,\"character\":1},\"newName\":\"z\",\"options\":{\"tabSize\":2,\"insertSpaces\":true},"
            + "\"range\":{\"start\":{\"line\":0,\"character\":1},\"end\":{\"line\":0,\"character\":2}},\"context\":{\"diagnostics\":[]}}").getAsJsonObject();
    }
    private static JsonElement result(Wire wire, String method, JsonObject params) throws Exception {
        var response = wire.response("textDocument/" + method, params);
        assertFalse(response.toString(), response.has("error"));
        return response.get("result");
    }
    private static void stop(Wire wire) throws Exception {
        wire.response("shutdown", null);
        for (String method : List.of("rename", "formatting", "codeAction"))
            assertEquals(-32600, wire.response("textDocument/" + method, parameters("file:///none")).getAsJsonObject("error").get("code").getAsInt());
        wire.notify("exit", null);
        org.unlaxer.dsl.TestProcesses.awaitExit(wire.process, 5, TimeUnit.SECONDS, "exit stops without EOF");
        assertEquals(0, wire.process.exitValue());
    }
    private static JsonObject open(Wire wire, String uri, int version, String text) throws Exception {
        wire.notify("textDocument/didOpen", Map.of("textDocument", Map.of("uri", uri, "languageId", "emoji", "version", version, "text", text)));
        return wire.notification("textDocument/publishDiagnostics");
    }
    private static void close(Wire wire, String uri) throws Exception {
        wire.notify("textDocument/didClose", Map.of("textDocument", Map.of("uri", uri)));
        wire.notification("textDocument/publishDiagnostics");
    }
    private static JsonObject object(String key, String value) { var result = new JsonObject(); result.addProperty(key, value); return result; }
    private static String resource(String name) throws IOException {
        return Files.readString(Path.of("src/test/resources/classic-lsp-edits", name));
    }
    private void run(List<String> command) throws Exception {
        var builder = org.unlaxer.dsl.TestProcesses.builder(command).directory(ROOT.toFile()).redirectErrorStream(true);
        builder.environment().put("CARGO_INCREMENTAL", "0"); builder.environment().put("CARGO_TARGET_DIR", ROOT.resolve("rust/target").toString());
        Path log = temporary.newFile().toPath(); builder.redirectOutput(log.toFile()); var process = builder.start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, 300, TimeUnit.SECONDS, "command timeout: " + command); assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue()); }
        finally { if (process.isAlive()) process.destroyForcibly(); }
    }
}
