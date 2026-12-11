package org.unlaxer.parser.combinator;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;
import org.unlaxer.Name;
import org.unlaxer.StringSource;
import org.unlaxer.TokenKind;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.referencer.MatchedChoiceParser;
import org.unlaxer.parser.referencer.MatchedNonOrderedParser;

/**
 * #847: {@code ChoiceCommitAction} / {@code MatchedChoiceParser} and
 * {@code NonOrdered.NonOrderedCommitAction} / {@code MatchedNonOrderedParser} against the shared
 * corpus {@code conformance/selected-choice/cases.tsv}, which Rust's {@code selected_choice.rs}
 * runs with {@code ParseContext::parse_recorded_choice} and its relatives.
 */
public class SelectedChoiceParityTest {

    private record Shape(Parser first, Parser grammar, Parser recorded) {}

    private static Shape shape(String kind, String shape) {
        Name name = Name.of(kind.equals("choice") ? "kind" : "set");
        Parser record = kind.equals("choice")
            ? new Choice(name, new WordParser("ab"), new WordParser("a"), new WordParser("😀"),
                new WordParser("\r\n"))
            : new NonOrdered(name, new WordParser("a"), new WordParser("b"), new WordParser("😀"));
        Parser matched = kind.equals("choice")
            ? new MatchedChoiceParser(parser -> parser.getName().equals(name))
            : new MatchedNonOrderedParser(parser -> parser.getName().equals(name));
        return switch (shape) {
            case "replay" -> new Shape(null, new Chain(record, matched), record);
            // The same instance twice: the later selection replaces the earlier one.
            case "twice" -> new Shape(null, new Chain(record, record, matched), record);
            case "loser" -> new Shape(null,
                new Choice(new Chain(record, new WordParser("!")), matched), record);
            case "ahead" -> new Shape(null, new Chain(new PegLookahead(record), matched), record);
            // Nothing recorded: the matched parser alone finds no selection.
            case "none" -> new Shape(null, new Chain(matched, new Chain(record)), record);
            case "retry" -> {
                Chain first = new Chain(record, new WordParser("!"));
                yield new Shape(first, new Choice(first, matched), record);
            }
            default -> throw new IllegalArgumentException(shape);
        };
    }

    @Test
    public void selectedChoiceAndOrderFollowTheSharedCorpus() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/selected-choice/cases.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            String input = column[2].replace("\\r", "\r").replace("\\n", "\n");
            for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                for (Memoization memo : Memoization.values()) {
                    for (var diagnostics : ParseOptions.Diagnostics.values()) {
                        String label = row + " " + kind + " " + memo + " " + diagnostics;
                        Shape shape = shape(column[0], column[1]);
                        var options = ParseOptions.DEFAULT.withMemoizationPolicy(memo).withDiagnostics(diagnostics);
                        try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
                            if (shape.first() != null) {
                                assertFalse(label, shape.first().parse(context, kind, false).isSucceeded());
                            }
                            boolean accepted = shape.grammar().parse(context, kind, false).isSucceeded();
                            assertEquals(label, column[3].equals("ok"), accepted);
                            int expected = Integer.parseInt(column[4]);
                            if (kind == TokenKind.matchOnly) {
                                assertEquals(label, 0, context.position());
                                assertEquals(label, expected, context.getMatchedPosition().value());
                            } else {
                                assertEquals(label, expected, context.position());
                            }
                            assertEquals(label, column[5], selection(context, column[0], shape.recorded()));
                        }
                        rows++;
                    }
                }
            }
        }
        assertEquals(30 * 2 * Memoization.values().length * ParseOptions.Diagnostics.values().length, rows);
    }

    private static String selection(ParseContext context, String kind, Parser recorded) {
        List<Parser> children = recorded.getChildren();
        if (kind.equals("choice")) {
            return context.getChosen((ChoiceInterface) recorded)
                .map(chosen -> Integer.toString(children.indexOf(chosen))).orElse("-");
        }
        Parsers ordered = context.getOrdered((NonOrdered) recorded);
        if (ordered == null || ordered.isEmpty()) return "-";
        List<String> indexes = new ArrayList<>();
        for (Parser parser : ordered) indexes.add(Integer.toString(children.indexOf(parser)));
        return String.join(",", indexes);
    }
}
