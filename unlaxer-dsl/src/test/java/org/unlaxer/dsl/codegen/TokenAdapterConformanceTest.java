package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;
import java.io.StringWriter;
import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.TimeUnit;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import javax.tools.ToolProvider;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.StringSource;
import org.unlaxer.context.ParseContext;
import org.unlaxer.dsl.PortabilityCheck;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;

/** Custom ID and independently compiled host implementations, not just built-in aliases. */
public class TokenAdapterConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    @Test public void customBindingsCompileAndPreserveCursorsCapturesSpansAndRollback() throws Exception {
        if (!Boolean.getBoolean("rustConformance")) System.out.println(
            "[assumption] TokenAdapterConformanceTest requires -DrustConformance=true");
        assumeTrue(Boolean.getBoolean("rustConformance"));
        Path fixtures = repo.resolve("spec-corpus/token-adapters");
        JsonArray corpus = JsonParser.parseString(Files.readString(fixtures.resolve("runtime.json"))).getAsJsonArray();
        Path library = temporary.getRoot().toPath().resolve("libunlaxer_runtime.rlib");
        success(run(List.of("rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime",
            repo.resolve("rust/unlaxer-runtime/src/lib.rs").toString(), "-o", library.toString()), "", false));
        success(run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator"), "", false));
        Path nativeGenerator = repo.resolve("rust/target/debug/unlaxer");
        List<String> report = new ArrayList<>(List.of("fixture\tinput_json\tprefix\tast\tresult"));
        System.clearProperty("token.adapter.probe.loaded");
        boolean first = true;
        for (var fixtureValue : corpus) {
            JsonObject fixture = fixtureValue.getAsJsonObject();
            String name = fixture.get("name").getAsString();
            String source = Files.readString(fixtures.resolve("custom.ubnf"))
                .replace("grammar Custom {", "grammar Custom { @package: adapter.probe\n")
                .replace("Root ::= WORD @value;", "Root ::= " + fixture.get("body").getAsString() + ";");
            if (fixture.has("alias")) source = source.replace("token WORD =",
                "token " + fixture.get("alias").getAsString() + " =");
            if (fixture.has("whitespace")) source = source.replace("@package: adapter.probe",
                "@package: adapter.probe\n @whitespace: javaStyle");
            assertTrue(name, PortabilityCheck.check(source).portable());
            GrammarDecl grammar = UBNFMapper.parse(source).grammars().get(0);
            var emitted = new RustBackend().generate(grammar);
            Path directory = temporary.newFolder().toPath();
            Path input = directory.resolve("Custom.ubnf");
            Files.writeString(input, source);
            Path generated = directory.resolve("generated");
            success(run(List.of(nativeGenerator.toString(), "generate", "--grammar", input.toString(),
                "--output", generated.toString()), "", true));
            for (var file : emitted) assertEquals(name + "/" + file.relativePath(), file.content(),
                Files.readString(generated.resolve(file.relativePath())));
            Path main = directory.resolve("main.rs");
            Files.writeString(main, rustProbe());
            Path binary = directory.resolve("probe");
            success(run(List.of("rustc", "--edition=2021", "--extern", "unlaxer_runtime=" + library,
                main.toString(), "-o", binary.toString()), "", false));
            JsonArray cases = fixture.getAsJsonArray("cases");
            String inputs = String.join("\n", cases.asList().stream().map(row -> HexFormat.of().formatHex(
                row.getAsJsonObject().get("input").getAsString().getBytes(StandardCharsets.UTF_8))).toList()) + "\n";
            Run rust = run(List.of(binary.toString()), inputs, true);
            success(rust);
            List<String> results = rust.output().lines().toList();
            assertEquals(cases.size(), results.size());
            try (URLClassLoader loader = compileJava(grammar)) {
                if (first) {
                    assertNull("declarations/check/codegen must not initialize the host parser",
                        System.getProperty("token.adapter.probe.loaded"));
                    first = false;
                }
                Parser parser = (Parser) loader.loadClass("adapter.probe.CustomParsers").getMethod("getRootParser").invoke(null);
                Class<?> mapper = loader.loadClass("adapter.probe.CustomMapper");
                for (int index = 0; index < cases.size(); index++) {
                    JsonObject row = cases.get(index).getAsJsonObject();
                    String text = row.get("input").getAsString();
                    JsonObject actualRust = JsonParser.parseString(results.get(index)).getAsJsonObject();
                    JsonArray prefix = new JsonArray();
                    try (var context = new ParseContext(StringSource.createRootSource(text))) {
                        prefix.add(parser.parse(context).isSucceeded());
                        prefix.add(context.getConsumedPosition().value());
                        prefix.add(context.getMatchedPosition().value());
                    }
                    assertEquals(name + "/" + text, row.get("prefix"), prefix);
                    assertEquals(prefix, actualRust.get("prefix"));
                    boolean accepted = row.has("span");
                    Optional<?> diagnostic = (Optional<?>) mapper.getMethod("diagnose", String.class).invoke(null, text);
                    assertEquals(accepted, diagnostic.isEmpty());
                    JsonElement ast = JsonNull.INSTANCE;
                    if (accepted) {
                        Object mapped = mapper.getMethod("parseWithSourceMap", String.class).invoke(null, text);
                        Object node = mapped.getClass().getMethod("ast").invoke(mapped);
                        ast = canonical(node, mapped);
                        JsonObject expected = new JsonObject();
                        expected.addProperty("type", "Value");
                        expected.add("span", row.get("span"));
                        JsonObject fields = new JsonObject();
                        fields.add("value", row.get("value"));
                        expected.add("fields", fields);
                        assertEquals(name + "/" + text, expected, ast);
                    }
                    assertEquals(name + "/" + text, ast, actualRust.get("ast"));
                    report.add(name + "\t" + row.get("input") + "\t" + prefix + "\t" + ast + "\tequal");
                }
            }
        }
        assertEquals("true", System.getProperty("token.adapter.probe.loaded"));
        Files.write(Path.of("target/rust-token-adapter-runtime.tsv"), report);
    }

    private URLClassLoader compileJava(GrammarDecl grammar) throws Exception {
        List<JavaFileObject> units = new ArrayList<>();
        for (CodeGenerator generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator())) {
            var source = generator.generate(grammar);
            units.add(new SimpleJavaFileObject(URI.create("string:///" + source.packageName().replace('.', '/')
                + "/" + source.className() + ".java"), JavaFileObject.Kind.SOURCE) {
                @Override public CharSequence getCharContent(boolean ignored) { return source.source(); }
            });
        }
        Path output = temporary.newFolder().toPath();
        var compiler = ToolProvider.getSystemJavaCompiler();
        StringWriter diagnostics = new StringWriter();
        try (var files = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            boolean compiled = compiler.getTask(diagnostics, files, null,
                List.of("--release", "17", "-classpath", System.getProperty("java.class.path"), "-d", output.toString()),
                null, units).call();
            assertTrue(diagnostics.toString(), compiled);
        }
        return new URLClassLoader(new URL[] {output.toUri().toURL()}, getClass().getClassLoader());
    }

    private JsonElement canonical(Object value, Object mapped) throws Exception {
        if (value == null) return JsonNull.INSTANCE;
        if (value instanceof String text) return new JsonPrimitive(text);
        if (value instanceof Optional<?> optional) return canonical(optional.orElse(null), mapped);
        if (value instanceof List<?> values) {
            JsonArray result = new JsonArray();
            for (Object item : values) result.add(canonical(item, mapped));
            return result;
        }
        JsonObject result = new JsonObject();
        result.addProperty("type", value.getClass().getSimpleName());
        int[] span = (int[]) ((Optional<?>) mapped.getClass().getMethod("sourceSpanOf", Object.class)
            .invoke(mapped, value)).orElseThrow();
        JsonArray position = new JsonArray();
        position.add(span[0]); position.add(span[1]); result.add("span", position);
        JsonObject fields = new JsonObject();
        for (var component : value.getClass().getRecordComponents()) fields.add(component.getName(),
            canonical(component.getAccessor().invoke(value), mapped));
        result.add("fields", fields);
        return result;
    }

    private String rustProbe() {
        return """
            mod generated;
            use std::io::{self, BufRead};
            fn word_token(context: &mut unlaxer_runtime::ParseContext<'_>) -> unlaxer_runtime::ParseResult {
                context.parse(&unlaxer_runtime::Expr::Literal("😀"))?;
                context.parse(&unlaxer_runtime::Expr::Literal("x"))
            }
            fn main() {
                for line in io::stdin().lock().lines() {
                    let encoded = line.unwrap();
                    let bytes = (0..encoded.len()).step_by(2)
                        .map(|i| u8::from_str_radix(&encoded[i..i+2], 16).unwrap()).collect();
                    let input = String::from_utf8(bytes).unwrap();
                    let mut context = unlaxer_runtime::ParseContext::new(&input);
                    let ok = generated::parser::parse_context(&mut context).is_ok();
                    print!(r#"{{"prefix":[{},{},{}],"ast":"#, ok, context.position(), context.matched_position());
                    match generated::parser::parse_tree_detailed(&input) {
                        Ok(tree) => {
                            let ast = generated::mapper::map(&tree).unwrap();
                            drop(tree);
                            print!("{}", ast.canonical_json());
                        }
                        Err(_) => print!("null"),
                    }
                    println!("}}");
                }
            }
            """;
    }

    private record Run(int code, String output) {}
    private Run run(List<String> command, String input, boolean noJava) throws Exception {
        Path log = temporary.newFile().toPath();
        ProcessBuilder builder = org.unlaxer.dsl.TestProcesses.builder(command).redirectErrorStream(true).redirectOutput(log.toFile());
        if (noJava) { builder.environment().put("PATH", ""); builder.environment().put("JAVA_HOME", "/missing-java"); }
        Process process = builder.start();
        try {
            try (var stdin = process.getOutputStream()) { stdin.write(input.getBytes(StandardCharsets.UTF_8)); }
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 60, TimeUnit.SECONDS, "process timeout: " + command);
            return new Run(process.exitValue(), Files.readString(log));
        } finally {
            if (process.isAlive()) process.destroyForcibly();
        }
    }
    private void success(Run result) { assertEquals(result.output(), 0, result.code()); }
}
