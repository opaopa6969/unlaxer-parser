package org.unlaxer.dsl;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.unlaxer.dsl.CodegenTestHelper.runCodegen;

import java.io.StringWriter;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.junit.runner.JUnitCore;
import org.junit.runner.Result;

/** #1196: the code in the guides, taken from the documents as it is, generates, compiles and runs. */
public class GettingStartedGuideTest {
    private static final Path ROOT = Path.of("..");
    private static final String PACKAGE = "com/example/tinycalc/";

    @Rule public TemporaryFolder folder = new TemporaryFolder();

    @Test public void englishGuide() throws Exception { guide("docs/getting-started.md", "## Step "); }

    @Test public void japaneseGuide() throws Exception { guide("docs/getting-started-ja.md", "## ステップ"); }

    @Test public void englishReadme() throws Exception { readme("README.md"); }

    @Test public void japaneseReadme() throws Exception { readme("README-ja.md"); }

    private void guide(String file, String step) throws Exception {
        String document = Files.readString(ROOT.resolve(file), StandardCharsets.UTF_8);
        String test = block(document, step + "8:", "java");
        try (var first = project(block(document, step + "4:", "ubnf"), block(document, step + "7:", "java"), test)) {
            assertTests(file, first);
            assertEquals(9.0, evaluate(first, "(1.5 + 1.5) * 3"), 0.0);
        }
        try (var second = project(block(document, step + "9:", "ubnf"), block(document, step + "9:", "java"), test)) {
            assertTests(file, second);
            assertEquals(6.0, evaluate(second, "var x = 1 + 2; x * 2"), 0.0);
        }
    }

    private void readme(String file) throws Exception {
        String document = Files.readString(ROOT.resolve(file), StandardCharsets.UTF_8);
        try (var project = project(block(document, "### 2. ", "ubnf"), block(document, "### 5. ", "java"), null)) {
            assertEquals(7.0, evaluate(project, "1 + 2 * 3"), 0.0);
            assertEquals(5.0, evaluate(project, "10 - 3 - 2"), 0.0);
        }
    }

    private static void assertTests(String file, ClassLoader project) throws Exception {
        Result result = JUnitCore.runClasses(project.loadClass("com.example.tinycalc.CalcTest"));
        assertEquals(file + ": " + result.getFailures(), 0, result.getFailureCount());
        assertEquals(file, 4, result.getRunCount());
    }

    private static double evaluate(ClassLoader project, String source) throws Exception {
        Object ast = project.loadClass("com.example.tinycalc.TinyCalcMapper").getMethod("parse", String.class).invoke(null, source);
        Object evaluator = project.loadClass("com.example.tinycalc.CalcEvaluator").getConstructor().newInstance();
        return (Double) evaluator.getClass().getMethod("eval", project.loadClass("com.example.tinycalc.TinyCalcAST")).invoke(evaluator, ast);
    }

    private URLClassLoader project(String grammar, String evaluator, String test) throws Exception {
        var compiler = Java21TestSupport.compiler();
        Path directory = folder.newFolder().toPath();
        Path grammarFile = directory.resolve("tinycalc.ubnf");
        Files.writeString(grammarFile, grammar, StandardCharsets.UTF_8);
        Path sources = directory.resolve("java");
        var java = runCodegen("--grammar", grammarFile.toString(), "--output", sources.toString(),
            "--generators", "AST,Parser,Mapper,Evaluator");
        assertEquals(java.err(), CodegenMain.EXIT_OK, java.exitCode());
        // The same grammar is accepted for the Rust target.
        var rust = runCodegen("generate", "--target", "rust", "--grammar", grammarFile.toString(),
            "--output", directory.resolve("rust").toString());
        assertEquals(rust.err(), CodegenMain.EXIT_OK, rust.exitCode());

        Files.writeString(sources.resolve(PACKAGE + "CalcEvaluator.java"), evaluator, StandardCharsets.UTF_8);
        if (test != null) Files.writeString(sources.resolve(PACKAGE + "CalcTest.java"), test, StandardCharsets.UTF_8);
        List<String> files = new ArrayList<>();
        try (var found = Files.walk(sources)) {
            found.filter(path -> path.toString().endsWith(".java")).forEach(path -> files.add(path.toString()));
        }
        Path classes = Files.createDirectory(directory.resolve("classes"));
        var messages = new StringWriter();
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            boolean compiled = compiler.getTask(messages, manager, null,
                List.of("-encoding", "UTF-8", "-cp", System.getProperty("java.class.path"), "-d", classes.toString()),
                null, manager.getJavaFileObjectsFromStrings(files)).call();
            assertTrue(messages.toString(), compiled);
        }
        return new URLClassLoader(new URL[] {classes.toUri().toURL()}, getClass().getClassLoader());
    }

    /** The first fenced block of {@code language} in the section that starts with {@code heading}. */
    private static String block(String document, String heading, String language) {
        int start = document.indexOf("\n" + heading);
        assertTrue("no section: " + heading, start >= 0);
        int end = document.indexOf("\n" + heading.substring(0, heading.indexOf(' ') + 1), start + 1);
        Matcher matcher = Pattern.compile("```" + language + "\\R(.*?\\R)```", Pattern.DOTALL)
            .matcher(document.substring(start, end < 0 ? document.length() : end));
        assertTrue("no " + language + " block in " + heading, matcher.find());
        return matcher.group(1);
    }
}
