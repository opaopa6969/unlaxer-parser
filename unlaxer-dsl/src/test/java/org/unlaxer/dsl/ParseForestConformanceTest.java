package org.unlaxer.dsl;

import static org.junit.Assert.assertEquals;
import static org.junit.Assume.assumeTrue;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** Both CLIs print the same parse forest, and it is the hand-written one. */
public class ParseForestConformanceTest {
    private static final Map<String, Integer> EXIT = Map.of("accepted", 0, "rejected", 3, "unsupported", 3,
        "invalid-grammar", 3, "limit", 3);
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    @Test public void forestsMatchHandWrittenTreesInBothLanguages() throws Exception {
        boolean enabled = Boolean.getBoolean("rustConformance");
        if (!enabled) System.out.println("[assumption] ParseForestConformanceTest requires -DrustConformance=true");
        assumeTrue("requires the native host", enabled);
        Process build = new ProcessBuilder("cargo", "build", "--locked", "-q", "--manifest-path",
            repo.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator").inheritIO().start();
        assertEquals(0, build.waitFor());
        Path corpus = repo.resolve("spec-corpus/parse-forest");
        Path input = temporary.newFile().toPath();
        for (JsonElement element : JsonParser.parseString(Files.readString(corpus.resolve("cases.json"))).getAsJsonArray()) {
            JsonObject expected = element.getAsJsonObject();
            Files.writeString(input, expected.get("input").getAsString());
            List<String> args = new ArrayList<>(List.of("forest", "--grammar",
                corpus.resolve(expected.get("grammar").getAsString() + ".ubnf").toString(), "--input", input.toString()));
            if (expected.has("entry")) args.addAll(List.of("--entry", expected.get("entry").getAsString()));
            if (expected.has("options")) {
                for (JsonElement option : expected.getAsJsonArray("options")) args.add(option.getAsString());
            }
            var out = new ByteArrayOutputStream();
            int code = CodegenMain.run(args.toArray(String[]::new), new PrintStream(out, true, StandardCharsets.UTF_8),
                new PrintStream(new ByteArrayOutputStream()));
            check(expected, code, out.toString(StandardCharsets.UTF_8));
            List<String> command = new ArrayList<>(List.of(repo.resolve("rust/target/debug/unlaxer").toString()));
            command.addAll(args);
            Process rust = new ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.DISCARD).start();
            String text = new String(rust.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            check(expected, rust.waitFor(), text);
            assertEquals(expected.toString(), out.toString(StandardCharsets.UTF_8), text);
        }
        for (List<String> args : List.of(List.of("forest"), List.of("forest", "--grammar"),
                List.of("forest", "--grammar", "x", "--input", "y", "--max-nodes", "0"),
                List.of("forest", "--grammar", "x", "--input", "y", "--max-nodes", "99999999999"))) {
            var sink = new PrintStream(new ByteArrayOutputStream());
            assertEquals(args.toString(), 2, CodegenMain.run(args.toArray(String[]::new), sink, sink));
            List<String> command = new ArrayList<>(List.of(repo.resolve("rust/target/debug/unlaxer").toString()));
            command.addAll(args);
            assertEquals(args.toString(), 2, new ProcessBuilder(command)
                .redirectError(ProcessBuilder.Redirect.DISCARD).start().waitFor());
        }
    }

    private static void check(JsonObject expected, int code, String out) {
        String label = expected.toString() + out;
        JsonObject actual = JsonParser.parseString(out).getAsJsonObject();
        String status = expected.get("status").getAsString();
        assertEquals(label, status, actual.get("status").getAsString());
        assertEquals(label, (int) EXIT.get(status), code);
        for (String key : List.of("derivations", "furthest", "subject", "limit")) {
            if (expected.has(key)) assertEquals(label, expected.get(key), actual.get(key));
        }
        if (!status.equals("accepted")) return;
        assertEquals(label, !expected.get("derivations").getAsString().equals("1"), actual.get("ambiguous").getAsBoolean());
        if (!expected.has("trees")) return;
        List<String> trees = new ArrayList<>();
        JsonArray nodes = actual.getAsJsonArray("nodes");
        for (JsonElement root : actual.getAsJsonArray("roots")) trees.addAll(trees(nodes, root.getAsInt()));
        assertEquals(label, counts(expected.getAsJsonArray("trees").asList().stream().map(JsonElement::getAsString).toList()),
            counts(trees));
    }

    /** Every tree under a node. Anonymous groups and repetitions are spliced into their rule. */
    private static List<String> trees(JsonArray nodes, int id) {
        JsonObject node = nodes.get(id).getAsJsonObject();
        boolean rule = node.get("kind").getAsString().equals("rule");
        String name = node.get("rule").getAsString()
            + (node.get("type").isJsonNull() ? "" : ":" + node.get("type").getAsString());
        List<String> result = new ArrayList<>();
        for (JsonElement alternative : node.getAsJsonArray("alternatives")) {
            List<String> rows = List.of("");
            for (JsonElement element : alternative.getAsJsonObject().getAsJsonArray("children")) {
                List<String> joined = new ArrayList<>();
                for (String row : rows) {
                    for (String child : child(nodes, element.getAsJsonObject())) {
                        joined.add(row.isEmpty() || child.isEmpty() ? row + child : row + " " + child);
                    }
                }
                rows = joined;
            }
            for (String row : rows) result.add(rule ? name + "(" + row + ")" : row);
        }
        return result;
    }

    private static List<String> child(JsonArray nodes, JsonObject child) {
        List<String> values;
        boolean anonymous = false;
        if (child.has("node")) {
            int id = child.get("node").getAsInt();
            anonymous = !nodes.get(id).getAsJsonObject().get("kind").getAsString().equals("rule");
            values = trees(nodes, id);
        } else if (child.has("literal")) {
            values = List.of("'" + child.get("literal").getAsString() + "'@" + child.get("start").getAsInt());
        } else {
            values = List.of(child.get("token").getAsString() + "@" + child.get("start").getAsInt());
        }
        if (child.get("capture").isJsonNull()) return values;
        String capture = child.get("capture").getAsString() + "=";
        boolean group = anonymous;
        return values.stream().map(value -> capture + (group ? "[" + value + "]" : value)).toList();
    }

    private static Map<String, Long> counts(List<String> values) {
        Map<String, Long> result = new TreeMap<>();
        for (String value : values) result.merge(value, 1L, Long::sum);
        return result;
    }
}
