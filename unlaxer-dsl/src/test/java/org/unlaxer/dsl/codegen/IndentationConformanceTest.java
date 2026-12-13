package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.io.File;
import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import javax.tools.ToolProvider;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.dsl.PortabilityCheck;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.CodeGenerator.GeneratedSource;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;

/**
 * #1113 layout stages: the same inputs against hand-derived oracles (spec-corpus/indentation,
 * spec-corpus/automatic-semicolon and spec-corpus/tsx) in generated Java, generated Rust and
 * native Rust emission, under both memoization settings.
 */
public class IndentationConformanceTest {
    /** Corpus directories of the layout stages, in evidence order. */
    private static final List<String> STAGES = List.of("indentation", "automatic-semicolon", "tsx");
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    private JsonArray corpus(String stage, String file) throws Exception {
        return JsonParser.parseString(Files.readString(repo.resolve("spec-corpus/" + stage + "/" + file))).getAsJsonArray();
    }
    private JsonArray corpus(String file) throws Exception {
        var all = new JsonArray();
        // TSX adds no grammar setting, so it has no invalid-grammar corpus.
        for (String stage : STAGES) if (Files.exists(repo.resolve("spec-corpus/" + stage + "/" + file))) all.addAll(corpus(stage, file));
        return all;
    }
    private static String packageOf(GrammarDecl grammar) {
        return grammar.settings().stream().filter(setting -> setting.key().equals("package"))
            .map(setting -> ((org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue) setting.value()).value()).findFirst().orElseThrow();
    }
    private static boolean layoutCode(String code) { return code.startsWith("E-INDENTATION-") || code.startsWith("E-ASI-"); }

    @Test public void javaMatchesAuthoredOracles() throws Exception {
        var report = new ArrayList<>(List.of("fixture\tcase\tobserved"));
        for (var fixture : corpus("corpus.json")) {
            var f = fixture.getAsJsonObject();
            GrammarDecl grammar = UBNFMapper.parse(f.get("grammar").getAsString()).grammars().get(0);
            GrammarValidator.validateOrThrow(grammar);
            assertTrue(f.get("name") + " portable", PortabilityCheck.check(f.get("grammar").getAsString()).portable());
            try (var loader = compileJava(grammar)) {
                for (var c : f.getAsJsonArray("cases")) {
                    var row = c.getAsJsonObject();
                    String name = f.get("name").getAsString() + "/" + row.get("name").getAsString();
                    var observed = javaObservation(loader, packageOf(grammar), row.get("input").getAsString());
                    assertOracle(name, row, observed);
                    report.add(f.get("name").getAsString() + "\t" + row.get("name").getAsString() + "\t" + observed);
                }
            }
        }
        Files.createDirectories(Path.of("target"));
        Files.write(Path.of("target/indentation-java.tsv"), report);
    }

    /** The indentation stack is parse-local: a stack left by a failed block never leaks to a later parse. */
    @Test public void blockRestoresTheCallerStack() throws Exception {
        var f = corpus("indentation", "corpus.json").get(1).getAsJsonObject();
        GrammarDecl grammar = UBNFMapper.parse(f.get("grammar").getAsString()).grammars().get(0);
        try (var loader = compileJava(grammar)) {
            var parser = (Parser) loader.loadClass(packageOf(grammar) + ".InputParsers").getMethod("getRootParser").invoke(null);
            for (var memo : Memoization.values()) {
                try (var context = ParseContext.withOptions(org.unlaxer.StringSource.createRootSource("if a:\n  b!\nc"),
                        ParseOptions.withMemoization(memo))) {
                    assertTrue(parser.parse(context).isSucceeded());
                    assertNull("no open level after the parse", context.getGlobalScopeTreeMap().get(org.unlaxer.Name.of(org.unlaxer.dsl.runtime.Indentation.class)));
                }
            }
        }
    }

    /** #197: without the settings the four names are ordinary, and generation does not change. */
    @Test public void namesStayOrdinaryWithoutTheSetting() throws Exception {
        String source = """
            grammar Plain {
             @package: example.plain
             @whitespace: none
             token INDENT = org.unlaxer.parser.clang.IdentifierParser
             @root @mapping(Lines, params=[first, rest])
             Lines ::= INDENT @first { NEWLINE INDENT @rest } ;
             NEWLINE ::= ASI ;
             ASI ::= ';' ;
            }
            """;
        GrammarDecl grammar = UBNFMapper.parse(source).grammars().get(0);
        assertFalse(Indentations.enabled(grammar));
        assertTrue(Indentations.reserved(grammar).isEmpty());
        assertTrue(Indentations.problems(grammar).isEmpty());
        assertTrue(GrammarValidator.validate(grammar).toString(), GrammarValidator.validate(grammar).isEmpty());
        for (CodeGenerator generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator()))
            assertFalse(generator.getClass().getSimpleName(), generator.generate(grammar).source().contains("org.unlaxer.dsl.runtime.Indentation"));
        for (var file : new RustBackend().generate(grammar)) {
            assertFalse(file.relativePath(), file.content().contains("Indentation") || file.content().contains("AutomaticSemicolon"));
        }
    }

    @Test public void invalidGrammarsHaveTheSameDiagnosticsInJavaAndRust() throws Exception {
        boolean rust = Boolean.getBoolean("rustConformance");
        Path binary = repo.resolve("rust/target/debug/unlaxer"), folder = temporary.newFolder().toPath();
        if (rust) success(run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator"), ""));
        var report = new ArrayList<>(List.of("case\tcode\tsubject\tspan\tjava_rust"));
        for (var fixture : corpus("invalid.json")) {
            var row = fixture.getAsJsonObject();
            String input = row.get("grammar").getAsString(), code = row.get("code").getAsString(), subject = row.get("subject").getAsString();
            GrammarDecl grammar = UBNFMapper.parse(input).grammars().get(0);
            var issues = GrammarValidator.validate(grammar).stream().filter(issue -> layoutCode(issue.code())).toList();
            assertEquals(row.get("name") + " validator", List.of(code + ": " + subject), issues.stream().map(issue -> issue.message()).toList());
            try { new ParserGenerator().generate(grammar); fail(row.get("name") + " Java generation must refuse"); }
            catch (IllegalArgumentException expected) { assertEquals(code + ": " + subject, expected.getMessage()); }
            var portability = PortabilityCheck.check(input).diagnostics().stream().filter(d -> layoutCode(d.code())).toList();
            assertEquals(row.get("name") + " one source diagnostic", 1, portability.size());
            var diagnostic = portability.get(0);
            assertEquals(code, diagnostic.code());
            assertEquals(subject, diagnostic.subject());
            int start = row.getAsJsonArray("span").get(0).getAsInt(), end = row.getAsJsonArray("span").get(1).getAsInt();
            assertEquals(row.get("name") + " span start", start, diagnostic.span().start());
            assertEquals(row.get("name") + " span end", end, diagnostic.span().end());
            if (rust) {
                Path ubnf = folder.resolve("invalid.ubnf");
                Files.writeString(ubnf, input);
                var nativeResult = run(List.of(binary.toString(), "check", "--target", "rust", "--grammar", ubnf.toString(), "--format", "json"), "");
                assertNotEquals("native rejects " + row.get("name"), 0, nativeResult.code());
                var nativeDiagnostics = JsonParser.parseString(nativeResult.output()).getAsJsonObject().getAsJsonArray("diagnostics").asList().stream()
                    .map(JsonElement::getAsJsonObject).filter(value -> layoutCode(value.get("code").getAsString())).toList();
                assertEquals(row.get("name") + " native: " + nativeResult.output(), 1, nativeDiagnostics.size());
                var value = nativeDiagnostics.get(0);
                assertEquals(code, value.get("code").getAsString());
                assertEquals(subject, value.get("subject").getAsString());
                assertEquals(start, value.getAsJsonObject("span").get("start").getAsInt());
                assertEquals(end, value.getAsJsonObject("span").get("end").getAsInt());
                var generated = run(List.of(binary.toString(), "generate", "--grammar", ubnf.toString(), "--output", folder.resolve("out-" + row.get("name").getAsString()).toString()), "");
                assertNotEquals("native generation refuses " + row.get("name"), 0, generated.code());
                assertTrue(generated.output(), generated.output().contains(code + ": " + subject));
                report.add(row.get("name").getAsString() + "\t" + code + "\t" + subject + "\t[" + start + "," + end + "]\tequal");
            }
        }
        if (rust) { Files.createDirectories(Path.of("target")); Files.write(Path.of("target/rust-indentation-invalid.tsv"), report); }
    }

    @Test public void rustAndNativeEmissionMatchJava() throws Exception {
        assumeTrue("enable with -DrustConformance=true (requires rustc/cargo)", Boolean.getBoolean("rustConformance"));
        Path runtime = temporary.getRoot().toPath().resolve("libunlaxer_runtime.rlib");
        success(run(List.of("rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime", repo.resolve("rust/unlaxer-runtime/src/lib.rs").toString(), "-o", runtime.toString()), ""));
        Path nativeTarget = repo.resolve("rust/target");
        success(run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator", "--target-dir", nativeTarget.toString()), ""));
        Path nativeGenerator = nativeTarget.resolve("debug/unlaxer");
        var report = new ArrayList<>(List.of("fixture\tcase\tjava\trust"));
        for (var fixture : corpus("corpus.json")) {
            var f = fixture.getAsJsonObject();
            GrammarDecl grammar = UBNFMapper.parse(f.get("grammar").getAsString()).grammars().get(0);
            var generated = new RustBackend().generate(grammar);
            Path folder = temporary.newFolder().toPath(), ubnf = folder.resolve("input.ubnf");
            Files.writeString(ubnf, f.get("grammar").getAsString());
            Path nativeOutput = folder.resolve("generated");
            success(run(List.of(nativeGenerator.toString(), "generate", "--grammar", ubnf.toString(), "--output", nativeOutput.toString()), ""));
            for (var file : generated)
                assertEquals(f.get("name") + " emitted " + file.relativePath(), file.content(), Files.readString(nativeOutput.resolve(file.relativePath())));
            Files.writeString(folder.resolve("main.rs"), RUST_PROBE);
            success(run(List.of("rustc", "--edition=2021", "--extern", "unlaxer_runtime=" + runtime, folder.resolve("main.rs").toString(), "-o", folder.resolve("probe").toString()), ""));
            var framed = new StringBuilder();
            for (var c : f.getAsJsonArray("cases"))
                framed.append(HexFormat.of().formatHex(c.getAsJsonObject().get("input").getAsString().getBytes(StandardCharsets.UTF_8))).append('\n');
            var output = run(List.of(folder.resolve("probe").toString()), framed.toString());
            success(output);
            var results = output.output().lines().map(JsonParser::parseString).toList();
            int n = 0;
            try (var loader = compileJava(grammar)) {
                for (var c : f.getAsJsonArray("cases")) {
                    var row = c.getAsJsonObject();
                    String name = f.get("name").getAsString() + "/" + row.get("name").getAsString();
                    var rust = results.get(n++).getAsJsonObject();
                    var java = javaObservation(loader, packageOf(grammar), row.get("input").getAsString());
                    assertOracle(name + " Rust", row, rust);
                    assertEquals(name + " Java/Rust", java, rust);
                    report.add(f.get("name").getAsString() + "\t" + row.get("name").getAsString() + "\t" + java + "\t" + rust);
                }
            }
        }
        Files.createDirectories(Path.of("target"));
        Files.write(Path.of("target/rust-indentation.tsv"), report);
    }

    /** One observation per input; both memoization settings must agree before it is returned. */
    private JsonObject javaObservation(URLClassLoader loader, String packageName, String input) throws Exception {
        var parser = (Parser) loader.loadClass(packageName + ".InputParsers").getMethod("getRootParser").invoke(null);
        JsonObject observed = null;
        int length = input.codePointCount(0, input.length());
        for (var memo : Memoization.values()) {
            var current = new JsonObject();
            try (var context = ParseContext.withOptions(org.unlaxer.StringSource.createRootSource(input),
                    ParseOptions.withMemoization(memo).withDiagnostics(ParseOptions.Diagnostics.DETAILED))) {
                boolean succeeded = parser.parse(context).isSucceeded();
                int consumed = succeeded ? context.getConsumedPosition().value() : 0;
                boolean accepted = succeeded && consumed == length;
                current.addProperty("accepted", accepted);
                current.addProperty("consumed", consumed);
                current.add("farthest", accepted ? JsonNull.INSTANCE : new JsonPrimitive(context.getParseFailureDiagnostics().getFarthestOffset()));
            }
            current.add("ast", JsonNull.INSTANCE);
            if (current.get("accepted").getAsBoolean()) {
                var mapped = loader.loadClass(packageName + ".InputMapper").getMethod("parseWithSourceMap", String.class).invoke(null, input);
                current.add("ast", canonical(mapped.getClass().getMethod("ast").invoke(mapped), mapped));
            }
            if (observed == null) observed = current;
            else assertEquals(input + " memoization " + memo, observed, current);
        }
        return observed;
    }

    private void assertOracle(String name, JsonObject row, JsonObject actual) {
        String input = row.get("input").getAsString();
        assertEquals(name + " CP length", row.get("sourceLength").getAsInt(), input.codePointCount(0, input.length()));
        boolean accepted = row.get("accepted").getAsBoolean();
        assertEquals(name + " acceptance " + actual, accepted, actual.get("accepted").getAsBoolean());
        if (accepted) {
            assertEquals(name + " consumption", input.codePointCount(0, input.length()), actual.get("consumed").getAsInt());
            assertTrue(name + " has an authored AST", row.has("ast"));
            assertEquals(name + " AST/source spans", row.get("ast"), actual.get("ast"));
        } else {
            assertEquals(name + " prefix consumption", row.get("consumed"), actual.get("consumed"));
            assertEquals(name + " failure position", row.get("farthest"), actual.get("farthest"));
            assertEquals(name + " no AST", JsonNull.INSTANCE, actual.get("ast"));
        }
    }

    // Both memoization settings; the full-input entry and the context entry must agree.
    private static final String RUST_PROBE = """
        mod generated;
        use std::io::{self,BufRead};
        use unlaxer_runtime::{Memoization,ParseContext,ParseOptions,Diagnostics};
        fn main() {
            for line in io::stdin().lock().lines() {
                let line=line.unwrap();
                let bytes=(0..line.len()).step_by(2).map(|i|u8::from_str_radix(&line[i..i+2],16).unwrap()).collect();
                let source=String::from_utf8(bytes).unwrap();
                let mut observed:Option<String>=None;
                for memo in [Memoization::Off,Memoization::SafeFailures] {
                    let options=ParseOptions::with_memoization(memo).with_diagnostics(Diagnostics::Detailed);
                    let mut context=ParseContext::with_options(&source,options);
                    let ok=generated::parser::parse_context(&mut context).is_ok();
                    let consumed=if ok {context.position()} else {0};
                    let accepted=ok && consumed==source.chars().count();
                    // Java's farthest failure of the same context entry (#881), also after a prefix success.
                    let farthest=if accepted {"null".to_string()} else {context.failure().offset.to_string()};
                    let full=generated::parser::parse_tree_detailed_with_options(&source,options);
                    assert_eq!(full.is_ok(),accepted,"full-input acceptance");
                    let ast=match full { Ok(tree)=>generated::mapper::map(&tree).unwrap().canonical_json(), Err(_)=>"null".to_string() };
                    let current=format!(r#"{{"accepted":{},"consumed":{},"farthest":{},"ast":{}}}"#,accepted,consumed,farthest,ast);
                    if let Some(previous)=&observed { assert_eq!(previous,&current,"memoization"); } else { observed=Some(current); }
                }
                println!("{}",observed.unwrap());
            }
        }
        """;

    private URLClassLoader compileJava(GrammarDecl grammar) throws Exception {
        var sources = new ArrayList<GeneratedSource>();
        for (CodeGenerator generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator())) sources.add(generator.generate(grammar));
        var units = sources.stream().map(source -> new SimpleJavaFileObject(
            URI.create("string:///" + source.packageName().replace('.', '/') + "/" + source.className() + ".java"), JavaFileObject.Kind.SOURCE) {
                @Override public CharSequence getCharContent(boolean ignoreEncodingErrors) { return source.source(); }
            }).toList();
        var compiler = ToolProvider.getSystemJavaCompiler();
        assertNotNull("tests require a JDK, not a JRE", compiler);
        var diagnostics = new DiagnosticCollector<JavaFileObject>();
        Path output = temporary.newFolder().toPath();
        try (var manager = compiler.getStandardFileManager(diagnostics, Locale.ROOT, StandardCharsets.UTF_8)) {
            boolean compiled = compiler.getTask(null, manager, diagnostics,
                List.of("--release", "17", "-classpath", System.getProperty("java.class.path") + File.pathSeparator, "-d", output.toString()),
                null, units).call();
            assertTrue(diagnostics.getDiagnostics().toString(), compiled);
        }
        return new URLClassLoader(new URL[]{output.toUri().toURL()}, getClass().getClassLoader());
    }

    private JsonObject canonical(Object ast, Object mapped) throws Exception {
        var result = new JsonObject();
        result.addProperty("type", ast.getClass().getSimpleName());
        int[] span = (int[]) ((Optional<?>) mapped.getClass().getMethod("sourceSpanOf", Object.class).invoke(mapped, ast)).orElseThrow();
        var position = new JsonArray();
        position.add(span[0]);
        position.add(span[1]);
        result.add("span", position);
        var fields = new JsonObject();
        for (var component : ast.getClass().getRecordComponents())
            fields.add(component.getName(), canonicalValue(component.getAccessor().invoke(ast), mapped));
        result.add("fields", fields);
        return result;
    }

    private JsonElement canonicalValue(Object value, Object mapped) throws Exception {
        if (value == null) return JsonNull.INSTANCE;
        if (value instanceof String text) return new JsonPrimitive(text);
        if (value instanceof Optional<?> optional) return canonicalValue(optional.orElse(null), mapped);
        if (value instanceof List<?> list) {
            var result = new JsonArray();
            for (Object item : list) result.add(canonicalValue(item, mapped));
            return result;
        }
        return canonical(value, mapped);
    }

    private record ProcessResult(int code, String output) {}

    /** The wait scales like the shared helper of #1054 and accepts the same CI override. */
    private ProcessResult run(List<String> command, String input) throws Exception {
        Path log = temporary.newFile().toPath();
        Process process = org.unlaxer.dsl.TestProcesses.builder(command).redirectErrorStream(true).redirectOutput(log.toFile()).start();
        try {
            try (var stdin = process.getOutputStream()) { stdin.write(input.getBytes(StandardCharsets.UTF_8)); }
            long seconds = Long.getLong("unlaxer.conformance.processTimeoutSeconds", 180L * Integer.getInteger("unlaxer.test.processTimeoutScale", 3));
            long deadline = System.nanoTime() + seconds * 1_000_000_000L;
            while (process.isAlive() && System.nanoTime() < deadline) Thread.sleep(50);
            if (process.isAlive()) fail("process timed out after " + seconds + "s: " + command + "\n" + Files.readString(log));
            return new ProcessResult(process.exitValue(), Files.readString(log));
        } finally {
            if (process.isAlive()) {
                process.descendants().forEach(ProcessHandle::destroyForcibly);
                process.destroyForcibly();
            }
        }
    }

    private void success(ProcessResult result) { assertEquals(result.output(), 0, result.code()); }
}
