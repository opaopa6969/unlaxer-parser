package org.unlaxer.dsl;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;
import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import java.util.stream.Collectors;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.bootstrap.*;

/** Rule modules (#1065): handwritten expectations through both generators and all CLIs. */
public class RuleModuleConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repository = Path.of("..").toAbsolutePath().normalize();

    @Test public void importedRulesKeepTheirSourcesAndPositions() throws Exception {
        for (var fixture : corpus("valid")) {
            String name = fixture.get("name").getAsString();
            Path directory = write(fixture), root = directory.resolve(root(fixture));
            String text = Files.readString(root);
            var original = UBNFMapper.parseWithSource(text);
            var linked = UBNFModuleLoader.resolveWithSource(original, root, UBNFPackageResolver.diskReader());
            assertTrue(name, original.sources().isEmpty());
            assertEquals(name, fixture.get("sources"), new Gson().toJsonTree(
                linked.sources().stream().map(UBNFSourceSnapshot.LinkedSource::id).toList()));
            var actual = new JsonArray();
            for (var rule : linked.importedRules()) {
                var row = new JsonObject();
                row.addProperty("rule", rule.rule());
                row.addProperty("source", rule.declaration().source().id());
                row.add("span", pair(rule.declaration().span().start(), rule.declaration().span().end()));
                row.add("utf16", pair(rule.declaration().utf16Start(), rule.declaration().utf16End()));
                row.add("reference", pair(rule.reference().start(), rule.reference().end()));
                actual.add(row);
            }
            assertEquals(name, fixture.get("imported"), actual);
            // Every node of every rule knows its own source; only root nodes have root spans.
            var rules = linked.ast().grammars().get(0).rules();
            var imported = linked.importedRules().stream().map(UBNFSourceSnapshot.ImportedRule::rule).toList();
            for (var rule : rules) {
                boolean root_ = !imported.contains(rule.name());
                assertEquals(name, root_, linked.spanOf(rule).isPresent());
                assertEquals(name, !root_, linked.importedOriginOf(rule).isPresent());
                var origin = linked.linkedOriginOf(rule).orElseThrow();
                assertTrue(name, origin.source().slice(origin.span()).contains(rule.name() + " ::="));
                for (var node : List.of(rule.body(), alternatives(rule).get(0), alternatives(rule).get(0).elements().get(0),
                        alternatives(rule).get(0).elements().get(0).element())) {
                    var inner = linked.linkedOriginOf(node).orElseThrow();
                    assertSame(name, origin.source(), inner.source());
                    assertTrue(name, origin.span().start() <= inner.span().start() && inner.span().end() <= origin.span().end());
                    assertEquals(name, root_, linked.spanOf(node).isPresent());
                }
            }
            for (var token : linked.ast().grammars().get(0).tokens()) if (token.name().startsWith("ImportedLexical")) {
                assertTrue(name, linked.spanOf(token).isEmpty());
                assertTrue(name, linked.importedOriginOf(token).map(origin -> origin.source().slice(origin.span()))
                    .orElseThrow().startsWith("token "));
            }
            // The original snapshot is not mutated.
            assertEquals(name, text, original.source());
            assertFalse(name, original.ast().grammars().get(0).imports().isEmpty());
        }
    }

    private static List<UBNFAST.SequenceBody> alternatives(UBNFAST.RuleDecl rule) {
        return rule.body() instanceof UBNFAST.ChoiceBody choice ? choice.alternatives() : List.of((UBNFAST.SequenceBody) rule.body());
    }

    @Test public void generatorsAgreeAndRecordImportedRules() throws Exception {
        Path generator = generator();
        for (var fixture : corpus("valid")) {
            String name = fixture.get("name").getAsString();
            Path directory = write(fixture), root = directory.resolve(root(fixture));
            Path javaOutput = directory.resolve("java-rust"), nativeOutput = directory.resolve("native-rust");
            var javaRun = java("generate", "--target", "rust", "--lsp", "--dap", "--grammar", root.toString(), "--output", javaOutput.toString());
            assertEquals(name + javaRun.err(), 0, javaRun.code());
            var nativeRun = run(generator, "generate", "--lsp", "--dap", "--grammar", root.toString(), "--output", nativeOutput.toString());
            assertEquals(name + nativeRun.err(), 0, nativeRun.code());
            assertEquals(name, tree(javaOutput), tree(nativeOutput));
            assertEquals(name, 0, run(generator, "generate", "--check", "--lsp", "--dap", "--grammar", root.toString(),
                "--output", javaOutput.toString()).code());
            String table = fixture.getAsJsonArray("imported").asList().stream().map(JsonElement::getAsJsonObject).map(row ->
                "    (" + row.get("rule") + ", " + row.get("source") + ", " + row.getAsJsonArray("span").get(0) + ", "
                + row.getAsJsonArray("span").get(1) + "),\n").collect(Collectors.joining("",
                "pub const UBNF_IMPORTED_RULES: &[(&str, &str, usize, usize)] = &[\n", "];\n"));
            assertTrue(name, Files.readString(nativeOutput.resolve("parser.rs")).endsWith(table));
            Path classes = directory.resolve("java");
            var flags = java("--grammar", root.toString(), "--output", classes.toString(), "--generators", "AST,Parser,Mapper");
            assertEquals(name + flags.err(), 0, flags.code());
            String parsers = Files.readString(classes.resolve(fixture.get("parsers").getAsString().replace('.', '/') + "Parsers.java"));
            for (var row : fixture.getAsJsonArray("imported")) {
                var rule = row.getAsJsonObject();
                assertTrue(name, parsers.contains("new UbnfImportedRule(" + rule.get("rule") + ", " + rule.get("source") + ", "
                    + rule.getAsJsonArray("span").get(0) + ", " + rule.getAsJsonArray("span").get(1) + ")"));
            }
            var javaInspect = java("deps", "inspect", "--grammar", root.toString());
            var nativeInspect = run(generator, "deps", "inspect", "--grammar", root.toString());
            assertEquals(name + javaInspect.err(), 0, javaInspect.code());
            assertEquals(name, javaInspect.out(), nativeInspect.out());
            assertTrue(name, PortabilityCheck.checkFile(root).portable());
        }
    }

    @Test public void rejectionsMatchAcrossClisAndKeepPreviousOutput() throws Exception {
        Path generator = generator();
        var fixtures = new ArrayList<>(corpus("invalid"));
        fixtures.addAll(corpus("rejected"));
        assertEquals(23, fixtures.size());
        for (var fixture : fixtures) {
            String name = fixture.get("name").getAsString();
            Path directory = write(fixture), root = directory.resolve("root.ubnf"), output = directory.resolve("output");
            Files.createDirectories(output);
            Files.writeString(output.resolve("mod.rs"), "// Generated by unlaxer RustBackend. Regenerate; do not edit.\n// previous\n");
            Files.writeString(output.resolve("kept.txt"), "kept");
            var before = tree(directory);
            String[] generate = {"generate", "--target", "rust", "--grammar", root.toString(), "--output", output.toString()};
            for (var result : List.of(java(generate), run(generator, generate))) {
                assertEquals(name + ": " + result.err(), fixture.get("exit").getAsInt(), result.code());
                assertEquals(name, "", result.out());
                if (fixture.has("stderr")) assertEquals(name,
                    fixture.get("stderr").getAsString().replace("${DIR}", directory.toString()) + "\n", result.err());
                else {
                    var notes = result.err().lines().filter(line -> line.startsWith("note: ")).toList();
                    assertEquals(name, fixture.get("notes"), new Gson().toJsonTree(notes));
                }
            }
            var flags = java("--grammar", root.toString(), "--output", output.toString(), "--generators", "Parser");
            assertNotEquals(name, 0, flags.code());
            if (fixture.has("stderr")) assertTrue(name + ": " + flags.err(), flags.err().contains(
                fixture.get("stderr").getAsString().replace("${DIR}", directory.toString())));
            else assertTrue(name + ": " + flags.err(), flags.err().contains(
                fixture.getAsJsonArray("notes").get(0).getAsString().replace("note: rule Item is ", "(") + ")"));
            String[] check = {"check", "--target", "rust", "--format", "json", "--grammar", root.toString()};
            var javaCheck = java(check);
            assertEquals(name, fixture.get("check"), JsonParser.parseString(javaCheck.out()));
            var nativeCheck = run(generator, check);
            assertEquals(name, javaCheck.out(), nativeCheck.out());
            assertEquals(name, 3, javaCheck.code());
            assertEquals(name, 3, nativeCheck.code());
            assertEquals(name, before, tree(directory));
        }
    }

    private static JsonArray pair(int start, int end) {
        var result = new JsonArray();
        result.add(start); result.add(end);
        return result;
    }
    private static String root(JsonObject fixture) {
        return fixture.has("root") ? fixture.get("root").getAsString() : "root.ubnf";
    }
    private List<JsonObject> corpus(String kind) throws Exception {
        return JsonParser.parseString(Files.readString(repository.resolve("spec-corpus/rule-modules/corpus.json")))
            .getAsJsonObject().getAsJsonArray(kind).asList().stream().map(JsonElement::getAsJsonObject).toList();
    }
    private Path write(JsonObject fixture) throws Exception {
        Path directory = temporary.newFolder().toPath().toRealPath();
        for (var file : fixture.getAsJsonObject("files").entrySet()) {
            Path path = directory.resolve(file.getKey());
            Files.createDirectories(path.getParent());
            Files.writeString(path, file.getValue().getAsString());
        }
        if (Files.exists(directory.resolve("ubnf.json"))) UBNFPackageResolver.resolve(directory.resolve("ubnf.json"));
        return directory;
    }
    private static Map<String, String> tree(Path directory) throws Exception {
        var result = new TreeMap<String, String>();
        try (var files = Files.walk(directory)) {
            for (var file : files.filter(Files::isRegularFile).toList())
                result.put(directory.relativize(file).toString(), Files.readString(file));
        }
        return result;
    }
    private Path generator() throws Exception {
        if (!Boolean.getBoolean("rustConformance")) System.out.println("[assumption] rule modules require -DrustConformance=true");
        assumeTrue(Boolean.getBoolean("rustConformance"));
        var build = run(Path.of("cargo"), "build", "--locked", "--manifest-path", repository.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator");
        assertEquals(build.err(), 0, build.code());
        return repository.resolve("rust/target/debug/unlaxer");
    }
    private record Result(int code, String out, String err) {}
    private static Result java(String... args) {
        var out = new ByteArrayOutputStream();
        var err = new ByteArrayOutputStream();
        int code = CodegenMain.run(args, new PrintStream(out, true, StandardCharsets.UTF_8),
            new PrintStream(err, true, StandardCharsets.UTF_8));
        return new Result(code, out.toString(StandardCharsets.UTF_8), err.toString(StandardCharsets.UTF_8));
    }
    private Result run(Path program, String... args) throws Exception {
        var command = new ArrayList<>(List.of(program.toString()));
        command.addAll(List.of(args));
        Path out = temporary.newFile().toPath(), err = temporary.newFile().toPath();
        Process process = TestProcesses.builder(command).redirectOutput(out.toFile()).redirectError(err.toFile()).start();
        try {
            process.getOutputStream().close();
            assertTrue("timeout: " + command, process.waitFor(300, TimeUnit.SECONDS));
            return new Result(process.exitValue(), Files.readString(out), Files.readString(err));
        } finally {
            process.destroyForcibly();
        }
    }
}
