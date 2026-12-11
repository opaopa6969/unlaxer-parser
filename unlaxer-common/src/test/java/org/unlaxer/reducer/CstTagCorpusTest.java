package org.unlaxer.reducer;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.function.Predicate;
import java.util.function.Supplier;
import org.junit.Test;
import org.unlaxer.Name;
import org.unlaxer.Parsed;
import org.unlaxer.RecursiveMode;
import org.unlaxer.StringSource;
import org.unlaxer.Tag;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.TokenList;
import org.unlaxer.TokenPredicators;
import org.unlaxer.context.CreateMetaTokenSpecifier;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.parser.ChildOccurs;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.PseudoRootParser;
import org.unlaxer.parser.combinator.ASTNode;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.combinator.LazyChain;
import org.unlaxer.parser.combinator.LazyChoice;
import org.unlaxer.parser.combinator.NamedCapture;
import org.unlaxer.parser.combinator.Not;
import org.unlaxer.parser.combinator.NotASTNode;
import org.unlaxer.parser.combinator.NotPropagatableSource;
import org.unlaxer.parser.combinator.OneOrMore;
import org.unlaxer.parser.combinator.PegLookahead;
import org.unlaxer.parser.combinator.PredicateAnyMatchForParsedParser;
import org.unlaxer.parser.combinator.TagWrapper;
import org.unlaxer.parser.combinator.ZeroOrMore;
import org.unlaxer.parser.elementary.ReplayParser;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.reducer.TagBasedReducer.NodeKind;

/**
 * #851: tags, the reducers and {@code PredicateAnyMatchForParsedParser} against the shared corpora
 * {@code conformance/cst-tags}, which Rust's {@code cst_tags.rs} runs with {@code RuleTags},
 * {@code Tree::reduced_ast} and {@code ParseContext::parse_where}.
 */
public class CstTagCorpusTest {

    private static final class Seq extends LazyChain {
        private static final long serialVersionUID = 1L;
        private final transient Supplier<Parsers> children;
        Seq(String name, Supplier<Parsers> children) {
            super(Name.of(name));
            this.children = children;
        }
        @Override public Parsers getLazyParsers() { return children.get(); }
    }

    private static final class Alt extends LazyChoice {
        private static final long serialVersionUID = 1L;
        private final transient Supplier<Parsers> children;
        Alt(String name, Supplier<Parsers> children) {
            super(Name.of(name));
            this.children = children;
        }
        @Override public Parsers getLazyParsers() { return children.get(); }
    }

    /** The removing counterpart of NotASTNode, as a user writes it. */
    private static final class Shown extends TagWrapper {
        private static final long serialVersionUID = 1L;
        Shown(Parser child) { super(child); }
        @Override public Tag getTag() { return NodeKind.notNode.getTag(); }
        @Override public TagWrapperAction getAction() { return TagWrapperAction.remove; }
    }

    private static WordParser word(String word) {
        return new WordParser(word);
    }

    /** A fresh grammar per use: a tag stays on the parser instances. */
    private static Map<String, Parser> rules() {
        Map<String, Parser> rules = new HashMap<>();
        Parser comma = new Seq("Comma", () -> new Parsers(word(",")));
        Parser end = new Seq("End", () -> new Parsers(word(";")));
        Parser num = new Seq("Num", () -> new Parsers(new OneOrMore(new Choice(word("1"), word("2")))));
        Parser text = new Seq("Text", () -> new Parsers(new OneOrMore(new Choice(word("a"), word("😀"), word("\r\n")))));
        Parser root = new Seq("Root", () -> new Parsers(rules.get("Item"),
            new ZeroOrMore(new Chain(comma, rules.get("Item"))), new org.unlaxer.parser.combinator.Optional(end)));
        Parser group = new Seq("Group", () -> new Parsers(word("("), new org.unlaxer.parser.combinator.Optional(root), word(")")));
        Parser item = new Alt("Item", () -> new Parsers(num, text, group));
        for (Parser rule : List.of(comma, end, num, text, root, group, item)) {
            rules.put(rule.getName().getName(), rule);
        }
        return rules;
    }

    private static void tag(Map<String, Parser> rules, String tags) {
        if (tags.equals("-")) return;
        Tag notNode = NodeKind.notNode.getTag();
        for (String tag : tags.split(" ")) {
            Parser rule = rules.get(tag.replaceFirst(".*:", ""));
            switch (tag.contains(":") ? tag.replaceFirst(":.*", "") : "") {
                case "" -> new NotASTNode(rule);
                case "node" -> new ASTNode(rule);
                case "node-in-not" -> new ASTNode(new NotASTNode(rule));
                case "show" -> new Shown(rule);
                case "below" -> rule.addTagRecurciveChildrenOnly(notNode);
                case "all" -> rule.addTagRecurcive(notNode);
                case "show-below" -> rule.removeTagRecurciveChildrenOnly(notNode);
                default -> throw new IllegalArgumentException(tag);
            }
        }
    }

    private static String show(Token token, boolean original) {
        String label;
        if (token.parser instanceof WordParser word) {
            label = "'" + word.word.sourceAsString().replace("\r", "\\r").replace("\n", "\\n") + "'";
        } else if (token.parser instanceof PseudoRootParser) {
            label = "*";
        } else if (token.parser instanceof Seq || token.parser instanceof Alt) {
            label = token.parser.getName().getName();
        } else {
            label = token.parser.getClass().getSimpleName();
        }
        TokenList children = original ? token.getOriginalChildren() : token.getAstNodeChildren();
        if (children.isEmpty()) return label;
        List<String> shown = new ArrayList<>();
        for (Token child : children) shown.add(show(child, original));
        return label + "(" + String.join(" ", shown) + ")";
    }

    private static String view(String view, Map<String, Parser> rules, String input, ParseOptions options) {
        var meta = CreateMetaTokenSpecifier.of(false == view.equals("meta-off"));
        try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options, meta)) {
            Parsed parsed = rules.get("Root").parse(context);
            String position = context.getConsumedPosition().value() + " ";
            if (false == parsed.isSucceeded()) return "fail";
            return position + switch (view) {
                case "original", "meta-off" -> show(parsed.getRootToken(), true);
                case "ast" -> show(parsed.getRootToken(), false);
                case "tag" -> show(parsed.getRootToken(new TagBasedReducer()), false);
                case "meta" -> show(parsed.getRootToken(true), false);
                default -> throw new IllegalArgumentException(view);
            };
        }
    }

    private static String unescape(String text) {
        return text.replace("\\r", "\r").replace("\\n", "\n");
    }

    @Test
    public void reducedTreesFollowTheSharedCorpus() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/cst-tags/trees.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            for (Memoization memo : Memoization.values()) {
                for (var diagnostics : ParseOptions.Diagnostics.values()) {
                    Map<String, Parser> rules = rules();
                    tag(rules, column[1]);
                    var options = ParseOptions.DEFAULT.withMemoizationPolicy(memo).withDiagnostics(diagnostics);
                    String actual = view(column[0], rules, unescape(column[2]), options);
                    if (System.getProperty("cstTagDump") != null) {
                        System.out.println("TREE\t" + column[0] + "\t" + column[1] + "\t" + column[2] + "\t" + actual);
                    } else {
                        assertEquals(row + " " + memo + " " + diagnostics, column[3], actual);
                    }
                }
            }
            rows++;
        }
        assertTrue("rows " + rows, rows >= 60);
    }

    private static Parser where(Parser child) {
        Predicate<Token> isB = token -> token.parser instanceof WordParser word && word.word.sourceAsString().equals("b");
        return new PredicateAnyMatchForParsedParser(child, isB);
    }

    private static Parser letter() {
        return new Choice(word("a"), word("b"), word("😀"), word("\r\n"));
    }

    private static Parser letters() {
        return new OneOrMore(letter());
    }

    /** The parses of a shape, in one context; the last one is observed. */
    private static List<Parser> shape(String shape) {
        return switch (shape) {
            case "plain" -> List.of(where(letters()));
            case "chain" -> List.of(new Chain(where(letters()), word(",")));
            case "nested" -> List.of(where(new Chain(where(letters()), word(","), where(letters()))));
            case "choice" -> List.of(new Choice(where(letters()), letters()));
            case "optional" -> List.of(new Chain(new org.unlaxer.parser.combinator.Optional(where(letters())), letters()));
            case "many" -> List.of(new Chain(new ZeroOrMore(where(letter())), letters()));
            case "not" -> List.of(new Chain(new Not(where(letters())), letters()));
            case "ahead" -> List.of(new Chain(new PegLookahead(where(letters())), letters()));
            case "inverted" -> List.of(new NotPropagatableSource(where(letter())));
            case "retry" -> List.of(where(letters()), letters());
            case "capture" -> List.of(new Choice(
                where(new NamedCapture("w", letters())), new Chain(letters(), new ReplayParser("w"))));
            case "kept" -> List.of(new Chain(where(new NamedCapture("w", letters())), word(","), new ReplayParser("w")));
            default -> throw new IllegalArgumentException(shape);
        };
    }

    @Test
    public void parsedPredicatesFollowTheSharedCorpus() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/cst-tags/where.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            for (TokenKind kind : new TokenKind[] {TokenKind.consumed, TokenKind.matchOnly}) {
                for (Memoization memo : Memoization.values()) {
                    for (var diagnostics : ParseOptions.Diagnostics.values()) {
                        var options = ParseOptions.DEFAULT.withMemoizationPolicy(memo).withDiagnostics(diagnostics);
                        try (var context = ParseContext.withOptions(
                                StringSource.createRootSource(unescape(column[1])), options)) {
                            Parsed parsed = null;
                            for (Parser parser : shape(column[0])) parsed = parser.parse(context, kind, false);
                            String actual = (parsed.isSucceeded() ? "ok " : "fail ") + context.position() + "/"
                                + context.getMatchedPosition().value() + " " + context.getCurrent().getTokens().size();
                            if (parsed.isFailed() && diagnostics != ParseOptions.Diagnostics.DETAILED_ON_FAILURE) {
                                actual += " @" + context.getParseFailureDiagnostics().getFarthestOffset();
                            }
                            if (System.getProperty("cstTagDump") != null) {
                                System.out.println("WHERE\t" + column[0] + "\t" + column[1] + "\t" + kind + "\t" + actual);
                            } else {
                                String expected = column[kind == TokenKind.consumed ? 2 : 3];
                                if (diagnostics == ParseOptions.Diagnostics.DETAILED_ON_FAILURE) {
                                    expected = expected.replaceFirst(" @.*", "");
                                }
                                assertEquals(row + " " + kind + " " + memo + " " + diagnostics, expected, actual);
                            }
                        }
                    }
                }
            }
            rows++;
        }
        assertTrue("rows " + rows, rows >= 40);
    }

    /** #851: the descendants of a recursive grammar, each once; they used to be none, or a stack overflow. */
    @Test
    public void descendantsOfARecursiveGrammarAreFound() {
        Map<String, Parser> rules = rules();
        Parsers all = rules.get("Group").flatten(RecursiveMode.containsRoot);
        Parsers below = rules.get("Group").flatten(RecursiveMode.childrenOnly);
        assertSame(rules.get("Group"), all.get(0));
        assertEquals(all.subList(1, all.size()), new ArrayList<>(below));
        assertEquals(1, below.stream().filter(parser -> parser == rules.get("Num")).count());
        assertFalse(below.contains(rules.get("Group")));
        assertEquals(Optional.of(rules.get("Root")),
            rules.get("Group").findFirstToChild(parser -> parser == rules.get("Root")));
    }

    /** TokenPredicators over one CST: Rust writes the same conditions on a CstNode. */
    @Test
    public void tokenPredicators() {
        Map<String, Parser> rules = rules();
        Tag tag = Tag.of("tagged");
        rules.get("Num").addTag(tag);
        try (var context = new ParseContext(StringSource.createRootSource("1,a,2"))) {
            TokenList tokens = rules.get("Root").parse(context).getRootToken().flatten();
            Token comma = tokens.stream().filter(token -> token.parser == rules.get("Comma")).findFirst().orElseThrow();
            assertEquals("1 2", select(tokens, TokenPredicators.hasTag(tag)));
            assertEquals("1 2", select(tokens, TokenPredicators.parsersMatchWithClass(word("x")).and(
                TokenPredicators.parserImplements(WordParser.class)).and(token -> "12".contains(text(token)))));
            assertEquals("a", select(tokens, TokenPredicators.parsers(WordParser.class).and(
                TokenPredicators.afterToken(comma)).and(TokenPredicators.noMatch().or(token -> text(token).equals("a")))));
            assertEquals("1 1 1 1 1", select(tokens, TokenPredicators.beforeToken(comma)));
            assertEquals(",", tokens.stream().filter(TokenPredicators.relation(comma, org.unlaxer.RangesRelation.equal))
                .map(CstTagCorpusTest::text).distinct().collect(java.util.stream.Collectors.joining(" ")));
            assertEquals(tokens.size(), tokens.stream().filter(TokenPredicators.allMatch()).count());
        }
    }

    private static String text(Token token) {
        return token.source.sourceAsString();
    }

    private static String select(TokenList tokens, Predicate<Token> predicate) {
        return String.join(" ", tokens.stream().filter(predicate).map(CstTagCorpusTest::text).toList());
    }
}
