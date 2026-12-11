package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;

import com.google.gson.*;

import org.junit.Test;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.codegen.rust.RustBackend;
import org.unlaxer.dsl.impact.ApiImpact;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Independent values, CP spans and preferred candidates of nested owners that are a mapped sum (#697). */
public class NestedGroupedSumConformanceTest extends PreferredAstConformanceTest {
    private final Path repo = Path.of("..").toAbsolutePath().normalize();

    @Override
    protected JsonArray corpus() throws Exception {
        return JsonParser.parseString(
                        Files.readString(repo.resolve("spec-corpus/nested-grouped-sum/cases.json")))
                .getAsJsonArray();
    }

    @Override
    protected List<CodeGenerator> generators() {
        var all = new ArrayList<>(super.generators());
        all.add(new DAPGenerator());
        return all;
    }

    /** Public types are those of the same sum written as a plain rule body. */
    @Test
    public void publicTypesMatchThePlainSum() throws Exception {
        for (var raw : corpus()) {
            String grouped = raw.getAsJsonObject().get("grammar").getAsString();
            String plain =
                    grouped.replaceAll(
                            "@nestedCaptures (@mapping\\(\\w+\\)(?: @commonField\\([^)]*\\))? \\w+ ::=) @typeof\\(\\w+\\)"
                                    + " \\( (?:\\(\\( )?([\\w| ]+?) (?:\\)\\) )?\\) @\\w+;",
                            "$1 $2;");
            assertNotEquals(grouped, plain);
            assertFalse(plain, plain.contains("@typeof"));
            var groupedGrammar = UBNFMapper.parse(grouped).grammars().get(0);
            var plainGrammar = UBNFMapper.parse(plain).grammars().get(0);
            assertEquals(
                    new ASTGenerator().generate(plainGrammar).source(),
                    new ASTGenerator().generate(groupedGrammar).source());
            assertEquals(rustAst(plainGrammar), rustAst(groupedGrammar));
            for (String target : List.of("java", "rust")) {
                var report = ApiImpact.compare(target, plain, grouped);
                assertTrue(report.toJson(), report.ok() && report.changes().isEmpty());
            }
        }
    }

    private static String rustAst(org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl grammar) {
        return new RustBackend()
                .generate(grammar).stream()
                        .filter(file -> file.relativePath().toString().endsWith("ast.rs"))
                        .findFirst()
                        .orElseThrow()
                        .content();
    }
}
