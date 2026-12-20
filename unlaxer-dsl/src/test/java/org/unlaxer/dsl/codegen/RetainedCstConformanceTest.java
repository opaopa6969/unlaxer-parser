package org.unlaxer.dsl.codegen;

import static org.junit.Assert.assertEquals;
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
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.stream.Collectors;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;

/** #211: a retained tree is the same logical tree in both runtimes, whatever the parse kept it in. */
public class RetainedCstConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();
    private final Path corpus = repo.resolve("conformance/retained-cst");

    private List<String> cases() throws Exception {
        return Files.readAllLines(corpus.resolve("cases.tsv")).stream()
            .filter(row -> !row.startsWith("#") && !row.isBlank()).toList();
    }

    private GrammarDecl grammar() throws Exception {
        return UBNFMapper.parse(Files.readString(corpus.resolve("grammar.ubnf"))).grammars().get(0);
    }

    @Test
    public void javaTreesOutliveTheirContextAndAreReadConcurrently() throws Exception {
        List<String> expected = cases();
        List<String> inputs = expected.stream().map(row -> row.split("\t", -1)[0]).toList();
        var readers = Executors.newFixedThreadPool(4);
        try (var loader = compileJava(grammar())) {
            Parser root = (Parser) loader.loadClass("retainedcst.RetainedCstParsers")
                .getMethod("getRootParser").invoke(null);
            for (var diagnostics : ParseOptions.Diagnostics.values()) {
                for (var memoization : Memoization.values()) {
                    ParseOptions options = ParseOptions.withMemoization(memoization).withDiagnostics(diagnostics);
                    var trees = new ArrayList<Token>();
                    for (String input : inputs) trees.add(parse(root, input, options));
                    var reads = new ArrayList<Future<List<String>>>();
                    for (int reader = 0; reader < 4; reader++) {
                        reads.add(readers.submit(() -> {
                            var rows = new ArrayList<String>();
                            for (int i = 0; i < trees.size(); i++) {
                                rows.add(inputs.get(i) + "\t" + (trees.get(i) == null ? "-" : render(trees.get(i))));
                            }
                            return rows;
                        }));
                    }
                    for (var read : reads) assertEquals(options.toString(), expected, read.get());
                }
            }
        } finally {
            readers.shutdownNow();
        }
    }

    private static Token parse(Parser root, String input, ParseOptions options) {
        try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
            var parsed = root.parse(context);
            if (!parsed.isSucceeded() || !context.allConsumed()) return null;
            // A choice returns its selected child's token; the root's own token is the committed one.
            return context.getCurrent().getTokens().stream().filter(token -> token.parser == root).findFirst().orElseThrow();
        }
    }

    private static String render(Token token) {
        String children = token.getOriginalChildren().stream().map(RetainedCstConformanceTest::render)
            .filter(child -> !child.isEmpty()).collect(Collectors.joining(" "));
        String name = token.parser.getClass().getSimpleName();
        if (!List.of("RootParser", "GroupParser", "BodyParser", "MarkParser", "AtomParser").contains(name)) {
            return children;
        }
        int start = token.source.offsetFromRoot().value();
        return name.replace("Parser", "") + "[" + start + "," + (start + token.source.codePointLength().value()) + "]"
            + (children.isEmpty() ? "" : "(" + children + ")");
    }

    @Test
    public void generatedRustTreesMatchTheSharedTable() throws Exception {
        if (!Boolean.getBoolean("rustConformance"))
            System.out.println("[assumption] RetainedCstConformanceTest requires -DrustConformance=true");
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
            fn main() { report::report(generated::parser::parse_tree_with_options); }
            """.formatted(repo.resolve("rust/unlaxer-runtime/tests/support/retained_cst.rs")));
        Path binary = dir.resolve("report");
        run(List.of("rustc", "--edition=2021", "--extern", "unlaxer_runtime=" + runtime,
            main.toString(), "-o", binary.toString()));
        assertEquals(cases(), run(List.of(binary.toString())).lines().toList());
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
