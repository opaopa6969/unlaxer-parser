package org.unlaxer.dsl.codegen;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;
import static org.junit.Assume.assumeTrue;

import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.TimeUnit;
import java.util.stream.Collectors;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.StringSource;
import org.unlaxer.TokenPrinter;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;

/** #204: both runtimes count the same work of the same predictive choices. */
public class PredictiveChoiceMetricsConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();
    private final Path corpus = repo.resolve("conformance/predictive-choice-metrics");

    private record Case(String input, String accepted, String counts) {}

    private List<Case> cases() throws Exception {
        return Files.readAllLines(corpus.resolve("cases.tsv")).stream()
            .filter(row -> !row.startsWith("#") && !row.isBlank())
            .map(row -> row.split("\t", -1))
            .map(cells -> new Case(cells[0], cells[1], cells[2])).toList();
    }

    private GrammarDecl grammar() throws Exception {
        return UBNFMapper.parse(Files.readString(corpus.resolve("grammar.ubnf"))).grammars().get(0);
    }

    @Test
    public void javaCountsMatchTheSharedTableAndDoNotChangeTheParse() throws Exception {
        try (var loader = compileJava(grammar())) {
            Parser root = (Parser) loader.loadClass("predictivemetrics.PredictiveMetricsParsers")
                .getMethod("getRootParser").invoke(null);
            for (Case expected : cases()) {
                for (var diagnostics : ParseOptions.Diagnostics.values()) {
                    for (var memoization : Memoization.values()) {
                        ParseOptions options =
                            ParseOptions.withMemoization(memoization).withDiagnostics(diagnostics);
                        String label = expected.input() + " " + options;
                        var counts = new ArrayList<String>();
                        assertEquals(label, parse(root, expected.input(), options, false, counts),
                            parse(root, expected.input(), options, true, counts));
                        assertEquals(label + ": nothing is counted before enabling", "", counts.get(0));
                        // A memo hit evaluates nothing, so only the plain parse has a fixed count.
                        if (memoization == Memoization.OFF) assertEquals(label, expected.counts(), counts.get(1));
                    }
                }
                assertEquals(expected.input(), expected.accepted(),
                    parse(root, expected.input(), ParseOptions.defaults(), false, new ArrayList<>()).split("\n")[0]);
            }
        }
    }

    @Test
    public void metricsAreEnabledOutsideATransactionAndEnablingAgainResetsThem() throws Exception {
        try (var loader = compileJava(grammar());
                var context = new ParseContext(StringSource.createRootSource("1;"))) {
            Parser root = (Parser) loader.loadClass("predictivemetrics.PredictiveMetricsParsers")
                .getMethod("getRootParser").invoke(null);
            context.enablePredictiveChoiceMetrics();
            assertTrue(root.parse(context).isSucceeded());
            assertEquals(1, context.snapshotPredictiveChoiceMetrics().size());
            context.enablePredictiveChoiceMetrics();
            assertTrue(context.snapshotPredictiveChoiceMetrics().isEmpty());
            context.begin(root);
            assertThrows(IllegalStateException.class, context::enablePredictiveChoiceMetrics);
            context.rollback(root);
        }
    }

    private static String parse(
            Parser root, String input, ParseOptions options, boolean metrics, List<String> counts) {
        try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
            if (metrics) context.enablePredictiveChoiceMetrics();
            var parsed = root.parse(context);
            boolean accepted = parsed.isSucceeded() && context.allConsumed();
            counts.add(context.snapshotPredictiveChoiceMetrics().stream()
                .map(m -> m.rule() + ":" + m.evaluations() + "/" + m.alternatives() + "/" + m.selected() + "/"
                    + m.pruned() + "/" + m.fastPathSuccesses() + "/" + m.fullRetries())
                .collect(Collectors.joining(" ")));
            var failure = context.getParseFailureDiagnostics();
            return accepted + "\n" + context.position() + "\n" + failure.getFarthestOffset() + "\n"
                + failure.getExpectedHintCandidates().stream().map(hint -> hint.getDisplayHint()).toList() + "\n"
                + (parsed.isSucceeded() ? TokenPrinter.get(parsed.getRootToken()) : "");
        }
    }

    @Test
    public void generatedRustCountsMatchTheSharedTable() throws Exception {
        if (!Boolean.getBoolean("rustConformance"))
            System.out.println("[assumption] PredictiveChoiceMetricsConformanceTest requires -DrustConformance=true");
        assumeTrue(Boolean.getBoolean("rustConformance"));
        Path dir = temporary.newFolder().toPath();
        Path runtime = dir.resolve("libunlaxer_runtime.rlib");
        run(List.of("rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime",
            repo.resolve("rust/unlaxer-runtime/src/lib.rs").toString(), "-o", runtime.toString()));
        Path generatedDirectory = Files.createDirectory(dir.resolve("generated"));
        for (var generated : new RustBackend().generate(grammar())) {
            Files.writeString(generatedDirectory.resolve(generated.relativePath()), generated.content());
        }
        Path main = dir.resolve("main.rs");
        Files.writeString(main, """
            #![allow(dead_code)]
            #[path = "generated/mod.rs"] mod generated;
            #[path = "%s"] mod report;
            fn main() { report::report(&generated::parser::GeneratedParser); }
            """.formatted(repo.resolve("rust/unlaxer-runtime/tests/support/predictive_choice_metrics.rs")));
        Path binary = dir.resolve("report");
        run(List.of("rustc", "--edition=2021", "--extern", "unlaxer_runtime=" + runtime,
            main.toString(), "-o", binary.toString()));
        assertEquals(cases().stream()
                .map(c -> c.input() + "\t" + c.accepted() + "\t" + c.counts()).toList(),
            run(List.of(binary.toString())).lines().toList());
    }

    private URLClassLoader compileJava(GrammarDecl grammar) throws Exception {
        var source = new ParserGenerator().generate(grammar);
        var unit = new SimpleJavaFileObject(URI.create("string:///" + source.packageName().replace('.', '/') + "/"
                + source.className() + ".java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignore) { return source.source(); }
        };
        Path output = temporary.newFolder().toPath();
        var compiler = org.unlaxer.dsl.Java21TestSupport.compiler();
        var diagnostics = new DiagnosticCollector<JavaFileObject>();
        try (var manager = compiler.getStandardFileManager(diagnostics, Locale.ROOT, StandardCharsets.UTF_8)) {
            assertTrue(diagnostics.getDiagnostics().toString(), compiler.getTask(null, manager, diagnostics,
                List.of("--release", "21", "-classpath", System.getProperty("java.class.path"), "-d", output.toString()),
                null, List.of(unit)).call());
        }
        return new URLClassLoader(new URL[] {output.toUri().toURL()}, getClass().getClassLoader());
    }

    private String run(List<String> command) throws Exception {
        Path log = temporary.newFile().toPath();
        var process = org.unlaxer.dsl.TestProcesses.builder(command).directory(repo.toFile()).redirectErrorStream(true)
            .redirectOutput(log.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 180, TimeUnit.SECONDS, "timeout: " + command);
            assertEquals(command + "\n" + Files.readString(log), 0, process.exitValue());
            return Files.readString(log);
        } finally {
            if (process.isAlive()) process.destroyForcibly();
        }
    }
}
