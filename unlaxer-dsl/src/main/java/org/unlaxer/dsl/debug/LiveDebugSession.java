package org.unlaxer.dsl.debug;

import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import org.unlaxer.source.DocumentSnapshot;

/** Explicit cooperative evaluation. Hooks are bounded and leave state unchanged on error. */
public final class LiveDebugSession {
    public record Stop(String label, int start, int end, Map<String, String> variables) {
        public Stop { variables = Collections.unmodifiableMap(new TreeMap<>(variables)); }
    }
    public record Tick(boolean exited, Stop stop) {
        public static Tick running() { return new Tick(false, null); }
        public static Tick stopped(Stop stop) { return new Tick(false, Objects.requireNonNull(stop)); }
        public static Tick finished() { return new Tick(true, null); }
    }
    /** Each tick executes one finite quantum; scope and AOT integrations implement this explicitly. */
    public interface Evaluator {
        default Set<String> capabilities() { return Set.of(); }
        Stop start(String source, JsonObject arguments);
        void resume(String command);
        Tick tick();
        Stop pause();
        default String evaluate(String expression) { throw new IllegalArgumentException("unsupported request"); }
        default String setVariable(String name, String value) { throw new IllegalArgumentException("unsupported request"); }
        default String source(String original) { throw new IllegalArgumentException("unsupported request"); }
        /** Idempotent cleanup, including relaunch and transport shutdown. */
        default void disconnect() {}
    }
    private static final Gson JSON = new GsonBuilder().serializeNulls().create();
    private final Evaluator evaluator;
    private final Set<String> capabilities;
    private long seq;
    private DocumentSnapshot source;
    private String program = "";
    private JsonObject arguments = new JsonObject();
    private boolean pending, running, closed;
    private Stop stop;
    private Set<Integer> breakpoints = new TreeSet<>();
    private int lineBase = 1, columnBase = 1;
    private String motion = "continue";
    public LiveDebugSession(Evaluator evaluator) {
        this.evaluator = Objects.requireNonNull(evaluator);
        capabilities = Set.copyOf(evaluator.capabilities());
    }
    private static JsonObject object(Object... entries) {
        JsonObject result = new JsonObject();
        for (int i = 0; i < entries.length; i += 2) result.add((String) entries[i], JSON.toJsonTree(entries[i + 1]));
        return result;
    }
    private static JsonElement get(JsonObject args, String key) { return args.has(key) ? args.get(key) : JsonNull.INSTANCE; }
    private static String string(JsonObject args, String key, String error) {
        JsonElement value = get(args, key);
        if (!value.isJsonPrimitive() || !value.getAsJsonPrimitive().isString()) throw new IllegalArgumentException(error);
        return value.getAsString();
    }
    private static void require(boolean value, String error) { if (!value) throw new IllegalArgumentException(error); }
    private static boolean integer(JsonElement value, int minimum) {
        if (!value.isJsonPrimitive() || !value.getAsJsonPrimitive().isNumber()) return false;
        double number = value.getAsDouble();
        return Double.isFinite(number) && number >= minimum && number <= Integer.MAX_VALUE && number == Math.rint(number);
    }
    private static boolean number(JsonObject args, String key, int expected) {
        JsonElement value = get(args, key);
        return integer(value, 0) && value.getAsDouble() == expected;
    }
    private static Path path(String text) {
        try { return text.isEmpty() ? null : Path.of(text).toAbsolutePath().normalize(); }
        catch (InvalidPathException error) { return null; }
    }
    private JsonObject event(String name, Object body) { return object("seq", ++seq, "type", "event", "event", name, "body", body); }
    private JsonObject stopped(String reason) { return event("stopped", object("reason", reason, "threadId", 1, "allThreadsStopped", true)); }
    private void validate(Stop proposed) {
        try {
            Objects.requireNonNull(proposed);
            source.check(new DocumentSnapshot.Span(proposed.start(), proposed.end()));
            source.lsp(proposed.start()); source.lsp(proposed.end());
        } catch (RuntimeException error) { throw new IllegalArgumentException("invalid evaluator span", error); }
    }
    private Stop requireStop() { require(stop != null && !running, "unavailable request"); return stop; }
    private void supports(String command) { require(capabilities.contains(command), "unsupported request"); }
    public List<JsonObject> request(JsonObject request) {
        List<JsonObject> events = new ArrayList<>();
        JsonElement commandValue = get(request, "command");
        String command = commandValue.isJsonPrimitive() && commandValue.getAsJsonPrimitive().isString() ? commandValue.getAsString() : "";
        JsonElement requestSeq = new JsonPrimitive(integer(get(request, "seq"), 1) ? (int) request.get("seq").getAsDouble() : 0);
        JsonObject response;
        try {
            require(!closed && !command.isEmpty() && get(request, "type").equals(new JsonPrimitive("request"))
                && requestSeq.getAsInt() != 0, "invalid request");
            JsonObject args = get(request, "arguments").isJsonObject() ? request.getAsJsonObject("arguments") : new JsonObject();
            Object body = handle(command, args, events);
            response = object("seq", ++seq, "type", "response", "request_seq", requestSeq, "command", command, "success", true, "body", body);
        } catch (RuntimeException error) {
            response = object("seq", ++seq, "type", "response", "request_seq", requestSeq, "command", command, "success", false, "message", error.getMessage());
        }
        List<JsonObject> output = new ArrayList<>(); output.add(response); output.addAll(events);
        long first = seq - output.size() + 1;
        for (int i = 0; i < output.size(); i++) output.get(i).addProperty("seq", first + i);
        return output;
    }
    private Object handle(String command, JsonObject args, List<JsonObject> events) {
        switch (command) {
            case "initialize":
                lineBase = get(args, "linesStartAt1").equals(new JsonPrimitive(false)) ? 0 : 1;
                columnBase = get(args, "columnsStartAt1").equals(new JsonPrimitive(false)) ? 0 : 1;
                return object("supportsConfigurationDoneRequest", true, "supportsEvaluateForHovers", capabilities.contains("evaluate"), "supportsSetVariable", capabilities.contains("setVariable"));
            case "launch": {
                String proposed = string(args, "program", "invalid program"); require(!proposed.isEmpty(), "invalid program");
                DocumentSnapshot snapshot;
                try { snapshot = new DocumentSnapshot(proposed, 0, Files.readString(Path.of(proposed))); }
                catch (IOException | IllegalArgumentException error) { throw new IllegalArgumentException("source unavailable", error); }
                evaluator.disconnect();
                if (!Objects.equals(path(program), path(proposed))) breakpoints.clear();
                program = proposed; source = snapshot; arguments = args.deepCopy(); pending = true; running = false; stop = null;
                events.add(event("initialized", null)); return null;
            }
            case "configurationDone":
                require(pending, "configurationDone requires a new launch"); pending = false;
                Stop initial = evaluator.start(source.text(), arguments); validate(initial); stop = initial;
                if (get(arguments, "stopOnEntry").equals(new JsonPrimitive(true))) events.add(stopped("entry"));
                else if (breakpoints.contains(source.lsp(initial.start()).line() + lineBase)) events.add(stopped("breakpoint"));
                else { evaluator.resume("continue"); motion = "continue"; running = true; }
                return null;
            case "setBreakpoints": {
                JsonElement requested = get(args, "source");
                boolean same = !program.isEmpty() && (requested.isJsonNull() || (requested.isJsonObject()
                    && get(requested.getAsJsonObject(), "path").isJsonPrimitive()
                    && get(requested.getAsJsonObject(), "path").getAsJsonPrimitive().isString()
                    && Objects.equals(path(program), path(requested.getAsJsonObject().get("path").getAsString()))));
                require(get(args, "breakpoints").isJsonArray(), "invalid breakpoints");
                Set<Integer> lines = new TreeSet<>(); List<JsonObject> results = new ArrayList<>();
                for (JsonElement value : args.getAsJsonArray("breakpoints")) {
                    require(value.isJsonObject(), "invalid breakpoint line"); JsonObject row = value.getAsJsonObject();
                    JsonElement line = get(row, "line");
                    require(integer(line, 0), "invalid breakpoint line");
                    require(get(row, "condition").isJsonNull() && get(row, "hitCondition").isJsonNull() && get(row, "logMessage").isJsonNull(), "unsupported request");
                    int normalizedLine = (int) line.getAsDouble();
                    lines.add(normalizedLine); results.add(object("line", normalizedLine, "verified", same));
                }
                if (same) breakpoints = lines; return object("breakpoints", results);
            }
            case "threads": return object("threads", List.of(object("id", 1, "name", "main")));
            case "stackTrace": {
                require(number(args, "threadId", 1), "unavailable request"); Stop current = requireStop();
                var start = source.lsp(current.start()); var end = source.lsp(current.end());
                return object("stackFrames", List.of(object("id", 0, "name", current.label(), "source", object("path", program),
                    "line", start.line() + lineBase, "column", start.character() + columnBase,
                    "endLine", end.line() + lineBase, "endColumn", end.character() + columnBase)));
            }
            case "scopes":
                requireStop(); require(number(args, "frameId", 0), "unavailable request");
                return object("scopes", List.of(object("name", "Evaluator", "variablesReference", 1, "expensive", false)));
            case "variables": {
                Stop current = requireStop(); require(number(args, "variablesReference", 1), "unavailable request");
                List<JsonObject> values = new ArrayList<>();
                current.variables().forEach((name, value) -> values.add(object("name", name, "value", value, "variablesReference", 0)));
                return object("variables", values);
            }
            case "continue", "next", "stepIn", "stepOut":
                requireStop(); require(number(args, "threadId", 1), "unavailable request");
                if (!command.equals("continue")) supports(command);
                evaluator.resume(command); motion = command; running = true;
                events.add(event("continued", object("threadId", 1, "allThreadsContinued", true)));
                return command.equals("continue") ? object("allThreadsContinued", true) : null;
            case "pause":
                supports(command); require(running && number(args, "threadId", 1), "unavailable request");
                Stop paused = evaluator.pause(); validate(paused); stop = paused; running = false;
                events.add(stopped("pause")); return null;
            case "evaluate":
                supports(command); requireStop(); require(get(args, "frameId").isJsonNull() || number(args, "frameId", 0), "unavailable request");
                return object("result", evaluator.evaluate(string(args, "expression", "invalid expression")), "variablesReference", 0);
            case "setVariable": {
                supports(command); requireStop(); require(number(args, "variablesReference", 1), "unavailable request");
                String name = string(args, "name", "invalid variable");
                String value = evaluator.setVariable(name, string(args, "value", "invalid variable"));
                Map<String, String> values = new TreeMap<>(stop.variables()); values.put(name, value);
                stop = new Stop(stop.label(), stop.start(), stop.end(), values);
                return object("value", value, "variablesReference", 0);
            }
            case "source":
                supports(command);
                require(source != null && number(args, "sourceReference", 0) && get(args, "source").isJsonObject()
                    && get(args.getAsJsonObject("source"), "path").isJsonPrimitive()
                    && get(args.getAsJsonObject("source"), "path").getAsJsonPrimitive().isString()
                    && Objects.equals(path(program), path(args.getAsJsonObject("source").get("path").getAsString())), "unavailable request");
                return object("content", evaluator.source(source.text()));
            case "disconnect": evaluator.disconnect(); running = false; stop = null; closed = true; return null;
            default: throw new IllegalArgumentException("unsupported request");
        }
    }
    public List<JsonObject> tick() {
        if (!running) return List.of();
        try {
            Tick tick = evaluator.tick();
            if (tick.exited()) { running = false; stop = null; return List.of(event("terminated", null), event("exited", object("exitCode", 0))); }
            if (tick.stop() == null) return List.of();
            validate(tick.stop());
            boolean breakpoint = breakpoints.contains(source.lsp(tick.stop().start()).line() + lineBase);
            if (motion.equals("continue") && !breakpoint) { evaluator.resume("continue"); return List.of(); }
            stop = tick.stop(); running = false; return List.of(stopped(breakpoint ? "breakpoint" : "step"));
        } catch (RuntimeException error) {
            running = false; stop = null; evaluator.disconnect();
            return List.of(event("output", object("category", "stderr", "output", error.getMessage())), event("terminated", null), event("exited", object("exitCode", 1)));
        }
    }
    /** One reader and one state owner: pause remains available while bounded ticks execute. */
    public void serveStdio() throws IOException, InterruptedException {
        BlockingQueue<Object> input = new ArrayBlockingQueue<>(32);
        Object eof = new Object();
        Thread reader = new Thread(() -> {
            try {
                while (true) {
                    byte[] bytes = readFrame(System.in);
                    if (bytes == null) { input.put(eof); break; }
                    String text = StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(bytes)).toString();
                    input.put(JsonParser.parseString(text).getAsJsonObject());
                }
            } catch (IOException | RuntimeException error) {
                try { input.put(error); } catch (InterruptedException interrupted) { Thread.currentThread().interrupt(); }
            } catch (InterruptedException error) { Thread.currentThread().interrupt(); }
        }, "live-dap-reader");
        reader.setDaemon(true); reader.start();
        try {
            while (!closed) {
                Object message = input.poll(1, TimeUnit.MILLISECONDS);
                if (message == eof) break;
                if (message instanceof Exception error) throw new IOException("invalid DAP frame", error);
                for (JsonObject value : message == null ? tick() : request((JsonObject) message)) {
                    byte[] bytes = JSON.toJson(value).getBytes(StandardCharsets.UTF_8);
                    System.out.write(("Content-Length: " + bytes.length + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
                    System.out.write(bytes); System.out.flush();
                }
            }
        } finally { evaluator.disconnect(); reader.interrupt(); }
    }
    private static byte[] readFrame(InputStream input) throws IOException {
        int length = -1, count = 0, headers = 0;
        while (true) {
            ByteArrayOutputStream line = new ByteArrayOutputStream();
            while (true) {
                int next = input.read();
                if (next == -1 && count == 0) return null;
                if (next == -1 || ++count > 8192 || next > 127) throw new IOException("invalid protocol header");
                line.write(next); if (next == '\n') break;
            }
            String text = line.toString(StandardCharsets.US_ASCII);
            if (!text.endsWith("\r\n")) throw new IOException("invalid protocol header");
            if (text.equals("\r\n")) break;
            if (++headers > 32) throw new IOException("too many protocol headers");
            int colon = text.indexOf(':'); if (colon < 0) throw new IOException("invalid protocol header");
            String key = text.substring(0, colon);
            String headerValue = text.substring(colon + 1).trim();
            if (key.equalsIgnoreCase("Content-Type") && headerValue.contains("charset=")
                    && !headerValue.endsWith("charset=utf-8") && !headerValue.endsWith("charset=utf8")) throw new IOException("unsupported charset");
            if (key.equalsIgnoreCase("Content-Length")) {
                String digits = text.substring(colon + 1).trim();
                if (length != -1 || digits.isEmpty() || !digits.chars().allMatch(c -> c >= '0' && c <= '9')) throw new IOException("invalid Content-Length");
                try { length = Integer.parseInt(digits); } catch (NumberFormatException error) { throw new IOException("invalid Content-Length", error); }
                if (length > 4 * 1024 * 1024) throw new IOException("invalid Content-Length");
            }
        }
        if (length < 0) throw new IOException("missing Content-Length");
        byte[] bytes = input.readNBytes(length); if (bytes.length != length) throw new EOFException(); return bytes;
    }
}
