package org.unlaxer.parser.combinator;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.function.Supplier;
import org.junit.Test;
import org.unlaxer.Name;
import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.clang.IdentifierParser;
import org.unlaxer.parser.elementary.DoubleQuotedParser;
import org.unlaxer.parser.elementary.EmptyParser;
import org.unlaxer.parser.elementary.EndOfSourceParser;
import org.unlaxer.parser.elementary.NumberParser;
import org.unlaxer.parser.elementary.WildCardCharacterParser;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.AlphabetParser;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;
import org.unlaxer.parser.posix.DigitParser;

/**
 * #853: Java {@link Not} with arbitrary children, {@link EmptyParser} / {@link EndOfSourceParser},
 * the constructed and lazy core combinators ({@link Chain}, {@link Ordered}, {@link Choice}, {@link LongestChoice},
 * {@link UniqueLongestChoice}, {@link PredictiveChoice} with every {@link ChoicePredictor} factory,
 * {@link Zero}), {@link Flatten}, every {@link Reverse}
 * constructor and the inverted {@link ParserWrapper} against
 * {@code conformance/core-combinators/cases.tsv}, which Rust's {@code core_combinators.rs} checks
 * with {@code Expr}. Columns: shape, input, the four token kinds without and with inversion
 * ({@code consumed:matched} or {@code x}). Run with {@code -DupdateCoreCombinators=true}.
 */
public class CoreCombinatorParityTest {

    static final Path TABLE = Path.of("../conformance/core-combinators/cases.tsv");

    static final TokenKind[] KINDS = {TokenKind.consumed, TokenKind.matchOnly,
        TokenKind.virtualTokenConsumed, TokenKind.virtualTokenMatchOnly};

    static final String[] INPUTS = {"ab", "a", "b", "", "x", "12", "😀", "abc", "a\\r\\n", "\"q\"", "?", "q1"};

    static Parser word(String text) {
        return new WordParser(text);
    }

    static class AbLazyChain extends LazyChain {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(word("a"), word("b")); }
    }

    static class AbLazyChoice extends LazyChoice {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(word("ab"), word("a")); }
    }

    static class AbLazyLongest extends LazyLongestChoice {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(word("a"), word("ab")); }
    }

    static class AbLazyUnique extends LazyUniqueLongestChoice {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(word("a"), word("ab")); }
    }

    static List<ChoicePredictor> predictors() {
        return List.of(ChoicePredictor.literal("x"), ChoicePredictor.number(), ChoicePredictor.identifier(),
            ChoicePredictor.quoted('"'), ChoicePredictor.anyOf(ChoicePredictor.literal("q"), ChoicePredictor.number()),
            ChoicePredictor.any());
    }

    static Parser[] predicted() {
        return new Parser[] {word("x"), new NumberParser(), new IdentifierParser(), new DoubleQuotedParser(),
            new Chain(word("q"), new DigitParser()), word("?")};
    }

    static class LazyPredicted extends LazyPredictiveChoice {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(predicted()); }
        @Override public List<ChoicePredictor> getChoicePredictors() { return predictors(); }
    }

    static class DigitLazyZero extends LazyZero {
        private static final long serialVersionUID = 1L;
        @Override public Supplier<Parser> getLazyParser() { return DigitParser::new; }
        @Override public Optional<Parser> getLazyTerminatorParser() { return Optional.empty(); }
    }

    static Map<String, Supplier<Parser>> shapes() {
        Map<String, Supplier<Parser>> shapes = new LinkedHashMap<>();
        // legacy-not: Not runs its child match-only with the inherited inversion.
        shapes.put("not_word", () -> new Not(word("ab")));
        shapes.put("not_chain", () -> new Not(new Chain(word("a"), word("b"))));
        shapes.put("not_choice", () -> new Not(new Choice(word("a"), new DigitParser())));
        shapes.put("not_repeat", () -> new Not(new OneOrMore(DigitParser.class)));
        shapes.put("not_not", () -> new Not(new Not(word("a"))));
        shapes.put("not_then_any", () -> new Chain(new Not(word("x")), new WildCardCharacterParser()));
        shapes.put("word_then_not", () -> new Chain(word("a"), new Not(word("b"))));
        shapes.put("named_not", () -> new Not(Name.of("notA"), word("a")));
        // empty-eof
        shapes.put("empty", EmptyParser::new);
        shapes.put("eof", EndOfSourceParser::new);
        shapes.put("word_then_empty", () -> new Chain(word("a"), new EmptyParser()));
        shapes.put("word_then_eof", () -> new Chain(word("a"), new EndOfSourceParser()));
        shapes.put("match_only_then_empty", () -> new Chain(new MatchOnly(word("a")), new EmptyParser()));
        shapes.put("empty_then_word", () -> new Chain(new EmptyParser(), word("a")));
        // core-combinators, constructed and lazy
        shapes.put("chain", () -> new Chain(word("a"), word("b")));
        shapes.put("lazy_chain", AbLazyChain::new);
        shapes.put("ordered", () -> new Ordered(word("a"), word("b")));
        shapes.put("choice", () -> new Choice(word("ab"), word("a")));
        shapes.put("lazy_choice", AbLazyChoice::new);
        shapes.put("longest", () -> new LongestChoice(word("a"), word("ab")));
        shapes.put("lazy_longest", AbLazyLongest::new);
        shapes.put("unique", () -> new UniqueLongestChoice(word("a"), word("ab")));
        shapes.put("lazy_unique", AbLazyUnique::new);
        shapes.put("unique_tie", () -> new UniqueLongestChoice(word("a"), new AlphabetParser()));
        shapes.put("predictive", () -> new PredictiveChoice(predictors(), predicted()));
        shapes.put("lazy_predictive", LazyPredicted::new);
        shapes.put("zero", () -> new Zero(DigitParser.class));
        shapes.put("lazy_zero", DigitLazyZero::new);
        // graph-utilities
        shapes.put("flatten_chain", () -> new Flatten(new Chain(word("a"), word("b"))));
        shapes.put("flatten_choice", () -> new Flatten(new Choice(word("a"), word("b"))));
        shapes.put("reverse_list", () -> new Reverse(List.of(word("b"), word("a"))));
        shapes.put("reverse_named_parsers", () -> new Reverse(Name.of("r"), new Parsers(word("b"), word("a"))));
        shapes.put("reverse_varargs", () -> new Reverse(word("a"), word("b")));
        shapes.put("reverse_named_varargs", () -> new Reverse(Name.of("r"), word("a"), word("b")));
        shapes.put("wrapper_consumed_inverted", () -> new ParserWrapper(word("a"), TokenKind.consumed, true));
        shapes.put("wrapper_virtual_consumed", () -> new ParserWrapper(word("a"), TokenKind.virtualTokenConsumed, false));
        shapes.put("wrapper_virtual_match_only_inverted",
            () -> new ParserWrapper(word("a"), TokenKind.virtualTokenMatchOnly, true));
        shapes.put("chain_wrapper_match_only",
            () -> new Chain(new ParserWrapper(word("a"), TokenKind.virtualTokenMatchOnly, false), word("a")));
        return shapes;
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# shape\tinput\tconsumed\tmatchOnly\tvirtualConsumed\tvirtualMatchOnly"
            + "\t!consumed\t!matchOnly\t!virtualConsumed\t!virtualMatchOnly");
        for (Map.Entry<String, Supplier<Parser>> shape : shapes().entrySet()) {
            for (String input : INPUTS) {
                StringBuilder row = new StringBuilder(shape.getKey()).append('\t').append(input);
                for (boolean invert : new boolean[] {false, true}) {
                    for (TokenKind kind : KINDS) {
                        try (ParseContext context = new ParseContext(
                                StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)))) {
                            Parsed parsed = shape.getValue().get().parse(context, kind, invert);
                            row.append('\t').append(parsed.isSucceeded()
                                ? context.position() + ":" + context.getMatchedPosition().value() : "x");
                        }
                    }
                }
                rows.add(row.toString());
            }
        }
        return rows;
    }

    @Test
    public void javaCoreCombinatorsMatchTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateCoreCombinators")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
