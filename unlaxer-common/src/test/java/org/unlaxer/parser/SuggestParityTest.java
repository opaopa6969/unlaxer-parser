package org.unlaxer.parser;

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
import org.unlaxer.Parsed;
import org.unlaxer.RangedContent;
import org.unlaxer.StringSource;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.ascii.MinusParser;
import org.unlaxer.parser.ascii.PlusParser;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.combinator.ContainerParser;
import org.unlaxer.parser.combinator.OneOrMore;
import org.unlaxer.parser.combinator.ZeroOrMore;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;
import org.unlaxer.parser.posix.DigitParser;

/**
 * #850: {@link SuggestableParser}, {@link Suggest}, {@link Suggests} and
 * {@link SuggestsCollectorParser} against the tables in {@code conformance/suggest/}, which
 * Rust's {@code suggest.rs} checks with {@code unlaxer_runtime::suggest}. Run with
 * {@code -DupdateSuggest=true} to rewrite the tables from Java.
 */
public class SuggestParityTest {

    static final Path DIRECTORY = Path.of("../conformance/suggest");

    static final TokenKind[] KINDS = {TokenKind.consumed, TokenKind.matchOnly,
        TokenKind.virtualTokenConsumed, TokenKind.virtualTokenMatchOnly};

    static class Words extends SuggestableParser {
        private static final long serialVersionUID = 1L;
        final String id;

        Words(String id, boolean ignoreCase, String... targets) {
            super(ignoreCase, targets);
            this.id = id;
        }

        @Override
        public String getSuggestString(String matchedString) {
            return "(".concat(matchedString).concat(")");
        }
    }

    static Map<String, Supplier<Words>> suggestables() {
        Map<String, Supplier<Words>> suggestables = new LinkedHashMap<>();
        suggestables.put("sin", () -> new Words("sin", true, "sin"));
        suggestables.put("cos", () -> new Words("cos", true, "cos"));
        suggestables.put("sqrt", () -> new Words("sqrt", true, "sqrt"));
        suggestables.put("exact", () -> new Words("exact", false, "abc", "abd", "x😀", "ab"));
        suggestables.put("folded", () -> new Words("folded", true, "k", "straße", "𐐀x", "ſt"));
        return suggestables;
    }

    static final String[] RECOGNIZE_INPUTS = {"sin", "SIN", "Sin", "ſin", "si", "sinx", "cos", "sqrt(", "abc",
        "ABC", "abd", "ab", "abe", "x😀", "x😁", "K", "\\u212a", "STRASSE", "STRAẞE", "straße", "𐐨x", "st", "ST",
        "", "\\r\\n", " sin"};

    static final String[] SUGGEST_INPUTS = {"", "s", "S", "si", "sin", "sinx", "sx", "q", "c", "co", "cost", "a",
        "ab", "abx", "x", "x😀", "x😁", "xy", "k", "K", "st", "str", "ſ", "𐐀", "𐐨", "z", "1+s"};

    static String escape(String text) {
        return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n");
    }

    static String outcome(ParseContext context, Parsed parsed) {
        if (parsed.isFailed()) {
            return "x";
        }
        return parsed.status + "@" + context.position() + ":" + context.getMatchedPosition().value();
    }

    static List<String> recognize() {
        List<String> rows = new ArrayList<>();
        rows.add("# suggestable\tinput\tconsumed\tmatchOnly\tvirtualConsumed\tvirtualMatchOnly"
            + "\t!consumed\t!matchOnly\t!virtualConsumed\t!virtualMatchOnly");
        for (Map.Entry<String, Supplier<Words>> suggestable : suggestables().entrySet()) {
            for (String input : RECOGNIZE_INPUTS) {
                StringBuilder row = new StringBuilder(suggestable.getKey()).append('\t').append(input);
                for (boolean invert : new boolean[] {false, true}) {
                    for (TokenKind kind : KINDS) {
                        try (ParseContext context = new ParseContext(
                                StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)))) {
                            Parsed parsed = suggestable.getValue().get().parse(context, kind, invert);
                            row.append('\t').append(outcome(context, parsed));
                        }
                    }
                }
                rows.add(row.toString());
            }
        }
        return rows;
    }

    static String words(Optional<Suggest> suggest) {
        return suggest.map(found -> escape(String.join("|", found.getWords()))).orElse("-");
    }

    static List<String> suggests() {
        List<String> rows = new ArrayList<>();
        rows.add("# suggestable\ttest\twords (TreeSet order, - when Optional.empty)");
        for (Map.Entry<String, Supplier<Words>> suggestable : suggestables().entrySet()) {
            for (String input : SUGGEST_INPUTS) {
                Words parser = suggestable.getValue().get();
                Optional<Suggest> suggest = parser.getSuggests(CharacterRecipeParityTest.unescape(input));
                suggest.ifPresent(found -> {
                    if (found.getSuggestedBy() != parser) {
                        throw new AssertionError("suggestedBy");
                    }
                });
                rows.add(suggestable.getKey() + "\t" + input + "\t" + words(suggest));
            }
        }
        return rows;
    }

    /** One shape of a grammar that contains collectors, built fresh for every parse. */
    record Shape(String name, Supplier<Parser> parser) {}

    static Parser functions() {
        return new Choice(new Words("cos", true, "cos"), new Words("sin", true, "sin"),
            new Words("sqrt", true, "sqrt"), new SuggestsCollectorParser());
    }

    static List<Shape> shapes() {
        List<Shape> shapes = new ArrayList<>();
        shapes.add(new Shape("chain", () -> new Chain(new DigitParser(), new PlusParser(), functions())));
        shapes.add(new Shape("chain_rest", () -> new Chain(new DigitParser(), new PlusParser(), functions(),
            new MinusParser(), new DigitParser())));
        shapes.add(new Shape("choice", SuggestParityTest::functions));
        shapes.add(new Shape("one_or_more", () -> new OneOrMore(
            new Choice(new Words("sin", true, "sin"), new SuggestsCollectorParser()))));
        shapes.add(new Shape("zero_or_more", () -> new ZeroOrMore(
            new Choice(new Words("sin", true, "sin"), new SuggestsCollectorParser()))));
        shapes.add(new Shape("repeated_chain", () -> new OneOrMore(new Chain(new DigitParser(),
            new Choice(new Words("sin", true, "sin"), new SuggestsCollectorParser())))));
        shapes.add(new Shape("retry", () -> new Choice(
            new Chain(new Chain(new DigitParser(), functions()), new MinusParser()),
            new Chain(new DigitParser(), new WordParser("s")))));
        shapes.add(new Shape("mixed_siblings", () -> new Chain(new DigitParser(),
            new Choice(new WordParser("q"), new Words("sin", true, "sin"), new SuggestsCollectorParser(),
                new Words("sqrt", true, "sqrt")))));
        return shapes;
    }

    static final String[] STOP_INPUTS = {"1+sin", "1+SIN", "1+s", "1+S", "1+sq", "1+x", "1+", "1+s-5", "1+sin-5",
        "1+😀", "1+co\\r\\n", "sin", "sinsins", "s", "x", "", "1s", "1sin2s", "1sin2sin", "1q", "1sqrt"};

    static String collected(Parsed parsed) {
        List<RangedContent<Suggests>> contents = ContainerParser.getRangedContents(
            parsed.getRootToken(), SuggestsCollectorParser.class);
        if (contents.isEmpty()) {
            return "-";
        }
        List<String> parts = new ArrayList<>();
        for (RangedContent<Suggests> content : contents) {
            List<String> suggests = new ArrayList<>();
            for (Suggest suggest : content.getContent()) {
                suggests.add(((Words) suggest.getSuggestedBy()).id + "=" + String.join("|", suggest.getWords()));
            }
            parts.add(content.getRange().startIndexInclusive.positionInRoot().value() + "[" + String.join(",", suggests)
                + "]");
        }
        return escape(String.join(" ", parts));
    }

    static List<String> stops() {
        List<String> rows = new ArrayList<>();
        rows.add("# shape\tinput\tconsumed\tconsumedSuggests\tmatchOnly\tmatchOnlySuggests");
        for (Shape shape : shapes()) {
            for (String input : STOP_INPUTS) {
                StringBuilder row = new StringBuilder(shape.name()).append('\t').append(input);
                for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                    try (ParseContext context = new ParseContext(
                            StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)))) {
                        Parsed parsed = shape.parser().get().parse(context, kind, false);
                        row.append('\t').append(outcome(context, parsed));
                        row.append('\t').append(parsed.isFailed() ? "-" : collected(parsed));
                    }
                }
                rows.add(row.toString());
            }
        }
        return rows;
    }

    static void check(String file, List<String> measured) throws Exception {
        Path table = DIRECTORY.resolve(file);
        if (Boolean.getBoolean("updateSuggest")) {
            Files.createDirectories(DIRECTORY);
            Files.write(table, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(table, StandardCharsets.UTF_8)), String.join("\n", measured));
    }

    @Test
    public void recognitionMatchesTheSharedTable() throws Exception {
        check("recognize.tsv", recognize());
    }

    @Test
    public void suggestsMatchTheSharedTable() throws Exception {
        check("suggests.tsv", suggests());
    }

    @Test
    public void collectorStopsMatchTheSharedTable() throws Exception {
        check("stops.tsv", stops());
    }
}
