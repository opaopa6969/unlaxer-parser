package org.unlaxer.dsl;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;
import com.google.gson.*;
import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.concurrent.TimeUnit;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.unlaxer.dsl.codegen.GrammarValidator;

/** {@code check --target java} against the shared hand-written expectations (#1068). */
public class JavaTargetCheckConformanceTest {
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    private record Run(int code, String out, String err) {}
    private record Prepared(String label, Path directory, JsonObject expected) {}

    @Test public void expectationsAgreeWithTheRealJavaGenerators() throws Exception {
        for (Prepared value : prepared()) {
            Map<String, String> before = contents(value.directory());
            String grammar = value.directory().resolve("main.ubnf").toString();
            Run check = run("check", "--target", "java", "--grammar", grammar);
            boolean passed = value.expected().get("portable").getAsBoolean();
            assertEquals(value.label(), value.expected(), JsonParser.parseString(check.out()));
            assertEquals(value.label(), passed ? 0 : 3, check.code());
            assertEquals(value.label(), "", check.err());
            assertEquals(value.label(), before, contents(value.directory()));

            Path output = temporary.newFolder().toPath();
            Run generated = run("--grammar", grammar, "--output", output.toString(),
                "--generators", "AST,Parser,Mapper,Evaluator");
            assertEquals(value.label() + generated.err(), passed, generated.code() == 0);
            try (var files = Files.list(output)) {
                assertEquals(value.label(), passed, files.findAny().isPresent());
            }
        }
    }

    @Test public void nativeRustMatchesTheSameExpectationsWithoutJava() throws Exception {
        boolean enabled = Boolean.getBoolean("rustConformance");
        if (!enabled) System.out.println("[assumption] JavaTargetCheckConformanceTest requires -DrustConformance=true");
        assumeTrue("requires -DrustConformance=true", enabled);
        Run build = process(repo, false, List.of("cargo", "build", "--locked", "--manifest-path",
            repo.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator"));
        assertEquals(build.err(), 0, build.code());
        String binary = repo.resolve("rust/target/debug/unlaxer").toString();
        for (Prepared value : prepared()) {
            Map<String, String> before = contents(value.directory());
            Run check = process(value.directory(), true,
                List.of(binary, "check", "--target", "java", "--grammar", "main.ubnf"));
            assertEquals(value.label(), value.expected(), JsonParser.parseString(check.out()));
            assertEquals(value.label(), value.expected().get("portable").getAsBoolean() ? 0 : 3, check.code());
            assertEquals(value.label(), "", check.err());
            assertEquals(value.label(), before, contents(value.directory()));
        }
    }

    /** The native host has no class path, so its list of bundled final parsers is pinned here. */
    @Test public void bundledFinalClassesMatchTheSharedList() throws Exception {
        TreeSet<String> actual = new TreeSet<>();
        // Directories or jars, so the JDK 17 modules and a packaged reactor read their own classes.
        for (Class<?> owner : List.of(org.unlaxer.parser.Parser.class, GrammarValidator.class)) {
            Path location = Path.of(owner.getProtectionDomain().getCodeSource().getLocation().toURI());
            if (Files.isDirectory(location)) {
                addBundledFinals(location, actual);
            } else {
                try (var jar = java.nio.file.FileSystems.newFileSystem(location)) {
                    addBundledFinals(jar.getPath("/"), actual);
                }
            }
        }
        TreeSet<String> listed = new TreeSet<>();
        for (JsonElement name : JsonParser.parseString(Files.readString(repo.resolve(
                "rust/unlaxer-generator/src/validation/java-final-classes.json"))).getAsJsonArray())
            listed.add(name.getAsString());
        assertEquals(actual, listed);
        for (String name : listed) {
            var grammar = org.unlaxer.dsl.bootstrap.UBNFMapper.parse(
                "grammar G { token T = " + name + "\n@root R ::= T; }").grammars().get(0);
            assertEquals(name, 1, GrammarValidator.validateJavaTokenBindings(grammar).size());
        }
    }

    private static void addBundledFinals(Path root, TreeSet<String> result) throws Exception {
        try (var files = Files.walk(root)) {
            for (Path file : (Iterable<Path>) files::iterator) {
                String name = root.relativize(file).toString().replace('/', '.');
                if (!name.endsWith(".class") || JavaTargetCheck.BUNDLED.stream().noneMatch(name::startsWith))
                    continue;
                Class<?> type = Class.forName(name.substring(0, name.length() - ".class".length()),
                    false, JavaTargetCheckConformanceTest.class.getClassLoader());
                if (Modifier.isFinal(type.getModifiers()) && type.getCanonicalName() != null)
                    result.add(type.getCanonicalName());
            }
        }
    }

    private List<Prepared> prepared() throws Exception {
        List<Prepared> result = new ArrayList<>();
        for (JsonElement element : JsonParser.parseString(Files.readString(
                repo.resolve("spec-corpus/java-target-check/cases.json"))).getAsJsonArray()) {
            JsonObject row = element.getAsJsonObject();
            for (String ending : List.of("\n", "\r\n")) {
                Path directory = temporary.newFolder().toPath();
                Map<String, List<int[]>> sources = new TreeMap<>();
                Files.writeString(directory.resolve("main.ubnf"), unmark(
                    row.get("source").getAsString().replace("\n", ending), sources, "main.ubnf"));
                if (row.has("modules"))
                    for (var module : row.getAsJsonObject("modules").entrySet())
                        Files.writeString(directory.resolve(module.getKey()), unmark(
                            module.getValue().getAsString().replace("\n", ending), sources, module.getKey()));
                JsonArray diagnostics = new JsonArray();
                for (JsonElement value : row.getAsJsonArray("diagnostics")) {
                    JsonArray fields = value.getAsJsonArray();
                    JsonObject diagnostic = new JsonObject();
                    diagnostic.add("code", fields.get(0));
                    diagnostic.addProperty("severity", "error");
                    JsonElement span = JsonNull.INSTANCE;
                    if (!fields.get(2).isJsonNull()) {
                        int[] marked = sources.get(fields.size() > 3 ? fields.get(3).getAsString() : "main.ubnf")
                            .get(fields.get(2).getAsInt());
                        JsonObject range = new JsonObject();
                        range.addProperty("start", marked[0]);
                        range.addProperty("end", marked[1]);
                        span = range;
                    }
                    if (fields.size() > 3) diagnostic.add("source", fields.get(3));
                    diagnostic.add("span", span);
                    diagnostic.add("subject", fields.get(1));
                    if (row.has("expectedTokens") && fields.get(0).getAsString().equals("P-SYNTAX"))
                        diagnostic.add("expectedTokens", row.get("expectedTokens"));
                    diagnostics.add(diagnostic);
                }
                JsonObject expected = new JsonObject();
                expected.addProperty("schemaVersion", 1);
                expected.addProperty("target", "java");
                expected.addProperty("portable", row.get("structure").getAsString().equals("passed"));
                expected.add("structure", row.get("structure"));
                expected.add("diagnostics", diagnostics);
                result.add(new Prepared(row.get("id").getAsString() + (ending.length() == 1 ? " LF " : " CRLF "),
                    directory, expected));
            }
        }
        return result;
    }

    /** Removes the {@code ⟦ ⟧} marks and records the marked code point ranges in opening order. */
    private static String unmark(String source, Map<String, List<int[]>> sources, String name) {
        List<int[]> spans = new ArrayList<>();
        sources.put(name, spans);
        StringBuilder text = new StringBuilder();
        ArrayDeque<int[]> open = new ArrayDeque<>();
        int length = 0;
        for (int codePoint : source.codePoints().toArray()) {
            if (codePoint == '⟦') {
                open.push(new int[] {length, 0});
                spans.add(open.peek());
            } else if (codePoint == '⟧') {
                open.pop()[1] = length;
            } else {
                text.appendCodePoint(codePoint);
                length++;
            }
        }
        return text.toString();
    }

    private static Map<String, String> contents(Path directory) throws Exception {
        Map<String, String> result = new TreeMap<>();
        try (var files = Files.walk(directory)) {
            for (Path file : (Iterable<Path>) files.filter(Files::isRegularFile)::iterator)
                result.put(directory.relativize(file).toString(), Files.readString(file));
        }
        return result;
    }

    private static Run run(String... args) {
        var out = new ByteArrayOutputStream();
        var err = new ByteArrayOutputStream();
        int code = CodegenMain.run(args, new PrintStream(out, true, StandardCharsets.UTF_8),
            new PrintStream(err, true, StandardCharsets.UTF_8));
        return new Run(code, out.toString(StandardCharsets.UTF_8), err.toString(StandardCharsets.UTF_8));
    }

    private Run process(Path directory, boolean noJava, List<String> command) throws Exception {
        Path out = temporary.newFile().toPath(), err = temporary.newFile().toPath();
        var builder = TestProcesses.builder(command).directory(directory.toFile())
            .redirectOutput(out.toFile()).redirectError(err.toFile());
        if (noJava) {
            builder.environment().put("PATH", "");
            builder.environment().put("JAVA_HOME", "/missing-java");
        }
        Process process = builder.start();
        org.unlaxer.dsl.TestProcesses.awaitExit(process, 5, TimeUnit.MINUTES, "process timeout: " + command);
        return new Run(process.exitValue(), Files.readString(out), Files.readString(err));
    }
}
