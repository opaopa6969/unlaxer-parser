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

/** Both CLIs print the same parse forest and selection, and they are the hand-written ones. */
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
        Path table = temporary.newFile().toPath();
        for (JsonElement element : JsonParser.parseString(Files.readString(corpus.resolve("cases.json"))).getAsJsonArray()) {
            JsonObject expected = element.getAsJsonObject();
            Files.writeString(input, expected.get("input").getAsString());
            List<String> args = new ArrayList<>(List.of("forest", "--grammar",
                corpus.resolve(expected.get("grammar").getAsString() + ".ubnf").toString(), "--input", input.toString()));
            if (expected.has("entry")) args.addAll(List.of("--entry", expected.get("entry").getAsString()));
            if (expected.has("options")) {
                for (JsonElement option : expected.getAsJsonArray("options")) args.add(option.getAsString());
            }
            if (expected.has("names")) {
                JsonElement names = expected.get("names");
                Files.writeString(table, names.isJsonPrimitive() ? names.getAsString() : names.toString());
                args.addAll(List.of("--names", table.toString()));
            }
            var out = new ByteArrayOutputStream();
            var err = new ByteArrayOutputStream();
            int code = CodegenMain.run(args.toArray(String[]::new), new PrintStream(out, true, StandardCharsets.UTF_8),
                new PrintStream(err, true, StandardCharsets.UTF_8));
            List<String> command = new ArrayList<>(List.of(repo.resolve("rust/target/debug/unlaxer").toString()));
            command.addAll(args);
            Process rust = new ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.PIPE).start();
            String text = new String(rust.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            String rustErr = new String(rust.getErrorStream().readAllBytes(), StandardCharsets.UTF_8);
            int rustCode = rust.waitFor();
            if (expected.has("error")) {
                // An unusable --names table is a usage error with one line on standard error.
                String line = expected.get("error").getAsString() + System.lineSeparator();
                assertEquals(expected.toString(), List.of(2, "", line),
                    List.of(code, out.toString(StandardCharsets.UTF_8), err.toString(StandardCharsets.UTF_8)));
                assertEquals(expected.toString(), List.of(2, "", line.strip() + "\n"), List.of(rustCode, text, rustErr));
                continue;
            }
            check(expected, code, out.toString(StandardCharsets.UTF_8));
            check(expected, rustCode, text);
            assertEquals(expected.toString(), out.toString(StandardCharsets.UTF_8), text);
        }
        for (List<String> args : List.of(List.of("forest"), List.of("forest", "--grammar"),
                List.of("forest", "--grammar", "x", "--input", "y", "--max-nodes", "0"),
                List.of("forest", "--grammar", "x", "--input", "y", "--max-nodes", "99999999999"),
                List.of("forest", "--grammar", "x", "--input", "y", "--prefer", "A=1"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--select"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--prefer", "A"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--prefer", "=1"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--prefer", "A=1234567890"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--prefer", "A=1", "--prefer", "A=2"),
                List.of("forest", "--grammar", "x", "--input", "y", "--names", "n.json"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--names", "n.json", "--names", "m.json"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--names"),
                List.of("forest", "--grammar", "x", "--input", "y", "--claim", "A=<"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--claim", "A"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--claim", "=<"),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--claim", "A="),
                List.of("forest", "--grammar", "x", "--input", "y", "--select", "--claim", "A=<", "--claim", "A=>"))) {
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
        boolean selected = expected.has("selection")
            && expected.getAsJsonObject("selection").get("status").getAsString().equals("selected");
        assertEquals(label, expected.has("selection") ? selected ? 0 : 3 : (int) EXIT.get(status), code);
        for (String key : List.of("derivations", "furthest", "subject", "limit")) {
            if (expected.has(key)) assertEquals(label, expected.get(key), actual.get(key));
        }
        if (!status.equals("accepted")) return;
        boolean select = expected.has("options") && expected.getAsJsonArray("options").asList().stream()
            .anyMatch(option -> option.getAsString().equals("--select"));
        assertEquals(label, select, actual.has("selection"));
        if (select) {
            JsonObject chosen = actual.getAsJsonObject("selection").deepCopy();
            JsonElement names = chosen.remove("names");
            assertEquals(label, expected.has("names"), names != null);
            JsonObject wanted = expected.getAsJsonObject("selection");
            if (names != null) assertEquals(label, wanted.get("names"), names(names.getAsJsonArray()));
            selection(label, wanted, chosen);
        }
        assertEquals(label, !expected.get("derivations").getAsString().equals("1"), actual.get("ambiguous").getAsBoolean());
        if (!expected.has("trees")) return;
        List<String> trees = new ArrayList<>();
        JsonArray nodes = actual.getAsJsonArray("nodes");
        for (JsonElement root : actual.getAsJsonArray("roots")) trees.addAll(trees(nodes, root.getAsInt()));
        assertEquals(label, counts(expected.getAsJsonArray("trees").asList().stream().map(JsonElement::getAsString).toList()),
            counts(trees));
    }

    /** The selected tree in the notation of {@link #trees}, or the outermost ambiguities. */
    private static void selection(String label, JsonObject expected, JsonObject actual) {
        String status = expected.get("status").getAsString();
        assertEquals(label, status, actual.get("status").getAsString());
        switch (status) {
            case "selected" -> {
                assertEquals(label, expected.get("tree").getAsString(), tree(actual.getAsJsonObject("tree")));
                assertEquals(label, expected.get("value").getAsString(), value(actual.get("value")));
            }
            case "ambiguous" -> {
                assertEquals(label, expected.get("derivations"), actual.get("derivations"));
                List<JsonObject> places = new ArrayList<>();
                for (JsonElement element : actual.getAsJsonArray("ambiguities")) {
                    JsonObject place = element.getAsJsonObject();
                    assertEquals(label, place.get("candidates").getAsInt(), place.getAsJsonArray("alternatives").size());
                    JsonObject shown = new JsonObject();
                    for (String key : List.of("rule", "start", "end", "candidates")) shown.add(key, place.get(key));
                    places.add(shown);
                }
                assertEquals(label, expected.getAsJsonArray("ambiguities").asList(), new ArrayList<JsonElement>(places));
            }
            case "limit" -> assertEquals(label, expected.get("limit"), actual.get("limit"));
            default -> assertEquals(label, 1, actual.size());
        }
    }

    /** {@code Rule snapshot name@start:end required=found} for each checked name, in their order. */
    private static JsonArray names(JsonArray names) {
        JsonArray shown = new JsonArray();
        for (JsonElement element : names) {
            JsonObject name = element.getAsJsonObject();
            shown.add(name.get("rule").getAsString() + " " + name.get("snapshot").getAsString() + " "
                + name.get("name").getAsString() + "@" + name.get("start").getAsInt() + ":" + name.get("end").getAsInt()
                + " " + name.get("required").getAsString() + "=" + name.get("found").getAsString());
        }
        return shown;
    }

    /** {@code Type:Rule@start:end(field=value ...)}, {@code 'text'@start:end}, {@code [a, b]} or {@code null}. */
    private static String value(JsonElement value) {
        if (value.isJsonNull()) return "null";
        if (value.isJsonArray()) {
            List<String> items = new ArrayList<>();
            for (JsonElement item : value.getAsJsonArray()) items.add(value(item));
            return "[" + String.join(", ", items) + "]";
        }
        JsonObject object = value.getAsJsonObject();
        String span = "@" + object.get("start").getAsInt() + ":" + object.get("end").getAsInt();
        if (object.has("text")) return "'" + object.get("text").getAsString() + "'" + span;
        List<String> fields = new ArrayList<>();
        for (Map.Entry<String, JsonElement> field : object.getAsJsonObject("fields").entrySet()) {
            fields.add(field.getKey() + "=" + value(field.getValue()));
        }
        return object.get("type").getAsString() + ":" + object.get("rule").getAsString() + span + "("
            + String.join(" ", fields) + ")";
    }

    private static String tree(JsonObject tree) {
        boolean rule = tree.get("kind").getAsString().equals("rule");
        String row = "";
        for (JsonElement element : tree.getAsJsonArray("children")) {
            JsonObject child = element.getAsJsonObject();
            String value;
            boolean anonymous = false;
            if (child.has("tree")) {
                anonymous = !child.getAsJsonObject("tree").get("kind").getAsString().equals("rule");
                value = tree(child.getAsJsonObject("tree"));
            } else if (child.has("literal")) {
                value = "'" + child.get("literal").getAsString() + "'@" + child.get("start").getAsInt();
            } else {
                value = child.get("token").getAsString() + "@" + child.get("start").getAsInt();
            }
            if (!child.get("capture").isJsonNull()) {
                value = child.get("capture").getAsString() + "=" + (anonymous ? "[" + value + "]" : value);
            }
            row = row.isEmpty() || value.isEmpty() ? row + value : row + " " + value;
        }
        String name = tree.get("rule").getAsString()
            + (tree.get("type").isJsonNull() ? "" : ":" + tree.get("type").getAsString());
        return rule ? name + "(" + row + ")" : row;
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
