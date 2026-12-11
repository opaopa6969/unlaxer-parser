package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;

import org.junit.Test;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

/** Independent values, CP spans and preferred candidates of associative nested owners (#695). */
public class NestedAssociativeConformanceTest extends PreferredAstConformanceTest {
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    @Override
    protected JsonArray corpus() throws Exception {
        return JsonParser.parseString(
                        Files.readString(repo.resolve("spec-corpus/nested-associative/cases.json")))
                .getAsJsonArray();
    }

    @Override
    protected List<CodeGenerator> generators() {
        var all = new ArrayList<>(super.generators());
        all.add(new DAPGenerator());
        return all;
    }

    @Test
    public void javaDapWalksTheFold() throws Exception {
        for (var raw : corpus()) {
            var fixture = raw.getAsJsonObject();
            var grammar = UBNFMapper.parse(fixture.get("grammar").getAsString()).grammars().get(0);
            String adapter = grammar.name() + "DebugAdapter";
            String probe = " public static class Dap extends " + adapter + " {}";
            try (var loader = compile(grammar, fixture.get("java").getAsString() + probe)) {
                var type = loader.loadClass("preferredprobe." + adapter);
                for (var value : fixture.getAsJsonArray("cases")) {
                    var row = value.getAsJsonObject();
                    if (!row.has("dap")) continue;
                    var instance = loader.loadClass("preferredprobe.Probe$Dap").getConstructor().newInstance();
                    var content = type.getDeclaredField("sourceContent");
                    content.setAccessible(true);
                    content.set(instance, row.get("input").getAsString());
                    var collect = type.getDeclaredMethod("collectAstSteps");
                    collect.setAccessible(true);
                    collect.invoke(instance);
                    assertEquals("", read(type, instance, "astStepError"));
                    var names = (List<?>) read(type, instance, "astNodeTypes");
                    var spans = (List<?>) read(type, instance, "astNodeSpans");
                    var actual = new JsonArray();
                    for (int i = 0; i < names.size(); i++) {
                        var step = new JsonArray();
                        step.add((String) names.get(i));
                        for (int at : (int[]) spans.get(i)) step.add(at);
                        actual.add(step);
                    }
                    assertEquals(grammar.name() + " " + row.get("input"), row.get("dap"), actual);
                }
            }
        }
    }

    private static Object read(Class<?> type, Object instance, String name) throws Exception {
        var field = type.getDeclaredField(name);
        field.setAccessible(true);
        return field.get(instance);
    }

    @Test
    public void rustDapWalksTheFold() throws Exception {
        assumeTrue("enable with -DrustConformance=true", Boolean.getBoolean("rustConformance"));
        run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "-p", "unlaxer-dap", "-p", "unlaxer-runtime"), "", false, true);
        Path target = repo.resolve("rust/target/debug");
        for (var raw : corpus()) {
            var fixture = raw.getAsJsonObject();
            String source = fixture.get("grammar").getAsString();
            var grammar = UBNFMapper.parse(source).grammars().get(0);
            Path dir = temporary.newFolder().toPath(), input = dir.resolve("grammar.ubnf"),
                generated = dir.resolve("generated");
            Files.writeString(input, source);
            run(List.of(target.resolve("unlaxer").toString(), "generate", "--grammar", input.toString(),
                "--output", generated.toString(), "--dap"), "", true, true);
            for (var file : new RustBackend().generateWithDap(grammar))
                assertEquals(grammar.name() + "/" + file.relativePath(), file.content(),
                    Files.readString(generated.resolve(file.relativePath())));
            Files.writeString(dir.resolve("main.rs"), """
                #![allow(dead_code, unused_imports)]
                mod generated;
                fn main() {
                    let input = std::env::args().nth(1).unwrap();
                    let steps = generated::dap::steps(&input).unwrap();
                    println!("[{}]", steps.iter().map(|s| format!("[\\"{}\\",{},{}]", s.label, s.span.start, s.span.end)).collect::<Vec<_>>().join(","));
                }
                """);
            Path executable = dir.resolve("probe");
            run(List.of("rustc", "--edition=2021", dir.resolve("main.rs").toString(), "-L",
                "dependency=" + target.resolve("deps"), "--extern",
                "unlaxer_runtime=" + target.resolve("libunlaxer_runtime.rlib"), "--extern",
                "unlaxer_dap=" + target.resolve("libunlaxer_dap.rlib"), "-o", executable.toString()), "", false, true);
            for (var value : fixture.getAsJsonArray("cases")) {
                var row = value.getAsJsonObject();
                if (!row.has("dap")) continue;
                assertEquals(grammar.name() + " " + row.get("input"), row.get("dap"), JsonParser.parseString(
                    run(List.of(executable.toString(), row.get("input").getAsString()), "", true, true)));
            }
        }
    }

    /** The wrapped fold is visible as one outer list in both API schemas. */
    @Test
    public void schemasDescribeTheFold() throws Exception {
        assumeTrue("enable with -DrustConformance=true", Boolean.getBoolean("rustConformance"));
        String text = corpus().get(0).getAsJsonObject().get("grammar").getAsString();
        for (var want : Map.of(
                "java", List.of("java.util.Optional<java.util.List<LeftContainersAST.Leaf>>", "java.util.List<java.lang.String>",
                    "java.util.List<java.util.Optional<java.util.List<LeftContainersAST.Leaf>>>"),
                "rust", List.of("Option<Vec<Box<Ast>>>", "Vec<String>", "Vec<Option<Vec<Box<Ast>>>>")).entrySet()) {
            var fields = org.unlaxer.dsl.impact.ApiImpact.schema(want.getKey(), text).nodes().stream()
                .filter(node -> node.name().equals("Expr")).findFirst().orElseThrow().fields();
            assertEquals(List.of("left", "op", "right"), fields.stream().map(f -> f.name()).toList());
            assertEquals(List.of("optional", "many", "many"), fields.stream().map(f -> f.cardinality()).toList());
            assertEquals(want.getValue(), fields.stream().map(f -> f.type()).toList());
        }
        run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator"), "", false, true);
        Path file = temporary.newFolder().toPath().resolve("grammar.ubnf");
        Files.writeString(file, text);
        assertEquals(JsonParser.parseString(org.unlaxer.dsl.impact.ApiImpact.compare("rust", text, text).toJson()),
            JsonParser.parseString(run(List.of(repo.resolve("rust/target/debug/unlaxer").toString(), "impact", "--target",
                "rust", "--before", file.toString(), "--after", file.toString()), "", true, true)));
    }
}
