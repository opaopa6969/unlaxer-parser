package org.unlaxer.dsl.codegen.propertybased;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.regex.Pattern;

/**
 * ubnfc (opaopa6969/ubnfc) as the third oracle of the property-based differential test (#1056).
 *
 * <p>Enabled by {@code -Dpbt.ubnfc=<ubnfc checkout>}; the checkout must be at the commit pinned in
 * {@value #PIN} and clean. ubnfc compiles the same grammar text (front → Grammar IR → Rust and Java
 * backends, {@link Backend}) into parsers without the Classic runtime; each backend's generated JSON
 * Lines driver is run on every input the Classic hosts observed. The Java backend is built with
 * {@code javax.tools} from the checkout (JDK only, no Maven, #1156); {@code -Dpbt.ubnfc.backends=rust}
 * or {@code =java} limits the comparison to one backend. The comparison is against the Classic Java observation of
 * {@code OFF/AUTO/false}: Classic already requires Java and Rust and all 12 configurations to agree,
 * so one Classic value stands for all of them.
 *
 * <p>Compared: frontend acceptance (and the code of an expected rejection), prefix acceptance
 * {@code ok}, the consumed and matched cursors, the full-input diagnostic kind and CP offset, and
 * the canonical {@code @mapping} AST, each with ubnfc memo on and off. Not compared: the CST (the
 * driver does not publish a Classic-shaped tree), {@code CAPTURE} bindings (not public in ubnfc;
 * {@code SAME_AS} is observed through acceptance), rule stacks and expected-token spellings (host
 * specific, ubnfc D-011 / D-112).
 *
 * <p>A grammar the ubnfc front rejects with an {@code E-*-UNSUPPORTED} code (ubnfc D-085: meaning
 * that cannot be lowered to the IR) is classified as known out of scope, counted in
 * {@link ParityHarness.Stats#ubnfcUnsupported}, and not observed. Other differences are findings
 * with the kind prefix {@code ubnfc:} (frontend) or the backend's {@code ubnfc-rust:} /
 * {@code ubnfc-java:} (driver build and observations).
 */
final class UbnfcOracle {
    static final String PIN = "spec-corpus/property-based/ubnfc-pin.env";
    static final String PROPERTY = "pbt.ubnfc";
    static final String BACKENDS = "pbt.ubnfc.backends";
    /** Package of the Java backend's generated sources; every grammar has its own directory. */
    static final String JAVA_PACKAGE = "target";

    /** A ubnfc backend; {@link #kind} prefixes its findings and configurations. */
    enum Backend {
        RUST("ubnfc-rust"), JAVA("ubnfc-java");

        final String kind;

        Backend(String kind) {
            this.kind = kind;
        }

        /** The backends named by {@code -Dpbt.ubnfc.backends} (comma separated), all by default. */
        static List<Backend> fromProperty() {
            String names = System.getProperty(BACKENDS, "");
            if (names.isBlank()) return List.of(values());
            var result = new ArrayList<Backend>();
            for (String name : names.split(",")) {
                String n = name.strip();
                if (n.isEmpty()) continue;
                Backend backend = java.util.Arrays.stream(values()).filter(b -> b.name().equalsIgnoreCase(n)).findFirst()
                        .orElseThrow(() -> new IllegalArgumentException("-D" + BACKENDS + ": unknown backend " + n + " (rust, java)"));
                if (!result.contains(backend)) result.add(backend);
            }
            if (result.isEmpty()) throw new IllegalArgumentException("-D" + BACKENDS + " names no backend");
            return List.copyOf(result);
        }
    }
    static final Pattern UNSUPPORTED = Pattern.compile("E-[A-Z0-9-]*UNSUPPORTED");
    private static final Pattern CODE = Pattern.compile("E-[A-Z0-9]+(?:-[A-Z0-9]+)*");
    private static final Pattern SHA = Pattern.compile("[0-9a-f]{40}");
    /** Classic configuration all ubnfc observations are compared with. */
    static final String CLASSIC = "OFF/AUTO/false";
    /** ubnfc driver configurations: memoization on (the driver default) and off. */
    static final List<String> CONFIGS = List.of("memo", "no-memo");
    static final List<String> KEYS = List.of("ok", "pos", "matched", "diag", "ast");
    private static final Gson JSON = new GsonBuilder().disableHtmlEscaping().serializeNulls().create();

    final Path checkout;
    final String commit;
    final List<Backend> backends;
    /** Milliseconds spent building the ubnfc tools (cargo, and javac of the Java backend). */
    final long buildMillis;
    private final Path work;
    private final Path front;
    private final Path backend;
    /** {@code org.unlaxer.ubnfc.java.Main.main} of the Java backend built from the checkout, or null. */
    private final java.lang.reflect.Method javaMain;

    /** Result of the ubnfc front on one grammar. */
    record Front(boolean accepted, String output, Path ir) {
        /** The {@code E-*-UNSUPPORTED} code of a rejection (ubnfc D-085), or null. */
        String unsupported() {
            if (accepted) return null;
            var m = UNSUPPORTED.matcher(output);
            return m.find() ? m.group() : null;
        }

        boolean rejectedWith(String code) {
            return !accepted && output.contains(code);
        }

        String describe() {
            if (accepted) return "accepted";
            var codes = new java.util.TreeSet<String>();
            var m = CODE.matcher(output);
            while (m.find()) codes.add(m.group());
            String text = String.join(" / ", output.strip().lines().toList());
            return "rejected " + codes + ": " + (text.length() > 600 ? text.substring(0, 600) + "..." : text);
        }
    }

    /** The pinned repository and commit, read from {@value #PIN}. */
    static Map<String, String> pin(Path repo) throws Exception {
        var values = new LinkedHashMap<String, String>();
        for (String line : Files.readAllLines(repo.resolve(PIN), StandardCharsets.UTF_8)) {
            String text = line.strip();
            if (text.isEmpty() || text.startsWith("#")) continue;
            int eq = text.indexOf('=');
            if (eq <= 0) throw new IllegalStateException(PIN + ": not KEY=VALUE: " + line);
            values.put(text.substring(0, eq), text.substring(eq + 1));
        }
        if (!values.containsKey("UBNFC_REPO")) throw new IllegalStateException(PIN + ": UBNFC_REPO is missing");
        if (!SHA.matcher(values.getOrDefault("UBNFC_COMMIT", "")).matches())
            throw new IllegalStateException(PIN + ": UBNFC_COMMIT must be a full 40-digit SHA-1");
        return values;
    }

    /** The oracle named by {@code -Dpbt.ubnfc}, or null when the property is unset. */
    static UbnfcOracle fromProperty(Path repo, Path work) throws Exception {
        String dir = System.getProperty(PROPERTY);
        if (dir == null || dir.isBlank()) return null;
        return new UbnfcOracle(repo, Path.of(dir.strip()).toAbsolutePath().normalize(), work);
    }

    UbnfcOracle(Path repo, Path checkout, Path work) throws Exception {
        this.checkout = checkout;
        this.work = work;
        String pinned = pin(repo).get("UBNFC_COMMIT");
        var head = ParityHarness.execute(work, List.of("git", "-C", checkout.toString(), "rev-parse", "HEAD"), "", 60);
        commit = head.output().strip();
        if (head.code() != 0 || !commit.equals(pinned))
            throw new IllegalStateException(checkout + " is at " + commit + ", not the pinned ubnfc " + pinned
                    + " (" + PIN + "; scripts/pbt-ubnfc.sh checks it out)");
        var status = ParityHarness.execute(work, List.of("git", "-C", checkout.toString(), "status", "--porcelain",
                "--untracked-files=no"), "", 60);
        if (status.code() != 0 || !status.output().isBlank())
            throw new IllegalStateException(checkout + " has local changes; the oracle must be the pinned commit:\n" + status.output());
        backends = Backend.fromProperty();
        long started = System.currentTimeMillis();
        var build = ParityHarness.execute(work, List.of("cargo", "build", "--locked", "--quiet", "--manifest-path",
                checkout.resolve("Cargo.toml").toString(), "-p", "ubnfc-front", "-p", "ubnfc-rust"), "", 1_800);
        if (build.code() != 0) throw new AssertionError("building ubnfc failed:\n" + build.output());
        String target = System.getenv("CARGO_TARGET_DIR");
        Path debug = (target == null || target.isBlank() ? checkout.resolve("target") : Path.of(target)).resolve("debug");
        front = debug.resolve("ubnfc");
        backend = debug.resolve("ubnfc-rust");
        javaMain = backends.contains(Backend.JAVA) ? buildJavaBackend() : null;
        buildMillis = System.currentTimeMillis() - started;
    }

    /**
     * Compiles {@code ubnfc-java} of the checkout with {@code javax.tools} and lays out its resources
     * as its Maven build does ({@code src/main/resources}, {@code runtime-template/src/main/java} →
     * {@code runtime/}, {@code ir/schema} → {@code schema/}); the generator has no dependencies.
     */
    private java.lang.reflect.Method buildJavaBackend() throws Exception {
        Path module = checkout.resolve("ubnfc-java");
        Path classes = Files.createDirectories(work.resolve("ubnfc-java-backend"));
        String failure = javac(sources(module.resolve("src/main/java")), classes, "21");
        if (failure != null) throw new AssertionError("building the ubnfc Java backend failed:\n" + failure);
        copyTree(module.resolve("src/main/resources"), classes);
        copyTree(module.resolve("runtime-template/src/main/java"), classes.resolve("runtime"));
        copyTree(checkout.resolve("ir/schema"), classes.resolve("schema"));
        // Never closed: the generator classes stay loaded for the whole run.
        var loader = new java.net.URLClassLoader(new java.net.URL[] {classes.toUri().toURL()}, ClassLoader.getPlatformClassLoader());
        return loader.loadClass("org.unlaxer.ubnfc.java.Main").getMethod("main", String[].class);
    }

    private static List<Path> sources(Path root) throws Exception {
        try (var files = Files.walk(root)) {
            return files.filter(f -> f.toString().endsWith(".java")).sorted().toList();
        }
    }

    private static void copyTree(Path from, Path to) throws Exception {
        try (var files = Files.walk(from)) {
            for (Path f : files.sorted().toList()) {
                Path dest = to.resolve(from.relativize(f).toString());
                if (Files.isDirectory(f)) Files.createDirectories(dest);
                else Files.copy(f, dest, java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            }
        }
    }

    /** Compiles {@code sources} into {@code classes} in process; the diagnostics on failure, else null. */
    private static String javac(List<Path> sources, Path classes, String release) throws Exception {
        var compiler = javax.tools.ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IllegalStateException("javax.tools needs a JDK, not a JRE");
        var diagnostics = new java.io.StringWriter();
        try (var files = compiler.getStandardFileManager(null, java.util.Locale.ROOT, StandardCharsets.UTF_8)) {
            boolean ok = compiler.getTask(diagnostics, files, null,
                    List.of("--release", release, "-encoding", "UTF-8", "-nowarn", "-proc:none", "-d", classes.toString()), null,
                    files.getJavaFileObjectsFromPaths(sources)).call();
            return ok ? null : diagnostics.toString();
        }
    }

    /** Intentional ubnfc / Classic differences ({@code D-NNN} → reasons) of the pinned checkout. */
    Map<String, List<String>> decisions() throws Exception {
        var file = checkout.resolve("fixtures/classic/differences.json");
        var result = new TreeMap<String, List<String>>();
        var root = JsonParser.parseString(Files.readString(file, StandardCharsets.UTF_8)).getAsJsonObject();
        var d = Pattern.compile("D-\\d{3}");
        for (var host : root.entrySet())
            for (var entry : host.getValue().getAsJsonObject().entrySet()) {
                var o = entry.getValue().getAsJsonObject();
                if (!"intentional".equals(o.get("status").getAsString())) continue;
                String reason = o.get("reason").getAsString();
                var m = d.matcher(reason);
                while (m.find()) result.computeIfAbsent(m.group(), unused -> new ArrayList<>()).add(host.getKey() + ":" + entry.getKey());
            }
        return result;
    }

    Front front(Path grammarDir) throws Exception {
        Path ir = grammarDir.resolve("ubnfc.ir.json");
        // A timeout is no rejection (#1157); the harness names the case.
        var result = ParityHarness.finished(ParityHarness.execute(work, List.of(front.toString(), "ir", "--grammar",
                grammarDir.resolve("grammar.ubnf").toString(), "--out", ir.toString()), "", 60), null, null);
        return new Front(result.code() == 0, result.output(), ir);
    }

    /** A compiled driver's command line, or the failing step and its output. */
    record Compiled(List<String> driver, String failure, String output) {}

    /**
     * Generates and compiles the driver of each grammar for each backend, at most four at a time;
     * the milliseconds spent per backend are added to {@code millis}.
     */
    Map<Path, Map<Backend, Compiled>> compile(List<Path> grammarDirs, Map<Backend, Long> millis) throws Exception {
        var results = new LinkedHashMap<Path, Map<Backend, Compiled>>();
        for (Path g : grammarDirs) results.put(g, new java.util.EnumMap<>(Backend.class));
        ExecutorService pool = Executors.newFixedThreadPool(Math.max(1, Math.min(4, grammarDirs.size())));
        try {
            for (Backend b : backends) {
                long started = System.currentTimeMillis();
                var futures = new LinkedHashMap<Path, Future<Compiled>>();
                for (Path g : grammarDirs) futures.put(g, pool.submit(() -> b == Backend.RUST ? compileRust(g) : compileJava(g)));
                for (var e : futures.entrySet()) {
                    try {
                        results.get(e.getKey()).put(b, e.getValue().get());
                    } catch (java.util.concurrent.ExecutionException failed) {
                        // A timed-out generate or compile is no build failure (#1157); the harness names the case.
                        if (failed.getCause() instanceof ParityHarness.ProcessTimeout timeout)
                            throw new ParityHarness.ProcessTimeout(e.getKey().toString(), null, timeout.getMessage());
                        throw failed;
                    }
                }
                millis.merge(b, System.currentTimeMillis() - started, Long::sum);
            }
        } finally {
            pool.shutdownNow();
        }
        return results;
    }

    private Compiled compileJava(Path g) throws Exception {
        Path out = g.resolve("ubnfc-java");
        try {
            javaMain.invoke(null, (Object) new String[] {"--ir", g.resolve("ubnfc.ir.json").toString(), "--out",
                out.resolve("src").toString(), "--package", JAVA_PACKAGE, "--emit-driver"});
        } catch (java.lang.reflect.InvocationTargetException error) {
            var cause = error.getCause();
            var text = new java.io.StringWriter();
            cause.printStackTrace(new java.io.PrintWriter(text));
            return new Compiled(null, "generate", text.toString());
        }
        Path classes = Files.createDirectories(out.resolve("classes"));
        // The generated sources target Java 17 (ubnfc D-081).
        String failure = javac(sources(out.resolve("src")), classes, "17");
        if (failure != null) return new Compiled(null, "compile", failure);
        String java = Path.of(System.getProperty("java.home"), "bin", "java").toString();
        return new Compiled(List.of(java, "-cp", classes.toString(), JAVA_PACKAGE + ".driver.Driver"), null, null);
    }

    private Compiled compileRust(Path g) throws Exception {
        Path out = g.resolve("ubnfc");
        var generate = ParityHarness.finished(ParityHarness.execute(work, List.of(backend.toString(), "--ir", g.resolve("ubnfc.ir.json").toString(),
                "--out", out.toString(), "--emit-driver"), "", 120), null, null);
        if (generate.code() != 0) return new Compiled(null, "generate", generate.output());
        Path lib = out.resolve("libubnfc_generated.rlib");
        var library = ParityHarness.finished(ParityHarness.execute(work, List.of("rustc", "--edition=2021", "-A", "warnings", "--crate-type=rlib",
                "--crate-name=ubnfc_generated", out.resolve("mod.rs").toString(), "-o", lib.toString()), "", 600), null, null);
        if (library.code() != 0) return new Compiled(null, "compile", library.output());
        Path driver = out.resolve("driver");
        var binary = ParityHarness.finished(ParityHarness.execute(work, List.of("rustc", "--edition=2021", "-A", "warnings", "--crate-name=driver",
                "--extern", "ubnfc_generated=" + lib, out.resolve("src/bin/driver.rs").toString(), "-o", driver.toString()), "", 600), null, null);
        if (binary.code() != 0) return new Compiled(null, "compile", binary.output());
        return new Compiled(List.of(driver.toString()), null, null);
    }

    /** Observations by input and configuration; a failed run yields the driver output. */
    record Observed(Map<String, Map<String, JsonObject>> rows, String failure) {}

    Observed observe(List<String> driver, String grammar, List<String> inputs, int seconds) throws Exception {
        var stdin = new StringBuilder();
        for (int i = 0; i < inputs.size(); i++)
            for (String config : CONFIGS) {
                var options = new JsonObject();
                options.addProperty("lexical", false);
                options.addProperty("scope", false);
                options.addProperty("memo", config.equals("memo"));
                var request = new JsonObject();
                request.addProperty("id", i + "/" + config);
                request.addProperty("grammar", grammar);
                request.add("entry", JsonNull.INSTANCE);
                request.addProperty("input", inputs.get(i));
                request.add("options", options);
                stdin.append(JSON.toJson(request)).append('\n');
            }
        // A timed-out driver is no driver failure (#1157); the harness names the case.
        var result = ParityHarness.finished(ParityHarness.execute(work, driver, stdin.toString(), seconds), null, null);
        var rows = new LinkedHashMap<String, Map<String, JsonObject>>();
        for (String input : inputs) rows.put(input, new LinkedHashMap<>());
        try {
            for (String line : result.output().lines().toList()) {
                var row = JsonParser.parseString(line).getAsJsonObject();
                String[] id = row.get("id").getAsString().split("/", 2);
                if (row.has("error")) return new Observed(rows, "request " + row.get("id") + ": " + row.get("error"));
                rows.get(inputs.get(Integer.parseInt(id[0]))).put(id[1], normalize(row));
            }
        } catch (RuntimeException malformed) {
            return new Observed(rows, "exit=" + result.code() + " " + malformed + " " + tail(result.output()));
        }
        boolean complete = rows.values().stream().allMatch(r -> r.size() == CONFIGS.size());
        if (result.code() != 0 || !complete) return new Observed(rows, "exit=" + result.code() + " " + tail(result.output()));
        return new Observed(rows, null);
    }

    /** One driver response in the shape of the Classic observation ({@link #KEYS}). */
    static JsonObject normalize(JsonObject row) {
        var out = new JsonObject();
        out.add("ok", row.get("accepted"));
        out.add("pos", row.get("consumed"));
        out.add("matched", row.get("matched"));
        JsonElement diag = JsonNull.INSTANCE;
        for (var d : row.getAsJsonArray("diagnostics")) {
            var o = d.getAsJsonObject();
            var primary = new JsonObject();
            primary.add("kind", o.get("kind"));
            primary.add("offset", o.get("offset"));
            diag = primary;
            break;
        }
        out.add("diag", diag);
        boolean mapError = row.has("mappingError") && !row.get("mappingError").isJsonNull();
        out.add("ast", mapError ? new JsonPrimitive("map-error") : row.has("ast") ? row.get("ast") : JsonNull.INSTANCE);
        return out;
    }

    /** Compares one input's observations of one ubnfc backend with the Classic one. */
    static void compare(String id, String input, JsonObject classic, Map<String, JsonObject> ubnfc, Backend backend,
            List<ParityHarness.Finding> findings) {
        for (String config : CONFIGS) {
            JsonObject u = ubnfc.get(config);
            for (String key : KEYS)
                if (!classic.get(key).equals(u.get(key))) {
                    findings.add(new ParityHarness.Finding(id, backend.kind + ":" + key, input, backend.kind + "/" + config,
                            "classic=" + classic.get(key) + " ubnfc=" + u.get(key)
                                    + (key.equals("ast") || key.equals("diag") ? "" : " classicDiag=" + classic.get("diag") + " ubnfcDiag=" + u.get("diag"))));
                    break;
                }
        }
    }

    private static String tail(String text) {
        return text.length() > 2_000 ? text.substring(text.length() - 2_000) : text;
    }
}
