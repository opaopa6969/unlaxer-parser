package org.unlaxer.parser;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;
import org.junit.Test;
import org.unlaxer.context.ParseFailureDiagnostics;
import org.unlaxer.Parsed;
import org.unlaxer.RangedContent;
import org.unlaxer.StringSource;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.combinator.ContainerParser;
import org.unlaxer.parser.combinator.Optional;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;

/**
 * #854: {@link ErrorMessageParser} as a failing expected hint ({@code expected}) and as a
 * succeeding empty container (the constructors), with {@link ContainerParser#getRangedContents},
 * against {@code conformance/error-container/cases.tsv}, which Rust's {@code error_container.rs}
 * checks with {@code Expr::Error} and a zero-width capture. Columns: shape, input, then for the
 * consumed and match-only kinds the outcome ({@code consumed:matched} or {@code x}) and either
 * the containers of the final tree ({@code start:end:message}) or, after a failure, the farthest
 * offset and whether the expected hint was reported there. Run with
 * {@code -DupdateErrorContainer=true} to rewrite the table from Java.
 */
public class ErrorContainerParityTest {

    static final Path TABLE = Path.of("../conformance/error-container/cases.tsv");

    static final String HINT = "digit";

    static Map<String, Supplier<Parser>> shapes() {
        Map<String, Supplier<Parser>> shapes = new LinkedHashMap<>();
        shapes.put("hint_choice", () -> new Chain(new Optional(new WordParser("a")),
            new Choice(new WordParser("b"), ErrorMessageParser.expected(HINT))));
        shapes.put("hint_only", () -> ErrorMessageParser.expected(HINT));
        shapes.put("hint_after_optional", () -> new Chain(new Optional(new WordParser("a")),
            ErrorMessageParser.expected(HINT)));
        shapes.put("container", () -> new Chain(new WordParser("a"), new ErrorMessageParser("missing b"),
            new Optional(new WordParser("b"))));
        shapes.put("container_choice", () -> new Choice(new WordParser("x"), new ErrorMessageParser("fallback")));
        shapes.put("container_rolled_back", () -> new Choice(
            new Chain(new ErrorMessageParser("first"), new WordParser("q")),
            new Chain(new WordParser("😀"), new ErrorMessageParser("second"))));
        return shapes;
    }

    static final String[] INPUTS = {"ab", "ac", "a", "", "b", "x", "y", "😀", "😀\\r\\n", "q"};

    static String containers(Parsed parsed) {
        List<String> parts = new ArrayList<>();
        for (RangedContent<String> content : ContainerParser.getRangedContents(parsed.getRootToken(),
                ErrorMessageParser.class)) {
            parts.add(content.getRange().startIndexInclusive.positionInRoot().value() + ":"
                + content.getRange().endIndexExclusive.positionInRoot().value() + ":" + content.getContent());
        }
        return parts.isEmpty() ? "-" : String.join(",", parts);
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# shape\tinput\tconsumed\tconsumedDetail\tmatchOnly\tmatchOnlyDetail");
        ParseOptions options = ParseOptions.DEFAULT.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
        for (Map.Entry<String, Supplier<Parser>> shape : shapes().entrySet()) {
            for (String input : INPUTS) {
                StringBuilder row = new StringBuilder(shape.getKey()).append('\t').append(input);
                for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                    try (ParseContext context = ParseContext.withOptions(
                            StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)), options)) {
                        Parsed parsed = shape.getValue().get().parse(context, kind, false);
                        if (parsed.isSucceeded()) {
                            row.append('\t').append(context.position()).append(':')
                                .append(context.getMatchedPosition().value());
                            row.append('\t').append(containers(parsed));
                        } else {
                            ParseFailureDiagnostics diagnostics = context.getParseFailureDiagnostics();
                            boolean hinted = diagnostics.getExpectedHintCandidates().stream()
                                .anyMatch(candidate -> HINT.equals(candidate.getDisplayHint()));
                            row.append("\tx\t").append(diagnostics.getFarthestOffset())
                                .append(hinted ? "+hint" : "");
                        }
                    }
                }
                rows.add(row.toString());
            }
        }
        return rows;
    }

    @Test
    public void javaErrorContainersMatchTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateErrorContainer")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
