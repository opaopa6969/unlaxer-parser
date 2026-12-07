package org.unlaxer.dsl;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import org.junit.Test;

/** Independent JDK oracle for the source units consumed by the Rust frontend. */
public class PackageUtf16SourcePositionTest {
    @Test
    public void sharedCodepointsAndOriginalPositions() throws Exception {
        Path fixture = Path.of("../spec-corpus/package-source-utf16/positions.tsv");
        for (String row : Files.readAllLines(fixture)) {
            if (row.startsWith("#")) continue;
            String[] fields = row.split("\t");
            int[] units = hex(fields[1]);
            char[] chars = new char[units.length];
            for (int i = 0; i < chars.length; i++) chars[i] = (char) units[i];
            String source = new String(chars);
            int[] points = hex(fields[2]);
            assertArrayEquals(fields[0], points, source.codePoints().toArray());
            String[] boundaries = fields[3].split(" ");
            assertEquals(fields[0], points.length + 1, boundaries.length);
            int line = 1;
            int column = 1;
            for (int cp = 0; cp <= points.length; cp++) {
                int offset = source.offsetByCodePoints(0, cp);
                assertEquals(fields[0] + " CP=" + cp,
                    boundaries[cp], offset + ":" + line + ":" + column);
                for (int end = cp; end <= points.length; end++) {
                    int endOffset = source.offsetByCodePoints(0, end);
                    assertArrayEquals(fields[0], Arrays.copyOfRange(chars, offset, endOffset),
                        source.substring(offset, endOffset).toCharArray());
                }
                if (cp < points.length) {
                    int point = source.codePointAt(offset);
                    if (point == '\r' || (point == '\n' && (cp == 0 || points[cp - 1] != '\r'))) {
                        line++;
                        column = 1;
                    } else if (point != '\n' || cp == 0 || points[cp - 1] != '\r') {
                        column++;
                    }
                }
            }
        }
    }

    @Test
    public void originalCommentUnitsSurviveFrontendAndSnapshot() throws Exception {
        String grammarText = "grammar G { @root R ::= 'a'; }";
        for (String row : Files.readAllLines(Path.of("../spec-corpus/package-source-utf16/positions.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] fields = row.split("\t");
            if (fields[0].equals("crlf")) continue;
            StringBuilder comment = new StringBuilder("//");
            for (int unit : hex(fields[1])) comment.append((char) unit);
            String source = comment + "\r\n" + grammarText;
            var snapshot = org.unlaxer.dsl.bootstrap.UBNFMapper.parseWithSource(source);
            assertEquals(fields[0], source, snapshot.source());
            var grammar = snapshot.ast().grammars().get(0);
            var span = snapshot.spanOf(grammar).orElseThrow();
            assertEquals(fields[0], hex(fields[2]).length + 4, span.start());
            assertEquals(fields[0], hex(fields[2]).length + 4 + grammarText.length(), span.end());
            assertEquals(fields[0], grammarText, snapshot.sourceOf(grammar).orElseThrow());
        }
    }

    @Test
    public void sharedTriviaRulesUseOriginalCodepointBoundaries() throws Exception {
        for (String row : Files.readAllLines(Path.of("../spec-corpus/package-source-utf16/trivia.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] fields = row.split("\t", 3);
            String source = "//" + new String(new char[] {0xd800, 0x61, 0xdc00, 0xd83d, 0xde00})
                + "\r\n" + fields[2];
            if (fields[0].equals("ok")) {
                var snapshot = org.unlaxer.dsl.bootstrap.UBNFMapper.parseWithSource(source);
                var grammar = snapshot.ast().grammars().get(0);
                assertEquals(fields[1], 8, snapshot.spanOf(grammar).orElseThrow().start());
                assertEquals(fields[1], fields[2], snapshot.sourceOf(grammar).orElseThrow());
            } else {
                assertThrows(fields[1], IllegalArgumentException.class,
                    () -> org.unlaxer.dsl.bootstrap.UBNFMapper.parseWithSource(source));
            }
        }
    }

    private static int[] hex(String field) {
        if (field.equals("-")) return new int[0];
        return Arrays.stream(field.trim().split(" +")).mapToInt(s -> Integer.parseInt(s, 16)).toArray();
    }
}
