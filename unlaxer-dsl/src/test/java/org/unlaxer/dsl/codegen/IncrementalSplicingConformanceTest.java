package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;

import com.google.gson.*;
import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import javax.tools.*;
import org.junit.*;
import org.unlaxer.*;
import org.unlaxer.context.ParseContext;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.incremental.IncrementalParser;
import org.unlaxer.source.DocumentSnapshot;
import org.unlaxer.source.LanguageRegions;

/** The same edits, independent expectations and a full-parse oracle for both incremental parsers (#1062). */
public class IncrementalSplicingConformanceTest {
    @Rule public org.junit.rules.TemporaryFolder temporary = new org.junit.rules.TemporaryFolder();
    private static final Gson JSON = new GsonBuilder().disableHtmlEscaping().serializeNulls().create();
    private static final Path ROOT = Path.of("..").toAbsolutePath().normalize();
    private static final Path FIXTURE = ROOT.resolve("spec-corpus/incremental-splicing");
    private static final List<String> GRAMMARS = List.of("Script", "Longest");

    @Test public void editedDocumentsMatchFullParsesAndIndependentExpectations() throws Exception {
        var documents = JsonParser.parseString(Files.readString(FIXTURE.resolve("edits.json"))).getAsJsonArray();
        Path directory = temporary.newFolder().toPath();
        generate(directory);
        var evidence = new ArrayList<>(List.of("document\tstep\tmode\treused\tchecked"));
        try (var loader = new URLClassLoader(new URL[] {directory.toUri().toURL()}, getClass().getClassLoader())) {
            for (var element : documents) {
                var document = element.getAsJsonObject();
                String grammar = document.get("grammar").getAsString();
                var parser = new IncrementalParser(root(loader, grammar), Set.of(statement(loader, grammar)));
                for (var row : document.getAsJsonArray("steps")) {
                    var step = row.getAsJsonObject();
                    String name = document.get("id").getAsString() + "/" + step.get("id").getAsString();
                    var observed = observe(loader, grammar, parser, step);
                    assertEquals(name + " Java", step.get("expected"), observed);
                    evidence.add(String.join("\t", document.get("id").getAsString(), step.get("id").getAsString(),
                        String.valueOf(observed.get("mode")), String.valueOf(observed.get("reused")), "java"));
                }
            }
        }
        if (Boolean.getBoolean("rustConformance")) {
            var actual = rust(directory, documents).iterator();
            for (var element : documents) {
                var document = element.getAsJsonObject();
                for (var row : document.getAsJsonArray("steps")) {
                    var step = row.getAsJsonObject();
                    String name = document.get("id").getAsString() + "/" + step.get("id").getAsString();
                    assertEquals(name + " Rust", step.get("expected"), JsonParser.parseString(actual.next()));
                    evidence.add(String.join("\t", document.get("id").getAsString(), step.get("id").getAsString(), "", "", "rust"));
                }
            }
            assertFalse(actual.hasNext());
        } else {
            System.out.println("[assumption] Incremental splicing Rust cross-check requires -DrustConformance=true; Java oracle ran");
        }
        Files.createDirectories(Path.of("target"));
        Files.write(Path.of("target/incremental-splicing.tsv"), evidence);
    }

    /** Edits of every kind at every offset, against a full parse of the same text. */
    @Test public void everySingleEditMatchesAFullParse() throws Exception {
        Path directory = temporary.newFolder().toPath();
        generate(directory);
        try (var loader = new URLClassLoader(new URL[] {directory.toUri().toURL()}, getClass().getClassLoader())) {
            String text = "a;{bb='😀';\r\n{c;}d;}/*x*/e;\n{ff='1';g;";
            int length = text.codePointCount(0, text.length());
            int reused = 0;
            for (int start = 0; start <= length; start++) {
                var parser = new IncrementalParser(root(loader, "Script"), Set.of(statement(loader, "Script")));
                parser.parse(text);
                for (var change : List.of(new Object[] {0, "z"}, new Object[] {1, ""}, new Object[] {1, "}"},
                        new Object[] {0, "/*"}, new Object[] {0, "{q;"}, new Object[] {2, "\r\n"})) {
                    int end = Math.min(length, start + (int) change[0]);
                    var span = new DocumentSnapshot.Span(start, end);
                    String removed = new DocumentSnapshot("x", 0, text).slice(span);
                    String inserted = (String) change[1];
                    reused += check(loader, parser, parser.edit(List.of(new LanguageRegions.Edit(span, inserted))));
                    // Undo, also after a failure.
                    var undo = new DocumentSnapshot.Span(start, start + inserted.length());
                    reused += check(loader, parser, parser.edit(List.of(new LanguageRegions.Edit(undo, removed))));
                    assertEquals(text, parser.document().orElseThrow());
                }
            }
            assertTrue("reused " + reused, reused > 300);
        }
    }

    private int check(ClassLoader loader, IncrementalParser parser, IncrementalParser.Outcome outcome) throws Exception {
        String text = parser.document().orElseThrow();
        try (var context = new ParseContext(StringSource.createRootSource(text))) {
            Optional<Token> full = full(root(loader, "Script"), context);
            assertEquals(text, full.map(token -> dump(token)), outcome.token().map(token -> dump(token)));
            outcome.failure().ifPresent(failure -> assertEquals(text,
                failures(context.getParseFailureDiagnostics()), failures(failure)));
            assertNotEquals(outcome.token().isPresent(), outcome.failure().isPresent());
        }
        return outcome.reused().size();
    }

    private JsonObject observe(ClassLoader loader, String grammar, IncrementalParser parser, JsonObject step) throws Exception {
        IncrementalParser.Outcome outcome;
        var result = new JsonObject();
        try {
            switch (step.get("op").getAsString()) {
                case "parse" -> outcome = parser.parse(step.get("text").getAsString());
                case "invalidate" -> { parser.invalidate(); outcome = parser.edit(List.of()); }
                default -> {
                    var edits = new ArrayList<LanguageRegions.Edit>();
                    for (var edit : step.getAsJsonArray("edits")) {
                        var parts = edit.getAsJsonArray();
                        edits.add(new LanguageRegions.Edit(
                            new DocumentSnapshot.Span(parts.get(0).getAsInt(), parts.get(1).getAsInt()), parts.get(2).getAsString()));
                    }
                    outcome = parser.edit(edits);
                }
            }
        } catch (IllegalArgumentException | IllegalStateException rejected) {
            result.addProperty("text", parser.document().orElse(""));
            result.addProperty("rejected", true);
            return result;
        }
        String text = parser.document().orElseThrow();
        result.addProperty("text", text);
        result.addProperty("mode", outcome.mode().label());
        result.add("reused", spans(outcome.reused()));
        result.add("reparsed", spans(outcome.reparsed()));
        result.addProperty("invalidated", outcome.invalidated());
        result.add("ast", JsonNull.INSTANCE);
        result.add("diagnostic", JsonNull.INSTANCE);
        var mapper = loader.loadClass("splice.fixture." + grammar + "Mapper");
        try (var context = new ParseContext(StringSource.createRootSource(text))) {
            Optional<Token> full = full(root(loader, grammar), context);
            assertEquals(text, full.map(token -> dump(token)), outcome.token().map(token -> dump(token)));
            if (full.isPresent()) {
                JsonElement ast = ast(mapper, outcome.token().orElseThrow());
                assertEquals(text, ast(mapper, full.get()), ast);
                result.add("ast", ast);
            } else {
                assertEquals(text, failures(context.getParseFailureDiagnostics()), failures(outcome.failure().orElseThrow()));
                Object detail = ((Optional<?>) mapper.getMethod("diagnose", String.class).invoke(null, text)).orElseThrow();
                result.addProperty("diagnostic", (Integer) detail.getClass().getMethod("offset").invoke(detail));
            }
        }
        return result;
    }

    private static Optional<Token> full(Parser root, ParseContext context) {
        boolean accepted = root.parse(context).isSucceeded()
            && context.getConsumedPosition().value() == context.getSource().codePointLength().value();
        return accepted ? Optional.of(context.getCurrent().getTokens().get(0)) : Optional.empty();
    }

    /** Parser, kind, text, coordinates, children and AST children of every token. */
    private static String dump(Token token) {
        var range = token.source.cursorRange();
        var children = new StringJoiner(",", "[", "]");
        for (Token child : token.getOriginalChildren()) {
            assertSame(token, child.parent.orElseThrow());
            children.add((token.filteredChildren.contains(child) ? "+" : "") + dump(child));
        }
        return token.parser.getClass().getName() + ":" + token.tokenKind + ":" + token.source.sourceKind()
            + JSON.toJson(token.source.toString()) + range.startIndexInclusive().position() + "-" + range.endIndexExclusive().position()
            + "@" + token.tokenRange + children;
    }

    private static String failures(org.unlaxer.context.ParseFailureDiagnostics failure) {
        return failure.getFarthestOffset() + ":" + failure.getFarthestMatchedOffset() + ":" + failure.getExpectedParsers();
    }

    private static JsonArray spans(List<DocumentSnapshot.Span> spans) {
        var result = new JsonArray();
        for (var span : spans) result.add(JSON.toJsonTree(List.of(span.start(), span.end())));
        return result;
    }

    private static Parser root(ClassLoader loader, String grammar) throws Exception {
        return (Parser) loader.loadClass("splice.fixture." + grammar + "Parsers").getMethod("getRootParser").invoke(null);
    }

    private static Class<? extends Parser> statement(ClassLoader loader, String grammar) throws Exception {
        return loader.loadClass("splice.fixture." + grammar + "Parsers$StatementParser").asSubclass(Parser.class);
    }

    private static JsonElement ast(Class<?> mapper, Token token) throws Exception {
        Object mapped = mapper.getMethod("mapParsedTokenWithSourceMap", Token.class).invoke(null, token);
        return canonical(mapped.getClass().getMethod("ast").invoke(mapped), mapped);
    }

    private static JsonElement canonical(Object value, Object mapped) throws Exception {
        if (value instanceof Optional<?> optional) return optional.isEmpty() ? JsonNull.INSTANCE : canonical(optional.get(), mapped);
        if (value instanceof String text) return new JsonPrimitive(text);
        if (value instanceof List<?> list) {
            var result = new JsonArray();
            for (Object item : list) result.add(canonical(item, mapped));
            return result;
        }
        var result = new JsonObject();
        result.addProperty("type", value.getClass().getSimpleName());
        result.add("span", JSON.toJsonTree(((Optional<?>) mapped.getClass().getMethod("sourceSpanOf", Object.class).invoke(mapped, value)).orElseThrow()));
        var fields = new JsonObject();
        for (var component : value.getClass().getRecordComponents()) {
            fields.add(component.getName(), canonical(component.getAccessor().invoke(value), mapped));
        }
        result.add("fields", fields);
        return result;
    }

    private void generate(Path directory) throws Exception {
        var units = new ArrayList<JavaFileObject>();
        for (String name : GRAMMARS) {
            var grammar = UBNFMapper.parse(Files.readString(FIXTURE.resolve(name + ".ubnf"))).grammars().get(0);
            for (CodeGenerator generator : List.of(new ParserGenerator(), new ASTGenerator(), new MapperGenerator())) {
                var generated = generator.generate(grammar);
                units.add(source(generated.packageName() + "." + generated.className(), generated.source()));
            }
            Path modules = Files.createDirectories(directory.resolve(name.toLowerCase(Locale.ROOT)));
            for (var generated : new RustBackend().generate(grammar)) {
                Files.writeString(modules.resolve(generated.relativePath()), generated.content());
            }
        }
        var compiler = ToolProvider.getSystemJavaCompiler();
        var errors = new StringWriter();
        try (var manager = compiler.getStandardFileManager(null, null, null)) {
            boolean ok = compiler.getTask(new PrintWriter(errors), manager, null, List.of("--release", "17", "-classpath",
                System.getProperty("java.class.path"), "-d", directory.toString()), null, units).call();
            assertTrue(errors.toString(), ok);
        }
    }

    private List<String> rust(Path directory, JsonArray documents) throws Exception {
        String rustc = run(List.of("rustup", "which", "rustc", "--toolchain", "1.85.0"), directory).trim();
        Path runtime = directory.resolve("libunlaxer_runtime.rlib");
        run(List.of(rustc, "--edition=2021", "--crate-type=rlib", "--crate-name=unlaxer_runtime",
            ROOT.resolve("rust/unlaxer-runtime/src/lib.rs").toString(), "-o", runtime.toString()), directory);
        var probe = new StringBuilder(Files.readString(FIXTURE.resolve("probe.rs"))).append("\nfn main() {\n");
        for (var element : documents) {
            var document = element.getAsJsonObject();
            String grammar = JSON.toJson(document.get("grammar"));
            probe.append("let mut parser = open(").append(grammar).append(");\n");
            for (var row : document.getAsJsonArray("steps")) {
                var step = row.getAsJsonObject();
                String outcome = switch (step.get("op").getAsString()) {
                    case "parse" -> "Ok(parser.parse(" + JSON.toJson(step.get("text")) + "))";
                    case "invalidate" -> "{ parser.invalidate(); parser.edit(&[]) }";
                    default -> {
                        var edits = new StringJoiner(",", "parser.edit(&edits(&[", "]))");
                        for (var edit : step.getAsJsonArray("edits")) {
                            var parts = edit.getAsJsonArray();
                            edits.add("(" + parts.get(0) + "," + parts.get(1) + "," + JSON.toJson(parts.get(2)) + ")");
                        }
                        yield edits.toString();
                    }
                };
                probe.append("let outcome = ").append(outcome).append("; observe(").append(grammar).append(", &parser, outcome);\n");
            }
        }
        Path program = directory.resolve("probe.rs");
        Files.writeString(program, probe.append("}\n"));
        Path executable = directory.resolve("probe");
        run(List.of(rustc, "--edition=2021", "--extern", "unlaxer_runtime=" + runtime, program.toString(), "-o", executable.toString()), directory);
        return run(List.of(executable.toString()), directory).lines().toList();
    }

    private String run(List<String> command, Path directory) throws Exception {
        Path log = temporary.newFile().toPath();
        var process = org.unlaxer.dsl.TestProcesses.builder(command).directory(directory.toFile())
            .redirectErrorStream(true).redirectOutput(log.toFile()).start();
        try {
            org.unlaxer.dsl.TestProcesses.awaitExit(process, 240, TimeUnit.SECONDS, "timeout " + command);
            String output = Files.readString(log);
            assertEquals(command + "\n" + output, 0, process.exitValue());
            return output;
        } finally {
            if (process.isAlive()) process.destroyForcibly();
        }
    }

    private static JavaFileObject source(String name, String body) {
        return new SimpleJavaFileObject(URI.create("string:///" + name.replace('.', '/') + ".java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignored) { return body; }
        };
    }
}
