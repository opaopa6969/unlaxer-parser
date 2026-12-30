package org.unlaxer.dsl.runtime;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.unlaxer.dsl.runtime.LexicalExpression.leaf;
import static org.unlaxer.dsl.runtime.LexicalExpression.node;
import static org.unlaxer.dsl.runtime.LexicalExpression.repeat;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;
import org.unlaxer.dsl.runtime.LexicalExpression.Op;
import org.unlaxer.parser.FirstSet;
import org.unlaxer.parser.FirstSets;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.ZeroOrMore;
import org.unlaxer.parser.elementary.WordParser;

/** #262: a lexical token states what it starts with. Shared table: {@code conformance/first-sets/lexical.tsv}. */
public class LexicalFirstSetTest {
    private static LexicalExpression literal(String text) { return leaf(Op.LITERAL, text); }
    private static LexicalExpression range(int min, int max) {
        return new LexicalExpression(Op.RANGE, "", min, max, List.of());
    }
    private static LexicalExpression capture(String name, LexicalExpression child) {
        return new LexicalExpression(Op.CAPTURE, name, 0, 0, List.of(child));
    }

    private static Map<String, LexicalExpression> expressions() {
        var blanks = node(Op.CHOICE, literal(" "), literal("\t"), literal("\r"), literal("\n"),
            node(Op.SEQUENCE, literal("//"), repeat(leaf(Op.EXCEPT, "\r\n"), 0, -1)));
        var digit = range('0', '9');
        var result = new LinkedHashMap<String, LexicalExpression>();
        result.put("literal", literal("key"));
        result.put("empty-literal", literal(""));
        result.put("any-but-ab-and-z", leaf(Op.EXCEPT, everyAsciiBut("cde")));
        result.put("range-ascii", range('b', 'c'));
        result.put("range-beyond-ascii", range('~', 0x3b1));
        result.put("range-non-ascii", range(0x3b1, 0x3c9));
        result.put("xid", leaf(Op.XID_IDENTIFIER, ""));
        result.put("xidStart", leaf(Op.XID_START, ""));
        result.put("xidContinue", leaf(Op.XID_CONTINUE, ""));
        result.put("whitespace", node(Op.SCOPE, repeat(blanks, 0, -1)));
        result.put("sequence-after-nullable", node(Op.SEQUENCE, repeat(literal("-"), 0, 1), digit, literal("z")));
        result.put("lookahead-then-digit", node(Op.SEQUENCE, node(Op.NOT, literal("0x")), leaf(Op.BOL, ""), digit));
        result.put("at-least-one", repeat(literal("x"), 1, -1));
        result.put("at-most-one", repeat(literal("x"), 0, 1));
        result.put("capture-then-backref",
            node(Op.SEQUENCE, capture("q", literal("q")), leaf(Op.BACKREF, "q")));
        result.put("backref-first", node(Op.CHOICE, literal("q"), leaf(Op.BACKREF, "q")));
        result.put("line-start", node(Op.SEQUENCE, leaf(Op.BOL, ""), node(Op.LOOK, literal("x"))));
        return result;
    }

    private static String everyAsciiBut(String kept) {
        var text = new StringBuilder();
        for (char c = 0; c < 128; c++) if (kept.indexOf(c) < 0) text.append(c);
        return text.toString();
    }

    @Test public void startsMatchTheSharedTableAndNeverRejectARealMatch() throws Exception {
        var expected = new LinkedHashMap<String, String>();
        for (String row : Files.readAllLines(Path.of("../conformance/first-sets/lexical.tsv"))) {
            if (row.startsWith("#") || row.isBlank()) continue;
            String[] cells = row.split("\t");
            expected.put(cells[0], cells[1]);
        }
        var actual = new LinkedHashMap<String, String>();
        expressions().forEach((name, expression) -> {
            FirstSet starts = expression.firstSet();
            actual.put(name, starts.toString());
            assertEquals(name, starts, FirstSets.of(new LexicalTokenParser(name, expression)));
            assertEquals(name, expression.nullable(), starts.isNullable());
            for (String tail : List.of("", "x", "qq", "09", "ey", "/")) {
                for (int first = -1; first < 0x400; first++) {
                    String source = first < 0 ? "" : Character.toString(first) + tail;
                    if (expression.match(source, 0) >= 0) {
                        assertTrue(name + " at " + source, starts.mayStartWith(first));
                    }
                }
            }
        });
        assertEquals(expected, actual);
    }

    @Test public void emptyLiteralAndEndOfInputOnlyMatchEmpty() {
        assertEquals(FirstSet.EPSILON, FirstSets.of(new Lexing.LiteralParser("")));
        assertEquals(FirstSet.EPSILON, FirstSets.of(new Lexing.EofParser()));
    }

    @Test public void aRuleThatSkipsNamedWhitespaceIsNoLongerUnknown() {
        var expressions = expressions();
        var space = new LexicalTokenParser("space", expressions.get("whitespace").children().get(0).children().get(0));
        var rule = new Chain(new ZeroOrMore(space), new Choice(new WordParser("if"), new WordParser("match")));
        assertEquals("FirstSet[\\u0009\\u000a\\u000d\\u0020/im]", FirstSets.of(rule).toString());
    }
}
