package org.unlaxer.parser.posix;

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
import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.ascii.BackSlashParser;
import org.unlaxer.parser.ascii.DivisionParser;
import org.unlaxer.parser.ascii.DoubleQuoteParser;
import org.unlaxer.parser.ascii.EqualParser;
import org.unlaxer.parser.ascii.GreaterThanParser;
import org.unlaxer.parser.ascii.LeftParenthesisParser;
import org.unlaxer.parser.ascii.LessThanParser;
import org.unlaxer.parser.ascii.MinusParser;
import org.unlaxer.parser.ascii.PlusParser;
import org.unlaxer.parser.ascii.PointParser;
import org.unlaxer.parser.ascii.RightParenthesisParser;
import org.unlaxer.parser.ascii.SlashParser;
import org.unlaxer.parser.elementary.EParser;
import org.unlaxer.parser.elementary.MappedSingleCharacterParser;
import org.unlaxer.parser.elementary.MultipleParser;
import org.unlaxer.parser.elementary.SignParser;
import org.unlaxer.parser.elementary.SingleQuoteParser;
import org.unlaxer.parser.elementary.WildCardCharacterParser;
import org.unlaxer.parser.elementary.WildCardStringParser;

/**
 * #849: Java's single-character public parsers against {@code conformance/character-recipes/cases.tsv},
 * which Rust's {@code character_recipes.rs} checks with {@code unlaxer_runtime::recipes}. Each row is
 * one recipe and input; the eight result columns are the four token kinds without and with
 * inversion, each {@code consumed:matched} after success or {@code x} after failure. Run with
 * {@code -DupdateCharacterRecipes=true} to rewrite the table from Java.
 */
public class CharacterRecipeParityTest {

    static final Path TABLE = Path.of("../conformance/character-recipes/cases.tsv");

    static final TokenKind[] KINDS = {TokenKind.consumed, TokenKind.matchOnly,
        TokenKind.virtualTokenConsumed, TokenKind.virtualTokenMatchOnly};

    static final String[] INPUTS = {"a", "Z", "e", "E", "f", "G", "0", "9", "_", " ", "\\t", "\\n", "\\u000b",
        "\\r\\n", "!", "\\\\", "\"", "'", "-", "+", "*", "/", "=", ">", "<", "(", ")", ".", ",", ":", ";", "#", "~",
        "\\u007f", "\\u0000", "é", "😀", "😀a", "ab", ""};

    static Map<String, Supplier<Parser>> recipes() {
        Map<String, Supplier<Parser>> recipes = new LinkedHashMap<>();
        recipes.put("posix.alphabet", AlphabetParser::new);
        recipes.put("posix.alphabet_numeric", AlphabetNumericParser::new);
        recipes.put("posix.alphabet_numeric_underscore", AlphabetNumericUnderScoreParser::new);
        recipes.put("posix.alphabet_underscore", AlphabetUnderScoreParser::new);
        recipes.put("posix.ascii", AsciiParser::new);
        recipes.put("posix.blank", BlankParser::new);
        recipes.put("posix.colon", ColonParser::new);
        recipes.put("posix.comma", CommaParser::new);
        recipes.put("posix.control", ControlParser::new);
        recipes.put("posix.digit", DigitParser::new);
        recipes.put("posix.dot", DotParser::new);
        recipes.put("posix.graph", GraphParser::new);
        recipes.put("posix.hash", HashParser::new);
        recipes.put("posix.lower", LowerParser::new);
        recipes.put("posix.print", PrintParser::new);
        recipes.put("posix.punctuation", PunctuationParser::new);
        recipes.put("posix.semicolon", SemiColonParser::new);
        recipes.put("posix.space", SpaceParser::new);
        recipes.put("posix.upper", UpperParser::new);
        recipes.put("posix.word", WordParser::new);
        recipes.put("posix.xdigit", XDigitParser::new);
        recipes.put("ascii.backslash", BackSlashParser::new);
        recipes.put("ascii.division", DivisionParser::new);
        recipes.put("ascii.double_quote", DoubleQuoteParser::new);
        recipes.put("ascii.equal", EqualParser::new);
        recipes.put("ascii.greater_than", GreaterThanParser::new);
        recipes.put("ascii.left_parenthesis", LeftParenthesisParser::new);
        recipes.put("ascii.less_than", LessThanParser::new);
        recipes.put("ascii.minus", MinusParser::new);
        recipes.put("ascii.plus", PlusParser::new);
        recipes.put("ascii.point", PointParser::new);
        recipes.put("ascii.right_parenthesis", RightParenthesisParser::new);
        recipes.put("ascii.slash", SlashParser::new);
        recipes.put("elementary.e", EParser::new);
        recipes.put("elementary.multiple", MultipleParser::new);
        recipes.put("elementary.sign", SignParser::new);
        recipes.put("elementary.single_quote", SingleQuoteParser::new);
        recipes.put("elementary.wild_card_character", WildCardCharacterParser::new);
        recipes.put("elementary.wild_card_string", WildCardStringParser::new);
        // A MappedSingleCharacterParser set, its doInvert form and a newWithout derivation.
        recipes.put("mapped.xy", () -> new MappedSingleCharacterParser("xy_"));
        recipes.put("mapped.not_xy", () -> new MappedSingleCharacterParser(true, "xy_"));
        recipes.put("mapped.punctuation_without_parentheses", () -> new PunctuationParser().newWithout("()"));
        return recipes;
    }

    public static String unescape(String text) {
        StringBuilder builder = new StringBuilder();
        for (int index = 0; index < text.length(); index++) {
            char current = text.charAt(index);
            if (current != '\\') {
                builder.append(current);
                continue;
            }
            char next = text.charAt(++index);
            switch (next) {
                case 't' -> builder.append('\t');
                case 'n' -> builder.append('\n');
                case 'r' -> builder.append('\r');
                case '\\' -> builder.append('\\');
                case 'u' -> {
                    builder.append((char) Integer.parseInt(text.substring(index + 1, index + 5), 16));
                    index += 4;
                }
                default -> throw new IllegalArgumentException(text);
            }
        }
        return builder.toString();
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# recipe\tinput\tconsumed\tmatchOnly\tvirtualConsumed\tvirtualMatchOnly"
            + "\t!consumed\t!matchOnly\t!virtualConsumed\t!virtualMatchOnly");
        for (Map.Entry<String, Supplier<Parser>> recipe : recipes().entrySet()) {
            for (String input : INPUTS) {
                StringBuilder row = new StringBuilder(recipe.getKey()).append('\t').append(input);
                for (boolean invert : new boolean[] {false, true}) {
                    for (TokenKind kind : KINDS) {
                        try (ParseContext context = new ParseContext(StringSource.createRootSource(unescape(input)))) {
                            Parsed parsed = recipe.getValue().get().parse(context, kind, invert);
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
    public void javaRecipesMatchTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateCharacterRecipes")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
