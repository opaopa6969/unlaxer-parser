package org.unlaxer.dsl.codegen;

import com.google.gson.*;

import java.nio.file.Files;
import java.nio.file.Path;

/** Whitespace and comments around repeated nested values, for every way a rule reads trivia (#696). */
public class NestedTriviaConformanceTest extends PreferredAstConformanceTest {
    @Override
    protected JsonArray corpus() throws Exception {
        return JsonParser.parseString(
                        Files.readString(Path.of("..").resolve("spec-corpus/nested-trivia/cases.json")))
                .getAsJsonArray();
    }
}
