package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;
import java.io.StringWriter;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.stream.Collectors;
import javax.tools.ToolProvider;
import org.junit.*;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/**
 * Self-hosting (#1069): the parser and mapper generated from {@code ubnf.ubnf} read that grammar and
 * the generators produce the same parser and mapper from what they read, in Java and in Rust.
 */
public class UbnfSelfHostingTest {
    @ClassRule public static final TemporaryFolder temporary = new TemporaryFolder();
    private static final Path GRAMMAR = Path.of("grammar/ubnf.ubnf");
    private static URLClassLoader loader;

    @BeforeClass public static void compileTheGeneratedFrontend() throws Exception {
        Path sources = temporary.newFolder().toPath(), output = temporary.newFolder().toPath();
        for (var file : java(UBNFMapper.parse(Files.readString(GRAMMAR)).grammars().get(0)).entrySet())
            Files.writeString(sources.resolve(file.getKey() + ".java"), file.getValue());
        var compiler = ToolProvider.getSystemJavaCompiler();
        var diagnostics = new StringWriter();
        try (var files = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8); var paths = Files.list(sources)) {
            boolean success = compiler.getTask(diagnostics, files, null,
                List.of("--release", GeneratedJavaRelease.EVALUATOR_RELEASE_OPTION, "-classpath", System.getProperty("java.class.path"), "-d", output.toString()), null,
                files.getJavaFileObjectsFromPaths(paths.toList())).call();
            assertTrue(diagnostics.toString(), success);
        }
        loader = new URLClassLoader(new URL[] {output.toUri().toURL()}, UbnfSelfHostingTest.class.getClassLoader());
    }
    @AfterClass public static void close() throws Exception { if (loader != null) loader.close(); }

    private static Map<String, String> java(GrammarDecl grammar) {
        return java.util.stream.Stream.of(new ASTGenerator(), new ParserGenerator(), new MapperGenerator(),
                GeneratedJavaRelease.evaluatorGenerator())
            .map(generator -> generator.generate(grammar))
            .collect(Collectors.toMap(CodeGenerator.GeneratedSource::className, CodeGenerator.GeneratedSource::source));
    }

    @Test public void theGeneratedFrontendRegeneratesItself() throws Exception {
        String source = Files.readString(GRAMMAR);
        var before = UBNFMapper.parse(source).grammars().get(0);
        var after = UbnfSelfHostingBridge.file(read(source).orElseThrow()).grammars().get(0);
        assertEquals(before, after);
        assertEquals(java(before), java(after));
        assertEquals(new RustBackend().generate(before), new RustBackend().generate(after));
    }

    @Test public void theGeneratedFrontendAgreesWithTheBootstrapFrontend() throws Exception {
        var cases = cases("valid");
        assertEquals(13, cases.size());
        for (var fixture : cases) {
            String name = fixture.get("name").getAsString(), source = fixture.get("source").getAsString();
            var tree = read(source);
            assertTrue(name, tree.isPresent());
            assertEquals(name, UBNFMapper.parse(source), UbnfSelfHostingBridge.file(tree.get()));
            if (fixture.has("nodes")) {
                var nodes = new JsonArray();
                var types = fixture.getAsJsonArray("nodes").asList().stream()
                    .map(node -> node.getAsJsonArray().get(0).getAsString()).collect(Collectors.toSet());
                nodes(tree.get(), types, nodes);
                assertEquals(name, fixture.get("nodes"), nodes);
            }
        }
    }

    @Test public void bothFrontendsRejectTheSameSources() throws Exception {
        var cases = cases("invalid");
        assertEquals(14, cases.size());
        for (var fixture : cases) {
            String name = fixture.get("name").getAsString(), source = fixture.get("source").getAsString();
            assertThrows(name, IllegalArgumentException.class, () -> UBNFMapper.parse(source));
            assertTrue(name, read(source).isEmpty());
        }
    }

    /** The frontend generated for Rust reads the same trees, with the same positions. */
    @Test public void theRustFrontendReadsTheSameTrees() throws Exception {
        if (!Boolean.getBoolean("rustConformance")) System.out.println("[assumption] self-hosting requires -DrustConformance=true");
        assumeTrue(Boolean.getBoolean("rustConformance"));
        Path directory = temporary.newFolder().toPath(), library = directory.resolve("libunlaxer_runtime.rlib");
        run(null, "rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime",
            "../rust/unlaxer-runtime/src/lib.rs", "-o", library.toString());
        for (var file : new RustBackend().generate(UBNFMapper.parse(Files.readString(GRAMMAR)).grammars().get(0))) {
            Path path = directory.resolve("generated").resolve(file.relativePath());
            Files.createDirectories(path.getParent());
            Files.writeString(path, file.content());
        }
        Files.writeString(directory.resolve("main.rs"), """
            mod generated;
            fn main() {
                for path in std::env::args().skip(1) {
                    match generated::parser::parse_tree(&std::fs::read_to_string(path).unwrap()) {
                        Ok(tree) => println!("{}", generated::mapper::map(&tree).unwrap().canonical_json()),
                        Err(_) => println!("null"),
                    }
                }
            }
            """);
        run(null, "rustc", "--edition=2021", "--extern", "unlaxer_runtime=" + library,
            directory.resolve("main.rs").toString(), "-o", directory.resolve("probe").toString());
        var fixtures = new ArrayList<>(cases("valid"));
        fixtures.addAll(cases("invalid"));
        var sources = new ArrayList<>(fixtures.stream().map(fixture -> fixture.get("source").getAsString()).toList());
        sources.add(Files.readString(GRAMMAR));
        var command = new ArrayList<>(List.of(directory.resolve("probe").toString()));
        for (int i = 0; i < sources.size(); i++) {
            Path path = directory.resolve(i + ".ubnf");
            Files.writeString(path, sources.get(i));
            command.add(path.toString());
        }
        Path rows = directory.resolve("rows");
        run(rows, command.toArray(String[]::new));
        var trees = Files.readString(rows).lines().map(JsonParser::parseString).toList();
        assertEquals(sources.size(), trees.size());
        for (int i = 0; i < sources.size(); i++)
            assertEquals(sources.get(i), read(sources.get(i)).<JsonElement>map(tree -> tree).orElse(JsonNull.INSTANCE), trees.get(i));
    }

    private static void run(Path output, String... command) throws Exception {
        var builder = new ProcessBuilder(command).redirectErrorStream(true);
        Path log = output == null ? temporary.newFile().toPath() : output;
        var process = builder.redirectOutput(log.toFile()).start();
        process.getOutputStream().close();
        org.unlaxer.dsl.TestProcesses.awaitExit(process, 5, java.util.concurrent.TimeUnit.MINUTES);
        assertEquals(Files.readString(log), 0, process.exitValue());
    }

    private static List<JsonObject> cases(String kind) throws Exception {
        var result = new ArrayList<>(JsonParser.parseString(Files.readString(Path.of("../spec-corpus/ubnf-self-hosting/cases.json"))).getAsJsonObject()
            .getAsJsonArray(kind).asList().stream().map(JsonElement::getAsJsonObject).toList());
        if (kind.equals("valid")) {
            // #1215: 生成した Java / Rust の frontend にも同じ宣言順の入力を渡す。
            var order = JsonParser.parseString(Files.readString(Path.of("../spec-corpus/token-declaration-order.json"))).getAsJsonArray();
            assertEquals(5, order.size());
            for (var item : order) {
                var row = item.getAsJsonObject().deepCopy();
                row.add("name", row.get("id"));
                result.add(row);
            }
        }
        return result;
    }

    private static void nodes(JsonElement value, Set<String> types, JsonArray out) {
        if (value.isJsonArray()) value.getAsJsonArray().forEach(item -> nodes(item, types, out));
        if (!value.isJsonObject()) return;
        var node = value.getAsJsonObject();
        if (types.contains(node.get("type").getAsString())) {
            var row = new JsonArray();
            row.add(node.get("type"));
            row.addAll(node.getAsJsonArray("span"));
            out.add(row);
        }
        node.getAsJsonObject("fields").entrySet().forEach(field -> nodes(field.getValue(), types, out));
    }

    /** What the generated frontend reads, as the canonical JSON of the generated Rust AST. */
    private static Optional<JsonObject> read(String source) throws Exception {
        var mapper = loader.loadClass("org.unlaxer.dsl.bootstrap.generated.UBNFMapper");
        if (((Optional<?>) mapper.getMethod("diagnose", String.class).invoke(null, source)).isPresent()) return Optional.empty();
        Object mapped = mapper.getMethod("parseWithSourceMap", String.class).invoke(null, source);
        return Optional.of(canonical(mapped.getClass().getMethod("ast").invoke(mapped), mapped).getAsJsonObject());
    }

    private static JsonElement canonical(Object value, Object mapped) throws Exception {
        if (value == null) return JsonNull.INSTANCE;
        if (value instanceof String text) return new JsonPrimitive(text);
        if (value instanceof Optional<?> optional) return canonical(optional.orElse(null), mapped);
        if (value instanceof List<?> values) {
            var result = new JsonArray();
            for (Object item : values) result.add(canonical(item, mapped));
            return result;
        }
        var result = new JsonObject();
        result.addProperty("type", value.getClass().getSimpleName());
        int[] span = (int[]) ((Optional<?>) mapped.getClass().getMethod("sourceSpanOf", Object.class).invoke(mapped, value)).orElseThrow();
        var range = new JsonArray();
        range.add(span[0]); range.add(span[1]);
        result.add("span", range);
        var fields = new JsonObject();
        for (var component : value.getClass().getRecordComponents())
            fields.add(component.getName(), canonical(component.getAccessor().invoke(value), mapped));
        result.add("fields", fields);
        return result;
    }
}
