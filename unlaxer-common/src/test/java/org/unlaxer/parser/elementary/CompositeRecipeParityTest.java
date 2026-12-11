package org.unlaxer.parser.elementary;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import java.util.function.Supplier;
import org.junit.Test;
import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.TokenList;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.ascii.DoubleQuoteParser;
import org.unlaxer.parser.clang.BlockComment;
import org.unlaxer.parser.clang.CPPComment;
import org.unlaxer.parser.clang.CStyleDelimitedLazyChain;
import org.unlaxer.parser.clang.CStyleDelimitor;
import org.unlaxer.parser.clang.IdentifierParser;
import org.unlaxer.parser.combinator.OneOrMore;
import org.unlaxer.parser.combinator.WhiteSpaceDelimitedChain;
import org.unlaxer.parser.combinator.WhiteSpaceDelimitedLazyChain;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;
import org.unlaxer.parser.posix.DigitParser;

/**
 * #849: Java's composite lexical, delimiter and wrapper parsers against
 * {@code conformance/character-recipes/composites.tsv}, which Rust's {@code character_recipes.rs}
 * checks with {@code unlaxer_runtime::recipes::composite}. Columns: recipe, input, then for the
 * consumed and match-only kinds {@code consumed:matched} or {@code x}, then the part that Java
 * extracts by parser identity after a consumed parse (Rust: an explicit capture), {@code -} when
 * the recipe has none. Run with {@code -DupdateCharacterRecipes=true} to rewrite the table.
 */
public class CompositeRecipeParityTest {

    static final Path TABLE = Path.of("../conformance/character-recipes/composites.tsv");

    record Recipe(Supplier<Parser> parser, Function<Token, String> extract, String... inputs) {}

    static class DigitsParentheses extends NamedParenthesesParser {
        private static final long serialVersionUID = 1L;
        @Override public Parser nameParser() { return new IdentifierParser(); }
        @Override public Parser innerParser() { return new OneOrMore(DigitParser.class); }
    }

    static class AbChain extends WhiteSpaceDelimitedLazyChain {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(new WordParser("a"), new WordParser("b")); }
    }

    static class AbCStyleChain extends CStyleDelimitedLazyChain {
        private static final long serialVersionUID = 1L;
        @Override public Parsers getLazyParsers() { return new Parsers(new WordParser("a"), new WordParser("b")); }
    }

    static class AbInterleave extends WildCardInterleaveParser {
        private static final long serialVersionUID = 1L;
        @Override List<Parser> interleaveParsers() { return List.of(new WordParser("ab")); }
        @Override public java.util.Optional<Parser> getLazyTerminatorParser() { return java.util.Optional.empty(); }
    }

    static String text(Token token) {
        return token == null ? "-" : token.getSource().toString();
    }

    static Map<String, Recipe> recipes() {
        Map<String, Recipe> recipes = new LinkedHashMap<>();
        Function<Token, String> none = token -> "-";
        recipes.put("escape_in_quoted", new Recipe(EscapeInQuotedParser::new, none,
            "\\\\a", "\\\\\\\\", "\\\\😀", "\\\\", "a", "\\\\\\r\\n", ""));
        recipes.put("parentheses", new Recipe(() -> new ParenthesesParser(new OneOrMore(DigitParser.class)),
            token -> text(ParenthesesParser.getParenthesesed(token)),
            "(12)", " ( 12 ) x", "(\\t12\\r\\n)", "()", "(12", "(a)", "(😀)", ""));
        recipes.put("named_parentheses", new Recipe(DigitsParentheses::new,
            token -> text(NamedParenthesesParser.getInnerParserParsed(token)),
            "f(12)", "f ( 12 )", " f(12) ", "f()", "(12)", "f(12", "_x9(3)"));
        recipes.put("double_quoted", new Recipe(DoubleQuotedParser::new,
            token -> QuotedParser.contents(token).toString(),
            "\"ab\"", "\"a\\\\\"b\"", "\"\"", "\"ab", "\"😀\\r\\n\"", "'ab'", "x", ""));
        recipes.put("single_quoted", new Recipe(SingleQuotedParser::new,
            token -> QuotedParser.contents(token).toString(),
            "'ab'", "'a\\\\'b'", "''", "'ab", "\"ab\""));
        recipes.put("quoted_contents", new Recipe(() -> new QuotedParser.QuotedContentsParser(new DoubleQuoteParser()),
            none, "ab\"", "a\\\\\"b\"", "\"", "", "😀\\r\\n"));
        recipes.put("number", new Recipe(NumberParser::new, none,
            "12", "-12.5", "+.5", "12.", "1e3", "1.5E-3", "e3", "-", ".", "12e", "1😀", "12.5.6", ""));
        recipes.put("exponent", new Recipe(ExponentParser::new, none, "e3", "E+12", "e", "e-", "3", "e-1x"));
        recipes.put("identifier", new Recipe(IdentifierParser::new, none, "_a1", "a", "1a", "a😀", "abc def", ""));
        recipes.put("space_delimitor", new Recipe(SpaceDelimitor::new, none,
            " \\t\\r\\n x", "x", "", "\\u000b\\u000c", "\\u00a0"));
        recipes.put("white_space_delimited_chain", new Recipe(
            () -> new WhiteSpaceDelimitedChain(new WordParser("a"), new WordParser("b")), none,
            "ab", " a b ", "a\\r\\n b", "a/*c*/b", "ba", ""));
        recipes.put("white_space_delimited_lazy_chain", new Recipe(AbChain::new, none, "ab", " a\\tb\\n", "a"));
        recipes.put("block_comment", new Recipe(BlockComment::new, none,
            "/* x */", "/**/", "/* 😀\\r\\n */rest", "/* open", "*/", "/*/"));
        recipes.put("cpp_comment", new Recipe(CPPComment::new, none,
            "// x\\nnext", "// x", "//\\r\\n", "/ x", "//😀\\rz"));
        recipes.put("cstyle_delimitor", new Recipe(CStyleDelimitor::new, none,
            " /* a */ // b\\n x", "x", "/* open", "//", ""));
        recipes.put("cstyle_delimited_chain", new Recipe(AbCStyleChain::new, none,
            "a/*c*/b", " a // x\\n b ", "ab", "a /* b"));
        recipes.put("wild_card_interleave", new Recipe(AbInterleave::new,
            token -> {
                TokenList concatted = new AbInterleave().getParsedWithConcattedCharcter(token);
                List<String> parts = new ArrayList<>();
                for (Token part : concatted) parts.add(part.getSource().toString());
                return String.join("|", parts);
            },
            "xxabyy", "ab", "😀ab\\r\\n", "abab", "x", ""));
        return recipes;
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# recipe\tinput\tconsumed\tmatchOnly\textract");
        for (Map.Entry<String, Recipe> recipe : recipes().entrySet()) {
            for (String input : recipe.getValue().inputs()) {
                StringBuilder row = new StringBuilder(recipe.getKey()).append('\t').append(input);
                String extract = "-";
                for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                    try (ParseContext context = new ParseContext(
                            StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)))) {
                        Parsed parsed = recipe.getValue().parser().get().parse(context, kind, false);
                        row.append('\t').append(parsed.isSucceeded()
                            ? context.position() + ":" + context.getMatchedPosition().value() : "x");
                        if (kind == TokenKind.consumed && parsed.isSucceeded()) {
                            extract = recipe.getValue().extract().apply(parsed.getRootToken());
                        }
                    }
                }
                rows.add(row.append('\t').append(escape(extract)).toString());
            }
        }
        return rows;
    }

    static String escape(String text) {
        return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n");
    }

    @Test
    public void javaCompositesMatchTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateCharacterRecipes")) {
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
