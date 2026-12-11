package org.unlaxer.dsl.bootstrap;

import static org.junit.Assert.*;

import com.google.gson.*;
import java.nio.file.*;
import java.util.Optional;
import org.junit.Test;

/** Explicit recovery (#1069), from the fixture that the native frontend shares. */
public class UBNFRecoveryTest {
    @Test public void recoveryKeepsWholeDeclarationsAtTheirPositions() throws Exception {
        var cases = JsonParser.parseString(Files.readString(Path.of("../spec-corpus/ubnf-recovery/cases.json"))).getAsJsonArray();
        assertEquals(12, cases.size());
        for (var entry : cases) {
            var fixture = entry.getAsJsonObject();
            String name = fixture.get("name").getAsString(), source = fixture.get("source").getAsString();
            var recovered = UBNFRecovery.parse(source);
            var snapshot = recovered.snapshot();
            var grammars = new JsonArray();
            for (var grammar : snapshot.ast().grammars()) {
                var row = new JsonObject();
                row.addProperty("name", grammar.name());
                row.add("span", pair(snapshot.spanOf(grammar).orElseThrow()));
                var declarations = new JsonArray();
                grammar.imports().forEach(node -> declarations.add(declaration(snapshot, "import", node.alias(), node)));
                grammar.settings().forEach(node -> declarations.add(declaration(snapshot, "setting", node.key(), node)));
                grammar.tokens().forEach(node -> declarations.add(declaration(snapshot, "token", node.name(), node)));
                grammar.rules().forEach(node -> declarations.add(declaration(snapshot, "rule", node.name(), node)));
                row.add("declarations", declarations);
                grammars.add(row);
            }
            assertEquals(name, fixture.get("grammars"), grammars);
            var problems = new JsonArray();
            for (var problem : recovered.problems()) problems.add(
                declaration(problem.construct().toString(), problem.name(), problem.span()));
            assertEquals(name, fixture.get("problems"), problems);
            assertEquals(name, source, snapshot.source());
            boolean strict;
            try {
                assertEquals(name, UBNFMapper.parse(source), snapshot.ast());
                strict = true;
            } catch (IllegalArgumentException failure) {
                strict = false;
            }
            assertEquals(name, strict, recovered.problems().isEmpty());
        }
    }

    private static JsonObject declaration(UBNFSourceSnapshot snapshot, String construct, String name, Object node) {
        return declaration(construct, Optional.of(name), snapshot.spanOf(node).orElseThrow());
    }
    private static JsonObject declaration(String construct, Optional<String> name, UBNFSourceSnapshot.Span span) {
        var row = new JsonObject();
        row.addProperty("construct", construct);
        row.addProperty("name", name.orElse(null));
        row.add("span", pair(span));
        return row;
    }
    private static JsonArray pair(UBNFSourceSnapshot.Span span) {
        var result = new JsonArray();
        result.add(span.start()); result.add(span.end());
        return result;
    }
}
