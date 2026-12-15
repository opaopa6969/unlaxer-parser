package org.unlaxer.dsl.lsp.ubnf;

import static org.junit.Assert.*;
import java.nio.file.*;
import java.util.concurrent.TimeUnit;
import com.google.gson.*;
import org.junit.Test;
import org.junit.Assume;

/** The reference authoring server and the native server consume the same wire fixtures. */
public class UbnfAuthoringProtocolConformanceTest {
    private static Path root() { return Path.of("../..").toAbsolutePath().normalize(); }

    @Test public void authoringDataMatchesTheJavaReference() throws Exception {
        var data = JsonParser.parseString(Files.readString(root().resolve("rust/unlaxer-ubnf-lsp/src/authoring-data.json"))).getAsJsonObject();
        var gson = new Gson();
        assertEquals("failure replay graph must follow the Java parser structure",
            new BootstrapFailureGraph().export(),
            JsonParser.parseString(Files.readString(root().resolve("rust/unlaxer-generator/src/authoring/failure/bootstrap-graph.json"))));
        assertEquals(gson.toJsonTree(UBNFLanguageServerExt.ANNOTATIONS), data.get("annotations"));
        assertEquals(gson.toJsonTree(UBNFLanguageServerExt.BLOCK_SNIPPETS), data.get("snippets"));
        assertEquals(gson.toJsonTree(UBNFLanguageServerExt.KNOWN_PARSER_CLASSES), data.get("parsers"));
    }

    @Test public void bundledParserCandidatesMatchJavaClasspath() throws Exception {
        var actual = new java.util.TreeSet<String>();
        for (var entry : parserClassFiles()) {
            if (!entry.matches("org/unlaxer/parser/(elementary|posix|clang|combinator|ascii)/[^/$]+\\.class")) continue;
            var name = entry.replace('/', '.').replace(".class", "");
            Class.forName(name, false, getClass().getClassLoader());
            actual.add(name);
        }
        var expected = new java.util.TreeSet<String>();
        JsonParser.parseString(Files.readString(root().resolve("rust/unlaxer-generator/src/validation/java-classes.json")))
            .getAsJsonArray().forEach(name -> expected.add(name.getAsString()));
        assertEquals("native suggestions must follow the bundled reference classes", actual, expected);
    }

    /** Class files under org/unlaxer/parser, in the reference runtime's jar or directory. */
    private static java.util.List<String> parserClassFiles() throws Exception {
        var classes = Path.of(org.unlaxer.parser.Parser.class.getProtectionDomain().getCodeSource().getLocation().toURI());
        var entries = new java.util.ArrayList<String>();
        if (Files.isDirectory(classes)) {
            try (var paths = Files.walk(classes.resolve("org/unlaxer/parser"))) {
                paths.filter(Files::isRegularFile).forEach(path -> entries.add(classes.relativize(path).toString().replace('\\', '/')));
            }
        } else {
            try (var jar = new java.util.jar.JarFile(classes.toFile())) {
                jar.stream().forEach(entry -> entries.add(entry.getName()));
            }
        }
        entries.removeIf(entry -> !entry.startsWith("org/unlaxer/parser/") || !entry.endsWith(".class"));
        return entries;
    }

    /** The native index of final classes (#893) holds only final reference classes, and every parser one. */
    @Test public void bundledFinalClassesMatchJavaClasspath() throws Exception {
        var listed = new java.util.TreeSet<>(Files.readAllLines(root().resolve("rust/unlaxer-generator/src/validation/java-final-classes.txt")));
        for (var name : listed) {
            var type = canonical(name);
            // A class that is gone stops nothing; the next regeneration drops it.
            if (type != null) assertTrue(name + " must be final", java.lang.reflect.Modifier.isFinal(type.getModifiers()));
        }
        var expected = new java.util.TreeSet<String>();
        for (var entry : parserClassFiles()) {
            var type = Class.forName(entry.substring(0, entry.length() - ".class".length()).replace('/', '.'), false, getClass().getClassLoader());
            if (type.getCanonicalName() != null && java.lang.reflect.Modifier.isFinal(type.getModifiers())) expected.add(type.getCanonicalName());
        }
        var base = Path.of(java.net.URI.create("jrt:/java.base"));
        try (var paths = Files.walk(base.resolve("java"))) {
            for (var path : (Iterable<Path>) paths::iterator) {
                var file = base.relativize(path).toString();
                if (!file.endsWith(".class") || file.endsWith("-info.class")) continue;
                var type = Class.forName(file.substring(0, file.length() - ".class".length()).replace('/', '.'), false, null);
                if (type.getCanonicalName() != null && java.lang.reflect.Modifier.isFinal(type.getModifiers()) && isPublic(type)) expected.add(type.getCanonicalName());
            }
        }
        // The index describes the reference JDK 21; another JDK has its own java.base.
        if (Runtime.version().feature() != 21) expected.removeIf(name -> name.startsWith("java."));
        expected.removeAll(listed);
        assertEquals("missing from java-final-classes.txt", java.util.Set.of(), expected);
    }

    private static boolean isPublic(Class<?> type) {
        for (Class<?> owner = type; owner != null; owner = owner.getEnclosingClass())
            if (!java.lang.reflect.Modifier.isPublic(owner.getModifiers())) return false;
        return true;
    }

    private static Class<?> canonical(String name) {
        for (String binary = name; ; ) {
            try { return Class.forName(binary, false, UbnfAuthoringProtocolConformanceTest.class.getClassLoader()); }
            catch (ClassNotFoundException next) { /* A member class of the preceding name. */ }
            int dot = binary.lastIndexOf('.');
            if (dot < 0) return null;
            binary = binary.substring(0, dot) + "$" + binary.substring(dot + 1);
        }
    }

    @Test(timeout=240000) public void nativeAndJavaServersShareAuthoringFixtures() throws Exception {
        runProtocol("baseline", 175);
    }

    @Test(timeout=240000) public void nativeAndJavaServersShareNavigationFixtures() throws Exception {
        runProtocol("navigation", 41);
    }

    @Test(timeout=240000) public void nativeAndJavaServersShareEditingFixtures() throws Exception {
        runProtocol("editing", 10);
    }

    @Test(timeout=1080000) public void localImportsRejectUnsafeFilesWithoutBlockingServersOrClis() throws Exception {
        runProtocol("local-imports", 17);
    }

    @Test(timeout=300000) public void packageDocumentsRejectUnsafeFilesWithoutBlockingServersOrClis() throws Exception {
        runProtocol("package-documents", 27);
    }

    @Test(timeout=720000) public void packageArtifactsRejectUnsafeFilesWithoutBlockingServersOrClis() throws Exception {
        runProtocol("package-artifacts", 39);
    }

    @Test(timeout=300000) public void packageArtifactUtf8DiagnosticsAndHashOrderMatchAcrossHosts() throws Exception {
        runProtocol("package-artifact-utf8", 29);
    }

    @Test(timeout=300000) public void packageGrammarBasesMatchAcrossServers() throws Exception {
        runProtocol("package-grammar-paths", 14);
    }

    @Test(timeout=900000) public void packageJsonAcceptanceMatchesAcrossServers() throws Exception {
        runProtocol("package-json", 481);
    }

    @Test(timeout=240000) public void nativeAndJavaServersShareConfigurationFixtures() throws Exception {
        runProtocol("configuration", 62);
    }

    @Test(timeout=300000) public void nativeAndJavaServersShareJsonRpcFixtures() throws Exception {
        runProtocol("jsonrpc", 4231);
    }

    @Test(timeout=120000) public void nativeAndJavaServersShareSyntaxStatusAndModuleFixtures() throws Exception {
        runProtocol("syntax-status", 205);
    }

    @Test(timeout=240000) public void nativeAndJavaServersShareValidatorFixtures() throws Exception {
        runProtocol("validator", 139);
    }

    @Test(timeout=420000) public void nativeAndJavaServersShareInputBoundaries() throws Exception {
        runProtocol("input-boundaries", 174);
    }

    /** The native server has no JDK to ask, so its character categories are pinned here (#902). */
    @Test public void nativeCharacterCategoriesMatchReferenceJdk() throws Exception {
        String expected = "letter-or-digit " + ranges(0xFFFF, c -> Character.isLetterOrDigit((char) c))
            + "\nnonspacing-mark " + ranges(0x10FFFF, c -> Character.getType(c) == Character.NON_SPACING_MARK) + "\n";
        assertEquals(expected, Files.readString(root().resolve("rust/unlaxer-generator/src/authoring/java-unicode.txt")));
    }

    private static String ranges(int last, java.util.function.IntPredicate category) {
        var result = new java.util.ArrayList<String>();
        for (int c = 0; c <= last; c++) {
            int first = c;
            while (c <= last && category.test(c)) c++;
            if (c > first) result.add(Integer.toHexString(first) + (c - 1 > first ? "-" + Integer.toHexString(c - 1) : ""));
        }
        return String.join(" ", result);
    }

    private void runProtocol(String suite, int count) throws Exception {
        if (!Boolean.getBoolean("rustConformance")) System.out.println("[assumption] rustConformance=true is required for native authoring stdio");
        Assume.assumeTrue(Boolean.getBoolean("rustConformance"));
        var build = org.unlaxer.dsl.TestProcesses.builder("cargo", "build", "--locked", "-p", "unlaxer-ubnf-lsp", "-p", "unlaxer-generator").directory(root().resolve("rust").toFile()).redirectErrorStream(true).redirectOutput(Path.of("target/ubnf-authoring-build.log").toFile()).start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(build, 120, TimeUnit.SECONDS, "cargo build timeout"); assertEquals(0, build.exitValue()); }
        finally { build.descendants().forEach(child -> child.destroyForcibly()); build.destroyForcibly(); System.out.print(Files.readString(Path.of("target/ubnf-authoring-build.log"))); }
        var output = Path.of("target/ubnf-authoring-" + suite + "-protocol.json").toAbsolutePath();
        var process = org.unlaxer.dsl.TestProcesses.builder("python3", root().resolve("scripts/check-ubnf-authoring-lsp.py").toString(),
            "--java", org.unlaxer.dsl.TestProcesses.javaLauncher(root()),
            "--classpath", System.getProperty("java.class.path"),
            "--rust", root().resolve("rust/target/debug/ubnf-language-server").toString(), "--suite", suite, "--output", output.toString()).redirectErrorStream(true).redirectOutput(Path.of("target/ubnf-authoring-" + suite + "-wire.log").toFile()).start();
        try { org.unlaxer.dsl.TestProcesses.awaitExit(process, suite.equals("local-imports") ? 900 : suite.equals("input-boundaries") ? 280 : suite.equals("package-json") ? 800 : suite.equals("package-artifacts") ? 600 : (suite.equals("package-documents") || suite.equals("package-artifact-utf8") || suite.equals("jsonrpc")) ? 240 : 100, TimeUnit.SECONDS, "protocol timeout"); assertEquals(0, process.exitValue()); }
        finally { process.descendants().forEach(child -> child.destroyForcibly()); process.destroyForcibly(); System.out.print(Files.readString(Path.of("target/ubnf-authoring-" + suite + "-wire.log"))); }
        assertEquals("all authored cases and import/package scenarios executed", count, JsonParser.parseString(Files.readString(output)).getAsJsonArray().size());
    }
}
