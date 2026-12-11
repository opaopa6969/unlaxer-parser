package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import com.google.gson.*;

import org.junit.Test;
import org.unlaxer.Token;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.runtime.Lexing;

import java.lang.reflect.InvocationTargetException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

/**
 * Nested captures under {@code @tokenStream} (#696). The inherited tests check the ordinary entry;
 * the tests here check values and failure positions for every lexical mode.
 */
public class NestedTokenStreamConformanceTest extends PreferredAstConformanceTest {
    private static final String[] RUST_MODES = {"Direct", "TriviaCache", "TokensLazy", "TokensEager"};
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    @Override
    protected JsonArray corpus() throws Exception {
        return JsonParser.parseString(
                        Files.readString(repo.resolve("spec-corpus/nested-token-stream/cases.json")))
                .getAsJsonArray();
    }

    /** The authored observation of one row: {@code ok VALUE} or {@code CONSUMED MATCHED FARTHEST}. */
    private static String expected(JsonObject row, int mode) {
        var lexing = row.has("lexing") ? row.getAsJsonObject("lexing") : new JsonObject();
        var own = lexing.get(mode < 2 ? "direct" : "tokens");
        if (own == null)
            return "ok " + row.getAsJsonArray("candidates").get(0).getAsJsonArray().get(4).getAsString();
        if (own.isJsonPrimitive()) return "ok " + own.getAsString();
        var failure = own.getAsJsonArray();
        return failure.get(0).getAsInt() + " " + failure.get(0).getAsInt() + " " + failure.get(1).getAsInt();
    }

    @Test
    public void corpusSeparatesDirectAndTokenBoundaries() throws Exception {
        int rows = 0, different = 0, failures = 0;
        for (var fixture : corpus())
            for (var value : fixture.getAsJsonObject().getAsJsonArray("cases")) {
                var row = value.getAsJsonObject();
                rows++;
                if (!expected(row, 0).equals(expected(row, 2))) different++;
                if (row.has("stage")) failures++;
            }
        assertTrue(rows >= 40);
        assertTrue(different >= 5);
        assertTrue(failures >= 15);
    }

    @Test
    public void javaModesKeepNestedValues() throws Exception {
        for (var raw : corpus()) {
            var fixture = raw.getAsJsonObject();
            var grammar = UBNFMapper.parse(fixture.get("grammar").getAsString()).grammars().get(0);
            GrammarValidator.validateOrThrow(grammar);
            try (var loader = compile(grammar, fixture.get("java").getAsString())) {
                String prefix = "preferredprobe." + grammar.name();
                var parse = loader.loadClass(prefix + "Parsers")
                        .getMethod("parseWithLexing", String.class, Lexing.Options.class);
                var map = loader.loadClass(prefix + "Mapper").getMethod("mapParsedTokenWithSourceMap", Token.class);
                var evaluator = loader.loadClass("preferredprobe.Probe").getConstructor().newInstance();
                var eval = evaluator.getClass().getMethod("eval", loader.loadClass(prefix + "AST"));
                for (var value : fixture.getAsJsonArray("cases")) {
                    var row = value.getAsJsonObject();
                    for (var mode : Lexing.Mode.values())
                        for (boolean keep : List.of(true, false)) {
                            var out = (Lexing.Outcome) parse.invoke(null, row.get("input").getAsString(),
                                    new Lexing.Options(mode, keep));
                            String actual = out.consumed() + " " + out.matched() + " " + out.farthest();
                            if (out.succeeded()) try {
                                var mapped = map.invoke(null, out.root());
                                actual = "ok " + eval.invoke(evaluator, mapped.getClass().getMethod("ast").invoke(mapped));
                            } catch (InvocationTargetException error) {
                                actual = "map " + error.getCause();
                            }
                            assertEquals(grammar.name() + " " + row.get("input") + " " + mode + " " + keep,
                                    expected(row, mode.ordinal()), actual);
                        }
                }
            }
        }
    }

    /** Both hosts emit these files byte for byte ({@link #bothHostsSnapshots}); this runs the native ones. */
    @Test
    public void rustModesKeepNestedValues() throws Exception {
        assumeTrue("enable with -DrustConformance=true", Boolean.getBoolean("rustConformance"));
        run(List.of("cargo", "build", "--locked", "--manifest-path", repo.resolve("rust/Cargo.toml").toString(),
            "-p", "unlaxer-generator", "-p", "unlaxer-runtime"), "", false, true);
        Path target = repo.resolve("rust/target/debug");
        for (var raw : corpus()) {
            var fixture = raw.getAsJsonObject();
            Path dir = temporary.newFolder().toPath(), input = dir.resolve("grammar.ubnf");
            Files.writeString(input, fixture.get("grammar").getAsString());
            run(List.of(target.resolve("unlaxer").toString(), "generate", "--grammar", input.toString(),
                "--output", dir.resolve("generated").toString()), "", true, true);
            Files.writeString(dir.resolve("main.rs"), """
                #![allow(dead_code, unused_imports, unused_variables)]
                mod generated;
                use generated::{ast::Ast, evaluator::{evaluate, Semantics}};
                use unlaxer_runtime::lexing::{Mode, Options};
                struct Eval;
                impl Semantics for Eval { type Output = String; METHODS }
                fn main() {
                    let source = std::env::args().nth(1).unwrap();
                    for mode in [Mode::Direct, Mode::TriviaCache, Mode::TokensLazy, Mode::TokensEager] {
                        for preserve_trivia in [true, false] {
                            let out = generated::parser::parse_with_lexing(&source, Options { mode, preserve_trivia }).unwrap();
                            if out.succeeded {
                                match generated::mapper::map(out.tree.as_ref().unwrap()) {
                                    Ok(ast) => println!("ok {}", evaluate(&ast, &mut Eval)),
                                    Err(error) => println!("map {error}"),
                                }
                            } else {
                                println!("{} {} {}", out.consumed, out.matched, out.farthest);
                            }
                        }
                    }
                }
                """.replace("METHODS", fixture.get("rust").getAsString()));
            Path executable = dir.resolve("probe");
            run(List.of("rustc", "--edition=2021", dir.resolve("main.rs").toString(), "-L",
                "dependency=" + target.resolve("deps"), "--extern",
                "unlaxer_runtime=" + target.resolve("libunlaxer_runtime.rlib"), "-o", executable.toString()), "", false, true);
            for (var value : fixture.getAsJsonArray("cases")) {
                var row = value.getAsJsonObject();
                var lines = run(List.of(executable.toString(), row.get("input").getAsString()), "", true, true).strip().split("\n");
                assertEquals(8, lines.length);
                for (int i = 0; i < lines.length; i++)
                    assertEquals(fixture.get("name").getAsString() + " " + row.get("input") + " " + RUST_MODES[i / 2],
                        expected(row, i / 2).strip(), lines[i].strip());
            }
        }
    }
}
