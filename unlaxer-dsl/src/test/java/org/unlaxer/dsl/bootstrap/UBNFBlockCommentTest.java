package org.unlaxer.dsl.bootstrap;

import static org.junit.Assert.*;

import com.google.gson.*;
import java.nio.file.*;
import java.util.*;
import java.util.regex.Pattern;
import org.junit.Test;

/** Block comments are trivia (#1069), from the fixture that the native frontend shares. */
public class UBNFBlockCommentTest {
    private static final String SPACES = "    ";

    private static JsonObject corpus() throws Exception {
        return JsonParser.parseString(Files.readString(Path.of("../spec-corpus/ubnf-block-comments/cases.json"))).getAsJsonObject();
    }

    @Test public void aBlockCommentIsTriviaWhereverSpacesAre() throws Exception {
        for (var entry : corpus().getAsJsonArray("accept")) {
            String source = entry.getAsString();
            var expected = positions(source);
            var starts = Pattern.compile(SPACES).matcher(source).results().map(match -> match.start()).toList();
            assertTrue(starts.size() > 30);
            for (String comment : List.of("/**/", "/*/ */", "/*'};*/", "/*\r\n* */")) {
                var all = positions(source.replace(SPACES, comment));
                if (comment.length() != SPACES.length()) continue;
                assertEquals(expected, all);
                for (int at : starts) {
                    String text = source.substring(0, at) + comment + source.substring(at + SPACES.length());
                    assertEquals(at + ": " + text, expected, positions(text));
                }
            }
        }
    }

    @Test public void anUnclosedBlockCommentStopsTheStrictFrontend() throws Exception {
        for (var entry : corpus().getAsJsonArray("reject")) {
            String source = entry.getAsJsonObject().get("source").getAsString();
            assertThrows(source, IllegalArgumentException.class, () -> UBNFMapper.parse(source));
        }
    }

    /** Every node of the AST with its span, in document order. */
    private static List<String> positions(String source) {
        var snapshot = UBNFMapper.parseWithSource(source);
        var result = new ArrayList<String>();
        collect(snapshot, snapshot.ast(), result);
        return result;
    }

    private static void collect(UBNFSourceSnapshot snapshot, Object value, List<String> out) {
        if (value instanceof Optional<?> optional) optional.ifPresent(item -> collect(snapshot, item, out));
        else if (value instanceof Collection<?> items) items.forEach(item -> collect(snapshot, item, out));
        else if (value instanceof Record node) {
            out.add(node.getClass().getSimpleName() + snapshot.spanOf(node).map(Object::toString).orElse(" " + node));
            for (var component : node.getClass().getRecordComponents()) {
                try {
                    collect(snapshot, component.getAccessor().invoke(node), out);
                } catch (ReflectiveOperationException e) {
                    throw new AssertionError(e);
                }
            }
        } else out.add(String.valueOf(value));
    }
}
