package org.unlaxer.dsl;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import com.google.gson.Strictness;
import com.google.gson.stream.JsonReader;
import com.google.gson.stream.JsonToken;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.BufferedInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.io.StringReader;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.Executors;
import java.util.regex.Pattern;
import org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.tooling.ParseForest;

/**
 * MCP service over stdio and loopback HTTP: grammar analysis of text in the request.
 *
 * <p>No request reads a file, resolves an import or starts a process. Only {@code generate} writes,
 * and only when the operator named an output root at startup: a new directory directly under that
 * root (#1117). See {@code docs/aot-and-services.md}; Rust's {@code unlaxer_generator::service}
 * answers the same.
 */
final class AnalysisService {
    /** Longest accepted message, in bytes. */
    static final int MESSAGE_LIMIT = 1 << 20;
    private static final int CONNECTIONS = 16;
    private static final int STACK = 16 << 20;
    private static final int NESTING = 127;
    private static final List<String> VERSIONS = List.of("2025-06-18", "2025-03-26", "2024-11-05");
    private static final Pattern INTEGER = Pattern.compile("0|-?[1-9][0-9]*");
    private static final Pattern LOCAL = Pattern.compile("http://(127\\.0\\.0\\.1|localhost)(:[0-9]+)?");
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().serializeNulls().create();
    private static final Pattern OUTPUT = Pattern.compile("[A-Za-z0-9_-]{1,64}");
    /** Skills that volta reads as resources, with the tools they need; the text is shared with Rust. */
    private static final List<String> SKILLS = List.of("build_dsl_with_unlaxer", "write_ubnf_grammar");

    private AnalysisService() {}

    private static final class Invalid extends RuntimeException {
        private static final long serialVersionUID = 1L;
        Invalid(String message) { super(message, null, false, false); }
    }

    private static final class Missing extends RuntimeException {
        private static final long serialVersionUID = 1L;
        Missing(String message) { super(message, null, false, false); }
    }

    /** The response to one JSON-RPC message, or empty for a notification. */
    static Optional<String> respond(byte[] message) {
        return respond(message, null);
    }

    /** As {@link #respond(byte[])}; {@code root}, when not null, enables {@code generate} under it. */
    static Optional<String> respond(byte[] message, Path root) {
        JsonElement value;
        try {
            value = parse(message);
        } catch (IOException | JsonParseException | IllegalStateException error) {
            return Optional.of(failure(JsonNull.INSTANCE, -32700, "Parse error"));
        }
        JsonObject request = value.isJsonObject() ? value.getAsJsonObject() : new JsonObject();
        JsonElement id = request.get("id");
        JsonElement replyTo = id == null || validId(id) ? id : JsonNull.INSTANCE;
        String method = string(request.get("method"));
        if (method == null || !"2.0".equals(string(request.get("jsonrpc"))) || replyTo != null && replyTo.isJsonNull()) {
            return Optional.of(failure(replyTo == null ? JsonNull.INSTANCE : replyTo, -32600, "Invalid Request"));
        }
        if (id == null) return Optional.empty();
        JsonObject response = new JsonObject();
        response.addProperty("jsonrpc", "2.0");
        response.add("id", id);
        JsonElement params = request.get("params");
        JsonObject arguments = params != null && params.isJsonObject() ? params.getAsJsonObject() : new JsonObject();
        try {
            switch (method) {
                case "initialize" -> response.add("result", initialize(arguments));
                case "ping" -> response.add("result", new JsonObject());
                case "tools/list" -> response.add("result", tools(root));
                case "tools/call" -> response.add("result", call(arguments, root));
                case "resources/list" -> response.add("result", resources(root));
                case "resources/read" -> response.add("result", read(arguments, root));
                default -> {
                    return Optional.of(failure(id, -32601, "Method not found"));
                }
            }
        } catch (Invalid error) {
            return Optional.of(failure(id, -32602, error.getMessage()));
        } catch (Missing error) {
            return Optional.of(failure(id, -32002, error.getMessage()));
        } catch (StackOverflowError | RuntimeException | IOException error) {
            return Optional.of(failure(id, -32603, "Internal error"));
        }
        return Optional.of(GSON.toJson(response));
    }

    private static JsonElement parse(byte[] message) throws IOException {
        String text;
        try {
            text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(message)).toString();
        } catch (CharacterCodingException error) {
            throw new JsonParseException(error);
        }
        JsonReader reader = new JsonReader(new StringReader(text));
        reader.setStrictness(Strictness.STRICT);
        reader.setNestingLimit(NESTING);
        JsonElement value = JsonParser.parseReader(reader);
        if (reader.peek() != JsonToken.END_DOCUMENT) throw new JsonParseException("trailing data");
        scalars(value);
        return value;
    }

    /** JSON escapes may spell unpaired surrogates, which are not text. */
    private static void scalars(JsonElement value) {
        if (value.isJsonArray()) {
            for (JsonElement element : value.getAsJsonArray()) scalars(element);
        } else if (value.isJsonObject()) {
            for (var entry : value.getAsJsonObject().entrySet()) {
                scalar(entry.getKey());
                scalars(entry.getValue());
            }
        } else if (string(value) != null) {
            scalar(string(value));
        }
    }

    private static void scalar(String text) {
        if (text.codePoints().anyMatch(c -> c >= 0xd800 && c <= 0xdfff)) throw new JsonParseException("surrogate");
    }

    private static boolean validId(JsonElement id) {
        if (string(id) != null) return true;
        if (!id.isJsonPrimitive() || !id.getAsJsonPrimitive().isNumber()) return false;
        if (!INTEGER.matcher(id.getAsString()).matches()) return false;
        try {
            Long.parseLong(id.getAsString());
            return true;
        } catch (NumberFormatException error) {
            return false;
        }
    }

    private static String string(JsonElement value) {
        return value instanceof JsonPrimitive primitive && primitive.isString() ? primitive.getAsString() : null;
    }

    private static String failure(JsonElement id, int code, String message) {
        JsonObject error = new JsonObject();
        error.addProperty("code", code);
        error.addProperty("message", message);
        JsonObject response = new JsonObject();
        response.addProperty("jsonrpc", "2.0");
        response.add("id", id);
        response.add("error", error);
        return GSON.toJson(response);
    }

    private static JsonObject initialize(JsonObject params) {
        String requested = string(params.get("protocolVersion"));
        JsonObject capabilities = new JsonObject();
        capabilities.add("tools", new JsonObject());
        capabilities.add("resources", new JsonObject());
        JsonObject info = new JsonObject();
        info.addProperty("name", "unlaxer");
        info.addProperty("version", "1");
        JsonObject result = new JsonObject();
        result.addProperty("protocolVersion", requested != null && VERSIONS.contains(requested) ? requested : VERSIONS.get(0));
        result.add("capabilities", capabilities);
        result.add("serverInfo", info);
        return result;
    }

    private static JsonObject tools(Path root) {
        JsonObject target = new JsonObject();
        JsonArray targets = new JsonArray();
        targets.add("java");
        targets.add("rust");
        target.addProperty("type", "string");
        target.add("enum", targets);
        JsonObject check = new JsonObject();
        check.add("grammar", text("UBNF source text"));
        check.add("target", target);
        JsonObject forest = new JsonObject();
        forest.add("grammar", text("UBNF source text"));
        forest.add("input", text("Text to parse"));
        forest.add("entry", text("Start rule; the @root rule by default"));
        JsonArray tools = new JsonArray();
        tools.add(tool("check", "Report whether a UBNF grammar can be generated for Java or Rust.",
            check, List.of("grammar", "target")));
        tools.add(tool("forest", "List every parse tree of an input, reading a UBNF grammar as context-free.",
            forest, List.of("grammar", "input")));
        if (root != null) {
            JsonObject generate = new JsonObject();
            generate.add("grammar", text("UBNF source text"));
            JsonObject output = text("Name of a new directory under the server's output root");
            output.addProperty("pattern", "^" + OUTPUT.pattern() + "$");
            generate.add("output", output);
            JsonObject tool = tool("generate", "Generate a Rust parser module from a UBNF grammar into a new directory"
                + " under the server's output root.", generate, List.of("grammar", "output"));
            JsonObject annotations = new JsonObject();
            annotations.addProperty("readOnlyHint", false);
            annotations.addProperty("destructiveHint", false);
            annotations.addProperty("idempotentHint", false);
            annotations.addProperty("openWorldHint", false);
            tool.add("annotations", annotations);
            tools.add(tool);
        }
        JsonObject result = new JsonObject();
        result.add("tools", tools);
        return result;
    }

    private static JsonObject text(String description) {
        JsonObject schema = new JsonObject();
        schema.addProperty("type", "string");
        schema.addProperty("description", description);
        return schema;
    }

    private static JsonObject tool(String name, String description, JsonObject properties, List<String> required) {
        JsonArray names = new JsonArray();
        required.forEach(names::add);
        JsonObject schema = new JsonObject();
        schema.addProperty("type", "object");
        schema.add("properties", properties);
        schema.add("required", names);
        schema.addProperty("additionalProperties", false);
        JsonObject annotations = new JsonObject();
        annotations.addProperty("readOnlyHint", true);
        annotations.addProperty("openWorldHint", false);
        JsonObject tool = new JsonObject();
        tool.addProperty("name", name);
        tool.addProperty("description", description);
        tool.add("inputSchema", schema);
        tool.add("annotations", annotations);
        return tool;
    }

    private static JsonObject call(JsonObject params, Path root) throws IOException {
        String name = string(params.get("name"));
        Set<String> allowed = switch (name == null || name.equals("generate") && root == null ? "" : name) {
            case "check" -> Set.of("grammar", "target");
            case "forest" -> Set.of("grammar", "input", "entry");
            case "generate" -> Set.of("grammar", "output");
            default -> throw new Invalid("Unknown tool: " + (name == null ? "" : name));
        };
        JsonElement value = params.has("arguments") ? params.get("arguments") : new JsonObject();
        if (!value.isJsonObject()) throw new Invalid("Invalid argument: arguments");
        JsonObject arguments = value.getAsJsonObject();
        // Report the first bad name in sorted order, so that both languages name the same one.
        for (String key : new TreeSet<>(arguments.keySet())) {
            if (!allowed.contains(key) || string(arguments.get(key)) == null) throw new Invalid("Invalid argument: " + key);
        }
        String grammar = required(arguments, "grammar");
        String text;
        if (name.equals("check")) {
            String target = required(arguments, "target");
            if (!Set.of("java", "rust").contains(target)) throw new Invalid("Invalid argument: target");
            text = PortabilityCheckCommand.toJson(target, PortabilityCheck.check(grammar,
                target.equals("java") ? PortabilityCheck.Target.JAVA : PortabilityCheck.Target.RUST));
        } else if (name.equals("generate")) {
            String output = required(arguments, "output");
            if (!OUTPUT.matcher(output).matches()) throw new Invalid("Invalid argument: output");
            text = GSON.toJson(generate(grammar, root, output));
        } else {
            text = forest(grammar, required(arguments, "input"), Optional.ofNullable(string(arguments.get("entry")))).toJson();
        }
        JsonObject content = new JsonObject();
        content.addProperty("type", "text");
        content.addProperty("text", text);
        JsonArray contents = new JsonArray();
        contents.add(content);
        JsonObject result = new JsonObject();
        result.add("content", contents);
        result.addProperty("isError", false);
        return result;
    }

    /** Checks, generates in memory, then writes a new directory; nothing is written unless all succeed so far. */
    private static JsonObject generate(String grammar, Path root, String output) throws IOException {
        JsonObject result = new JsonObject();
        result.addProperty("schemaVersion", 1);
        PortabilityCheck.Result check = PortabilityCheck.check(grammar, PortabilityCheck.Target.RUST);
        if (!check.portable()) {
            result.addProperty("status", "rejected");
            result.add("check", JsonParser.parseString(PortabilityCheckCommand.toJson("rust", check)));
            return result;
        }
        List<org.unlaxer.dsl.codegen.rust.RustBackend.GeneratedFile> files;
        try {
            var snapshot = UBNFMapper.parseWithSource(grammar);
            // Imports name files, and a request must not read any.
            if (snapshot.ast().grammars().stream().anyMatch(g -> !g.imports().isEmpty())) {
                result.addProperty("status", "unsupported");
                result.addProperty("subject", "imports");
                return result;
            }
            files = new org.unlaxer.dsl.codegen.rust.RustBackend().generateFile(snapshot.ast(), false, false, snapshot);
        } catch (RuntimeException error) {
            result.addProperty("status", "failed");
            return result;
        }
        List<byte[]> contents = new java.util.ArrayList<>();
        for (var file : files) {
            try {
                ByteBuffer bytes = StandardCharsets.UTF_8.newEncoder().encode(java.nio.CharBuffer.wrap(file.content()));
                byte[] content = new byte[bytes.remaining()];
                bytes.get(content);
                contents.add(content);
            } catch (CharacterCodingException error) {
                result.addProperty("status", "failed");
                return result;
            }
        }
        Path directory = root.resolve(output);
        try {
            Files.createDirectory(directory);
        } catch (FileAlreadyExistsException error) {
            result.addProperty("status", "exists");
            result.addProperty("output", output);
            return result;
        }
        JsonArray names = new JsonArray();
        TreeSet<String> sorted = new TreeSet<>();
        for (int index = 0; index < files.size(); index++) {
            Path destination = directory.resolve(files.get(index).relativePath()).normalize();
            if (!destination.startsWith(directory) || destination.equals(directory)) throw new IOException("outside");
            Files.createDirectories(destination.getParent());
            Files.write(destination, contents.get(index), StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE);
            sorted.add(files.get(index).relativePath());
        }
        sorted.forEach(names::add);
        result.addProperty("status", "generated");
        result.addProperty("output", output);
        result.add("files", names);
        return result;
    }

    private static List<String> skills(Path root) {
        return root == null ? List.of("write_ubnf_grammar") : SKILLS;
    }

    private static String skill(String name) {
        try (InputStream stream = AnalysisService.class.getResourceAsStream("/service-skills/" + name + ".md")) {
            return new String(stream.readAllBytes(), StandardCharsets.UTF_8);
        } catch (IOException error) {
            throw new java.io.UncheckedIOException(error);
        }
    }

    /** The {@code description} line of a skill's front matter. */
    private static String description(String text) {
        for (String line : text.split("\n")) {
            if (line.startsWith("description: ")) return line.substring("description: ".length());
        }
        return "";
    }

    private static JsonObject resources(Path root) {
        JsonArray resources = new JsonArray();
        for (String name : skills(root)) {
            JsonObject resource = new JsonObject();
            resource.addProperty("uri", "skill://" + name);
            resource.addProperty("name", name);
            resource.addProperty("description", description(skill(name)));
            resource.addProperty("mimeType", "text/markdown");
            resources.add(resource);
        }
        JsonObject result = new JsonObject();
        result.add("resources", resources);
        return result;
    }

    private static JsonObject read(JsonObject params, Path root) {
        String uri = string(params.get("uri"));
        if (uri == null) throw new Invalid("Invalid argument: uri");
        String name = uri.startsWith("skill://") ? uri.substring("skill://".length()) : "";
        if (!skills(root).contains(name)) throw new Missing("Resource not found: " + uri);
        JsonObject content = new JsonObject();
        content.addProperty("uri", uri);
        content.addProperty("mimeType", "text/markdown");
        content.addProperty("text", skill(name));
        JsonArray contents = new JsonArray();
        contents.add(content);
        JsonObject result = new JsonObject();
        result.add("contents", contents);
        return result;
    }

    private static String required(JsonObject arguments, String name) {
        String value = string(arguments.get(name));
        if (value == null) throw new Invalid("Invalid argument: " + name);
        return value;
    }

    private static ParseForest.Outcome forest(String grammar, String input, Optional<String> entry) {
        UBNFFile file;
        try {
            file = UBNFMapper.parse(grammar);
        } catch (IllegalArgumentException error) {
            return new ParseForest.InvalidGrammar();
        }
        // Imports name files, and a request must not read any.
        if (file.grammars().stream().anyMatch(g -> !g.imports().isEmpty())) return new ParseForest.Unsupported("imports");
        return ParseForest.parse(file, entry, input, ParseForest.Limits.DEFAULT);
    }

    /** One message per line until the end of input. */
    static void stdio(InputStream in, PrintStream out, Path root) throws IOException {
        InputStream input = new BufferedInputStream(in);
        while (true) {
            var line = new java.io.ByteArrayOutputStream();
            int next = input.read();
            if (next < 0) return;
            boolean large = false;
            for (; next >= 0 && next != '\n'; next = input.read()) {
                if (line.size() >= MESSAGE_LIMIT) large = true;
                else line.write(next);
            }
            Optional<String> response;
            if (large) response = Optional.of(failure(JsonNull.INSTANCE, -32600, "Message too large"));
            else if (blank(line.toByteArray())) response = Optional.empty();
            else response = respond(line.toByteArray(), root);
            if (response.isPresent()) {
                out.write((response.get() + "\n").getBytes(StandardCharsets.UTF_8));
                out.flush();
            }
        }
    }

    private static boolean blank(byte[] line) {
        for (byte value : line) if (value != ' ' && (value < 9 || value > 13)) return false;
        return true;
    }

    /** Serves until the process ends. Binds loopback only; port 0 picks a free port. */
    static void http(int port, PrintStream out, Path root) throws IOException {
        InetSocketAddress address = new InetSocketAddress(InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), port);
        HttpServer server = HttpServer.create(address, 0);
        server.setExecutor(Executors.newFixedThreadPool(CONNECTIONS, task -> new Thread(null, task, "unlaxer-serve", STACK)));
        server.createContext("/", exchange -> handle(exchange, root));
        server.start();
        out.println("http://127.0.0.1:" + server.getAddress().getPort());
        out.flush();
    }

    private static void handle(HttpExchange exchange, Path root) throws IOException {
        try (exchange) {
            String origin = exchange.getRequestHeaders().getFirst("Origin");
            String path = exchange.getRequestURI().getRawPath();
            String method = exchange.getRequestMethod();
            // A web page on another site must not reach a loopback service through the browser.
            byte[] body = exchange.getRequestBody().readNBytes(MESSAGE_LIMIT + 1);
            if (body.length > MESSAGE_LIMIT) reply(exchange, 413, "");
            else if (origin != null && !LOCAL.matcher(origin).matches()) reply(exchange, 403, "");
            else if ("/healthz".equals(path) && method.equals("GET")) {
                reply(exchange, 200, "{\"name\":\"unlaxer\",\"ok\":true}");
            } else if ("/mcp".equals(path) && method.equals("POST")) {
                Optional<String> response = respond(body, root);
                reply(exchange, response.isPresent() ? 200 : 202, response.orElse(""));
            } else {
                reply(exchange, "/healthz".equals(path) || "/mcp".equals(path) ? 405 : 404, "");
            }
        }
    }

    private static void reply(HttpExchange exchange, int status, String text) throws IOException {
        byte[] body = text.getBytes(StandardCharsets.UTF_8);
        if (body.length > 0) exchange.getResponseHeaders().set("Content-Type", "application/json");
        exchange.sendResponseHeaders(status, body.length == 0 ? -1 : body.length);
        if (body.length > 0) exchange.getResponseBody().write(body);
    }
}
