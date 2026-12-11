package org.unlaxer.parser.referencer;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Predicate;
import org.junit.Test;
import org.unlaxer.CodePointIndex;
import org.unlaxer.Parsed;
import org.unlaxer.Source;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.Token.ChildrenKind;
import org.unlaxer.Token.ScanDirection;
import org.unlaxer.TokenKind;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.combinator.MatchOnly;
import org.unlaxer.parser.combinator.NotPropagatableSource;
import org.unlaxer.parser.combinator.Optional;
import org.unlaxer.parser.combinator.PegLookahead;
import org.unlaxer.parser.combinator.ZeroOrMore;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.util.SimpleBuilder;
import org.unlaxer.util.Slicer;

/**
 * #852: {@code MatchedTokenParser} and the word transforms against the shared corpora
 * {@code conformance/matched-token}, which Rust's {@code matched_tokens.rs} runs with
 * {@code ParseContext::parse_matched_token} and {@code Slicer}.
 */
public class MatchedTokenCorpusTest {

    private record Shape(Parser first, Parser grammar) {}

    private static Parser letters() {
        Parser[] words = java.util.stream.Stream.of("a", "b", "c", "A", "B", "C", "😀", "\r\n", "\n")
            .map(WordParser::new).toArray(Parser[]::new);
        return new ZeroOrMore(new Choice(words));
    }

    private static WordParser word(String word) {
        return new WordParser(word);
    }

    private static MatchedTokenParser matched(String transform, MatchedTokenParser matched) {
        return switch (transform) {
            case "id" -> matched;
            case "half" -> matched.slice(slicer -> slicer.end(new CodePointIndex(slicer.length() / 2)));
            case "half-reversed" -> matched.slice(
                slicer -> slicer.end(new CodePointIndex(slicer.length() / 2)).step(-1));
            case "reversed" -> matched.effect(word -> new SimpleBuilder(word).reverse().toSource());
            case "upper" -> matched.effect(Source::toUpperCaseAsStringInterface);
            case "empty" -> matched.slice(Slicer::invalidate);
            default -> matched.slice((Slicer slicer) -> slicer.pythonian(transform));
        };
    }

    private static Shape shape(String shape, String transform) {
        Parser recorded = letters();
        Predicate<Token> predicate = token -> token.parser == recorded;
        Parser matched = matched(transform, new MatchedTokenParser(predicate));
        Parser failing = new Chain(recorded, word("-"), word("!"));
        Parser unrecorded = new Chain(letters(), word("-"), matched);
        return switch (shape) {
            case "replay" -> new Shape(null, new Chain(recorded, word("-"), matched));
            case "reused" -> new Shape(null, new Chain(recorded, word("-"), matched, word("-"), matched));
            case "twice" -> new Shape(null, new Chain(recorded, word("-"), recorded, word("-"), matched));
            case "nested" -> new Shape(null,
                new Chain(recorded, word("-"), new Chain(recorded, word("-"), matched)));
            case "joined" -> new Shape(null,
                new Chain(new Chain(recorded, word("-")), recorded, word("-"), matched));
            case "loser" -> new Shape(null, new Choice(failing, unrecorded));
            case "ahead" -> new Shape(null, new Chain(new PegLookahead(recorded), unrecorded));
            case "match-only" -> new Shape(null, new Chain(new Chain(new MatchOnly(recorded)), unrecorded));
            case "none" -> new Shape(null, unrecorded);
            case "retry" -> new Shape(failing, unrecorded);
            case "inverted" -> new Shape(null,
                new Chain(recorded, word("-"), new NotPropagatableSource(matched)));
            case "optional" -> new Shape(null,
                new Chain(recorded, word("-"), new Optional(matched), word("!")));
            default -> throw new IllegalArgumentException(shape);
        };
    }

    private static String unescape(String text) {
        return text.replace("\\r", "\r").replace("\\n", "\n");
    }

    /** {@code ok consumed/matched leaves} or {@code fail consumed/matched @failure}. */
    private static String observe(ParseContext context, Shape shape, TokenKind kind, String label) {
        if (shape.first() != null) {
            assertFalse(label, shape.first().parse(context, kind, false).isSucceeded());
        }
        Parsed parsed = shape.grammar().parse(context, kind, false);
        String cursors = context.position() + "/" + context.getMatchedPosition().value();
        if (false == parsed.isSucceeded()) {
            return "fail " + cursors + " @" + context.getParseFailureDiagnostics().getFarthestOffset();
        }
        List<String> leaves = new ArrayList<>();
        for (Token token : parsed.getRootToken().flatten(ScanDirection.Depth, ChildrenKind.original)) {
            if (token.parser instanceof WordParser) {
                int start = token.source.offsetFromRoot().value();
                leaves.add(start + "-" + (start + token.source.codePointLength().value()));
            }
        }
        return "ok " + cursors + " " + String.join(",", leaves);
    }

    @Test
    public void matchedTokensFollowTheSharedCorpus() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/matched-token/cases.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            String input = unescape(column[2]);
            for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                for (Memoization memo : Memoization.values()) {
                    for (var diagnostics : ParseOptions.Diagnostics.values()) {
                        String label = row + " " + kind + " " + memo + " " + diagnostics;
                        var options = ParseOptions.DEFAULT.withMemoizationPolicy(memo).withDiagnostics(diagnostics);
                        try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
                            String actual = observe(context, shape(column[0], column[1]), kind, label);
                            if (System.getProperty("matchedTokenDump") != null) {
                                System.out.println("DUMP\t" + label + "\t" + actual);
                            } else {
                                String expected = column[kind == TokenKind.consumed ? 3 : 4];
                                // The first pass of DETAILED_ON_FAILURE records no position.
                                if (diagnostics == ParseOptions.Diagnostics.DETAILED_ON_FAILURE) {
                                    expected = expected.replaceFirst(" @.*", "");
                                    actual = actual.replaceFirst(" @.*", "");
                                }
                                assertEquals(label, expected, actual);
                            }
                        }
                    }
                }
            }
            rows++;
        }
        assertTrue("rows " + rows, rows >= 60);
    }

    private static boolean accepts(Parser parser, String input) {
        try (var context = new ParseContext(StringSource.createRootSource(input))) {
            return parser.parse(context).isSucceeded();
        }
    }

    private static String slice(String word, String spec, boolean reverse) {
        try {
            // The word of a derived parser is the slice; Slicer.reverse(boolean) is the factory's argument.
            WordParser derived = new WordParser(word).slice((Slicer slicer) -> slicer.pythonian(spec));
            String sliced = derived.word.sourceAsString();
            assertEquals(sliced, new Slicer(StringSource.createRootSource(word)).pythonian(spec).get().sourceAsString());
            boolean empty = sliced.isEmpty();
            String upper = sliced.toUpperCase(java.util.Locale.ROOT);
            assertEquals(false == empty, accepts(derived, sliced));
            assertEquals(false == empty && upper.equals(sliced), accepts(derived, upper));
            WordParser ignoring = new WordParser(word, true).slice((Slicer slicer) -> slicer.pythonian(spec));
            assertEquals(false == empty, accepts(ignoring, upper));
            return reverse
                ? new Slicer(StringSource.createRootSource(word)).pythonian(spec).reverse().sourceAsString() : sliced;
        } catch (IllegalArgumentException | IndexOutOfBoundsException error) {
            return error instanceof NumberFormatException ? "!number" : "!range";
        }
    }

    @Test
    public void slicesFollowTheSharedCorpus() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/matched-token/slices.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            for (int i = 0; i < 2; i++) {
                String actual = slice(unescape(column[0]), column[1], i == 1).replace("\r", "\\r").replace("\n", "\\n");
                if (System.getProperty("matchedTokenDump") != null) {
                    System.out.println("SLICE\t" + column[0] + "\t" + column[1] + "\t" + i + "\t" + actual);
                } else {
                    assertEquals(row, column[2 + i], actual);
                }
            }
            rows++;
        }
        assertTrue("rows " + rows, rows >= 60);
    }

    /** A token of a rolled-back alternative is gone when the same parser is used again. */
    @Test
    public void oldMatchedTokenParserReadsTheCurrentTokens() {
        Parser recorded = letters();
        Parser matched = new OldMatchedTokenParser(recorded);
        Parser grammar = new Choice(
            new Chain(recorded, word("-"), matched, word("!")),
            new Chain(letters(), word("-"), matched));
        try (var context = new ParseContext(StringSource.createRootSource("ab-ab"))) {
            assertFalse(grammar.parse(context).isSucceeded());
        }
        try (var context = new ParseContext(StringSource.createRootSource("ab-ab!"))) {
            assertTrue(grammar.parse(context).isSucceeded());
        }
    }
}
