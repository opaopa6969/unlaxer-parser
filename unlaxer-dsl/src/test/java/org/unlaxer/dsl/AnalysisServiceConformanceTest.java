package org.unlaxer.dsl;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assume.assumeTrue;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * The same MCP messages get the same answers from both real servers, over stdio and over HTTP.
 * Cases marked {@code root} run against servers started with {@code --output-root}; every such
 * server must leave the same files behind (#1117).
 */
public class AnalysisServiceConformanceTest {
    private static final String PING = "{\"jsonrpc\":\"2.0\",\"id\":\"sync\",\"method\":\"ping\"}";
    private static final JsonElement PONG = JsonParser.parseString("{\"jsonrpc\":\"2.0\",\"id\":\"sync\",\"result\":{}}");
    private static final int LIMIT = 1 << 20;
    @Rule public TemporaryFolder temporary = new TemporaryFolder();
    private final Path repo = Path.of("..").toAbsolutePath().normalize();
    private Path traps;
    private Path launched;

    @Test public void protocolAnswersAgreeWithoutStartingACompiler() throws Exception {
        boolean enabled = Boolean.getBoolean("rustConformance");
        if (!enabled) System.out.println("[assumption] AnalysisServiceConformanceTest requires -DrustConformance=true");
        assumeTrue("requires the native host", enabled);
        Process build = TestProcesses.builder("cargo", "build", "--locked", "-q", "--manifest-path",
            repo.resolve("rust/Cargo.toml").toString(), "-p", "unlaxer-generator").inheritIO().start();
        assertEquals(0, build.waitFor());
        traps();
        List<JsonObject> cases = JsonParser.parseString(Files.readString(
            repo.resolve("spec-corpus/analysis-service/cases.json"))).getAsJsonArray().asList().stream()
            .map(JsonElement::getAsJsonObject).toList();
        Map<String, List<String>> hosts = new LinkedHashMap<>();
        hosts.put("java", List.of(TestProcesses.javaExecutable(), "--enable-preview", "-cp",
            System.getProperty("java.class.path"), "org.unlaxer.dsl.CodegenMain"));
        hosts.put("rust", List.of(repo.resolve("rust/target/debug/unlaxer").toString()));
        Map<String, Path> roots = new LinkedHashMap<>();
        for (var host : hosts.entrySet()) {
            stdio(host.getKey(), host.getValue(), cases, null);
            http(host.getKey(), host.getValue(), cases, null);
            Path stdioRoot = temporary.newFolder().toPath();
            Path httpRoot = temporary.newFolder().toPath();
            stdio(host.getKey(), host.getValue(), cases, stdioRoot);
            http(host.getKey(), host.getValue(), cases, httpRoot);
            roots.put(host.getKey() + " stdio", stdioRoot);
            roots.put(host.getKey() + " http", httpRoot);
            commands(host.getKey(), host.getValue());
            String missing = temporary.getRoot().toPath().resolve("missing").toString();
            String file = temporary.newFile().toString();
            for (List<String> arguments : List.of(List.<String>of(), List.of("--http", "65536"), List.of("--http", "x"),
                    List.of("--stdio", "--output-root"), List.of("--stdio", "--output-root", ""),
                    List.of("--stdio", "--output-root", missing), List.of("--stdio", "--output-root", file),
                    List.of("--stdio", "--root", missing), List.of("--output-root", missing))) {
                Process usage = start(host.getValue(), Stream.concat(Stream.of("serve"), arguments.stream()).toArray(String[]::new));
                assertEquals(host.getKey(), 2, usage.waitFor());
            }
        }
        assertTrue("started: " + (Files.exists(launched) ? Files.readString(launched) : ""), !Files.exists(launched));
        Map<String, String> expected = null;
        for (var root : roots.entrySet()) {
            Map<String, String> written = tree(root.getValue());
            assertTrue(root.getKey(), written.containsKey("word/parser.rs") && written.containsKey("two_grammars/mod.rs"));
            if (expected == null) expected = written;
            else assertEquals(root.getKey(), expected, written);
        }
    }

    /** Every file under {@code root}, by relative path. */
    private static Map<String, String> tree(Path root) throws Exception {
        Map<String, String> files = new java.util.TreeMap<>();
        try (Stream<Path> paths = Files.walk(root)) {
            for (Path path : paths.filter(Files::isRegularFile).toList()) {
                files.put(root.relativize(path).toString().replace('\\', '/'), Files.readString(path));
            }
        }
        return files;
    }

    private static List<JsonObject> selected(List<JsonObject> cases, Path root) {
        return cases.stream().filter(value -> value.has("root") == (root != null)).toList();
    }

    private static String[] serve(Path root, String... arguments) {
        List<String> all = new ArrayList<>(List.of("serve"));
        all.addAll(List.of(arguments));
        if (root != null) all.addAll(List.of("--output-root", root.toString()));
        return all.toArray(String[]::new);
    }

    private void stdio(String host, List<String> command, List<JsonObject> all, Path root) throws Exception {
        Process server = start(command, serve(root, "--stdio"));
        try (var in = server.outputWriter(StandardCharsets.UTF_8); var out = reader(server)) {
            for (JsonObject value : selected(all, root)) {
                String label = host + " stdio " + value.get("name").getAsString();
                // The ping shows that a notification has no answer.
                in.write("\n" + value.get("message").getAsString() + "\n" + PING + "\n");
                in.flush();
                boolean answered = !value.has("response") || !value.get("response").isJsonNull();
                if (answered) check(label, value, out.readLine());
                assertEquals(label, PONG, JsonParser.parseString(out.readLine()));
            }
            for (int extra : List.of(0, 1)) {
                in.write(PING + " ".repeat(LIMIT - PING.length() + extra) + "\n");
                in.flush();
                JsonObject answer = JsonParser.parseString(out.readLine()).getAsJsonObject();
                assertEquals(host + extra, extra == 1, answer.has("error"));
                if (extra == 1) assertEquals(host, -32600, answer.getAsJsonObject("error").get("code").getAsInt());
            }
            in.close();
            org.unlaxer.dsl.TestProcesses.awaitExit(server, 20, TimeUnit.SECONDS, host);
            assertEquals(host, 0, server.exitValue());
        } finally {
            server.destroyForcibly();
        }
    }

    private void http(String host, List<String> command, List<JsonObject> all, Path root) throws Exception {
        Process server = start(command, serve(root, "--http", "0"));
        try (var out = reader(server)) {
            String url = out.readLine();
            assertTrue(host + url, url.matches("http://127\\.0\\.0\\.1:[0-9]+"));
            for (JsonObject value : selected(all, root)) {
                String label = host + " http " + value.get("name").getAsString();
                var answer = send(url, "POST", "/mcp", value.get("message").getAsString(), null);
                if (value.has("response") && value.get("response").isJsonNull()) {
                    assertEquals(label, 202, answer.statusCode());
                    assertEquals(label, "", answer.body());
                } else {
                    assertEquals(label, 200, answer.statusCode());
                    assertEquals(label, "application/json", answer.headers().firstValue("content-type").orElse(""));
                    check(label, value, answer.body());
                }
            }
            if (root != null) return;
            var health = send(url, "GET", "/healthz", "", null);
            assertEquals(host, 200, health.statusCode());
            assertEquals(host, "{\"name\":\"unlaxer\",\"ok\":true}", health.body());
            record Expected(int status, String method, String path, String body, String origin) {}
            for (Expected expected : List.of(
                    new Expected(405, "GET", "/mcp", "", null), new Expected(405, "DELETE", "/mcp", "", null),
                    new Expected(405, "POST", "/healthz", "", null), new Expected(404, "GET", "/", "", null),
                    new Expected(404, "POST", "/mcp/", PING, null), new Expected(200, "POST", "/mcp?x=1", PING, null),
                    new Expected(200, "POST", "/mcp", PING, "http://localhost:8080"),
                    new Expected(200, "POST", "/mcp", PING, "http://127.0.0.1"),
                    new Expected(403, "POST", "/mcp", PING, "https://example.com"),
                    new Expected(403, "POST", "/mcp", PING, "http://localhost.example.com"),
                    new Expected(403, "POST", "/mcp", PING, "null"),
                    new Expected(403, "GET", "/healthz", "", "https://example.com"),
                    new Expected(200, "POST", "/mcp", PING + " ".repeat(LIMIT - PING.length()), null),
                    new Expected(413, "POST", "/mcp", PING + " ".repeat(LIMIT - PING.length() + 1), null))) {
                var answer = send(url, expected.method, expected.path, expected.body, expected.origin);
                String body = expected.body.length() > 100 ? "large" : expected.body;
                assertEquals(host + expected.method + expected.path + body + expected.origin, expected.status, answer.statusCode());
            }
            // Deeply nested grammar text is refused, and the server goes on.
            String deep = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"forest\",\"arguments\":"
                + "{\"input\":\"a\",\"grammar\":\"grammar D { @root D ::= " + "(".repeat(20000) + "'a'" + ")".repeat(20000) + " ; }\"}}}";
            assertEquals(host, 200, send(url, "POST", "/mcp", deep, null).statusCode());
            assertEquals(host, PONG, JsonParser.parseString(send(url, "POST", "/mcp", PING, null).body()));
        } finally {
            server.destroyForcibly();
        }
    }

    /** Analysis and source generation never need the target language's compiler. */
    private void commands(String host, List<String> command) throws Exception {
        Path grammar = repo.resolve("spec-corpus/parse-forest/expr.ubnf");
        Path input = temporary.newFile().toPath();
        Files.writeString(input, "1+2");
        assertEquals(host, 0, start(command, "forest", "--grammar", grammar.toString(), "--input", input.toString()).waitFor());
        Path portable = temporary.newFile().toPath();
        Files.writeString(portable, "grammar Word {\n  @package: example.word\n\n  @root\n"
            + "  @mapping(Word, params=[text])\n  Word ::= 'a' @text ;\n}\n");
        assertEquals(host, 0, start(command, "check", "--target", "java", "--grammar", portable.toString()).waitFor());
        assertEquals(host, 0, start(command, "generate", "--target", "rust", "--grammar", portable.toString(),
            "--output", temporary.newFolder().toString()).waitFor());
    }

    private void check(String label, JsonObject expected, String actual) throws Exception {
        JsonObject answer = JsonParser.parseString(actual).getAsJsonObject();
        if (expected.has("resource")) {
            // The skill text is one file in the repository, read by both hosts.
            JsonObject content = answer.getAsJsonObject("result").getAsJsonArray("contents").get(0).getAsJsonObject();
            String uri = JsonParser.parseString(expected.get("message").getAsString()).getAsJsonObject()
                .getAsJsonObject("params").get("uri").getAsString();
            assertEquals(label, uri, content.get("uri").getAsString());
            assertEquals(label, "text/markdown", content.get("mimeType").getAsString());
            assertEquals(label, Files.readString(repo.resolve(expected.get("resource").getAsString())),
                content.get("text").getAsString());
            return;
        }
        if (!expected.has("text")) {
            assertEquals(label, expected.get("response"), answer);
            return;
        }
        assertEquals(label + actual, 7, answer.get("id").getAsInt());
        JsonObject result = answer.getAsJsonObject("result");
        assertEquals(label, false, result.get("isError").getAsBoolean());
        assertEquals(label, 1, result.getAsJsonArray("content").size());
        JsonObject content = result.getAsJsonArray("content").get(0).getAsJsonObject();
        assertEquals(label, "text", content.get("type").getAsString());
        JsonObject text = JsonParser.parseString(content.get("text").getAsString()).getAsJsonObject();
        for (var entry : expected.getAsJsonObject("text").entrySet()) {
            assertEquals(label + " " + entry.getKey(), entry.getValue(), text.get(entry.getKey()));
        }
    }

    /** Shared: {@code HttpClient} is not {@code AutoCloseable} on JDK 17. */
    private static final HttpClient CLIENT = HttpClient.newBuilder().version(HttpClient.Version.HTTP_1_1).build();

    private static HttpResponse<String> send(String url, String method, String path, String body, String origin)
            throws Exception {
        var request = HttpRequest.newBuilder(URI.create(url + path)).method(method, body.isEmpty()
            ? HttpRequest.BodyPublishers.noBody() : HttpRequest.BodyPublishers.ofString(body));
        if (origin != null) request.header("Origin", origin);
        return CLIENT.send(request.build(), HttpResponse.BodyHandlers.ofString());
    }

    private static BufferedReader reader(Process process) {
        return new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8));
    }

    private Process start(List<String> command, String... arguments) throws Exception {
        List<String> all = new ArrayList<>(command);
        all.addAll(List.of(arguments));
        var builder = TestProcesses.builder(all).redirectError(temporary.newFile());
        builder.environment().put("PATH", traps.toString());
        return builder.start();
    }

    private void traps() throws Exception {
        traps = temporary.newFolder().toPath();
        launched = temporary.getRoot().toPath().resolve("launched");
        for (String name : List.of("java", "javac", "rustc", "cargo", "cc", "ld", "node", "sh")) {
            Path trap = traps.resolve(name);
            Files.writeString(trap, "#!/bin/sh\necho " + name + " >> '" + launched + "'\nexit 1\n");
            assertTrue(trap.toFile().setExecutable(true));
        }
    }
}
