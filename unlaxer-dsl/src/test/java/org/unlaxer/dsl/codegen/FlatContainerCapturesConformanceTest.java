package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.codegen.propertybased.GrammarGenerator;
import org.unlaxer.dsl.codegen.rust.RustBackend;

/**
 * Flat captures of nested containers are rejected by every generator (#1155).
 *
 * <p>{@code spec-corpus/flat-container-captures/cases.json} is shared with the native test
 * {@code rust/unlaxer-generator/tests/flat_container_captures.rs}: the validator reports the same
 * message on both hosts, and both Rust lowerings, the AST and the mapper generator reject the same
 * capture. Generated grammars compare the source-tree check with the Java-host Rust lowering.
 */
public class FlatContainerCapturesConformanceTest {
    private static final Path CASES = Path.of("../spec-corpus/flat-container-captures/cases.json");

    static String grammar(String template, String shape, boolean nested) {
        String text = template.replace("PARAMS", shape.contains("@g") ? "f, g" : "f").replace("SHAPE", shape);
        return nested ? text.replace("@root ", "@root @nestedCaptures ") : text;
    }

    private static GrammarDecl parse(String text) {
        return UBNFMapper.parse(text).grammars().get(0);
    }

    private static List<GrammarValidator.ValidationIssue> errors(GrammarDecl grammar) {
        return GrammarValidator.validateWithoutClassLoading(grammar).stream()
            .filter(issue -> "ERROR".equals(issue.severity())).toList();
    }

    private static String rustRejection(GrammarDecl grammar) {
        try {
            new RustBackend().generate(grammar);
            return null;
        } catch (IllegalArgumentException error) {
            return error.getMessage();
        }
    }

    @Test public void corpusShapesAreRejectedAlikeByValidatorAndGenerators() throws Exception {
        JsonObject corpus = JsonParser.parseString(Files.readString(CASES)).getAsJsonObject();
        String template = corpus.get("template").getAsString();
        int rejected = 0, accepted = 0;
        for (var element : corpus.getAsJsonArray("cases")) {
            JsonObject row = element.getAsJsonObject();
            String shape = row.get("shape").getAsString();
            String name = row.get("rejected").isJsonNull() ? null : row.get("rejected").getAsString();
            GrammarDecl grammar = parse(grammar(template, shape, false));
            var issues = errors(grammar);
            String rust = rustRejection(grammar);
            if (name == null) {
                accepted++;
                assertEquals(shape, List.of(), issues);
                assertNull(shape, rust);
                new ASTGenerator().generate(grammar);
                new MapperGenerator().generate(grammar);
            } else {
                rejected++;
                assertEquals(shape, 1, issues.size());
                assertEquals(shape, FlatContainerCaptures.CODE, issues.get(0).code());
                assertEquals(shape, FlatContainerCaptures.CODE + ": R0: nested container capture @" + name
                    + "; name the inner element or a mapped wrapper rule", issues.get(0).message());
                assertEquals(shape, "R0", issues.get(0).rule());
                assertEquals(shape, FlatContainerCaptures.message(name), rust);
                for (CodeGenerator generator : List.of(new ASTGenerator(), new MapperGenerator())) {
                    var error = assertThrows(shape, IllegalArgumentException.class, () -> generator.generate(grammar));
                    assertEquals(shape, issues.get(0).message(), error.getMessage());
                }
            }
            // @nestedCaptures keeps the structure instead; its own shape rules decide the rest.
            assertTrue(shape, errors(parse(grammar(template, shape, true))).stream()
                .noneMatch(issue -> issue.code().equals(FlatContainerCaptures.CODE)));
        }
        assertTrue("rejected=" + rejected, rejected >= 900);
        assertTrue("accepted=" + accepted, accepted >= 200);
    }

    /** The source-tree check and the lowering agree on property-based grammars (seeds 1..1500). */
    @Test public void generatedGrammarsAgreeWithTheJavaHostRustLowering() {
        int compared = 0, rejected = 0;
        var mismatches = new ArrayList<String>();
        for (long seed = 1; seed <= 1500; seed++) {
            String text = new GrammarGenerator(seed, GrammarGenerator.Limits.CI).grammar().render("Pbt", "pbt.generated");
            GrammarDecl grammar;
            try { grammar = parse(text); } catch (RuntimeException error) { continue; }
            var issues = errors(grammar);
            boolean java = issues.stream().anyMatch(issue -> issue.code().equals(FlatContainerCaptures.CODE));
            if (issues.stream().anyMatch(issue -> !issue.code().equals(FlatContainerCaptures.CODE))) continue;
            String rust = rustRejection(grammar);
            // Another lowering limit may stop first; only grammars the lowering decides are compared.
            if (rust != null && !rust.startsWith(FlatContainerCaptures.CODE)) continue;
            compared++;
            if (rust != null) rejected++;
            if (java != (rust != null)) mismatches.add(seed + ": java=" + java + " rust=" + rust + "\n" + text);
        }
        assertEquals(String.join("\n\n", mismatches), List.of(), mismatches);
        assertTrue("compared=" + compared, compared >= 1000);
        assertTrue("rejected=" + rejected, rejected >= 1);
    }
}
