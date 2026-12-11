package org.unlaxer.editor;

import static org.junit.Assert.*;
import java.util.List;
import org.junit.Test;
import org.unlaxer.Parsed;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.elementary.WordParser;

public class EditorCstTest {
    private static EditorCst parse(String source,String literal,List<String> completions,EditorCst.Options options) {
        Parser parser=new WordParser(literal);
        return EditorCst.parse(source,parser,completions,value->value==parser?"Root":null,value->value==parser?List.of("value"):List.of(),options);
    }
    @Test public void insertedScalarOnlyExposesOriginalCaptureText() {
        EditorCst parsed=parse("😀","😀a",List.of("a"),EditorCst.Options.defaults());
        assertEquals(EditorCst.Status.PARTIAL,parsed.status());assertEquals(EditorCst.Reason.REPAIRED,parsed.reason());
        EditorCst.Capture capture=parsed.nodes().get(0).captures().get(0);
        assertEquals(new EditorCst.Span(0,1),capture.span());assertTrue(capture.synthetic());assertEquals("😀",capture.text());
        assertEquals(new EditorCst.Span(1,1),parsed.defects().get(0).span());assertEquals(List.of("Root"),parsed.defects().get(0).candidateRules());
    }
    @Test public void coincidentCapturesHaveDeterministicNameOrder() {
        Parser parser = new WordParser("😀");
        EditorCst parsed = EditorCst.parse("😀", parser, List.of(), value -> value == parser ? "Root" : null,
            value -> value == parser ? List.of("z", "a") : List.of(), EditorCst.Options.defaults());
        assertEquals(List.of("a", "z"), parsed.nodes().get(0).captures().stream().map(EditorCst.Capture::name).toList());
        for (EditorCst.Capture capture : parsed.nodes().get(0).captures()) {
            assertEquals(new EditorCst.Span(0, 1), capture.span());
            assertEquals("😀", capture.text());
            assertFalse(capture.synthetic());
        }
    }
    /** #1133: the consumed cursor decides complete input; the collector drops the virtual token's text. */
    @Test public void removedConsumedTokenStillCountsAsReadInput() {
        Parser hidden = new WordParser("😀") {
            private static final long serialVersionUID = 1L;
            @Override public Parsed parse(ParseContext context, TokenKind kind, boolean invert) {
                return super.parse(context, TokenKind.virtualTokenConsumed, invert);
            }
        };
        Parser parser = new Chain(hidden, new WordParser("a"));
        assertEquals(EditorCst.Status.COMPLETE, EditorCst.parse("😀a", parser, List.of(), value -> null,
            value -> List.of(), EditorCst.Options.defaults()).status());
        assertEquals(EditorCst.Status.FAILED, EditorCst.parse("😀ab", parser, List.of(), value -> null,
            value -> List.of(), EditorCst.Options.defaults()).status());
    }
    @Test public void syntaxAndSearchLimitRemainDistinct() {
        assertEquals(EditorCst.Reason.SYNTAX,parse("h@","hello",List.of("o"),EditorCst.Options.defaults()).reason());
        assertEquals(EditorCst.Reason.LIMIT,parse("hell","hello",List.of("o"),new EditorCst.Options(4,0)).reason());
        assertEquals(EditorCst.Reason.NO_COMPLETION,parse("","hello",List.of(),EditorCst.Options.defaults()).reason());
        assertEquals(EditorCst.Status.COMPLETE,parse("hello","hello",List.of(),EditorCst.Options.defaults()).status());
    }
}
