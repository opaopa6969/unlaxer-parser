package org.unlaxer.context;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;
import org.unlaxer.StringSource;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.Choice;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.AlphabetParser;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;

/**
 * #856: {@link DiagnosticFormatter#format(org.unlaxer.Source, int, String)} and the explicit
 * line/column overload against {@code conformance/diagnostic-format/cases.tsv}, which Rust's
 * {@code diagnostic_format.rs} checks with {@code unlaxer_runtime::diagnostic_format}. Run with
 * {@code -DupdateDiagnosticFormat=true} to rewrite the table from Java.
 */
public class DiagnosticFormatterParityTest {

    static final Path TABLE = Path.of("../conformance/diagnostic-format/cases.tsv");

    static final String[] SOURCES = {"", "abc", "ab\\ncd", "a\\tb\\tc", "a\\r\\nb", "a\\rb", "😀x\\ty",
        "\\n", "x\\n", "\\t😀\\tz\\nq", "line1\\nline2\\nline3\\nline4\\nline5\\nline6\\nline7\\nline8\\nline9\\nline10"};

    static String escape(String text) {
        return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n");
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# form\tsource\ta\tb\toutput");
        for (String escaped : SOURCES) {
            String text = CharacterRecipeParityTest.unescape(escaped);
            int length = text.codePointCount(0, text.length());
            for (int offset = -1; offset <= length + 1; offset++) {
                String output = DiagnosticFormatter.format(StringSource.createRootSource(text), offset, "m");
                rows.add("offset\t" + escaped + "\t" + offset + "\t-\t" + escape(output));
            }
            int[][] positions = {{1, 1}, {1, 3}, {2, 2}, {0, 0}, {9, 9}, {10, 2}};
            for (int[] position : positions) {
                String output = DiagnosticFormatter.format(
                    StringSource.createRootSource(text), position[0], position[1], "m");
                rows.add("line\t" + escaped + "\t" + position[0] + "\t" + position[1] + "\t" + escape(output));
            }
        }
        return rows;
    }

    @Test
    public void javaFormatterMatchesTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateDiagnosticFormat")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }

    static class Agnostic extends WordParser implements DiagnosticsAgnostic {
        private static final long serialVersionUID = 1L;
        Agnostic(String word) { super(word); }
    }

    static Parser safetyShape(String shape) {
        return switch (shape) {
            case "library" -> new Chain(new WordParser("a"), new Choice(new WordParser("b")));
            // A parser outside org.unlaxer.parser that does not declare DiagnosticsAgnostic.
            case "undeclared-custom" -> new WordParser("a") { private static final long serialVersionUID = 1L; };
            case "declared-agnostic" -> new Agnostic("a");
            case "agnostic-with-undeclared-sibling" -> new Chain(new Agnostic("a"),
                new WordParser("b") { private static final long serialVersionUID = 1L; });
            case "library-character-class" -> new AlphabetParser();
            default -> throw new IllegalArgumentException(shape);
        };
    }

    @Test
    public void deferredDiagnosticsSafetyFollowsTheSharedTable() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(TABLE.resolveSibling("safety.tsv"), StandardCharsets.UTF_8)) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t");
            if (column[1].equals("-")) continue;
            assertEquals(row, Boolean.parseBoolean(column[1]), DiagnosticsSafety.isDeferredDiagnosticsSafe(safetyShape(column[0])));
            rows++;
        }
        assertEquals(5, rows);
    }

    @Test
    public void farthestFailureLineAndColumnFollowTheSharedTable() throws Exception {
        int rows = 0;
        for (String row : Files.readAllLines(TABLE.resolveSibling("failure.tsv"), StandardCharsets.UTF_8)) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t", -1);
            Parser parser = new Chain(new WordParser("ab"),
                new Choice(new WordParser("\r\n"), new WordParser("\n")), new WordParser("cd"));
            String input = CharacterRecipeParityTest.unescape(column[0]);
            ParseOptions options = ParseOptions.DEFAULT.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
            try (ParseContext context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
                assertEquals(row, false, parser.parse(context).isSucceeded());
                ParseFailureDiagnostics diagnostics = context.getParseFailureDiagnostics();
                assertEquals(row, Integer.parseInt(column[1]), diagnostics.getFarthestOffset());
                assertEquals(row, Integer.parseInt(column[2]), diagnostics.getLine());
                assertEquals(row, Integer.parseInt(column[3]), diagnostics.getColumn());
            }
            rows++;
        }
        assertEquals(7, rows);
    }
}
