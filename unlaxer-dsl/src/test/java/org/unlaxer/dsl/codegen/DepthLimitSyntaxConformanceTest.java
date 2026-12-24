package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import javax.tools.ToolProvider;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.NameSnapshot;
import org.unlaxer.context.ParseLimitException;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.dsl.TestProcesses;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/** A resource limit keeps the farthest syntax failure found before it, on every host (#1194). */
public class DepthLimitSyntaxConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final Path CORPUS = ROOT.resolve("conformance/depth-limit-syntax");

    private record Row(String leaf, int levels, String java, String rust) {
        String input() { return "if(1){1}else{".repeat(levels) + leaf + "}".repeat(levels); }
    }

    private static List<Row> rows() throws Exception {
        var rows = Files.readAllLines(CORPUS.resolve("cases.tsv")).stream().filter(line -> !line.startsWith("#"))
            .map(line -> line.split("\t")).map(p -> new Row(p[0], Integer.parseInt(p[1]), p[2], p[3])).toList();
        assertEquals(13, rows.size());
        return rows;
    }

    private static List<ParseOptions> allOptions() {
        var result = new ArrayList<ParseOptions>();
        for (var memo : Memoization.values()) for (var diagnostics : ParseOptions.Diagnostics.values())
            result.add(ParseOptions.withMemoization(memo).withDiagnostics(diagnostics));
        return result;
    }

    @Test public void generatedJavaMapperMatchesTheTable() throws Exception {
        try (var loader = compile(Files.readString(CORPUS.resolve("nested.ubnf")))) {
            Class<?> mapper = loader.loadClass("depthlimit.NestedIfMapper");
            Method diagnose = mapper.getMethod("diagnose", String.class, ParseOptions.class);
            Method parse = mapper.getMethod("parseWithOptions", String.class, ParseOptions.class);
            onStandardStack(() -> {
                for (Row row : rows()) for (var options : allOptions()) {
                    String at = row + " " + options.memoization() + " " + options.diagnostics();
                    assertEquals(at, row.java(), outcome(diagnose, row.input(), options));
                    if (row.java().startsWith("limit@")) {
                        assertEquals(at, row.java(), limit(assertThrows(at, InvocationTargetException.class,
                            () -> parse.invoke(null, row.input(), options))));
                    }
                }
            });
        }
    }

    /** The predicate and name-snapshot entries retry in the same way as the ordinary ones. */
    @Test public void otherGeneratedEntriesKeepTheSyntaxFailure() throws Exception {
        String grammar = Files.readString(CORPUS.resolve("nested.ubnf"));
        String input = new Row("1+", 6, "", "").input();
        try (var loader = compile(grammar.replace("  @root", "  @predicate('any')\n  @root"))) {
            checkEntries(loader.loadClass("depthlimit.NestedIfMapper"), "Predicates", Map.class,
                Map.of("any", (java.util.function.Predicate<Object>) candidate -> true), input);
        }
        try (var loader = compile(grammar.replace("  Number ::= '1'",
                "  @namePredicate(snapshot='snap', version='v1', name='digit', kind='value')\n  Number ::= '1' @digit"))) {
            checkEntries(loader.loadClass("depthlimit.NestedIfMapper"), "NameSnapshots", List.class,
                List.of(new NameSnapshot("snap", "v1", Map.of("1", NameSnapshot.Kind.VALUE))), input);
        }
    }

    private static void checkEntries(Class<?> mapper, String entry, Class<?> type, Object value, String input)
            throws Exception {
        onStandardStack(() -> {
            for (String name : List.of("diagnoseWith" + entry, "parseWith" + entry, "parseWith" + entry + "AndSourceMap")) {
                Method method = mapper.getMethod(name, String.class, type, ParseOptions.class);
                for (var options : allOptions()) {
                    String actual = limit(assertThrows(name, InvocationTargetException.class,
                        () -> method.invoke(null, input, value, options)));
                    assertTrue(name + " " + options.diagnostics() + " " + actual, actual.endsWith("+80"));
                }
            }
        });
    }

    @Test public void bothRustHostsMatchTheTable() throws Exception {
        if (!Boolean.getBoolean("rustConformance")) System.out.println(
            "[assumption] DepthLimitSyntaxConformanceTest requires -DrustConformance=true and rustc/cargo");
        assumeTrue(Boolean.getBoolean("rustConformance"));
        Path java = temporary.newFolder("java-host").toPath();
        for (var file : new RustBackend().generate(grammar(Files.readString(CORPUS.resolve("nested.ubnf")))))
            Files.writeString(java.resolve(file.relativePath()), file.content());
        Path target = temporary.newFolder("target").toPath();
        run("cargo", "build", "--locked", "--manifest-path", ROOT.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "--target-dir", target.toString());
        Path nativeHost = temporary.getRoot().toPath().resolve("native-host");
        run(target.resolve("debug/unlaxer").toString(), "generate", "--target", "rust", "--grammar",
            CORPUS.resolve("nested.ubnf").toString(), "--output", nativeHost.toString());
        Path runtime = temporary.getRoot().toPath().resolve("libunlaxer_runtime.rlib");
        run("rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime",
            ROOT.resolve("rust/unlaxer-runtime/src/lib.rs").toString(), "-o", runtime.toString());
        for (Path host : List.of(java, nativeHost)) {
            Path main = host.resolve("probe.rs");
            Files.writeString(main, "#[path=\"mod.rs\"] mod generated;\n" + RUST_PROBE);
            Path binary = host.resolve("probe");
            run("rustc", "--edition=2021", "-Awarnings", main.toString(), "--extern", "unlaxer_runtime=" + runtime,
                "-o", binary.toString());
            var expected = new ArrayList<String>();
            for (Row row : rows()) for (int i = 0; i < 6; i++) expected.add(row.rust());
            assertEquals(host.toString(), expected,
                run(binary.toString(), CORPUS.resolve("cases.tsv").toString()).lines().toList());
        }
    }

    private static final String RUST_PROBE = """
        use unlaxer_runtime::*;
        fn main() {
            let rows = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
            let work = move || for row in rows.lines().filter(|row| !row.starts_with('#')) {
                let p: Vec<_> = row.split('\\t').collect();
                let n = p[1].parse().unwrap();
                let input = format!("{}{}{}", "if(1){1}else{".repeat(n), p[0], "}".repeat(n));
                for memo in [Memoization::Off, Memoization::SafeFailures] {
                    for mode in [Diagnostics::Auto, Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
                        let options = ParseOptions::with_memoization(memo).with_diagnostics(mode);
                        let result = generated::parser::parse_tree_detailed_with_options(&input, options);
                        let single = generated::parser::parse_tree_with_options(&input, options);
                        let Err(error) = result else { assert!(single.is_ok()); println!("ok"); continue };
                        let kind = error.kind.replace("resource_limit", "limit");
                        if kind == "limit" { assert_eq!(single.unwrap_err().expected, error.expected); }
                        if error.farthest.offset == error.offset { println!("{kind}@{}", error.offset); continue }
                        assert_eq!(error.farthest.expected, ["1"]);
                        println!("{kind}@{}+{}", error.offset, error.farthest.offset);
                    }
                }
            };
            std::thread::Builder::new().stack_size(2 << 20).spawn(work).unwrap().join().unwrap();
        }
        """;

    private static String outcome(Method diagnose, String input, ParseOptions options) throws Exception {
        Object diagnostic;
        try {
            var result = (Optional<?>) diagnose.invoke(null, input, options);
            if (result.isEmpty()) return "ok";
            diagnostic = result.get();
        } catch (InvocationTargetException failure) {
            return limit(failure);
        }
        int offset = (int) get(diagnostic, "offset"), farthest = (int) get(diagnostic, "farthestOffset");
        assertEquals(List.of("'1'"), get(diagnostic, "farthestExpected"));
        return get(diagnostic, "kind") + "@" + offset + (offset == farthest ? "" : "+" + farthest);
    }

    private static String limit(InvocationTargetException failure) {
        if (!(failure.getCause() instanceof ParseLimitException limit)) throw new AssertionError(failure.getCause());
        assertEquals(ParseLimitException.CODE, limit.code());
        boolean syntax = limit.farthestFailureOffset() >= 0;
        assertEquals(syntax ? List.of("'1'") : List.of(), limit.farthestExpected());
        return "limit@" + limit.offset() + (syntax ? "+" + limit.farthestFailureOffset() : "");
    }

    private static Object get(Object record, String name) throws Exception {
        return record.getClass().getMethod(name).invoke(record);
    }

    private interface Body { void run() throws Exception; }

    /** The documented minimum JVM thread stack, independent of the surefire thread. */
    private static void onStandardStack(Body body) throws Exception {
        var task = new FutureTask<Void>(() -> { body.run(); return null; });
        var thread = new Thread(null, task, "depth-limit-syntax", 1024 * 1024);
        thread.setDaemon(true);
        thread.start();
        task.get(180, TimeUnit.SECONDS);
    }

    private static GrammarDecl grammar(String source) {
        return UBNFMapper.parse(source).grammars().get(0);
    }

    private URLClassLoader compile(String source) throws Exception {
        Path directory = temporary.newFolder().toPath();
        var grammar = grammar(source);
        var arguments = new ArrayList<>(List.of("-nowarn", "-classpath", System.getProperty("java.class.path"),
            "-d", directory.toString()));
        for (CodeGenerator generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator())) {
            var generated = generator.generate(grammar);
            Path file = directory.resolve(generated.className() + ".java");
            Files.writeString(file, generated.source());
            arguments.add(file.toString());
        }
        assertEquals(0, ToolProvider.getSystemJavaCompiler().run(null, null, null, arguments.toArray(String[]::new)));
        return new URLClassLoader(new URL[]{directory.toUri().toURL()}, getClass().getClassLoader());
    }

    private String run(String... command) throws Exception {
        Path log = temporary.newFile().toPath();
        var process = TestProcesses.builder(List.of(command)).directory(ROOT.toFile())
            .redirectErrorStream(true).redirectOutput(log.toFile()).start();
        TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, "timeout: " + List.of(command));
        String output = Files.readString(log);
        assertEquals(output, 0, process.exitValue());
        return output;
    }
}
